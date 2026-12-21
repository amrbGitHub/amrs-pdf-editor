//! "Use print production": preflight report (fonts, image resolution,
//! colour spaces, transparency, page boxes), trim/bleed boxes and printer's
//! crop marks.

use crate::geometry::{inherited, PageFrame, ViewRect};
use crate::util::{append_content, deref_dict, page_ids};
use crate::{load, save, Error, Result};
use lopdf::content::Content;
use lopdf::{Document, Object, ObjectId};
use std::collections::BTreeSet;

#[derive(Debug, Clone)]
pub struct PageReport {
    pub page: usize,
    pub width_mm: f32,
    pub height_mm: f32,
    pub has_trim_box: bool,
    pub has_bleed_box: bool,
    /// (pixel width, pixel height, effective ppi) of each placed image.
    pub images: Vec<(u32, u32, f32)>,
}

#[derive(Debug, Clone, Default)]
pub struct Report {
    pub pages: Vec<PageReport>,
    pub fonts: Vec<(String, bool)>,
    pub color_spaces: BTreeSet<String>,
    pub spot_colors: BTreeSet<String>,
    pub transparency: bool,
    pub warnings: Vec<String>,
}

const MM: f32 = 25.4 / 72.0;

fn mul(a: [f32; 6], b: [f32; 6]) -> [f32; 6] {
    [
        a[0] * b[0] + a[1] * b[2],
        a[0] * b[1] + a[1] * b[3],
        a[2] * b[0] + a[3] * b[2],
        a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4],
        a[4] * b[1] + a[5] * b[3] + b[5],
    ]
}

fn color_space_name(doc: &Document, cs: &Object, out: &mut BTreeSet<String>, spots: &mut BTreeSet<String>) {
    match doc.dereference(cs).map(|(_, o)| o) {
        Ok(Object::Name(n)) => {
            out.insert(String::from_utf8_lossy(n).into_owned());
        }
        Ok(Object::Array(a)) => {
            if let Some(Object::Name(n)) = a.first() {
                let n = String::from_utf8_lossy(n).into_owned();
                if n == "Separation" {
                    if let Some(Object::Name(s)) = a.get(1) {
                        spots.insert(String::from_utf8_lossy(s).into_owned());
                    }
                } else if n == "DeviceN" {
                    if let Some(Object::Array(names)) = a.get(1) {
                        for s in names.iter().filter_map(|o| o.as_name().ok()) {
                            spots.insert(String::from_utf8_lossy(s).into_owned());
                        }
                    }
                }
                out.insert(n);
            }
        }
        _ => {}
    }
}

/// Image placements on a page: walks the content stream tracking the CTM.
fn page_images(doc: &Document, page: ObjectId) -> Vec<(u32, u32, f32)> {
    let res = crate::util::effective_resources(doc, page);
    let xobjs = res.get(b"XObject").ok().and_then(|x| deref_dict(doc, x)).unwrap_or_default();
    let content = doc.get_page_content(page);
    let Ok(content) = Content::decode(&content) else { return vec![] };
    let mut ctm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let mut stack = Vec::new();
    let mut out = Vec::new();
    for op in content.operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().unwrap_or(ctm),
            "cm" if op.operands.len() == 6 => {
                let m: Vec<f32> = op.operands.iter().map(|o| o.as_float().unwrap_or(0.0)).collect();
                ctm = mul([m[0], m[1], m[2], m[3], m[4], m[5]], ctm);
            }
            "Do" => {
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else { continue };
                let Some(Ok((_, Object::Stream(s)))) = xobjs.get(name).ok().map(|x| doc.dereference(x)) else { continue };
                if s.dict.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Image") {
                    continue;
                }
                let w = s.dict.get(b"Width").and_then(Object::as_i64).unwrap_or(0) as u32;
                let h = s.dict.get(b"Height").and_then(Object::as_i64).unwrap_or(0) as u32;
                let pw = (ctm[0] * ctm[0] + ctm[1] * ctm[1]).sqrt();
                let ph = (ctm[2] * ctm[2] + ctm[3] * ctm[3]).sqrt();
                let ppi = if pw > 0.0 && ph > 0.0 { (w as f32 / (pw / 72.0)).min(h as f32 / (ph / 72.0)) } else { 0.0 };
                out.push((w, h, ppi));
            }
            _ => {}
        }
    }
    out
}

/// Inspect a document for print.
pub fn preflight(bytes: &[u8]) -> Result<Report> {
    let doc = load(bytes)?;
    let mut r = Report::default();
    for (i, id) in page_ids(&doc).into_iter().enumerate() {
        let f = PageFrame::of(&doc, id);
        let images = page_images(&doc, id);
        for (w, h, ppi) in &images {
            if *ppi > 0.0 && *ppi < 150.0 {
                r.warnings.push(format!("page {}: {w}x{h} image prints at only {ppi:.0} ppi (300 recommended)", i + 1));
            }
        }
        r.pages.push(PageReport {
            page: i,
            width_mm: f.view_width() * MM,
            height_mm: f.view_height() * MM,
            has_trim_box: inherited(&doc, id, b"TrimBox").is_some(),
            has_bleed_box: inherited(&doc, id, b"BleedBox").is_some(),
            images,
        });
    }
    let mut fonts = std::collections::BTreeMap::new();
    for (_, name, embedded) in crate::pdfa::page_fonts(&doc) {
        *fonts.entry(name).or_insert(true) &= embedded;
    }
    for obj in doc.objects.values() {
        let d = match obj {
            Object::Dictionary(d) => d,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        if let Ok(cs) = d.get(b"ColorSpace") {
            if d.get(b"Subtype").and_then(Object::as_name).ok() == Some(b"Image") {
                color_space_name(&doc, cs, &mut r.color_spaces, &mut r.spot_colors);
            } else if let Some(map) = deref_dict(&doc, cs) {
                for (_, v) in map.iter() {
                    color_space_name(&doc, v, &mut r.color_spaces, &mut r.spot_colors);
                }
            }
        }
        if d.has(b"SMask") && d.get(b"SMask").and_then(Object::as_name).ok() != Some(b"None") {
            r.transparency = true;
        }
        for k in [b"ca".as_slice(), b"CA".as_slice()] {
            if d.get(k).and_then(Object::as_float).map(|v| v < 1.0).unwrap_or(false) {
                r.transparency = true;
            }
        }
    }
    r.fonts = fonts.into_iter().collect();
    for (f, e) in &r.fonts {
        if !e {
            r.warnings.push(format!("font '{f}' is not embedded"));
        }
    }
    if r.color_spaces.contains("DeviceRGB") {
        r.warnings.push("uses RGB colour: convert to CMYK for offset printing if your printer requires it".into());
    }
    if r.pages.iter().any(|p| !p.has_trim_box) {
        r.warnings.push("some pages have no trim box".into());
    }
    Ok(r)
}

/// Set trim box (view rect, or the visible page when `None`) and a bleed
/// box extending `bleed_mm` beyond it.
pub fn set_boxes(bytes: &[u8], pages: &[usize], trim: Option<ViewRect>, bleed_mm: f32) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let targets: Vec<usize> = if pages.is_empty() { (0..ids.len()).collect() } else { pages.to_vec() };
    for p in targets {
        let id = *ids.get(p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
        let f = PageFrame::of(&doc, id);
        let t = match trim {
            Some(r) => f.rect_to_user(r),
            None => [f.x0, f.y0, f.x1, f.y1],
        };
        let b = bleed_mm / MM;
        let media = inherited(&doc, id, b"MediaBox")
            .and_then(|m| m.as_array().ok().map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect::<Vec<f32>>()))
            .filter(|v| v.len() == 4)
            .unwrap_or(vec![t[0], t[1], t[2], t[3]]);
        let bleed = [(t[0] - b).max(media[0]), (t[1] - b).max(media[1]), (t[2] + b).min(media[2]), (t[3] + b).min(media[3])];
        let arr = |r: [f32; 4]| r.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>();
        let page = doc.get_dictionary_mut(id)?;
        page.set("TrimBox", arr(t));
        page.set("BleedBox", arr(bleed));
    }
    save(&mut doc)
}

/// Add crop marks around the trim box (or the visible page), enlarging the
/// media box to make room for them.
pub fn add_crop_marks(bytes: &[u8], bleed_mm: f32) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let bleed = bleed_mm / MM;
    let (mark, gap) = (18.0f32, 3.0f32.max(bleed));
    let margin = gap + mark + 6.0;
    for id in page_ids(&doc) {
        let f = PageFrame::of(&doc, id);
        let t = inherited(&doc, id, b"TrimBox")
            .and_then(|m| m.as_array().ok().map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect::<Vec<f32>>()))
            .filter(|v| v.len() == 4)
            .map(|v| [v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
            .unwrap_or([f.x0, f.y0, f.x1, f.y1]);
        let media = [t[0] - margin, t[1] - margin, t[2] + margin, t[3] + margin];
        let mut ops = String::from("q 0.25 w 1 1 1 1 K ");
        for (x, y, dx, dy) in [(t[0], t[1], -1.0, -1.0), (t[2], t[1], 1.0, -1.0), (t[0], t[3], -1.0, 1.0), (t[2], t[3], 1.0, 1.0)] {
            ops.push_str(&format!("{} {y} m {} {y} l S ", x + dx * gap, x + dx * (gap + mark)));
            ops.push_str(&format!("{x} {} m {x} {} l S ", y + dy * gap, y + dy * (gap + mark)));
        }
        ops.push_str("Q\n");
        append_content(&mut doc, id, ops.as_bytes())?;
        let arr = |r: [f32; 4]| r.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>();
        let page = doc.get_dictionary_mut(id)?;
        page.set("MediaBox", arr(media));
        page.remove(b"CropBox");
        page.set("TrimBox", arr(t));
        if !page.has(b"BleedBox") {
            page.set("BleedBox", arr([t[0] - bleed, t[1] - bleed, t[2] + bleed, t[3] + bleed]));
        }
    }
    save(&mut doc)
}
