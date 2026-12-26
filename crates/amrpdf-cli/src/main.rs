//! `amrpdf` — every Amr's PDF Editor feature from the command line. Nothing leaves
//! your machine.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use amrpdf_core::annotate;
use amrpdf_core::convert::{self, ExportFormat, PageSize};
use amrpdf_core::overlay::{self, Overlay, Position};
use amrpdf_core::pages;
use amrpdf_core::redact::{self, Redaction};
use amrpdf_core::edit::{self, LinkTarget};
use amrpdf_core::forms::NewField;
use amrpdf_core::sign::{self, SignOptions, Signer};
use amrpdf_core::{html, accessibility, attachments, batch, export, index, javascript, ocr, pdfa, pii, preflight, xfdf};
use amrpdf_core::{forms, info, optimize, privacy, security, text, Color, ViewRect};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "amrpdf", version, about = "Private, offline PDF toolkit", long_about = None)]
struct Cli {
    /// Password for encrypted input files.
    #[arg(long, global = true)]
    password: Option<String>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show document properties and privacy warnings.
    Info { input: PathBuf },
    /// Combine several PDFs into one.
    Merge {
        #[arg(required = true, num_args = 2..)]
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Keep only the given pages (e.g. "1-3,7,10-").
    Extract { input: PathBuf, pages: String, #[arg(short, long)] output: PathBuf },
    /// Delete pages.
    Delete { input: PathBuf, pages: String, #[arg(short, long)] output: PathBuf },
    /// Reorder pages: the new order as a page list, e.g. "3,1,2".
    Reorder { input: PathBuf, order: String, #[arg(short, long)] output: PathBuf },
    /// Rotate pages clockwise.
    Rotate {
        input: PathBuf,
        #[arg(short, long, default_value = "all")]
        pages: String,
        #[arg(short, long, default_value_t = 90)]
        degrees: i32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Split into files of N pages each.
    Split {
        input: PathBuf,
        #[arg(short = 'n', long, default_value_t = 1)]
        every: usize,
        /// Output directory.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Reduce file size.
    Compress {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// JPEG quality for images (1-100).
        #[arg(long, default_value_t = 75)]
        quality: u8,
        /// Downscale images larger than this (pixels).
        #[arg(long, default_value_t = 2000)]
        max_image_px: u32,
        /// Do not touch images at all.
        #[arg(long)]
        lossless: bool,
    },
    /// Encrypt with AES-256.
    Protect {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        /// Password required to open the file.
        #[arg(long)]
        user_password: String,
        /// Password granting full rights (random if omitted).
        #[arg(long)]
        owner_password: Option<String>,
        #[arg(long)]
        no_print: bool,
        #[arg(long)]
        no_copy: bool,
        #[arg(long)]
        no_modify: bool,
    },
    /// Remove a password (you must know it: pass --password).
    Unlock { input: PathBuf, #[arg(short, long)] output: PathBuf },
    /// Remove metadata, JavaScript and attachments.
    Sanitize { input: PathBuf, #[arg(short, long)] output: PathBuf },
    /// Permanently black out regions. --area PAGE:x,y,w,h (points from top-left; repeatable).
    Redact {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long = "area", required = true)]
        areas: Vec<String>,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
    },
    /// List names, ID numbers, emails and other private details, and optionally redact them.
    ///
    /// Always check the result: no search finds everything.
    FindPrivate {
        input: PathBuf,
        /// Write a copy with everything listed permanently blacked out
        #[arg(short, long)]
        redact: Option<PathBuf>,
        /// Only these: names, birth-dates, ids, passport-codes, government, cards, bank, emails, phones, addresses, dates
        #[arg(long, value_delimiter = ',')]
        only: Vec<String>,
        /// Leave these out (same names)
        #[arg(long, value_delimiter = ',')]
        skip: Vec<String>,
        /// Folder with your own OCR models
        #[arg(long)]
        models: Option<PathBuf>,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
    },
    /// Draw text on a page (Fill & Sign).
    AddText {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        text: String,
        #[arg(long, default_value_t = 12.0)]
        size: f32,
        #[arg(long, default_value = "black")]
        color: String,
    },
    /// Place a signature or other image. --rect x,y,w,h in points.
    AddImage {
        input: PathBuf,
        image: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long)]
        rect: String,
    },
    /// Add a rubber stamp such as APPROVED.
    Stamp {
        input: PathBuf,
        label: String,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long)]
        note: Option<String>,
        #[arg(long, default_value = "red")]
        color: String,
    },
    /// Add a diagonal watermark to every page.
    Watermark {
        input: PathBuf,
        text: String,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 0.25)]
        opacity: f32,
        #[arg(long, default_value = "gray")]
        color: String,
    },
    /// Add page numbers / Bates numbers ("{n}" and "{total}" placeholders).
    Number {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value = "Page {n} of {total}")]
        format: String,
        #[arg(long, value_enum, default_value_t = Pos::BottomCenter)]
        position: Pos,
        #[arg(long, default_value_t = 1)]
        start: usize,
    },
    /// Add a sticky-note comment.
    Comment {
        input: PathBuf,
        text: String,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long)]
        x: f32,
        #[arg(long)]
        y: f32,
        #[arg(long, default_value = "Amr's PDF Editor user")]
        author: String,
    },
    /// List comments.
    Comments { input: PathBuf },
    /// List form fields.
    Fields { input: PathBuf },
    /// Fill form fields: name=value (repeatable).
    Fill {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(required = true)]
        values: Vec<String>,
    },
    /// Set metadata: Key=Value (empty value removes the key).
    SetMeta {
        input: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(required = true)]
        entries: Vec<String>,
    },
    /// Export pages as images.
    Export {
        input: PathBuf,
        /// Output directory.
        #[arg(short, long)]
        output: PathBuf,
        #[arg(short, long, default_value = "all")]
        pages: String,
        #[arg(long, default_value_t = 150.0)]
        dpi: f32,
        #[arg(long)]
        jpeg: bool,
    },
    /// Create a PDF from images (one per page), or a web page (.html), text,
    /// Markdown or office file.
    Create {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
        #[arg(long, value_enum, default_value_t = Paper::Fit)]
        paper: Paper,
    },
    /// Print the text of a document.
    Text {
        input: PathBuf,
        #[arg(short, long, default_value = "all")]
        pages: String,
    },
    /// Search for text.
    Search { input: PathBuf, query: String },
    /// Compare the text of two documents (or, with --visual, their pages).
    Compare {
        a: PathBuf,
        b: PathBuf,
        /// Write images highlighting visual changes into this directory.
        #[arg(long)]
        visual: Option<PathBuf>,
    },

    // ---- Edit a PDF ----
    /// Find and replace text in the document's own text.
    EditText {
        input: PathBuf,
        find: String,
        replace: String,
        #[arg(short, long, default_value = "all")]
        pages: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Cover an area and type new text over it ("retype").
    Retype {
        input: PathBuf,
        /// x,y,w,h in points from the top-left.
        #[arg(long)]
        area: String,
        text: String,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long, default_value_t = 11.0)]
        size: f32,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Crop pages to x,y,w,h (points from the top-left).
    Crop {
        input: PathBuf,
        area: String,
        #[arg(short, long, default_value = "all")]
        pages: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Add a link: to a web address or to "page:N".
    Link {
        input: PathBuf,
        target: String,
        #[arg(long)]
        area: String,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// List links.
    Links { input: PathBuf },

    // ---- Rich media / attachments ----
    /// Attach files (any type: video, audio, spreadsheets...).
    Attach {
        input: PathBuf,
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Show a paperclip icon on this page instead of only listing it.
        #[arg(long)]
        page: Option<usize>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// List attachments.
    Attachments { input: PathBuf },
    /// Save an attachment to disk.
    Detach {
        input: PathBuf,
        name: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Remove an attachment.
    Unattach {
        input: PathBuf,
        name: String,
        #[arg(short, long)]
        output: PathBuf,
    },

    // ---- JavaScript ----
    /// Show all JavaScript in a document (never runs it).
    Scripts { input: PathBuf },
    /// Add or replace a document-level script.
    AddScript {
        input: PathBuf,
        name: String,
        /// File with the JavaScript code.
        code: PathBuf,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Remove all JavaScript.
    RemoveScripts { input: PathBuf, #[arg(short, long)] output: PathBuf },

    // ---- Prepare a form ----
    /// Add a form field.
    AddField {
        input: PathBuf,
        name: String,
        #[arg(long, value_enum)]
        kind: FieldType,
        #[arg(long)]
        area: String,
        #[arg(long, default_value_t = 1)]
        page: usize,
        /// Choices for a dropdown, comma separated.
        #[arg(long)]
        options: Option<String>,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Remove a form field.
    RemoveField { input: PathBuf, name: String, #[arg(short, long)] output: PathBuf },
    /// Burn form fields (and with --comments, comments) into the page.
    Flatten {
        input: PathBuf,
        #[arg(long)]
        comments: bool,
        #[arg(short, long)]
        output: PathBuf,
    },

    // ---- Send for comments ----
    /// Export comments to an XFDF file to send to reviewers.
    ExportComments { input: PathBuf, #[arg(short, long)] output: PathBuf },
    /// Merge comments from reviewers' XFDF files.
    ImportComments {
        input: PathBuf,
        #[arg(required = true)]
        xfdf: Vec<PathBuf>,
        #[arg(short, long)]
        output: PathBuf,
    },

    // ---- Use a certificate / e-signatures ----
    /// Create a self-signed digital ID (.p12).
    NewId {
        name: String,
        #[arg(long)]
        email: Option<String>,
        #[arg(long, default_value_t = 5)]
        years: u32,
        /// Password to protect the .p12 file.
        #[arg(long)]
        id_password: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Digitally sign with a .p12/.pfx certificate.
    Sign {
        input: PathBuf,
        #[arg(long)]
        id: PathBuf,
        #[arg(long)]
        id_password: String,
        /// Sign this existing (empty) signature field.
        #[arg(long)]
        field: Option<String>,
        /// Visible signature box x,y,w,h. Omit for an invisible signature.
        #[arg(long)]
        area: Option<String>,
        #[arg(long, default_value_t = 1)]
        page: usize,
        #[arg(long, default_value = "")]
        reason: String,
        #[arg(long, default_value = "")]
        location: String,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Check digital signatures.
    Verify { input: PathBuf },

    // ---- Scan & OCR ----
    /// Recognise text in scanned pages and make them searchable.
    Ocr {
        input: PathBuf,
        #[arg(short, long, default_value = "all")]
        pages: String,
        /// Folder with text-detection.onnx and text-recognition.onnx.
        #[arg(long)]
        models: Option<PathBuf>,
        #[arg(long, default_value_t = 300.0)]
        dpi: f32,
        /// Also process pages that already have text.
        #[arg(long)]
        force: bool,
        #[arg(short, long)]
        output: PathBuf,
    },

    // ---- PDF standards / accessibility / print ----
    /// Convert to PDF/A-2b for archiving.
    Pdfa {
        input: PathBuf,
        /// Turn pages with non-embedded fonts into images.
        #[arg(long)]
        rasterize: bool,
        #[arg(short, long)]
        output: PathBuf,
    },
    /// Check PDF/A-2b conformance.
    PdfaCheck { input: PathBuf },
    /// Accessibility report; with -o, also apply automatic fixes.
    Accessibility {
        input: PathBuf,
        #[arg(long, default_value = "en-US")]
        lang: String,
        #[arg(long, default_value = "")]
        title: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Print preflight report.
    Preflight { input: PathBuf },
    /// Set trim and bleed boxes, optionally add crop marks.
    PrintPrep {
        input: PathBuf,
        #[arg(long, default_value_t = 3.0)]
        bleed_mm: f32,
        #[arg(long)]
        marks: bool,
        #[arg(short, long)]
        output: PathBuf,
    },

    // ---- Convert ----
    /// Export to Word (.docx), HTML or Markdown, chosen by the output extension.
    Convert { input: PathBuf, #[arg(short, long)] output: PathBuf },

    // ---- Search index ----
    /// Build or update the search index of a folder of PDFs.
    Index { folder: PathBuf },
    /// Search an indexed folder.
    Find { folder: PathBuf, query: String },

    // ---- Guided actions ----
    /// Run an action on many files. Use --preset or --steps.
    Batch {
        #[arg(required = true)]
        inputs: Vec<PathBuf>,
        /// One of: share, archive, accessible, confidential, email
        #[arg(long)]
        preset: Option<String>,
        /// File with one step per line.
        #[arg(long)]
        steps: Option<PathBuf>,
        /// Output directory.
        #[arg(short, long)]
        output: PathBuf,
    },
    /// List the steps and presets available for `batch`.
    Actions,
}

#[derive(Clone, Copy, ValueEnum)]
enum FieldType {
    Text,
    Multiline,
    Checkbox,
    Dropdown,
    Signature,
}

#[derive(Clone, Copy, ValueEnum)]
enum Pos {
    TopLeft,
    TopCenter,
    TopRight,
    BottomLeft,
    BottomCenter,
    BottomRight,
}

#[derive(Clone, Copy, ValueEnum)]
enum Paper {
    Fit,
    A4,
    Letter,
}

struct Ctx {
    password: Option<String>,
}

impl Ctx {
    /// Read a PDF, transparently decrypting it if a password was given.
    fn read(&self, path: &Path) -> Result<Vec<u8>> {
        let bytes = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
        match &self.password {
            Some(pw) if security::is_encrypted(&bytes) => Ok(security::unlock(&bytes, pw)?),
            _ => Ok(bytes),
        }
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))?;
    println!("wrote {} ({})", path.display(), human(bytes.len()));
    Ok(())
}

fn human(n: usize) -> String {
    match n {
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / (1 << 20) as f64),
        n if n >= 1 << 10 => format!("{:.1} KB", n as f64 / 1024.0),
        n => format!("{n} B"),
    }
}

fn color(s: &str) -> Result<Color> {
    Color::parse(s).with_context(|| format!("unknown colour '{s}' (use a name or #rrggbb)"))
}

fn page(p: usize) -> Result<usize> {
    p.checked_sub(1).context("pages are numbered from 1")
}

fn rect(s: &str) -> Result<ViewRect> {
    ViewRect::parse(s).with_context(|| format!("expected x,y,w,h in points, got '{s}'"))
}

fn ranges(bytes: &[u8], spec: &str) -> Result<Vec<usize>> {
    Ok(pages::parse_ranges(spec, amrpdf_core::page_count(bytes)?)?)
}

fn key_values(items: &[String]) -> Result<Vec<(String, String)>> {
    items
        .iter()
        .map(|kv| {
            kv.split_once('=')
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .with_context(|| format!("expected key=value, got '{kv}'"))
        })
        .collect()
}

fn main() {
    // Parsing and some operations (OCR, rendering) need more than the
    // default 1 MB main-thread stack on Windows.
    let worker = std::thread::Builder::new().stack_size(64 << 20).spawn(|| run(Cli::parse())).expect("spawn worker thread");
    match worker.join() {
        Ok(Ok(())) => {}
        Ok(Err(e)) => {
            eprintln!("error: {e:#}");
            std::process::exit(1);
        }
        Err(_) => std::process::exit(101),
    }
}

fn run(cli: Cli) -> Result<()> {
    let ctx = Ctx { password: cli.password };
    match cli.cmd {
        Cmd::Info { input } => {
            let bytes = ctx.read(&input)?;
            let i = info::info(&bytes)?;
            println!("file:        {}", input.display());
            println!("size:        {}", human(i.file_size));
            println!("PDF version: {}", i.version);
            println!("pages:       {}", i.pages);
            println!("form fields: {}", i.form_fields);
            println!("comments:    {}", i.comments);
            for (k, v) in &i.metadata {
                println!("{k:<12} {v}");
            }
            let w = i.privacy_warnings();
            if !w.is_empty() {
                println!("\nprivacy warnings (run `amrpdf sanitize` to remove):");
                for w in w {
                    println!("  - {w}");
                }
            }
        }
        Cmd::Merge { inputs, output } => {
            let docs = inputs.iter().map(|p| ctx.read(p)).collect::<Result<Vec<_>>>()?;
            let refs: Vec<&[u8]> = docs.iter().map(Vec::as_slice).collect();
            write(&output, &pages::merge(&refs)?)?;
        }
        Cmd::Extract { input, pages: spec, output } => {
            let b = ctx.read(&input)?;
            write(&output, &pages::extract(&b, &ranges(&b, &spec)?)?)?;
        }
        Cmd::Delete { input, pages: spec, output } => {
            let b = ctx.read(&input)?;
            write(&output, &pages::delete(&b, &ranges(&b, &spec)?)?)?;
        }
        Cmd::Reorder { input, order, output } => {
            let b = ctx.read(&input)?;
            write(&output, &pages::reorder(&b, &ranges(&b, &order)?)?)?;
        }
        Cmd::Rotate { input, pages: spec, degrees, output } => {
            if degrees % 90 != 0 {
                bail!("rotation must be a multiple of 90");
            }
            let b = ctx.read(&input)?;
            write(&output, &pages::rotate(&b, &ranges(&b, &spec)?, degrees)?)?;
        }
        Cmd::Split { input, every, output } => {
            let b = ctx.read(&input)?;
            fs::create_dir_all(&output)?;
            let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("part");
            for (i, part) in pages::split_every(&b, every)?.iter().enumerate() {
                write(&output.join(format!("{stem}-{:03}.pdf", i + 1)), part)?;
            }
        }
        Cmd::Compress { input, output, quality, max_image_px, lossless } => {
            let b = ctx.read(&input)?;
            let opts = if lossless {
                optimize::CompressOptions::lossless()
            } else {
                optimize::CompressOptions { image_quality: Some(quality), max_image_px: Some(max_image_px) }
            };
            let out = optimize::compress(&b, opts)?;
            println!("{} -> {} ({:.0}% smaller)", human(b.len()), human(out.len()), 100.0 * (1.0 - out.len() as f64 / b.len() as f64));
            write(&output, &out)?;
        }
        Cmd::Protect { input, output, user_password, owner_password, no_print, no_copy, no_modify } => {
            let b = ctx.read(&input)?;
            let allow = security::Allow { print: !no_print, copy: !no_copy, modify: !no_modify, annotate: !no_modify, fill_forms: true };
            write(&output, &security::protect(&b, &user_password, owner_password.as_deref(), allow)?)?;
        }
        Cmd::Unlock { input, output } => {
            let pw = ctx.password.as_deref().context("pass the current password with --password")?;
            write(&output, &security::unlock(&fs::read(&input)?, pw)?)?;
        }
        Cmd::Sanitize { input, output } => {
            let (out, report) = privacy::sanitize(&ctx.read(&input)?, privacy::SanitizeOptions::default())?;
            println!("{report}");
            write(&output, &out)?;
        }
        Cmd::Redact { input, output, areas, dpi } => {
            let b = ctx.read(&input)?;
            let mut list = Vec::new();
            for a in &areas {
                let (p, r) = a.split_once(':').with_context(|| format!("expected PAGE:x,y,w,h, got '{a}'"))?;
                let rect = ViewRect::parse(r).with_context(|| format!("bad rectangle '{r}'"))?;
                list.push(Redaction { page: page(p.trim().parse()?)?, rect });
            }
            write(&output, &redact::redact(&b, &list, dpi)?)?;
            println!("redacted pages were rasterised: hidden text under them is permanently gone.");
        }
        Cmd::FindPrivate { input, redact: output, only, skip, models, dpi } => {
            for k in only.iter().chain(&skip) {
                if !pii::Kind::ALL.iter().any(|x| x.id() == k) {
                    let all: Vec<_> = pii::Kind::ALL.iter().map(|x| x.id()).collect();
                    bail!("unknown kind '{k}'; use one of: {}", all.join(", "));
                }
            }
            let b = ctx.read(&input)?;
            let engine = match &models {
                Some(d) => Some(ocr::Ocr::open(Some(d))?),
                None => ocr::Ocr::open(None).ok(),
            };
            let report = pii::find(&b, engine.as_ref(), &|_| {})?;
            let wanted = |k: pii::Kind| {
                let id = k.id().to_string();
                (if only.is_empty() { k.on_by_default() } else { only.contains(&id) }) && !skip.contains(&id)
            };
            let list: Vec<_> = report.findings.iter().filter(|f| wanted(f.kind)).collect();
            for f in &list {
                println!("page {}\t{}\t{}", f.page + 1, f.kind.id(), f.text);
            }
            println!("{} found. Check the pages yourself too: this can miss things.", list.len());
            if !report.unchecked.is_empty() {
                let pages: Vec<_> = report.unchecked.iter().map(|p| (p + 1).to_string()).collect();
                println!("pictures on page {} could not be read", pages.join(", "));
            }
            if let Some(output) = output {
                let marks: Vec<Redaction> = list.iter().map(|f| f.redaction()).collect();
                write(&output, &redact::redact(&b, &marks, dpi)?)?;
            }
        }
        Cmd::AddText { input, output, page: p, x, y, text, size, color: c } => {
            let o = Overlay::Text { page: page(p)?, x, y, text, size, color: color(&c)?, bold: false };
            write(&output, &overlay::apply(&ctx.read(&input)?, &[o])?)?;
        }
        Cmd::AddImage { input, image, output, page: p, rect } => {
            let rect = ViewRect::parse(&rect).context("--rect must be x,y,w,h")?;
            let o = Overlay::Image { page: page(p)?, rect, data: fs::read(&image)? };
            write(&output, &overlay::apply(&ctx.read(&input)?, &[o])?)?;
        }
        Cmd::Stamp { input, label, output, page: p, x, y, note, color: c } => {
            let o = Overlay::Stamp { page: page(p)?, x, y, label, note, color: color(&c)?, scale: 1.0 };
            write(&output, &overlay::apply(&ctx.read(&input)?, &[o])?)?;
        }
        Cmd::Watermark { input, text, output, opacity, color: c } => {
            write(&output, &overlay::watermark(&ctx.read(&input)?, &text, color(&c)?, opacity, &[])?)?;
        }
        Cmd::Number { input, output, format, position, start } => {
            let pos = match position {
                Pos::TopLeft => Position::TopLeft,
                Pos::TopCenter => Position::TopCenter,
                Pos::TopRight => Position::TopRight,
                Pos::BottomLeft => Position::BottomLeft,
                Pos::BottomCenter => Position::BottomCenter,
                Pos::BottomRight => Position::BottomRight,
            };
            write(&output, &overlay::page_numbers(&ctx.read(&input)?, &format, pos, start, 10.0)?)?;
        }
        Cmd::Comment { input, text, output, page: p, x, y, author } => {
            let c = annotate::Comment::Note { page: page(p)?, x, y, text, color: Color::YELLOW };
            write(&output, &annotate::add(&ctx.read(&input)?, &[c], &author)?)?;
        }
        Cmd::Comments { input } => {
            let list = annotate::list(&ctx.read(&input)?)?;
            if list.is_empty() {
                println!("no comments");
            }
            for c in list {
                println!("p{:<4} {:<10} {:<16} {}", c.page + 1, c.kind, c.author, c.text);
            }
        }
        Cmd::Fields { input } => {
            let bytes = ctx.read(&input)?;
            match forms::form_type(&bytes)? {
                forms::FormType::XfaOnly => eprintln!(
                    "warning: this is an Adobe-only (XFA) form. Its fields only exist inside Adobe Reader, so they can't be filled here."
                ),
                forms::FormType::Hybrid => eprintln!("note: this form also has an Adobe-only (XFA) copy; it is removed when you fill the form."),
                _ => {}
            }
            let list = forms::list(&bytes)?;
            if list.is_empty() {
                println!("no form fields");
            }
            for f in list {
                let opts = if f.options.is_empty() { String::new() } else { format!(" [{}]", f.options.join("|")) };
                let mut extra = String::new();
                if f.multiline {
                    extra += " multi-line";
                }
                if let Some(n) = f.comb {
                    extra += &format!(" {n} boxes");
                } else if let Some(n) = f.max_len {
                    extra += &format!(" max {n}");
                }
                let page = f.widgets.first().map(|w| format!("p{}", w.page + 1)).unwrap_or_default();
                println!("{:<30} {:<10} {page:<4} = {:?}{opts}{extra}", f.name, format!("{:?}", f.kind), f.value);
                if f.label != f.name {
                    println!("    {}", f.label);
                }
            }
        }
        Cmd::Fill { input, output, values } => {
            write(&output, &forms::fill(&ctx.read(&input)?, &key_values(&values)?)?)?;
        }
        Cmd::SetMeta { input, output, entries } => {
            write(&output, &info::set_metadata(&ctx.read(&input)?, &key_values(&entries)?)?)?;
        }
        Cmd::Export { input, output, pages: spec, dpi, jpeg } => {
            let b = ctx.read(&input)?;
            let list = ranges(&b, &spec)?;
            let fmt = if jpeg { ExportFormat::Jpeg { quality: 90 } } else { ExportFormat::Png };
            fs::create_dir_all(&output)?;
            let stem = input.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
            for (img, p) in convert::export_images(&b, &list, dpi, fmt)?.iter().zip(&list) {
                write(&output.join(format!("{stem}-{:03}.{}", p + 1, fmt.extension())), img)?;
            }
        }
        Cmd::Create { inputs, output, paper } => {
            let ext = inputs[0].extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if inputs.len() == 1 && ext == "txt" {
                write(&output, &convert::text_to_pdf(&fs::read_to_string(&inputs[0])?, 11.0)?)?;
            } else if inputs.len() == 1 && ext == "md" {
                write(&output, &export::markdown_to_pdf(&fs::read_to_string(&inputs[0])?)?)?;
            } else if inputs.len() == 1 && html::is_html(&inputs[0]) {
                let c = html::to_pdf(&inputs[0])?;
                write(&output, &c.pdf)?;
                if c.blocked > 0 {
                    eprintln!("{} online item(s) were left out: pages are converted without internet access", c.blocked);
                }
            } else if inputs.len() == 1 && matches!(ext.as_str(), "doc" | "docx" | "odt" | "rtf" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp") {
                write(&output, &export::office_to_pdf(&inputs[0])?)?;
            } else {
                let imgs = inputs.iter().map(fs::read).collect::<std::io::Result<Vec<_>>>()?;
                let size = match paper {
                    Paper::Fit => PageSize::Fit { dpi: 150.0 },
                    Paper::A4 => PageSize::A4,
                    Paper::Letter => PageSize::LETTER,
                };
                write(&output, &convert::images_to_pdf(&imgs, size)?)?;
            }
        }
        Cmd::Text { input, pages: spec } => {
            let b = ctx.read(&input)?;
            let list = ranges(&b, &spec)?;
            for (t, p) in text::extract(&b, &list)?.iter().zip(&list) {
                println!("--- page {} ---\n{}", p + 1, t.trim_end());
            }
        }
        Cmd::Search { input, query } => {
            let hits = text::search(&ctx.read(&input)?, &query)?;
            println!("{} match(es)", hits.len());
            for h in hits {
                println!("p{:<4} {}", h.page + 1, h.line);
            }
        }
        Cmd::Compare { a, b, visual } => {
            let (ba, bb) = (ctx.read(&a)?, ctx.read(&b)?);
            if let Some(dir) = visual {
                fs::create_dir_all(&dir)?;
                let n = amrpdf_core::page_count(&ba)?.min(amrpdf_core::page_count(&bb)?);
                for p in 0..n {
                    let d = text::visual_compare(&ba, p, &bb, p, 100.0)?;
                    let img = image::RgbaImage::from_raw(d.image.width, d.image.height, d.image.pixels).context("image")?;
                    let path = dir.join(format!("diff-{:03}.png", p + 1));
                    img.save(&path)?;
                    println!("page {}: {:.2}% changed -> {}", p + 1, d.changed * 100.0, path.display());
                }
            }
            let c = text::compare(&ba, &bb)?;
            if c.identical() {
                println!("text is identical ({} pages)", c.pages_a);
            } else {
                println!("pages: {} vs {}  |  +{} / -{} lines\n", c.pages_a, c.pages_b, c.inserted_lines, c.deleted_lines);
                print!("{}", c.diff);
            }
        }

        Cmd::EditText { input, find, replace, pages: spec, output } => {
            let b = ctx.read(&input)?;
            let list = ranges(&b, &spec)?;
            let (out, n) = edit::replace_text(&b, &find, &replace, &list)?;
            if n == 0 {
                bail!("'{find}' not found as editable text (it may be split across text runs or be part of an image; try `retype`)");
            }
            println!("replaced {n} occurrence(s)");
            write(&output, &out)?;
        }
        Cmd::Retype { input, area, text: t, page: p, size, output } => {
            let r = rect(&area)?;
            write(&output, &edit::retype(&ctx.read(&input)?, page(p)?, r, &t, size, Color::BLACK, Color::WHITE)?)?;
        }
        Cmd::Crop { input, area, pages: spec, output } => {
            let b = ctx.read(&input)?;
            let list = ranges(&b, &spec)?;
            write(&output, &edit::crop(&b, &list, rect(&area)?)?)?;
        }
        Cmd::Link { input, target, area, page: p, output } => {
            let t = match target.strip_prefix("page:") {
                Some(n) => LinkTarget::Page(page(n.parse().context("page:N")?)?),
                None => LinkTarget::Url(target),
            };
            write(&output, &edit::add_link(&ctx.read(&input)?, page(p)?, rect(&area)?, t)?)?;
        }
        Cmd::Links { input } => {
            for l in edit::list_links(&ctx.read(&input)?)? {
                let t = match l.target {
                    LinkTarget::Url(u) => u,
                    LinkTarget::Page(p) => format!("page {}", p + 1),
                };
                println!("p{:<4} {:>6.0},{:<6.0} -> {t}", l.page + 1, l.rect.x, l.rect.y);
            }
        }
        Cmd::Attach { input, files, page: p, output } => {
            let mut b = ctx.read(&input)?;
            for (i, f) in files.iter().enumerate() {
                let data = fs::read(f).with_context(|| format!("reading {}", f.display()))?;
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                b = match p {
                    Some(p) => attachments::attach_to_page(&b, page(p)?, 20.0, 20.0 + 28.0 * i as f32, &name, &data)?,
                    None => attachments::attach(&b, &name, &data, "")?,
                };
            }
            write(&output, &b)?;
        }
        Cmd::Attachments { input } => {
            let list = attachments::list(&ctx.read(&input)?)?;
            if list.is_empty() {
                println!("no attachments");
            }
            for a in list {
                let at = a.page.map(|p| format!("page {}", p + 1)).unwrap_or_else(|| "document".into());
                println!("{:<40} {:>10}  {at}  {}", a.name, human(a.size), a.description);
            }
        }
        Cmd::Detach { input, name, output } => write(&output, &attachments::extract(&ctx.read(&input)?, &name)?)?,
        Cmd::Unattach { input, name, output } => write(&output, &attachments::remove(&ctx.read(&input)?, &name)?)?,
        Cmd::Scripts { input } => {
            let list = javascript::list(&ctx.read(&input)?)?;
            if list.is_empty() {
                println!("no JavaScript");
            }
            for s in list {
                println!("== {} ==\n{}\n", s.location, s.code.trim());
            }
        }
        Cmd::AddScript { input, name, code, output } => {
            write(&output, &javascript::set_document_script(&ctx.read(&input)?, &name, &fs::read_to_string(code)?)?)?;
        }
        Cmd::RemoveScripts { input, output } => write(&output, &javascript::remove_all(&ctx.read(&input)?)?)?,
        Cmd::AddField { input, name, kind, area, page: p, options, output } => {
            let k = match kind {
                FieldType::Text => NewField::Text { multiline: false },
                FieldType::Multiline => NewField::Text { multiline: true },
                FieldType::Checkbox => NewField::Checkbox,
                FieldType::Signature => NewField::Signature,
                FieldType::Dropdown => NewField::Dropdown(
                    options.context("--options a,b,c is required for a dropdown")?.split(',').map(|o| o.trim().to_string()).collect(),
                ),
            };
            write(&output, &forms::add_field(&ctx.read(&input)?, page(p)?, rect(&area)?, &name, k)?)?;
        }
        Cmd::RemoveField { input, name, output } => write(&output, &forms::remove_field(&ctx.read(&input)?, &name)?)?,
        Cmd::Flatten { input, comments, output } => write(&output, &forms::flatten(&ctx.read(&input)?, comments)?)?,
        Cmd::ExportComments { input, output } => {
            let x = xfdf::export(&ctx.read(&input)?)?;
            write(&output, x.as_bytes())?;
        }
        Cmd::ImportComments { input, xfdf: files, output } => {
            let mut b = ctx.read(&input)?;
            for f in files {
                let (nb, n) = xfdf::import(&b, &fs::read_to_string(&f)?)?;
                println!("{}: {n} comment(s) added", f.display());
                b = nb;
            }
            write(&output, &b)?;
        }
        Cmd::NewId { name, email, years, id_password, output } => {
            let s = Signer::self_signed(&name, email.as_deref(), years)?;
            write(&output, &s.to_pkcs12(&id_password)?)?;
            println!("keep this file and its password safe: anyone with both can sign as '{name}'");
        }
        Cmd::Sign { input, id, id_password, field, area, page: p, reason, location, output } => {
            let signer = Signer::from_pkcs12(&fs::read(&id)?, &id_password)?;
            let opts = SignOptions {
                reason,
                location,
                page: page(p)?,
                rect: area.as_deref().map(rect).transpose()?,
                field,
                ..Default::default()
            };
            write(&output, &sign::sign(&ctx.read(&input)?, &signer, &opts)?)?;
            println!("signed as {}", signer.name);
        }
        Cmd::Verify { input } => {
            let b = ctx.read(&input)?;
            let list = sign::verify(&b)?;
            let empty = sign::unsigned_fields(&b)?;
            if list.is_empty() {
                println!("no digital signatures");
            }
            for s in &list {
                let status = if s.valid { "VALID" } else { "INVALID" };
                println!("{status:<8} {} ({}) field '{}' {}", s.signer, s.signed_at, s.field, s.reason);
                if let Some(p) = &s.problem {
                    println!("         problem: {p}");
                }
                if s.modified_after {
                    println!("         the document was changed or signed again after this signature");
                }
                if s.self_signed {
                    println!("         self-signed: the identity is not confirmed by a certificate authority");
                }
            }
            for (f, p) in empty {
                println!("UNSIGNED field '{f}' on page {}", p + 1);
            }
        }
        Cmd::Ocr { input, pages: spec, models, dpi, force, output } => {
            eprintln!("OCR models: {}", ocr::model_source(models.as_deref()));
            let engine = ocr::Ocr::open(models.as_deref())?;
            let b = ctx.read(&input)?;
            let list = ranges(&b, &spec)?;
            let (out, words) = ocr::ocr_pdf(&b, &engine, &list, dpi, force)?;
            println!("recognised {words} word(s)");
            write(&output, &out)?;
        }
        Cmd::Pdfa { input, rasterize, output } => {
            let (out, issues) = pdfa::convert(&ctx.read(&input)?, pdfa::PdfaOptions { rasterize_unembedded: rasterize })?;
            write(&output, &out)?;
            if issues.is_empty() {
                println!("PDF/A-2b: no remaining issues found");
            } else {
                println!("remaining issues (try --rasterize):");
                for i in issues {
                    println!("  {i}");
                }
            }
        }
        Cmd::PdfaCheck { input } => {
            let issues = pdfa::check(&ctx.read(&input)?)?;
            if issues.is_empty() {
                println!("no PDF/A-2b issues found");
            }
            for i in issues {
                println!("{i}");
            }
        }
        Cmd::Accessibility { input, lang, title, output } => {
            let mut b = ctx.read(&input)?;
            if let Some(out) = &output {
                b = accessibility::fix(&b, &lang, &title)?;
                write(out, &b)?;
            }
            for c in accessibility::check(&b)? {
                let mark = if c.passed { "PASS" } else if c.fixable { "FIX " } else { "FAIL" };
                println!("{mark}  {:<30} {}", c.name, c.detail);
            }
        }
        Cmd::Preflight { input } => {
            let r = preflight::preflight(&ctx.read(&input)?)?;
            for p in &r.pages {
                println!(
                    "page {:<4} {:.0} x {:.0} mm  trim:{} bleed:{}  images:{}",
                    p.page + 1,
                    p.width_mm,
                    p.height_mm,
                    if p.has_trim_box { "yes" } else { "no" },
                    if p.has_bleed_box { "yes" } else { "no" },
                    p.images.iter().map(|(w, h, ppi)| format!("{w}x{h}@{ppi:.0}ppi")).collect::<Vec<_>>().join(" ")
                );
            }
            println!("fonts: {}", r.fonts.iter().map(|(f, e)| format!("{f}{}", if *e { "" } else { " (NOT embedded)" })).collect::<Vec<_>>().join(", "));
            println!("colour spaces: {}", r.color_spaces.iter().cloned().collect::<Vec<_>>().join(", "));
            if !r.spot_colors.is_empty() {
                println!("spot colours: {}", r.spot_colors.iter().cloned().collect::<Vec<_>>().join(", "));
            }
            println!("transparency: {}", if r.transparency { "yes" } else { "no" });
            for w in &r.warnings {
                println!("warning: {w}");
            }
        }
        Cmd::PrintPrep { input, bleed_mm, marks, output } => {
            let mut b = preflight::set_boxes(&ctx.read(&input)?, &[], None, bleed_mm)?;
            if marks {
                b = preflight::add_crop_marks(&b, bleed_mm)?;
            }
            write(&output, &b)?;
        }
        Cmd::Convert { input, output } => {
            let b = ctx.read(&input)?;
            let ext = output.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            let title = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            match ext.as_str() {
                "docx" => write(&output, &export::to_docx(&b)?)?,
                "html" | "htm" => write(&output, export::to_html(&b, &title, true)?.as_bytes())?,
                "md" => write(&output, export::to_markdown(&b)?.as_bytes())?,
                "txt" => write(&output, text::extract(&b, &[])?.join("\n\x0c").as_bytes())?,
                _ => bail!("unsupported output type '.{ext}': use .docx, .html, .md or .txt (images: `amrpdf export`)"),
            }
        }
        Cmd::Index { folder } => {
            let mut idx = index::Index::open(&folder);
            let s = idx.update()?;
            println!("{} PDF(s), {} (re)indexed, {} skipped (encrypted or damaged)", s.files, s.updated, s.skipped);
        }
        Cmd::Find { folder, query } => {
            let idx = index::Index::open(&folder);
            if idx.is_empty() {
                bail!("no index in {}: run `amrpdf index {}` first", folder.display(), folder.display());
            }
            let hits = idx.search(&query);
            println!("{} match(es)", hits.len());
            for h in hits {
                println!("{} p{}: {}", h.file.display(), h.page + 1, h.snippet);
            }
        }
        Cmd::Batch { inputs, preset, steps, output } => {
            let text = match (preset, steps) {
                (Some(p), None) => batch::preset(&p).map(|p| p.steps.to_string()).with_context(|| format!("unknown preset '{p}' (see `amrpdf actions`)"))?,
                (None, Some(f)) => fs::read_to_string(f)?,
                _ => bail!("give either --preset or --steps"),
            };
            let steps = batch::parse(&text)?;
            for s in &steps {
                println!("step: {}", s.describe());
            }
            fs::create_dir_all(&output)?;
            let mut failed = 0;
            for f in &inputs {
                let name = f.file_name().context("file name")?;
                match ctx.read(f).and_then(|b| Ok(batch::run(&b, &steps)?)) {
                    Ok(out) => write(&output.join(name), &out)?,
                    Err(e) => {
                        failed += 1;
                        eprintln!("{}: {e:#}", f.display());
                    }
                }
            }
            if failed > 0 {
                bail!("{failed} file(s) failed");
            }
        }
        Cmd::Actions => {
            println!("steps: sanitize | flatten | remove-comments | compress [quality|lossless] | watermark TEXT |");
            println!("       number [FORMAT] | rotate DEG | title TEXT | accessibility [LANG] | pdfa | protect PASSWORD\n");
            for p in batch::presets() {
                println!("--preset {}  ({}):\n  {}\n", p.id, p.name, p.steps.replace('\n', "\n  "));
            }
        }
    }
    Ok(())
}
