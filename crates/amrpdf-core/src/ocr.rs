//! "Scan & OCR": recognise text in scanned pages with `ocrs`, a pure-Rust OCR
//! engine, and add it as an invisible, selectable and searchable text layer.
//! The page image stays exactly as it was.
//!
//! The ocrs models (about 12 MB, CC BY-SA 4.0, see `models/LICENSE.md`) are
//! built into Amr's PDF Editor by default (`bundled-models` feature), so OCR works
//! offline with no setup. To use other models, put `text-detection.onnx` and
//! `text-recognition.onnx` in [`default_model_dir`] or pass a directory.
//! Amr's PDF Editor never downloads anything on its own.

use crate::geometry::PageFrame;
use crate::render::Renderer;
use crate::util::{add_resource, append_content, approx_text_width, fmt_matrix, page_ids, pdf_string, standard_font};
use crate::{load, save, Error, Result};
use ocrs::{ImageSource, OcrEngineParams, TextItem};
use std::path::{Path, PathBuf};

/// The two model files and where the `ocrs` project publishes them.
pub const MODEL_URLS: [(&str, &str); 2] = [
    ("text-detection.onnx", "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.onnx"),
    ("text-recognition.onnx", "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.onnx"),
];

/// `%APPDATA%\amrpdf\models` on Windows, `~/.local/share/amrpdf/models` or
/// `$XDG_DATA_HOME/amrpdf/models` elsewhere. A `models` folder next to the
/// program wins, so the portable version keeps everything in one place.
pub fn default_model_dir() -> PathBuf {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("models")));
    if let Some(dir) = beside.filter(|d| d.is_dir()) {
        return dir;
    }
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("amrpdf").join("models")
}

/// Are both model files present in `dir`?
pub fn models_present(dir: &Path) -> bool {
    MODEL_URLS.iter().all(|(f, _)| dir.join(f).is_file())
}

/// A word found in an image (pixel coordinates).
#[derive(Debug, Clone)]
pub struct Word {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

pub struct Ocr {
    engine: ocrs::OcrEngine,
}

#[cfg(feature = "bundled-models")]
const BUNDLED: Option<(&[u8], &[u8])> = Some((include_bytes!("../models/text-detection.onnx"), include_bytes!("../models/text-recognition.onnx")));
#[cfg(not(feature = "bundled-models"))]
const BUNDLED: Option<(&[u8], &[u8])> = None;

/// Were models built into this copy of Amr's PDF Editor?
pub fn has_bundled_models() -> bool {
    BUNDLED.is_some()
}

/// Which models [`Ocr::open`] will use.
pub fn model_source(custom: Option<&Path>) -> String {
    match custom {
        Some(d) => d.display().to_string(),
        None if models_present(&default_model_dir()) => default_model_dir().display().to_string(),
        None if has_bundled_models() => "built-in ocrs models".into(),
        None => "none installed".into(),
    }
}

impl Ocr {
    /// Open the OCR engine: models in `custom` if given; otherwise your own
    /// models in [`default_model_dir`] if present; otherwise the built-in ones.
    pub fn open(custom: Option<&Path>) -> Result<Ocr> {
        if let Some(d) = custom {
            return Ocr::load(d);
        }
        let dir = default_model_dir();
        if models_present(&dir) || !has_bundled_models() {
            return Ocr::load(&dir);
        }
        Ocr::bundled()
    }

    /// The models built into Amr's PDF Editor.
    pub fn bundled() -> Result<Ocr> {
        let (det, rec) = BUNDLED.ok_or_else(|| Error::Other("this build of Amr's PDF Editor has no built-in OCR models".into()))?;
        let load = |b: &'static [u8]| rten::Model::load_static_slice(b).map_err(|e| Error::Other(format!("could not load built-in OCR model: {e}")));
        Ocr::with_models(load(det)?, load(rec)?)
    }

    fn with_models(detection: rten::Model, recognition: rten::Model) -> Result<Ocr> {
        let engine = ocrs::OcrEngine::new(OcrEngineParams { detection_model: Some(detection), recognition_model: Some(recognition), ..Default::default() })
            .map_err(|e| Error::Other(e.to_string()))?;
        Ok(Ocr { engine })
    }

    /// Load the models from a directory containing the files in [`MODEL_URLS`].
    pub fn load(dir: &Path) -> Result<Ocr> {
        if !models_present(dir) {
            return Err(Error::Other(format!(
                "OCR models not found in {}. Download {} and {} into that folder.",
                dir.display(),
                MODEL_URLS[0].1,
                MODEL_URLS[1].1
            )));
        }
        let load = |f: &str| rten::Model::load_file(dir.join(f)).map_err(|e| Error::Other(format!("could not load OCR model {f}: {e}")));
        Ocr::with_models(load(MODEL_URLS[0].0)?, load(MODEL_URLS[1].0)?)
    }

    /// Recognise words in an RGB image.
    pub fn words(&self, rgb: &image::RgbImage) -> Result<Vec<Word>> {
        let err = |e: ocrs::OcrError| Error::Other(format!("OCR failed: {e}"));
        let src = ImageSource::from_bytes(rgb.as_raw(), rgb.dimensions()).map_err(|e| Error::Other(e.to_string()))?;
        let input = self.engine.prepare_input(src).map_err(err)?;
        let rects = self.engine.detect_words(&input).map_err(err)?;
        let lines = self.engine.find_text_lines(&input, &rects);
        let texts = self.engine.recognize_text(&input, &lines).map_err(err)?;
        let mut out = Vec::new();
        for line in texts.iter().flatten() {
            for word in line.words() {
                let text = word.to_string();
                if text.trim().is_empty() {
                    continue;
                }
                let r = word.bounding_rect();
                out.push(Word { text, x: r.left() as f32, y: r.top() as f32, w: r.width() as f32, h: r.height() as f32 });
            }
        }
        Ok(out)
    }

    /// Plain text of an image, one line per detected line.
    pub fn text(&self, rgb: &image::RgbImage) -> Result<String> {
        Ok(lines(&self.words(rgb)?).into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n"))
    }
}

/// Group words into lines (top to bottom, words left to right). Each result
/// spans its whole line and holds the words separated by spaces.
pub fn lines(words: &[Word]) -> Vec<Word> {
    let mut groups: Vec<(f32, Vec<&Word>)> = Vec::new();
    for w in words {
        let mid = w.y + w.h / 2.0;
        match groups.iter_mut().find(|(y, l)| (y - mid).abs() < w.h.max(l[0].h) * 0.5) {
            Some((_, l)) => l.push(w),
            None => groups.push((mid, vec![w])),
        }
    }
    groups.sort_by(|a, b| a.0.total_cmp(&b.0));
    groups
        .into_iter()
        .map(|(_, mut l)| {
            l.sort_by(|a, b| a.x.total_cmp(&b.x));
            let x = l[0].x;
            let y = l.iter().map(|w| w.y).fold(f32::MAX, f32::min);
            let right = l.iter().map(|w| w.x + w.w).fold(f32::MIN, f32::max);
            let bottom = l.iter().map(|w| w.y + w.h).fold(f32::MIN, f32::max);
            Word { text: l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "), x, y, w: right - x, h: bottom - y }
        })
        .collect()
}

/// Make a scanned PDF searchable. Pages that already contain text are left
/// alone unless `force` is set. Returns the new file and the number of words
/// recognised.
pub fn ocr_pdf(bytes: &[u8], ocr: &Ocr, pages: &[usize], dpi: f32, force: bool) -> Result<(Vec<u8>, usize)> {
    let renderer = Renderer::new(bytes.to_vec())?;
    let mut doc = load(bytes)?;
    let ids = page_ids(&doc);
    let targets: Vec<usize> = if pages.is_empty() { (0..ids.len()).collect() } else { pages.to_vec() };
    let existing = crate::text::extract(bytes, &targets)?;
    let scale = (dpi / 72.0).clamp(1.0, 6.0);
    let mut total = 0;
    for (p, existing_text) in targets.iter().zip(existing) {
        if !force && existing_text.trim().chars().filter(|c| c.is_alphanumeric()).count() > 20 {
            continue;
        }
        let id = *ids.get(*p).ok_or(Error::PageOutOfRange(p + 1, ids.len()))?;
        let img = renderer.render(*p, scale)?;
        let rgb = image::DynamicImage::ImageRgba8(img.to_image()).to_rgb8();
        let words = ocr.words(&rgb)?;
        if words.is_empty() {
            continue;
        }
        total += words.len();
        let frame = PageFrame::of(&doc, id);
        let font = add_resource(&mut doc, id, b"Font", "FoOcr", standard_font("Helvetica"))?;
        let mut ops = String::from("q\n");
        for w in &lines(&words) {
            let (x, y, wd, h) = (w.x / scale, w.y / scale, w.w / scale, w.h / scale);
            let size = (h * 0.9).max(1.0);
            let natural = approx_text_width(&w.text, size).max(0.1);
            let tz = (100.0 * wd / natural).clamp(10.0, 1000.0);
            ops.push_str(&format!(
                "q {} BT 3 Tr /{font} {size} Tf {tz} Tz 0 {} Td {} Tj ET Q\n",
                fmt_matrix(frame.local_matrix(x, y + h)),
                h * 0.15,
                pdf_string(&w.text)
            ));
        }
        ops.push_str("Q\n");
        append_content(&mut doc, id, ops.as_bytes())?;
    }
    Ok((save(&mut doc)?, total))
}
