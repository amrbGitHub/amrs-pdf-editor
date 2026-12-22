//! "Find private info" on whole documents. All people and numbers are made up.

use amrpdf_core::ocr::Ocr;
use amrpdf_core::pii::{self, Kind};
use amrpdf_core::redact::{redact, Redaction};
use amrpdf_core::render::Renderer;
use amrpdf_core::{convert, pages, text};

const LETTER: &str = "Application for a visitor record\n\nFull name: Leila Marchetti\nDate of birth: 1991-04-23\nPassport number: KX5520917\nEmail: leila.m@example.com\nPhone: (416) 555-0188\nAddress: 48 Harbour View Road, Halifax\nSIN: 046 454 286\nCard: 4111 1111 1111 1111\n\nMs. Marchetti arrived on 3 June 2024 and enjoys long walks.";

fn kinds(f: &[pii::Finding]) -> Vec<Kind> {
    f.iter().map(|f| f.kind).collect()
}

/// Share of dark pixels in a finding's box: text should be under it.
fn ink(r: &Renderer, f: &pii::Finding) -> f32 {
    let s = 3.0;
    let img = r.render(f.page, s).unwrap().to_image();
    let (x0, y0, x1, y1) = ((f.rect.x * s) as u32, (f.rect.y * s) as u32, ((f.rect.x + f.rect.w) * s) as u32, ((f.rect.y + f.rect.h) * s) as u32);
    let (mut dark, mut all) = (0, 0);
    for y in y0..y1.min(img.height()) {
        for x in x0..x1.min(img.width()) {
            all += 1;
            dark += (img.get_pixel(x, y).0[0] < 128) as u32;
        }
    }
    dark as f32 / all.max(1) as f32
}

#[test]
fn finds_and_removes_details() {
    let d = convert::text_to_pdf(LETTER, 12.0).unwrap();
    let r = pii::find(&d, None, &|_| {}).unwrap();
    let f = &r.findings;
    for k in [Kind::Name, Kind::BirthDate, Kind::Id, Kind::Email, Kind::Phone, Kind::Address, Kind::GovernmentNumber, Kind::Card, Kind::Date] {
        assert!(kinds(f).contains(&k), "missing {k:?} in {f:#?}");
    }
    assert_eq!(f.iter().filter(|f| f.kind == Kind::Name).count(), 2, "{f:#?}");
    assert!(r.unchecked.is_empty());

    let marks: Vec<Redaction> = f.iter().map(|f| f.redaction()).collect();
    let out = redact(&d, &marks, 200.0).unwrap();
    assert!(text::extract(&out, &[]).unwrap()[0].trim().is_empty());
    // Read the picture back: private parts are gone, the rest is still there.
    let ocr = Ocr::bundled().unwrap();
    let img = Renderer::new(out).unwrap().render(0, 200.0 / 72.0).unwrap();
    let seen = ocr.text(&image::DynamicImage::ImageRgba8(img.to_image()).to_rgb8()).unwrap().to_lowercase();
    for gone in ["leila", "marchetti", "1991", "5520917", "example.com", "0188", "harbour", "454", "1111"] {
        assert!(!seen.contains(gone), "{gone} still readable in: {seen}");
    }
    assert!(seen.contains("visitor record") && seen.contains("walks"), "{seen}");
}

#[test]
fn boxes_sit_on_the_text_even_when_rotated() {
    let d = convert::text_to_pdf(LETTER, 12.0).unwrap();
    for angle in [0, 90, 180, 270] {
        let turned = if angle == 0 { d.clone() } else { pages::rotate(&d, &[0], angle).unwrap() };
        let f = pii::find(&turned, None, &|_| {}).unwrap().findings;
        assert!(f.len() >= 9, "{angle}: {f:#?}");
        let r = Renderer::new(turned).unwrap();
        for x in &f {
            assert!(ink(&r, x) > 0.06, "{angle}: no text under {x:?}");
            assert!((x.rect.w > x.rect.h) == (angle % 180 == 0), "{angle}: {x:?}");
        }
    }
}

#[test]
fn scans_are_read_with_ocr() {
    let d = convert::text_to_pdf(LETTER, 14.0).unwrap();
    let img = Renderer::new(d).unwrap().render(0, 200.0 / 72.0).unwrap().to_image();
    let mut png = Vec::new();
    image::DynamicImage::ImageRgba8(img).to_rgb8().write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
    let scan = convert::images_to_pdf(&[png], convert::PageSize::Fit { dpi: 200.0 }).unwrap();

    let blind = pii::find(&scan, None, &|_| {}).unwrap();
    assert_eq!((blind.findings.len(), blind.unchecked), (0, vec![0]));

    let ocr = Ocr::bundled().unwrap();
    let r = pii::find(&scan, Some(&ocr), &|_| {}).unwrap();
    assert!(r.unchecked.is_empty());
    for k in [Kind::Name, Kind::BirthDate, Kind::Id, Kind::Email, Kind::Phone, Kind::Card] {
        assert!(kinds(&r.findings).contains(&k), "missing {k:?} in {:#?}", r.findings);
    }
}
