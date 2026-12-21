//! `folium` — every Folium feature from the command line. Nothing leaves
//! your machine.

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use folium_core::annotate;
use folium_core::convert::{self, ExportFormat, PageSize};
use folium_core::overlay::{self, Overlay, Position};
use folium_core::pages;
use folium_core::redact::{self, Redaction};
use folium_core::{forms, info, optimize, privacy, security, text, Color, ViewRect};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Parser)]
#[command(name = "folium", version, about = "Private, offline PDF toolkit", long_about = None)]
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
        #[arg(long, default_value = "Folium user")]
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
    /// Create a PDF from images (one per page) or a .txt file.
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
    /// Compare the text of two documents.
    Compare { a: PathBuf, b: PathBuf },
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

fn ranges(bytes: &[u8], spec: &str) -> Result<Vec<usize>> {
    Ok(pages::parse_ranges(spec, folium_core::page_count(bytes)?)?)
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
    if let Err(e) = run(Cli::parse()) {
        eprintln!("error: {e:#}");
        std::process::exit(1);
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
                println!("\nprivacy warnings (run `folium sanitize` to remove):");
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
            let list = forms::list(&ctx.read(&input)?)?;
            if list.is_empty() {
                println!("no form fields");
            }
            for f in list {
                let opts = if f.options.is_empty() { String::new() } else { format!(" [{}]", f.options.join("|")) };
                println!("{:<30} {:<10} = {:?}{opts}", f.name, format!("{:?}", f.kind), f.value);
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
            if inputs.len() == 1 && inputs[0].extension().is_some_and(|e| e.eq_ignore_ascii_case("txt")) {
                write(&output, &convert::text_to_pdf(&fs::read_to_string(&inputs[0])?, 11.0)?)?;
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
        Cmd::Compare { a, b } => {
            let c = text::compare(&ctx.read(&a)?, &ctx.read(&b)?)?;
            if c.identical() {
                println!("text is identical ({} pages)", c.pages_a);
            } else {
                println!("pages: {} vs {}  |  +{} / -{} lines\n", c.pages_a, c.pages_b, c.inserted_lines, c.deleted_lines);
                print!("{}", c.diff);
            }
        }
    }
    Ok(())
}
