//! "Send for comments", offline: exchange comments as XFDF, the standard
//! XML format that most PDF readers can import and export. Send a reviewer
//! the PDF, they send back a small `.xfdf` file, and you merge it in. No
//! server or account is involved.

use crate::annotate::{self, Comment};
use crate::geometry::{Color, PageFrame};
use crate::util::{page_annots, page_ids};
use crate::{load, Result};
use lopdf::Object;
use quick_xml::events::Event;

const KINDS: &[(&[u8], &str)] = &[(b"Text", "text"), (b"Highlight", "highlight"), (b"Square", "square"), (b"FreeText", "freetext")];

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn hex(c: &[f32]) -> String {
    let c: Vec<u8> = c.iter().map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    if c.len() == 3 { format!("#{:02X}{:02X}{:02X}", c[0], c[1], c[2]) } else { "#FFFF00".into() }
}

/// Export this document's comments as XFDF.
pub fn export(bytes: &[u8]) -> Result<String> {
    let doc = load(bytes)?;
    let mut out = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<annots>\n");
    for (i, id) in page_ids(&doc).into_iter().enumerate() {
        for a in page_annots(&doc, id) {
            let Some(d) = crate::util::deref_dict(&doc, &a) else { continue };
            let sub = d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
            let Some((_, tag)) = KINDS.iter().find(|(k, _)| *k == sub) else { continue };
            let text = |k: &[u8]| d.get(k).ok().and_then(|o| lopdf::decode_text_string(o).ok()).unwrap_or_default();
            let rect: Vec<f32> = d.get(b"Rect").and_then(Object::as_array).map(|r| r.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
            if rect.len() != 4 {
                continue;
            }
            let color: Vec<f32> = d.get(b"C").and_then(Object::as_array).map(|r| r.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
            out.push_str(&format!(
                "<{tag} page=\"{i}\" rect=\"{:.2},{:.2},{:.2},{:.2}\" color=\"{}\" title=\"{}\" name=\"{}\" date=\"{}\"><contents>{}</contents></{tag}>\n",
                rect[0], rect[1], rect[2], rect[3],
                hex(&color),
                esc(&text(b"T")),
                esc(&text(b"NM")),
                esc(&text(b"M")),
                esc(&text(b"Contents")),
            ));
        }
    }
    out.push_str("</annots>\n</xfdf>\n");
    Ok(out)
}

#[derive(Default)]
struct Pending {
    tag: String,
    page: usize,
    rect: [f32; 4],
    color: Option<Color>,
    author: String,
    contents: String,
}

/// Merge comments from an XFDF file. Comments that already exist (same
/// page, type, text and position) are skipped. Returns the new file and the
/// number of comments added.
pub fn import(bytes: &[u8], xfdf: &str) -> Result<(Vec<u8>, usize)> {
    let doc = load(bytes)?;
    let ids = page_ids(&doc);
    let existing: Vec<(usize, String, String)> = annotate::list(bytes)?.into_iter().map(|c| (c.page, c.kind.to_lowercase(), c.text)).collect();
    let mut reader = quick_xml::Reader::from_str(xfdf);
    let mut items: Vec<Pending> = Vec::new();
    let mut cur: Option<Pending> = None;
    let mut in_contents = false;
    loop {
        match reader.read_event() {
            Ok(ev @ (Event::Start(_) | Event::Empty(_))) => {
                let (e, empty) = match &ev {
                    Event::Start(e) => (e, false),
                    Event::Empty(e) => (e, true),
                    _ => unreachable!(),
                };
                let name = e.local_name().as_ref().to_lowercase();
                if KINDS.iter().any(|(_, t)| *t == name) {
                    let mut p = Pending { tag: name, ..Default::default() };
                    for attr in e.attributes().flatten() {
                        #[allow(deprecated)]
                        let v = attr.unescape_value().map(|v| v.into_owned()).unwrap_or_default();
                        match attr.key.local_name().as_ref() {
                            "page" => p.page = v.parse().unwrap_or(0),
                            "rect" => {
                                let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
                                if n.len() == 4 {
                                    p.rect = [n[0].min(n[2]), n[1].min(n[3]), n[0].max(n[2]), n[1].max(n[3])];
                                }
                            }
                            "color" => p.color = Color::parse(&v),
                            "title" => p.author = v,
                            _ => {}
                        }
                    }
                    if empty {
                        items.push(p);
                    } else {
                        cur = Some(p);
                    }
                } else if !empty && (name == "contents" || name == "contents-richtext") {
                    in_contents = true;
                }
            }
            Ok(Event::Text(t)) if in_contents => {
                if let Some(c) = cur.as_mut() {
                    c.contents.push_str(t.as_ref());
                }
            }
            Ok(Event::GeneralRef(r)) if in_contents => {
                if let Some(c) = cur.as_mut() {
                    let s = match r.as_ref() {
                        "amp" => "&",
                        "lt" => "<",
                        "gt" => ">",
                        "quot" => "\"",
                        "apos" => "'",
                        _ => "",
                    };
                    c.contents.push_str(s);
                }
            }
            Ok(Event::End(e)) => {
                let name = e.local_name().as_ref().to_lowercase();
                if name.starts_with("contents") {
                    in_contents = false;
                } else if KINDS.iter().any(|(_, t)| *t == name) {
                    items.extend(cur.take());
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => return Err(crate::Error::Other(format!("invalid XFDF: {e}"))),
            _ => {}
        }
    }
    let mut by_author: Vec<(String, Comment)> = Vec::new();
    for p in items {
        let Some(id) = ids.get(p.page) else { continue };
        let kind = KINDS.iter().find(|(_, t)| *t == p.tag).map(|(k, _)| String::from_utf8_lossy(k).to_lowercase()).unwrap_or_default();
        if existing.iter().any(|(pg, k, t)| *pg == p.page && *k == kind && *t == p.contents) {
            continue;
        }
        let frame = PageFrame::of(&doc, *id);
        let rect = frame.rect_to_view(p.rect);
        let color = p.color.unwrap_or(Color::YELLOW);
        let c = match p.tag.as_str() {
            "text" => Comment::Note { page: p.page, x: rect.x, y: rect.y, text: p.contents, color },
            "highlight" => Comment::Highlight { page: p.page, rect, color, text: p.contents },
            "square" => Comment::Box { page: p.page, rect, color, text: p.contents },
            _ => Comment::TextBox { page: p.page, rect, text: p.contents, size: 10.0, color: Color::BLACK },
        };
        by_author.push((p.author, c));
    }
    let added = by_author.len();
    let mut out = bytes.to_vec();
    for (author, c) in by_author {
        out = annotate::add(&out, &[c], &author)?;
    }
    Ok((out, added))
}
