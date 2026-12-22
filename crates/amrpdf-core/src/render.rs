//! Page rasterisation using `hayro`, a pure-Rust PDF renderer (no C/C++
//! dependencies, `#![forbid(unsafe_code)]`).

use crate::{Error, Result};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};

/// A rendered page: tightly packed, non-premultiplied RGBA8.
#[derive(Clone)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn to_image(&self) -> image::RgbaImage {
        image::RgbaImage::from_raw(self.width, self.height, self.pixels.clone())
            .expect("buffer size matches dimensions")
    }
}

/// A parsed document ready for rendering.
pub struct Renderer {
    pub(crate) pdf: Pdf,
}

impl Renderer {
    pub fn new(bytes: Vec<u8>) -> Result<Self> {
        Self::with_password(bytes, "")
    }

    pub fn with_password(bytes: Vec<u8>, password: &str) -> Result<Self> {
        let pdf = Pdf::new_with_password(bytes, password).map_err(|e| match e {
            hayro::hayro_syntax::LoadPdfError::Decryption(_) => {
                if password.is_empty() { Error::PasswordRequired } else { Error::WrongPassword }
            }
            other => Error::Render(format!("{other:?}")),
        })?;
        Ok(Renderer { pdf })
    }

    pub fn page_count(&self) -> usize {
        self.pdf.pages().len()
    }

    /// Displayed page size in points (rotation and crop box applied).
    pub fn page_size(&self, index: usize) -> Option<(f32, f32)> {
        self.pdf.pages().get(index).map(|p| p.render_dimensions())
    }

    /// Render a page at `scale` pixels per point (1.0 = 72 DPI).
    pub fn render(&self, index: usize, scale: f32) -> Result<RgbaImage> {
        let pages = self.pdf.pages();
        let page = pages.get(index).ok_or(Error::PageOutOfRange(index + 1, pages.len()))?;
        let (w, h) = page.render_dimensions();
        // Pixmap dimensions are u16; keep well inside that.
        let max_scale = 16000.0 / w.max(h).max(1.0);
        let scale = scale.clamp(0.05, max_scale);
        let cache = RenderCache::new();
        let pixmap = render(
            page,
            &cache,
            &InterpreterSettings::default(),
            &RenderSettings::default(),
            &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
        );
        // The background is opaque white, so premultiplied == straight alpha.
        Ok(RgbaImage {
            width: pixmap.width() as u32,
            height: pixmap.height() as u32,
            pixels: pixmap.data_as_u8_slice().to_vec(),
        })
    }
}
