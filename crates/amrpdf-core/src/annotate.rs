//! "Add comments": standard PDF annotations that other viewers understand
//! (sticky notes, highlights, boxes, text boxes). Each annotation carries
//! its own appearance stream so it renders identically everywhere.

use crate::geometry::{Color, PageFrame, ViewRect};
use crate::util::{annot_subtype, page_annots, page_ids, pdf_string};
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

#[derive(Debug, Clone)]
pub enum Comment {
    /// A sticky note icon at a point, with popup text.
    Note { page: usize, x: f32, y: f32, text: String, color: Color },
    /// A translucent highlight over a region.
    Highlight { page: usize, rect: ViewRect, color: Color, text: String },
    /// A rectangle outline.
    Box { page: usize, rect: ViewRect, color: Color, text: String },
    /// Visible text in a box.
    TextBox { page: usize, rect: ViewRect, text: String, size: f32, color: Color },
}

/// A comment read back from a document.
#[derive(Debug, Clone)]
pub struct CommentInfo {
    pub page: usize,
    pub kind: String,
    pub author: String,
    pub text: String,
}

/// Annotation subtypes treated as user comments (links/widgets excluded).
const COMMENT_TYPES: &[&[u8]] = &[
    b"Text", b"Highlight", b"Underline", b"StrikeOut", b"Squiggly", b"Square", b"Circle",
    b"FreeText", b"Ink", b"Line", b"Polygon", b"PolyLine", b"Stamp", b"Caret", b"Popup",
];

pub fn add(bytes: &[u8], comments: &[Comment], author: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    for c in comments {
        let page = match c {
            Comment::Note { page, .. } | Comment::Highlight { page, .. } | Comment::Box { page, .. } | Comment::TextBox { page, .. } => *page,
        };
        let id = *ids.get(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
        let frame = PageFrame::of(&doc, id);
        let annot = build(&mut doc, &frame, c, author)?;
        let mut annot = annot;
        annot.set("P", id);
        let annot_id = doc.add_object(annot);
        let mut list = page_annots(&doc, id);
        list.push(Object::Reference(annot_id));
        doc.get_dictionary_mut(id)?.set("Annots", Object::Array(list));
    }
    save(&mut doc)
}

fn appearance(doc: &mut Document, w: f32, h: f32, ops: String, resources: Dictionary) -> ObjectId {
    let mut s = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Resources" => resources,
        },
        ops.into_bytes(),
    );
    let _ = s.compress();
    doc.add_object(s)
}

fn base(subtype: &str, rect: [f32; 4], color: Color, text: &str, author: &str) -> Dictionary {
    dictionary! {
        "Type" => "Annot",
        "Subtype" => subtype.to_string(),
        "Rect" => rect.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
        "C" => color.to_array(),
        "Contents" => Object::string_literal(text),
        "T" => Object::string_literal(author),
        "F" => 4, // Print
        "NM" => Object::string_literal(format!("amrpdf-{}", unique())),
    }
}

fn unique() -> u64 {
    let mut b = [0u8; 8];
    let _ = getrandom::fill(&mut b);
    u64::from_le_bytes(b)
}

fn build(doc: &mut Document, frame: &PageFrame, c: &Comment, author: &str) -> Result<Dictionary> {
    Ok(match c {
        Comment::Note { x, y, text, color, .. } => {
            let r = frame.rect_to_user(ViewRect::new(*x, *y, 20.0, 20.0));
            let mut d = base("Text", r, *color, text, author);
            d.set("Name", "Comment");
            d.set("Open", false);
            // Speech-bubble icon.
            let ops = format!(
                "{} {} {} rg 0 0 0 RG 0.8 w 1 6 m 1 19 l 19 19 l 19 6 l 9 6 l 4 1 l 5 6 l h B \
                 0.2 0.2 0.2 RG 4 15 m 16 15 l S 4 12 m 16 12 l S 4 9 m 12 9 l S",
                color.r, color.g, color.b
            );
            let ap = appearance(doc, 20.0, 20.0, ops, Dictionary::new());
            d.set("AP", dictionary! { "N" => ap });
            d
        }
        Comment::Highlight { rect, color, text, .. } => {
            let r = frame.rect_to_user(*rect);
            let mut d = base("Highlight", r, *color, text, author);
            d.set(
                "QuadPoints",
                vec![r[0], r[3], r[2], r[3], r[0], r[1], r[2], r[1]].into_iter().map(|v| Object::Real(v.into())).collect::<Vec<_>>(),
            );
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            let ops = format!("/GS gs {} {} {} rg 0 0 {w} {h} re f", color.r, color.g, color.b);
            let res = dictionary! { "ExtGState" => dictionary! { "GS" => dictionary! { "BM" => "Multiply", "ca" => 0.6 } } };
            let ap = appearance(doc, w, h, ops, res);
            d.set("AP", dictionary! { "N" => ap });
            d
        }
        Comment::Box { rect, color, text, .. } => {
            let r = frame.rect_to_user(*rect);
            let mut d = base("Square", r, *color, text, author);
            d.set("BS", dictionary! { "W" => 2 });
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            let ops = format!("{} {} {} RG 2 w 1 1 {} {} re S", color.r, color.g, color.b, w - 2.0, h - 2.0);
            let ap = appearance(doc, w, h, ops, Dictionary::new());
            d.set("AP", dictionary! { "N" => ap });
            d
        }
        Comment::TextBox { rect, text, size, color, .. } => {
            let r = frame.rect_to_user(*rect);
            let mut d = base("FreeText", r, *color, text, author);
            d.set("DA", Object::string_literal(format!("/Helv {size} Tf {} {} {} rg", color.r, color.g, color.b)));
            let (w, h) = (r[2] - r[0], r[3] - r[1]);
            let mut ops = format!("1 1 0.85 rg 0 0 {w} {h} re f 0.5 0.5 0.5 RG 0.75 w 0.5 0.5 {} {} re S ", w - 1.0, h - 1.0);
            ops.push_str(&format!("BT /Helv {size} Tf {} {} {} rg {} TL 3 {} Td ", color.r, color.g, color.b, size * 1.2, h - size - 2.0));
            for line in wrap(text, w - 6.0, *size) {
                ops.push_str(&format!("{} Tj T* ", pdf_string(&line)));
            }
            ops.push_str("ET");
            let res = dictionary! { "Font" => dictionary! { "Helv" => crate::util::standard_font("Helvetica") } };
            let ap = appearance(doc, w, h, ops, res);
            d.set("AP", dictionary! { "N" => ap });
            d
        }
    })
}

/// Greedy word wrap using approximate Helvetica metrics.
pub(crate) fn wrap(text: &str, width: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for para in text.lines() {
        let mut cur = String::new();
        for word in para.split_whitespace() {
            let candidate = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
            if crate::util::approx_text_width(&candidate, size) > width && !cur.is_empty() {
                lines.push(std::mem::take(&mut cur));
                cur = word.to_string();
            } else {
                cur = candidate;
            }
        }
        lines.push(cur);
    }
    lines
}

/// List user comments in the document.
pub fn list(bytes: &[u8]) -> Result<Vec<CommentInfo>> {
    let doc = load(bytes)?;
    let mut out = Vec::new();
    for (i, id) in page_ids(&doc).into_iter().enumerate() {
        for a in page_annots(&doc, id) {
            let kind = annot_subtype(&doc, &a);
            if !COMMENT_TYPES.contains(&kind.as_slice()) || kind == b"Popup" {
                continue;
            }
            let Ok((_, obj)) = doc.dereference(&a) else { continue };
            let Ok(d) = obj.as_dict() else { continue };
            let text = |k: &[u8]| {
                d.get(k).ok().and_then(|o| lopdf::decode_text_string(o).ok()).unwrap_or_default()
            };
            out.push(CommentInfo {
                page: i,
                kind: String::from_utf8_lossy(&kind).into_owned(),
                author: text(b"T"),
                text: text(b"Contents"),
            });
        }
    }
    Ok(out)
}

/// Remove all user comments (keeps links and form fields).
pub fn remove_all(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    for id in page_ids(&doc) {
        let annots = page_annots(&doc, id);
        let keep: Vec<Object> = annots
            .iter()
            .filter(|a| !COMMENT_TYPES.contains(&annot_subtype(&doc, a).as_slice()))
            .cloned()
            .collect();
        if keep.len() != annots.len() {
            doc.get_dictionary_mut(id)?.set("Annots", Object::Array(keep));
        }
    }
    doc.prune_objects();
    save(&mut doc)
}
