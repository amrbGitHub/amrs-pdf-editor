# Folium

**A private, offline, open-source PDF editor written in Rust.**

Passport scans, tax returns, medical records and contracts are the documents
people most often need to edit, and the ones they should least upload to a
website or hand to closed-source software. Folium does the everyday PDF jobs
entirely on your own computer:

- **No network access.** No uploads, accounts, telemetry or update pings. The
  core library makes no network calls at all.
- **Memory-safe.** Pure Rust from file parsing through to rendering. There is
  no PDFium, MuPDF or Ghostscript, and `folium-core` is
  `#![forbid(unsafe_code)]`.
- **Free.** No paywalled tiers. Licensed MIT OR Apache-2.0.

## Features

| Task | Folium | How |
|---|---|---|
| View PDFs | ✅ | pure-Rust renderer ([hayro](https://github.com/LaurenzV/hayro)), continuous scroll, zoom, text search |
| Combine files | ✅ | merge any number of PDFs, form fields kept |
| Organize pages | ✅ | reorder, rotate, delete, duplicate, extract, insert blank pages or other PDFs, split |
| Compress a PDF | ✅ | drops unused objects, uses object streams, re-encodes and downsamples images, never makes a file larger |
| Protect a PDF | ✅ | **AES-256** (PDF 2.0, R6), with print/copy/edit permissions |
| Remove a password | ✅ | only when you know the password |
| Redact a PDF | ✅ | **real redaction**: affected pages are flattened so the hidden content is gone from the file, not just covered with a box |
| Privacy check / sanitize | ✅ | shows and removes author/producer metadata, XMP, JavaScript, auto-run actions and attachments |
| Fill & Sign | ✅ | fill AcroForm fields, place text and dates, draw a signature or place a signature image |
| Add comments | ✅ | sticky notes, highlights, boxes, text boxes; list and remove them (standard PDF annotations) |
| Add a stamp | ✅ | APPROVED, CONFIDENTIAL, DRAFT and more, with optional name and date |
| Watermark | ✅ | diagonal, translucent |
| Page numbers / Bates numbering | ✅ | `Page {n} of {total}`, `CASE-{n}`, six positions |
| Create a PDF | ✅ | from images (JPEGs embedded without re-encoding) or plain text |
| Export a PDF | ✅ | pages to PNG or JPEG at any DPI, or text to `.txt` |
| Compare files | ✅ | page-by-page text diff |
| Edit document properties | ✅ | title, author and so on |
| Scan & OCR | 🛣 roadmap | planned as an optional offline OCR engine |
| Edit existing text in place | 🛣 roadmap | |
| Certificate (cryptographic) signatures | 🛣 roadmap | the current signatures are visual ink only |
| Accessibility tagging, PDF/A, print production | 🛣 roadmap | |
| AI assistant / summaries | ❌ by design | if added, it will only use a local model |

## Install and run

You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
git clone https://github.com/amrbGitHub/folium
cd folium
cargo run --release -p folium-gui           # desktop app
cargo run --release -p folium-cli -- --help # command line
```

The release binaries are `target/release/folium-app` (GUI) and
`target/release/folium` (CLI). On Linux the GUI needs `libxkbcommon` and GTK3
development headers for the file dialogs.

> **Windows note:** if linking fails with `LNK1104` and your checkout is in a
> very deep folder, set `CARGO_TARGET_DIR` to a short path such as `C:\t`.

## The desktop app

Open a PDF (or drop a PDF or image onto the window), pick a tool on the left,
and adjust its options on the right. Ctrl+Z and Ctrl+Y undo and redo any edit.
Ctrl+S saves. If you opened a password-protected file, it is protected again
with the same password when you save, unless you choose otherwise.

## Command-line examples

```sh
folium info scan.pdf                      # properties + privacy warnings
folium sanitize scan.pdf -o clean.pdf     # strip metadata, JS, attachments
folium redact passport.pdf -o safe.pdf --area "1:40,120,300,30"   # page:x,y,w,h in points from the top-left
folium protect safe.pdf -o locked.pdf --user-password 'correct horse'
folium --password 'correct horse' unlock locked.pdf -o open.pdf
folium merge a.pdf b.pdf c.pdf -o all.pdf
folium extract all.pdf "1-3,7,10-" -o part.pdf
folium rotate all.pdf --pages 2 --degrees 90 -o rotated.pdf
folium compress big.pdf -o small.pdf --quality 70
folium fields form.pdf
folium fill form.pdf -o filled.pdf "name=Jane Doe" "agree=yes"
folium stamp doc.pdf APPROVED --x 400 --y 100 --note 2026-12-20 -o stamped.pdf
folium watermark doc.pdf CONFIDENTIAL -o wm.pdf
folium number doc.pdf --format "ACME-{n}" --position bottom-right -o bates.pdf
folium create scan1.jpg scan2.jpg --paper a4 -o scans.pdf
folium export doc.pdf -o pages/ --dpi 200
folium compare v1.pdf v2.pdf
```

Run `folium <command> --help` for every option.

## Architecture

```
crates/
  folium-core   library: every feature is a function from PDF bytes to PDF bytes
  folium-cli    `folium` command-line tool
  folium-gui    `folium-app` desktop app (egui/eframe)
```

- Parsing and writing use [`lopdf`](https://github.com/J-F-Liu/lopdf).
  Rendering uses [`hayro`](https://github.com/LaurenzV/hayro), a pure-Rust
  rasterizer.
- Positions in the API are **view coordinates**: points (1/72 in) measured from
  the top-left of the page as displayed. `geometry::PageFrame` converts them to
  PDF user space, taking page rotation and the crop box into account, so a
  stamp lands where you clicked even on rotated pages.
- Because every operation is `bytes → bytes`, the GUI's undo history is just a
  stack of earlier file versions, and the core can be tested end to end
  without a window.

## Security model and limitations

- **Redaction** turns each affected page into an image (150 DPI by default) and
  deletes its text, vector content, annotations and form fields. Text on
  those pages can no longer be selected. Pages without redactions are not
  changed.
- **Encryption** uses the standard PDF AES-256 handler, which any modern PDF
  reader can open. The owner password is random unless you set one.
- **Sanitize** removes hidden data but leaves what is visible on the page. To
  remove something visible, redact it.
- Text added by Folium uses the built-in Helvetica font with WinAnsi encoding,
  so characters outside Latin-1 are replaced with `?` for now.
- Merging and reordering do not keep bookmarks (outlines) yet.

## Development

```sh
cargo test --workspace    # unit and end-to-end feature tests
```

Contributions are welcome, especially on items from the roadmap.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at
your option.
