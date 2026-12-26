//! Panels for editing, forms, certificates, OCR, measuring, media,
//! JavaScript, standards, print production, search index and guided actions.

use crate::theme;
use super::{truncate, Action, App, Mode};
use crate::util::human_size;
use eframe::egui::{self, Color32, Painter, Pos2, Rect, RichText, Stroke, TextureHandle, Vec2};
use amrpdf_core::annotate::{self, Comment};
use amrpdf_core::edit::{self, LinkTarget};
use amrpdf_core::forms::{self, NewField};
use amrpdf_core::overlay::{self, Overlay};
use amrpdf_core::redact::Redaction;
use amrpdf_core::sign::{self, SignOptions, SignatureInfo, Signer};
use amrpdf_core::{html, accessibility, attachments, batch, export, index, javascript, ocr, pdfa, pii, preflight, text, xfdf, Color, ViewRect};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc};

type Job = mpsc::Receiver<Result<(Vec<u8>, usize), String>>;

pub(super) struct Measurement {
    pub page: usize,
    pub a: (f32, f32),
    pub b: (f32, f32),
    pub area: bool,
}

/// Derived information about the current file, recomputed when it changes.
#[derive(Default)]
struct Cache {
    key: usize,
    attachments: Option<Vec<attachments::Attachment>>,
    scripts: Option<Vec<javascript::Script>>,
    links: Option<Vec<edit::LinkInfo>>,
    a11y: Option<Vec<accessibility::Check>>,
    pdfa: Option<Vec<pdfa::Issue>>,
    preflight: Option<Result<preflight::Report, String>>,
    sigs: Option<(Vec<SignatureInfo>, Vec<(String, usize)>)>,
}

pub(super) struct Extra {
    find: String,
    replace: String,
    retype_text: String,
    link_url: String,
    link_to_page: bool,
    link_page: usize,
    crop_all: bool,
    field_name: String,
    field_kind: usize,
    field_options: String,
    signer: Option<Arc<Signer>>,
    id_name: String,
    id_email: String,
    id_password: String,
    sign_reason: String,
    sign_location: String,
    ocr_dir: Option<PathBuf>,
    ocr_force: bool,
    ocr_dpi: f32,
    ocr_job: Option<Job>,
    html_job: Option<HtmlJob>,
    private: Option<PrivateScan>,
    pii_job: Option<PiiJob>,
    pub(super) measure_ratio: f32,
    pub(super) measure_unit: String,
    pub(super) measurements: Vec<Measurement>,
    pending_attachment: Option<(String, Vec<u8>)>,
    js_name: String,
    js_code: String,
    a11y_lang: String,
    a11y_title: String,
    pdfa_raster: bool,
    bleed_mm: f32,
    index_dir: Option<PathBuf>,
    index_query: String,
    index_hits: Vec<index::IndexHit>,
    index_status: String,
    batch_preset: usize,
    batch_steps: String,
    visual: Option<(TextureHandle, f32, usize)>,
    cache: Cache,
}

impl Default for Extra {
    fn default() -> Self {
        Extra {
            find: String::new(),
            replace: String::new(),
            retype_text: String::new(),
            link_url: "https://".into(),
            link_to_page: false,
            link_page: 1,
            crop_all: false,
            field_name: String::new(),
            field_kind: 0,
            field_options: "Option 1, Option 2".into(),
            signer: None,
            id_name: String::new(),
            id_email: String::new(),
            id_password: String::new(),
            sign_reason: String::new(),
            sign_location: String::new(),
            ocr_dir: None,
            ocr_force: false,
            ocr_dpi: 300.0,
            ocr_job: None,
            html_job: None,
            private: None,
            pii_job: None,
            measure_ratio: 1.0,
            measure_unit: "mm".into(),
            measurements: Vec::new(),
            pending_attachment: None,
            js_name: "init".into(),
            js_code: String::new(),
            a11y_lang: "en-US".into(),
            a11y_title: String::new(),
            pdfa_raster: false,
            bleed_mm: 3.0,
            index_dir: None,
            index_query: String::new(),
            index_hits: Vec::new(),
            index_status: String::new(),
            batch_preset: 0,
            batch_steps: batch::presets()[0].steps.into(),
            visual: None,
            cache: Cache::default(),
        }
    }
}

const FIELD_KINDS: [&str; 5] = ["Text", "Multi-line text", "Checkbox", "Dropdown", "Signature"];

/// A web page being converted in the background.
struct HtmlJob {
    rx: mpsc::Receiver<Result<html::Converted, String>>,
    path: PathBuf,
    /// The document that was open when it started.
    open: Option<Arc<Vec<u8>>>,
}

type PiiResult = Result<pii::Report, String>;

/// A private info search running in the background.
struct PiiJob {
    rx: mpsc::Receiver<PiiResult>,
    bytes: Arc<Vec<u8>>,
    done: Arc<AtomicUsize>,
    pages: usize,
}

/// Search results being reviewed, and the exact document they belong to.
struct PrivateScan {
    bytes: Arc<Vec<u8>>,
    items: Vec<(bool, pii::Finding)>,
    unchecked: Vec<usize>,
}

/// Outline findings on the page. The text stays readable until it's applied.
pub(super) fn draw_findings(x: &Extra, painter: &egui::Painter, origin: egui::Pos2, zoom: f32, page: usize) {
    for (on, f) in x.private.iter().flat_map(|s| &s.items).filter(|(_, f)| f.page == page) {
        let r = f.redaction().rect;
        let r = egui::Rect::from_min_size(origin + egui::vec2(r.x, r.y) * zoom, egui::vec2(r.w, r.h) * zoom);
        if *on {
            painter.rect_filled(r, 2, theme::PINK.gamma_multiply(0.3));
            painter.rect_stroke(r, 2, egui::Stroke::new(1.5, theme::INK), egui::StrokeKind::Outside);
        } else {
            painter.rect_stroke(r, 2, egui::Stroke::new(1.0, egui::Color32::GRAY), egui::StrokeKind::Outside);
        }
    }
}

fn heading(ui: &mut egui::Ui, s: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(s).font(theme::semibold(15.0)));
}

fn note(ui: &mut egui::Ui, s: &str) {
    ui.label(RichText::new(s).weak().small());
}

fn open_in_file_manager(p: &Path) {
    let _ = std::fs::create_dir_all(p);
    #[cfg(target_os = "windows")]
    let cmd = "explorer";
    #[cfg(target_os = "macos")]
    let cmd = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let cmd = "xdg-open";
    let _ = std::process::Command::new(cmd).arg(p).spawn();
}

/// Length in page millimetres between two view points.
fn mm(a: (f32, f32), b: (f32, f32)) -> f32 {
    ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() * 25.4 / 72.0
}

impl Extra {
    pub(super) fn measure_label(&self, m: &Measurement) -> String {
        let r = self.measure_ratio;
        let u = &self.measure_unit;
        if m.area {
            let w = (m.b.0 - m.a.0).abs() * 25.4 / 72.0 * r;
            let h = (m.b.1 - m.a.1).abs() * 25.4 / 72.0 * r;
            format!("{:.2} × {:.2} = {:.2} {u}²", w, h, w * h)
        } else {
            format!("{:.2} {u}", mm(m.a, m.b) * r)
        }
    }
}

/// Draw saved measurements on page `page` whose top-left is `origin`.
pub(super) fn draw_measurements(x: &Extra, painter: &Painter, origin: Pos2, zoom: f32, page: usize) {
    let col = Color32::from_rgb(230, 80, 20);
    for m in x.measurements.iter().filter(|m| m.page == page) {
        let a = origin + Vec2::new(m.a.0, m.a.1) * zoom;
        let b = origin + Vec2::new(m.b.0, m.b.1) * zoom;
        if m.area {
            let r = Rect::from_two_pos(a, b);
            painter.rect_filled(r, 0.0, Color32::from_rgba_unmultiplied(230, 80, 20, 30));
            painter.rect_stroke(r, 0.0, Stroke::new(1.5, col), egui::StrokeKind::Inside);
        } else {
            painter.line_segment([a, b], Stroke::new(2.0, col));
            painter.circle_filled(a, 3.0, col);
            painter.circle_filled(b, 3.0, col);
        }
        let label = x.measure_label(m);
        let pos = Pos2::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0 - 10.0);
        let galley = painter.layout_no_wrap(label, egui::FontId::proportional(12.0), Color32::WHITE);
        let r = Rect::from_center_size(pos, galley.size() + Vec2::splat(6.0));
        painter.rect_filled(r, 3.0, col);
        painter.galley(r.min + Vec2::splat(3.0), galley, Color32::WHITE);
    }
}

impl App {
    fn sync_cache(&mut self, bytes: &Arc<Vec<u8>>) {
        let key = Arc::as_ptr(bytes) as usize;
        if self.x.cache.key != key {
            self.x.cache = Cache { key, ..Default::default() };
        }
    }

    fn save_file(&mut self, default_name: &str, filter: (&str, &[&str]), data: &[u8]) {
        if let Some(p) = rfd::FileDialog::new().add_filter(filter.0, filter.1).set_file_name(default_name).save_file() {
            match std::fs::write(&p, data) {
                Ok(()) => self.status = format!("Saved {} ({})", p.display(), human_size(data.len())),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
    }

    fn stem(&self) -> String {
        self.doc.as_ref().map(|d| d.title().trim_end_matches(".pdf").to_string()).unwrap_or_else(|| "document".into())
    }

    // ------------------------------------------------------------ page input

    /// Handle a click for the tools in this module. Returns false if the
    /// mode isn't one of ours.
    pub(super) fn extra_click(&mut self, page: usize, x: f32, y: f32) -> bool {
        match self.mode {
            Mode::PlaceAttachment => {
                let Some((name, data)) = self.x.pending_attachment.take() else {
                    self.error = Some("Choose a file first.".into());
                    return true;
                };
                self.mode = Mode::None;
                self.edit(format!("Attached {name}"), Box::new(move |b| attachments::attach_to_page(b, page, x - 7.0, y - 10.0, &name, &data)));
                true
            }
            _ => false,
        }
    }

    /// Handle a drag for the tools in this module.
    pub(super) fn extra_drag(&mut self, page: usize, rect: ViewRect, line: ((f32, f32), (f32, f32))) -> bool {
        match self.mode {
            Mode::MeasureDistance => {
                self.x.measurements.push(Measurement { page, a: line.0, b: line.1, area: false });
                self.status = format!("Distance: {}", self.x.measure_label(self.x.measurements.last().unwrap()));
            }
            Mode::MeasureArea => {
                self.x.measurements.push(Measurement { page, a: (rect.x, rect.y), b: (rect.x + rect.w, rect.y + rect.h), area: true });
                self.status = format!("Area: {}", self.x.measure_label(self.x.measurements.last().unwrap()));
            }
            Mode::Retype => {
                let t = self.x.retype_text.clone();
                if t.trim().is_empty() {
                    self.error = Some("Type the replacement text first.".into());
                    return true;
                }
                let size = self.font_size.min(rect.h.max(4.0));
                let color = self.color();
                self.edit("Retyped text".into(), Box::new(move |b| edit::retype(b, page, rect, &t, size, color, Color::WHITE)));
            }
            Mode::Crop => {
                let pages = if self.x.crop_all { Vec::new() } else { vec![page] };
                self.mode = Mode::None;
                self.edit("Cropped".into(), Box::new(move |b| edit::crop(b, &pages, rect)));
            }
            Mode::Link => {
                let target = if self.x.link_to_page {
                    LinkTarget::Page(self.x.link_page.saturating_sub(1))
                } else {
                    LinkTarget::Url(self.x.link_url.trim().to_string())
                };
                self.edit("Added link".into(), Box::new(move |b| edit::add_link(b, page, rect, target)));
            }
            Mode::AddField => {
                let n = self.form_values.len() + 1;
                let name = if self.x.field_name.trim().is_empty() { format!("{}{n}", FIELD_KINDS[self.x.field_kind].split(' ').next_back().unwrap_or("field").to_lowercase()) } else { self.x.field_name.trim().to_string() };
                let kind = match self.x.field_kind {
                    0 => NewField::Text { multiline: false },
                    1 => NewField::Text { multiline: true },
                    2 => NewField::Checkbox,
                    3 => NewField::Dropdown(self.x.field_options.split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()),
                    _ => NewField::Signature,
                };
                self.x.field_name.clear();
                self.edit(format!("Added field {name}"), Box::new(move |b| forms::add_field(b, page, rect, &name, kind)));
            }
            Mode::SignBox => {
                let opts = SignOptions { page, rect: Some(rect), ..self.sign_options() };
                self.mode = Mode::None;
                self.sign_with(opts);
            }
            _ => return false,
        }
        true
    }

    /// Finish background jobs (OCR and the private info search).
    pub(super) fn poll_jobs(&mut self, ctx: &egui::Context) {
        self.poll_private_info(ctx);
        self.poll_html(ctx);
        let Some(rx) = &self.x.ocr_job else { return };
        match rx.try_recv() {
            Ok(Ok((out, words))) => {
                self.x.ocr_job = None;
                if words == 0 {
                    self.status = "OCR finished: no new text found (pages may already contain text).".into();
                } else {
                    self.edit(format!("OCR: recognised {words} words"), Box::new(move |_| Ok(out)));
                }
            }
            Ok(Err(e)) => {
                self.x.ocr_job = None;
                self.error = Some(e);
            }
            Err(mpsc::TryRecvError::Empty) => ctx.request_repaint_after(std::time::Duration::from_millis(200)),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.x.ocr_job = None;
                self.error = Some("OCR stopped unexpectedly".into());
            }
        }
    }

    // ---------------------------------------------------------------- panels

    pub(super) fn edit_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        heading(ui, "Find and replace text");
        egui::Grid::new("fr").num_columns(2).show(ui, |ui| {
            ui.label("Find");
            ui.text_edit_singleline(&mut self.x.find);
            ui.end_row();
            ui.label("Replace with");
            ui.text_edit_singleline(&mut self.x.replace);
            ui.end_row();
        });
        if ui.add_enabled(!self.x.find.is_empty(), egui::Button::new("Replace all")).clicked() {
            match edit::replace_text(bytes, &self.x.find, &self.x.replace, &[]) {
                Ok((_, 0)) => self.error = Some(format!("“{}” wasn't found as editable text. It may be part of a scanned image or split into pieces in the file. Use “Retype an area” below instead.", self.x.find)),
                Ok((out, n)) => actions.push(Action::Edit(format!("Replaced {n} occurrence(s)"), Box::new(move |_| Ok(out)))),
                Err(e) => self.error = Some(e.to_string()),
            }
        }
        note(ui, "Edits the document's own text. New text must fit the original font's characters.");
        ui.separator();
        heading(ui, "Retype an area");
        ui.add(egui::TextEdit::multiline(&mut self.x.retype_text).desired_rows(2).hint_text("New text"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.font_size).range(4.0..=72.0).suffix(" pt"));
            ui.color_edit_button_rgb(&mut self.color);
        });
        self.mode_button(ui, Mode::Retype, "□ Drag over the text to replace");
        note(ui, "Covers the area with white and types the new text on top. Works on scans too.");
        ui.separator();
        heading(ui, "Links");
        ui.radio_value(&mut self.x.link_to_page, false, "Web address");
        ui.add_enabled(!self.x.link_to_page, egui::TextEdit::singleline(&mut self.x.link_url));
        ui.horizontal(|ui| {
            ui.radio_value(&mut self.x.link_to_page, true, "Page");
            let n = self.doc.as_ref().map(|d| d.sizes.len()).unwrap_or(1);
            ui.add_enabled(self.x.link_to_page, egui::DragValue::new(&mut self.x.link_page).range(1..=n));
        });
        self.mode_button(ui, Mode::Link, "Drag to add a link");
        let links = self.x.cache.links.get_or_insert_with(|| edit::list_links(bytes).unwrap_or_default());
        for l in links.iter() {
            let t = match &l.target {
                LinkTarget::Url(u) => truncate(u, 40),
                LinkTarget::Page(p) => format!("page {}", p + 1),
            };
            if ui.link(format!("p{} → {t}", l.page + 1)).clicked() {
                actions.push(Action::GoTo(l.page));
            }
        }
        ui.separator();
        heading(ui, "Crop pages");
        ui.checkbox(&mut self.x.crop_all, "Apply to all pages");
        self.mode_button(ui, Mode::Crop, "Drag the area to keep");
    }

    pub(super) fn forms_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        heading(ui, "Add a field");
        egui::Grid::new("nf").num_columns(2).show(ui, |ui| {
            ui.label("Name");
            ui.add(egui::TextEdit::singleline(&mut self.x.field_name).hint_text("automatic"));
            ui.end_row();
            ui.label("Type");
            egui::ComboBox::from_id_salt("fieldkind").selected_text(FIELD_KINDS[self.x.field_kind]).show_ui(ui, |ui| {
                for (i, k) in FIELD_KINDS.iter().enumerate() {
                    ui.selectable_value(&mut self.x.field_kind, i, *k);
                }
            });
            ui.end_row();
            if self.x.field_kind == 3 {
                ui.label("Choices");
                ui.text_edit_singleline(&mut self.x.field_options);
                ui.end_row();
            }
        });
        self.mode_button(ui, Mode::AddField, "+ Drag on the page to place it");
        note(ui, "Signature fields mark where someone should sign with a digital ID (see “Certificates”).");
        ui.separator();
        heading(ui, &format!("Fields ({})", self.form_values.len()));
        let mut remove = None;
        for (f, _) in &self.form_values {
            ui.horizontal(|ui| {
                if ui.small_button("✕").on_hover_text("Remove field").clicked() {
                    remove = Some(f.name.clone());
                }
                ui.label(format!("{} · {:?}", truncate(&f.name, 28), f.kind));
            });
        }
        if let Some(name) = remove {
            actions.push(Action::Edit(format!("Removed field {name}"), Box::new(move |b| forms::remove_field(b, &name))));
        }
        ui.separator();
        heading(ui, "Flatten");
        note(ui, "Burns field values into the page so they can no longer be changed.");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Flatten fields").clicked() {
                actions.push(Action::Edit("Flattened form".into(), Box::new(|b| forms::flatten(b, false))));
            }
            if ui.button("Flatten fields + comments").clicked() {
                actions.push(Action::Edit("Flattened form and comments".into(), Box::new(|b| forms::flatten(b, true))));
            }
        });
        note(ui, "To fill in fields, use Fill & Sign.");
    }

    fn sign_options(&self) -> SignOptions {
        SignOptions { reason: self.x.sign_reason.clone(), location: self.x.sign_location.clone(), ..Default::default() }
    }

    fn sign_with(&mut self, opts: SignOptions) {
        let Some(signer) = self.x.signer.clone() else {
            self.error = Some("Open or create a digital ID first.".into());
            return;
        };
        if self.doc.as_ref().is_some_and(|d| d.password.is_some()) {
            self.keep_protection = false;
        }
        self.edit(format!("Digitally signed as {}", signer.name), Box::new(move |b| sign::sign(b, &signer, &opts)));
        self.status = "Signed. Save now: changing the document after signing invalidates the signature.".into();
    }

    pub(super) fn certificate_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        let _ = actions;
        heading(ui, "Your digital ID");
        if let Some(s) = &self.x.signer {
            ui.colored_label(theme::good(ui), format!("✓ Signing as {}", s.name));
            if ui.small_button("Use a different ID").clicked() {
                self.x.signer = None;
            }
        } else {
            ui.add(egui::TextEdit::singleline(&mut self.x.id_password).password(true).hint_text("ID password"));
            if ui.button("Open digital ID (.p12 / .pfx)…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Digital ID", &["p12", "pfx"]).pick_file() {
                    match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|d| Signer::from_pkcs12(&d, &self.x.id_password).map_err(|e| e.to_string())) {
                        Ok(s) => {
                            self.status = format!("Loaded digital ID for {}", s.name);
                            self.x.signer = Some(Arc::new(s));
                        }
                        Err(e) => self.error = Some(e),
                    }
                }
            }
            ui.collapsing("Create a new digital ID", |ui| {
                egui::Grid::new("newid").num_columns(2).show(ui, |ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut self.x.id_name);
                    ui.end_row();
                    ui.label("E-mail");
                    ui.text_edit_singleline(&mut self.x.id_email);
                    ui.end_row();
                });
                let ok = !self.x.id_name.trim().is_empty() && self.x.id_password.len() >= 4;
                if !ok {
                    note(ui, "Enter a name and an ID password (4+ characters) above.");
                }
                if ui.add_enabled(ok, egui::Button::new("Create and save…")).clicked() {
                    let res = Signer::self_signed(self.x.id_name.trim(), Some(self.x.id_email.trim()), 5)
                        .and_then(|s| s.to_pkcs12(&self.x.id_password).map(|p| (s, p)));
                    match res {
                        Ok((s, p12)) => {
                            let name = format!("{}.p12", s.name.replace(' ', "_"));
                            self.save_file(&name, ("Digital ID", &["p12"]), &p12);
                            self.x.signer = Some(Arc::new(s));
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                note(ui, "A self-signed ID proves the document wasn't changed after signing. It doesn't prove who you are unless the recipient trusts your ID file. IDs from a certificate authority or a government eID (.p12) work too.");
            });
        }
        ui.separator();
        heading(ui, "Sign");
        egui::Grid::new("signopts").num_columns(2).show(ui, |ui| {
            ui.label("Reason");
            ui.text_edit_singleline(&mut self.x.sign_reason);
            ui.end_row();
            ui.label("Location");
            ui.text_edit_singleline(&mut self.x.sign_location);
            ui.end_row();
        });
        let (sigs, empty) = self.x.cache.sigs.get_or_insert_with(|| (sign::verify(bytes).unwrap_or_default(), sign::unsigned_fields(bytes).unwrap_or_default())).clone();
        let has = self.x.signer.is_some();
        let mut todo = None;
        ui.add_enabled_ui(has, |ui| {
            for (f, p) in &empty {
                if ui.button(format!("Sign field “{f}” (page {})", p + 1)).clicked() {
                    todo = Some(SignOptions { field: Some(f.clone()), ..self.sign_options() });
                }
            }
            self.mode_button(ui, Mode::SignBox, "□ Drag to place a visible signature");
            if ui.button("Sign invisibly").clicked() {
                todo = Some(self.sign_options());
            }
        });
        if let Some(o) = todo {
            self.sign_with(o);
        }
        note(ui, "Sign as the last step and save straight away: any later change made in Amr's PDF Editor invalidates the signature.");
        ui.separator();
        heading(ui, &format!("Signatures in this document ({})", sigs.len()));
        for s in &sigs {
            let (c, t) = if s.valid { (theme::good(ui), "✓ Valid") } else { (theme::bad(ui), "✕ Invalid") };
            ui.colored_label(c, format!("{t}: {}", if s.signer.is_empty() { "unknown signer" } else { &s.signer }));
            let date = s.signed_at.trim_start_matches("D:");
            if date.len() >= 12 {
                note(ui, &format!("{}-{}-{} {}:{} UTC {}", &date[0..4], &date[4..6], &date[6..8], &date[8..10], &date[10..12], if s.reason.is_empty() { String::new() } else { format!("· {}", s.reason) }));
            }
            if let Some(p) = &s.problem {
                ui.label(RichText::new(p).color(theme::bad(ui)).small());
            }
            if s.modified_after {
                note(ui, "The file was changed or signed again after this signature.");
            }
            if s.self_signed {
                note(ui, "Self-signed ID: check with the signer that this ID is really theirs.");
            }
        }
        for (f, p) in &empty {
            ui.label(format!("○ Unsigned field “{f}” on page {}", p + 1));
        }
        ui.separator();
        heading(ui, "Request signatures (offline)");
        note(ui, "Add empty signature fields in “Prepare a form”, then send the PDF. Each person signs their field with Amr's PDF Editor or any PDF reader. Each signature is added without changing earlier ones, so they all stay valid.");
    }

    pub(super) fn ocr_panel(&mut self, ui: &mut egui::Ui) {
        let custom_ok = self.x.ocr_dir.as_deref().is_none_or(ocr::models_present);
        let present = custom_ok && (self.x.ocr_dir.is_some() || ocr::has_bundled_models() || ocr::models_present(&ocr::default_model_dir()));
        heading(ui, "Recognise text in scanned pages");
        note(ui, "Adds an invisible text layer so scans become searchable and copyable. The page image is not changed. Runs entirely on this computer.");
        ui.add_space(4.0);
        ui.label(RichText::new(format!("Models: {}", ocr::model_source(self.x.ocr_dir.as_deref()))).small());
        if !present {
            ui.colored_label(theme::warn(ui), "OCR models not found");
            note(ui, "Put text-detection.onnx and text-recognition.onnx in the chosen folder. The ocrs project publishes them at:");
            for (_, url) in ocr::MODEL_URLS {
                ui.hyperlink_to(RichText::new(url).small(), url);
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button("Use my own models…").clicked() {
                if let Some(d) = rfd::FileDialog::new().pick_folder() {
                    self.x.ocr_dir = Some(d);
                }
            }
            if self.x.ocr_dir.is_some() && ui.button("Use built-in models").clicked() {
                self.x.ocr_dir = None;
            }
            if ui.button("Models folder").on_hover_text("Models placed here replace the built-in ones").clicked() {
                open_in_file_manager(&ocr::default_model_dir());
            }
        });
        if ocr::has_bundled_models() {
            note(ui, "Built-in models: ocrs (github.com/robertknight/ocrs-models), trained on the HierText dataset by Google Research, CC BY-SA 4.0.");
        }
        ui.separator();
        ui.add(egui::Slider::new(&mut self.x.ocr_dpi, 150.0..=400.0).text("DPI"));
        ui.checkbox(&mut self.x.ocr_force, "Also pages that already contain text");
        if self.x.ocr_job.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Recognising text…");
            });
        } else if ui.add_enabled(present, egui::Button::new("⌕ Recognise text")).clicked() {
            let Some(doc) = &self.doc else { return };
            let (bytes, dir, dpi, force) = (doc.bytes.clone(), self.x.ocr_dir.clone(), self.x.ocr_dpi, self.x.ocr_force);
            let (tx, rx) = mpsc::channel();
            std::thread::Builder::new()
                .stack_size(64 << 20)
                .spawn(move || {
                    let r = ocr::Ocr::open(dir.as_deref()).and_then(|o| ocr::ocr_pdf(&bytes, &o, &[], dpi, force)).map_err(|e| e.to_string());
                    let _ = tx.send(r);
                })
                .ok();
            self.x.ocr_job = Some(rx);
        }
    }

    /// Convert a web page and open the result.
    pub(super) fn start_html(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        let p = path.clone();
        std::thread::spawn(move || {
            let _ = tx.send(html::to_pdf(&p).map_err(|e| e.to_string()));
        });
        self.status = format!("Converting {} to PDF…", path.file_name().unwrap_or_default().to_string_lossy());
        self.x.html_job = Some(HtmlJob { rx, path, open: self.doc.as_ref().map(|d| d.bytes.clone()) });
    }

    fn poll_html(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.x.html_job else { return };
        let result = match job.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Err(mpsc::TryRecvError::Disconnected) => Err("The conversion stopped unexpectedly".into()),
            Ok(r) => r,
        };
        let job = self.x.html_job.take().expect("checked above");
        self.status.clear();
        let same = match (&self.doc, &job.open) {
            (Some(d), Some(b)) => Arc::ptr_eq(&d.bytes, b),
            (None, None) => true,
            _ => false,
        };
        match result {
            // Don't throw away work done in the meantime.
            Ok(_) if !same => self.error = Some("The open document changed while the web page was being converted, so it was left open. Save it, then open the web page again.".into()),
            Ok(c) => {
                self.set_doc(None, c.pdf, None);
                let Some(doc) = &mut self.doc else { return };
                doc.dirty = true;
                doc.suggested = job.path.file_stem().map(|s| format!("{}.pdf", s.to_string_lossy()));
                let left_out = match c.blocked {
                    0 => String::new(),
                    1 => " 1 online item was left out to keep it private.".into(),
                    n => format!(" {n} online items were left out to keep it private."),
                };
                self.status = format!("Converted to PDF.{left_out} Save it to keep it.");
            }
            Err(e) => self.error = Some(e),
        }
    }

    pub(super) fn searching_private_info(&self) -> bool {
        self.x.pii_job.is_some() || self.x.html_job.is_some()
    }

    pub(super) fn start_private_info(&mut self) {
        // Typed form answers count too.
        self.apply_form_values();
        let Some(doc) = &self.doc else { return };
        let (bytes, dir, pages) = (doc.bytes.clone(), self.x.ocr_dir.clone(), doc.sizes.len());
        let done = Arc::new(AtomicUsize::new(0));
        let (tx, rx) = mpsc::channel();
        let (b, d) = (bytes.clone(), done.clone());
        std::thread::Builder::new()
            .stack_size(64 << 20)
            .spawn(move || {
                let ocr = ocr::Ocr::open(dir.as_deref()).ok();
                let r = pii::find(&b, ocr.as_ref(), &|n| d.store(n, Ordering::Relaxed)).map_err(|e| e.to_string());
                let _ = tx.send(r);
            })
            .ok();
        self.x.private = None;
        self.x.pii_job = Some(PiiJob { rx, bytes, done, pages });
    }

    fn poll_private_info(&mut self, ctx: &egui::Context) {
        let Some(job) = &self.x.pii_job else { return };
        let result = match job.rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => return ctx.request_repaint_after(std::time::Duration::from_millis(100)),
            Err(mpsc::TryRecvError::Disconnected) => Err("The search stopped unexpectedly".into()),
            Ok(r) => r,
        };
        let job = self.x.pii_job.take().expect("checked above");
        match result {
            // The document changed meanwhile: positions may no longer match.
            Ok(_) if !self.doc.as_ref().is_some_and(|d| Arc::ptr_eq(&d.bytes, &job.bytes)) => {
                self.status = "The document changed during the search. Search again.".into();
            }
            Ok(r) => {
                self.status = format!("Found {} possible private detail(s). Check them before applying.", r.findings.len());
                self.x.private = Some(PrivateScan { bytes: job.bytes, items: r.findings.into_iter().map(|f| (f.kind.on_by_default(), f)).collect(), unchecked: r.unchecked });
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// Findings the user left ticked.
    pub(super) fn ticked_findings(&self) -> Vec<Redaction> {
        self.x.private.iter().flat_map(|s| &s.items).filter(|(on, _)| *on).map(|(_, f)| f.redaction()).collect()
    }

    pub(super) fn private_info_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // Positions only fit the exact document that was searched.
        if self.x.private.as_ref().is_some_and(|s| !self.doc.as_ref().is_some_and(|d| Arc::ptr_eq(&d.bytes, &s.bytes))) {
            self.x.private = None;
        }
        if let Some(job) = &self.x.pii_job {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(format!("Searching: {} of {} pages", job.done.load(Ordering::Relaxed), job.pages));
            });
            return;
        }
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("⌕ Find private info")).on_hover_text("Looks for names, birth dates, ID and card numbers, emails, phone numbers and addresses. Runs on this computer.").clicked() {
            self.start_private_info();
            return;
        }
        let Some(scan) = &mut self.x.private else {
            return note(ui, "Finds names, ID numbers, emails and more for you to check. Nothing leaves this computer.");
        };
        if !scan.unchecked.is_empty() {
            let pages = scan.unchecked.iter().map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", ");
            ui.colored_label(theme::warn(ui), format!("Pictures on page {pages} couldn't be read. Check them yourself."));
        }
        if scan.items.is_empty() {
            ui.label("Nothing found. Check the pages yourself too.");
            return;
        }
        theme::note_box(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let on = scan.items.iter().filter(|(on, _)| *on).count();
            ui.label(RichText::new(format!("{on} OF {} TICKED", scan.items.len())).font(theme::bold(11.0)));
            egui::ScrollArea::vertical().id_salt("findings").max_height(320.0).show(ui, |ui| for kind in pii::Kind::ALL {
                let (total, on) = scan.items.iter().filter(|(_, f)| f.kind == kind).fold((0, 0), |(t, o), (on, _)| (t + 1, o + *on as usize));
                if total == 0 {
                    continue;
                }
                ui.add_space(4.0);
                let mut all = on == total;
                if ui.add(egui::Checkbox::new(&mut all, RichText::new(format!("{} ({total})", kind.label())).font(theme::semibold(14.0))).indeterminate(on > 0 && on < total)).changed() {
                    scan.items.iter_mut().filter(|(_, f)| f.kind == kind).for_each(|(on, _)| *on = all);
                }
                for (on, f) in scan.items.iter_mut().filter(|(_, f)| f.kind == kind) {
                    ui.horizontal(|ui| {
                        ui.add_space(14.0);
                        ui.checkbox(on, "");
                        let text = RichText::new(format!("p{}  {}", f.page + 1, f.text)).small();
                        if ui.add(egui::Label::new(text).truncate().sense(egui::Sense::click())).on_hover_text("Show this page").clicked() {
                            actions.push(Action::GoTo(f.page));
                        }
                    });
                }
            });
        });
        note(ui, "This can miss things or pick the wrong ones. Read every page, untick mistakes, and use Mark areas for anything missing, such as faces and signatures. Then use Privacy check to remove hidden details such as the author's name.");
    }

    pub(super) fn measure_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal_wrapped(|ui| {
            self.mode_button(ui, Mode::MeasureDistance, "Distance");
            self.mode_button(ui, Mode::MeasureArea, "□ Area");
        });
        note(ui, "Drag on the page to measure.");
        ui.horizontal(|ui| {
            ui.label("Scale: 1 mm on paper =");
            ui.add(egui::DragValue::new(&mut self.x.measure_ratio).speed(0.1).range(0.0001..=1_000_000.0));
            ui.add(egui::TextEdit::singleline(&mut self.x.measure_unit).desired_width(40.0));
        });
        ui.horizontal_wrapped(|ui| {
            for (label, ratio, unit) in [("1:1 mm", 1.0, "mm"), ("1:100 m", 0.1, "m"), ("1:50 m", 0.05, "m"), ("inches", 1.0 / 25.4, "in")] {
                if ui.small_button(label).clicked() {
                    self.x.measure_ratio = ratio;
                    self.x.measure_unit = unit.into();
                }
            }
        });
        ui.separator();
        let mut remove = None;
        for (i, m) in self.x.measurements.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("✕").clicked() {
                    remove = Some(i);
                }
                if ui.link(format!("p{} · {}", m.page + 1, self.x.measure_label(m))).clicked() {
                    actions.push(Action::GoTo(m.page));
                }
            });
        }
        if let Some(i) = remove {
            self.x.measurements.remove(i);
        }
        if !self.x.measurements.is_empty() {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Clear").clicked() {
                    self.x.measurements.clear();
                }
                if ui.button("Save as markup").clicked() {
                    let mut overlays = Vec::new();
                    let mut comments = Vec::new();
                    let col = Color::rgb(0.9, 0.3, 0.08);
                    for m in &self.x.measurements {
                        let label = self.x.measure_label(m);
                        let (mx, my) = ((m.a.0 + m.b.0) / 2.0, (m.a.1 + m.b.1) / 2.0);
                        if m.area {
                            let r = ViewRect::from_corners(m.a.0, m.a.1, m.b.0, m.b.1);
                            comments.push(Comment::Box { page: m.page, rect: r, color: col, text: label });
                        } else {
                            overlays.push(Overlay::Ink { page: m.page, strokes: vec![vec![m.a, m.b]], color: col, line_width: 1.2 });
                            let w = label.len() as f32 * 5.0 + 8.0;
                            comments.push(Comment::TextBox { page: m.page, rect: ViewRect::new(mx - w / 2.0, my - 16.0, w, 13.0), text: label, size: 8.0, color: col });
                        }
                    }
                    let author = self.author.clone();
                    self.x.measurements.clear();
                    actions.push(Action::Edit(
                        "Saved measurements".into(),
                        Box::new(move |b| {
                            let b = overlay::apply(b, &overlays)?;
                            annotate::add(&b, &comments, &author)
                        }),
                    ));
                }
            });
        }
    }

    pub(super) fn media_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        note(ui, "Embed video, audio, spreadsheets, source files, anything. They travel inside the PDF.");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Attach to document…").clicked() {
                if let Some(files) = rfd::FileDialog::new().pick_files() {
                    let mut items = Vec::new();
                    for f in files {
                        match std::fs::read(&f) {
                            Ok(d) => items.push((f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), d)),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                    actions.push(Action::Edit(
                        format!("Attached {} file(s)", items.len()),
                        Box::new(move |b| {
                            let mut cur = b.to_vec();
                            for (n, d) in &items {
                                cur = attachments::attach(&cur, n, d, "")?;
                            }
                            Ok(cur)
                        }),
                    ));
                }
            }
            if ui.button("Attach at a spot on a page…").clicked() {
                if let Some(f) = rfd::FileDialog::new().pick_file() {
                    match std::fs::read(&f) {
                        Ok(d) => {
                            self.x.pending_attachment = Some((f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), d));
                            self.mode = Mode::PlaceAttachment;
                            self.status = "Click on the page where the attachment icon should go.".into();
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
        });
        ui.separator();
        let list = self.x.cache.attachments.get_or_insert_with(|| attachments::list(bytes).unwrap_or_default()).clone();
        heading(ui, &format!("Attachments ({})", list.len()));
        for a in list {
            ui.horizontal(|ui| {
                if ui.small_button("↓").on_hover_text("Save to disk").clicked() {
                    match attachments::extract(bytes, &a.name) {
                        Ok(d) => {
                            let ext = Path::new(&a.name).extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_default();
                            self.save_file(&a.name, ("File", &[ext.as_str()]), &d);
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if ui.small_button("✕").on_hover_text("Remove").clicked() {
                    let n = a.name.clone();
                    actions.push(Action::Edit(format!("Removed {n}"), Box::new(move |b| attachments::remove(b, &n))));
                }
                let at = a.page.map(|p| format!(" · p{}", p + 1)).unwrap_or_default();
                ui.label(format!("{} ({}){at}", truncate(&a.name, 30), human_size(a.size)));
            });
        }
        note(ui, "Amr's PDF Editor never opens or plays attachments by itself. Save one to open it in another app.");
    }

    pub(super) fn javascript_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        note(ui, "Amr's PDF Editor never runs JavaScript. You can see what a file contains, remove it, or add scripts that other PDF readers will run.");
        let scripts = self.x.cache.scripts.get_or_insert_with(|| javascript::list(bytes).unwrap_or_default()).clone();
        heading(ui, &format!("Scripts in this document ({})", scripts.len()));
        if scripts.is_empty() {
            ui.colored_label(theme::good(ui), "✓ No JavaScript");
        }
        for (i, s) in scripts.iter().enumerate() {
            egui::CollapsingHeader::new(&s.location).id_salt(("js", i)).show(ui, |ui| {
                ui.label(RichText::new(truncate(&s.code, 4000)).monospace().small());
            });
        }
        if !scripts.is_empty() && ui.button("✕ Remove all JavaScript").clicked() {
            actions.push(Action::Edit("Removed JavaScript".into(), Box::new(javascript::remove_all)));
        }
        ui.separator();
        heading(ui, "Add a document script");
        ui.horizontal(|ui| {
            ui.label("Name");
            ui.text_edit_singleline(&mut self.x.js_name);
        });
        ui.add(egui::TextEdit::multiline(&mut self.x.js_code).code_editor().desired_rows(6).hint_text("app.alert('Hello');"));
        if ui.add_enabled(!self.x.js_code.trim().is_empty() && !self.x.js_name.trim().is_empty(), egui::Button::new("Add script")).clicked() {
            let (n, c) = (self.x.js_name.trim().to_string(), self.x.js_code.clone());
            actions.push(Action::Edit(format!("Added script {n}"), Box::new(move |b| javascript::set_document_script(b, &n, &c))));
        }
    }

    pub(super) fn accessibility_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        let checks = self.x.cache.a11y.get_or_insert_with(|| accessibility::check(bytes).unwrap_or_default()).clone();
        let passed = checks.iter().filter(|c| c.passed).count();
        heading(ui, &format!("Accessibility check: {passed} of {} passed", checks.len()));
        for c in &checks {
            let (col, mark) = if c.passed { (theme::good(ui), "✓") } else if c.fixable { (theme::warn(ui), "!") } else { (theme::bad(ui), "✕") };
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(col, format!("{mark} {}", c.name));
            });
            if !c.passed {
                note(ui, &c.detail);
            }
        }
        ui.separator();
        heading(ui, "Fix automatically");
        egui::Grid::new("a11y").num_columns(2).show(ui, |ui| {
            ui.label("Language");
            ui.text_edit_singleline(&mut self.x.a11y_lang);
            ui.end_row();
            ui.label("Title");
            ui.add(egui::TextEdit::singleline(&mut self.x.a11y_title).hint_text("if missing"));
            ui.end_row();
        });
        if ui.button("Apply fixes").clicked() {
            let (l, t) = (self.x.a11y_lang.clone(), if self.x.a11y_title.is_empty() { self.stem() } else { self.x.a11y_title.clone() });
            actions.push(Action::Edit("Applied accessibility fixes".into(), Box::new(move |b| accessibility::fix(b, &l, &t))));
        }
        note(ui, "Sets the language and title, turns on title display and structure-based tab order, and adds descriptions to form fields and links. Pages without text need OCR first. Full structure tagging isn't automated yet.");
    }

    pub(super) fn standards_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        heading(ui, "PDF/A-2b (long-term archiving)");
        let issues = self.x.cache.pdfa.get_or_insert_with(|| pdfa::check(bytes).unwrap_or_default()).clone();
        if issues.is_empty() {
            ui.colored_label(theme::good(ui), "✓ No PDF/A issues found");
        } else {
            for i in &issues {
                ui.label(RichText::new(format!("• {}", i.detail)).small());
            }
        }
        ui.checkbox(&mut self.x.pdfa_raster, "Convert pages with non-embedded fonts to images");
        if ui.button("Convert to PDF/A-2b").clicked() {
            let opts = pdfa::PdfaOptions { rasterize_unembedded: self.x.pdfa_raster };
            actions.push(Action::Edit("Converted to PDF/A-2b".into(), Box::new(move |b| pdfa::convert(b, opts).map(|(o, _)| o))));
        }
        note(ui, "Adds an sRGB colour profile and XMP metadata, and removes JavaScript, attachments and actions that aren't allowed. Fonts can only be embedded if they already are, or by converting those pages to images.");
    }

    pub(super) fn print_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        self.sync_cache(bytes);
        let report = self.x.cache.preflight.get_or_insert_with(|| preflight::preflight(bytes).map_err(|e| e.to_string())).clone();
        heading(ui, "Preflight");
        match report {
            Ok(r) => {
                egui::Grid::new("pf").num_columns(2).striped(true).show(ui, |ui| {
                    for p in r.pages.iter().take(50) {
                        ui.label(format!("Page {}", p.page + 1));
                        ui.label(format!(
                            "{:.0}×{:.0} mm{}{}{}",
                            p.width_mm,
                            p.height_mm,
                            if p.has_trim_box { " · trim" } else { "" },
                            if p.has_bleed_box { " · bleed" } else { "" },
                            p.images.iter().map(|i| format!(" · {:.0} ppi", i.2)).collect::<String>()
                        ));
                        ui.end_row();
                    }
                });
                ui.label(format!("Fonts: {}", if r.fonts.is_empty() { "none".into() } else { r.fonts.iter().map(|(f, e)| if *e { f.clone() } else { format!("{f} (not embedded)") }).collect::<Vec<_>>().join(", ") }));
                ui.label(format!("Colour: {}", r.color_spaces.iter().cloned().collect::<Vec<_>>().join(", ")));
                if !r.spot_colors.is_empty() {
                    ui.label(format!("Spot colours: {}", r.spot_colors.iter().cloned().collect::<Vec<_>>().join(", ")));
                }
                ui.label(format!("Transparency: {}", if r.transparency { "yes" } else { "no" }));
                for w in &r.warnings {
                    ui.colored_label(theme::warn(ui), format!("⚠ {w}"));
                }
            }
            Err(e) => {
                ui.label(e);
            }
        }
        ui.separator();
        heading(ui, "Prepare for the printer");
        ui.add(egui::Slider::new(&mut self.x.bleed_mm, 0.0..=10.0).text("bleed (mm)"));
        ui.horizontal_wrapped(|ui| {
            if ui.button("Set trim & bleed boxes").clicked() {
                let b = self.x.bleed_mm;
                actions.push(Action::Edit("Set trim and bleed boxes".into(), Box::new(move |d| preflight::set_boxes(d, &[], None, b))));
            }
            if ui.button("Add crop marks").clicked() {
                let b = self.x.bleed_mm;
                actions.push(Action::Edit("Added crop marks".into(), Box::new(move |d| preflight::add_crop_marks(d, b))));
            }
        });
    }

    pub(super) fn index_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        note(ui, "Index a folder of PDFs once, then search all of them instantly. The index is saved as a hidden file in that folder.");
        if ui.button("Choose folder and index…").clicked() {
            if let Some(d) = rfd::FileDialog::new().pick_folder() {
                let mut idx = index::Index::open(&d);
                match idx.update() {
                    Ok(s) => self.x.index_status = format!("{} PDFs indexed ({} updated, {} skipped)", s.files, s.updated, s.skipped),
                    Err(e) => self.error = Some(e.to_string()),
                }
                self.x.index_dir = Some(d);
            }
        }
        if let Some(d) = &self.x.index_dir {
            ui.label(RichText::new(d.display().to_string()).small());
            note(ui, &self.x.index_status);
            let resp = ui.add(egui::TextEdit::singleline(&mut self.x.index_query).hint_text("Search all documents"));
            if (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) || ui.button("Search").clicked() {
                self.x.index_hits = index::Index::open(d).search(&self.x.index_query);
            }
            ui.label(format!("{} result(s)", self.x.index_hits.len()));
            for h in self.x.index_hits.iter().take(300) {
                let name = h.file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if ui.link(format!("{name} p{}", h.page + 1)).clicked() {
                    actions.push(Action::OpenPath(h.file.clone()));
                    actions.push(Action::GoTo(h.page));
                }
                note(ui, &truncate(&h.snippet, 110));
            }
        }
    }

    pub(super) fn actions_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let presets = batch::presets();
        egui::ComboBox::from_label("Action").selected_text(presets[self.x.batch_preset.min(presets.len() - 1)].name).show_ui(ui, |ui| {
            for (i, p) in presets.iter().enumerate() {
                if ui.selectable_value(&mut self.x.batch_preset, i, p.name).clicked() {
                    self.x.batch_steps = p.steps.into();
                }
            }
        });
        ui.label("Steps (one per line, you can edit them):");
        ui.add(egui::TextEdit::multiline(&mut self.x.batch_steps).code_editor().desired_rows(6));
        let parsed = batch::parse(&self.x.batch_steps);
        match &parsed {
            Ok(steps) => {
                for (i, s) in steps.iter().enumerate() {
                    note(ui, &format!("{}. {}", i + 1, s.describe()));
                }
            }
            Err(e) => {
                ui.colored_label(theme::bad(ui), e.to_string());
            }
        }
        ui.collapsing("Available steps", |ui| {
            note(ui, "sanitize · flatten · remove-comments · compress [quality|lossless] · watermark TEXT · number [FORMAT] · rotate DEG · title TEXT · accessibility [LANG] · pdfa · protect PASSWORD (last)");
        });
        let Ok(steps) = parsed else { return };
        ui.horizontal_wrapped(|ui| {
            if ui.button("▶ Run on this document").clicked() {
                let s = steps.clone();
                actions.push(Action::Edit("Ran guided action".into(), Box::new(move |b| batch::run(b, &s))));
            }
            if ui.button("▶ Run on files…").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_files() {
                    if let Some(out) = rfd::FileDialog::new().set_title("Folder for the results").pick_folder() {
                        let (mut ok, mut failed) = (0, Vec::new());
                        for f in &files {
                            let res = std::fs::read(f).map_err(|e| e.to_string()).and_then(|b| batch::run(&b, &steps).map_err(|e| e.to_string())).and_then(|o| {
                                let target = out.join(f.file_name().unwrap_or_default());
                                if target == *f {
                                    return Err("output would overwrite the original".into());
                                }
                                std::fs::write(target, o).map_err(|e| e.to_string())
                            });
                            match res {
                                Ok(()) => ok += 1,
                                Err(e) => failed.push(format!("{}: {e}", f.display())),
                            }
                        }
                        self.status = format!("Processed {ok} file(s) into {}", out.display());
                        if !failed.is_empty() {
                            self.error = Some(failed.join("\n"));
                        }
                    }
                }
            }
        });
    }

    /// "Send for comments": XFDF export/import (in the Comment panel).
    pub(super) fn review_section(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, bytes: &Arc<Vec<u8>>) {
        ui.separator();
        heading(ui, "Send for comments");
        note(ui, "Send the PDF to reviewers. Each reviewer can send back the PDF or a small .xfdf file with just their comments. Import them all here.");
        ui.horizontal_wrapped(|ui| {
            if ui.button("Export comments (.xfdf)…").clicked() {
                match xfdf::export(bytes) {
                    Ok(x) => {
                        let name = format!("{}-comments.xfdf", self.stem());
                        self.save_file(&name, ("XFDF", &["xfdf"]), x.as_bytes());
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if ui.button("Import reviewers' comments…").clicked() {
                if let Some(files) = rfd::FileDialog::new().add_filter("Comments", &["xfdf", "pdf"]).pick_files() {
                    let mut sources = Vec::new();
                    for f in files {
                        let ext = f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                        let r = std::fs::read(&f).map_err(|e| e.to_string()).and_then(|d| {
                            if ext == "pdf" {
                                xfdf::export(&d).map_err(|e| e.to_string())
                            } else {
                                String::from_utf8(d).map_err(|e| e.to_string())
                            }
                        });
                        match r {
                            Ok(x) => sources.push(x),
                            Err(e) => self.error = Some(format!("{}: {e}", f.display())),
                        }
                    }
                    actions.push(Action::Edit(
                        format!("Imported comments from {} file(s)", sources.len()),
                        Box::new(move |b| {
                            let mut cur = b.to_vec();
                            for x in &sources {
                                cur = xfdf::import(&cur, x)?.0;
                            }
                            Ok(cur)
                        }),
                    ));
                }
            }
        });
    }

    /// Extra export formats (in the Export panel).
    pub(super) fn export_more(&mut self, ui: &mut egui::Ui, bytes: &Arc<Vec<u8>>) {
        ui.separator();
        heading(ui, "Documents");
        ui.horizontal_wrapped(|ui| {
            let stem = self.stem();
            if ui.button("Word (.docx)…").clicked() {
                match export::to_docx(bytes) {
                    Ok(d) => self.save_file(&format!("{stem}.docx"), ("Word", &["docx"]), &d),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if ui.button("HTML…").clicked() {
                match export::to_html(bytes, &stem, true) {
                    Ok(d) => self.save_file(&format!("{stem}.html"), ("HTML", &["html"]), d.as_bytes()),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            if ui.button("Markdown…").clicked() {
                match export::to_markdown(bytes) {
                    Ok(d) => self.save_file(&format!("{stem}.md"), ("Markdown", &["md"]), d.as_bytes()),
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
        });
        note(ui, "Word, HTML and Markdown exports keep the text and paragraphs. HTML also includes an image of each page. Scanned pages need OCR first.");
    }

    /// Visual page comparison (in the Compare panel).
    pub(super) fn visual_compare(&mut self, ui: &mut egui::Ui, bytes: &Arc<Vec<u8>>) {
        ui.separator();
        heading(ui, "Visual comparison");
        note(ui, "Highlights every changed pixel of the current page in red. Use it for drawings, scans and layout changes.");
        if ui.button("Compare this page with another file…").clicked() {
            if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                let page = self.current_page;
                let res = std::fs::read(&p).map_err(|e| e.to_string()).and_then(|o| {
                    let other_page = page.min(amrpdf_core::page_count(&o).map_err(|e| e.to_string())?.saturating_sub(1));
                    text::visual_compare(&o, other_page, bytes, page, 100.0).map_err(|e| e.to_string())
                });
                match res {
                    Ok(d) => {
                        let ci = egui::ColorImage::from_rgba_unmultiplied([d.image.width as usize, d.image.height as usize], &d.image.pixels);
                        self.x.visual = Some((ui.ctx().load_texture("visualdiff", ci, egui::TextureOptions::LINEAR), d.changed, page));
                    }
                    Err(e) => self.error = Some(e),
                }
            }
        }
        if let Some((t, changed, page)) = &self.x.visual {
            ui.label(format!("Page {}: {:.2}% of the page changed", page + 1, changed * 100.0));
            let w = ui.available_width();
            let s = t.resolution_vec2();
            ui.image((t.id(), Vec2::new(w, w * s.y / s.x.max(1.0))));
        }
    }

    /// File > Convert to PDF.
    pub(super) fn convert_to_pdf(&mut self) {
        let Some(p) = rfd::FileDialog::new()
            .add_filter("Documents", &["docx", "doc", "odt", "rtf", "xlsx", "xls", "ods", "csv", "pptx", "ppt", "odp", "html", "htm", "xhtml", "md", "txt", "png", "jpg", "jpeg", "tif", "tiff", "bmp", "gif", "webp"])
            .pick_file()
        else {
            return;
        };
        if html::is_html(&p) {
            return self.start_html(p);
        }
        let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let res = match ext.as_str() {
            "txt" => std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| amrpdf_core::convert::text_to_pdf(&t, 11.0).map_err(|e| e.to_string())),
            "md" => std::fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| export::markdown_to_pdf(&t).map_err(|e| e.to_string())),
            "png" | "jpg" | "jpeg" | "tif" | "tiff" | "bmp" | "gif" | "webp" => std::fs::read(&p)
                .map_err(|e| e.to_string())
                .and_then(|d| amrpdf_core::convert::images_to_pdf(&[d], amrpdf_core::convert::PageSize::Fit { dpi: 150.0 }).map_err(|e| e.to_string())),
            _ => export::office_to_pdf(&p).map_err(|e| e.to_string()),
        };
        match res {
            Ok(pdf) => {
                self.set_doc(None, pdf, None);
                self.status = format!("Converted {} to PDF. Save it to keep it.", p.display());
            }
            Err(e) => self.error = Some(e),
        }
    }
}
