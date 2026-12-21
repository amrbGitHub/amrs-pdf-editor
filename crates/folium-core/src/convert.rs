//! "Create a PDF" / "Convert to PDF" from images, and "Export a PDF" to
//! images.

use crate::render::Renderer;
use crate::util::{new_document, push_page};
use crate::{save, Result};
use image::codecs::jpeg::JpegEncoder;
use image::ImageFormat;
use lopdf::{dictionary, Dictionary, Object, Stream};

/// Page size for image -> PDF conversion.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PageSize {
    /// Page exactly matches the image at the given DPI.
    Fit { dpi: f32 },
    /// Fixed size in points with a margin; image is scaled to fit.
    Fixed { width: f32, height: f32, margin: f32 },
}

impl PageSize {
    pub const A4: PageSize = PageSize::Fixed { width: 595.28, height: 841.89, margin: 36.0 };
    pub const LETTER: PageSize = PageSize::Fixed { width: 612.0, height: 792.0, margin: 36.0 };
}

/// Build a PDF with one page per image (PNG, JPEG...). JPEGs are embedded
/// without re-encoding, so scans keep their exact quality.
pub fn images_to_pdf(images: &[Vec<u8>], size: PageSize) -> Result<Vec<u8>> {
    let (mut doc, pages_id) = new_document();
    for data in images {
        let img = image::load_from_memory(data)?;
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let xobj = crate::overlay::image_xobject(&mut doc, data)?;
        let (pw, ph, dw, dh, dx, dy) = match size {
            PageSize::Fit { dpi } => {
                let s = 72.0 / dpi.max(1.0);
                (iw * s, ih * s, iw * s, ih * s, 0.0, 0.0)
            }
            PageSize::Fixed { width, height, margin } => {
                // Auto-rotate the page to match the image orientation.
                let (width, height) = if (iw > ih) != (width > height) { (height, width) } else { (width, height) };
                let (aw, ah) = (width - 2.0 * margin, height - 2.0 * margin);
                let s = (aw / iw).min(ah / ih);
                let (dw, dh) = (iw * s, ih * s);
                (width, height, dw, dh, (width - dw) / 2.0, (height - dh) / 2.0)
            }
        };
        let content = doc.add_object(Stream::new(Dictionary::new(), format!("q {dw} 0 0 {dh} {dx} {dy} cm /Im0 Do Q").into_bytes()));
        push_page(
            &mut doc,
            pages_id,
            dictionary! {
                "MediaBox" => vec![0.into(), 0.into(), Object::Real(pw.into()), Object::Real(ph.into())],
                "Resources" => dictionary! { "XObject" => dictionary! { "Im0" => xobj } },
                "Contents" => content,
            },
        )?;
    }
    save(&mut doc)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExportFormat {
    Png,
    Jpeg { quality: u8 },
}

impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            ExportFormat::Png => "png",
            ExportFormat::Jpeg { .. } => "jpg",
        }
    }
}

/// Render pages to encoded images at `dpi`.
pub fn export_images(bytes: &[u8], pages: &[usize], dpi: f32, format: ExportFormat) -> Result<Vec<Vec<u8>>> {
    let r = Renderer::new(bytes.to_vec())?;
    let mut out = Vec::new();
    for &p in pages {
        let img = r.render(p, dpi / 72.0)?.to_image();
        let mut buf = Vec::new();
        match format {
            ExportFormat::Png => img.write_to(&mut std::io::Cursor::new(&mut buf), ImageFormat::Png)?,
            ExportFormat::Jpeg { quality } => {
                let rgb = image::DynamicImage::ImageRgba8(img).to_rgb8();
                JpegEncoder::new_with_quality(&mut buf, quality.clamp(1, 100)).encode_image(&rgb)?
            }
        }
        out.push(buf);
    }
    Ok(out)
}

/// Turn plain text into a simple paginated PDF.
pub fn text_to_pdf(text: &str, size: f32) -> Result<Vec<u8>> {
    let (mut doc, pages_id) = new_document();
    let (w, h, m) = (612.0f32, 792.0f32, 54.0f32);
    let lines = crate::annotate::wrap(text, w - 2.0 * m, size);
    let per_page = (((h - 2.0 * m) / (size * 1.25)).floor() as usize).max(1);
    let chunks: Vec<&[String]> = if lines.is_empty() { vec![&[][..]] } else { lines.chunks(per_page).collect() };
    for chunk in chunks {
        let mut ops = format!("BT /F1 {size} Tf {} TL {m} {} Td ", size * 1.25, h - m - size);
        for l in chunk {
            ops.push_str(&format!("{} Tj T* ", crate::util::pdf_string(l)));
        }
        ops.push_str("ET");
        let mut s = Stream::new(Dictionary::new(), ops.into_bytes());
        let _ = s.compress();
        let content = doc.add_object(s);
        push_page(
            &mut doc,
            pages_id,
            dictionary! {
                "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()],
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => crate::util::standard_font("Helvetica") } },
                "Contents" => content,
            },
        )?;
    }
    save(&mut doc)
}
