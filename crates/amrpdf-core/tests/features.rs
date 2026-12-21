//! End-to-end tests for every feature, using documents generated on the fly.

use amrpdf_core::annotate::{self, Comment};
use amrpdf_core::convert::{self, ExportFormat, PageSize};
use amrpdf_core::overlay::{self, Overlay, Position};
use amrpdf_core::pages::{self, PageRef};
use amrpdf_core::redact::{self, Redaction};
use amrpdf_core::render::Renderer;
use amrpdf_core::{forms, info, optimize, privacy, security, text, Color, Error, ViewRect};
use lopdf::{dictionary, Object};

fn doc(pages: &[&str]) -> Vec<u8> {
    let docs: Vec<Vec<u8>> = pages.iter().map(|t| convert::text_to_pdf(t, 12.0).unwrap()).collect();
    let refs: Vec<&[u8]> = docs.iter().map(|d| d.as_slice()).collect();
    pages::merge(&refs).unwrap()
}

fn page_texts(bytes: &[u8]) -> Vec<String> {
    text::extract(bytes, &[]).unwrap().into_iter().map(|t| t.trim().to_string()).collect()
}

#[test]
fn merge_extract_delete_reorder() {
    let d = doc(&["alpha", "bravo", "charlie"]);
    assert_eq!(page_texts(&d), ["alpha", "bravo", "charlie"]);
    assert_eq!(page_texts(&pages::extract(&d, &[2, 0]).unwrap()), ["charlie", "alpha"]);
    assert_eq!(page_texts(&pages::delete(&d, &[1]).unwrap()), ["alpha", "charlie"]);
    assert_eq!(page_texts(&pages::reorder(&d, &[1, 2, 0]).unwrap()), ["bravo", "charlie", "alpha"]);
    // Duplicate a page.
    let dup = pages::assemble(&[&d], &[PageRef::new(0, 0), PageRef::new(0, 0)]).unwrap();
    assert_eq!(page_texts(&dup), ["alpha", "alpha"]);
    assert!(pages::delete(&d, &[0, 1, 2]).is_err());
    let parts = pages::split_every(&d, 2).unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(page_texts(&parts[1]), ["charlie"]);
    let with_blank = pages::insert_blank(&d, 1).unwrap();
    assert_eq!(page_texts(&with_blank), ["alpha", "", "bravo", "charlie"]);
}

#[test]
fn page_ranges() {
    assert_eq!(pages::parse_ranges("1-3,5", 6).unwrap(), [0, 1, 2, 4]);
    assert_eq!(pages::parse_ranges("4-", 6).unwrap(), [3, 4, 5]);
    assert_eq!(pages::parse_ranges("3-1", 6).unwrap(), [2, 1, 0]);
    assert_eq!(pages::parse_ranges("last", 6).unwrap(), [5]);
    assert!(pages::parse_ranges("9", 6).is_err());
    assert!(pages::parse_ranges("x", 6).is_err());
}

#[test]
fn rotate_changes_rendered_orientation() {
    let d = doc(&["rotate me"]);
    let r = Renderer::new(d.clone()).unwrap();
    let (w, h) = r.page_size(0).unwrap();
    let rotated = pages::rotate(&d, &[0], 90).unwrap();
    let r2 = Renderer::new(rotated).unwrap();
    assert_eq!(r2.page_size(0).unwrap(), (h, w));
}

#[test]
fn render_produces_pixels() {
    let d = doc(&["Hello world"]);
    let r = Renderer::new(d).unwrap();
    let img = r.render(0, 1.0).unwrap();
    assert_eq!((img.width, img.height), (612, 792));
    assert!(img.pixels.chunks(4).any(|p| p[0] < 128), "some dark text pixels expected");
}

#[test]
fn protect_and_unlock_roundtrip() {
    let d = doc(&["top secret passport number"]);
    let locked = security::protect(&d, "hunter2", Some("owner"), security::Allow::default()).unwrap();
    assert!(security::is_encrypted(&locked));
    assert!(!String::from_utf8_lossy(&locked).contains("passport"));
    assert!(matches!(amrpdf_core::load(&locked), Err(Error::PasswordRequired)));
    assert!(security::open_with_password(&locked, "wrong").is_err());
    assert!(Renderer::with_password(locked.clone(), "hunter2").is_ok());
    let unlocked = security::unlock(&locked, "hunter2").unwrap();
    assert_eq!(page_texts(&unlocked), ["top secret passport number"]);
    // Owner password works too.
    assert!(security::unlock(&locked, "owner").is_ok());
}

#[test]
fn redaction_removes_text_from_file() {
    let d = doc(&["Passport 123456789", "public page"]);
    let out = redact::redact(&d, &[Redaction { page: 0, rect: ViewRect::new(40.0, 40.0, 300.0, 40.0) }], 100.0).unwrap();
    let t = page_texts(&out);
    assert_eq!(t[0], "", "redacted page must contain no extractable text");
    assert_eq!(t[1], "public page", "other pages are untouched");
    let raw = String::from_utf8_lossy(&lopdf_decompressed(&out)).to_string();
    assert!(!raw.contains("123456789"));
    // The box really is black in the rendered output.
    let img = Renderer::new(out).unwrap().render(0, 1.0).unwrap();
    let px = |x: u32, y: u32| &img.pixels[((y * img.width + x) * 4) as usize..][..3];
    assert_eq!(px(100, 60), [0, 0, 0]);
    assert_eq!(px(500, 700), [255, 255, 255]);
}

fn lopdf_decompressed(bytes: &[u8]) -> Vec<u8> {
    let mut d = lopdf::Document::load_mem(bytes).unwrap();
    d.decompress();
    let mut out = Vec::new();
    d.save_to(&mut out).unwrap();
    out
}

#[test]
fn overlays_text_stamp_ink_image() {
    let d = doc(&["form"]);
    let mut png = Vec::new();
    image::RgbaImage::from_pixel(10, 4, image::Rgba([0, 0, 255, 128]))
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    let out = overlay::apply(
        &d,
        &[
            Overlay::Text { page: 0, x: 100.0, y: 300.0, text: "Jane Doe".into(), size: 14.0, color: Color::BLUE, bold: false },
            Overlay::Stamp { page: 0, x: 400.0, y: 100.0, label: "APPROVED".into(), note: Some("2026-12-20".into()), color: Color::GREEN, scale: 1.0 },
            Overlay::Ink { page: 0, strokes: vec![vec![(100.0, 400.0), (150.0, 380.0), (200.0, 410.0)]], color: Color::BLACK, line_width: 2.0 },
            Overlay::Image { page: 0, rect: ViewRect::new(300.0, 500.0, 100.0, 40.0), data: png },
            Overlay::Rect { page: 0, rect: ViewRect::new(10.0, 10.0, 20.0, 20.0), fill: Some(Color::RED), stroke: None, line_width: 1.0 },
        ],
    )
    .unwrap();
    let t = page_texts(&out)[0].clone();
    assert!(t.contains("Jane Doe") && t.contains("APPROVED"), "{t}");
    let img = Renderer::new(out.clone()).unwrap().render(0, 1.0).unwrap();
    let px = |x: u32, y: u32| img.pixels[((y * img.width + x) * 4) as usize..][..3].to_vec();
    assert!(px(20, 20)[0] > 200 && px(20, 20)[1] < 60, "red box drawn at top-left: {:?}", px(20, 20));

    let wm = overlay::watermark(&d, "CONFIDENTIAL", Color::RED, 0.3, &[]).unwrap();
    assert!(page_texts(&wm)[0].contains("CONFIDENTIAL"));
    let numbered = overlay::page_numbers(&doc(&["a", "b"]), "Page {n} of {total}", Position::BottomCenter, 1, 10.0).unwrap();
    assert!(page_texts(&numbered)[1].contains("Page 2 of 2"));
}

#[test]
fn overlay_on_rotated_page_lands_in_view_position() {
    let d = pages::rotate(&doc(&["x"]), &[0], 90).unwrap();
    let out = overlay::apply(&d, &[Overlay::Rect { page: 0, rect: ViewRect::new(0.0, 0.0, 30.0, 30.0), fill: Some(Color::RED), stroke: None, line_width: 1.0 }]).unwrap();
    let img = Renderer::new(out).unwrap().render(0, 1.0).unwrap();
    assert_eq!(img.width, 792);
    let p = &img.pixels[((10 * img.width + 10) * 4) as usize..][..3];
    assert!(p[0] > 200 && p[1] < 60, "box should be at displayed top-left, got {p:?}");
}

#[test]
fn comments_add_list_remove() {
    let d = doc(&["review"]);
    let out = annotate::add(
        &d,
        &[
            Comment::Note { page: 0, x: 50.0, y: 50.0, text: "Check this".into(), color: Color::YELLOW },
            Comment::Highlight { page: 0, rect: ViewRect::new(50.0, 50.0, 100.0, 15.0), color: Color::YELLOW, text: String::new() },
            Comment::Box { page: 0, rect: ViewRect::new(60.0, 100.0, 100.0, 50.0), color: Color::RED, text: "box".into() },
            Comment::TextBox { page: 0, rect: ViewRect::new(60.0, 200.0, 150.0, 50.0), text: "Typed comment".into(), size: 10.0, color: Color::BLACK },
        ],
        "Reviewer",
    )
    .unwrap();
    let list = annotate::list(&out).unwrap();
    assert_eq!(list.len(), 4);
    assert_eq!(list[0].text, "Check this");
    assert_eq!(list[0].author, "Reviewer");
    assert!(annotate::list(&annotate::remove_all(&out).unwrap()).unwrap().is_empty());
}

#[test]
fn sanitize_strips_metadata_and_js() {
    let d = doc(&["private"]);
    let d = info::set_metadata(&d, &[("Author".into(), "Jane Doe".into()), ("Producer".into(), "ScanMaster 3000".into())]).unwrap();
    // Inject an auto-run JavaScript action.
    let mut ld = lopdf::Document::load_mem(&d).unwrap();
    let js = ld.add_object(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert(1)") });
    ld.catalog_mut().unwrap().set("OpenAction", js);
    let mut d = Vec::new();
    ld.save_to(&mut d).unwrap();

    let before = info::info(&d).unwrap();
    assert!(before.has_javascript);
    assert!(before.privacy_warnings().iter().any(|w| w.contains("Jane Doe")));
    let (clean, report) = privacy::sanitize(&d, privacy::SanitizeOptions::default()).unwrap();
    assert!(report.removed_info);
    let after = info::info(&clean).unwrap();
    assert!(after.metadata.is_empty(), "{:?}", after.metadata);
    assert!(!after.has_javascript);
    assert!(!String::from_utf8_lossy(&lopdf_decompressed(&clean)).contains("Jane Doe"));
    assert_eq!(page_texts(&clean), ["private"]);
}

#[test]
fn compress_never_grows_and_shrinks_images() {
    // A big noisy-ish image stored losslessly.
    let img = image::RgbImage::from_fn(1200, 900, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, ((x * y) % 256) as u8]));
    let mut png = Vec::new();
    img.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let d = convert::images_to_pdf(&[png], PageSize::A4).unwrap();
    let small = optimize::compress(&d, optimize::CompressOptions::default()).unwrap();
    assert!(small.len() < d.len(), "{} -> {}", d.len(), small.len());
    let lossless = optimize::compress(&small, optimize::CompressOptions::lossless()).unwrap();
    assert!(lossless.len() <= small.len());
    assert_eq!(amrpdf_core::page_count(&lossless).unwrap(), 1);
}

#[test]
fn images_to_pdf_and_back() {
    let mut jpg = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(200, 100, image::Rgb([200, 30, 30])))
        .write_to(&mut std::io::Cursor::new(&mut jpg), image::ImageFormat::Jpeg)
        .unwrap();
    let d = convert::images_to_pdf(&[jpg.clone(), jpg], PageSize::Fit { dpi: 72.0 }).unwrap();
    assert_eq!(amrpdf_core::page_count(&d).unwrap(), 2);
    let r = Renderer::new(d.clone()).unwrap();
    assert_eq!(r.page_size(0).unwrap(), (200.0, 100.0));
    let pngs = convert::export_images(&d, &[0, 1], 144.0, ExportFormat::Png).unwrap();
    let back = image::load_from_memory(&pngs[0]).unwrap().to_rgb8();
    assert_eq!(back.dimensions(), (400, 200));
    let p = back.get_pixel(200, 100);
    assert!(p[0] > 150 && p[1] < 80, "{p:?}");
}

#[test]
fn compare_detects_changes() {
    let a = doc(&["the quick brown fox", "same"]);
    let b = doc(&["the quick red fox", "same"]);
    assert!(text::compare(&a, &a).unwrap().identical());
    let c = text::compare(&a, &b).unwrap();
    assert!(!c.identical());
    assert!(c.diff.contains("-the quick brown fox") && c.diff.contains("+the quick red fox"), "{}", c.diff);
    let hits = text::search(&b, "RED").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page, 0);
}

/// Build a one-page PDF with a text field and a checkbox.
fn form_pdf() -> Vec<u8> {
    let mut d = lopdf::Document::load_mem(&convert::text_to_pdf("Name: ____", 12.0).unwrap()).unwrap();
    let page = *d.get_pages().get(&1).unwrap();
    let on = d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 12.into(), 12.into()] }, b"0 0 12 12 re f".to_vec()));
    let off = d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 12.into(), 12.into()] }, Vec::new()));
    let name = d.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"),
        "Rect" => vec![100.into(), 600.into(), 300.into(), 620.into()], "P" => page,
        "DA" => Object::string_literal("/Helv 0 Tf 0 g"),
    });
    let agree = d.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("agree"),
        "Rect" => vec![100.into(), 560.into(), 112.into(), 572.into()], "P" => page, "V" => "Off", "AS" => "Off",
        "AP" => dictionary! { "N" => dictionary! { "Yes" => on, "Off" => off } },
    });
    d.get_dictionary_mut(page).unwrap().set("Annots", vec![Object::Reference(name), Object::Reference(agree)]);
    let form = d.add_object(dictionary! { "Fields" => vec![Object::Reference(name), Object::Reference(agree)] });
    d.catalog_mut().unwrap().set("AcroForm", form);
    let mut out = Vec::new();
    d.save_to(&mut out).unwrap();
    out
}

#[test]
fn forms_list_and_fill() {
    let d = form_pdf();
    let fields = forms::list(&d).unwrap();
    assert_eq!(fields.len(), 2);
    assert_eq!(fields[0].name, "name");
    assert_eq!(fields[0].kind, forms::FieldKind::Text);
    assert_eq!(fields[1].kind, forms::FieldKind::Checkbox);
    assert_eq!(fields[1].options, ["Yes", "Off"]);

    let filled = forms::fill(&d, &[("name".into(), "Jane Doe".into()), ("agree".into(), "yes".into())]).unwrap();
    let fields = forms::list(&filled).unwrap();
    assert_eq!(fields[0].value, "Jane Doe");
    assert_eq!(fields[1].value, "Yes");
    // The generated appearance makes the value visible when rendered.
    let img = Renderer::new(filled.clone()).unwrap().render(0, 1.0).unwrap();
    let dark = |x0: u32, y0: u32, x1: u32, y1: u32| {
        (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| img.pixels[((y * img.width + x) * 4) as usize] < 100).count()
    };
    assert!(dark(100, 172, 300, 192) > 20, "filled text should be visible");
    assert!(dark(100, 220, 112, 232) > 100, "checkbox should be checked");
    assert!(forms::fill(&d, &[("missing".into(), "x".into())]).is_err());
    // Merging keeps form fields.
    assert_eq!(forms::list(&pages::merge(&[&filled, &d]).unwrap()).unwrap().len(), 4);
}
