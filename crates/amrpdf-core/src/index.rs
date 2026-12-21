//! "Add search index", offline: index every PDF in a folder once, then
//! search all of them instantly. The index is a plain text file stored next
//! to your documents (`.amrpdf-index`), never anywhere else.

use crate::{Error, Result};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const INDEX_FILE: &str = ".amrpdf-index";

#[derive(Debug, Clone)]
struct Entry {
    mtime: u64,
    pages: Vec<String>,
}

#[derive(Debug, Default)]
pub struct Index {
    root: PathBuf,
    files: HashMap<PathBuf, Entry>,
}

#[derive(Debug, Clone)]
pub struct IndexHit {
    pub file: PathBuf,
    pub page: usize,
    pub snippet: String,
}

#[derive(Debug, Default, Clone, Copy)]
pub struct IndexStats {
    pub files: usize,
    pub updated: usize,
    pub skipped: usize,
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n").replace('\t', "\\t").replace('\r', "")
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            match it.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(o) => out.push(o),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

fn pdfs(dir: &Path, out: &mut Vec<PathBuf>, depth: u32) {
    if depth > 16 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            if !p.file_name().map(|n| n.to_string_lossy().starts_with('.')).unwrap_or(false) {
                pdfs(&p, out, depth + 1);
            }
        } else if p.extension().map(|x| x.eq_ignore_ascii_case("pdf")).unwrap_or(false) {
            out.push(p);
        }
    }
}

fn mtime(p: &Path) -> u64 {
    std::fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs()).unwrap_or(0)
}

impl Index {
    /// Open the existing index of `root` (or an empty one).
    pub fn open(root: &Path) -> Index {
        let mut idx = Index { root: root.to_path_buf(), files: HashMap::new() };
        let Ok(text) = std::fs::read_to_string(root.join(INDEX_FILE)) else { return idx };
        let mut current: Option<(PathBuf, Entry)> = None;
        for line in text.lines() {
            let mut parts = line.splitn(3, '\t');
            match (parts.next(), parts.next(), parts.next()) {
                (Some("F"), Some(m), Some(path)) => {
                    if let Some((p, e)) = current.take() {
                        idx.files.insert(p, e);
                    }
                    current = Some((root.join(unescape(path)), Entry { mtime: m.parse().unwrap_or(0), pages: Vec::new() }));
                }
                (Some("P"), Some(_), Some(t)) => {
                    if let Some((_, e)) = current.as_mut() {
                        e.pages.push(unescape(t));
                    }
                }
                _ => {}
            }
        }
        if let Some((p, e)) = current {
            idx.files.insert(p, e);
        }
        idx
    }

    /// Re-index new and changed files, drop deleted ones, and save.
    pub fn update(&mut self) -> Result<IndexStats> {
        let mut found = Vec::new();
        pdfs(&self.root, &mut found, 0);
        let mut stats = IndexStats { files: found.len(), ..Default::default() };
        self.files.retain(|p, _| found.contains(p));
        for p in found {
            let m = mtime(&p);
            if self.files.get(&p).map(|e| e.mtime == m).unwrap_or(false) {
                continue;
            }
            match std::fs::read(&p).map_err(Error::from).and_then(|b| crate::text::extract(&b, &[])) {
                Ok(pages) => {
                    self.files.insert(p, Entry { mtime: m, pages });
                    stats.updated += 1;
                }
                Err(_) => stats.skipped += 1, // encrypted or damaged
            }
        }
        self.save()?;
        Ok(stats)
    }

    fn save(&self) -> Result<()> {
        let mut out = String::from("# Amr's PDF Editor search index. Safe to delete; rebuild with `amrpdf index`.\n");
        let mut files: Vec<_> = self.files.iter().collect();
        files.sort_by(|a, b| a.0.cmp(b.0));
        for (p, e) in files {
            let rel = p.strip_prefix(&self.root).unwrap_or(p);
            out.push_str(&format!("F\t{}\t{}\n", e.mtime, escape(&rel.to_string_lossy())));
            for (i, t) in e.pages.iter().enumerate() {
                out.push_str(&format!("P\t{}\t{}\n", i + 1, escape(t)));
            }
        }
        std::fs::write(self.root.join(INDEX_FILE), out)?;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.files.len()
    }

    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    /// Find pages containing all words of `query` (case-insensitive).
    pub fn search(&self, query: &str) -> Vec<IndexHit> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.to_lowercase()).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let mut hits = Vec::new();
        for (p, e) in &self.files {
            for (i, t) in e.pages.iter().enumerate() {
                let lower = t.to_lowercase();
                if words.iter().all(|w| lower.contains(w)) {
                    let pos = lower.find(&words[0]).unwrap_or(0);
                    let start = lower[..pos].char_indices().rev().nth(40).map(|(i, _)| i).unwrap_or(0);
                    let snippet: String = t[start..].chars().take(120).collect::<String>().replace('\n', " ");
                    hits.push(IndexHit { file: p.clone(), page: i, snippet: snippet.trim().to_string() });
                }
            }
        }
        hits.sort_by(|a, b| a.file.cmp(&b.file).then(a.page.cmp(&b.page)));
        hits
    }
}
