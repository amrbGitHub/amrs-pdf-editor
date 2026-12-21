//! More "Export a PDF" / "Convert to PDF" formats: Word (.docx), HTML,
//! Markdown, and Office documents to PDF through a local LibreOffice install.

use crate::{Error, Result};
use std::io::Write;
use std::path::{Path, PathBuf};

fn xml(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() || *c == '\t')
        .collect::<String>()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Paragraphs of each page: lines are joined, blank lines split paragraphs.
fn paragraphs(page: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for line in page.lines() {
        let l = line.trim();
        if l.is_empty() {
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            continue;
        }
        if !cur.is_empty() {
            if cur.ends_with('-') {
                cur.pop();
            } else {
                cur.push(' ');
            }
        }
        cur.push_str(l);
        // Short lines usually end a heading or paragraph.
        if l.len() < 40 && !l.ends_with(',') {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Export the text as a Word document (one section per page).
pub fn to_docx(bytes: &[u8]) -> Result<Vec<u8>> {
    let pages = crate::text::extract(bytes, &[])?;
    let mut body = String::new();
    for (i, p) in pages.iter().enumerate() {
        for para in paragraphs(p) {
            body.push_str(&format!("<w:p><w:r><w:t xml:space=\"preserve\">{}</w:t></w:r></w:p>", xml(&para)));
        }
        if i + 1 < pages.len() {
            body.push_str("<w:p><w:r><w:br w:type=\"page\"/></w:r></w:p>");
        }
    }
    let document = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\
<w:document xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\"><w:body>{body}<w:sectPr><w:pgSz w:w=\"11906\" w:h=\"16838\"/></w:sectPr></w:body></w:document>"
    );
    let files: [(&str, String); 4] = [
        ("[Content_Types].xml", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Override PartName=\"/word/document.xml\" ContentType=\"application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml\"/></Types>".into()),
        ("_rels/.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"><Relationship Id=\"rId1\" Type=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument\" Target=\"word/document.xml\"/></Relationships>".into()),
        ("word/_rels/document.xml.rels", "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?><Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".into()),
        ("word/document.xml", document),
    ];
    let mut buf = std::io::Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut buf);
        let opts: zip::write::SimpleFileOptions = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
        for (name, content) in files {
            zip.start_file(name, opts).map_err(|e| Error::Other(e.to_string()))?;
            zip.write_all(content.as_bytes())?;
        }
        zip.finish().map_err(|e| Error::Other(e.to_string()))?;
    }
    Ok(buf.into_inner())
}

/// Export as Markdown text.
pub fn to_markdown(bytes: &[u8]) -> Result<String> {
    let pages = crate::text::extract(bytes, &[])?;
    let mut out = String::new();
    for (i, p) in pages.iter().enumerate() {
        out.push_str(&format!("<!-- page {} -->\n\n", i + 1));
        for para in paragraphs(p) {
            out.push_str(&para);
            out.push_str("\n\n");
        }
    }
    Ok(out)
}

/// Export as a single HTML file. With `with_images`, each page is also
/// embedded as a PNG so the layout is preserved visually.
pub fn to_html(bytes: &[u8], title: &str, with_images: bool) -> Result<String> {
    let pages = crate::text::extract(bytes, &[])?;
    let mut out = format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\"><title>{}</title>\
<style>body{{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;padding:0 1rem;line-height:1.5}}section{{margin-bottom:3rem}}img{{max-width:100%;border:1px solid #ccc}}</style></head><body>\n",
        xml(title)
    );
    let images = if with_images {
        crate::convert::export_images(bytes, &(0..pages.len()).collect::<Vec<_>>(), 110.0, crate::convert::ExportFormat::Png)?
    } else {
        Vec::new()
    };
    for (i, p) in pages.iter().enumerate() {
        out.push_str(&format!("<section id=\"page-{}\">\n<h2>Page {}</h2>\n", i + 1, i + 1));
        if let Some(img) = images.get(i) {
            out.push_str(&format!("<img alt=\"Page {}\" src=\"data:image/png;base64,{}\">\n", i + 1, base64(img)));
        }
        for para in paragraphs(p) {
            out.push_str(&format!("<p>{}</p>\n", xml(&para)));
        }
        out.push_str("</section>\n");
    }
    out.push_str("</body></html>\n");
    Ok(out)
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// Render simple Markdown (headings, bullet lists, paragraphs) to PDF.
pub fn markdown_to_pdf(md: &str) -> Result<Vec<u8>> {
    use crate::overlay::Overlay;
    let (w, h, m) = (612.0f32, 792.0f32, 60.0f32);
    let mut pages: Vec<Vec<Overlay>> = vec![Vec::new()];
    let mut y = m;
    let mut push = |text: String, size: f32, bold: bool, indent: f32, gap: f32, pages: &mut Vec<Vec<Overlay>>, y: &mut f32| {
        for line in crate::annotate::wrap(&text, w - 2.0 * m - indent, size * if bold { 1.1 } else { 1.0 }) {
            if *y + size * 1.3 > h - m {
                pages.push(Vec::new());
                *y = m;
            }
            let page = pages.len() - 1;
            pages.last_mut().unwrap().push(Overlay::Text { page, x: m + indent, y: *y, text: line, size, color: crate::Color::BLACK, bold });
            *y += size * 1.3;
        }
        *y += gap;
    };
    let mut para = String::new();
    let flush = |para: &mut String, pages: &mut Vec<Vec<Overlay>>, y: &mut f32, push: &mut dyn FnMut(String, f32, bool, f32, f32, &mut Vec<Vec<Overlay>>, &mut f32)| {
        if !para.trim().is_empty() {
            push(std::mem::take(para), 11.0, false, 0.0, 6.0, pages, y);
        }
        para.clear();
    };
    for line in md.lines() {
        let t = line.trim_end();
        let strip = |s: &str| s.replace("**", "").replace('`', "");
        if let Some(hd) = t.strip_prefix("# ") {
            flush(&mut para, &mut pages, &mut y, &mut push);
            push(strip(hd), 22.0, true, 0.0, 8.0, &mut pages, &mut y);
        } else if let Some(hd) = t.strip_prefix("## ") {
            flush(&mut para, &mut pages, &mut y, &mut push);
            push(strip(hd), 16.0, true, 0.0, 6.0, &mut pages, &mut y);
        } else if let Some(hd) = t.strip_prefix("### ") {
            flush(&mut para, &mut pages, &mut y, &mut push);
            push(strip(hd), 13.0, true, 0.0, 4.0, &mut pages, &mut y);
        } else if let Some(item) = t.trim_start().strip_prefix("- ").or_else(|| t.trim_start().strip_prefix("* ")) {
            flush(&mut para, &mut pages, &mut y, &mut push);
            push(format!("- {}", strip(item)), 11.0, false, 14.0, 2.0, &mut pages, &mut y);
        } else if t.trim().is_empty() {
            flush(&mut para, &mut pages, &mut y, &mut push);
        } else {
            if !para.is_empty() {
                para.push(' ');
            }
            para.push_str(&strip(t.trim()));
        }
    }
    flush(&mut para, &mut pages, &mut y, &mut push);
    let blank = crate::convert::text_to_pdf(&"\n".repeat(0), 11.0)?;
    let mut out = blank.clone();
    for _ in 1..pages.len() {
        let n = crate::page_count(&out)?;
        out = crate::pages::insert_blank(&out, n)?;
    }
    let all: Vec<Overlay> = pages.into_iter().flatten().collect();
    crate::overlay::apply(&out, &all)
}

/// Find a LibreOffice executable, if one is installed.
pub fn find_libreoffice() -> Option<PathBuf> {
    let candidates = [
        "C:\\Program Files\\LibreOffice\\program\\soffice.exe",
        "C:\\Program Files (x86)\\LibreOffice\\program\\soffice.exe",
        "/Applications/LibreOffice.app/Contents/MacOS/soffice",
        "/usr/bin/soffice",
        "/usr/bin/libreoffice",
        "/usr/local/bin/soffice",
        "/snap/bin/libreoffice",
    ];
    candidates.iter().map(PathBuf::from).find(|p| p.is_file())
}

/// Convert a Word/Excel/PowerPoint/ODF/RTF/HTML file to PDF using a local
/// LibreOffice (runs offline, headless).
pub fn office_to_pdf(input: &Path) -> Result<Vec<u8>> {
    let soffice = find_libreoffice().ok_or_else(|| {
        Error::Other("converting office documents needs LibreOffice (free, offline): install it from libreoffice.org".into())
    })?;
    let out_dir = std::env::temp_dir().join(format!("folium-convert-{}", std::process::id()));
    std::fs::create_dir_all(&out_dir)?;
    let status = std::process::Command::new(soffice)
        .arg("--headless")
        .arg("--convert-to")
        .arg("pdf")
        .arg("--outdir")
        .arg(&out_dir)
        .arg(input)
        .output()?;
    let stem = input.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let pdf = out_dir.join(format!("{stem}.pdf"));
    let result = std::fs::read(&pdf).map_err(|_| Error::Other(format!("LibreOffice could not convert the file: {}", String::from_utf8_lossy(&status.stderr))));
    let _ = std::fs::remove_dir_all(&out_dir);
    result
}
