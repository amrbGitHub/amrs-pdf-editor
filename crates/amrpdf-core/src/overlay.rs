//! Content drawn permanently onto pages: "Fill & Sign" text and
//! signatures, stamps, shapes, images, watermarks and page numbers.
//! All positions are in view space (see [`crate::geometry`]).

use crate::geometry::{Color, PageFrame, ViewRect};
use crate::util::{add_resource, append_content, approx_text_width, fmt_matrix, jpeg_xobject, page_ids, pdf_string, rgb_image_xobject, standard_font};
use crate::{load, save, Error, Result};
use lopdf::{dictionary, Document, Object, ObjectId, Stream};

/// Something to draw on a page.
#[derive(Debug, Clone)]
pub enum Overlay {
    /// Text whose top-left corner is at `(x, y)`. Newlines start new lines.
    Text { page: usize, x: f32, y: f32, text: String, size: f32, color: Color, bold: bool },
    /// A rectangle, filled and/or outlined (e.g. white-out or a box).
    Rect { page: usize, rect: ViewRect, fill: Option<Color>, stroke: Option<Color>, line_width: f32 },
    /// Free-hand strokes (a drawn signature). Points are view coordinates.
    Ink { page: usize, strokes: Vec<Vec<(f32, f32)>>, color: Color, line_width: f32 },
    /// A PNG/JPEG image scaled into `rect` (e.g. a scanned signature).
    Image { page: usize, rect: ViewRect, data: Vec<u8> },
    /// A rubber stamp such as APPROVED, centred on `(x, y)`.
    Stamp { page: usize, x: f32, y: f32, label: String, note: Option<String>, color: Color, scale: f32 },
}

impl Overlay {
    fn page(&self) -> usize {
        match self {
            Overlay::Text { page, .. }
            | Overlay::Rect { page, .. }
            | Overlay::Ink { page, .. }
            | Overlay::Image { page, .. }
            | Overlay::Stamp { page, .. } => *page,
        }
    }
}

/// Predefined stamps (like a physical stamp drawer).
pub const STANDARD_STAMPS: &[(&str, Color)] = &[
    ("APPROVED", Color::GREEN),
    ("REJECTED", Color::RED),
    ("DRAFT", Color::BLUE),
    ("CONFIDENTIAL", Color::RED),
    ("FINAL", Color::GREEN),
    ("REVIEWED", Color::BLUE),
    ("NOT APPROVED", Color::RED),
    ("FOR COMMENT", Color::BLUE),
    ("VOID", Color::RED),
    ("COPY", Color::rgb(0.4, 0.4, 0.4)),
];

fn rg(c: Color) -> String {
    format!("{} {} {} rg", c.r, c.g, c.b)
}
fn rg_stroke(c: Color) -> String {
    format!("{} {} {} RG", c.r, c.g, c.b)
}

/// Draw overlays onto the document.
pub fn apply(bytes: &[u8], overlays: &[Overlay]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    apply_to(&mut doc, overlays)?;
    save(&mut doc)
}

pub(crate) fn apply_to(doc: &mut Document, overlays: &[Overlay]) -> Result<()> {
    let ids = page_ids(doc);
    for o in overlays {
        let id = *ids.get(o.page()).ok_or(Error::PageOutOfRange(o.page() + 1, ids.len()))?;
        let frame = PageFrame::of(doc, id);
        let ops = draw(doc, id, &frame, o)?;
        append_content(doc, id, ops.as_bytes())?;
    }
    Ok(())
}

fn font(doc: &mut Document, page: ObjectId, bold: bool) -> Result<String> {
    add_resource(doc, page, b"Font", "FoF", standard_font(if bold { "Helvetica-Bold" } else { "Helvetica" }))
}

fn draw(doc: &mut Document, page: ObjectId, frame: &PageFrame, o: &Overlay) -> Result<String> {
    Ok(match o {
        Overlay::Text { x, y, text, size, color, bold, .. } => {
            let f = font(doc, page, *bold)?;
            let leading = size * 1.2;
            let mut s = format!("q {} BT /{f} {size} Tf {} {leading} TL ", fmt_matrix(frame.local_matrix(*x, *y)), rg(*color));
            // Local origin is the top-left; first baseline sits one ascent down.
            s.push_str(&format!("0 {} Td ", -size * 0.8));
            for (i, line) in text.lines().enumerate() {
                if i > 0 {
                    s.push_str("T* ");
                }
                s.push_str(&format!("{} Tj ", pdf_string(line)));
            }
            s.push_str("ET Q\n");
            s
        }
        Overlay::Rect { rect, fill, stroke, line_width, .. } => {
            let mut s = format!("q {} ", fmt_matrix(frame.local_matrix(rect.x, rect.y + rect.h)));
            if let Some(c) = fill {
                s.push_str(&format!("{} ", rg(*c)));
            }
            if let Some(c) = stroke {
                s.push_str(&format!("{} {line_width} w ", rg_stroke(*c)));
            }
            let op = match (fill.is_some(), stroke.is_some()) {
                (true, true) => "B",
                (true, false) => "f",
                (false, true) => "S",
                _ => "n",
            };
            s.push_str(&format!("0 0 {} {} re {op} Q\n", rect.w, rect.h));
            s
        }
        Overlay::Ink { strokes, color, line_width, .. } => {
            let mut s = format!("q {} {} {line_width} w 1 J 1 j ", fmt_matrix(frame.local_matrix(0.0, 0.0)), rg_stroke(*color));
            for stroke in strokes {
                let mut it = stroke.iter();
                if let Some((x, y)) = it.next() {
                    s.push_str(&format!("{x} {} m ", -y));
                    if stroke.len() == 1 {
                        s.push_str(&format!("{} {} l ", x + 0.1, -y));
                    }
                    for (x, y) in it {
                        s.push_str(&format!("{x} {} l ", -y));
                    }
                    s.push_str("S ");
                }
            }
            s.push_str("Q\n");
            s
        }
        Overlay::Image { rect, data, .. } => {
            let xobj = image_xobject(doc, data)?;
            let name = add_resource(doc, page, b"XObject", "FoI", Object::Reference(xobj))?;
            format!(
                "q {} {} 0 0 {} 0 0 cm /{name} Do Q\n",
                fmt_matrix(frame.local_matrix(rect.x, rect.y + rect.h)),
                rect.w,
                rect.h
            )
        }
        Overlay::Stamp { x, y, label, note, color, scale, .. } => {
            let f = font(doc, page, true)?;
            let size = 22.0 * scale;
            let note_size = 9.0 * scale;
            let pad = 8.0 * scale;
            // Bold glyphs are ~10% wider than the regular-weight estimate.
            let tw = approx_text_width(label, size) * 1.12;
            let nw = note.as_deref().map(|n| approx_text_width(n, note_size) * 1.12).unwrap_or(0.0);
            let w = tw.max(nw) + 2.0 * pad;
            let h = size + pad * 1.6 + if note.is_some() { note_size * 1.4 } else { 0.0 };
            let gs = add_resource(doc, page, b"ExtGState", "FoG", Object::Dictionary(dictionary! { "CA" => 0.85, "ca" => 0.85 }))?;
            let inset = 3.0 * scale;
            let mut s = format!(
                "q {} /{gs} gs {} {} {} w 0 0 {w} {h} re S {} w {inset} {inset} {} {} re S ",
                fmt_matrix(frame.local_matrix(x - w / 2.0, y + h / 2.0)),
                rg_stroke(*color),
                rg(*color),
                2.5 * scale,
                1.0 * scale,
                w - 2.0 * inset,
                h - 2.0 * inset,
            );
            let ty = h - pad * 0.8 - size * 0.8;
            s.push_str(&format!("BT /{f} {size} Tf {} {ty} Td {} Tj ET ", (w - tw) / 2.0, pdf_string(label)));
            if let Some(n) = note {
                s.push_str(&format!(
                    "BT /{f} {note_size} Tf {} {} Td {} Tj ET ",
                    (w - nw) / 2.0,
                    pad * 0.8,
                    pdf_string(n)
                ));
            }
            s.push_str("Q\n");
            s
        }
    })
}

/// Turn PNG/JPEG bytes into an image XObject (with soft mask for alpha).
pub(crate) fn image_xobject(doc: &mut Document, data: &[u8]) -> Result<ObjectId> {
    let format = image::guess_format(data)?;
    let img = image::load_from_memory(data)?;
    let (w, h) = (img.width(), img.height());
    if format == image::ImageFormat::Jpeg && !img.color().has_alpha() {
        let gray = matches!(img.color(), image::ColorType::L8 | image::ColorType::L16);
        if img.color().channel_count() <= 3 {
            return Ok(doc.add_object(jpeg_xobject(w, h, gray, data.to_vec())));
        }
    }
    let rgba = img.to_rgba8();
    let mut stream = rgb_image_xobject(w, h, img.to_rgb8().into_raw());
    if rgba.pixels().any(|p| p[3] < 255) {
        let alpha: Vec<u8> = rgba.pixels().map(|p| p[3]).collect();
        let mut mask = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => w as i64, "Height" => h as i64,
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8,
            },
            alpha,
        );
        let _ = mask.compress();
        let mask_id = doc.add_object(mask);
        stream.dict.set("SMask", mask_id);
    }
    Ok(doc.add_object(stream))
}

/// Draw a diagonal, semi-transparent text watermark on the given pages
/// (all pages when `pages` is empty).
pub fn watermark(bytes: &[u8], text: &str, color: Color, opacity: f32, pages: &[usize]) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let targets: Vec<usize> = if pages.is_empty() { (0..ids.len()).collect() } else { pages.to_vec() };
    for p in targets {
        let id = *ids.get(p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
        let frame = PageFrame::of(&doc, id);
        let (w, h) = (frame.view_width(), frame.view_height());
        let diag = (w * w + h * h).sqrt();
        let size = (diag * 0.7 / approx_text_width(text, 1.0).max(1.0)).min(h * 0.5).max(8.0);
        let tw = approx_text_width(text, size);
        let angle = h.atan2(w);
        let (sin, cos) = angle.sin_cos();
        let f = font(&mut doc, id, true)?;
        let gs = add_resource(&mut doc, id, b"ExtGState", "FoG", Object::Dictionary(dictionary! {
            "ca" => opacity.clamp(0.0, 1.0), "CA" => opacity.clamp(0.0, 1.0)
        }))?;
        let ops = format!(
            "q {} /{gs} gs {cos} {sin} {} {cos} {} {} cm {} BT /{f} {size} Tf {} {} Td {} Tj ET Q\n",
            fmt_matrix(frame.local_matrix(0.0, h)),
            -sin,
            w / 2.0,
            h / 2.0,
            rg(color),
            -tw / 2.0,
            -size * 0.35,
            pdf_string(text)
        );
        append_content(&mut doc, id, ops.as_bytes())?;
    }
    save(&mut doc)
}

/// Where to put page numbers / headers / footers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

/// Add page numbers. `format` may contain `{n}` (page) and `{total}`.
/// Use it for Bates numbering too, e.g. `CASE-{n}` with `start`.
pub fn page_numbers(bytes: &[u8], format: &str, position: Position, start: usize, size: f32) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let total = ids.len();
    let mut overlays = Vec::with_capacity(total);
    for (i, id) in ids.iter().enumerate() {
        let frame = PageFrame::of(&doc, *id);
        let text = format.replace("{n}", &(i + start).to_string()).replace("{total}", &total.to_string());
        let tw = approx_text_width(&text, size);
        let margin = 24.0;
        let (w, h) = (frame.view_width(), frame.view_height());
        let x = match position {
            Position::TopLeft | Position::BottomLeft => margin,
            Position::TopCenter | Position::BottomCenter => (w - tw) / 2.0,
            Position::TopRight | Position::BottomRight => w - margin - tw,
        };
        let y = match position {
            Position::TopLeft | Position::TopCenter | Position::TopRight => margin - size * 0.2,
            _ => h - margin - size * 0.8,
        };
        overlays.push(Overlay::Text { page: i, x, y, text, size, color: Color::BLACK, bold: false });
    }
    apply_to(&mut doc, &overlays)?;
    save(&mut doc)
}
