//! Fill & Sign: type straight into a form's fields on the page.

use crate::theme;
use amrpdf_core::forms::{Field, FieldKind, Widget};
use eframe::egui::{self, text::LayoutJob, Color32, FontId, Rect, Sense, Stroke, TextFormat, Vec2};

/// Light blue, like the field highlight in other PDF readers.
const FIELD: Color32 = Color32::from_rgb(222, 234, 255);
const FIELD_HOVER: Color32 = Color32::from_rgb(204, 222, 255);

/// Whether a field can be filled in here.
pub fn fillable(f: &Field) -> bool {
    !f.read_only && matches!(f.kind, FieldKind::Text | FieldKind::Checkbox | FieldKind::Radio | FieldKind::Choice)
}

/// Draw an editor for one widget of `field` at screen rect `r`, editing `value`.
pub fn widget(ui: &mut egui::Ui, r: Rect, zoom: f32, field: &Field, w: &Widget, value: &mut String, id: egui::Id) {
    match field.kind {
        FieldKind::Text => text(ui, r, zoom, field, value, id),
        FieldKind::Checkbox | FieldKind::Radio => check(ui, r, field, w, value, id),
        FieldKind::Choice => choice(ui, r, zoom, field, value, id),
        _ => {}
    }
}

fn font_size(field: &Field, h: f32, zoom: f32) -> f32 {
    let pts = if field.font_size > 0.0 {
        field.font_size
    } else if field.multiline {
        10.0_f32.min(h * 0.8)
    } else {
        (h * 0.65).clamp(4.0, 12.0)
    };
    pts * zoom
}

fn text(ui: &mut egui::Ui, r: Rect, zoom: f32, field: &Field, value: &mut String, id: egui::Id) {
    let size = font_size(field, r.height() / zoom, zoom);
    let pad = (2.0 * zoom).min(r.height() * 0.2);
    // An opaque fill hides the old value drawn on the page underneath.
    ui.painter().rect_filled(r, 1, FIELD);
    let mut edit = if field.multiline { egui::TextEdit::multiline(value) } else { egui::TextEdit::singleline(value) };
    edit = edit
        .id(id)
        .frame(egui::Frame::NONE)
        .font(FontId::proportional(size))
        .text_color(Color32::BLACK)
        .margin(egui::Margin::symmetric(pad as i8, 0))
        .desired_width(r.width() - pad * 2.0)
        .min_size(r.size())
        .align(if field.multiline { egui::Align2::LEFT_TOP } else { egui::Align2::LEFT_CENTER });
    if let Some(n) = field.max_len {
        edit = edit.char_limit(n);
    }
    let mut comb_layout;
    if let Some(n) = field.comb.filter(|n| *n > 0) {
        // One character per box: monospace glyphs spaced to the box width.
        let cell = r.width() / n as f32;
        let glyph = size * 0.6;
        comb_layout = move |ui: &egui::Ui, buf: &dyn egui::TextBuffer, _wrap: f32| {
            let mut job = LayoutJob::default();
            let fmt = TextFormat { font_id: FontId::monospace(size), color: Color32::BLACK, extra_letter_spacing: cell - glyph, ..Default::default() };
            job.append(buf.as_str(), ((cell - glyph) / 2.0 - pad).max(0.0), fmt);
            ui.fonts_mut(|f| f.layout_job(job))
        };
        edit = edit.layouter(&mut comb_layout);
        for i in 1..n {
            let x = r.left() + cell * i as f32;
            ui.painter().line_segment([egui::pos2(x, r.bottom() - r.height() * 0.3), egui::pos2(x, r.bottom())], Stroke::new(1.0, Color32::from_gray(150)));
        }
    }
    let resp = ui.put(r, edit);
    outline(ui, r, resp.has_focus(), resp.hovered());
    resp.on_hover_text(&field.label);
}

fn check(ui: &mut egui::Ui, r: Rect, field: &Field, w: &Widget, value: &mut String, id: egui::Id) {
    let Some(on) = &w.on else { return };
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let checked = value == on;
    if resp.clicked() {
        *value = if checked { "Off".to_string() } else { on.clone() };
    }
    let p = ui.painter();
    let radio = field.kind == FieldKind::Radio;
    let fill = if resp.hovered() { FIELD_HOVER } else { FIELD };
    if radio {
        p.circle_filled(r.center(), r.width().min(r.height()) / 2.0, fill);
    } else {
        p.rect_filled(r, 1, fill);
    }
    if value == on {
        let s = r.width().min(r.height());
        if radio {
            p.circle_filled(r.center(), s * 0.25, Color32::BLACK);
        } else {
            let c = r.center();
            let pts = [c + Vec2::new(-0.3, 0.0) * s, c + Vec2::new(-0.08, 0.22) * s, c + Vec2::new(0.32, -0.25) * s];
            p.line_segment([pts[0], pts[1]], Stroke::new(s * 0.12, Color32::BLACK));
            p.line_segment([pts[1], pts[2]], Stroke::new(s * 0.12, Color32::BLACK));
        }
    }
    outline(ui, r, resp.has_focus(), resp.hovered());
    resp.on_hover_text(&field.label);
}

fn choice(ui: &mut egui::Ui, r: Rect, zoom: f32, field: &Field, value: &mut String, id: egui::Id) {
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(r, 1, if resp.hovered() { FIELD_HOVER } else { FIELD });
    let size = font_size(field, r.height() / zoom, zoom);
    let pad = 2.0 * zoom;
    p.with_clip_rect(r).text(r.left_center() + Vec2::new(pad, 0.0), egui::Align2::LEFT_CENTER, value.as_str(), FontId::proportional(size), Color32::BLACK);
    let a = r.right_center() - Vec2::new(r.height().min(16.0 * zoom) * 0.5 + pad, 0.0);
    let t = (r.height() * 0.15).min(4.0 * zoom);
    p.add(egui::Shape::convex_polygon(vec![a + Vec2::new(-t, -t * 0.5), a + Vec2::new(t, -t * 0.5), a + Vec2::new(0.0, t * 0.7)], Color32::from_gray(80), Stroke::NONE));
    outline(ui, r, false, resp.hovered());
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(r.width().max(120.0));
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for o in &field.options {
                if ui.selectable_label(value == o, o).clicked() {
                    *value = o.clone();
                    ui.close();
                }
            }
        });
    });
    resp.on_hover_text(&field.label);
}

fn outline(ui: &egui::Ui, r: Rect, focus: bool, hover: bool) {
    if focus {
        ui.painter().rect_stroke(r, 1, Stroke::new(2.0, theme::INK), egui::StrokeKind::Outside);
    } else if hover {
        ui.painter().rect_stroke(r, 1, Stroke::new(1.0, Color32::from_rgb(70, 110, 200)), egui::StrokeKind::Outside);
    }
}
