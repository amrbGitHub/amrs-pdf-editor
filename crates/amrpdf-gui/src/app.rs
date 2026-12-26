//! The main window: tool sidebar, page view, and per-tool option panel.
//!
//! UI code never mutates the document directly. It pushes [`Action`]s,
//! which are applied after the frame is laid out. Every edit is a
//! `bytes -> bytes` call into `amrpdf-core`, so undo/redo is just a stack
//! of previous versions of the file.

use crate::theme;
use crate::util::{color32, from_rgb, human_size, today};
use eframe::egui::{self, Align, Color32, CornerRadius, Key, Margin, Modifiers, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, Vec2};
use amrpdf_core::annotate::{self, Comment};
use amrpdf_core::convert::{self, ExportFormat, PageSize};
use amrpdf_core::overlay::{self, Overlay, Position, STANDARD_STAMPS};
use amrpdf_core::pages;
use amrpdf_core::redact::{self, Redaction};
use amrpdf_core::render::Renderer;
use amrpdf_core::{forms, info, optimize, privacy, security, text, Color, ViewRect};
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

mod fill;
mod shot;
mod panels;
mod updates;

const MAX_RENDERS_PER_FRAME: usize = 2;
const PAGE_GAP: f32 = 22.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tool {
    Read,
    Organize,
    Combine,
    Comment,
    FillSign,
    Stamp,
    Redact,
    Protect,
    Compress,
    Watermark,
    Numbers,
    Privacy,
    Export,
    Compare,
    Edit,
    Forms,
    Certificate,
    Ocr,
    Measure,
    Media,
    JavaScript,
    Accessibility,
    Standards,
    Print,
    SearchIndex,
    Actions,
}

impl Tool {
    const ALL: &'static [(Tool, &'static str)] = &[
        (Tool::Read, "Read"),
        (Tool::Organize, "Organize pages"),
        (Tool::Combine, "Combine files"),
        (Tool::Comment, "Comment & review"),
        (Tool::FillSign, "Fill & Sign"),
        (Tool::Stamp, "Stamp"),
        (Tool::Redact, "Redact"),
        (Tool::Protect, "Protect"),
        (Tool::Compress, "Compress"),
        (Tool::Watermark, "Watermark"),
        (Tool::Numbers, "Page numbers"),
        (Tool::Privacy, "Privacy check"),
        (Tool::Export, "Export"),
        (Tool::Compare, "Compare files"),
        (Tool::Edit, "Edit text & links"),
        (Tool::Forms, "Prepare a form"),
        (Tool::Certificate, "Certificates"),
        (Tool::Ocr, "Scan & OCR"),
        (Tool::Measure, "Measure"),
        (Tool::Media, "Rich media"),
        (Tool::JavaScript, "JavaScript"),
        (Tool::Accessibility, "Accessibility"),
        (Tool::Standards, "PDF standards"),
        (Tool::Print, "Print production"),
        (Tool::SearchIndex, "Search index"),
        (Tool::Actions, "Guided actions"),
    ];

    fn name(self) -> &'static str {
        Tool::ALL.iter().find(|t| t.0 == self).map(|t| t.1).unwrap_or("")
    }

    const SECTIONS: &'static [(&'static str, &'static [Tool])] = &[
        ("VIEW", &[Tool::Read, Tool::Compare, Tool::SearchIndex, Tool::Measure]),
        ("EDIT", &[Tool::Edit, Tool::Organize, Tool::Combine, Tool::Ocr, Tool::Media]),
        ("REVIEW & SIGN", &[Tool::Comment, Tool::FillSign, Tool::Forms, Tool::Certificate, Tool::Stamp]),
        ("PROTECT", &[Tool::Redact, Tool::Protect, Tool::Privacy, Tool::JavaScript]),
        ("OUTPUT", &[Tool::Export, Tool::Compress, Tool::Watermark, Tool::Numbers, Tool::Standards, Tool::Accessibility, Tool::Print]),
        ("AUTOMATE", &[Tool::Actions]),
    ];
}

/// What a click/drag on a page does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    None,
    Note,
    Highlight,
    Box,
    TextBox,
    PlaceText,
    PlaceDate,
    PlaceSignature,
    PlaceImage,
    Stamp,
    Redact,
    Retype,
    Crop,
    Link,
    AddField,
    SignBox,
    MeasureDistance,
    MeasureArea,
    PlaceAttachment,
}

impl Mode {
    fn is_drag(self) -> bool {
        matches!(
            self,
            Mode::Highlight | Mode::Box | Mode::TextBox | Mode::Redact | Mode::Retype | Mode::Crop | Mode::Link | Mode::AddField | Mode::SignBox | Mode::MeasureDistance | Mode::MeasureArea
        )
    }
}

enum Action {
    Open,
    OpenPath(PathBuf),
    Save,
    SaveAs,
    Close,
    Undo,
    Redo,
    CreateFromImages,
    Edit(String, Box<dyn FnOnce(&[u8]) -> amrpdf_core::Result<Vec<u8>>>),
    ExportCopy(String, Box<dyn FnOnce(&[u8]) -> amrpdf_core::Result<Vec<u8>>>),
    PageClick { page: usize, x: f32, y: f32 },
    PageDrag { page: usize, rect: ViewRect, line: ((f32, f32), (f32, f32)) },
    GoTo(usize),
}

struct Document {
    path: Option<PathBuf>,
    /// Name offered when saving a document that was converted from another file.
    suggested: Option<String>,
    bytes: Arc<Vec<u8>>,
    renderer: Renderer,
    sizes: Vec<(f32, f32)>,
    undo: Vec<Arc<Vec<u8>>>,
    redo: Vec<Arc<Vec<u8>>>,
    dirty: bool,
    /// Password the file was opened with, used to re-protect on save.
    password: Option<String>,
    textures: HashMap<usize, (f32, TextureHandle)>,
    thumbs: HashMap<usize, TextureHandle>,
}

impl Document {
    fn new(path: Option<PathBuf>, bytes: Vec<u8>, password: Option<String>) -> amrpdf_core::Result<Self> {
        let renderer = Renderer::new(bytes.clone())?;
        let sizes = (0..renderer.page_count()).map(|i| renderer.page_size(i).unwrap_or((612.0, 792.0))).collect();
        Ok(Document {
            path,
            suggested: None,
            bytes: Arc::new(bytes),
            renderer,
            sizes,
            undo: Vec::new(),
            redo: Vec::new(),
            dirty: false,
            password,
            textures: HashMap::new(),
            thumbs: HashMap::new(),
        })
    }

    fn replace(&mut self, bytes: Arc<Vec<u8>>) -> amrpdf_core::Result<()> {
        let renderer = Renderer::new(bytes.to_vec())?;
        self.sizes = (0..renderer.page_count()).map(|i| renderer.page_size(i).unwrap_or((612.0, 792.0))).collect();
        self.renderer = renderer;
        self.bytes = bytes;
        self.textures.clear();
        self.thumbs.clear();
        self.dirty = true;
        Ok(())
    }

    fn title(&self) -> String {
        self.path
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .or_else(|| self.suggested.clone())
            .unwrap_or_else(|| "Untitled.pdf".into())
    }
}

struct PasswordPrompt {
    path: PathBuf,
    bytes: Vec<u8>,
    input: String,
    error: Option<String>,
}

#[derive(Default)]
struct SignaturePad {
    open: bool,
    strokes: Vec<Vec<Pos2>>,
}

pub struct App {
    doc: Option<Document>,
    tool: Tool,
    mode: Mode,
    zoom: f32,
    current_page: usize,
    scroll_to: Option<usize>,
    status: String,
    error: Option<String>,
    password_prompt: Option<PasswordPrompt>,
    drag_start: Option<(usize, Pos2)>,
    // Tool state
    selection: BTreeSet<usize>,
    split_every: usize,
    comment_text: String,
    author: String,
    color: [f32; 3],
    place_text: String,
    font_size: f32,
    signature: Vec<Vec<(f32, f32)>>,
    signature_pad: SignaturePad,
    signature_image: Option<Vec<u8>>,
    stamp: usize,
    stamp_note: bool,
    redactions: Vec<Redaction>,
    redact_dpi: f32,
    pw1: String,
    pw2: String,
    allow: security::Allow,
    keep_protection: bool,
    quality: u8,
    max_px: u32,
    lossless: bool,
    watermark_text: String,
    watermark_opacity: f32,
    number_format: String,
    number_pos: usize,
    number_start: usize,
    export_dpi: f32,
    export_jpeg: bool,
    search: String,
    search_hits: Vec<text::Hit>,
    form_values: Vec<(forms::Field, String)>,
    updates: updates::Updates,
    form_type: forms::FormType,
    /// Width the top bar's right-hand controls took last frame.
    top_right_width: f32,
    shot: Option<shot::Shot>,
    compare_result: Option<text::Comparison>,
    privacy_report: Option<String>,
    x: panels::Extra,
    /// Fit the page width to the view on the next frame.
    fit_width: bool,
    /// Width of the tool panel on the right.
    panel_width: f32,
    pages: PageLayout,
    /// The page that was jumped to. It stays the current page until the user
    /// scrolls, even if it can't reach the top (the end of a document).
    pinned: Option<Pin>,
}

struct Pin {
    page: usize,
    /// Scroll position after the jump, once the view has settled.
    at: Option<f32>,
    settle: u8,
}

/// Where the pages sat in the scroll area last frame. Used to work out the
/// scroll position that shows a page, or keeps the same spot after zooming.
#[derive(Clone, Copy)]
struct PageLayout {
    zoom: f32,
    /// Top of the first page.
    first: f32,
    /// Space between one page's bottom and the next one's top.
    between: f32,
    offset: Vec2,
    view: Vec2,
}

impl Default for PageLayout {
    fn default() -> Self {
        PageLayout { zoom: 0.0, first: PAGE_GAP, between: PAGE_GAP * 2.0 + 20.0, offset: Vec2::ZERO, view: Vec2::ZERO }
    }
}

impl PageLayout {
    fn top(&self, sizes: &[(f32, f32)], page: usize, zoom: f32) -> f32 {
        self.first + sizes[..page].iter().map(|s| s.1 * zoom + self.between).sum::<f32>()
    }

    /// The page at a height in the scroll area.
    fn page_at(&self, sizes: &[(f32, f32)], y: f32, zoom: f32) -> usize {
        (1..sizes.len()).take_while(|&i| self.top(sizes, i, zoom) <= y).last().unwrap_or(0)
    }

    /// Scroll position that keeps the middle of the view in place.
    fn after_zoom(&self, sizes: &[(f32, f32)], zoom: f32) -> Vec2 {
        let mid = self.offset + self.view / 2.0;
        let page = self.page_at(sizes, mid.y, self.zoom);
        let into = mid.y - self.top(sizes, page, self.zoom);
        let h = sizes[page].1;
        // The gap below a page doesn't grow with the zoom.
        let into = if into > h * self.zoom { h * zoom + into - h * self.zoom } else { into * zoom / self.zoom };
        let widest = sizes.iter().map(|s| s.0).fold(1.0, f32::max);
        let (old_w, new_w) = ((widest * self.zoom).max(self.view.x), (widest * zoom).max(self.view.x));
        let x = mid.x / old_w * new_w - self.view.x / 2.0;
        Vec2::new(x, self.top(sizes, page, zoom) + into - self.view.y / 2.0).max(Vec2::ZERO)
    }
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, initial: Option<PathBuf>) -> Self {
        let mut app = Self::with_context(&cc.egui_ctx, initial);
        if app.shot.is_none() {
            app.updates = updates::Updates::start();
        }
        app
    }

    fn with_context(ctx: &egui::Context, initial: Option<PathBuf>) -> Self {
        theme::install(ctx);
        egui_extras::install_image_loaders(ctx);
        // Ctrl + and Ctrl - zoom the page, not the whole interface.
        ctx.options_mut(|o| o.zoom_with_keyboard = false);
        let mut app = App {
            doc: None,
            tool: Tool::Read,
            mode: Mode::None,
            zoom: 1.25,
            current_page: 0,
            scroll_to: None,
            status: "Your documents stay on this computer: no uploads, no accounts, no telemetry.".into(),
            error: None,
            password_prompt: None,
            drag_start: None,
            selection: BTreeSet::new(),
            split_every: 1,
            comment_text: String::new(),
            author: "Me".into(),
            color: [1.0, 0.85, 0.1],
            place_text: String::new(),
            font_size: 12.0,
            signature: Vec::new(),
            signature_pad: SignaturePad::default(),
            signature_image: None,
            stamp: 0,
            stamp_note: true,
            redactions: Vec::new(),
            redact_dpi: 150.0,
            pw1: String::new(),
            pw2: String::new(),
            allow: security::Allow::default(),
            keep_protection: true,
            quality: 75,
            max_px: 2000,
            lossless: false,
            watermark_text: "CONFIDENTIAL".into(),
            watermark_opacity: 0.25,
            number_format: "Page {n} of {total}".into(),
            number_pos: 4,
            number_start: 1,
            export_dpi: 150.0,
            export_jpeg: false,
            search: String::new(),
            search_hits: Vec::new(),
            form_values: Vec::new(),
            updates: updates::Updates::off(),
            form_type: forms::FormType::None,
            top_right_width: 640.0,
            shot: shot::Shot::from_env(),
            compare_result: None,
            privacy_report: None,
            x: Default::default(),
            fit_width: true,
            panel_width: 0.0,
            pages: PageLayout::default(),
            pinned: None,
        };
        if let Some(p) = initial {
            app.open_path(p);
        }
        app
    }

    // ----------------------------------------------------------------- files

    fn open_dialog(&mut self) {
        let picked = rfd::FileDialog::new()
            .add_filter("PDF, web page or image", &["pdf", "html", "htm", "xhtml", "png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp"])
            .add_filter("PDF", &["pdf"])
            .pick_file();
        if let Some(p) = picked {
            self.open_path(p);
        }
    }

    fn open_path(&mut self, path: PathBuf) {
        if amrpdf_core::html::is_html(&path) {
            return self.start_html(path);
        }
        let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let bytes = match std::fs::read(&path) {
            Ok(b) => b,
            Err(e) => return self.fail(format!("Could not read {}: {e}", path.display())),
        };
        if ["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp"].contains(&ext.as_str()) {
            return match convert::images_to_pdf(&[bytes], PageSize::Fit { dpi: 150.0 }) {
                Ok(pdf) => self.set_doc(None, pdf, None),
                Err(e) => self.fail(e.to_string()),
            };
        }
        if security::is_encrypted(&bytes) {
            self.password_prompt = Some(PasswordPrompt { path, bytes, input: String::new(), error: None });
            return;
        }
        self.set_doc(Some(path), bytes, None);
    }

    fn set_doc(&mut self, path: Option<PathBuf>, bytes: Vec<u8>, password: Option<String>) {
        match Document::new(path, bytes, password) {
            Ok(d) => {
                self.status = format!("Opened {} ({} pages, {})", d.title(), d.sizes.len(), human_size(d.bytes.len()));
                self.doc = Some(d);
                self.current_page = 0;
                self.scroll_to = Some(0);
                self.fit_width = true;
                self.selection.clear();
                self.redactions.clear();
                self.search_hits.clear();
                self.form_values.clear();
                self.privacy_report = None;
                self.compare_result = None;
                self.refresh_tool_state();
            }
            Err(e) => self.fail(format!("Could not open document: {e}")),
        }
    }

    fn save(&mut self, ask: bool) {
        let Some(doc) = &self.doc else { return };
        let path = match (&doc.path, ask) {
            (Some(p), false) => p.clone(),
            _ => match rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name(doc.title()).save_file() {
                Some(p) => p,
                None => return,
            },
        };
        let bytes = match (&doc.password, self.keep_protection) {
            (Some(pw), true) => match security::protect(&doc.bytes, pw, None, security::Allow::default()) {
                Ok(b) => b,
                Err(e) => return self.fail(e.to_string()),
            },
            _ => doc.bytes.to_vec(),
        };
        match std::fs::write(&path, &bytes) {
            Ok(()) => {
                let doc = self.doc.as_mut().unwrap();
                doc.path = Some(path.clone());
                doc.dirty = false;
                self.status = format!("Saved {} ({})", path.display(), human_size(bytes.len()));
            }
            Err(e) => self.fail(format!("Could not save: {e}")),
        }
    }

    fn fail(&mut self, msg: String) {
        self.error = Some(msg);
    }

    /// Form values typed in but not yet written into the document.
    fn changed_form_values(&self) -> Vec<(String, String)> {
        self.form_values.iter().filter(|(f, v)| &f.value != v && fill::fillable(f)).map(|(f, v)| (f.name.clone(), v.clone())).collect()
    }

    fn apply_form_values(&mut self) {
        let values = self.changed_form_values();
        if !values.is_empty() {
            self.edit(format!("Filled {} field(s)", values.len()), Box::new(move |b| forms::fill(b, &values)));
        }
    }

    fn edit(&mut self, label: String, f: Box<dyn FnOnce(&[u8]) -> amrpdf_core::Result<Vec<u8>>>) {
        let Some(doc) = &mut self.doc else { return };
        match f(&doc.bytes) {
            Ok(new) => {
                let old = doc.bytes.clone();
                if let Err(e) = doc.replace(Arc::new(new)) {
                    return self.fail(format!("{label} produced an unreadable file: {e}"));
                }
                doc.undo.push(old);
                doc.redo.clear();
                self.current_page = self.current_page.min(doc.sizes.len().saturating_sub(1));
                self.status = label;
                self.refresh_tool_state();
            }
            Err(e) => self.fail(format!("{label} failed: {e}")),
        }
    }

    fn undo(&mut self, redo: bool) {
        let Some(doc) = &mut self.doc else { return };
        let (from, to) = if redo { (&mut doc.redo, &mut doc.undo) } else { (&mut doc.undo, &mut doc.redo) };
        if let Some(prev) = from.pop() {
            to.push(doc.bytes.clone());
            if let Err(e) = doc.replace(prev) {
                return self.fail(e.to_string());
            }
            self.status = if redo { "Redone".into() } else { "Undone".into() };
            self.refresh_tool_state();
        }
    }

    /// Re-read things derived from the document (forms, selection).
    fn refresh_tool_state(&mut self) {
        let Some(doc) = &self.doc else { return };
        let n = doc.sizes.len();
        self.selection.retain(|&p| p < n);
        self.form_type = forms::form_type(&doc.bytes).unwrap_or(forms::FormType::None);
        self.form_values = forms::list(&doc.bytes)
            .unwrap_or_default()
            .into_iter()
            .map(|f| {
                let v = f.value.clone();
                (f, v)
            })
            .collect();
    }

    // ------------------------------------------------------------- actions

    fn run(&mut self, ctx: &egui::Context, actions: Vec<Action>) {
        for a in actions {
            match a {
                Action::Open => self.open_dialog(),
                Action::OpenPath(p) => self.open_path(p),
                Action::Save => {
                    self.apply_form_values();
                    self.save(false)
                }
                Action::SaveAs => {
                    self.apply_form_values();
                    self.save(true)
                }
                Action::Close => {
                    self.doc = None;
                    self.redactions.clear();
                }
                Action::Undo => self.undo(false),
                Action::Redo => self.undo(true),
                Action::CreateFromImages => {
                    if let Some(files) = rfd::FileDialog::new()
                        .add_filter("Images", &["png", "jpg", "jpeg", "gif", "bmp", "tif", "tiff", "webp"])
                        .pick_files()
                    {
                        let imgs: Result<Vec<_>, _> = files.iter().map(std::fs::read).collect();
                        match imgs.map_err(|e| e.to_string()).and_then(|i| convert::images_to_pdf(&i, PageSize::A4).map_err(|e| e.to_string())) {
                            Ok(pdf) => self.set_doc(None, pdf, None),
                            Err(e) => self.fail(e),
                        }
                    }
                }
                Action::Edit(label, f) => self.edit(label, f),
                Action::ExportCopy(label, f) => {
                    let Some(doc) = &self.doc else { continue };
                    match f(&doc.bytes) {
                        Ok(bytes) => {
                            if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).set_file_name("extracted.pdf").save_file() {
                                match std::fs::write(&p, bytes) {
                                    Ok(()) => self.status = format!("{label}: saved {}", p.display()),
                                    Err(e) => self.fail(e.to_string()),
                                }
                            }
                        }
                        Err(e) => self.fail(format!("{label} failed: {e}")),
                    }
                }
                Action::PageClick { page, x, y } => self.page_click(page, x, y),
                Action::PageDrag { page, rect, line } => {
                    if !self.extra_drag(page, rect, line) {
                        self.page_drag(page, rect);
                    }
                }
                Action::GoTo(p) => {
                    self.current_page = p;
                    self.scroll_to = Some(p);
                }
            }
        }
        if let Some(doc) = &self.doc {
            let title = format!("{}{} — Amr's PDF Editor", if doc.dirty { "● " } else { "" }, doc.title());
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }

    fn color(&self) -> Color {
        from_rgb(self.color)
    }

    fn page_click(&mut self, page: usize, x: f32, y: f32) {
        let color = self.color();
        let author = self.author.clone();
        match self.mode {
            Mode::Note => {
                let c = Comment::Note { page, x: x - 10.0, y: y - 10.0, text: self.comment_text.clone(), color };
                self.edit("Added note".into(), Box::new(move |b| annotate::add(b, &[c], &author)));
            }
            Mode::PlaceText | Mode::PlaceDate => {
                let text = if self.mode == Mode::PlaceDate { today() } else { self.place_text.clone() };
                if text.trim().is_empty() {
                    return self.fail("Type the text to place first.".into());
                }
                let size = self.font_size;
                let o = Overlay::Text { page, x, y: y - size * 0.5, text, size, color, bold: false };
                self.edit("Added text".into(), Box::new(move |b| overlay::apply(b, &[o])));
            }
            Mode::PlaceSignature => {
                if self.signature.is_empty() {
                    return self.fail("Draw your signature first.".into());
                }
                // Scale the signature to 160pt wide, centred on the click.
                let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
                for &(px, py) in self.signature.iter().flatten() {
                    x0 = x0.min(px);
                    y0 = y0.min(py);
                    x1 = x1.max(px);
                    y1 = y1.max(py);
                }
                let s = 160.0 / (x1 - x0).max(1.0);
                let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
                let strokes = self
                    .signature
                    .iter()
                    .map(|st| st.iter().map(|&(px, py)| (x + (px - cx) * s, y + (py - cy) * s)).collect())
                    .collect();
                let o = Overlay::Ink { page, strokes, color: Color::rgb(0.05, 0.1, 0.45), line_width: 1.6 };
                self.edit("Signed".into(), Box::new(move |b| overlay::apply(b, &[o])));
            }
            Mode::PlaceImage => {
                let Some(data) = self.signature_image.clone() else {
                    return self.fail("Choose an image first.".into());
                };
                let (w, h) = image::load_from_memory(&data).map(|i| (i.width() as f32, i.height() as f32)).unwrap_or((3.0, 1.0));
                let width = 160.0;
                let height = width * h / w.max(1.0);
                let o = Overlay::Image { page, rect: ViewRect::new(x - width / 2.0, y - height / 2.0, width, height), data };
                self.edit("Placed image".into(), Box::new(move |b| overlay::apply(b, &[o])));
            }
            Mode::Stamp => {
                let (label, c) = STANDARD_STAMPS[self.stamp];
                let note = self.stamp_note.then(|| format!("{} · {}", self.author, today()));
                let o = Overlay::Stamp { page, x, y, label: label.into(), note, color: c, scale: 1.0 };
                self.edit(format!("Stamped {label}"), Box::new(move |b| overlay::apply(b, &[o])));
            }
            _ => {
                if !self.extra_click(page, x, y) {
                    self.current_page = page;
                }
            }
        }
    }

    fn page_drag(&mut self, page: usize, rect: ViewRect) {
        if rect.w < 3.0 || rect.h < 3.0 {
            return;
        }
        let color = self.color();
        let author = self.author.clone();
        let text = self.comment_text.clone();
        let c = match self.mode {
            Mode::Redact => {
                self.redactions.push(Redaction { page, rect });
                self.status = format!("{} area(s) marked for redaction. Click “Apply redactions” to make it permanent.", self.redactions.len());
                return;
            }
            Mode::Highlight => Comment::Highlight { page, rect, color, text },
            Mode::Box => Comment::Box { page, rect, color, text },
            Mode::TextBox => {
                if text.trim().is_empty() {
                    return self.fail("Type the comment text first.".into());
                }
                Comment::TextBox { page, rect, text, size: 10.0, color: Color::BLACK }
            }
            _ => return,
        };
        self.edit("Added comment".into(), Box::new(move |b| annotate::add(b, &[c], &author)));
    }

    // ------------------------------------------------------------------- UI

    fn shortcuts(&mut self, ctx: &egui::Context, actions: &mut Vec<Action>) {
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::COMMAND, Key::O) {
                actions.push(Action::Open);
            }
            if i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::S) {
                actions.push(Action::SaveAs);
            }
            if i.consume_key(Modifiers::COMMAND, Key::S) {
                actions.push(Action::Save);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Z) {
                actions.push(Action::Undo);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Y) || i.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::Z) {
                actions.push(Action::Redo);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Plus) || i.consume_key(Modifiers::COMMAND, Key::Equals) {
                self.zoom = (self.zoom * 1.2).min(6.0);
            }
            if i.consume_key(Modifiers::COMMAND, Key::Minus) {
                self.zoom = (self.zoom / 1.2).max(0.25);
            }
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                self.mode = Mode::None;
            }
            for f in &i.raw.dropped_files {
                let p = f.path();
                if !p.as_os_str().is_empty() {
                    actions.push(Action::OpenPath(p.to_path_buf()));
                    break;
                }
            }
        });
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        // The app draws its own title bar: empty parts of the top bar move
        // the window, and a double-click maximizes it.
        let ctx = ui.ctx().clone();
        let drag = ui.interact(ui.max_rect().expand(14.0), egui::Id::unique("title-drag"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        if drag.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        if drag.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        }
        let controls = 3.0 * theme::WINDOW_BUTTON + 10.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            let size = Vec2::new(ui.available_width() - controls, 56.0);
            ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(Align::Center), |ui| self.top_card(ui, actions));
            ui.add_space(10.0);
            theme::window_buttons(ui, maximized);
        });
    }

    fn top_card(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::pal(ui);
        theme::card(p).show(ui, |ui| {
            ui.set_height(52.0);
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.horizontal_centered(|ui| {
                let logo = theme::cell(ui, "", 226.0, None);
                if logo.clicked() && self.doc.is_none() {
                    actions.push(Action::Open);
                }
                let r = logo.rect;
                let mark = Rect::from_center_size(egui::pos2(r.left() + 32.0, r.center().y), Vec2::splat(34.0));
                theme::logo(ui.painter(), mark, p.dark);
                ui.painter().text(egui::pos2(r.left() + 58.0, r.center().y), egui::Align2::LEFT_CENTER, "Amr's PDF Editor", theme::bold(18.0), p.text);
                theme::divider(ui);
                let menu = theme::icon_cell(ui, "menu", 52.0).on_hover_text("Menu");
                egui::Popup::menu(&menu).show(|ui| {
                    ui.set_min_width(190.0);
                    self.menus(ui, actions);
                });
                theme::divider(ui);
                if let Some(doc) = &self.doc {
                    // Leave room for the controls on the right (measured last
                    // frame); the file name shortens with "…" if needed.
                    let room = ui.available_width() - self.top_right_width - 16.0;
                    let chip = if doc.dirty { 96.0 } else { 0.0 };
                    ui.add_space(16.0);
                    ui.scope(|ui| {
                        ui.set_max_width((room - chip - 16.0).max(40.0));
                        ui.add(egui::Label::new(RichText::new(doc.title()).font(theme::semibold(14.0))).selectable(false).truncate())
                            .on_hover_text(doc.title());
                    });
                    if doc.dirty && room > 150.0 {
                        ui.add_space(10.0);
                        theme::chip(ui, "UNSAVED", theme::ORANGE);
                    }
                }
                let right = ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let save = CornerRadius { nw: 0, sw: 0, ne: 14, se: 14 };
                    let Some(doc) = &self.doc else {
                        if theme::cell(ui, "Open a PDF", 130.0, Some((p.primary_bg, p.primary_fg, save))).clicked() {
                            actions.push(Action::Open);
                        }
                        theme::divider(ui);
                        Self::theme_cell(ui);
                        return ui.min_rect().width();
                    };
                    if theme::cell(ui, "Save", 84.0, Some((p.primary_bg, p.primary_fg, save))).clicked() {
                        actions.push(Action::Save);
                    }
                    theme::divider(ui);
                    ui.add_space(14.0);
                    let resp = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search text").frame(egui::Frame::NONE).desired_width(120.0));
                    let (r, _) = ui.allocate_exact_size(Vec2::new(36.0, 20.0), Sense::hover());
                    crate::icons::paint(ui, "search", crate::icons::square(r.center(), 18.0), p.panel, p.weak);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        self.search_hits = if self.search.trim().is_empty() { Vec::new() } else { text::search(&doc.bytes, &self.search).unwrap_or_default() };
                        self.status = format!("{} match(es) for “{}”", self.search_hits.len(), self.search);
                        if let Some(h) = self.search_hits.first() {
                            actions.push(Action::GoTo(h.page));
                        }
                    }
                    theme::divider(ui);
                    Self::theme_cell(ui);
                    theme::divider(ui);
                    if theme::icon_cell(ui, "zoom-in", 44.0).on_hover_text("Zoom in").clicked() {
                        self.zoom = (self.zoom * 1.2).min(6.0);
                    }
                    if theme::cell(ui, &format!("{:.0}%", self.zoom * 100.0), 58.0, None).on_hover_text("Actual size").clicked() {
                        self.zoom = 1.0;
                    }
                    if theme::icon_cell(ui, "zoom-out", 44.0).on_hover_text("Zoom out").clicked() {
                        self.zoom = (self.zoom / 1.2).max(0.25);
                    }
                    theme::divider(ui);
                    let n = doc.sizes.len();
                    if theme::icon_cell(ui, "next", 46.0).on_hover_text("Next page").clicked() && self.current_page + 1 < n {
                        actions.push(Action::GoTo(self.current_page + 1));
                    }
                    theme::divider(ui);
                    theme::cell(ui, &format!("{} / {}", self.current_page + 1, n), 70.0, None);
                    theme::divider(ui);
                    if theme::icon_cell(ui, "prev", 46.0).on_hover_text("Previous page").clicked() && self.current_page > 0 {
                        actions.push(Action::GoTo(self.current_page - 1));
                    }
                    theme::divider(ui);
                    let (u, r) = (!doc.undo.is_empty(), !doc.redo.is_empty());
                    if ui.add_enabled_ui(r, |ui| theme::icon_cell(ui, "redo", 44.0)).inner.on_hover_text("Redo (Ctrl+Y)").clicked() {
                        actions.push(Action::Redo);
                    }
                    if ui.add_enabled_ui(u, |ui| theme::icon_cell(ui, "undo", 44.0)).inner.on_hover_text("Undo (Ctrl+Z)").clicked() {
                        actions.push(Action::Undo);
                    }
                    theme::divider(ui);
                    ui.min_rect().width()
                });
                self.top_right_width = right.inner;
            });
        });
    }

    /// Switches between light and dark.
    fn theme_cell(ui: &mut egui::Ui) {
        let dark = ui.visuals().dark_mode;
        let tip = if dark { "Switch to light mode" } else { "Switch to dark mode" };
        if theme::icon_cell(ui, "theme", 46.0).on_hover_text(tip).clicked() {
            ui.ctx().set_theme(if dark { egui::Theme::Light } else { egui::Theme::Dark });
        }
    }

    fn menus(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.menu_button("File", |ui| {
            if ui.button("Open…  (Ctrl+O)").clicked() {
                actions.push(Action::Open);
            }
            if ui.button("Create PDF from images…").clicked() {
                actions.push(Action::CreateFromImages);
            }
            if ui.button("Convert to PDF (Word, Excel, HTML, Markdown, text…)…").clicked() {
                ui.close();
                self.convert_to_pdf();
            }
            ui.separator();
            let has = self.doc.is_some();
            if ui.add_enabled(has, egui::Button::new("Save  (Ctrl+S)")).clicked() {
                actions.push(Action::Save);
            }
            if ui.add_enabled(has, egui::Button::new("Save as…  (Ctrl+Shift+S)")).clicked() {
                actions.push(Action::SaveAs);
            }
            if ui.add_enabled(has, egui::Button::new("Close")).clicked() {
                actions.push(Action::Close);
            }
        });
        ui.menu_button("Edit", |ui| {
            let (u, r) = self.doc.as_ref().map(|d| (!d.undo.is_empty(), !d.redo.is_empty())).unwrap_or((false, false));
            if ui.add_enabled(u, egui::Button::new("Undo  (Ctrl+Z)")).clicked() {
                actions.push(Action::Undo);
            }
            if ui.add_enabled(r, egui::Button::new("Redo  (Ctrl+Y)")).clicked() {
                actions.push(Action::Redo);
            }
        });
        ui.menu_button("View", |ui| {
            if ui.button("Zoom in  (Ctrl +)").clicked() {
                self.zoom = (self.zoom * 1.2).min(6.0);
            }
            if ui.button("Zoom out  (Ctrl −)").clicked() {
                self.zoom = (self.zoom / 1.2).max(0.25);
            }
            if ui.button("Actual size").clicked() {
                self.zoom = 1.0;
            }
            if ui.button("Fit width").clicked() {
                self.fit_width = true;
            }
            ui.separator();
            let mut pref = ui.ctx().options(|o| o.theme_preference);
            let before = pref;
            ui.radio_value(&mut pref, egui::ThemePreference::System, "Match system");
            ui.radio_value(&mut pref, egui::ThemePreference::Light, "Light mode");
            ui.radio_value(&mut pref, egui::ThemePreference::Dark, "Dark mode");
            if pref != before {
                ui.ctx().set_theme(pref);
            }
        });
        ui.menu_button("Help", |ui| {
            if ui.button("Check for updates").clicked() {
                self.updates.check(true);
            }
            let mut on = self.updates.automatic();
            if ui.checkbox(&mut on, "Check once a day").changed() {
                self.updates.set_automatic(on);
            }
            ui.separator();
            ui.label(RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION"))).weak());
        });
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let p = theme::pal(ui);
        theme::card(p).inner_margin(Margin::same(10)).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for (si, (section, tools)) in Tool::SECTIONS.iter().enumerate() {
                    let color = theme::section_color(si);
                    ui.add_space(if si == 0 { 4.0 } else { 14.0 });
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        theme::chip(ui, section, color);
                    });
                    ui.add_space(4.0);
                    for &tool in *tools {
                        let selected = self.tool == tool;
                        if theme::tool_row(ui, tool.name(), selected, color).clicked() && !selected {
                            self.tool = tool;
                            self.mode = Mode::None;
                            self.privacy_report = None;
                        }
                    }
                }
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("Works offline · open source").small().weak());
                });
            });
        });
    }

    fn mode_button(&mut self, ui: &mut egui::Ui, mode: Mode, label: &str) {
        if ui.add(egui::Button::new(label).selected(self.mode == mode).frame(true)).clicked() {
            self.mode = if self.mode == mode { Mode::None } else { mode };
        }
    }

    fn tool_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(doc) = &self.doc else { return };
        let n = doc.sizes.len();
        let bytes = doc.bytes.clone();
        let bytes_len = bytes.len();
        let has_password = doc.password.is_some();
        let title = doc.title();
        let (si, section) = Tool::SECTIONS.iter().enumerate().find(|(_, s)| s.1.contains(&self.tool)).map(|(i, s)| (i, s.0)).unwrap_or((0, ""));
        let color = theme::section_color(si);
        let p = theme::pal(ui);
        egui::Frame::new()
            .fill(color)
            .corner_radius(CornerRadius { nw: 14, ne: 14, sw: 0, se: 0 })
            .inner_margin(Margin { left: 20, right: 20, top: 16, bottom: 16 })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new(section).font(theme::bold(11.0)).color(theme::INK));
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                    crate::icons::paint(ui, self.tool.name(), r, Color32::WHITE, theme::INK);
                    ui.add_space(4.0);
                    ui.label(RichText::new(self.tool.name()).font(theme::bold(26.0)).color(theme::INK));
                });
            });
        let (r, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 2.0), Sense::hover());
        ui.painter().rect_filled(r, 0, p.line);
        ui.visuals_mut().selection.bg_fill = color;
        egui::ScrollArea::vertical().auto_shrink([false, false]).content_margin(Margin::same(18)).show(ui, |ui| match self.tool {
            Tool::Read => {
                ui.label("Scroll to read. Ctrl + / Ctrl − to zoom.");
                if !self.search_hits.is_empty() {
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("Search results ({})", self.search_hits.len())).strong());
                    for h in &self.search_hits {
                        if ui.link(format!("p{}: {}", h.page + 1, truncate(&h.line, 60))).clicked() {
                            actions.push(Action::GoTo(h.page));
                        }
                    }
                }
                ui.add_space(8.0);
                let comments = annotate::list(&bytes).unwrap_or_default();
                if !comments.is_empty() {
                    ui.label(RichText::new(format!("Comments ({})", comments.len())).strong());
                    for c in comments {
                        if ui.link(format!("p{} · {} · {}: {}", c.page + 1, c.kind, c.author, truncate(&c.text, 50))).clicked() {
                            actions.push(Action::GoTo(c.page));
                        }
                    }
                }
            }
            Tool::Organize => self.organize_panel(ui, actions, n),
            Tool::Combine => {
                ui.label("Append other PDFs to the end of this document.");
                if ui.button("+ Add files…").clicked() {
                    if let Some(files) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_files() {
                        let others: Result<Vec<Vec<u8>>, _> = files.iter().map(std::fs::read).collect();
                        match others {
                            Ok(others) => actions.push(Action::Edit(
                                format!("Combined {} file(s)", others.len()),
                                Box::new(move |b| {
                                    let mut all: Vec<&[u8]> = vec![b];
                                    all.extend(others.iter().map(Vec::as_slice));
                                    pages::merge(&all)
                                }),
                            )),
                            Err(e) => self.error = Some(e.to_string()),
                        }
                    }
                }
                ui.add_space(8.0);
                ui.label(RichText::new("Tip: use Organize pages to rearrange afterwards.").weak());
            }
            Tool::Comment => {
                ui.label("Choose a comment type, then click or drag on the page.");
                ui.horizontal_wrapped(|ui| {
                    self.mode_button(ui, Mode::Note, "Sticky note");
                    self.mode_button(ui, Mode::Highlight, "Highlight");
                    self.mode_button(ui, Mode::Box, "□ Box");
                    self.mode_button(ui, Mode::TextBox, "Text box");
                });
                ui.add_space(6.0);
                ui.label("Comment text:");
                ui.add(egui::TextEdit::multiline(&mut self.comment_text).desired_rows(3));
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    ui.color_edit_button_rgb(&mut self.color);
                    ui.label("Author");
                    ui.text_edit_singleline(&mut self.author);
                });
                ui.add_space(8.0);
                if ui.button("✕ Remove all comments").clicked() {
                    actions.push(Action::Edit("Removed all comments".into(), Box::new(annotate::remove_all)));
                }
                self.review_section(ui, actions, &bytes);
            }
            Tool::FillSign => self.fill_sign_panel(ui, actions),
            Tool::Stamp => {
                ui.label("Pick a stamp, then click where it goes.");
                for (i, (label, c)) in STANDARD_STAMPS.iter().enumerate() {
                    let text = RichText::new(*label).color(color32(*c)).strong();
                    if ui.add(egui::Button::new(text).selected(self.stamp == i && self.mode == Mode::Stamp).frame(true)).clicked() {
                        self.stamp = i;
                        self.mode = Mode::Stamp;
                    }
                }
                ui.checkbox(&mut self.stamp_note, "Include name and date");
                ui.horizontal(|ui| {
                    ui.label("Name");
                    ui.text_edit_singleline(&mut self.author);
                });
            }
            Tool::Redact => {
                ui.label("Drag over anything you want gone: names, passport numbers, faces, signatures.");
                ui.add_space(4.0);
                self.mode_button(ui, Mode::Redact, "Mark areas");
                ui.add_space(6.0);
                self.private_info_panel(ui, actions);
                ui.add_space(6.0);
                if !self.redactions.is_empty() {
                    theme::note_box(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new(format!("{} MARKED", self.redactions.len())).font(theme::bold(11.0)));
                        for (i, r) in self.redactions.iter().enumerate() {
                            ui.label(RichText::new(format!("{:02}  Page {}", i + 1, r.page + 1)).font(theme::semibold(14.0)));
                        }
                    });
                } else {
                    ui.label(RichText::new("No areas marked by hand.").weak());
                }
                let ticked = self.ticked_findings();
                if ui.add_enabled(!self.redactions.is_empty(), egui::Button::new("↺ Clear marks")).clicked() {
                    self.redactions.clear();
                }
                ui.add(egui::Slider::new(&mut self.redact_dpi, 72.0..=300.0).text("quality (DPI)"));
                ui.add_space(6.0);
                let apply = ui.add_enabled(!self.redactions.is_empty() || !ticked.is_empty(), egui::Button::new(RichText::new("Apply redactions").font(theme::semibold(15.0)).color(theme::pal(ui).primary_fg)).fill(theme::pal(ui).primary_bg).min_size(Vec2::new(ui.available_width(), 44.0)));
                if apply.clicked() {
                    let mut list = std::mem::take(&mut self.redactions);
                    list.extend(ticked);
                    let dpi = self.redact_dpi;
                    let pages: BTreeSet<usize> = list.iter().map(|r| r.page).collect();
                    actions.push(Action::Edit(
                        format!("Redacted {} area(s) on {} page(s)", list.len(), pages.len()),
                        Box::new(move |b| redact::redact(b, &list, dpi)),
                    ));
                    self.mode = Mode::None;
                }
                ui.add_space(8.0);
                ui.label(
                    RichText::new(
                        "Redaction is real: affected pages are flattened to an image with the areas blacked out, \
                         so the hidden text cannot be copied or recovered. Text on those pages is no longer selectable.",
                    )
                    .weak(),
                );
            }
            Tool::Protect => {
                ui.label("Encrypt with AES-256. Anyone opening the file will need the password.");
                ui.add(egui::TextEdit::singleline(&mut self.pw1).password(true).hint_text("Password"));
                ui.add(egui::TextEdit::singleline(&mut self.pw2).password(true).hint_text("Confirm password"));
                ui.checkbox(&mut self.allow.print, "Allow printing");
                ui.checkbox(&mut self.allow.copy, "Allow copying text");
                ui.checkbox(&mut self.allow.modify, "Allow editing");
                let ok = !self.pw1.is_empty() && self.pw1 == self.pw2;
                if !self.pw2.is_empty() && self.pw1 != self.pw2 {
                    ui.colored_label(theme::bad(ui), "Passwords don't match");
                }
                if ui.add_enabled(ok, egui::Button::new("Save protected copy…")).clicked() {
                    let (pw, allow) = (self.pw1.clone(), self.allow);
                    actions.push(Action::ExportCopy("Protected".into(), Box::new(move |b| security::protect(b, &pw, None, allow))));
                }
                if has_password {
                    ui.add_space(8.0);
                    ui.checkbox(&mut self.keep_protection, "Keep the original password when saving");
                }
            }
            Tool::Compress => {
                ui.label(format!("Current size: {}", human_size(bytes_len)));
                ui.checkbox(&mut self.lossless, "Lossless only (don't touch images)");
                ui.add_enabled_ui(!self.lossless, |ui| {
                    ui.add(egui::Slider::new(&mut self.quality, 20..=95).text("image quality"));
                    ui.add(egui::Slider::new(&mut self.max_px, 600..=4000).text("max image size (px)"));
                });
                if ui.button("Compress").clicked() {
                    let opts = if self.lossless {
                        optimize::CompressOptions::lossless()
                    } else {
                        optimize::CompressOptions { image_quality: Some(self.quality), max_image_px: Some(self.max_px) }
                    };
                    let before = bytes_len;
                    actions.push(Action::Edit(
                        format!("Compressed (was {})", human_size(before)),
                        Box::new(move |b| optimize::compress(b, opts)),
                    ));
                }
            }
            Tool::Watermark => {
                ui.text_edit_singleline(&mut self.watermark_text);
                ui.add(egui::Slider::new(&mut self.watermark_opacity, 0.05..=1.0).text("opacity"));
                ui.horizontal(|ui| {
                    ui.label("Colour");
                    ui.color_edit_button_rgb(&mut self.color);
                });
                if ui.button("Add to all pages").clicked() {
                    let (t, c, o) = (self.watermark_text.clone(), self.color(), self.watermark_opacity);
                    actions.push(Action::Edit("Added watermark".into(), Box::new(move |b| overlay::watermark(b, &t, c, o, &[]))));
                }
            }
            Tool::Numbers => {
                ui.label("Format ({n} = page, {total} = page count). Also works for Bates numbers like ABC-{n}.");
                ui.text_edit_singleline(&mut self.number_format);
                let names = ["Top left", "Top centre", "Top right", "Bottom left", "Bottom centre", "Bottom right"];
                egui::ComboBox::from_label("Position").selected_text(names[self.number_pos]).show_ui(ui, |ui| {
                    for (i, n) in names.iter().enumerate() {
                        ui.selectable_value(&mut self.number_pos, i, *n);
                    }
                });
                ui.add(egui::DragValue::new(&mut self.number_start).range(0..=1_000_000).prefix("Start at "));
                if ui.button("Add numbers").clicked() {
                    let pos = [Position::TopLeft, Position::TopCenter, Position::TopRight, Position::BottomLeft, Position::BottomCenter, Position::BottomRight][self.number_pos];
                    let (f, s) = (self.number_format.clone(), self.number_start);
                    actions.push(Action::Edit("Added page numbers".into(), Box::new(move |b| overlay::page_numbers(b, &f, pos, s, 10.0))));
                }
            }
            Tool::Privacy => {
                match info::info(&bytes) {
                    Ok(i) => {
                        egui::Grid::new("props").num_columns(2).striped(true).show(ui, |ui| {
                            ui.label("Pages");
                            ui.label(i.pages.to_string());
                            ui.end_row();
                            ui.label("Size");
                            ui.label(human_size(i.file_size));
                            ui.end_row();
                            ui.label("PDF version");
                            ui.label(&i.version);
                            ui.end_row();
                            for (k, v) in &i.metadata {
                                ui.label(k);
                                ui.label(truncate(v, 40));
                                ui.end_row();
                            }
                        });
                        ui.add_space(6.0);
                        let w = i.privacy_warnings();
                        if w.is_empty() {
                            ui.colored_label(theme::good(ui), "✓ No hidden metadata, scripts or attachments found.");
                        } else {
                            ui.colored_label(theme::warn(ui), "This file carries hidden information:");
                            for w in w {
                                ui.label(format!("• {w}"));
                            }
                        }
                    }
                    Err(e) => {
                        ui.label(e.to_string());
                    }
                }
                ui.add_space(8.0);
                if ui.button("Remove hidden information").clicked() {
                    match privacy::sanitize(&bytes, privacy::SanitizeOptions::default()) {
                        Ok((out, report)) => {
                            self.privacy_report = Some(report.to_string());
                            actions.push(Action::Edit("Removed hidden information".into(), Box::new(move |_| Ok(out))));
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
                if let Some(r) = &self.privacy_report {
                    ui.label(RichText::new(r).monospace().small());
                }
            }
            Tool::Export => {
                ui.add(egui::Slider::new(&mut self.export_dpi, 72.0..=600.0).text("DPI"));
                ui.checkbox(&mut self.export_jpeg, "JPEG instead of PNG");
                if ui.button("Export all pages as images…").clicked() {
                    if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                        let fmt = if self.export_jpeg { ExportFormat::Jpeg { quality: 90 } } else { ExportFormat::Png };
                        let stem = title.trim_end_matches(".pdf").to_string();
                        let res = convert::export_images(&bytes, &(0..n).collect::<Vec<_>>(), self.export_dpi, fmt).map_err(|e| e.to_string()).and_then(|imgs| {
                            for (i, img) in imgs.iter().enumerate() {
                                std::fs::write(dir.join(format!("{stem}-{:03}.{}", i + 1, fmt.extension())), img).map_err(|e| e.to_string())?;
                            }
                            Ok(imgs.len())
                        });
                        match res {
                            Ok(c) => self.status = format!("Exported {c} image(s) to {}", dir.display()),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                if ui.button("Export text (.txt)…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Text", &["txt"]).set_file_name("document.txt").save_file() {
                        let res = text::extract(&bytes, &[])
                            .map(|pages| pages.iter().enumerate().map(|(i, t)| format!("--- page {} ---\n{}\n", i + 1, t)).collect::<String>())
                            .map_err(|e| e.to_string())
                            .and_then(|t| std::fs::write(&p, t).map_err(|e| e.to_string()));
                        match res {
                            Ok(()) => self.status = format!("Saved {}", p.display()),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                self.export_more(ui, &bytes);
            }
            Tool::Compare => {
                ui.label("Compare the text of this document with another version.");
                if ui.button("Choose other file…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                        match std::fs::read(&p).map_err(|e| e.to_string()).and_then(|o| text::compare(&bytes, &o).map_err(|e| e.to_string())) {
                            Ok(c) => self.compare_result = Some(c),
                            Err(e) => self.error = Some(e),
                        }
                    }
                }
                if let Some(c) = &self.compare_result {
                    if c.identical() {
                        ui.colored_label(theme::good(ui), "✓ The text is identical.");
                    } else {
                        ui.label(format!("Pages: {} vs {} · {} added, {} removed lines", c.pages_a, c.pages_b, c.inserted_lines, c.deleted_lines));
                        for line in c.diff.lines() {
                            let col = match line.chars().next() {
                                Some('+') => theme::good(ui),
                                Some('-') => theme::bad(ui),
                                Some('@') => theme::pal(ui).link,
                                _ => ui.visuals().weak_text_color(),
                            };
                            ui.label(RichText::new(line).monospace().small().color(col));
                        }
                    }
                }
                self.visual_compare(ui, &bytes);
            }
            Tool::Edit => self.edit_panel(ui, actions, &bytes),
            Tool::Forms => self.forms_panel(ui, actions),
            Tool::Certificate => self.certificate_panel(ui, actions, &bytes),
            Tool::Ocr => self.ocr_panel(ui),
            Tool::Measure => self.measure_panel(ui, actions),
            Tool::Media => self.media_panel(ui, actions, &bytes),
            Tool::JavaScript => self.javascript_panel(ui, actions, &bytes),
            Tool::Accessibility => self.accessibility_panel(ui, actions, &bytes),
            Tool::Standards => self.standards_panel(ui, actions, &bytes),
            Tool::Print => self.print_panel(ui, actions, &bytes),
            Tool::SearchIndex => self.index_panel(ui, actions),
            Tool::Actions => self.actions_panel(ui, actions),
        });
    }

    fn organize_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>, n: usize) {
        ui.label("Click thumbnails to select pages.");
        ui.horizontal(|ui| {
            if ui.button("All").clicked() {
                self.selection = (0..n).collect();
            }
            if ui.button("None").clicked() {
                self.selection.clear();
            }
            ui.label(format!("{} selected", self.selection.len()));
        });
        let sel: Vec<usize> = self.selection.iter().copied().collect();
        let has = !sel.is_empty();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(has, egui::Button::new("↺ Left")).clicked() {
                let s = sel.clone();
                actions.push(Action::Edit("Rotated".into(), Box::new(move |b| pages::rotate(b, &s, 270))));
            }
            if ui.add_enabled(has, egui::Button::new("↻ Right")).clicked() {
                let s = sel.clone();
                actions.push(Action::Edit("Rotated".into(), Box::new(move |b| pages::rotate(b, &s, 90))));
            }
            if ui.add_enabled(has && sel.len() < n, egui::Button::new("✕ Delete")).clicked() {
                let s = sel.clone();
                actions.push(Action::Edit(format!("Deleted {} page(s)", s.len()), Box::new(move |b| pages::delete(b, &s))));
                self.selection.clear();
            }
            if ui.add_enabled(has, egui::Button::new("↑ Earlier")).clicked() {
                let order = move_pages(n, &self.selection, true);
                self.selection = self.selection.iter().map(|&p| order.iter().position(|&o| o == p).unwrap_or(p)).collect();
                actions.push(Action::Edit("Moved pages".into(), Box::new(move |b| pages::reorder(b, &order))));
            }
            if ui.add_enabled(has, egui::Button::new("↓ Later")).clicked() {
                let order = move_pages(n, &self.selection, false);
                self.selection = self.selection.iter().map(|&p| order.iter().position(|&o| o == p).unwrap_or(p)).collect();
                actions.push(Action::Edit("Moved pages".into(), Box::new(move |b| pages::reorder(b, &order))));
            }
            if ui.add_enabled(has, egui::Button::new("Duplicate")).clicked() {
                let mut order: Vec<usize> = (0..n).collect();
                for &p in sel.iter().rev() {
                    order.insert(p + 1, p);
                }
                actions.push(Action::Edit("Duplicated pages".into(), Box::new(move |b| pages::reorder(b, &order))));
            }
            if ui.add_enabled(has, egui::Button::new("Extract to new file…")).clicked() {
                let s = sel.clone();
                actions.push(Action::ExportCopy("Extracted pages".into(), Box::new(move |b| pages::extract(b, &s))));
            }
            if ui.button("+ Blank page").clicked() {
                let at = sel.first().map(|p| p + 1).unwrap_or(n);
                actions.push(Action::Edit("Inserted blank page".into(), Box::new(move |b| pages::insert_blank(b, at))));
            }
            if ui.button("Insert PDF…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("PDF", &["pdf"]).pick_file() {
                    if let Ok(other) = std::fs::read(&p) {
                        let at = sel.first().map(|p| p + 1).unwrap_or(n);
                        actions.push(Action::Edit(
                            "Inserted pages".into(),
                            Box::new(move |b| {
                                let m = amrpdf_core::page_count(&other)?;
                                let mut s: Vec<pages::PageRef> = (0..at).map(|i| pages::PageRef::new(0, i)).collect();
                                s.extend((0..m).map(|i| pages::PageRef::new(1, i)));
                                s.extend((at..n).map(|i| pages::PageRef::new(0, i)));
                                pages::assemble(&[b, &other], &s)
                            }),
                        ));
                    }
                }
            }
        });
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.split_every).range(1..=1000).prefix("Split every ").suffix(" page(s)"));
            if ui.button("Split…").clicked() {
                if let (Some(dir), Some(doc)) = (rfd::FileDialog::new().pick_folder(), &self.doc) {
                    let stem = doc.title().trim_end_matches(".pdf").to_string();
                    let res = pages::split_every(&doc.bytes, self.split_every).map_err(|e| e.to_string()).and_then(|parts| {
                        for (i, p) in parts.iter().enumerate() {
                            std::fs::write(dir.join(format!("{stem}-{:03}.pdf", i + 1)), p).map_err(|e| e.to_string())?;
                        }
                        Ok(parts.len())
                    });
                    match res {
                        Ok(c) => self.status = format!("Split into {c} files in {}", dir.display()),
                        Err(e) => self.error = Some(e),
                    }
                }
            }
        });
        ui.separator();
        // Thumbnail grid.
        let ctx = ui.ctx().clone();
        let mut rendered = 0;
        const CELL: f32 = 116.0;
        let columns = ((ui.available_width() + ui.spacing().item_spacing.x) / (CELL + ui.spacing().item_spacing.x)).floor().max(1.0) as usize;
        egui::Grid::new("thumbnails").num_columns(columns).show(ui, |ui| {
            for i in 0..n {
                let Some(doc) = &mut self.doc else { return };
                if !doc.thumbs.contains_key(&i) && rendered < 4 {
                    if let Ok(img) = doc.renderer.render(i, 0.22) {
                        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.pixels);
                        doc.thumbs.insert(i, ctx.load_texture(format!("thumb{i}"), ci, egui::TextureOptions::LINEAR));
                    }
                    rendered += 1;
                }
                let (w, h) = doc.sizes[i];
                let s = 110.0 / w.max(h);
                let size = Vec2::new(w * s, h * s);
                ui.vertical(|ui| {
                    let (rect, resp) = ui.allocate_exact_size(size + Vec2::splat(6.0), Sense::click());
                    let selected = self.selection.contains(&i);
                    let inner = rect.shrink(3.0);
                    if let Some(t) = doc.thumbs.get(&i) {
                        ui.painter().image(t.id(), inner, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    } else {
                        ui.painter().rect_filled(inner, 2.0, Color32::from_gray(200));
                    }
                    let stroke = if selected { Stroke::new(3.0, theme::PINK) } else { Stroke::new(1.0, theme::pal(ui).line) };
                    ui.painter().rect_stroke(rect, 3.0, stroke, egui::StrokeKind::Inside);
                    if resp.clicked() {
                        if !self.selection.remove(&i) {
                            self.selection.insert(i);
                        }
                    }
                    if resp.double_clicked() {
                        actions.push(Action::GoTo(i));
                    }
                    ui.label(RichText::new(format!("{}", i + 1)).small());
                });
                if (i + 1) % columns == 0 {
                    ui.end_row();
                }
            }
        });
        if rendered >= 4 {
            ctx.request_repaint();
        }
    }

    fn fill_sign_panel(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::pal(ui);
        match self.form_type {
            forms::FormType::XfaOnly => {
                theme::note_box(ui, |ui| {
                    ui.label(RichText::new("Adobe-only form").font(theme::semibold(15.0)));
                    ui.label(
                        "This form is built in Adobe's XFA format. Its fields only exist inside Adobe Reader, so they can't be filled in here. \
                         You can still type onto the page with \"Add text anywhere\" below, but offices that use this form usually expect it filled in Adobe Reader.",
                    );
                });
                ui.add_space(10.0);
            }
            forms::FormType::Hybrid => {
                ui.label(RichText::new("This form also has an Adobe-only (XFA) copy. It's removed when your answers are written in, so they show in every PDF reader.").small().color(p.weak));
                ui.add_space(6.0);
            }
            _ => {}
        }
        let fillable: Vec<usize> = (0..self.form_values.len()).filter(|&i| fill::fillable(&self.form_values[i].0)).collect();
        if !fillable.is_empty() {
            ui.label(RichText::new(format!("Form fields ({})", fillable.len())).font(theme::semibold(15.0)));
            ui.label(RichText::new("Click a field on the page and type. Tab moves to the next field. Answers are written in when you apply or save.").small().color(p.weak));
            ui.add_space(6.0);
            let changed = self.changed_form_values().len();
            let label = match changed {
                0 => "No changes yet".to_string(),
                1 => "Apply 1 change".to_string(),
                n => format!("Apply {n} changes"),
            };
            if ui.add_enabled_ui(changed > 0, |ui| theme::primary(ui, &label)).inner.clicked() {
                self.apply_form_values();
            }
            ui.add_space(8.0);
            egui::ScrollArea::vertical().id_salt("field-list").max_height(320.0).show(ui, |ui| {
                for &i in &fillable {
                    let (f, v) = &self.form_values[i];
                    let shown = match f.kind {
                        forms::FieldKind::Checkbox | forms::FieldKind::Radio => if v.is_empty() || v == "Off" { "—".to_string() } else { "✓ ".to_string() + v },
                        _ if v.is_empty() => "—".to_string(),
                        _ => truncate(v, 30),
                    };
                    let page = f.widgets.first().map(|w| w.page);
                    let resp = ui
                        .add(egui::Button::new(RichText::new(format!("{}\n{}", truncate(&f.label, 40), shown)).small()).frame(false).wrap())
                        .on_hover_text(format!("{}\n{}", f.label, f.name));
                    if let (true, Some(pg)) = (resp.clicked(), page) {
                        actions.push(Action::GoTo(pg));
                    }
                }
            });
            ui.separator();
        }
        ui.label(RichText::new("Add text anywhere").strong());
        ui.add(egui::TextEdit::multiline(&mut self.place_text).desired_rows(2).hint_text("Type text, then click on the page"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut self.font_size).range(4.0..=72.0).suffix(" pt"));
            ui.color_edit_button_rgb(&mut self.color);
        });
        ui.horizontal_wrapped(|ui| {
            self.mode_button(ui, Mode::PlaceText, "Place text");
            self.mode_button(ui, Mode::PlaceDate, "Place today's date");
        });
        ui.separator();
        ui.label(RichText::new("Signature").strong());
        ui.horizontal_wrapped(|ui| {
            if ui.button("Draw signature…").clicked() {
                self.signature_pad.open = true;
            }
            if ui.button("Use image…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("Images", &["png", "jpg", "jpeg"]).pick_file() {
                    match std::fs::read(&p) {
                        Ok(b) => {
                            self.signature_image = Some(b);
                            self.mode = Mode::PlaceImage;
                        }
                        Err(e) => self.error = Some(e.to_string()),
                    }
                }
            }
        });
        ui.add_enabled_ui(!self.signature.is_empty(), |ui| self.mode_button(ui, Mode::PlaceSignature, "Place drawn signature"));
        ui.add_enabled_ui(self.signature_image.is_some(), |ui| self.mode_button(ui, Mode::PlaceImage, "Place image"));
        ui.add_space(6.0);
        ui.label(RichText::new("Signatures are drawn onto the page as vector ink. For a cryptographic signature with a digital ID, use Certificates.").weak().small());
    }

    fn signature_window(&mut self, ctx: &egui::Context) {
        if !self.signature_pad.open {
            return;
        }
        let mut open = true;
        let mut done = false;
        egui::Window::new("Draw your signature").open(&mut open).resizable(false).collapsible(false).show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(Vec2::new(480.0, 180.0), Sense::drag());
            let p = ui.painter_at(rect);
            p.rect_filled(rect, 4.0, Color32::WHITE);
            p.line_segment([Pos2::new(rect.left() + 20.0, rect.bottom() - 40.0), Pos2::new(rect.right() - 20.0, rect.bottom() - 40.0)], Stroke::new(1.0, Color32::LIGHT_GRAY));
            if resp.drag_started() {
                self.signature_pad.strokes.push(Vec::new());
            }
            if resp.dragged() {
                if let (Some(pos), Some(s)) = (resp.interact_pointer_pos(), self.signature_pad.strokes.last_mut()) {
                    let local = (pos - rect.min).to_pos2();
                    if s.last().is_none_or(|l| l.distance(local) > 1.0) {
                        s.push(local);
                    }
                }
            }
            for s in &self.signature_pad.strokes {
                let pts: Vec<Pos2> = s.iter().map(|p| rect.min + p.to_vec2()).collect();
                p.add(egui::Shape::line(pts, Stroke::new(2.5, Color32::from_rgb(15, 25, 110))));
            }
            ui.horizontal(|ui| {
                if ui.button("Clear").clicked() {
                    self.signature_pad.strokes.clear();
                }
                if ui.add_enabled(!self.signature_pad.strokes.is_empty(), egui::Button::new("Use this signature")).clicked() {
                    done = true;
                }
            });
        });
        if done {
            self.signature = self.signature_pad.strokes.iter().map(|s| s.iter().map(|p| (p.x, p.y)).collect()).collect();
            self.signature_pad.open = false;
            self.mode = Mode::PlaceSignature;
            self.status = "Click on the page where the signature should go.".into();
        }
        if !open {
            self.signature_pad.open = false;
        }
    }

    fn page_view(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let ppp = ui.ctx().pixels_per_point();
        let mode = self.mode;
        let tool = self.tool;
        let scroll_to = self.scroll_to.take();
        let ctx = ui.ctx().clone();
        let pal = theme::pal(ui);
        if self.fit_width {
            self.fit_width = false;
            if let Some(w) = self.doc.as_ref().and_then(|d| d.sizes.iter().map(|s| s.0).reduce(f32::max)) {
                self.zoom = ((ui.available_width() - 80.0) / w).clamp(0.25, 2.0);
            }
        }
        let zoom = self.zoom;
        let fill_forms = self.tool == Tool::FillSign && mode == Mode::None;
        let Some(doc) = &mut self.doc else { return };
        let mut renders = 0;
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(p) = scroll_to.filter(|p| *p < doc.sizes.len()) {
            area = area.vertical_scroll_offset((self.pages.top(&doc.sizes, p, zoom) - PAGE_GAP / 2.0).max(0.0));
            self.pinned = Some(Pin { page: p, at: None, settle: 2 });
        } else if self.pages.zoom > 0.0 && self.pages.zoom != zoom && !doc.sizes.is_empty() {
            area = area.scroll_offset(self.pages.after_zoom(&doc.sizes, zoom));
            // Zooming shouldn't change the page number.
            self.pinned = Some(Pin { page: self.current_page, at: None, settle: 2 });
        }
        let mut tops = [0.0f32; 2];
        let out = area.show(ui, |ui| {
            let origin = ui.min_rect().top();
            ui.vertical_centered(|ui| {
                ui.add_space(PAGE_GAP);
                for i in 0..doc.sizes.len() {
                    let (w, h) = doc.sizes[i];
                    let size = Vec2::new(w * zoom, h * zoom);
                    let sense = if mode == Mode::None { Sense::click() } else { Sense::click_and_drag() };
                    let (rect, resp) = ui.allocate_exact_size(size, sense);
                    if i < 2 {
                        tops[i] = rect.top() - origin;
                    }
                    if ui.is_rect_visible(rect) {
                        let scale = zoom * ppp;
                        let stale = doc.textures.get(&i).is_none_or(|(s, _)| (s - scale).abs() > 0.01);
                        if stale && renders < MAX_RENDERS_PER_FRAME {
                            renders += 1;
                            if let Ok(img) = doc.renderer.render(i, scale) {
                                let ci = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &img.pixels);
                                doc.textures.insert(i, (scale, ctx.load_texture(format!("page{i}"), ci, egui::TextureOptions::LINEAR)));
                            }
                        } else if stale {
                            ctx.request_repaint();
                        }
                        let p = ui.painter();
                        p.rect_filled(rect.translate(pal.page_shadow.0), 4, pal.page_shadow.1);
                        match doc.textures.get(&i) {
                            Some((_, t)) => {
                                p.image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            }
                            None => {
                                p.rect_filled(rect, 0.0, Color32::WHITE);
                            }
                        }
                        p.rect_stroke(rect, 0, pal.page_stroke, egui::StrokeKind::Outside);
                    }
                    let to_view = |pos: Pos2| ((pos.x - rect.left()) / zoom, (pos.y - rect.top()) / zoom);
                    // Interaction.
                    if mode.is_drag() {
                        if resp.drag_started() {
                            if let Some(pos) = resp.interact_pointer_pos() {
                                self.drag_start = Some((i, pos));
                            }
                        }
                        if let (Some((pi, start)), Some(cur)) = (self.drag_start, resp.interact_pointer_pos()) {
                            if pi == i && resp.dragged() {
                                let cur = rect.clamp(cur);
                                if mode == Mode::MeasureDistance {
                                    ui.painter().line_segment([start, cur], Stroke::new(2.0, Color32::from_rgb(230, 80, 20)));
                                    let (a, b) = (to_view(start), to_view(cur));
                                    let d = ((b.0 - a.0).powi(2) + (b.1 - a.1).powi(2)).sqrt() * 25.4 / 72.0 * self.x.measure_ratio;
                                    ui.painter().text(cur + Vec2::new(10.0, -10.0), egui::Align2::LEFT_BOTTOM, format!("{d:.2} {}", self.x.measure_unit), egui::FontId::proportional(13.0), Color32::from_rgb(230, 80, 20));
                                } else {
                                    let r = Rect::from_two_pos(start, cur).intersect(rect);
                                    let fill = if mode == Mode::Redact { Color32::from_black_alpha(140) } else { Color32::from_rgba_unmultiplied(80, 160, 255, 50) };
                                    ui.painter().rect_filled(r, 0.0, fill);
                                    ui.painter().rect_stroke(r, 0.0, Stroke::new(3.0, theme::PINK), egui::StrokeKind::Outside);
                                }
                            }
                            if pi == i && resp.drag_stopped() {
                                let (ax, ay) = to_view(start);
                                let (bx, by) = to_view(cur);
                                let (w, h) = doc.sizes[i];
                                let (ax, ay, bx, by) = (ax.clamp(0.0, w), ay.clamp(0.0, h), bx.clamp(0.0, w), by.clamp(0.0, h));
                                let r = ViewRect::from_corners(ax, ay, bx, by);
                                actions.push(Action::PageDrag { page: i, rect: r, line: ((ax, ay), (bx, by)) });
                                self.drag_start = None;
                            }
                        }
                    } else if resp.clicked() {
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let (x, y) = to_view(pos);
                            actions.push(Action::PageClick { page: i, x, y });
                        }
                    }
                    if mode != Mode::None && resp.hovered() {
                        ctx.set_cursor_icon(if mode.is_drag() { egui::CursorIcon::Crosshair } else { egui::CursorIcon::Cell });
                    }
                    if tool == Tool::Redact {
                        panels::draw_findings(&self.x, ui.painter(), rect.min, zoom, i);
                    }
                    // Pending redactions.
                    for r in self.redactions.iter().filter(|r| r.page == i) {
                        let rr = Rect::from_min_size(rect.min + Vec2::new(r.rect.x, r.rect.y) * zoom, Vec2::new(r.rect.w, r.rect.h) * zoom);
                        ui.painter().rect_filled(rr, 0.0, theme::INK);
                        ui.painter().rect_stroke(rr.expand(2.0), 2, Stroke::new(3.0, theme::PINK), egui::StrokeKind::Outside);
                    }
                    panels::draw_measurements(&self.x, ui.painter(), rect.min, zoom, i);
                    // Fill & Sign: editable form fields right on the page.
                    if fill_forms {
                        for (fi, (f, v)) in self.form_values.iter_mut().enumerate() {
                            if !fill::fillable(f) {
                                continue;
                            }
                            for (wi, w) in f.widgets.iter().enumerate().filter(|(_, w)| w.page == i) {
                                let r = Rect::from_min_size(rect.min + Vec2::new(w.rect.x, w.rect.y) * zoom, Vec2::new(w.rect.w, w.rect.h) * zoom);
                                if ui.is_rect_visible(r) {
                                    fill::widget(ui, r, zoom, f, w, v, egui::Id::unique(("form-field", fi, wi)));
                                }
                            }
                        }
                    }
                    // Search highlights (page-level marker).
                    if self.search_hits.iter().any(|h| h.page == i) {
                        ui.painter().circle_filled(rect.right_top() + Vec2::new(-12.0, 12.0), 6.0, Color32::from_rgb(255, 200, 0));
                    }
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("Page {} of {}", i + 1, doc.sizes.len())).small().weak());
                    ui.add_space(PAGE_GAP);
                }
            });
        });
        self.pages = PageLayout {
            zoom,
            first: tops[0],
            between: if doc.sizes.len() > 1 { tops[1] - tops[0] - doc.sizes[0].1 * zoom } else { self.pages.between },
            offset: out.state.clamped_offset(),
            view: out.inner_rect.size(),
        };
        let y = out.state.clamped_offset().y;
        if let Some(pin) = &mut self.pinned {
            match pin.at {
                None if pin.settle > 0 => {
                    pin.settle -= 1;
                    ctx.request_repaint();
                }
                None => pin.at = Some(y),
                Some(at) if (at - y).abs() > 2.0 => self.pinned = None,
                Some(_) => {}
            }
        }
        self.current_page = match &self.pinned {
            Some(p) => p.page.min(doc.sizes.len().saturating_sub(1)),
            // The page filling the upper part of the view.
            None => self.pages.page_at(&doc.sizes, y + self.pages.view.y * 0.4, zoom),
        };
        if renders >= MAX_RENDERS_PER_FRAME {
            ctx.request_repaint();
        }
    }

    fn home(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let p = theme::pal(ui);
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.2).max(24.0));
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(132.0), Sense::hover());
            theme::logo(ui.painter(), mark, p.dark);
            ui.add_space(12.0);
            ui.label(RichText::new("Amr's PDF Editor").font(theme::bold(64.0)));
            ui.label(RichText::new("A private PDF editor. Your documents never leave this computer.").size(18.0).color(p.weak));
            ui.add_space(18.0);
            let chips = [("PRIVATE", theme::GREEN), ("OPEN SOURCE", theme::BLUE), ("NO ACCOUNTS", theme::PINK), ("AES-256", theme::ORANGE)];
            ui.allocate_ui_with_layout(Vec2::new(400.0, 26.0), egui::Layout::left_to_right(Align::Center), |ui| {
                for (t, c) in chips {
                    theme::chip(ui, t, c);
                }
            });
            ui.add_space(28.0);
            ui.allocate_ui(Vec2::new(300.0, 120.0), |ui| {
                if theme::primary(ui, "Open a PDF").clicked() {
                    actions.push(Action::Open);
                }
                ui.add_space(4.0);
                if ui.add_sized([ui.available_width(), 44.0], egui::Button::new(RichText::new("Create PDF from images").font(theme::semibold(15.0)))).clicked() {
                    actions.push(Action::CreateFromImages);
                }
            });
            ui.add_space(14.0);
            ui.label(RichText::new("…or drop a PDF, web page (HTML) or image anywhere in this window").color(p.weak));
        });
    }

    fn password_dialog(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.password_prompt else { return };
        let mut submit = false;
        let mut cancel = false;
        egui::Modal::new(egui::Id::unique("password")).show(ctx, |ui| {
            ui.heading("Password required");
            ui.label(format!("{} is protected.", prompt.path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
            let r = ui.add(egui::TextEdit::singleline(&mut prompt.input).password(true).hint_text("Password"));
            r.request_focus();
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                submit = true;
            }
            if let Some(e) = &prompt.error {
                ui.colored_label(theme::bad(ui), e);
            }
            ui.horizontal(|ui| {
                if ui.button("Open").clicked() {
                    submit = true;
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel {
            self.password_prompt = None;
        } else if submit {
            match security::unlock(&prompt.bytes, &prompt.input) {
                Ok(bytes) => {
                    let p = self.password_prompt.take().unwrap();
                    self.set_doc(Some(p.path), bytes, Some(p.input));
                }
                Err(_) => prompt.error = Some("Incorrect password".into()),
            }
        }
    }

    fn error_dialog(&mut self, ctx: &egui::Context) {
        let Some(msg) = self.error.clone() else { return };
        egui::Modal::new(egui::Id::unique("error")).show(ctx, |ui| {
            ui.heading("Something went wrong");
            ui.label(msg);
            if ui.button("OK").clicked() {
                self.error = None;
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }
}

impl App {
    fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let mut actions = Vec::new();
        self.shortcuts(&ctx, &mut actions);
        if self.shot.as_ref().is_some_and(|s| s.frames_seen() == 1) && shot::Shot::find_private_info() {
            self.start_private_info();
        }
        let searching = self.searching_private_info();
        if let Some(shot) = &mut self.shot {
            if shot.frames_seen() == 0 {
                if let Some(t) = shot::Shot::theme() {
                    ctx.set_theme(t);
                }
                if let Some(name) = shot::Shot::tool() {
                    if let Some((t, _)) = Tool::ALL.iter().find(|(_, n)| n.eq_ignore_ascii_case(&name)) {
                        self.tool = *t;
                    }
                }
            }
            // Wait for a search to finish before taking the picture.
            if !(searching && shot.frames_seen() > 2) {
                shot.tick(&ctx);
            }
        }

        let p = theme::pal(ui);
        let gap = 14i8;
        egui::Panel::top("menu")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: gap, right: gap, top: gap, bottom: 0 }))
            .show(ui, |ui| self.top_bar(ui, &mut actions));
        theme::resize_edges(ui.ctx());
        egui::Panel::bottom("status")
            .show_separator_line(false)
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 18, right: 18, top: 6, bottom: 8 }))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    theme::chip(ui, "PRIVATE", theme::GREEN);
                    ui.label(RichText::new(&self.status).small().color(p.weak));
                    if self.mode != Mode::None {
                        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("Esc to stop").small().color(p.weak));
                            theme::chip(ui, &format!("TOOL: {:?}", self.mode).to_uppercase(), theme::PINK);
                        });
                    }
                });
            });
        if self.doc.is_some() {
            egui::Panel::left("tools")
                .resizable(false)
                .exact_size(236.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: gap, right: 0, top: gap, bottom: 0 }))
                .show(ui, |ui| self.sidebar(ui));
            egui::Panel::right("options")
                .resizable(true)
                .default_size(330.0)
                .min_size(290.0)
                .max_size(520.0)
                .show_separator_line(false)
                .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: 0, right: gap, top: gap, bottom: 0 }))
                .show(ui, |ui| {
                    // A child with a fixed size, so nothing inside a tool can
                    // stretch the panel (and with it every other tool).
                    let rect = ui.available_rect_before_wrap();
                    ui.allocate_rect(rect, Sense::hover());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect));
                    child.shrink_clip_rect(rect);
                    theme::card(p).show(&mut child, |ui| self.tool_panel(ui, &mut actions));
                    self.panel_width = rect.width();
                });
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.bg).inner_margin(Margin { left: gap, right: gap, top: gap, bottom: 0 }))
            .show(ui, |ui| {
                egui::Frame::new().fill(p.canvas).corner_radius(16).show(ui, |ui| {
                    ui.set_min_size(ui.available_size());
                    if self.doc.is_some() {
                        self.page_view(ui, &mut actions);
                    } else {
                        self.home(ui, &mut actions);
                    }
                });
            });

        self.poll_jobs(&ctx);
        self.update_card(&ctx);
        self.signature_window(&ctx);
        self.password_dialog(&ctx);
        self.error_dialog(&ctx);
        self.run(&ctx, actions);
    }
}

/// New page order after moving `selected` pages one step earlier/later.
fn move_pages(n: usize, selected: &BTreeSet<usize>, earlier: bool) -> Vec<usize> {
    let mut order: Vec<usize> = (0..n).collect();
    if earlier {
        for i in 1..n {
            if selected.contains(&order[i]) && !selected.contains(&order[i - 1]) {
                order.swap(i, i - 1);
            }
        }
    } else {
        for i in (0..n.saturating_sub(1)).rev() {
            if selected.contains(&order[i]) && !selected.contains(&order[i + 1]) {
                order.swap(i, i + 1);
            }
        }
    }
    order
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The real interface, without a window.
    struct Harness {
        ctx: egui::Context,
        app: App,
    }

    impl Harness {
        fn open(pages: usize) -> Harness {
            let one = amrpdf_core::convert::text_to_pdf("A page", 12.0).unwrap();
            let bytes = pages::merge(&vec![one.as_slice(); pages]).unwrap();
            let ctx = egui::Context::default();
            let mut app = App::with_context(&ctx, None);
            app.set_doc(None, bytes, None);
            let mut h = Harness { ctx, app };
            h.frames(6, vec![]);
            h
        }

        fn frames(&mut self, n: usize, events: Vec<egui::Event>) {
            for i in 0..n {
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 860.0))),
                    events: if i == 0 { events.clone() } else { vec![] },
                    ..Default::default()
                };
                let mut out = self.ctx.run_ui(input, |ui| self.app.frame(ui));
                out.textures_delta.clear(); // nothing is drawn
            }
        }

        fn go(&mut self, page: usize) {
            let ctx = self.ctx.clone();
            self.app.run(&ctx, vec![Action::GoTo(page)]);
        }

        /// Page and position in it (0 to 1) at the middle of the view.
        fn middle(&self) -> (usize, f32) {
            let (l, sizes) = (self.app.pages, &self.app.doc.as_ref().unwrap().sizes);
            let y = l.offset.y + l.view.y / 2.0;
            let p = l.page_at(sizes, y, l.zoom);
            (p, (y - l.top(sizes, p, l.zoom)) / (sizes[p].1 * l.zoom))
        }
    }

    #[test]
    fn no_tool_stretches_the_panel() {
        let mut h = Harness::open(12);
        let width = h.app.panel_width;
        assert!((290.0..=520.0).contains(&width), "{width}");
        for (tool, name) in Tool::ALL {
            h.app.tool = *tool;
            h.frames(4, vec![]);
            assert_eq!(h.app.panel_width, width, "{name}");
            assert!(h.app.pages.view.x > 500.0, "{name} squeezed the pages");
        }
    }

    #[test]
    fn page_number_is_steady_after_a_jump() {
        let mut h = Harness::open(6);
        for target in [1, 2, 3, 4, 5, 4, 3, 0] {
            h.go(target);
            for _ in 0..12 {
                h.frames(1, vec![]);
                assert_eq!(h.app.current_page, target);
            }
        }
        // Scrolling by hand counts pages again.
        h.go(2);
        h.frames(6, vec![]);
        let over = Pos2::new(600.0, 450.0);
        h.frames(1, vec![egui::Event::PointerMoved(over)]);
        for _ in 0..30 {
            h.frames(3, vec![egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta: Vec2::new(0.0, -150.0), phase: egui::TouchPhase::Move, modifiers: Default::default(), source: egui::MouseWheelSource::Wheel }]);
        }
        assert!(h.app.current_page > 2, "still on {}", h.app.current_page);
    }

    #[test]
    fn zoom_keeps_the_same_spot() {
        let mut h = Harness::open(20);
        h.go(11);
        h.frames(6, vec![]);
        let before = h.middle();
        for factor in [1.2, 1.2, 1.2, 1.0 / 1.2, 1.0 / 1.2, 1.0 / 1.2, 1.0 / 1.2] {
            h.app.zoom *= factor;
            h.frames(5, vec![]);
            let now = h.middle();
            assert_eq!((h.app.current_page, now.0), (11, before.0));
            assert!((now.1 - before.1).abs() < 0.02, "{before:?} became {now:?} at {}", h.app.zoom);
        }
    }

    #[test]
    fn move_pages_earlier_and_later() {
        let sel: BTreeSet<usize> = [2].into();
        assert_eq!(move_pages(4, &sel, true), [0, 2, 1, 3]);
        assert_eq!(move_pages(4, &sel, false), [0, 1, 3, 2]);
        let first: BTreeSet<usize> = [0].into();
        assert_eq!(move_pages(3, &first, true), [0, 1, 2]);
    }
}
