//! Combine files and organise pages: merge, split, extract, delete,
//! reorder, duplicate and rotate.
//!
//! Everything except rotation is built on [`assemble`], which constructs a
//! brand-new document from an arbitrary selection of pages taken from any
//! number of source documents.

use crate::geometry::inherited;
use crate::util::{new_document, page_ids, push_page};
use crate::{load, save, Error, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{BTreeMap, HashSet};

/// One page of the output: page `index` (0-based) of source `source`,
/// with an extra clockwise rotation in degrees (multiple of 90).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PageRef {
    pub source: usize,
    pub index: usize,
    pub rotate: i32,
}

impl PageRef {
    pub fn new(source: usize, index: usize) -> Self {
        PageRef { source, index, rotate: 0 }
    }
}

const INHERITABLE: [&[u8]; 4] = [b"Resources", b"MediaBox", b"CropBox", b"Rotate"];

/// Build a new PDF from `selection`, taking pages from `sources`.
pub fn assemble(sources: &[&[u8]], selection: &[PageRef]) -> Result<Vec<u8>> {
    // Load and renumber every source so their object ids don't collide.
    let mut docs: Vec<Document> = Vec::with_capacity(sources.len());
    let mut next_id = 1;
    for bytes in sources {
        let mut d = load(bytes)?;
        d.renumber_objects_with(next_id);
        next_id = d.max_id + 1;
        docs.push(d);
    }

    let (mut out, pages_id) = new_document();
    // Move the skeleton out of the way of the sources' id ranges.
    let skeleton: Vec<(ObjectId, Object)> = std::mem::take(&mut out.objects).into_iter().collect();
    out.max_id = next_id + 8;
    let mut remap = BTreeMap::new();
    for (old, obj) in skeleton {
        let new = out.new_object_id();
        remap.insert(old, new);
        out.objects.insert(new, obj);
    }
    let pages_id = remap[&pages_id];
    let catalog_id = out.new_object_id();
    let catalog = Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Catalog".to_vec())),
        ("Pages", Object::Reference(pages_id)),
    ]);
    out.objects.retain(|_, o| !o.as_dict().map(|d| d.has_type(b"Catalog")).unwrap_or(false));
    out.objects.insert(catalog_id, Object::Dictionary(catalog));
    out.trailer.set("Root", catalog_id);

    let mut all_fields: Vec<Object> = Vec::new();
    let mut acroform_extra: Option<Dictionary> = None;
    let mut page_lists: Vec<Vec<ObjectId>> = Vec::new();

    for doc in &docs {
        let ids = page_ids(doc);
        let skip: HashSet<ObjectId> = doc
            .objects
            .iter()
            .filter(|(_, o)| {
                o.as_dict().map(|d| d.has_type(b"Catalog") || d.has_type(b"Pages")).unwrap_or(false)
            })
            .map(|(id, _)| *id)
            .collect();
        // Interactive form fields of every source are combined.
        if let Ok(form) = doc
            .catalog()
            .and_then(|c| c.get(b"AcroForm"))
            .and_then(|o| doc.dereference(o).map(|(_, o)| o.clone()))
            .and_then(|o| o.as_dict().cloned())
        {
            if let Ok(fields) = form.get(b"Fields").and_then(|f| doc.dereference(f)).and_then(|(_, f)| f.as_array().cloned()) {
                all_fields.extend(fields);
            }
            if acroform_extra.is_none() {
                acroform_extra = Some(form);
            }
        }
        for (id, obj) in &doc.objects {
            if !skip.contains(id) {
                out.objects.insert(*id, obj.clone());
            }
        }
        page_lists.push(ids);
    }

    let mut used: HashSet<ObjectId> = HashSet::new();
    for sel in selection {
        let doc = docs.get(sel.source).ok_or_else(|| Error::Other(format!("no source #{}", sel.source)))?;
        let ids = &page_lists[sel.source];
        let id = *ids.get(sel.index).ok_or(Error::PageOutOfRange(sel.index + 1, ids.len()))?;
        let mut page = doc.get_dictionary(id)?.clone();
        for key in INHERITABLE {
            if !page.has(key) {
                if let Some(v) = inherited(doc, id, key) {
                    page.set(key.to_vec(), v);
                }
            }
        }
        if sel.rotate != 0 {
            let cur = page.get(b"Rotate").and_then(Object::as_i64).unwrap_or(0);
            page.set("Rotate", (cur + sel.rotate as i64).rem_euclid(360));
        }
        page.remove(b"Parent");
        if used.insert(id) {
            out.objects.remove(&id);
            page.set("Type", "Page");
            page.set("Parent", pages_id);
            out.objects.insert(id, Object::Dictionary(page));
            let pages = out.get_dictionary_mut(pages_id)?;
            let kids = pages.get_mut(b"Kids")?.as_array_mut()?;
            kids.push(Object::Reference(id));
            let n = kids.len() as i64;
            pages.set("Count", n);
        } else {
            // The same page used twice gets its own page object.
            push_page(&mut out, pages_id, page)?;
        }
    }

    if !all_fields.is_empty() {
        let mut form = acroform_extra.unwrap_or_default();
        form.set("Fields", Object::Array(all_fields));
        let form_id = out.add_object(form);
        out.get_dictionary_mut(catalog_id)?.set("AcroForm", form_id);
    }

    out.prune_objects();
    out.renumber_objects();
    save(&mut out)
}

/// Merge whole documents in order ("Combine files").
pub fn merge(sources: &[&[u8]]) -> Result<Vec<u8>> {
    let mut sel = Vec::new();
    for (s, bytes) in sources.iter().enumerate() {
        let n = crate::page_count(bytes)?;
        sel.extend((0..n).map(|i| PageRef::new(s, i)));
    }
    assemble(sources, &sel)
}

/// Keep only the given pages (0-based), in the given order.
pub fn extract(bytes: &[u8], pages: &[usize]) -> Result<Vec<u8>> {
    let sel: Vec<_> = pages.iter().map(|&i| PageRef::new(0, i)).collect();
    assemble(&[bytes], &sel)
}

/// Reorder pages: `order[i]` is the old index of new page `i`.
pub fn reorder(bytes: &[u8], order: &[usize]) -> Result<Vec<u8>> {
    extract(bytes, order)
}

/// Delete the given pages (0-based).
pub fn delete(bytes: &[u8], pages: &[usize]) -> Result<Vec<u8>> {
    let n = crate::page_count(bytes)?;
    let drop: HashSet<usize> = pages.iter().copied().collect();
    if let Some(&bad) = pages.iter().find(|&&p| p >= n) {
        return Err(Error::PageOutOfRange(bad + 1, n));
    }
    if drop.len() >= n {
        return Err(Error::Other("cannot delete every page of a document".into()));
    }
    let keep: Vec<usize> = (0..n).filter(|i| !drop.contains(i)).collect();
    extract(bytes, &keep)
}

/// Split into chunks of `every` pages.
pub fn split_every(bytes: &[u8], every: usize) -> Result<Vec<Vec<u8>>> {
    let n = crate::page_count(bytes)?;
    let every = every.max(1);
    (0..n)
        .step_by(every)
        .map(|start| extract(bytes, &(start..(start + every).min(n)).collect::<Vec<_>>()))
        .collect()
}

/// Rotate the given pages clockwise by `degrees` (multiple of 90), in place.
pub fn rotate(bytes: &[u8], pages: &[usize], degrees: i32) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    for &p in pages {
        let id = *ids.get(p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
        let cur = inherited(&doc, id, b"Rotate").and_then(|o| o.as_i64().ok()).unwrap_or(0);
        doc.get_dictionary_mut(id)?.set("Rotate", (cur + degrees as i64).rem_euclid(360));
    }
    save(&mut doc)
}

/// Insert a blank page (same size as its neighbour) before `at`.
pub fn insert_blank(bytes: &[u8], at: usize) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let reference = ids.get(at.min(ids.len().saturating_sub(1))).copied();
    let media = reference
        .and_then(|id| inherited(&doc, id, b"MediaBox"))
        .unwrap_or_else(|| Object::Array(vec![0.into(), 0.into(), 612.into(), 792.into()]));
    let blank = doc.add_object(Dictionary::from_iter(vec![
        ("Type", Object::Name(b"Page".to_vec())),
        ("MediaBox", media),
        ("Resources", Object::Dictionary(Dictionary::new())),
    ]));
    // Put the blank page at the end of a temp doc, then reorder.
    let root_pages = doc.catalog()?.get(b"Pages")?.as_reference()?;
    doc.get_dictionary_mut(blank)?.set("Parent", root_pages);
    let pages = doc.get_dictionary_mut(root_pages)?;
    let kids = pages.get_mut(b"Kids")?.as_array_mut()?;
    kids.push(Object::Reference(blank));
    let count = pages.get(b"Count").and_then(Object::as_i64).unwrap_or(0);
    pages.set("Count", count + 1);
    let tmp = save(&mut doc)?;
    let n = ids.len();
    let at = at.min(n);
    let mut order: Vec<usize> = (0..at).collect();
    order.push(n);
    order.extend(at..n);
    reorder(&tmp, &order)
}

/// Parse a human page-range list such as `1-3,5,8-` into 0-based indices.
/// `last` (or `end`) and open-ended ranges refer to the final page.
pub fn parse_ranges(spec: &str, page_count: usize) -> Result<Vec<usize>> {
    let bad = || Error::InvalidRange(spec.to_string());
    let num = |s: &str| -> Result<usize> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("last") || s.eq_ignore_ascii_case("end") {
            return Ok(page_count);
        }
        let n: usize = s.parse().map_err(|_| bad())?;
        if n == 0 || n > page_count {
            return Err(Error::PageOutOfRange(n, page_count));
        }
        Ok(n)
    };
    let mut out = Vec::new();
    for part in spec.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        if part.eq_ignore_ascii_case("all") {
            out.extend(0..page_count);
        } else if let Some((a, b)) = part.split_once('-') {
            let a = if a.trim().is_empty() { 1 } else { num(a)? };
            let b = if b.trim().is_empty() { page_count } else { num(b)? };
            if a <= b {
                out.extend(a - 1..b);
            } else {
                out.extend((b - 1..a).rev());
            }
        } else {
            out.push(num(part)? - 1);
        }
    }
    if out.is_empty() {
        return Err(bad());
    }
    Ok(out)
}
