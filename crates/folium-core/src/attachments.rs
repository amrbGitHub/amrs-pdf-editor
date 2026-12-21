//! "Add rich media" / attachments: embed any file (video, audio, a
//! spreadsheet, source data) in the PDF, list, extract and remove them.

use crate::util::{name_tree_entries, names_dict, page_annots, page_ids, set_name_tree};
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Document, Object, Stream};

#[derive(Debug, Clone)]
pub struct Attachment {
    pub name: String,
    pub size: usize,
    pub description: String,
    /// Page of the attachment icon, if it is attached to a page.
    pub page: Option<usize>,
}

fn mime_for(name: &str) -> &'static str {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "json" => "application/json",
        "xml" => "application/xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        _ => "application/octet-stream",
    }
}

fn filespec(doc: &mut Document, name: &str, data: &[u8], description: &str) -> lopdf::ObjectId {
    let mut ef = Stream::new(
        dictionary! {
            "Type" => "EmbeddedFile",
            "Subtype" => Object::Name(mime_for(name).replace('/', "#2F").into_bytes()),
            "Params" => dictionary! { "Size" => data.len() as i64, "ModDate" => Object::string_literal(crate::util::pdf_date(crate::util::now_secs())) },
        },
        data.to_vec(),
    );
    let _ = ef.compress();
    let ef_id = doc.add_object(ef);
    doc.add_object(dictionary! {
        "Type" => "Filespec",
        "F" => Object::string_literal(name),
        "UF" => lopdf::text_string(name),
        "Desc" => lopdf::text_string(description),
        "AFRelationship" => "Supplement",
        "EF" => dictionary! { "F" => ef_id, "UF" => ef_id },
    })
}

/// Embed a file at document level (shown in the attachments list of readers).
pub fn attach(bytes: &[u8], name: &str, data: &[u8], description: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let spec = filespec(&mut doc, name, data, description);
    let tree = names_dict(&doc).get(b"EmbeddedFiles").ok().cloned();
    let mut entries = tree.map(|t| name_tree_entries(&doc, &t)).unwrap_or_default();
    entries.retain(|(k, _)| k != name.as_bytes());
    entries.push((name.as_bytes().to_vec(), Object::Reference(spec)));
    set_name_tree(&mut doc, b"EmbeddedFiles", entries)?;
    save(&mut doc)
}

/// Attach a file to a spot on a page (a paperclip icon at view point x, y).
pub fn attach_to_page(bytes: &[u8], page: usize, x: f32, y: f32, name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let id = *ids.get(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
    let spec = filespec(&mut doc, name, data, name);
    let r = crate::geometry::PageFrame::of(&doc, id).rect_to_user(crate::ViewRect::new(x, y, 16.0, 20.0));
    let ap = doc.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 16.into(), 20.into()] },
        b"0.2 0.3 0.7 RG 1.5 w 5 4 m 5 15 l 8 18 11 18 11 15 c 11 6 l 9 4 8 4 8 6 c 8 14 l S".to_vec(),
    ));
    let annot = doc.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "FileAttachment",
        "Rect" => r.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
        "FS" => spec, "Contents" => lopdf::text_string(name), "Name" => "PushPin", "F" => 4, "P" => id,
        "AP" => dictionary! { "N" => ap },
    });
    let mut list = page_annots(&doc, id);
    list.push(Object::Reference(annot));
    doc.get_dictionary_mut(id)?.set("Annots", list);
    save(&mut doc)
}

fn spec_data(doc: &Document, spec: &Object) -> Option<(String, Vec<u8>, String)> {
    let d = crate::util::deref_dict(doc, spec)?;
    let name = d.get(b"UF").or_else(|_| d.get(b"F")).ok().and_then(|n| lopdf::decode_text_string(n).ok()).unwrap_or_default();
    let desc = d.get(b"Desc").ok().and_then(|n| lopdf::decode_text_string(n).ok()).unwrap_or_default();
    let ef = crate::util::deref_dict(doc, d.get(b"EF").ok()?)?;
    let stream_ref = ef.get(b"F").or_else(|_| ef.get(b"UF")).ok()?;
    let (_, s) = doc.dereference(stream_ref).ok()?;
    let s = s.as_stream().ok()?;
    let data = s.decompressed_content().unwrap_or_else(|_| s.content.clone());
    Some((name, data, desc))
}

fn all_specs(doc: &Document) -> Vec<(Option<usize>, Object)> {
    let mut out = Vec::new();
    if let Ok(t) = names_dict(doc).get(b"EmbeddedFiles") {
        out.extend(name_tree_entries(doc, t).into_iter().map(|(_, v)| (None, v)));
    }
    for (i, id) in page_ids(doc).into_iter().enumerate() {
        for a in page_annots(doc, id) {
            if let Some(d) = crate::util::deref_dict(doc, &a) {
                if d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"FileAttachment") {
                    if let Ok(fs) = d.get(b"FS") {
                        out.push((Some(i), fs.clone()));
                    }
                }
            }
        }
    }
    out
}

pub fn list(bytes: &[u8]) -> Result<Vec<Attachment>> {
    let doc = load(bytes)?;
    Ok(all_specs(&doc)
        .into_iter()
        .filter_map(|(page, s)| spec_data(&doc, &s).map(|(name, data, description)| Attachment { name, size: data.len(), description, page }))
        .collect())
}

/// Get the bytes of an attachment by name.
pub fn extract(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    let doc = load(bytes)?;
    all_specs(&doc)
        .into_iter()
        .filter_map(|(_, s)| spec_data(&doc, &s))
        .find(|(n, _, _)| n == name)
        .map(|(_, d, _)| d)
        .ok_or_else(|| Error::Other(format!("no attachment named '{name}'")))
}

/// Remove an attachment (document-level and page icons) by name.
pub fn remove(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    if let Ok(t) = names_dict(&doc).get(b"EmbeddedFiles").cloned() {
        let entries: Vec<_> = name_tree_entries(&doc, &t)
            .into_iter()
            .filter(|(_, v)| spec_data(&doc, v).map(|(n, _, _)| n != name).unwrap_or(true))
            .collect();
        set_name_tree(&mut doc, b"EmbeddedFiles", entries)?;
    }
    for id in page_ids(&doc) {
        let annots = page_annots(&doc, id);
        let keep: Vec<Object> = annots
            .iter()
            .filter(|a| {
                let Some(d) = crate::util::deref_dict(&doc, a) else { return true };
                let is_att = d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"FileAttachment");
                !(is_att && d.get(b"FS").ok().and_then(|fs| spec_data(&doc, fs)).map(|(n, _, _)| n == name).unwrap_or(false))
            })
            .cloned()
            .collect();
        if keep.len() != annots.len() {
            doc.get_dictionary_mut(id)?.set("Annots", keep);
        }
    }
    doc.prune_objects();
    save(&mut doc)
}
