//! "Redact a PDF" — *true* redaction.
//!
//! Many tools "redact" by drawing a black box over text that is still in
//! the file and can be copied out. Amr's PDF Editor instead rasterises every affected
//! page, burns the boxes into the pixels, and replaces the page with that
//! image. Text, vector content, annotations and form data that were on the
//! page are gone from the file. Unaffected pages are left untouched.

use crate::geometry::ViewRect;
use crate::render::Renderer;
use crate::util::{page_ids, rgb_image_xobject};
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Object, Stream};
use std::collections::BTreeMap;

/// A region to black out: page index (0-based) and rect in view space.
#[derive(Debug, Clone, Copy)]
pub struct Redaction {
    pub page: usize,
    pub rect: ViewRect,
}

/// Apply redactions. `dpi` controls the resolution of the rasterised pages
/// (150 is a good default; 300 for small print).
pub fn redact(bytes: &[u8], redactions: &[Redaction], dpi: f32) -> Result<Vec<u8>> {
    if redactions.is_empty() {
        return Ok(bytes.to_vec());
    }
    let mut by_page: BTreeMap<usize, Vec<ViewRect>> = BTreeMap::new();
    for r in redactions {
        by_page.entry(r.page).or_default().push(r.rect);
    }
    let renderer = Renderer::new(bytes.to_vec())?;
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let scale = (dpi / 72.0).clamp(0.5, 8.0);

    for (page, rects) in by_page {
        let id = *ids.get(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
        let (vw, vh) = renderer.page_size(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
        let img = renderer.render(page, scale)?;
        let (w, h) = (img.width, img.height);
        let sx = w as f32 / vw;
        let sy = h as f32 / vh;
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for px in img.pixels.chunks_exact(4) {
            rgb.extend_from_slice(&px[..3]);
        }
        for r in rects {
            // Round outward so no partial pixel row survives.
            let x0 = ((r.x * sx).floor().max(0.0) as u32).min(w);
            let y0 = ((r.y * sy).floor().max(0.0) as u32).min(h);
            let x1 = (((r.x + r.w) * sx).ceil().max(0.0) as u32).min(w);
            let y1 = (((r.y + r.h) * sy).ceil().max(0.0) as u32).min(h);
            for y in y0..y1 {
                let row = (y * w * 3) as usize;
                rgb[row + (x0 * 3) as usize..row + (x1 * 3) as usize].fill(0);
            }
        }
        let image_id = doc.add_object(rgb_image_xobject(w, h, rgb));
        let content = format!("q {vw} 0 0 {vh} 0 0 cm /Redacted Do Q");
        let content_id = doc.add_object(Stream::new(lopdf::Dictionary::new(), content.into_bytes()));
        let parent = doc.get_dictionary(id)?.get(b"Parent")?.clone();
        let new_page = dictionary! {
            "Type" => "Page",
            "Parent" => parent,
            "MediaBox" => vec![0.into(), 0.into(), Object::Real(vw.into()), Object::Real(vh.into())],
            "Resources" => dictionary! { "XObject" => dictionary! { "Redacted" => image_id } },
            "Contents" => content_id,
        };
        doc.objects.insert(id, Object::Dictionary(new_page));
    }
    // Remove form fields whose widgets lived on redacted pages, and every
    // now-unreferenced object (old fonts, text streams, images).
    drop_orphan_fields(&mut doc);
    doc.prune_objects();
    doc.renumber_objects();
    save(&mut doc)
}

/// Flatten whole pages to images (no black boxes). Used by PDF/A conversion
/// for pages whose fonts cannot be embedded.
pub(crate) fn flatten_pages(bytes: &[u8], pages: &[usize], dpi: f32) -> Result<Vec<u8>> {
    let r: Vec<Redaction> = pages.iter().map(|&page| Redaction { page, rect: ViewRect::new(0.0, 0.0, 0.0, 0.0) }).collect();
    redact(bytes, &r, dpi)
}

/// Remove AcroForm fields whose widgets are no longer on any page.
fn drop_orphan_fields(doc: &mut lopdf::Document) {
    use std::collections::HashSet;
    let mut on_pages: HashSet<lopdf::ObjectId> = HashSet::new();
    for (_, p) in doc.get_pages() {
        for a in crate::util::page_annots(doc, p) {
            if let Ok(r) = a.as_reference() {
                on_pages.insert(r);
            }
        }
    }
    let Ok(form_obj) = doc.catalog().and_then(|c| c.get(b"AcroForm")).cloned() else { return };
    let form_id = form_obj.as_reference().ok();
    let fields = {
        let Ok((_, form)) = doc.dereference(&form_obj) else { return };
        let Ok(form) = form.as_dict() else { return };
        form.get(b"Fields").and_then(|f| doc.dereference(f)).and_then(|(_, f)| f.as_array().cloned()).unwrap_or_default()
    };
    fn alive(doc: &lopdf::Document, f: &Object, on_pages: &HashSet<lopdf::ObjectId>, depth: u32) -> bool {
        if depth > 32 {
            return false;
        }
        let Ok(id) = f.as_reference() else { return true };
        if on_pages.contains(&id) {
            return true;
        }
        let Ok(d) = doc.get_dictionary(id) else { return false };
        match d.get(b"Kids").and_then(|k| k.as_array()) {
            Ok(kids) => kids.iter().any(|k| alive(doc, k, on_pages, depth + 1)),
            Err(_) => false,
        }
    }
    let keep: Vec<Object> = fields.iter().filter(|f| alive(doc, f, &on_pages, 0)).cloned().collect();
    let target = match form_id {
        Some(id) => doc.get_dictionary_mut(id).ok(),
        None => doc.catalog_mut().ok().and_then(|c| c.get_mut(b"AcroForm").ok()).and_then(|o| o.as_dict_mut().ok()),
    };
    if let Some(form) = target {
        form.set("Fields", Object::Array(keep));
    }
}
