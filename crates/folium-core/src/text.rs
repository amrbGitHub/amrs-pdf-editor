//! Text extraction, search and "Compare files".

use crate::{load, Result};
use similar::{ChangeTag, TextDiff};

/// Extract the text of the given pages (0-based; empty = all pages).
pub fn extract(bytes: &[u8], pages: &[usize]) -> Result<Vec<String>> {
    let doc = load(bytes)?;
    let n = doc.get_pages().len();
    let targets: Vec<usize> = if pages.is_empty() { (0..n).collect() } else { pages.to_vec() };
    Ok(targets
        .into_iter()
        .map(|p| doc.extract_text(&[p as u32 + 1]).unwrap_or_default())
        .collect())
}

/// A search hit.
#[derive(Debug, Clone)]
pub struct Hit {
    pub page: usize,
    pub line: String,
}

/// Case-insensitive search through page text.
pub fn search(bytes: &[u8], query: &str) -> Result<Vec<Hit>> {
    let q = query.to_lowercase();
    let mut hits = Vec::new();
    for (page, text) in extract(bytes, &[])?.into_iter().enumerate() {
        for line in text.lines() {
            if line.to_lowercase().contains(&q) {
                hits.push(Hit { page, line: line.trim().to_string() });
            }
        }
    }
    Ok(hits)
}

/// Result of comparing two documents' text.
#[derive(Debug, Clone)]
pub struct Comparison {
    pub pages_a: usize,
    pub pages_b: usize,
    pub inserted_lines: usize,
    pub deleted_lines: usize,
    /// Unified diff (`-` old, `+` new), with `=== page N ===` markers.
    pub diff: String,
}

impl Comparison {
    pub fn identical(&self) -> bool {
        self.inserted_lines == 0 && self.deleted_lines == 0 && self.pages_a == self.pages_b
    }
}

/// Compare the text of two documents page by page.
pub fn compare(a: &[u8], b: &[u8]) -> Result<Comparison> {
    let ta = extract(a, &[])?;
    let tb = extract(b, &[])?;
    let join = |pages: &[String]| {
        pages
            .iter()
            .enumerate()
            .map(|(i, t)| format!("=== page {} ===\n{}\n", i + 1, t.trim_end()))
            .collect::<String>()
    };
    let (ja, jb) = (join(&ta), join(&tb));
    let diff = TextDiff::from_lines(&ja, &jb);
    let (mut ins, mut del) = (0, 0);
    for c in diff.iter_all_changes() {
        match c.tag() {
            ChangeTag::Insert => ins += 1,
            ChangeTag::Delete => del += 1,
            ChangeTag::Equal => {}
        }
    }
    let unified = diff.unified_diff().context_radius(2).header("original", "modified").to_string();
    Ok(Comparison { pages_a: ta.len(), pages_b: tb.len(), inserted_lines: ins, deleted_lines: del, diff: unified })
}
