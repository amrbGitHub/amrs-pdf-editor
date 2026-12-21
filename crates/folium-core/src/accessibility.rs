//! "Prepare for accessibility": check a document against the most important
//! accessibility requirements (PDF/UA, WCAG) and fix the ones that can be
//! fixed automatically.

use crate::util::{deref_dict, page_annots, page_ids};
use crate::{load, save, Result};
use lopdf::{dictionary, Object};

#[derive(Debug, Clone)]
pub struct Check {
    pub name: &'static str,
    pub passed: bool,
    pub detail: String,
    /// Can [`fix`] repair this?
    pub fixable: bool,
}

pub fn check(bytes: &[u8]) -> Result<Vec<Check>> {
    let doc = load(bytes)?;
    let cat = doc.catalog()?.clone();
    let mut out = Vec::new();
    let tagged = cat.has(b"StructTreeRoot")
        && cat.get(b"MarkInfo").ok().and_then(|m| deref_dict(&doc, m)).and_then(|m| m.get(b"Marked").and_then(Object::as_bool).ok()).unwrap_or(false);
    out.push(Check {
        name: "Tagged PDF",
        passed: tagged,
        detail: if tagged { "document has a structure tree".into() } else { "no structure tags: screen readers will guess the reading order".into() },
        fixable: false,
    });
    let lang = cat.get(b"Lang").ok().and_then(|l| lopdf::decode_text_string(l).ok()).unwrap_or_default();
    out.push(Check { name: "Document language", passed: !lang.is_empty(), detail: if lang.is_empty() { "not set".into() } else { lang }, fixable: true });
    let title = doc.trailer.get(b"Info").ok().and_then(|i| deref_dict(&doc, i)).and_then(|i| i.get(b"Title").ok().and_then(|t| lopdf::decode_text_string(t).ok())).unwrap_or_default();
    out.push(Check { name: "Title", passed: !title.trim().is_empty(), detail: if title.is_empty() { "not set".into() } else { title }, fixable: true });
    let display = cat
        .get(b"ViewerPreferences")
        .ok()
        .and_then(|v| deref_dict(&doc, v))
        .and_then(|v| v.get(b"DisplayDocTitle").and_then(Object::as_bool).ok())
        .unwrap_or(false);
    out.push(Check { name: "Show title in window", passed: display, detail: "readers should display the title, not the file name".into(), fixable: true });

    let texts = crate::text::extract(bytes, &[])?;
    let image_only: Vec<usize> = texts.iter().enumerate().filter(|(_, t)| t.trim().is_empty()).map(|(i, _)| i + 1).collect();
    out.push(Check {
        name: "Real text (not just images)",
        passed: image_only.is_empty(),
        detail: if image_only.is_empty() { "all pages contain text".into() } else { format!("pages without text (run OCR): {image_only:?}") },
        fixable: false,
    });

    let ids = page_ids(&doc);
    let mut no_tabs = 0;
    let mut fields_without_tooltip = Vec::new();
    let mut links_without_text = 0;
    for id in &ids {
        let annots = page_annots(&doc, *id);
        let page = doc.get_dictionary(*id)?;
        if !annots.is_empty() && page.get(b"Tabs").and_then(Object::as_name).ok() != Some(b"S") {
            no_tabs += 1;
        }
        for a in annots {
            let Some(d) = deref_dict(&doc, &a) else { continue };
            match d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"") {
                b"Widget" => {
                    let field = if d.has(b"T") { Some(d.clone()) } else { d.get(b"Parent").ok().and_then(|p| deref_dict(&doc, p)) };
                    if let Some(f) = field {
                        if !f.has(b"TU") {
                            fields_without_tooltip.push(f.get(b"T").ok().and_then(|t| lopdf::decode_text_string(t).ok()).unwrap_or_default());
                        }
                    }
                }
                b"Link" if !d.has(b"Contents") => links_without_text += 1,
                _ => {}
            }
        }
    }
    out.push(Check { name: "Tab order follows structure", passed: no_tabs == 0, detail: format!("{no_tabs} page(s) with interactive elements lack /Tabs /S"), fixable: true });
    out.push(Check {
        name: "Form fields have descriptions",
        passed: fields_without_tooltip.is_empty(),
        detail: if fields_without_tooltip.is_empty() { "ok".into() } else { format!("missing: {}", fields_without_tooltip.join(", ")) },
        fixable: true,
    });
    out.push(Check { name: "Links have alternate text", passed: links_without_text == 0, detail: format!("{links_without_text} link(s) without a description"), fixable: true });
    let has_outline = cat.has(b"Outlines");
    out.push(Check {
        name: "Bookmarks for long documents",
        passed: has_outline || ids.len() <= 20,
        detail: format!("{} pages, bookmarks: {}", ids.len(), if has_outline { "yes" } else { "no" }),
        fixable: false,
    });
    Ok(out)
}

/// Apply the automatic fixes. `lang` is a BCP 47 code such as `en-US`;
/// `title` is used when the document has none.
pub fn fix(bytes: &[u8], lang: &str, title: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    if !lang.is_empty() {
        doc.catalog_mut()?.set("Lang", lopdf::text_string(lang));
    }
    let mut prefs = doc.catalog()?.get(b"ViewerPreferences").ok().and_then(|v| deref_dict(&doc, v)).unwrap_or_default();
    prefs.set("DisplayDocTitle", true);
    doc.catalog_mut()?.set("ViewerPreferences", Object::Dictionary(prefs));
    let has_title = doc.trailer.get(b"Info").ok().and_then(|i| deref_dict(&doc, i)).map(|i| i.has(b"Title")).unwrap_or(false);
    if !has_title && !title.is_empty() {
        let mut info = doc.trailer.get(b"Info").ok().and_then(|i| deref_dict(&doc, i)).unwrap_or_default();
        info.set("Title", lopdf::text_string(title));
        let id = doc.add_object(info);
        doc.trailer.set("Info", id);
    }
    for id in page_ids(&doc) {
        let annots = page_annots(&doc, id);
        if !annots.is_empty() {
            doc.get_dictionary_mut(id)?.set("Tabs", "S");
        }
        for a in annots {
            let Ok(r) = a.as_reference() else { continue };
            let d = doc.get_dictionary(r)?.clone();
            match d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"") {
                b"Widget" => {
                    let target = if d.has(b"T") { Some(r) } else { d.get(b"Parent").and_then(Object::as_reference).ok() };
                    if let Some(t) = target {
                        let f = doc.get_dictionary_mut(t)?;
                        if !f.has(b"TU") {
                            let name = f.get(b"T").ok().and_then(|t| lopdf::decode_text_string(t).ok()).unwrap_or_default();
                            let readable = name.replace(['_', '.'], " ");
                            f.set("TU", lopdf::text_string(readable.trim()));
                        }
                    }
                }
                b"Link" if !d.has(b"Contents") => {
                    let desc = d
                        .get(b"A")
                        .ok()
                        .and_then(|a| deref_dict(&doc, a))
                        .and_then(|a| a.get(b"URI").ok().and_then(|u| lopdf::decode_text_string(u).ok()))
                        .map(|u| format!("Link to {u}"))
                        .unwrap_or_else(|| "Link".into());
                    doc.get_dictionary_mut(r)?.set("Contents", lopdf::text_string(&desc));
                }
                _ => {}
            }
        }
    }
    let _ = dictionary! {};
    save(&mut doc)
}
