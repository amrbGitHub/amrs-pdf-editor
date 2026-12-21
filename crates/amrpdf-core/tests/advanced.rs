//! Tests for the editing, signing, standards and workflow features.

use amrpdf_core::convert;
use amrpdf_core::edit::{self, LinkTarget};
use amrpdf_core::forms::{self, NewField};
use amrpdf_core::pages;
use amrpdf_core::render::Renderer;
use amrpdf_core::sign::{self, SignOptions, Signer};
use amrpdf_core::{accessibility, annotate, attachments, batch, export, index, javascript, pdfa, preflight, text, xfdf, Color, ViewRect};

fn doc(pages_text: &[&str]) -> Vec<u8> {
    let docs: Vec<Vec<u8>> = pages_text.iter().map(|t| convert::text_to_pdf(t, 12.0).unwrap()).collect();
    let refs: Vec<&[u8]> = docs.iter().map(|d| d.as_slice()).collect();
    pages::merge(&refs).unwrap()
}

fn page_text(b: &[u8], p: usize) -> String {
    text::extract(b, &[p]).unwrap().remove(0).trim().to_string()
}

#[test]
fn edit_existing_text() {
    let d = doc(&["Invoice total: 100 EUR", "Second page 100"]);
    let (out, n) = edit::replace_text(&d, "100", "250", &[0]).unwrap();
    assert_eq!(n, 1);
    assert_eq!(page_text(&out, 0), "Invoice total: 250 EUR");
    assert_eq!(page_text(&out, 1), "Second page 100");
    let retyped = edit::retype(&d, 0, ViewRect::new(50.0, 50.0, 200.0, 20.0), "Replaced", 12.0, Color::BLACK, Color::WHITE).unwrap();
    assert!(page_text(&retyped, 0).contains("Replaced"));
}

#[test]
fn crop_and_links() {
    let d = doc(&["a", "b"]);
    let cropped = edit::crop(&d, &[0], ViewRect::new(0.0, 0.0, 300.0, 400.0)).unwrap();
    assert_eq!(Renderer::new(cropped).unwrap().page_size(0).unwrap(), (300.0, 400.0));
    let l = edit::add_link(&d, 0, ViewRect::new(10.0, 10.0, 100.0, 20.0), LinkTarget::Url("https://example.org".into())).unwrap();
    let l = edit::add_link(&l, 0, ViewRect::new(10.0, 40.0, 100.0, 20.0), LinkTarget::Page(1)).unwrap();
    let links = edit::list_links(&l).unwrap();
    assert_eq!(links.len(), 2);
    assert_eq!(links[0].target, LinkTarget::Url("https://example.org".into()));
    assert_eq!(links[1].target, LinkTarget::Page(1));
    assert!((links[0].rect.x - 10.0).abs() < 0.1 && (links[0].rect.y - 10.0).abs() < 0.1);
}

#[test]
fn attachments_roundtrip() {
    let d = doc(&["with files"]);
    let a = attachments::attach(&d, "data.csv", b"a,b\n1,2\n", "source data").unwrap();
    let a = attachments::attach_to_page(&a, 0, 100.0, 100.0, "clip.mp4", &[0u8; 2048]).unwrap();
    let list = attachments::list(&a).unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(attachments::extract(&a, "data.csv").unwrap(), b"a,b\n1,2\n");
    assert_eq!(attachments::extract(&a, "clip.mp4").unwrap().len(), 2048);
    let r = attachments::remove(&a, "data.csv").unwrap();
    assert_eq!(attachments::list(&r).unwrap().len(), 1);
}

#[test]
fn javascript_list_add_remove() {
    let d = doc(&["js"]);
    let s = javascript::set_document_script(&d, "init", "app.alert('hi');").unwrap();
    let list = javascript::list(&s).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].location, "document: init");
    assert!(list[0].code.contains("app.alert"));
    assert!(javascript::list(&javascript::remove_all(&s).unwrap()).unwrap().is_empty());
}

#[test]
fn create_fill_and_flatten_form() {
    let d = doc(&["Application form"]);
    let f = forms::add_field(&d, 0, ViewRect::new(100.0, 100.0, 200.0, 20.0), "full_name", NewField::Text { multiline: false }).unwrap();
    let f = forms::add_field(&f, 0, ViewRect::new(100.0, 140.0, 14.0, 14.0), "agree", NewField::Checkbox).unwrap();
    let f = forms::add_field(&f, 0, ViewRect::new(100.0, 170.0, 120.0, 20.0), "country", NewField::Dropdown(vec!["NL".into(), "DE".into()])).unwrap();
    let f = forms::add_field(&f, 0, ViewRect::new(100.0, 200.0, 180.0, 50.0), "signature", NewField::Signature).unwrap();
    assert!(forms::add_field(&f, 0, ViewRect::new(0.0, 0.0, 10.0, 10.0), "agree", NewField::Checkbox).is_err());
    let fields = forms::list(&f).unwrap();
    assert_eq!(fields.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["full_name", "agree", "country", "signature"]);
    assert_eq!(fields[2].options, ["NL", "DE"]);
    let filled = forms::fill(&f, &[("full_name".into(), "Jane Doe".into()), ("agree".into(), "yes".into()), ("country".into(), "DE".into())]).unwrap();
    let flat = forms::flatten(&filled, false).unwrap();
    assert!(forms::list(&flat).unwrap().is_empty());
    // The filled value is now part of the page drawing.
    let empty_flat = forms::flatten(&f, false).unwrap();
    let a = Renderer::new(flat).unwrap().render(0, 1.0).unwrap();
    let b = Renderer::new(empty_flat).unwrap().render(0, 1.0).unwrap();
    assert_ne!(a.pixels, b.pixels, "flattened value is drawn on the page");
    let removed = forms::remove_field(&f, "country").unwrap();
    assert_eq!(forms::list(&removed).unwrap().len(), 3);
}

#[test]
fn xfdf_comment_exchange() {
    let d = doc(&["review me"]);
    let reviewed = annotate::add(
        &d,
        &[
            annotate::Comment::Note { page: 0, x: 50.0, y: 60.0, text: "Fix <this> & that".into(), color: Color::YELLOW },
            annotate::Comment::Highlight { page: 0, rect: ViewRect::new(50.0, 50.0, 80.0, 14.0), color: Color::YELLOW, text: "hl".into() },
        ],
        "Reviewer A",
    )
    .unwrap();
    let x = xfdf::export(&reviewed).unwrap();
    assert!(x.contains("<text ") && x.contains("Fix &lt;this&gt; &amp; that"));
    let (merged, added) = xfdf::import(&d, &x).unwrap();
    assert_eq!(added, 2);
    let list = annotate::list(&merged).unwrap();
    assert_eq!(list[0].text, "Fix <this> & that");
    assert_eq!(list[0].author, "Reviewer A");
    // Importing again adds nothing.
    assert_eq!(xfdf::import(&merged, &x).unwrap().1, 0);
}

#[test]
fn certificate_sign_and_verify() {
    let d = doc(&["Contract", "Page two"]);
    let signer = Signer::self_signed("Jane Doe", Some("jane@example.org"), 2).unwrap();
    // Round-trip through a .p12 file.
    let p12 = signer.to_pkcs12("pw").unwrap();
    let signer = Signer::from_pkcs12(&p12, "pw").unwrap();
    assert_eq!(signer.name, "Jane Doe");
    assert!(Signer::from_pkcs12(&p12, "wrong").is_err());

    let opts = SignOptions { reason: "I agree".into(), location: "Amsterdam".into(), rect: Some(ViewRect::new(300.0, 650.0, 220.0, 60.0)), ..Default::default() };
    let signed = sign::sign(&d, &signer, &opts).unwrap();
    assert!(signed.starts_with(&d), "incremental update keeps the original bytes");
    let v = sign::verify(&signed).unwrap();
    assert_eq!(v.len(), 1);
    assert!(v[0].valid, "{:?}", v[0].problem);
    assert!(!v[0].modified_after);
    assert!(v[0].self_signed);
    assert_eq!(v[0].signer, "Jane Doe");
    assert_eq!(v[0].reason, "I agree");
    // Still renders and keeps its text.
    assert_eq!(Renderer::new(signed.clone()).unwrap().page_count(), 2);
    assert_eq!(page_text(&signed, 0), "Contract");

    // Second signer: first signature stays valid but is marked as followed by changes.
    let other = Signer::self_signed("John Roe", None, 1).unwrap();
    let twice = sign::sign(&signed, &other, &SignOptions { page: 1, ..Default::default() }).unwrap();
    let v = sign::verify(&twice).unwrap();
    assert_eq!(v.len(), 2);
    assert!(v.iter().all(|s| s.valid), "{v:?}");
    assert_eq!(v.iter().filter(|s| s.modified_after).count(), 1);

    // Tampering breaks the signature.
    let mut bad = signed.clone();
    let pos = bad.windows(8).position(|w| w == b"Contract").unwrap_or(100);
    bad[pos] ^= 1;
    let v = sign::verify(&bad).unwrap_or_default();
    assert!(v.iter().all(|s| !s.valid));
}

#[test]
fn sign_prepared_signature_field() {
    let d = doc(&["Please sign"]);
    let f = forms::add_field(&d, 0, ViewRect::new(100.0, 600.0, 200.0, 50.0), "client", NewField::Signature).unwrap();
    assert_eq!(sign::unsigned_fields(&f).unwrap(), [("client".to_string(), 0)]);
    let s = Signer::self_signed("Client", None, 1).unwrap();
    let signed = sign::sign(&f, &s, &SignOptions { field: Some("client".into()), ..Default::default() }).unwrap();
    assert!(sign::unsigned_fields(&signed).unwrap().is_empty());
    let v = sign::verify(&signed).unwrap();
    assert!(v[0].valid && v[0].field == "client", "{v:?}");
}

#[test]
fn pdfa_conversion() {
    let d = javascript::set_document_script(&doc(&["archive me"]), "x", "1").unwrap();
    let issues = pdfa::check(&d).unwrap();
    assert!(issues.iter().any(|i| i.detail.contains("JavaScript")));
    assert!(issues.iter().any(|i| i.detail.contains("not embedded")));
    let (out, remaining) = pdfa::convert(&d, Default::default()).unwrap();
    assert!(remaining.iter().all(|i| i.detail.contains("not embedded")), "{remaining:?}");
    let (out2, remaining2) = pdfa::convert(&out, pdfa::PdfaOptions { rasterize_unembedded: true }).unwrap();
    assert!(remaining2.is_empty(), "{remaining2:?}");
    assert_eq!(Renderer::new(out2).unwrap().page_count(), 1);
    let icc = pdfa::srgb_icc();
    assert_eq!(u32::from_be_bytes(icc[0..4].try_into().unwrap()) as usize, icc.len());
    assert_eq!(&icc[36..40], b"acsp");
}

#[test]
fn accessibility_check_and_fix() {
    let d = forms::add_field(&doc(&["Accessible?"]), 0, ViewRect::new(50.0, 50.0, 100.0, 20.0), "first_name", NewField::Text { multiline: false }).unwrap();
    let before = accessibility::check(&d).unwrap();
    let failed = |c: &[accessibility::Check], n: &str| !c.iter().find(|x| x.name == n).unwrap().passed;
    assert!(failed(&before, "Document language"));
    assert!(failed(&before, "Form fields have descriptions"));
    let fixed = accessibility::fix(&d, "en-US", "My form").unwrap();
    let after = accessibility::check(&fixed).unwrap();
    for name in ["Document language", "Title", "Show title in window", "Tab order follows structure", "Form fields have descriptions"] {
        assert!(!failed(&after, name), "{name} still failing");
    }
}

#[test]
fn print_preflight_boxes_and_marks() {
    let mut png = Vec::new();
    image::RgbImage::from_pixel(100, 100, image::Rgb([1, 2, 3])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let d = convert::images_to_pdf(&[png], convert::PageSize::A4).unwrap();
    let r = preflight::preflight(&d).unwrap();
    assert_eq!(r.pages.len(), 1);
    assert!((r.pages[0].width_mm - 210.0).abs() < 1.0);
    assert!(r.pages[0].images[0].2 < 20.0, "a 100px image across a page is low resolution");
    assert!(r.warnings.iter().any(|w| w.contains("ppi")));
    let t = preflight::preflight(&doc(&["text"])).unwrap();
    assert_eq!(t.fonts.len(), 1);
    assert!(!t.fonts[0].1, "standard fonts are not embedded");
    let boxed = preflight::set_boxes(&d, &[], None, 3.0).unwrap();
    assert!(preflight::preflight(&boxed).unwrap().pages[0].has_trim_box);
    let marked = preflight::add_crop_marks(&boxed, 3.0).unwrap();
    let (w, _) = Renderer::new(marked).unwrap().page_size(0).unwrap();
    assert!(w > 595.0 + 40.0, "media box grew to fit marks: {w}");
}

#[test]
fn export_formats() {
    let d = doc(&["Hello Word export", "Page two text"]);
    let docx = export::to_docx(&d).unwrap();
    assert_eq!(&docx[..2], b"PK");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut z.by_name("word/document.xml").unwrap(), &mut xml).unwrap();
    assert!(xml.contains("Hello Word export") && xml.contains("Page two text"));
    let md = export::to_markdown(&d).unwrap();
    assert!(md.contains("Page two text"));
    let html = export::to_html(&d, "T", true).unwrap();
    assert!(html.contains("data:image/png;base64,") && html.contains("Hello Word export"));
    let pdf = export::markdown_to_pdf("# Title\n\nSome **bold** paragraph text.\n\n- item one\n- item two\n").unwrap();
    let t = page_text(&pdf, 0);
    assert!(t.contains("Title") && t.contains("item two"), "{t}");
}

#[test]
fn visual_compare_finds_changes() {
    let a = doc(&["The quick brown fox"]);
    let b = doc(&["The quick brown cat"]);
    assert_eq!(text::visual_compare(&a, 0, &a, 0, 50.0).unwrap().changed, 0.0);
    assert!(text::visual_compare(&a, 0, &b, 0, 50.0).unwrap().changed > 0.0);
}

#[test]
fn folder_search_index() {
    let dir = std::env::temp_dir().join(format!("amrpdf-index-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    std::fs::write(dir.join("one.pdf"), doc(&["alpha passport", "beta"])).unwrap();
    std::fs::write(dir.join("sub").join("two.pdf"), doc(&["gamma passport renewal"])).unwrap();
    let mut idx = index::Index::open(&dir);
    let s = idx.update().unwrap();
    assert_eq!((s.files, s.updated), (2, 2));
    let reopened = index::Index::open(&dir);
    assert_eq!(reopened.len(), 2);
    assert_eq!(reopened.search("passport").len(), 2);
    let hits = reopened.search("passport renewal");
    assert_eq!(hits.len(), 1);
    assert!(hits[0].file.ends_with("two.pdf"));
    let mut again = index::Index::open(&dir);
    assert_eq!(again.update().unwrap().updated, 0, "unchanged files are not re-read");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_actions() {
    let steps = batch::parse("# share\nsanitize\nwatermark DRAFT\nnumber\ncompress lossless\nprotect pw").unwrap();
    assert_eq!(steps.len(), 5);
    assert!(batch::parse("protect pw\nsanitize").is_err());
    assert!(batch::parse("explode").is_err());
    for p in batch::presets() {
        batch::parse(p.steps).unwrap();
    }
    assert_eq!(batch::preset("SHARE").unwrap().name, "Prepare for sharing");
    let out = batch::run(&doc(&["x", "y"]), &steps).unwrap();
    assert!(amrpdf_core::security::is_encrypted(&out));
    let t = text::extract(&amrpdf_core::security::unlock(&out, "pw").unwrap(), &[1]).unwrap().remove(0);
    assert!(t.contains("DRAFT") && t.contains("Page 2 of 2"), "{t}");
}

#[test]
fn ocr_with_built_in_models() {
    if !amrpdf_core::ocr::has_bundled_models() {
        eprintln!("skipping OCR test: built without bundled-models");
        return;
    }
    let ocr = amrpdf_core::ocr::Ocr::bundled().unwrap();
    // Simulate a scan: rasterise a text page into an image-only PDF.
    let page = doc(&["Passport number X12345678 issued in Amsterdam"]);
    let png = convert::export_images(&page, &[0], 200.0, convert::ExportFormat::Png).unwrap().remove(0);
    let scan = convert::images_to_pdf(&[png], convert::PageSize::Fit { dpi: 200.0 }).unwrap();
    assert_eq!(page_text(&scan, 0), "");
    let (out, words) = amrpdf_core::ocr::ocr_pdf(&scan, &ocr, &[], 200.0, false).unwrap();
    assert!(words >= 5, "{words}");
    let t = page_text(&out, 0).to_lowercase();
    assert!(t.contains("passport number x12345678"), "words of a line stay together: {t}");
    assert!(t.contains("amsterdam"), "{t}");
}

/// Set raw dictionary entries on the field named `name`.
fn tweak_field(bytes: &[u8], name: &str, entries: Vec<(&str, lopdf::Object)>) -> Vec<u8> {
    let mut d = lopdf::Document::load_mem(bytes).unwrap();
    let id = d
        .objects
        .iter()
        .find(|(_, o)| o.as_dict().ok().and_then(|d| d.get(b"T").ok()).is_some_and(|t| lopdf::decode_text_string(t).unwrap_or_default() == name))
        .map(|(id, _)| *id)
        .unwrap();
    let dict = d.get_dictionary_mut(id).unwrap();
    for (k, v) in entries {
        dict.set(k, v);
    }
    let mut out = Vec::new();
    d.save_to(&mut out).unwrap();
    out
}

/// The decoded appearance stream of the field named `name`.
fn appearance(bytes: &[u8], name: &str) -> String {
    let d = lopdf::Document::load_mem(bytes).unwrap();
    let w = d
        .objects
        .values()
        .filter_map(|o| o.as_dict().ok())
        .find(|o| o.get(b"T").ok().is_some_and(|t| lopdf::decode_text_string(t).unwrap_or_default() == name))
        .unwrap();
    let ap = w.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap().as_reference().unwrap();
    let s = d.get_object(ap).unwrap().as_stream().unwrap();
    String::from_utf8_lossy(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).into_owned()
}

#[test]
fn immigration_style_form() {
    use lopdf::Object;
    let d = doc(&["Application for a residence permit", "Page two"]);
    let f = forms::add_field(&d, 0, ViewRect::new(60.0, 100.0, 300.0, 20.0), "form1[0].#subform[0].Pt1Line1a_FamilyName[0]", NewField::Text { multiline: false }).unwrap();
    let f = forms::add_field(&f, 0, ViewRect::new(60.0, 140.0, 140.0, 20.0), "passport", NewField::Text { multiline: false }).unwrap();
    let f = forms::add_field(&f, 1, ViewRect::new(60.0, 100.0, 200.0, 60.0), "reason", NewField::Text { multiline: true }).unwrap();
    // A letter-by-letter box with 9 cells and a form-supplied tooltip.
    let f = tweak_field(&f, "passport", vec![("Ff", Object::Integer(1 << 24)), ("MaxLen", Object::Integer(9)), ("TU", Object::string_literal("Passport   number"))]);

    let fields = forms::list(&f).unwrap();
    assert_eq!(fields[0].label, "Pt1Line1a FamilyName", "cleaned-up name when there is no tooltip");
    assert_eq!(fields[1].label, "Passport number", "tooltip is the label");
    assert_eq!((fields[1].comb, fields[1].max_len), (Some(9), Some(9)));
    assert!(fields[2].multiline && !fields[0].multiline);
    // Widgets know their page and position, so the app can draw editors there.
    assert_eq!(fields[2].widgets[0].page, 1);
    let r = fields[0].widgets[0].rect;
    assert!((r.x - 60.0).abs() < 0.5 && (r.y - 100.0).abs() < 0.5 && (r.w - 300.0).abs() < 0.5 && (r.h - 20.0).abs() < 0.5, "{r:?}");
    assert_eq!(forms::form_type(&f).unwrap(), forms::FormType::AcroForm);

    let long = "I am moving to join my spouse, who has lived and worked here since 2019, and we intend to settle permanently.";
    let filled = forms::fill(
        &f,
        &[
            ("form1[0].#subform[0].Pt1Line1a_FamilyName[0]".into(), "Doe".into()),
            ("passport".into(), "NX4829173EXTRA".into()),
            ("reason".into(), long.into()),
        ],
    )
    .unwrap();
    let fields = forms::list(&filled).unwrap();
    assert_eq!(fields[1].value, "NX4829173", "value cut to the field's maximum length");
    // Comb: one character drawn per box.
    let comb = appearance(&filled, "passport");
    assert_eq!(comb.matches(" Tj").count(), 9, "{comb}");
    // Multi-line: the long answer wraps onto several lines, none cut off.
    let multi = appearance(&filled, "reason");
    let lines: Vec<&str> = multi.lines().filter(|l| l.contains(" Tj")).collect();
    assert!(lines.len() >= 3, "{multi}");
    let words: String = lines.iter().map(|l| &l[l.find('(').unwrap() + 1..l.rfind(')').unwrap()]).collect::<Vec<_>>().join(" ");
    assert_eq!(words, long);
}

#[test]
fn adobe_only_forms_are_detected() {
    use lopdf::Object;
    let d = doc(&["Please wait... If this message is not eventually replaced, your viewer cannot show this form."]);
    assert_eq!(forms::form_type(&d).unwrap(), forms::FormType::None);
    let with_xfa = |bytes: &[u8]| {
        let mut doc = lopdf::Document::load_mem(bytes).unwrap();
        let xfa = doc.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), b"<xdp:xdp/>".to_vec()));
        let form = match doc.catalog().unwrap().get(b"AcroForm").ok().cloned() {
            Some(Object::Reference(r)) => r,
            _ => {
                let r = doc.add_object(lopdf::dictionary! { "Fields" => Vec::<Object>::new() });
                doc.catalog_mut().unwrap().set("AcroForm", r);
                r
            }
        };
        doc.get_dictionary_mut(form).unwrap().set("XFA", xfa);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    };
    // XFA with no standard fields: only Adobe Reader can fill it.
    assert_eq!(forms::form_type(&with_xfa(&d)).unwrap(), forms::FormType::XfaOnly);
    // XFA plus standard fields: fillable, and the XFA copy is dropped on fill.
    let f = forms::add_field(&d, 0, ViewRect::new(60.0, 100.0, 200.0, 20.0), "name", NewField::Text { multiline: false }).unwrap();
    let hybrid = with_xfa(&f);
    assert_eq!(forms::form_type(&hybrid).unwrap(), forms::FormType::Hybrid);
    let filled = forms::fill(&hybrid, &[("name".into(), "Jane".into())]).unwrap();
    assert_eq!(forms::form_type(&filled).unwrap(), forms::FormType::AcroForm);
    assert_eq!(forms::list(&filled).unwrap()[0].value, "Jane");
}
