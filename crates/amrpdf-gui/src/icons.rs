//! The app's icon set: 24 px grid, 2 px round strokes, one pastel fill per
//! icon in its tool group's colour. Each icon is three SVG paths: the fill,
//! solid "ink" shapes (a redaction bar), and the outline.

use eframe::egui::{self, Color32, Rect, Vec2};

struct Icon {
    /// Outline, stroked.
    s: &'static str,
    /// Area filled with the group colour.
    f: &'static str,
    /// Area filled with the stroke colour.
    k: &'static str,
}

const fn i(s: &'static str, f: &'static str, k: &'static str) -> Icon {
    Icon { s, f, k }
}

/// Icons by name: toolbar actions, then tools by their sidebar name.
fn get(name: &str) -> Option<Icon> {
    Some(match name {
        "open" => i("M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z", "", ""),
        "save" => i("M12 4v10M8 10l4 4 4-4M5 16v3h14v-3", "", ""),
        "undo" => i("M9 14L4 9l5-5M4 9h10a5 5 0 0 1 0 10h-3", "", ""),
        "redo" => i("M15 14l5-5-5-5M20 9H10a5 5 0 0 0 0 10h3", "", ""),
        "prev" => i("M15 5l-7 7 7 7", "", ""),
        "next" => i("M9 5l7 7-7 7", "", ""),
        "zoom-in" => i("M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0M16 16l4 4M8 11h6M11 8v6", "", ""),
        "zoom-out" => i("M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0M16 16l4 4M8 11h6", "", ""),
        "search" => i("M4 10.5a6.5 6.5 0 1 0 13 0a6.5 6.5 0 1 0-13 0M15.5 15.5L20 20", "", ""),
        "theme" => i("M3 12a9 9 0 1 0 18 0a9 9 0 1 0-18 0", "", "M12 3a9 9 0 0 0 0 18z"),
        "menu" => i("M4 7h16M4 12h16M4 17h16", "", ""),
        "Read" => i("M12 6c-2-1.5-5-2-8-1.5V18c3-.5 6 0 8 1.5c2-1.5 5-2 8-1.5V4.5c-3-.5-6 0-8 1.5zM12 6v13.5", "M12 6c2-1.5 5-2 8-1.5V18c-3-.5-6 0-8 1.5z", ""),
        "Compare files" => i("M3 5h7v14H3zM14 5h7v14h-7zM5.5 9h2M5.5 12h2M16.5 9h2M16.5 12h2", "M14 5h7v14h-7z", ""),
        "Search index" => i("M13 8V3H4v15h5M11 14a4 4 0 1 0 8 0a4 4 0 1 0-8 0M18 17l3 3", "M11 14a4 4 0 1 0 8 0a4 4 0 1 0-8 0", ""),
        "Measure" => i("M3 15L15 3l6 6L9 21zM7 11l2 2M10 8l2 2M13 5l2 2", "M3 15L15 3l6 6L9 21z", ""),
        "Edit text & links" => i("M4 7V4h12v3M10 4v15M7 19h6M14 20l5-5 2 2-5 5h-2z", "M14 20l5-5 2 2-5 5h-2z", ""),
        "Organize pages" => i("M4 4h7v7H4zM13 4h7v7h-7zM4 13h7v7H4zM13 13h7v7h-7z", "M13 4h7v7h-7z", ""),
        "Combine files" => i("M3 4h8v10H3zM13 10h8v10h-8zM11 9h4V6", "M13 10h8v10h-8z", ""),
        "Scan & OCR" => i("M4 8V4h4M16 4h4v4M20 16v4h-4M8 20H4v-4M8 10h8M8 14h5", "M7 8h10v8H7z", ""),
        "Rich media" => i("M5 3h10l4 4v14H5zM15 3v4h4", "", "M10 11v6l5-3z"),
        "Comment & review" => i("M4 5h16v11H10l-5 4v-4H4zM8 9h8M8 12h5", "M4 5h16v11H10l-5 4v-4H4z", ""),
        "Fill & Sign" => i("M3 21h8M14 4l6 6-8 8H6v-6zM12 6l6 6", "M14 4l6 6-8 8H6v-6z", ""),
        "Prepare a form" => i("M4 4h16v16H4zM7 8h2v2H7zM12 9h5M7 14h2v2H7zM12 15h5", "M7 8h2v2H7zM7 14h2v2H7z", ""),
        "Certificates" => i("M6 9a6 6 0 1 0 12 0a6 6 0 1 0-12 0M8.5 14L7 21l5-3 5 3-1.5-7", "M6 9a6 6 0 1 0 12 0a6 6 0 1 0-12 0", ""),
        "Stamp" => i("M9 3h6v6l3 3v3H6v-3l3-3zM5 19h14", "M6 12h12v3H6z", ""),
        "Redact" => i("M5 3h14v18H5zM8 7h8M8 16h5", "M5 3h14v18H5z", "M8 10h8v3H8z"),
        "Protect" => i("M5 11h14v10H5zM8 11V7a4 4 0 0 1 8 0v4M12 15v2", "M5 11h14v10H5z", ""),
        "Privacy check" => i("M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6zM8.5 12l2.5 2.5 4.5-5", "M12 3l8 3v6c0 5-3.5 8-8 9-4.5-1-8-4-8-9V6z", ""),
        "JavaScript" => i(
            "M9 4C7 4 6 5 6 7v2c0 1.5-1 3-2.5 3C5 12 6 13.5 6 15v2c0 2 1 3 3 3M15 4c2 0 3 1 3 3v2c0 1.5 1 3 2.5 3-1.5 0-2.5 1.5-2.5 3v2c0 2-1 3-3 3",
            "M10 10h4v4h-4z",
            "",
        ),
        "Export" => i("M5 3h9l5 5v13H5zM14 3v5h5M9 17l6-6M11 11h4v4", "M5 3h9l5 5v13H5z", ""),
        "Compress" => i("M4 4l5 5M9 5v4H5M20 20l-5-5M15 19v-4h4M9 9h6v6H9z", "M9 9h6v6H9z", ""),
        "Watermark" => i("M12 3c4 5 6 8 6 11a6 6 0 0 1-12 0c0-3 2-6 6-11z", "M12 3c4 5 6 8 6 11a6 6 0 0 1-12 0c0-3 2-6 6-11z", ""),
        "Page numbers" => i("M10 4L8 20M16 4l-2 16M5 9h15M4 15h15", "M9.4 9h8l-.7 6h-8z", ""),
        "PDF standards" => i("M3 4h18v5H3zM5 9v11h14V9M10 13h4", "M3 4h18v5H3z", ""),
        "Accessibility" => i("M10 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0M5 9l7 2 7-2M12 11v4l-3 6M12 15l3 6", "M10 5a2 2 0 1 0 4 0a2 2 0 1 0-4 0", ""),
        "Print production" => i("M7 9V3h10v6M7 17H4V9h16v8h-3M7 14h10v7H7z", "M4 9h16v8H4z", ""),
        "Guided actions" => i("M4 20L14 10M13 7l4 4M17 3v3M20 6h-3M20 11v2M10 4h2", "M13 7l4 4 3-3-4-4z", ""),
        _ => return None,
    })
}

fn hex(c: Color32) -> String {
    format!("#{:02X}{:02X}{:02X}", c.r(), c.g(), c.b())
}

/// Paint icon `name` into `rect`, filled with `fill` and outlined in `stroke`.
pub fn paint(ui: &egui::Ui, name: &str, rect: Rect, fill: Color32, stroke: Color32) {
    let Some(icon) = get(name) else { return };
    let (fill, stroke) = (hex(fill), hex(stroke));
    let mut svg = String::from(r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">"#);
    if !icon.f.is_empty() {
        svg += &format!(r#"<path d="{}" fill="{fill}"/>"#, icon.f);
    }
    if !icon.k.is_empty() {
        svg += &format!(r#"<path d="{}" fill="{stroke}"/>"#, icon.k);
    }
    svg += &format!(r#"<path d="{}" fill="none" stroke="{stroke}" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>"#, icon.s);
    let uri = format!("bytes://icon/{}-{}-{}.svg", name.replace(' ', "_"), &fill[1..], &stroke[1..]);
    egui::Image::from_bytes(uri, svg.into_bytes()).fit_to_exact_size(rect.size()).paint_at(ui, rect);
}

/// A square of `size` centred on `center`.
pub fn square(center: egui::Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, Vec2::splat(size))
}
