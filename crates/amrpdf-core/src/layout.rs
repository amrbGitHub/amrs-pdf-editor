//! Where every letter sits on a page, grouped into lines.
//!
//! Positions come from the renderer itself, so they match what is drawn.
//! Pages with pictures can also be read with OCR (see [`page_lines`]).

use crate::geometry::ViewRect;
use crate::ocr::Ocr;
use crate::render::Renderer;
use crate::Result;
use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::kurbo::{BezPath, Point, Rect};

/// A line of text. `boxes[i]` is the area of the i-th character of `text`.
/// Words are separated by a space, and distant pieces (columns) by a tab.
#[derive(Debug, Clone, Default)]
pub struct Line {
    pub text: String,
    pub boxes: Vec<ViewRect>,
}

impl Line {
    /// Area covering the characters in a byte range of `text`.
    pub fn area(&self, bytes: std::ops::Range<usize>) -> Option<ViewRect> {
        let mut out: Option<ViewRect> = None;
        for ((at, c), b) in self.text.char_indices().zip(&self.boxes) {
            if bytes.contains(&at) && !c.is_whitespace() {
                out = Some(out.map_or(*b, |o| union(o, *b)));
            }
        }
        out
    }
}

pub(crate) fn union(a: ViewRect, b: ViewRect) -> ViewRect {
    ViewRect::from_corners(a.x.min(b.x), a.y.min(b.y), (a.x + a.w).max(b.x + b.w), (a.y + a.h).max(b.y + b.h))
}

/// One piece of text with its position in the reading direction: `start` and
/// `end` run along the line, `base` is across it.
struct Item {
    text: String,
    angle: i32,
    start: f64,
    end: f64,
    base: f64,
    size: f64,
    area: ViewRect,
}

#[derive(Default)]
struct Collector {
    items: Vec<Item>,
    unreadable: usize,
    pictures: bool,
}

impl<'a> Device<'a> for Collector {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}

    fn draw_image(&mut self, image: Image<'a, '_>, _: ImageDrawProps<'a>) {
        // Big enough to hold readable text.
        let (w, h) = (image.width(), image.height());
        self.pictures |= w >= 60 && h >= 20 && w as u64 * h as u64 >= 20_000;
    }

    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        for g in run.glyphs() {
            let text = match g.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => String::new(),
            };
            let (Glyph::Outline(o), false) = (&**g, text.is_empty()) else {
                // Unknown letters, and "Type 3" fonts whose letters have no
                // standard size: such pages are read with OCR instead.
                self.unreadable += 1;
                continue;
            };
            let t = props.transform * g.transform();
            let adv = o.advance_width().filter(|a| *a > 0.0).unwrap_or(500.0) as f64;
            let (p0, p1, up) = (t * Point::ZERO, t * Point::new(adv, 0.0), t * Point::new(0.0, 1000.0));
            let size = (up - p0).hypot();
            if !size.is_finite() || size < 0.5 {
                continue;
            }
            let dir = (p1 - p0).atan2();
            let (sin, cos) = dir.sin_cos();
            let area = t.transform_rect_bbox(Rect::new(0.0, -250.0, adv, 900.0));
            let start = p0.x * cos + p0.y * sin;
            self.items.push(Item {
                text,
                angle: dir.to_degrees().round() as i32,
                start,
                end: start + (p1 - p0).hypot(),
                base: p0.y * cos - p0.x * sin,
                size,
                area: ViewRect::from_corners(area.x0 as f32, area.y0 as f32, area.x1 as f32, area.y1 as f32),
            });
        }
    }
}

fn assemble(mut items: Vec<Item>) -> Vec<Line> {
    let mut rows: Vec<(i32, f64, f64, Vec<Item>)> = Vec::new();
    items.sort_by(|a, b| a.angle.cmp(&b.angle).then(a.base.total_cmp(&b.base)));
    for it in items {
        // Only the latest rows can match, since items arrive sorted by base.
        match rows.iter_mut().rev().take(4).find(|(a, base, size, _)| *a == it.angle && (base - it.base).abs() < size.min(it.size) * 0.35) {
            Some(r) => r.3.push(it),
            None => rows.push((it.angle, it.base, it.size, vec![it])),
        }
    }
    rows.into_iter()
        .filter_map(|(_, _, _, mut row)| {
            row.sort_by(|a, b| a.start.total_cmp(&b.start));
            let mut line = Line::default();
            let mut prev: Option<(f64, f64, String)> = None;
            for it in row {
                if let Some((start, end, text)) = &prev {
                    // The same letter drawn twice to look bold.
                    if *text == it.text && (it.start - start).abs() < it.size * 0.08 {
                        continue;
                    }
                    let gap = it.start - end;
                    let sep = if gap > it.size * 1.8 { Some('\t') } else if gap > it.size * 0.16 { Some(' ') } else { None };
                    if let Some(c) = sep {
                        push_sep(&mut line, c);
                    }
                }
                let n = it.text.chars().count().max(1) as f32;
                let horizontal = it.angle == 0;
                for (i, c) in it.text.chars().enumerate() {
                    let c = if c == '\u{a0}' { ' ' } else { c };
                    if c.is_whitespace() || c.is_control() {
                        push_sep(&mut line, ' ');
                        continue;
                    }
                    let a = it.area;
                    line.text.push(c);
                    line.boxes.push(if horizontal { ViewRect::new(a.x + a.w * i as f32 / n, a.y, a.w / n, a.h) } else { a });
                }
                // Spaces don't count as "end", so a gap made of several is a tab.
                if !it.text.trim().is_empty() {
                    prev = Some((it.start, it.end, it.text));
                }
            }
            (!line.text.trim().is_empty()).then_some(line)
        })
        .collect()
}

fn push_sep(line: &mut Line, c: char) {
    match line.text.chars().last() {
        None => {}
        Some(' ') if c == '\t' => {
            line.text.pop();
            line.text.push('\t');
        }
        Some(l) if l.is_whitespace() => {}
        Some(_) => {
            let b = line.boxes.last().copied().unwrap_or(ViewRect::new(0.0, 0.0, 0.0, 0.0));
            line.text.push(c);
            line.boxes.push(ViewRect::new(b.x + b.w, b.y, 0.0, b.h));
        }
    }
}

/// The lines on a page, and whether parts of it can only be read with OCR.
pub fn text_lines(renderer: &Renderer, page: usize) -> Result<(Vec<Line>, bool)> {
    let pages = renderer.pdf.pages();
    let p = pages.get(page).ok_or(crate::Error::PageOutOfRange(page + 1, pages.len()))?;
    let (w, h) = p.render_dimensions();
    let cache = InterpreterCache::new();
    let mut ctx = Context::new(p.initial_transform(true).to_kurbo(), Rect::new(0.0, 0.0, w as f64, h as f64), &cache, p.xref(), InterpreterSettings::default());
    let mut dev = Collector::default();
    interpret_page(p, &mut ctx, &mut dev);
    // Text pushed off the page can't be seen or marked.
    dev.items.retain(|i| i.area.x < w && i.area.y < h && i.area.x + i.area.w > 0.0 && i.area.y + i.area.h > 0.0);
    let needs_ocr = dev.pictures || dev.unreadable > 0;
    Ok((assemble(dev.items), needs_ocr))
}

/// Read a page as a picture with OCR.
pub fn ocr_lines(renderer: &Renderer, page: usize, ocr: &Ocr) -> Result<Vec<Line>> {
    const SCALE: f32 = 200.0 / 72.0;
    let img = renderer.render(page, SCALE)?;
    let rgb = image::DynamicImage::ImageRgba8(img.to_image()).to_rgb8();
    let items = ocr
        .words(&rgb)?
        .into_iter()
        .map(|w| Item {
            angle: 0,
            start: (w.x / SCALE) as f64,
            end: ((w.x + w.w) / SCALE) as f64,
            base: ((w.y + w.h / 2.0) / SCALE) as f64,
            size: (w.h / SCALE) as f64,
            area: ViewRect::new(w.x / SCALE, w.y / SCALE, w.w / SCALE, w.h / SCALE),
            text: w.text,
        })
        .collect();
    Ok(assemble(items))
}
