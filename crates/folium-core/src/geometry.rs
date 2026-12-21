//! Coordinate handling.
//!
//! Users (and the GUI) think in *view space*: PDF points (1/72 inch) with the
//! origin at the top-left corner of the page **as displayed**, i.e. after the
//! page's `/Rotate` and crop box are applied. PDF content uses *user space*
//! with a bottom-left origin. [`PageFrame`] converts between the two.

use lopdf::{Document, Object, ObjectId};

/// An RGB colour with components in `0.0..=1.0`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Color {
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    pub const RED: Color = Color::rgb(0.85, 0.1, 0.1);
    pub const GREEN: Color = Color::rgb(0.1, 0.55, 0.2);
    pub const BLUE: Color = Color::rgb(0.1, 0.25, 0.8);
    pub const YELLOW: Color = Color::rgb(1.0, 0.92, 0.2);

    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Color { r, g, b }
    }

    /// Parse `#rrggbb` / `rrggbb` or a basic colour name.
    pub fn parse(s: &str) -> Option<Color> {
        match s.to_ascii_lowercase().as_str() {
            "black" => return Some(Self::BLACK),
            "white" => return Some(Self::WHITE),
            "red" => return Some(Self::RED),
            "green" => return Some(Self::GREEN),
            "blue" => return Some(Self::BLUE),
            "yellow" => return Some(Self::YELLOW),
            "gray" | "grey" => return Some(Self::rgb(0.5, 0.5, 0.5)),
            _ => {}
        }
        let hex = s.trim_start_matches('#');
        if hex.len() != 6 {
            return None;
        }
        let v = u32::from_str_radix(hex, 16).ok()?;
        Some(Color::rgb(
            ((v >> 16) & 0xff) as f32 / 255.0,
            ((v >> 8) & 0xff) as f32 / 255.0,
            (v & 0xff) as f32 / 255.0,
        ))
    }

    pub(crate) fn to_array(self) -> Vec<Object> {
        vec![self.r.into(), self.g.into(), self.b.into()]
    }
}

/// A rectangle in view space (points, top-left origin).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl ViewRect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        ViewRect { x, y, w, h }
    }

    /// Build a normalised rect from two corner points.
    pub fn from_corners(ax: f32, ay: f32, bx: f32, by: f32) -> Self {
        ViewRect {
            x: ax.min(bx),
            y: ay.min(by),
            w: (ax - bx).abs(),
            h: (ay - by).abs(),
        }
    }

    /// Parse `x,y,w,h`.
    pub fn parse(s: &str) -> Option<Self> {
        let v: Vec<f32> = s.split(',').map(|p| p.trim().parse().ok()).collect::<Option<_>>()?;
        (v.len() == 4).then(|| ViewRect::new(v[0], v[1], v[2], v[3]))
    }
}

/// Geometry of one page: its visible box in user space and its rotation.
#[derive(Debug, Clone, Copy)]
pub struct PageFrame {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    /// Clockwise rotation in degrees: 0, 90, 180 or 270.
    pub rotation: i32,
}

impl PageFrame {
    /// Read the frame of `page_id`, honouring inherited attributes.
    pub fn of(doc: &Document, page_id: ObjectId) -> PageFrame {
        let media = inherited(doc, page_id, b"MediaBox")
            .and_then(|o| rect_of(doc, &o))
            .unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let crop = inherited(doc, page_id, b"CropBox")
            .and_then(|o| rect_of(doc, &o))
            .map(|c| intersect(c, media))
            .unwrap_or(media);
        let rotation = inherited(doc, page_id, b"Rotate")
            .and_then(|o| o.as_i64().ok())
            .unwrap_or(0);
        PageFrame {
            x0: crop[0],
            y0: crop[1],
            x1: crop[2],
            y1: crop[3],
            rotation: (rotation.rem_euclid(360) / 90 * 90) as i32,
        }
    }

    fn rotated(&self) -> bool {
        self.rotation == 90 || self.rotation == 270
    }

    /// Displayed width in points.
    pub fn view_width(&self) -> f32 {
        if self.rotated() { self.y1 - self.y0 } else { self.x1 - self.x0 }
    }

    /// Displayed height in points.
    pub fn view_height(&self) -> f32 {
        if self.rotated() { self.x1 - self.x0 } else { self.y1 - self.y0 }
    }

    /// Convert a view-space point to user space.
    pub fn to_user(&self, u: f32, v: f32) -> (f32, f32) {
        match self.rotation {
            90 => (self.x0 + v, self.y0 + u),
            180 => (self.x1 - u, self.y0 + v),
            270 => (self.x1 - v, self.y1 - u),
            _ => (self.x0 + u, self.y1 - v),
        }
    }

    /// Convert a user-space point to view space (inverse of [`Self::to_user`]).
    pub fn to_view(&self, x: f32, y: f32) -> (f32, f32) {
        match self.rotation {
            90 => (y - self.y0, x - self.x0),
            180 => (self.x1 - x, y - self.y0),
            270 => (self.y1 - y, self.x1 - x),
            _ => (x - self.x0, self.y1 - y),
        }
    }

    /// View rect covering a user-space rect `[llx, lly, urx, ury]`.
    pub fn rect_to_view(&self, r: [f32; 4]) -> ViewRect {
        let a = self.to_view(r[0], r[1]);
        let b = self.to_view(r[2], r[3]);
        ViewRect::from_corners(a.0, a.1, b.0, b.1)
    }

    /// Bounding box `[llx, lly, urx, ury]` in user space of a view rect.
    pub fn rect_to_user(&self, r: ViewRect) -> [f32; 4] {
        let a = self.to_user(r.x, r.y);
        let b = self.to_user(r.x + r.w, r.y + r.h);
        [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
    }

    /// A `cm` matrix that establishes an *upright* local coordinate system
    /// (y pointing up on screen) whose origin is at view point `(u, v)`.
    pub fn local_matrix(&self, u: f32, v: f32) -> [f32; 6] {
        let (e, f) = self.to_user(u, v);
        // (a, b): direction of view +x in user space; (c, d): view "up".
        let (a, b, c, d) = match self.rotation {
            90 => (0.0, 1.0, -1.0, 0.0),
            180 => (-1.0, 0.0, 0.0, -1.0),
            270 => (0.0, -1.0, 1.0, 0.0),
            _ => (1.0, 0.0, 0.0, 1.0),
        };
        [a, b, c, d, e, f]
    }
}

fn intersect(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let r = [a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])];
    if r[2] > r[0] && r[3] > r[1] { r } else { b }
}

fn rect_of(doc: &Document, obj: &Object) -> Option<[f32; 4]> {
    let arr = doc.dereference(obj).ok()?.1.as_array().ok()?;
    if arr.len() != 4 {
        return None;
    }
    let mut v = [0f32; 4];
    for (i, o) in arr.iter().enumerate() {
        v[i] = doc.dereference(o).ok()?.1.as_float().ok()?;
    }
    Some([v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3])])
}

/// Look up a (possibly inherited) page attribute, walking `/Parent` links.
pub(crate) fn inherited(doc: &Document, page_id: ObjectId, key: &[u8]) -> Option<Object> {
    let mut current = Some(page_id);
    let mut guard = 0;
    while let Some(id) = current {
        guard += 1;
        if guard > 64 {
            break;
        }
        let dict = doc.get_dictionary(id).ok()?;
        if let Ok(v) = dict.get(key) {
            return Some(v.clone());
        }
        current = dict.get(b"Parent").and_then(Object::as_reference).ok();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(rotation: i32) -> PageFrame {
        PageFrame { x0: 0.0, y0: 0.0, x1: 600.0, y1: 800.0, rotation }
    }

    #[test]
    fn view_to_user_unrotated() {
        assert_eq!(frame(0).to_user(0.0, 0.0), (0.0, 800.0));
        assert_eq!(frame(0).to_user(600.0, 800.0), (600.0, 0.0));
    }

    #[test]
    fn view_to_user_rotated() {
        // Rotated 90 clockwise: displayed top-left is the original bottom-left.
        assert_eq!(frame(90).to_user(0.0, 0.0), (0.0, 0.0));
        assert_eq!(frame(90).view_width(), 800.0);
        assert_eq!(frame(180).to_user(0.0, 0.0), (600.0, 0.0));
        assert_eq!(frame(270).to_user(0.0, 0.0), (600.0, 800.0));
    }

    #[test]
    fn view_user_roundtrip() {
        for rot in [0, 90, 180, 270] {
            let f = frame(rot);
            let (x, y) = f.to_user(12.0, 34.0);
            assert_eq!(f.to_view(x, y), (12.0, 34.0), "rotation {rot}");
        }
    }

    #[test]
    fn parse_color() {
        assert_eq!(Color::parse("#ff0000"), Some(Color::rgb(1.0, 0.0, 0.0)));
        assert_eq!(Color::parse("black"), Some(Color::BLACK));
        assert_eq!(Color::parse("nope"), None);
    }
}
