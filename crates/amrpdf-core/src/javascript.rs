//! "Use JavaScript": inspect, add and remove the scripts inside a PDF.
//!
//! Amr's PDF Editor never *executes* PDF JavaScript. Scripts are a common attack
//! vector, so this module only lets you see exactly what a file would run in
//! other readers, write your own document-level scripts, or strip them all.

use crate::util::{deref_dict, name_tree_entries, names_dict, page_ids, set_name_tree};
use crate::{load, save, Result};
use lopdf::{dictionary, Document, Object};

#[derive(Debug, Clone)]
pub struct Script {
    /// Where it lives: "document: <name>", "open action", "page 3 (open)", ...
    pub location: String,
    pub code: String,
}

fn js_code(doc: &Document, action: &Object) -> Option<String> {
    let d = deref_dict(doc, action)?;
    if d.get(b"S").and_then(Object::as_name).ok() != Some(b"JavaScript") && !d.has(b"JS") {
        return None;
    }
    let js = d.get(b"JS").ok()?;
    let (_, js) = doc.dereference(js).ok()?;
    match js {
        Object::Stream(s) => Some(String::from_utf8_lossy(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).into_owned()),
        other => lopdf::decode_text_string(other).ok().or_else(|| other.as_str().ok().map(|b| String::from_utf8_lossy(b).into_owned())),
    }
}

fn trigger_name(k: &[u8]) -> &'static str {
    match k {
        b"O" => "open",
        b"C" => "close",
        b"K" => "keystroke",
        b"F" => "format",
        b"V" => "validate",
        b"Calculate" => "calculate",
        b"WC" => "will close",
        b"WS" => "will save",
        b"DS" => "did save",
        b"WP" => "will print",
        b"DP" => "did print",
        b"U" => "mouse up",
        b"D" => "mouse down",
        b"E" => "enter",
        b"X" => "exit",
        _ => "event",
    }
}

/// Every script in the document.
pub fn list(bytes: &[u8]) -> Result<Vec<Script>> {
    let doc = load(bytes)?;
    let mut out = Vec::new();
    if let Ok(t) = names_dict(&doc).get(b"JavaScript") {
        for (name, v) in name_tree_entries(&doc, t) {
            if let Some(code) = js_code(&doc, &v) {
                out.push(Script { location: format!("document: {}", String::from_utf8_lossy(&name)), code });
            }
        }
    }
    if let Ok(cat) = doc.catalog() {
        if let Some(code) = cat.get(b"OpenAction").ok().and_then(|a| js_code(&doc, a)) {
            out.push(Script { location: "open action".into(), code });
        }
        if let Some(aa) = cat.get(b"AA").ok().and_then(|a| deref_dict(&doc, a)) {
            for (k, v) in aa.iter() {
                if let Some(code) = js_code(&doc, v) {
                    out.push(Script { location: format!("document ({})", trigger_name(k)), code });
                }
            }
        }
    }
    for (i, id) in page_ids(&doc).into_iter().enumerate() {
        if let Some(aa) = doc.get_dictionary(id).ok().and_then(|p| p.get(b"AA").ok()).and_then(|a| deref_dict(&doc, a)) {
            for (k, v) in aa.iter() {
                if let Some(code) = js_code(&doc, v) {
                    out.push(Script { location: format!("page {} ({})", i + 1, trigger_name(k)), code });
                }
            }
        }
        for a in crate::util::page_annots(&doc, id) {
            let Some(d) = deref_dict(&doc, &a) else { continue };
            let name = d.get(b"T").ok().and_then(|t| lopdf::decode_text_string(t).ok()).unwrap_or_else(|| "annotation".into());
            if let Some(code) = d.get(b"A").ok().and_then(|x| js_code(&doc, x)) {
                out.push(Script { location: format!("page {} field '{name}' (action)", i + 1), code });
            }
            if let Some(aa) = d.get(b"AA").ok().and_then(|x| deref_dict(&doc, x)) {
                for (k, v) in aa.iter() {
                    if let Some(code) = js_code(&doc, v) {
                        out.push(Script { location: format!("page {} field '{name}' ({})", i + 1, trigger_name(k)), code });
                    }
                }
            }
        }
    }
    Ok(out)
}

/// Add (or replace) a named document-level script.
pub fn set_document_script(bytes: &[u8], name: &str, code: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let action = doc.add_object(dictionary! { "S" => "JavaScript", "JS" => lopdf::text_string(code) });
    let mut entries = names_dict(&doc).get(b"JavaScript").ok().cloned().map(|t| name_tree_entries(&doc, &t)).unwrap_or_default();
    entries.retain(|(k, _)| k != name.as_bytes());
    entries.push((name.as_bytes().to_vec(), Object::Reference(action)));
    set_name_tree(&mut doc, b"JavaScript", entries)?;
    save(&mut doc)
}

/// Remove every script (same as the JavaScript part of privacy sanitizing).
pub fn remove_all(bytes: &[u8]) -> Result<Vec<u8>> {
    let opts = crate::privacy::SanitizeOptions { metadata: false, javascript: true, attachments: false };
    Ok(crate::privacy::sanitize(bytes, opts)?.0)
}
