//! "Compress a PDF": remove unused objects, Flate-compress streams, pack
//! objects into object streams and optionally re-encode large images.

use crate::{load, save, Result};
use image::codecs::jpeg::JpegEncoder;
use image::{DynamicImage, GenericImageView};
use lopdf::{Object, Stream};

#[derive(Debug, Clone, Copy)]
pub struct CompressOptions {
    /// Re-encode raster images as JPEG at this quality (1-100). `None`
    /// leaves images untouched (lossless optimisation only).
    pub image_quality: Option<u8>,
    /// Downscale images whose longest side exceeds this many pixels.
    pub max_image_px: Option<u32>,
}

impl Default for CompressOptions {
    fn default() -> Self {
        CompressOptions { image_quality: Some(75), max_image_px: Some(2000) }
    }
}

impl CompressOptions {
    pub fn lossless() -> Self {
        CompressOptions { image_quality: None, max_image_px: None }
    }
}

/// Optimise a document. Returns the new bytes.
pub fn compress(bytes: &[u8], opts: CompressOptions) -> Result<Vec<u8>> {
    let mut doc = load(bytes)?;
    doc.prune_objects();
    doc.delete_zero_length_streams();
    if let Some(q) = opts.image_quality {
        for obj in doc.objects.values_mut() {
            if let Object::Stream(s) = obj {
                if let Some(new) = recompress_image(s, q.clamp(1, 100), opts.max_image_px) {
                    *s = new;
                }
            }
        }
    }
    doc.compress();
    doc.renumber_objects();
    let out = save(&mut doc)?;
    // Never make a file bigger.
    Ok(if out.len() < bytes.len() { out } else { bytes.to_vec() })
}

fn name<'a>(s: &'a Stream, key: &[u8]) -> Option<&'a [u8]> {
    s.dict.get(key).ok().and_then(|o| o.as_name().ok())
}

/// Re-encode an image XObject as a (possibly downscaled) JPEG if that is
/// smaller. Only plain 8-bit RGB/Gray images without masks are touched.
fn recompress_image(s: &Stream, quality: u8, max_px: Option<u32>) -> Option<Stream> {
    if name(s, b"Subtype") != Some(b"Image") {
        return None;
    }
    if s.dict.has(b"SMask") || s.dict.has(b"Mask") || s.dict.has(b"Decode") {
        return None;
    }
    if s.dict.get(b"BitsPerComponent").and_then(Object::as_i64).ok()? != 8 {
        return None;
    }
    let cs = name(s, b"ColorSpace")?;
    let gray = match cs {
        b"DeviceRGB" => false,
        b"DeviceGray" => true,
        _ => return None,
    };
    let w = s.dict.get(b"Width").and_then(Object::as_i64).ok()? as u32;
    let h = s.dict.get(b"Height").and_then(Object::as_i64).ok()? as u32;
    let filters = s.filters().ok().unwrap_or_default();
    let img: DynamicImage = match filters.as_slice() {
        [f] if *f == b"DCTDecode" => image::load_from_memory(&s.content).ok()?,
        [] | [_] => {
            let raw = if filters.is_empty() { s.content.clone() } else { s.decompressed_content().ok()? };
            if gray {
                DynamicImage::ImageLuma8(image::GrayImage::from_raw(w, h, raw)?)
            } else {
                DynamicImage::ImageRgb8(image::RgbImage::from_raw(w, h, raw)?)
            }
        }
        _ => return None,
    };
    let img = match max_px {
        Some(m) if img.width().max(img.height()) > m => img.resize(m, m, image::imageops::FilterType::Lanczos3),
        _ => img,
    };
    let (nw, nh) = img.dimensions();
    let img = if gray { DynamicImage::ImageLuma8(img.to_luma8()) } else { DynamicImage::ImageRgb8(img.to_rgb8()) };
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, quality).encode_image(&img).ok()?;
    if jpeg.len() >= s.content.len() && (nw, nh) == (w, h) {
        return None;
    }
    let mut new = crate::util::jpeg_xobject(nw, nh, gray, jpeg);
    for (k, v) in s.dict.iter() {
        if matches!(k.as_slice(), b"Interpolate" | b"Intent" | b"Metadata" | b"Name") {
            new.dict.set(k.clone(), v.clone());
        }
    }
    Some(new)
}
