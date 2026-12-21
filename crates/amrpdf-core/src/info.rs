//! Document properties and metadata editing.

use crate::{load, save, Result};
use lopdf::{Dictionary, Object};

#[derive(Debug, Clone, Default)]
pub struct DocInfo {
    pub version: String,
    pub pages: usize,
    pub file_size: usize,
    /// Entries of the `/Info` dictionary (Title, Author, Producer, ...).
    pub metadata: Vec<(String, String)>,
    pub has_xmp: bool,
    pub has_javascript: bool,
    pub has_attachments: bool,
    pub form_fields: usize,
    pub comments: usize,
}

impl DocInfo {
    /// Things a privacy-conscious user may want to know about.
    pub fn privacy_warnings(&self) -> Vec<String> {
        let mut w = Vec::new();
        for (k, v) in &self.metadata {
            if !v.is_empty() && matches!(k.as_str(), "Author" | "Creator" | "Producer" | "Title" | "Subject" | "Keywords") {
                w.push(format!("metadata '{k}' reveals: {v}"));
            }
        }
        if self.has_xmp {
            w.push("contains an XMP metadata packet".into());
        }
        if self.has_javascript {
            w.push("contains JavaScript".into());
        }
        if self.has_attachments {
            w.push("contains embedded file attachments".into());
        }
        w
    }
}

pub fn info(bytes: &[u8]) -> Result<DocInfo> {
    let doc = load(bytes)?;
    let mut i = DocInfo { version: doc.version.clone(), pages: doc.get_pages().len(), file_size: bytes.len(), ..Default::default() };
    if let Ok(dict) = doc.trailer.get(b"Info").and_then(|o| doc.dereference(o)).and_then(|(_, o)| o.as_dict()) {
        for (k, v) in dict.iter() {
            let v = doc.dereference(v).map(|(_, v)| v).unwrap_or(v);
            i.metadata.push((String::from_utf8_lossy(k).into_owned(), lopdf::decode_text_string(v).unwrap_or_default()));
        }
    }
    for obj in doc.objects.values() {
        let d = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        i.has_xmp |= d.has(b"Metadata");
        i.has_javascript |= d.has(b"JS") || d.has(b"JavaScript");
        i.has_attachments |= d.has(b"EmbeddedFiles") || d.get(b"Subtype").and_then(Object::as_name).map(|n| n == b"FileAttachment").unwrap_or(false);
    }
    i.form_fields = crate::forms::list(bytes).map(|f| f.len()).unwrap_or(0);
    i.comments = crate::annotate::list(bytes).map(|c| c.len()).unwrap_or(0);
    Ok(i)
}

/// Set (or with an empty value, remove) `/Info` entries such as Title.
pub fn set_metadata(bytes: &[u8], entries: &[(String, String)]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let mut dict = doc
        .trailer
        .get(b"Info")
        .and_then(|o| doc.dereference(o))
        .and_then(|(_, o)| o.as_dict().cloned())
        .unwrap_or_else(|_| Dictionary::new());
    for (k, v) in entries {
        if v.is_empty() {
            dict.remove(k.as_bytes());
        } else {
            dict.set(k.as_bytes().to_vec(), lopdf::text_string(v));
        }
    }
    let id = doc.add_object(dict);
    doc.trailer.set("Info", id);
    save(&mut doc)
}
