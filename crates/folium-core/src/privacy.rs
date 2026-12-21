//! Privacy scrubbing: remove document metadata, XMP packets, JavaScript,
//! auto-run actions, embedded attachments and hidden private data.
//!
//! This is the feature most "free" online tools skip: a scanned passport
//! often still carries the scanner model, author name, editing software and
//! timestamps in its metadata.

use crate::{load, save, Result};
use lopdf::Object;

/// What [`sanitize`] removed.
#[derive(Debug, Default, Clone)]
pub struct SanitizeReport {
    pub removed_info: bool,
    pub removed_xmp: usize,
    pub removed_javascript: usize,
    pub removed_actions: usize,
    pub removed_attachments: bool,
    pub removed_private_data: usize,
}

impl std::fmt::Display for SanitizeReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "document info dictionary removed: {}", self.removed_info)?;
        writeln!(f, "XMP metadata packets removed:     {}", self.removed_xmp)?;
        writeln!(f, "JavaScript entries removed:       {}", self.removed_javascript)?;
        writeln!(f, "automatic actions removed:        {}", self.removed_actions)?;
        writeln!(f, "embedded attachments removed:     {}", self.removed_attachments)?;
        write!(f, "app-private data removed:         {}", self.removed_private_data)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SanitizeOptions {
    pub metadata: bool,
    pub javascript: bool,
    pub attachments: bool,
}

impl Default for SanitizeOptions {
    fn default() -> Self {
        SanitizeOptions { metadata: true, javascript: true, attachments: true }
    }
}

/// Remove hidden information. Visible page content is not changed.
pub fn sanitize(bytes: &[u8], opts: SanitizeOptions) -> Result<(Vec<u8>, SanitizeReport)> {
    let mut doc = load(bytes)?;
    let mut report = SanitizeReport::default();

    if opts.metadata {
        report.removed_info = doc.trailer.remove(b"Info").is_some();
    }
    let root = doc.trailer.get(b"Root").and_then(Object::as_reference).ok();
    if let Some(root) = root {
        if let Ok(cat) = doc.get_dictionary_mut(root) {
            if opts.javascript && cat.remove(b"OpenAction").is_some() {
                report.removed_actions += 1;
            }
        }
    }

    for obj in doc.objects.values_mut() {
        let dict = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => continue,
        };
        if opts.metadata {
            if dict.remove(b"Metadata").is_some() {
                report.removed_xmp += 1;
            }
            if dict.remove(b"PieceInfo").is_some() {
                report.removed_private_data += 1;
            }
            dict.remove(b"LastModified");
        }
        if opts.javascript {
            if dict.remove(b"AA").is_some() {
                report.removed_actions += 1;
            }
            let is_js_action = dict.get(b"S").and_then(Object::as_name).map(|n| n == b"JavaScript").unwrap_or(false);
            if is_js_action || dict.has(b"JS") {
                dict.remove(b"JS");
                dict.set("S", "Named");
                dict.set("N", "NoOp");
                report.removed_javascript += 1;
            }
            if dict.remove(b"JavaScript").is_some() {
                report.removed_javascript += 1;
            }
        }
        if opts.attachments && dict.remove(b"EmbeddedFiles").is_some() {
            report.removed_attachments = true;
        }
    }
    if opts.attachments {
        // Remove file-attachment annotations from pages.
        for (_, page) in doc.get_pages() {
            let annots = crate::util::page_annots(&doc, page);
            let keep: Vec<Object> = annots
                .iter()
                .filter(|a| crate::util::annot_subtype(&doc, a) != b"FileAttachment")
                .cloned()
                .collect();
            if keep.len() != annots.len() {
                report.removed_attachments = true;
                if let Ok(p) = doc.get_dictionary_mut(page) {
                    p.set("Annots", Object::Array(keep));
                }
            }
        }
    }
    // Drop the now-unreferenced metadata streams and attachments.
    doc.prune_objects();
    let out = save(&mut doc)?;
    Ok((out, report))
}
