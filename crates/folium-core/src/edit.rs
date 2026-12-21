//! "Edit a PDF": change existing text, crop pages, cover-and-retype, and
//! links.

use crate::geometry::{Color, PageFrame, ViewRect};
use crate::overlay::{self, Overlay};
use crate::util::{page_annots, page_ids};
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Object};

/// Replace text in place in the page content. Works for text drawn with
/// simple (single-byte) fonts, which covers most generated documents. Returns
/// the new file and how many occurrences were replaced. Text in fonts that do
/// not contain the replacement characters may render with fallbacks: use
/// [`retype`] for those.
pub fn replace_text(bytes: &[u8], find: &str, replace: &str, pages: &[usize]) -> Result<(Vec<u8>, usize)> {
    if find.is_empty() {
        return Err(Error::Other("search text is empty".into()));
    }
    let mut doc = load(bytes)?;
    let n = doc.get_pages().len();
    let targets: Vec<usize> = if pages.is_empty() { (0..n).collect() } else { pages.to_vec() };
    let mut count = 0;
    for p in targets {
        if p >= n {
            return Err(Error::PageOutOfRange(p + 1, n));
        }
        count += doc.replace_partial_text(p as u32 + 1, find, replace, Some("?")).unwrap_or(0);
    }
    Ok((save(&mut doc)?, count))
}

/// Cover an area with a background-coloured box and write new text in it.
/// This is the dependable way to "edit" text whose font cannot be reused.
pub fn retype(bytes: &[u8], page: usize, rect: ViewRect, text: &str, size: f32, color: Color, background: Color) -> Result<Vec<u8>> {
    overlay::apply(
        bytes,
        &[
            Overlay::Rect { page, rect, fill: Some(background), stroke: None, line_width: 0.0 },
            Overlay::Text { page, x: rect.x + 1.0, y: rect.y + (rect.h - size).max(0.0) / 2.0, text: text.into(), size, color, bold: false },
        ],
    )
}

/// Crop pages to a view-space rectangle (sets the `/CropBox`). Content
/// outside stays in the file; redact it if it must be removed.
pub fn crop(bytes: &[u8], pages: &[usize], rect: ViewRect) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let targets: Vec<usize> = if pages.is_empty() { (0..ids.len()).collect() } else { pages.to_vec() };
    for p in targets {
        let id = *ids.get(p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
        let frame = PageFrame::of(&doc, id);
        let r = frame.rect_to_user(rect);
        let arr: Vec<Object> = r.iter().map(|v| Object::Real((*v).into())).collect();
        doc.get_dictionary_mut(id)?.set("CropBox", arr);
    }
    save(&mut doc)
}

/// Where a link goes.
#[derive(Debug, Clone, PartialEq)]
pub enum LinkTarget {
    Url(String),
    /// 0-based page index in this document.
    Page(usize),
}

#[derive(Debug, Clone)]
pub struct LinkInfo {
    pub page: usize,
    pub rect: ViewRect,
    pub target: LinkTarget,
}

/// Add a clickable link over a view-space area.
pub fn add_link(bytes: &[u8], page: usize, rect: ViewRect, target: LinkTarget) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let id = *ids.get(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
    let r = PageFrame::of(&doc, id).rect_to_user(rect);
    let action = match &target {
        LinkTarget::Url(u) => dictionary! { "S" => "URI", "URI" => Object::string_literal(u.as_str()) },
        LinkTarget::Page(p) => {
            let dest = *ids.get(*p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
            dictionary! { "S" => "GoTo", "D" => vec![Object::Reference(dest), "Fit".into()] }
        }
    };
    let annot = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Link",
        "Rect" => r.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
        "Border" => vec![0.into(), 0.into(), 0.into()],
        "A" => action,
        "P" => id,
    });
    let mut list = page_annots(&doc, id);
    list.push(Object::Reference(annot));
    doc.get_dictionary_mut(id)?.set("Annots", list);
    save(&mut doc)
}

/// List links in the document.
pub fn list_links(bytes: &[u8]) -> Result<Vec<LinkInfo>> {
    let doc = load(bytes)?;
    let ids = page_ids(&doc);
    let mut out = Vec::new();
    for (i, id) in ids.iter().enumerate() {
        let frame = PageFrame::of(&doc, *id);
        for a in page_annots(&doc, *id) {
            let Some(d) = crate::util::deref_dict(&doc, &a) else { continue };
            if d.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
                continue;
            }
            let rect: Vec<f32> = d.get(b"Rect").and_then(Object::as_array).map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
            if rect.len() != 4 {
                continue;
            }
            let action = d.get(b"A").ok().and_then(|a| crate::util::deref_dict(&doc, a));
            let target = match action {
                Some(a) if a.get(b"S").and_then(Object::as_name).ok() == Some(b"URI") => {
                    LinkTarget::Url(a.get(b"URI").ok().and_then(|u| lopdf::decode_text_string(u).ok()).unwrap_or_default())
                }
                Some(a) => {
                    let dest = a.get(b"D").ok().and_then(|d| doc.dereference(d).ok()).and_then(|(_, d)| d.as_array().ok().and_then(|arr| arr.first().cloned()));
                    match dest.and_then(|d| d.as_reference().ok()).and_then(|r| ids.iter().position(|p| *p == r)) {
                        Some(p) => LinkTarget::Page(p),
                        None => continue,
                    }
                }
                None => continue,
            };
            out.push(LinkInfo { page: i, rect: frame.rect_to_view([rect[0], rect[1], rect[2], rect[3]]), target });
        }
    }
    Ok(out)
}
