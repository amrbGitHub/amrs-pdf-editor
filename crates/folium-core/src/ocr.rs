//! "Scan & OCR": recognise text in scanned pages with `ocrs`, a pure-Rust OCR
//! engine, and add it as an invisible, selectable and searchable text layer.
//! The page image stays exactly as it was.
//!
//! The neural-network models (about 12 MB) are not bundled. They are loaded
//! from [`default_model_dir`] or a directory you choose. Folium never
//! downloads anything on its own: see [`MODEL_URLS`] for where to get them.

use crate::geometry::PageFrame;
use crate::render::Renderer;
use crate::util::{add_resource, append_content, approx_text_width, fmt_matrix, page_ids, pdf_string, standard_font};
use crate::{load, save, Error, Result};
use ocrs::{ImageSource, OcrEngineParams, TextItem};
use std::path::{Path, PathBuf};

/// The two model files and where the `ocrs` project publishes them.
pub const MODEL_URLS: [(&str, &str); 2] = [
    ("text-detection.rten", "https://ocrs-models.s3-accelerate.amazonaws.com/text-detection.rten"),
    ("text-recognition.rten", "https://ocrs-models.s3-accelerate.amazonaws.com/text-recognition.rten"),
];

/// `%APPDATA%\folium\models` on Windows, `~/.local/share/folium/models` or
/// `$XDG_DATA_HOME/folium/models` elsewhere.
pub fn default_model_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local").join("share")))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("folium").join("models")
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

impl Ocr {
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
        let engine = ocrs::OcrEngine::new(OcrEngineParams {
            detection_model: Some(load(MODEL_URLS[0].0)?),
            recognition_model: Some(load(MODEL_URLS[1].0)?),
            ..Default::default()
        })
        .map_err(|e| Error::Other(e.to_string()))?;
        Ok(Ocr { engine })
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
        let words = self.words(rgb)?;
        let mut lines: Vec<(f32, Vec<&Word>)> = Vec::new();
        for w in &words {
            match lines.iter_mut().find(|(y, _)| (y - (w.y + w.h / 2.0)).abs() < w.h * 0.6) {
                Some((_, l)) => l.push(w),
                None => lines.push((w.y + w.h / 2.0, vec![w])),
            }
        }
        lines.sort_by(|a, b| a.0.total_cmp(&b.0));
        Ok(lines
            .into_iter()
            .map(|(_, mut l)| {
                l.sort_by(|a, b| a.x.total_cmp(&b.x));
                l.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" ")
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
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
        for w in &words {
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
