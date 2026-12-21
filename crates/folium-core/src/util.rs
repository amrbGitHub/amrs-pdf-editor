//! Low-level helpers shared by the feature modules.

use crate::geometry::inherited;
use crate::Result;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

/// All page ids in document order.
pub(crate) fn page_ids(doc: &Document) -> Vec<ObjectId> {
    doc.get_pages().into_values().collect()
}

/// Resolve the effective (possibly inherited, possibly indirect) resource
/// dictionary of a page into an owned dictionary.
pub(crate) fn effective_resources(doc: &Document, page: ObjectId) -> Dictionary {
    inherited(doc, page, b"Resources")
        .and_then(|o| doc.dereference(&o).ok().and_then(|(_, o)| o.as_dict().ok().cloned()))
        .unwrap_or_default()
}

/// Add a named resource (e.g. a font) to a page and return the name used.
/// The page receives its own inline copy of its resources, so shared
/// resource dictionaries of other pages are never modified.
pub(crate) fn add_resource(
    doc: &mut Document,
    page: ObjectId,
    category: &[u8],
    prefix: &str,
    value: Object,
) -> Result<String> {
    let mut resources = effective_resources(doc, page);
    let mut sub = match resources.get(category) {
        Ok(o) => doc
            .dereference(o)
            .ok()
            .and_then(|(_, o)| o.as_dict().ok().cloned())
            .unwrap_or_default(),
        Err(_) => Dictionary::new(),
    };
    let mut n = 1;
    let name = loop {
        let candidate = format!("{prefix}{n}");
        if !sub.has(candidate.as_bytes()) {
            break candidate;
        }
        n += 1;
    };
    sub.set(name.as_bytes().to_vec(), value);
    resources.set(category.to_vec(), Object::Dictionary(sub));
    doc.get_dictionary_mut(page)?.set("Resources", Object::Dictionary(resources));
    Ok(name)
}

/// Append drawing operators on top of a page's existing content. The
/// existing content is wrapped in `q ... Q` so that any graphics state it
/// leaves behind cannot distort what we draw.
pub(crate) fn append_content(doc: &mut Document, page: ObjectId, ops: &[u8]) -> Result<()> {
    let existing: Vec<Object> = match doc.get_dictionary(page)?.get(b"Contents") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(Object::Reference(r)) => match doc.get_object(*r)? {
            Object::Array(a) => a.clone(),
            _ => vec![Object::Reference(*r)],
        },
        _ => vec![],
    };
    let pre = doc.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let mut body = b"\nQ\n".to_vec();
    body.extend_from_slice(ops);
    let mut post = Stream::new(Dictionary::new(), body);
    let _ = post.compress();
    let post = doc.add_object(post);
    let mut contents = vec![Object::Reference(pre)];
    contents.extend(existing);
    contents.push(Object::Reference(post));
    doc.get_dictionary_mut(page)?.set("Contents", Object::Array(contents));
    Ok(())
}

/// A standard-14 font dictionary (no embedding needed).
pub(crate) fn standard_font(base: &str) -> Object {
    Object::Dictionary(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => base.to_string(),
        "Encoding" => "WinAnsiEncoding",
    })
}

/// Encode text as a PDF literal string in WinAnsi (Latin-1 subset).
pub(crate) fn pdf_string(text: &str) -> String {
    let mut out = String::from("(");
    for ch in text.chars() {
        match ch {
            '(' | ')' | '\\' => {
                out.push('\\');
                out.push(ch);
            }
            '\n' | '\r' => out.push(' '),
            c if (c as u32) < 0x20 => {}
            c if (c as u32) < 0x7f => out.push(c),
            c if (0xa0..=0xff).contains(&(c as u32)) => out.push_str(&format!("\\{:03o}", c as u32)),
            _ => out.push('?'),
        }
    }
    out.push(')');
    out
}

/// Approximate Helvetica text width (average glyph ~0.52 em).
pub(crate) fn approx_text_width(text: &str, size: f32) -> f32 {
    text.chars()
        .map(|c| match c {
            'i' | 'j' | 'l' | '.' | ',' | ':' | ';' | '!' | '|' | '\'' => 0.25,
            'f' | 't' | 'r' | ' ' | 'I' | '(' | ')' => 0.33,
            'm' | 'w' | 'M' | 'W' => 0.85,
            c if c.is_ascii_uppercase() => 0.67,
            c if c.is_ascii_digit() => 0.556,
            _ => 0.52,
        })
        .sum::<f32>()
        * size
}

pub(crate) fn fmt_matrix(m: [f32; 6]) -> String {
    format!("{} {} {} {} {} {} cm", m[0], m[1], m[2], m[3], m[4], m[5])
}

/// Build an 8-bit DeviceRGB image XObject compressed with Flate.
pub(crate) fn rgb_image_xobject(width: u32, height: u32, rgb: Vec<u8>) -> Stream {
    let mut s = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width as i64,
            "Height" => height as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
        },
        rgb,
    );
    let _ = s.compress();
    s
}

/// Build an image XObject that embeds JPEG data unchanged (DCTDecode).
pub(crate) fn jpeg_xobject(width: u32, height: u32, gray: bool, jpeg: Vec<u8>) -> Stream {
    let mut s = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width as i64,
            "Height" => height as i64,
            "ColorSpace" => if gray { "DeviceGray" } else { "DeviceRGB" },
            "BitsPerComponent" => 8,
            "Filter" => "DCTDecode",
        },
        jpeg,
    );
    s.allows_compression = false;
    s
}

/// Create a fresh single-page-tree document skeleton. Returns the document
/// and the id of its (empty) `/Pages` node.
pub(crate) fn new_document() -> (Document, ObjectId) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => Vec::<Object>::new(),
            "Count" => 0,
        }),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    doc.trailer.set("Root", catalog);
    (doc, pages_id)
}

/// Append a page dictionary to a flat page tree created by [`new_document`].
pub(crate) fn push_page(doc: &mut Document, pages_id: ObjectId, mut page: Dictionary) -> Result<ObjectId> {
    page.set("Type", "Page");
    page.set("Parent", pages_id);
    let id = doc.add_object(page);
    let pages = doc.get_dictionary_mut(pages_id)?;
    let kids = pages.get_mut(b"Kids")?.as_array_mut()?;
    kids.push(Object::Reference(id));
    let n = kids.len() as i64;
    pages.set("Count", n);
    Ok(id)
}

/// The raw entries (usually references) of a page's `/Annots` array.
pub(crate) fn page_annots(doc: &Document, page: ObjectId) -> Vec<Object> {
    doc.get_dictionary(page)
        .ok()
        .and_then(|p| p.get(b"Annots").ok())
        .and_then(|a| doc.dereference(a).ok())
        .and_then(|(_, a)| a.as_array().ok().cloned())
        .unwrap_or_default()
}

/// Subtype of an annotation entry (dereferencing it if needed).
pub(crate) fn annot_subtype(doc: &Document, entry: &Object) -> Vec<u8> {
    doc.dereference(entry)
        .ok()
        .and_then(|(_, o)| o.as_dict().ok())
        .and_then(|d| d.get(b"Subtype").ok())
        .and_then(|s| s.as_name().ok())
        .map(|s| s.to_vec())
        .unwrap_or_default()
}

/// Seconds since the Unix epoch.
pub(crate) fn now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Civil date-time (UTC) from Unix seconds: (y, m, d, hh, mm, ss).
pub(crate) fn civil(secs: i64) -> (i64, i64, i64, i64, i64, i64) {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, rem / 3600, rem % 3600 / 60, rem % 60)
}

/// A PDF date string such as `D:20261220143000Z`.
pub(crate) fn pdf_date(secs: i64) -> String {
    let (y, m, d, hh, mm, ss) = civil(secs);
    format!("D:{y:04}{m:02}{d:02}{hh:02}{mm:02}{ss:02}Z")
}

/// Resolve a dictionary entry that may be an indirect reference.
pub(crate) fn deref_dict(doc: &Document, obj: &Object) -> Option<Dictionary> {
    doc.dereference(obj).ok().and_then(|(_, o)| o.as_dict().ok().cloned())
}

/// Get the catalog's `/Names` dictionary as an owned copy.
pub(crate) fn names_dict(doc: &Document) -> Dictionary {
    doc.catalog().ok().and_then(|c| c.get(b"Names").ok()).and_then(|n| deref_dict(doc, n)).unwrap_or_default()
}

/// Flatten a name tree (`/Names` + `/Kids`) into (key, value) pairs.
pub(crate) fn name_tree_entries(doc: &Document, node: &Object) -> Vec<(Vec<u8>, Object)> {
    let mut out = Vec::new();
    let mut stack = vec![(node.clone(), 0u32)];
    while let Some((n, depth)) = stack.pop() {
        if depth > 32 {
            continue;
        }
        let Some(d) = deref_dict(doc, &n) else { continue };
        if let Ok(arr) = d.get(b"Names").and_then(|a| doc.dereference(a)).and_then(|(_, a)| a.as_array()) {
            for pair in arr.chunks(2) {
                if let [k, v] = pair {
                    if let Ok(k) = doc.dereference(k).and_then(|(_, k)| k.as_str()) {
                        out.push((k.to_vec(), v.clone()));
                    }
                }
            }
        }
        if let Ok(kids) = d.get(b"Kids").and_then(|a| doc.dereference(a)).and_then(|(_, a)| a.as_array()) {
            for k in kids {
                stack.push((k.clone(), depth + 1));
            }
        }
    }
    out
}

/// Replace a name tree in the catalog's `/Names` with a flat one.
pub(crate) fn set_name_tree(doc: &mut Document, tree: &[u8], mut entries: Vec<(Vec<u8>, Object)>) -> Result<()> {
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    let mut names = names_dict(doc);
    if entries.is_empty() {
        names.remove(tree);
    } else {
        let arr: Vec<Object> = entries
            .into_iter()
            .flat_map(|(k, v)| [Object::String(k, lopdf::StringFormat::Literal), v])
            .collect();
        names.set(tree.to_vec(), Object::Dictionary(dictionary! { "Names" => arr }));
    }
    let cat = doc.catalog_mut()?;
    if names.is_empty() {
        cat.remove(b"Names");
    } else {
        cat.set("Names", Object::Dictionary(names));
    }
    Ok(())
}
