//! "Use guided actions": named sequences of steps that run on one or many
//! files, e.g. "prepare for sharing" = remove hidden data, flatten, compress.
//!
//! An action is plain text, one step per line, so it is easy to save and
//! share:
//!
//! ```text
//! sanitize
//! flatten
//! watermark CONFIDENTIAL
//! number Page {n} of {total}
//! compress 70
//! protect s3cret
//! ```

use crate::{Color, Error, Result};

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Sanitize,
    Flatten,
    RemoveComments,
    Compress(Option<u8>),
    Watermark(String),
    Number(String),
    Rotate(i32),
    Title(String),
    Accessibility(String),
    PdfA,
    Protect(String),
}

impl Step {
    pub fn describe(&self) -> String {
        match self {
            Step::Sanitize => "Remove hidden information".into(),
            Step::Flatten => "Flatten form fields and comments".into(),
            Step::RemoveComments => "Remove comments".into(),
            Step::Compress(Some(q)) => format!("Compress (image quality {q})"),
            Step::Compress(None) => "Compress (lossless)".into(),
            Step::Watermark(t) => format!("Watermark \"{t}\""),
            Step::Number(f) => format!("Page numbers \"{f}\""),
            Step::Rotate(d) => format!("Rotate all pages {d}°"),
            Step::Title(t) => format!("Set title \"{t}\""),
            Step::Accessibility(l) => format!("Accessibility fixes (language {l})"),
            Step::PdfA => "Convert to PDF/A-2b".into(),
            Step::Protect(_) => "Protect with password".into(),
        }
    }
}

/// Parse an action description (one step per line, `#` comments allowed).
pub fn parse(text: &str) -> Result<Vec<Step>> {
    let mut steps = Vec::new();
    for (n, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (cmd, arg) = line.split_once(char::is_whitespace).map(|(c, a)| (c, a.trim())).unwrap_or((line, ""));
        let need = |what: &str| -> Result<String> {
            if arg.is_empty() {
                Err(Error::Other(format!("line {}: '{cmd}' needs {what}", n + 1)))
            } else {
                Ok(arg.to_string())
            }
        };
        steps.push(match cmd.to_ascii_lowercase().as_str() {
            "sanitize" => Step::Sanitize,
            "flatten" => Step::Flatten,
            "remove-comments" => Step::RemoveComments,
            "compress" => Step::Compress(if arg.is_empty() { Some(75) } else if arg == "lossless" { None } else { Some(arg.parse().map_err(|_| Error::Other(format!("line {}: bad quality", n + 1)))?) }),
            "watermark" => Step::Watermark(need("text")?),
            "number" => Step::Number(if arg.is_empty() { "Page {n} of {total}".into() } else { arg.to_string() }),
            "rotate" => Step::Rotate(need("degrees")?.parse().map_err(|_| Error::Other(format!("line {}: bad angle", n + 1)))?),
            "title" => Step::Title(need("a title")?),
            "accessibility" => Step::Accessibility(if arg.is_empty() { "en-US".into() } else { arg.to_string() }),
            "pdfa" => Step::PdfA,
            "protect" => Step::Protect(need("a password")?),
            other => return Err(Error::Other(format!("line {}: unknown step '{other}'", n + 1))),
        });
    }
    if let Some(i) = steps.iter().position(|s| matches!(s, Step::Protect(_))) {
        if i + 1 != steps.len() {
            return Err(Error::Other("'protect' must be the last step".into()));
        }
    }
    Ok(steps)
}

/// A built-in action.
#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub steps: &'static str,
}

/// Built-in actions.
pub fn presets() -> &'static [Preset] {
    &[
        Preset { id: "share", name: "Prepare for sharing", steps: "sanitize\nflatten\ncompress 75" },
        Preset { id: "archive", name: "Archive (PDF/A)", steps: "sanitize\npdfa" },
        Preset { id: "accessible", name: "Make accessible", steps: "accessibility en-US" },
        Preset { id: "confidential", name: "Confidential copy", steps: "sanitize\nwatermark CONFIDENTIAL\nnumber Page {n} of {total}" },
        Preset { id: "email", name: "Shrink for e-mail", steps: "compress 60" },
    ]
}

/// Look up a preset by id or name (case-insensitive).
pub fn preset(key: &str) -> Option<Preset> {
    presets().iter().copied().find(|p| p.id.eq_ignore_ascii_case(key) || p.name.eq_ignore_ascii_case(key))
}

/// Run steps on one document.
pub fn run(bytes: &[u8], steps: &[Step]) -> Result<Vec<u8>> {
    let mut cur = bytes.to_vec();
    for s in steps {
        cur = match s {
            Step::Sanitize => crate::privacy::sanitize(&cur, Default::default())?.0,
            Step::Flatten => crate::forms::flatten(&cur, true)?,
            Step::RemoveComments => crate::annotate::remove_all(&cur)?,
            Step::Compress(q) => crate::optimize::compress(&cur, crate::optimize::CompressOptions { image_quality: *q, max_image_px: q.map(|_| 2000) })?,
            Step::Watermark(t) => crate::overlay::watermark(&cur, t, Color::rgb(0.5, 0.5, 0.5), 0.25, &[])?,
            Step::Number(f) => crate::overlay::page_numbers(&cur, f, crate::overlay::Position::BottomCenter, 1, 10.0)?,
            Step::Rotate(d) => {
                let n = crate::page_count(&cur)?;
                crate::pages::rotate(&cur, &(0..n).collect::<Vec<_>>(), *d)?
            }
            Step::Title(t) => crate::info::set_metadata(&cur, &[("Title".into(), t.clone())])?,
            Step::Accessibility(l) => crate::accessibility::fix(&cur, l, "")?,
            Step::PdfA => crate::pdfa::convert(&cur, crate::pdfa::PdfaOptions::default())?.0,
            Step::Protect(p) => crate::security::protect(&cur, p, None, Default::default())?,
        };
    }
    Ok(cur)
}
