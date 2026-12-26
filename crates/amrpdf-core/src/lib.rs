//! # amrpdf-core
//!
//! A local-first PDF toolkit. Every operation takes PDF bytes in and returns
//! PDF bytes out, never contacts the internet, and contains no `unsafe` code.
//!
//! The crate is organised by feature:
//!
//! | Module        | Features                                                    |
//! |---------------|-------------------------------------------------------------|
//! | [`render`]    | Rasterise pages (pure-Rust renderer, no PDFium/MuPDF)        |
//! | [`pages`]     | Combine, split, extract, delete, reorder, rotate pages       |
//! | [`optimize`]  | Compress / optimise file size                                |
//! | [`security`]  | AES-256 password protection, password removal                |
//! | [`privacy`]   | Strip metadata, JavaScript, embedded files                   |
//! | [`redact`]    | Irreversible redaction by rasterising the page               |
//! | [`pii`]       | Suggests private details to redact                          |
//! | [`overlay`]   | Text, stamps, watermarks, page numbers, ink signatures       |
//! | [`annotate`]  | Comments: sticky notes, highlights, boxes                    |
//! | [`forms`]     | List and fill AcroForm fields                                |
//! | [`convert`]   | Images -> PDF, pages -> PNG/JPEG                             |
//! | [`html`]      | HTML -> PDF with an installed browser, kept offline          |
//! | [`text`]      | Text extraction and document comparison                      |
//! | [`info`]      | Document properties                                         |

#![forbid(unsafe_code)]

pub mod accessibility;
pub mod annotate;
pub mod attachments;
pub mod batch;
pub mod convert;
pub mod edit;
pub mod export;
pub mod forms;
pub mod html;
pub mod index;
pub mod javascript;
pub mod layout;
pub mod ocr;
pub mod pdfa;
pub mod pii;
pub mod preflight;
pub mod geometry;
pub mod info;
pub mod optimize;
pub mod overlay;
pub mod pages;
pub mod privacy;
pub mod redact;
pub mod render;
pub mod security;
pub mod sign;
pub mod text;
pub mod xfdf;
mod der;
mod util;

pub use geometry::{Color, ViewRect};

/// Errors produced by amrpdf operations.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("PDF error: {0}")]
    Pdf(#[from] lopdf::Error),
    #[error("could not render PDF: {0}")]
    Render(String),
    #[error("image error: {0}")]
    Image(#[from] image::ImageError),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("page {0} does not exist (document has {1} pages)")]
    PageOutOfRange(usize, usize),
    #[error("invalid page range '{0}'")]
    InvalidRange(String),
    #[error("this document is password protected; a password is required")]
    PasswordRequired,
    #[error("incorrect password")]
    WrongPassword,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Load a document from bytes, decrypting it if it is protected with an
/// empty user password. Use [`security::open_with_password`] for others.
pub fn load(bytes: &[u8]) -> Result<lopdf::Document> {
    match lopdf::Document::load_mem(bytes) {
        Ok(doc) => {
            if doc.is_encrypted() {
                return Err(Error::PasswordRequired);
            }
            Ok(doc)
        }
        Err(e) => {
            let msg = e.to_string().to_lowercase();
            if msg.contains("password") || msg.contains("decrypt") || msg.contains("encrypt") {
                Err(Error::PasswordRequired)
            } else {
                Err(e.into())
            }
        }
    }
}

/// Serialise a document to bytes (with object streams and xref streams).
pub fn save(doc: &mut lopdf::Document) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    doc.save_modern(&mut out)?;
    Ok(out)
}

/// Number of pages in a PDF.
pub fn page_count(bytes: &[u8]) -> Result<usize> {
    Ok(load(bytes)?.get_pages().len())
}
