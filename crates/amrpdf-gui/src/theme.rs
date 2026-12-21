//! The app's look: the Allo typeface, a light and a dark palette, and a few
//! drawing helpers shared by the window's panels.
//!
//! The style is "specimen bold": off-white (or charcoal) surfaces, rounded
//! cards with a 2 px outline, soft pastel colours per tool group, and heavy
//! Allo headings.

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Response, RichText, Sense, Shadow, Stroke, Style, TextStyle, Theme, Vec2, Visuals,
};
use std::sync::Arc;

/// Text drawn on pastel surfaces, in both modes.
pub const INK: Color32 = Color32::from_rgb(0x12, 0x12, 0x12);
pub const GREEN: Color32 = Color32::from_rgb(0xB8, 0xF2, 0xC8);
pub const BLUE: Color32 = Color32::from_rgb(0xB9, 0xD7, 0xFF);
pub const YELLOW: Color32 = Color32::from_rgb(0xFF, 0xE5, 0x8A);
pub const PINK: Color32 = Color32::from_rgb(0xFF, 0xB3, 0xD1);
pub const ORANGE: Color32 = Color32::from_rgb(0xFF, 0xD9, 0xA8);
pub const PURPLE: Color32 = Color32::from_rgb(0xD9, 0xC8, 0xFF);

/// Colours of one mode.
#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    /// Window background behind the cards.
    pub bg: Color32,
    /// Card surfaces.
    pub panel: Color32,
    /// The area pages sit on.
    pub canvas: Color32,
    /// Card outlines and cell dividers.
    pub line: Color32,
    /// Hairlines inside cards.
    pub soft: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub hover: Color32,
    pub field: Color32,
    pub primary_bg: Color32,
    pub primary_fg: Color32,
    pub page_stroke: Stroke,
    pub page_shadow: (Vec2, Color32),
    pub note_bg: Color32,
    pub note_line: Color32,
    pub link: Color32,
    pub shadow: Color32,
}

pub const LIGHT: Palette = Palette {
    dark: false,
    bg: Color32::from_rgb(0xFA, 0xFA, 0xFA),
    panel: Color32::WHITE,
    canvas: Color32::from_rgb(0xEF, 0xEF, 0xEF),
    line: INK,
    soft: Color32::from_rgb(0xE4, 0xE4, 0xE4),
    text: INK,
    weak: Color32::from_rgb(0x5E, 0x5E, 0x5E),
    hover: Color32::from_rgb(0xF1, 0xF1, 0xF1),
    field: Color32::WHITE,
    primary_bg: INK,
    primary_fg: Color32::from_rgb(0xFA, 0xFA, 0xFA),
    page_stroke: Stroke { width: 2.0, color: INK },
    page_shadow: (Vec2::new(6.0, 6.0), INK),
    note_bg: Color32::from_rgb(0xFF, 0xF1, 0xBF),
    note_line: INK,
    link: Color32::from_rgb(0x1F, 0x5B, 0xD6),
    shadow: INK,
};

pub const DARK: Palette = Palette {
    dark: true,
    bg: Color32::from_rgb(0x16, 0x16, 0x16),
    panel: Color32::from_rgb(0x1E, 0x1E, 0x1E),
    canvas: Color32::from_rgb(0x0E, 0x0E, 0x0E),
    line: Color32::from_rgb(0x3A, 0x3A, 0x3A),
    soft: Color32::from_rgb(0x2C, 0x2C, 0x2C),
    text: Color32::from_rgb(0xF2, 0xF2, 0xF2),
    weak: Color32::from_rgb(0xA3, 0xA3, 0xA3),
    hover: Color32::from_rgb(0x2A, 0x2A, 0x2A),
    field: Color32::from_rgb(0x16, 0x16, 0x16),
    primary_bg: Color32::from_rgb(0xF2, 0xF2, 0xF2),
    primary_fg: INK,
    page_stroke: Stroke { width: 1.0, color: Color32::from_rgb(0x2C, 0x2C, 0x2C) },
    page_shadow: (Vec2::new(8.0, 8.0), Color32::from_rgb(0x2E, 0x2E, 0x2E)),
    note_bg: Color32::from_rgb(0x2A, 0x26, 0x19),
    note_line: Color32::from_rgb(0x6B, 0x5A, 0x1E),
    link: Color32::from_rgb(0x9C, 0xC3, 0xFF),
    shadow: Color32::BLACK,
};

/// The palette for the mode `ui` is drawn in.
pub fn pal(ui: &egui::Ui) -> &'static Palette {
    if ui.visuals().dark_mode {
        &DARK
    } else {
        &LIGHT
    }
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Load Allo and both styles; the window follows the system theme until the
/// user picks one.
pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert("allo".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Allo-Regular.otf"))));
    fonts.font_data.insert("allo-semibold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Allo-SemiBold.otf"))));
    fonts.font_data.insert("allo-bold".into(), Arc::new(FontData::from_static(include_bytes!("../assets/fonts/Allo-ExtraBold.otf"))));
    // egui's own fonts stay as fallbacks for characters Allo lacks.
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let family = |first: &str| std::iter::once(first.to_string()).chain(fallback.iter().cloned()).collect::<Vec<_>>();
    fonts.families.insert(FontFamily::Proportional, family("allo"));
    fonts.families.insert(FontFamily::Name("semibold".into()), family("allo-semibold"));
    fonts.families.insert(FontFamily::Name("bold".into()), family("allo-bold"));
    ctx.set_fonts(fonts);
    ctx.set_style_of(Theme::Light, style(&LIGHT));
    ctx.set_style_of(Theme::Dark, style(&DARK));
}

fn style(p: &Palette) -> Style {
    let mut s = Style::default();
    s.text_styles = [
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, semibold(14.0)),
        (TextStyle::Heading, bold(22.0)),
        (TextStyle::Monospace, FontId::monospace(13.0)),
    ]
    .into();
    let sp = &mut s.spacing;
    sp.item_spacing = Vec2::new(8.0, 8.0);
    sp.button_padding = Vec2::new(12.0, 6.0);
    sp.interact_size.y = 30.0;
    sp.window_margin = Margin::same(18);
    sp.menu_margin = Margin::same(8);
    sp.icon_width = 18.0;
    sp.icon_spacing = 8.0;

    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.weak);
    v.hyperlink_color = p.link;
    v.panel_fill = p.bg;
    v.window_fill = p.panel;
    v.window_stroke = Stroke::new(2.0, p.line);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_shadow = Shadow { offset: [6, 6], blur: 0, spread: 0, color: p.shadow };
    v.popup_shadow = Shadow { offset: [4, 4], blur: 0, spread: 0, color: p.shadow };
    v.menu_corner_radius = CornerRadius::same(12);
    v.extreme_bg_color = p.field;
    v.text_edit_bg_color = Some(p.field);
    v.faint_bg_color = p.hover;
    v.indent_has_left_vline = false;
    v.slider_trailing_fill = true;
    v.selection.bg_fill = PINK;
    v.selection.stroke = Stroke::new(1.5, INK);
    v.warn_fg_color = Color32::from_rgb(0xE0, 0x8A, 0x00);
    v.error_fg_color = if p.dark { Color32::from_rgb(0xFF, 0x8A, 0x8A) } else { Color32::from_rgb(0xC8, 0x1E, 0x1E) };

    let r = CornerRadius::same(10);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.panel;
    w.noninteractive.weak_bg_fill = p.panel;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.soft);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    w.noninteractive.corner_radius = r;
    for (wv, fill, stroke) in [(&mut w.inactive, p.panel, p.line), (&mut w.hovered, p.hover, p.text), (&mut w.active, p.hover, p.text), (&mut w.open, p.hover, p.line)] {
        wv.bg_fill = if fill == p.panel { p.field } else { fill };
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(if p.dark && stroke == p.line { 1.5 } else { 2.0 }, stroke);
        wv.fg_stroke = Stroke::new(1.5, p.text);
        wv.corner_radius = r;
        wv.expansion = 0.0;
    }
    s.visuals = v;
    s
}

/// The colour of a tool group, by its position in the sidebar.
pub fn section_color(i: usize) -> Color32 {
    [GREEN, BLUE, YELLOW, PINK, ORANGE, PURPLE][i % 6]
}

/// A rounded, outlined card.
pub fn card(p: &Palette) -> egui::Frame {
    egui::Frame::new().fill(p.panel).stroke(Stroke::new(2.0, p.line)).corner_radius(16)
}

/// A small pastel pill label, e.g. a tool group name.
pub fn chip(ui: &mut egui::Ui, text: &str, color: Color32) -> Response {
    let p = pal(ui);
    egui::Frame::new()
        .fill(color)
        .stroke(Stroke::new(2.0, p.line))
        .corner_radius(255)
        .inner_margin(Margin::symmetric(9, 2))
        .show(ui, |ui| ui.label(RichText::new(text).font(bold(11.0)).color(INK)))
        .response
}

/// The main action of a panel: solid ink, full width.
pub fn primary(ui: &mut egui::Ui, text: &str) -> Response {
    let p = pal(ui);
    let b = egui::Button::new(RichText::new(text).font(semibold(15.0)).color(p.primary_fg))
        .fill(p.primary_bg)
        .stroke(Stroke::new(2.0, p.primary_bg))
        .corner_radius(10);
    ui.add_sized([ui.available_width(), 44.0], b)
}

/// One row of the tool list.
pub fn tool_row(ui: &mut egui::Ui, name: &str, selected: bool, color: Color32) -> Response {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
    let painter = ui.painter();
    let icon = crate::icons::square(rect.left_center() + Vec2::new(22.0, 0.0), 20.0);
    let left = rect.left_center() + Vec2::new(42.0, 0.0);
    if selected {
        painter.rect(rect, 10, color, Stroke::new(2.0, p.line), egui::StrokeKind::Inside);
        crate::icons::paint(ui, name, icon, Color32::WHITE, INK);
        ui.painter().text(left, egui::Align2::LEFT_CENTER, name, bold(14.0), INK);
    } else {
        if resp.hovered() {
            painter.rect_filled(rect, 10, p.hover);
        }
        crate::icons::paint(ui, name, icon, color, p.text);
        ui.painter().text(left, egui::Align2::LEFT_CENTER, name, FontId::proportional(14.0), p.text);
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A clickable cell of the top bar, `w` wide and the bar's full height.
pub fn cell(ui: &mut egui::Ui, text: &str, w: f32, fill: Option<(Color32, Color32, CornerRadius)>) -> Response {
    let p = pal(ui);
    let h = ui.available_height();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    let painter = ui.painter();
    let color = match fill {
        Some((bg, fg, r)) => {
            painter.rect_filled(rect, r, bg);
            fg
        }
        None => {
            if resp.hovered() {
                painter.rect_filled(rect, 0, p.hover);
            }
            p.text
        }
    };
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, text, semibold(15.0), color);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A top-bar cell showing one icon.
pub fn icon_cell(ui: &mut egui::Ui, icon: &str, w: f32) -> Response {
    let p = pal(ui);
    let h = ui.available_height();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if resp.hovered() && ui.is_enabled() {
        ui.painter().rect_filled(rect, 0, p.hover);
    }
    let stroke = if ui.is_enabled() { p.text } else { p.weak.gamma_multiply(0.6) };
    crate::icons::paint(ui, icon, crate::icons::square(rect.center(), 20.0), p.panel, stroke);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// A divider between top-bar cells.
pub fn divider(ui: &mut egui::Ui) {
    let p = pal(ui);
    let h = ui.available_height();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(2.0, h), Sense::hover());
    ui.painter().rect_filled(rect, 0, p.line);
}

/// Status colours that stay readable on both surfaces.
pub fn good(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0x7B, 0xE0, 0xA0) } else { Color32::from_rgb(0x13, 0x80, 0x4A) }
}

pub fn bad(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0xFF, 0x8A, 0x8A) } else { Color32::from_rgb(0xC8, 0x1E, 0x1E) }
}

pub fn warn(ui: &egui::Ui) -> Color32 {
    if ui.visuals().dark_mode { Color32::from_rgb(0xFF, 0xC2, 0x66) } else { Color32::from_rgb(0xA3, 0x5F, 0x00) }
}

/// A highlighted note box (pale yellow in light mode, dim amber in dark).
pub fn note_box<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let p = pal(ui);
    egui::Frame::new()
        .fill(p.note_bg)
        .stroke(Stroke::new(2.0, p.note_line))
        .corner_radius(12)
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui)
        })
        .inner
}

/// The app's mark: an orange page with a folded corner and "amr" on it,
/// drawn into `rect` (a square) with a hard offset shadow.
pub fn logo(painter: &egui::Painter, rect: egui::Rect, dark: bool) {
    let s = rect.width() / 96.0;
    let at = |x: f32, y: f32| rect.min + Vec2::new(x, y) * s;
    let page = [(6.0, 6.0), (60.0, 6.0), (84.0, 30.0), (84.0, 84.0), (6.0, 84.0)];
    let shadow = if dark { Color32::BLACK } else { INK };
    painter.add(egui::Shape::convex_polygon(page.iter().map(|&(x, y)| at(x + 7.0, y + 7.0)).collect(), shadow, Stroke::NONE));
    let line = Stroke::new(4.0 * s, INK);
    painter.add(egui::Shape::convex_polygon(page.iter().map(|&(x, y)| at(x, y)).collect(), ORANGE, line));
    painter.add(egui::Shape::convex_polygon(vec![at(60.0, 6.0), at(60.0, 30.0), at(84.0, 30.0)], Color32::WHITE, line));
    painter.text(at(43.0, 55.0), egui::Align2::CENTER_CENTER, "amr", bold(32.0 * s), INK);
}

/// The same mark as a window icon.
pub fn window_icon() -> egui::IconData {
    let img = image::load_from_memory(include_bytes!("../assets/logo.png")).expect("bundled logo").to_rgba8();
    egui::IconData { width: img.width(), height: img.height(), rgba: img.into_raw() }
}

/// Width of each window button (minimize, maximize, close).
pub const WINDOW_BUTTON: f32 = 46.0;

/// Minimize, maximize/restore and close, drawn in the app's style.
pub fn window_buttons(ui: &mut egui::Ui, maximized: bool) {
    let p = pal(ui);
    let ctx = ui.ctx().clone();
    let h = ui.available_height().max(40.0);
    for (i, tip) in ["Minimize", if maximized { "Restore" } else { "Maximize" }, "Close"].into_iter().enumerate() {
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(WINDOW_BUTTON, h), Sense::click());
        let close = i == 2;
        let hot = resp.hovered();
        if hot {
            let bg = if close { Color32::from_rgb(232, 17, 35) } else { p.hover };
            ui.painter().rect_filled(rect.shrink2(Vec2::new(3.0, 8.0)), 10, bg);
        }
        let ink = if hot && close { Color32::WHITE } else { p.text };
        let stroke = Stroke::new(1.6, ink);
        let c = rect.center();
        let painter = ui.painter();
        match i {
            0 => {
                painter.line_segment([c + Vec2::new(-6.0, 0.0), c + Vec2::new(6.0, 0.0)], stroke);
            }
            1 if maximized => {
                painter.rect_stroke(egui::Rect::from_center_size(c + Vec2::new(-1.5, 1.5), Vec2::splat(9.0)), 2, stroke, egui::StrokeKind::Middle);
                painter.line_segment([c + Vec2::new(-3.0, -5.5), c + Vec2::new(5.5, -5.5)], stroke);
                painter.line_segment([c + Vec2::new(5.5, -5.5), c + Vec2::new(5.5, 3.0)], stroke);
            }
            1 => {
                painter.rect_stroke(egui::Rect::from_center_size(c, Vec2::splat(11.0)), 2, stroke, egui::StrokeKind::Middle);
            }
            _ => {
                painter.line_segment([c + Vec2::new(-5.5, -5.5), c + Vec2::new(5.5, 5.5)], stroke);
                painter.line_segment([c + Vec2::new(5.5, -5.5), c + Vec2::new(-5.5, 5.5)], stroke);
            }
        }
        let resp = resp.on_hover_text(tip);
        if resp.clicked() {
            ctx.send_viewport_cmd(match i {
                0 => egui::ViewportCommand::Minimized(true),
                1 => egui::ViewportCommand::Maximized(!maximized),
                _ => egui::ViewportCommand::Close,
            });
        }
    }
}

/// Invisible handles along the window's edges for resizing it, since the
/// app draws its own frame.
pub fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon as C, ResizeDirection as D};
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let r = ctx.content_rect();
    let (e, k) = (5.0, 14.0);
    let edges = [
        (egui::Rect::from_min_max(r.left_top() + Vec2::new(k, 0.0), r.right_top() + Vec2::new(-k, e)), D::North, C::ResizeNorth),
        (egui::Rect::from_min_max(r.left_bottom() + Vec2::new(k, -e), r.right_bottom() + Vec2::new(-k, 0.0)), D::South, C::ResizeSouth),
        (egui::Rect::from_min_max(r.left_top() + Vec2::new(0.0, k), r.left_bottom() + Vec2::new(e, -k)), D::West, C::ResizeWest),
        (egui::Rect::from_min_max(r.right_top() + Vec2::new(-e, k), r.right_bottom() + Vec2::new(0.0, -k)), D::East, C::ResizeEast),
        (egui::Rect::from_min_size(r.left_top(), Vec2::splat(k)), D::NorthWest, C::ResizeNorthWest),
        (egui::Rect::from_min_size(r.right_top() - Vec2::new(k, 0.0), Vec2::splat(k)), D::NorthEast, C::ResizeNorthEast),
        (egui::Rect::from_min_size(r.left_bottom() - Vec2::new(0.0, k), Vec2::splat(k)), D::SouthWest, C::ResizeSouthWest),
        (egui::Rect::from_min_size(r.right_bottom() - Vec2::splat(k), Vec2::splat(k)), D::SouthEast, C::ResizeSouthEast),
    ];
    for (i, (rect, dir, cursor)) in edges.into_iter().enumerate() {
        egui::Area::new(egui::Id::unique(("resize-edge", i)))
            .order(egui::Order::Foreground)
            .fixed_pos(rect.min)
            .show(ctx, |ui| {
                let (_, resp) = ui.allocate_exact_size(rect.size(), Sense::drag());
                if resp.hovered() || resp.dragged() {
                    ctx.set_cursor_icon(cursor);
                }
                if resp.drag_started() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
                }
            });
    }
}
