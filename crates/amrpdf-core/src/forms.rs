//! "Prepare a form" / "Fill & Sign": read and fill interactive AcroForm
//! fields. Filled text fields get a generated appearance so the value is
//! visible in every viewer, including ones that ignore `NeedAppearances`.

use crate::util::pdf_string;
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    Checkbox,
    Radio,
    PushButton,
    Choice,
    Signature,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct Field {
    /// Fully qualified name (`parent.child`).
    pub name: String,
    pub kind: FieldKind,
    pub value: String,
    /// Allowed values for checkboxes, radios and choice fields.
    pub options: Vec<String>,
    pub read_only: bool,
    id: ObjectId,
}

fn text_of(o: &Object) -> String {
    match o {
        Object::Name(n) => String::from_utf8_lossy(n).into_owned(),
        other => lopdf::decode_text_string(other).unwrap_or_default(),
    }
}

/// List all terminal form fields.
pub fn list(bytes: &[u8]) -> Result<Vec<Field>> {
    let doc = load(bytes)?;
    Ok(collect(&doc))
}

fn collect(doc: &Document) -> Vec<Field> {
    let mut out = Vec::new();
    let Ok(form) = doc.catalog().and_then(|c| c.get(b"AcroForm")).and_then(|f| doc.dereference(f)) else {
        return out;
    };
    let Ok(form) = form.1.as_dict() else { return out };
    let fields = form.get(b"Fields").and_then(|f| doc.dereference(f)).and_then(|(_, f)| f.as_array().cloned()).unwrap_or_default();
    for f in fields {
        if let Ok(id) = f.as_reference() {
            walk(doc, id, String::new(), None, 0, &mut out);
        }
    }
    out
}

fn walk(doc: &Document, id: ObjectId, prefix: String, ft: Option<Vec<u8>>, depth: u32, out: &mut Vec<Field>) {
    if depth > 32 {
        return;
    }
    let Ok(d) = doc.get_dictionary(id) else { return };
    let name = match d.get(b"T").ok().map(text_of) {
        Some(t) if prefix.is_empty() => t,
        Some(t) => format!("{prefix}.{t}"),
        None => prefix.clone(),
    };
    let ft = d.get(b"FT").and_then(Object::as_name).map(|n| n.to_vec()).ok().or(ft);
    // Kids that have their own /T are sub-fields; kids without are widgets.
    let kids: Vec<ObjectId> = d
        .get(b"Kids")
        .and_then(Object::as_array)
        .map(|k| k.iter().filter_map(|o| o.as_reference().ok()).collect())
        .unwrap_or_default();
    let sub: Vec<ObjectId> = kids.iter().copied().filter(|k| doc.get_dictionary(*k).map(|kd| kd.has(b"T")).unwrap_or(false)).collect();
    if !sub.is_empty() {
        for k in sub {
            walk(doc, k, name.clone(), ft.clone(), depth + 1, out);
        }
        return;
    }
    let flags = d.get(b"Ff").and_then(Object::as_i64).unwrap_or(0);
    let kind = match ft.as_deref() {
        Some(b"Tx") => FieldKind::Text,
        Some(b"Btn") if flags & (1 << 16) != 0 => FieldKind::PushButton,
        Some(b"Btn") if flags & (1 << 15) != 0 => FieldKind::Radio,
        Some(b"Btn") => FieldKind::Checkbox,
        Some(b"Ch") => FieldKind::Choice,
        Some(b"Sig") => FieldKind::Signature,
        _ => FieldKind::Unknown,
    };
    let mut options = Vec::new();
    if matches!(kind, FieldKind::Checkbox | FieldKind::Radio) {
        let widgets = if kids.is_empty() { vec![id] } else { kids.clone() };
        for w in widgets {
            options.extend(on_states(doc, w));
        }
        options.push("Off".into());
        options.dedup();
    } else if kind == FieldKind::Choice {
        if let Ok(opts) = d.get(b"Opt").and_then(Object::as_array) {
            for o in opts {
                match o {
                    Object::Array(pair) if pair.len() == 2 => options.push(text_of(&pair[1])),
                    other => options.push(text_of(other)),
                }
            }
        }
    }
    out.push(Field {
        name,
        kind,
        value: d.get(b"V").map(text_of).unwrap_or_default(),
        options,
        read_only: flags & 1 != 0,
        id,
    });
}

fn on_states(doc: &Document, widget: ObjectId) -> Vec<String> {
    let Ok(w) = doc.get_dictionary(widget) else { return vec![] };
    let Ok(ap) = w.get(b"AP").and_then(|a| doc.dereference(a)).and_then(|(_, a)| a.as_dict()) else { return vec![] };
    let Ok(n) = ap.get(b"N").and_then(|n| doc.dereference(n)).and_then(|(_, n)| n.as_dict()) else { return vec![] };
    n.iter().map(|(k, _)| String::from_utf8_lossy(k).into_owned()).filter(|k| k != "Off").collect()
}

/// Fill fields by name. Checkboxes accept `true`/`yes`/`on` or a state name.
pub fn fill(bytes: &[u8], values: &[(String, String)]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let fields = collect(&doc);
    for (name, value) in values {
        let f = fields
            .iter()
            .find(|f| &f.name == name)
            .ok_or_else(|| Error::Other(format!("no form field named '{name}'")))?;
        match f.kind {
            FieldKind::Checkbox | FieldKind::Radio => {
                let on = f.options.iter().find(|o| *o != "Off").cloned().unwrap_or_else(|| "Yes".into());
                let state = match value.to_ascii_lowercase().as_str() {
                    "true" | "yes" | "on" | "1" | "x" => on,
                    "false" | "no" | "off" | "0" | "" => "Off".to_string(),
                    _ => value.clone(),
                };
                doc.get_dictionary_mut(f.id)?.set("V", Object::Name(state.clone().into_bytes()));
                for w in widgets(&doc, f.id) {
                    let has = on_states(&doc, w).contains(&state);
                    let s = if has { state.clone() } else { "Off".to_string() };
                    doc.get_dictionary_mut(w)?.set("AS", Object::Name(s.into_bytes()));
                }
            }
            FieldKind::Text | FieldKind::Choice => {
                doc.get_dictionary_mut(f.id)?.set("V", Object::string_literal(value.as_str()));
                for w in widgets(&doc, f.id) {
                    text_appearance(&mut doc, w, value)?;
                }
            }
            _ => return Err(Error::Other(format!("field '{name}' cannot be filled with text"))),
        }
    }
    if let Ok(form) = doc.catalog().and_then(|c| c.get(b"AcroForm")).cloned() {
        match form {
            Object::Reference(r) => doc.get_dictionary_mut(r)?.set("NeedAppearances", true),
            Object::Dictionary(_) => {
                if let Ok(Object::Dictionary(d)) = doc.catalog_mut()?.get_mut(b"AcroForm") {
                    d.set("NeedAppearances", true);
                }
            }
            _ => {}
        }
    }
    save(&mut doc)
}

fn widgets(doc: &Document, field: ObjectId) -> Vec<ObjectId> {
    let Ok(d) = doc.get_dictionary(field) else { return vec![] };
    match d.get(b"Kids").and_then(Object::as_array) {
        Ok(k) => k.iter().filter_map(|o| o.as_reference().ok()).collect(),
        Err(_) => vec![field],
    }
}

fn text_appearance(doc: &mut Document, widget: ObjectId, value: &str) -> Result<()> {
    let w = doc.get_dictionary(widget)?;
    let rect: Vec<f32> = w
        .get(b"Rect")
        .and_then(Object::as_array)
        .map(|a| a.iter().filter_map(|o| o.as_float().ok()).collect())
        .unwrap_or_default();
    if rect.len() != 4 {
        return Ok(());
    }
    let (bw, bh) = ((rect[2] - rect[0]).abs(), (rect[3] - rect[1]).abs());
    let da = w.get(b"DA").ok().map(text_of).unwrap_or_default();
    let requested = da
        .split_whitespace()
        .collect::<Vec<_>>()
        .windows(2)
        .find(|p| p[1] == "Tf")
        .and_then(|p| p[0].parse::<f32>().ok())
        .unwrap_or(0.0);
    let size = if requested > 0.0 { requested } else { (bh * 0.65).clamp(4.0, 12.0) };
    let baseline = ((bh - size) / 2.0 + size * 0.22).max(1.0);
    let ops = format!(
        "/Tx BMC q 1 1 {} {} re W n BT /Helv {size} Tf 0 g 2 {baseline} Td {} Tj ET Q EMC",
        bw - 2.0,
        bh - 2.0,
        pdf_string(value)
    );
    let mut s = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), bw.into(), bh.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "Helv" => crate::util::standard_font("Helvetica") } },
        },
        ops.into_bytes(),
    );
    let _ = s.compress();
    let ap = doc.add_object(s);
    let w = doc.get_dictionary_mut(widget)?;
    w.set("AP", Dictionary::from_iter(vec![("N", Object::Reference(ap))]));
    Ok(())
}

/// A form field to create ("Prepare a form").
#[derive(Debug, Clone, PartialEq)]
pub enum NewField {
    Text { multiline: bool },
    Checkbox,
    Dropdown(Vec<String>),
    /// An empty signature box, to be signed later with a certificate.
    Signature,
}

/// Make sure the catalog has an indirect `/AcroForm`; return its id.
pub(crate) fn ensure_acroform(doc: &mut Document) -> Result<ObjectId> {
    let existing = doc.catalog()?.get(b"AcroForm").ok().cloned();
    let id = match existing {
        Some(Object::Reference(r)) => r,
        Some(Object::Dictionary(d)) => doc.add_object(d),
        _ => doc.add_object(dictionary! { "Fields" => Vec::<Object>::new() }),
    };
    doc.catalog_mut()?.set("AcroForm", id);
    let form = doc.get_dictionary_mut(id)?;
    if !form.has(b"Fields") {
        form.set("Fields", Vec::<Object>::new());
    }
    if !form.has(b"DA") {
        form.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
    }
    if !form.has(b"DR") {
        form.set("DR", dictionary! { "Font" => dictionary! {
            "Helv" => crate::util::standard_font("Helvetica"),
            "ZaDb" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ZapfDingbats" },
        }});
    }
    Ok(id)
}

fn form_xobject(doc: &mut Document, w: f32, h: f32, ops: String) -> ObjectId {
    let mut s = Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), w.into(), h.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "Helv" => crate::util::standard_font("Helvetica") } } },
        ops.into_bytes(),
    );
    let _ = s.compress();
    doc.add_object(s)
}

/// Add an interactive field at a view-space rectangle.
pub fn add_field(bytes: &[u8], page: usize, rect: crate::ViewRect, name: &str, kind: NewField) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    if collect(&doc).iter().any(|f| f.name == name) {
        return Err(Error::Other(format!("a field named '{name}' already exists")));
    }
    let ids = crate::util::page_ids(&doc);
    let page_id = *ids.get(page).ok_or(Error::PageOutOfRange(page + 1, ids.len()))?;
    let r = crate::geometry::PageFrame::of(&doc, page_id).rect_to_user(rect);
    let (w, h) = (r[2] - r[0], r[3] - r[1]);
    let border = format!("0.6 0.6 0.6 RG 0.75 w 0.5 0.5 {} {} re S", w - 1.0, h - 1.0);
    let mut field = dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "T" => lopdf::text_string(name),
        "Rect" => r.iter().map(|v| Object::Real((*v).into())).collect::<Vec<_>>(),
        "P" => page_id, "F" => 4,
        "MK" => dictionary! { "BC" => vec![0.6.into(), 0.6.into(), 0.6.into()] },
        "DA" => Object::string_literal("/Helv 0 Tf 0 g"),
    };
    match &kind {
        NewField::Text { multiline } => {
            field.set("FT", "Tx");
            if *multiline {
                field.set("Ff", 1i64 << 12);
            }
            let ap = form_xobject(&mut doc, w, h, border);
            field.set("AP", dictionary! { "N" => ap });
        }
        NewField::Checkbox => {
            field.set("FT", "Btn");
            field.set("V", "Off");
            field.set("AS", "Off");
            let s = w.min(h);
            let check = format!("{border} 0 g {} w 1 J 1 j {} {} m {} {} l {} {} l S", s * 0.1, w * 0.2, h * 0.5, w * 0.42, h * 0.25, w * 0.8, h * 0.78);
            let on = form_xobject(&mut doc, w, h, check);
            let off = form_xobject(&mut doc, w, h, border.clone());
            field.set("AP", dictionary! { "N" => dictionary! { "Yes" => on, "Off" => off } });
            field.set("MK", dictionary! { "BC" => vec![0.6.into(), 0.6.into(), 0.6.into()], "CA" => Object::string_literal("4") });
        }
        NewField::Dropdown(options) => {
            field.set("FT", "Ch");
            field.set("Ff", 1i64 << 17);
            field.set("Opt", options.iter().map(|o| lopdf::text_string(o)).collect::<Vec<_>>());
            let ap = form_xobject(&mut doc, w, h, format!("{border} 0.4 g {} {} m {} {} l {} {} l f", w - 12.0, h * 0.6, w - 4.0, h * 0.6, w - 8.0, h * 0.35));
            field.set("AP", dictionary! { "N" => ap });
        }
        NewField::Signature => {
            field.set("FT", "Sig");
            let size = (h * 0.3).clamp(6.0, 10.0);
            let ap = form_xobject(&mut doc, w, h, format!("{border} 0.5 g BT /Helv {size} Tf 4 4 Td (Sign here) Tj ET"));
            field.set("AP", dictionary! { "N" => ap });
        }
    }
    let field_id = doc.add_object(field);
    let mut annots = crate::util::page_annots(&doc, page_id);
    annots.push(Object::Reference(field_id));
    doc.get_dictionary_mut(page_id)?.set("Annots", annots);
    let form = ensure_acroform(&mut doc)?;
    let form = doc.get_dictionary_mut(form)?;
    if let Ok(Object::Array(f)) = form.get_mut(b"Fields") {
        f.push(Object::Reference(field_id));
    }
    if matches!(kind, NewField::Signature) {
        form.set("SigFlags", 1);
    }
    save(&mut doc)
}

/// Remove a field (and its widgets) by name.
pub fn remove_field(bytes: &[u8], name: &str) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let f = collect(&doc).into_iter().find(|f| f.name == name).ok_or_else(|| Error::Other(format!("no form field named '{name}'")))?;
    let mut drop = widgets(&doc, f.id);
    drop.push(f.id);
    for page in crate::util::page_ids(&doc) {
        let a = crate::util::page_annots(&doc, page);
        let keep: Vec<Object> = a.iter().filter(|o| o.as_reference().map(|r| !drop.contains(&r)).unwrap_or(true)).cloned().collect();
        if keep.len() != a.len() {
            doc.get_dictionary_mut(page)?.set("Annots", keep);
        }
    }
    for obj in doc.objects.values_mut() {
        if let Ok(d) = obj.as_dict_mut() {
            for key in [b"Fields".as_slice(), b"Kids".as_slice()] {
                if let Ok(Object::Array(arr)) = d.get_mut(key) {
                    arr.retain(|o| o.as_reference().map(|r| !drop.contains(&r)).unwrap_or(true));
                }
            }
        }
    }
    doc.prune_objects();
    save(&mut doc)
}

/// Bake form fields (and optionally comments) into the page content so they
/// can no longer be changed. Hidden annotations are dropped.
pub fn flatten(bytes: &[u8], include_comments: bool) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    for page in crate::util::page_ids(&doc) {
        let annots = crate::util::page_annots(&doc, page);
        let mut keep = Vec::new();
        let mut ops = String::new();
        for a in annots {
            let Some(d) = crate::util::deref_dict(&doc, &a) else { continue };
            let sub = d.get(b"Subtype").and_then(Object::as_name).map(|s| s.to_vec()).unwrap_or_default();
            let is_widget = sub == b"Widget";
            let flatten_this = is_widget || (include_comments && !matches!(sub.as_slice(), b"Link" | b"Popup"));
            if !flatten_this {
                keep.push(a);
                continue;
            }
            let flags = d.get(b"F").and_then(Object::as_i64).unwrap_or(0);
            if flags & 2 != 0 {
                continue; // hidden
            }
            let Some(ap) = appearance_of(&doc, &d) else { continue };
            let rect: Vec<f32> = d.get(b"Rect").and_then(Object::as_array).map(|r| r.iter().filter_map(|o| o.as_float().ok()).collect()).unwrap_or_default();
            let bbox: Vec<f32> = doc
                .get_object(ap)
                .ok()
                .and_then(|o| o.as_stream().ok())
                .and_then(|s| s.dict.get(b"BBox").ok())
                .and_then(|b| b.as_array().ok())
                .map(|b| b.iter().filter_map(|o| o.as_float().ok()).collect())
                .unwrap_or_default();
            if rect.len() != 4 || bbox.len() != 4 {
                continue;
            }
            let (rx0, ry0) = (rect[0].min(rect[2]), rect[1].min(rect[3]));
            let (rw, rh) = ((rect[2] - rect[0]).abs(), (rect[3] - rect[1]).abs());
            let (bw, bh) = ((bbox[2] - bbox[0]).abs().max(0.01), (bbox[3] - bbox[1]).abs().max(0.01));
            let (sx, sy) = (rw / bw, rh / bh);
            let name = crate::util::add_resource(&mut doc, page, b"XObject", "FoX", Object::Reference(ap))?;
            ops.push_str(&format!("q {sx} 0 0 {sy} {} {} cm /{name} Do Q\n", rx0 - bbox[0].min(bbox[2]) * sx, ry0 - bbox[1].min(bbox[3]) * sy));
        }
        if !ops.is_empty() {
            crate::util::append_content(&mut doc, page, ops.as_bytes())?;
        }
        doc.get_dictionary_mut(page)?.set("Annots", keep);
    }
    doc.catalog_mut()?.remove(b"AcroForm");
    doc.prune_objects();
    save(&mut doc)
}

/// The normal appearance stream of an annotation, honouring `/AS`.
fn appearance_of(doc: &Document, annot: &Dictionary) -> Option<ObjectId> {
    let ap = crate::util::deref_dict(doc, annot.get(b"AP").ok()?)?;
    let n = ap.get(b"N").ok()?;
    match n {
        Object::Reference(r) if doc.get_object(*r).map(|o| o.as_stream().is_ok()).unwrap_or(false) => Some(*r),
        other => {
            let states = crate::util::deref_dict(doc, other)?;
            let state = annot.get(b"AS").and_then(Object::as_name).ok()?;
            states.get(state).ok()?.as_reference().ok()
        }
    }
}
