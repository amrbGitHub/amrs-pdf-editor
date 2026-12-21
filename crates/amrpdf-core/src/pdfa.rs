//! "Apply PDF standards": convert to and check PDF/A-2b, the ISO standard for
//! long-term archiving.
//!
//! Amr's PDF Editor fixes what can be fixed automatically: it adds an sRGB output
//! intent and XMP metadata with the PDF/A identification, removes JavaScript,
//! attachments and forbidden actions, and makes annotations printable. Fonts
//! that are not embedded cannot be embedded after the fact without the
//! original font files, so they are reported. With `rasterize_unembedded`,
//! the pages that use them are flattened to images instead.

use crate::util::{now_secs, page_ids, pdf_date};
use crate::{load, Result};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub rule: &'static str,
    pub detail: String,
}

impl std::fmt::Display for Issue {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.rule, self.detail)
    }
}

/// Fonts used on each page that are not embedded: (page index, font name).
pub(crate) fn unembedded_fonts(doc: &Document) -> Vec<(usize, String)> {
    page_fonts(doc).into_iter().filter(|(_, _, embedded)| !embedded).map(|(p, n, _)| (p, n)).collect()
}

/// Every font used on each page: (page index, font name, embedded?).
pub(crate) fn page_fonts(doc: &Document) -> Vec<(usize, String, bool)> {
    let mut out = Vec::new();
    for (i, page) in page_ids(doc).into_iter().enumerate() {
        let mut seen = BTreeSet::new();
        let mut stack: Vec<lopdf::Dictionary> = vec![crate::util::effective_resources(doc, page)];
        let mut depth = 0;
        while let Some(res) = stack.pop() {
            depth += 1;
            if depth > 200 {
                break;
            }
            if let Some(fonts) = res.get(b"Font").ok().and_then(|f| crate::util::deref_dict(doc, f)) {
                for (_, f) in fonts.iter() {
                    let Some(fd) = crate::util::deref_dict(doc, f) else { continue };
                    let (name, embedded) = font_status(doc, &fd);
                    if seen.insert(name.clone()) {
                        out.push((i, name, embedded));
                    }
                }
            }
            // Fonts used inside form XObjects too.
            if let Some(xobjs) = res.get(b"XObject").ok().and_then(|x| crate::util::deref_dict(doc, x)) {
                for (_, x) in xobjs.iter() {
                    if let Ok((_, Object::Stream(s))) = doc.dereference(x) {
                        if s.dict.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Form") {
                            if let Some(r) = s.dict.get(b"Resources").ok().and_then(|r| crate::util::deref_dict(doc, r)) {
                                stack.push(r);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

fn font_status(doc: &Document, font: &lopdf::Dictionary) -> (String, bool) {
    let name = font.get(b"BaseFont").and_then(Object::as_name).map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_else(|_| "(unnamed)".into());
    let sub = font.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
    if sub == b"Type3" {
        return (name, true); // drawn with ordinary graphics
    }
    let target = if sub == b"Type0" {
        let desc = font
            .get(b"DescendantFonts")
            .ok()
            .and_then(|d| doc.dereference(d).ok())
            .and_then(|(_, d)| d.as_array().ok().and_then(|a| a.first().cloned()))
            .and_then(|d| crate::util::deref_dict(doc, &d));
        match desc {
            Some(d) => d,
            None => return (name, false),
        }
    } else {
        font.clone()
    };
    let fd = target.get(b"FontDescriptor").ok().and_then(|d| crate::util::deref_dict(doc, d));
    let embedded = fd.map(|fd| fd.has(b"FontFile") || fd.has(b"FontFile2") || fd.has(b"FontFile3")).unwrap_or(false);
    (name, embedded)
}

fn has_xmp_pdfa(doc: &Document) -> bool {
    doc.catalog()
        .ok()
        .and_then(|c| c.get(b"Metadata").ok())
        .and_then(|m| doc.dereference(m).ok())
        .and_then(|(_, m)| m.as_stream().ok().map(|s| s.decompressed_content().unwrap_or_else(|_| s.content.clone())))
        .map(|x| String::from_utf8_lossy(&x).contains("pdfaid:part"))
        .unwrap_or(false)
}

/// Check a document against the main PDF/A-2b rules.
pub fn check(bytes: &[u8]) -> Result<Vec<Issue>> {
    let doc = load(bytes)?;
    let mut issues = Vec::new();
    if !has_xmp_pdfa(&doc) {
        issues.push(Issue { rule: "6.6.4", detail: "no XMP metadata identifying the file as PDF/A".into() });
    }
    if doc.catalog().map(|c| !c.has(b"OutputIntents")).unwrap_or(true) {
        issues.push(Issue { rule: "6.2.3", detail: "no output intent (colour profile)".into() });
    }
    if !doc.trailer.has(b"ID") {
        issues.push(Issue { rule: "6.1.3", detail: "file identifier (/ID) is missing".into() });
    }
    for (page, font) in unembedded_fonts(&doc) {
        issues.push(Issue { rule: "6.2.11.4", detail: format!("font '{font}' on page {} is not embedded", page + 1) });
    }
    let mut js = false;
    let mut files = false;
    let mut bad_actions = BTreeSet::new();
    let mut unprintable = 0;
    let mut lzw = false;
    for obj in doc.objects.values() {
        let d = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => {
                if s.filters().map(|f| f.iter().any(|f| *f == b"LZWDecode")).unwrap_or(false) {
                    lzw = true;
                }
                &s.dict
            }
            _ => continue,
        };
        js |= d.has(b"JS") || d.has(b"JavaScript");
        files |= d.has(b"EmbeddedFiles");
        if let Ok(s) = d.get(b"S").and_then(Object::as_name) {
            if matches!(s, b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"JavaScript" | b"Hide" | b"SetOCGState" | b"Rendition" | b"Trans" | b"GoTo3DView") {
                bad_actions.insert(String::from_utf8_lossy(s).into_owned());
            }
        }
        if d.get(b"Type").and_then(Object::as_name).ok() == Some(b"Annot") {
            let sub = d.get(b"Subtype").and_then(Object::as_name).unwrap_or(b"");
            let f = d.get(b"F").and_then(Object::as_i64).unwrap_or(0);
            if sub != b"Popup" && f & 4 == 0 {
                unprintable += 1;
            }
        }
    }
    if js {
        issues.push(Issue { rule: "6.6.1", detail: "contains JavaScript".into() });
    }
    if files {
        issues.push(Issue { rule: "6.8", detail: "contains embedded files".into() });
    }
    for a in bad_actions {
        issues.push(Issue { rule: "6.6.1", detail: format!("forbidden action type {a}") });
    }
    if unprintable > 0 {
        issues.push(Issue { rule: "6.3.2", detail: format!("{unprintable} annotation(s) without the Print flag") });
    }
    if lzw {
        issues.push(Issue { rule: "6.1.7.2", detail: "uses LZW compression".into() });
    }
    Ok(issues)
}

#[derive(Debug, Clone, Copy, Default)]
pub struct PdfaOptions {
    /// Flatten pages that use non-embedded fonts to images (their text is
    /// then no longer selectable; run OCR afterwards to restore it).
    pub rasterize_unembedded: bool,
}

/// Convert to PDF/A-2b. Returns the file and any issues that remain.
pub fn convert(bytes: &[u8], opts: PdfaOptions) -> Result<(Vec<u8>, Vec<Issue>)> {
    // Remove scripts and attachments.
    let (mut current, _) = crate::privacy::sanitize(bytes, crate::privacy::SanitizeOptions { metadata: false, javascript: true, attachments: true })?;
    if opts.rasterize_unembedded {
        let doc = load(&current)?;
        let pages: BTreeSet<usize> = unembedded_fonts(&doc).into_iter().map(|(p, _)| p).collect();
        if !pages.is_empty() {
            current = crate::redact::flatten_pages(&current, &pages.into_iter().collect::<Vec<_>>(), 200.0)?;
        }
    }
    let mut doc = load(&current)?;
    for obj in doc.objects.values_mut() {
        let d = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &mut s.dict,
            _ => continue,
        };
        if d.get(b"Type").and_then(Object::as_name).ok() == Some(b"Annot") && d.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Popup") {
            let f = d.get(b"F").and_then(Object::as_i64).unwrap_or(0);
            // Print on; Hidden, Invisible, NoView off.
            d.set("F", (f | 4) & !(1 | 2 | 32));
        }
        if let Ok(Object::Boolean(true)) = d.get(b"Interpolate") {
            d.set("Interpolate", false);
        }
        if let Ok(s) = d.get(b"S").and_then(Object::as_name) {
            if matches!(s, b"Launch" | b"Sound" | b"Movie" | b"ResetForm" | b"ImportData" | b"Hide" | b"SetOCGState" | b"Rendition" | b"Trans" | b"GoTo3DView") {
                d.set("S", "Named");
                d.set("N", "NoOp");
            }
        }
    }
    add_output_intent(&mut doc)?;
    add_xmp(&mut doc)?;
    if !doc.trailer.has(b"ID") {
        let mut id = [0u8; 16];
        let _ = getrandom::fill(&mut id);
        let s = Object::String(id.to_vec(), lopdf::StringFormat::Hexadecimal);
        doc.trailer.set("ID", vec![s.clone(), s]);
    }
    doc.version = "1.7".into();
    let mut out = Vec::new();
    // Classic (non-object-stream) writing is the most compatible for archives.
    doc.compress();
    doc.save_to(&mut out)?;
    let remaining = check(&out)?;
    Ok((out, remaining))
}

fn add_output_intent(doc: &mut Document) -> Result<()> {
    if doc.catalog()?.has(b"OutputIntents") {
        return Ok(());
    }
    let mut icc = Stream::new(dictionary! { "N" => 3 }, srgb_icc());
    let _ = icc.compress();
    let icc_id = doc.add_object(icc);
    let intent = doc.add_object(dictionary! {
        "Type" => "OutputIntent", "S" => "GTS_PDFA1",
        "OutputConditionIdentifier" => Object::string_literal("sRGB IEC61966-2.1"),
        "Info" => Object::string_literal("sRGB IEC61966-2.1"),
        "DestOutputProfile" => icc_id,
    });
    doc.catalog_mut()?.set("OutputIntents", vec![Object::Reference(intent)]);
    Ok(())
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

fn add_xmp(doc: &mut Document) -> Result<()> {
    let info = doc.trailer.get(b"Info").ok().and_then(|i| crate::util::deref_dict(doc, i)).unwrap_or_default();
    let get = |k: &[u8]| info.get(k).ok().and_then(|v| lopdf::decode_text_string(v).ok()).unwrap_or_default();
    let (title, author) = (get(b"Title"), get(b"Author"));
    let now = now_secs();
    let (y, m, d, hh, mm, ss) = crate::util::civil(now);
    let iso = format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z");
    let mut dc = String::new();
    if !title.is_empty() {
        dc.push_str(&format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>", xml_escape(&title)));
    }
    if !author.is_empty() {
        dc.push_str(&format!("<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>", xml_escape(&author)));
    }
    let xmp = format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
<rdf:Description rdf:about=\"\" xmlns:pdfaid=\"http://www.aiim.org/pdfa/ns/id/\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">\
<pdfaid:part>2</pdfaid:part><pdfaid:conformance>B</pdfaid:conformance><xmp:ModifyDate>{iso}</xmp:ModifyDate><xmp:MetadataDate>{iso}</xmp:MetadataDate><xmp:CreateDate>{iso}</xmp:CreateDate>\
<pdf:Producer>Amr's PDF Editor</pdf:Producer>{dc}</rdf:Description></rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
    );
    // XMP must be uncompressed so archives can read it without a PDF parser.
    let meta = doc.add_object(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp.into_bytes()).with_compression(false));
    doc.catalog_mut()?.set("Metadata", meta);
    // Keep the Info dictionary consistent with the XMP.
    let mut new_info = lopdf::Dictionary::new();
    if !title.is_empty() {
        new_info.set("Title", lopdf::text_string(&title));
    }
    if !author.is_empty() {
        new_info.set("Author", lopdf::text_string(&author));
    }
    new_info.set("Producer", Object::string_literal("Amr's PDF Editor"));
    new_info.set("CreationDate", Object::string_literal(pdf_date(now)));
    new_info.set("ModDate", Object::string_literal(pdf_date(now)));
    let info_id: ObjectId = doc.add_object(new_info);
    doc.trailer.set("Info", info_id);
    Ok(())
}

/// A minimal ICC v2 display profile for sRGB (D50-adapted primaries,
/// gamma 2.2), generated rather than shipped.
pub fn srgb_icc() -> Vec<u8> {
    fn s15(v: f64) -> [u8; 4] {
        ((v * 65536.0).round() as i32).to_be_bytes()
    }
    fn xyz(x: f64, y: f64, z: f64) -> Vec<u8> {
        let mut t = b"XYZ \0\0\0\0".to_vec();
        for v in [x, y, z] {
            t.extend_from_slice(&s15(v));
        }
        t
    }
    fn curv() -> Vec<u8> {
        let mut t = b"curv\0\0\0\0".to_vec();
        t.extend_from_slice(&1u32.to_be_bytes());
        t.extend_from_slice(&0x0233u16.to_be_bytes()); // gamma 2.2 (u8.8)
        t.extend_from_slice(&[0, 0]);
        t
    }
    fn desc(s: &str) -> Vec<u8> {
        let mut t = b"desc\0\0\0\0".to_vec();
        t.extend_from_slice(&(s.len() as u32 + 1).to_be_bytes());
        t.extend_from_slice(s.as_bytes());
        t.push(0);
        t.extend_from_slice(&[0; 8]); // unicode language + count
        t.extend_from_slice(&[0; 3]); // scriptcode code + count
        t.extend_from_slice(&[0; 67]);
        t
    }
    fn text(s: &str) -> Vec<u8> {
        let mut t = b"text\0\0\0\0".to_vec();
        t.extend_from_slice(s.as_bytes());
        t.push(0);
        t
    }
    let tags: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"desc", desc("sRGB IEC61966-2.1 (Amr's PDF Editor)")),
        (b"cprt", text("No copyright, use freely")),
        (b"wtpt", xyz(0.9642, 1.0, 0.8249)),
        (b"rXYZ", xyz(0.4361, 0.2225, 0.0139)),
        (b"gXYZ", xyz(0.3851, 0.7169, 0.0971)),
        (b"bXYZ", xyz(0.1431, 0.0606, 0.7141)),
        (b"rTRC", curv()),
        (b"gTRC", curv()),
        (b"bTRC", curv()),
    ];
    let table_len = 4 + 12 * tags.len();
    let mut offset = 128 + table_len;
    let mut table = (tags.len() as u32).to_be_bytes().to_vec();
    let mut data = Vec::new();
    for (sig, body) in &tags {
        while (offset + data.len()) % 4 != 0 {
            data.push(0);
        }
        let off = offset + data.len();
        table.extend_from_slice(*sig);
        table.extend_from_slice(&(off as u32).to_be_bytes());
        table.extend_from_slice(&(body.len() as u32).to_be_bytes());
        data.extend_from_slice(body);
    }
    offset += data.len();
    let mut h = Vec::with_capacity(128);
    h.extend_from_slice(&(offset as u32).to_be_bytes());
    h.extend_from_slice(b"none");
    h.extend_from_slice(&0x0210_0000u32.to_be_bytes());
    h.extend_from_slice(b"mntrRGB XYZ ");
    h.extend_from_slice(&[0x07, 0xea, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0]); // 2026-01-01
    h.extend_from_slice(b"acsp");
    h.extend_from_slice(&[0; 24]); // platform, flags, manufacturer, model, attributes
    h.extend_from_slice(&0u32.to_be_bytes()); // rendering intent
    for v in [0.9642, 1.0, 0.8249] {
        h.extend_from_slice(&s15(v));
    }
    h.extend_from_slice(&[0; 4]); // creator
    h.resize(128, 0);
    let mut out = h;
    out.extend(table);
    out.extend(data);
    out
}
