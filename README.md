<p align="center">
  <img src="docs/banner.gif" alt="Amr's PDF Editor: private, offline PDF editing written in Rust" width="100%">
</p>

<p align="center">
  <a href="#license"><img alt="License: MIT OR Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-B9D7FF?style=flat-square&labelColor=121212"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-FFD9A8?style=flat-square&labelColor=121212">
  <img alt="unsafe forbidden in the core" src="https://img.shields.io/badge/unsafe-forbidden-B8F2C8?style=flat-square&labelColor=121212">
  <img alt="No network access" src="https://img.shields.io/badge/network-none-FFB3D1?style=flat-square&labelColor=121212">
  <img alt="Windows, macOS and Linux" src="https://img.shields.io/badge/platforms-Windows%20%7C%20macOS%20%7C%20Linux-FFE58A?style=flat-square&labelColor=121212">
</p>

<p align="center">
  <b>A private, offline, open-source PDF editor.</b><br>
  Redact, sign, fill, OCR, encrypt, merge and more, without your documents ever leaving your computer.
</p>

---

Passport scans, tax returns, medical records and contracts are the documents
people most often need to edit, and the ones they should least upload to a
website or hand to closed-source software. Amr's PDF Editor does the everyday
PDF jobs entirely on your own computer.

| 🔒 Private | 🦀 Memory-safe | 🆓 Free |
|---|---|---|
| No network code at all: no uploads, accounts, telemetry or update checks. | Pure Rust from file parsing to rendering. No PDFium, MuPDF or Ghostscript, and the core library forbids `unsafe` code. | Every tool is included, with no paid tier. Dual-licensed MIT or Apache-2.0. |

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/fill.png" alt="Filling in a form by typing straight onto the page"></td>
    <td width="50%"><img src="docs/screenshots/read.png" alt="Reading a document in dark mode"></td>
  </tr>
  <tr>
    <td align="center"><b>Fill &amp; Sign</b>: type straight into form fields on the page</td>
    <td align="center"><b>Dark mode</b>: follows your system, or switch with one click</td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/privacy.png" alt="Privacy check on a passport scan"></td>
    <td width="50%"><img src="docs/screenshots/home.png" alt="Start screen"></td>
  </tr>
  <tr>
    <td align="center"><b>Privacy check</b>: find and strip hidden metadata, scripts and attachments</td>
    <td align="center"><b>Start screen</b>: open a PDF or drop one onto the window</td>
  </tr>
</table>

## Features

Every tool from Acrobat's tool list is here except the AI ones, which are
left out on purpose.

| Acrobat tool | Amr's PDF Editor | How |
|---|---|---|
| View PDFs | ✅ | pure-Rust renderer ([hayro](https://github.com/LaurenzV/hayro)), continuous scroll, zoom, text search |
| Edit a PDF | ✅ | find and replace the document's own text, retype any area (works on scans), add web/page links, crop pages |
| Create a PDF / Convert to PDF | ✅ | from images (JPEGs not re-encoded), text, Markdown; Word, Excel, PowerPoint, ODF, RTF and HTML through a local [LibreOffice](https://www.libreoffice.org) if installed |
| Export a PDF | ✅ | Word (.docx), HTML, Markdown, text, PNG/JPEG pages at any DPI |
| Combine files | ✅ | merge any number of PDFs, form fields kept |
| Organize pages | ✅ | reorder, rotate, delete, duplicate, extract, insert blank pages or other PDFs, split |
| Scan & OCR | ✅ | offline OCR with the pure-Rust [ocrs](https://github.com/robertknight/ocrs) engine and built-in models; adds an invisible, searchable text layer |
| Protect a PDF | ✅ | **AES-256** (PDF 2.0, R6), with print/copy/edit permissions; remove a password you know |
| Redact a PDF | ✅ | **real redaction**: affected pages are flattened so the hidden content is gone from the file, not just covered |
| Compress a PDF | ✅ | drops unused objects, uses object streams, re-encodes and downsamples images, never makes a file larger |
| Prepare a form | ✅ | add text, multi-line, checkbox, dropdown and signature fields; remove fields; flatten |
| Fill & Sign | ✅ | click and type into form fields right on the page (text, multi-line, letter-by-letter boxes, checkboxes, radio buttons, drop-downs), place text and dates, draw a signature or place a signature image. Adobe-only XFA forms (e.g. many Canadian IRCC forms) are detected and flagged: their fields only exist inside Adobe Reader |
| Use a certificate | ✅ | **cryptographic signatures** (PAdES, `ETSI.CAdES.detached`) with your `.p12`/`.pfx` ID or a self-signed one Amr's PDF Editor creates; RSA and ECDSA P-256; verify signatures |
| Request e-signatures | ✅ offline | add signature fields, send the file; each signer signs their field. Signatures are incremental, so earlier ones stay valid |
| Add comments | ✅ | sticky notes, highlights, boxes, text boxes (standard PDF annotations) |
| Send for comments | ✅ offline | export comments as XFDF; import and merge reviewers' XFDF files or PDFs |
| Add a stamp | ✅ | APPROVED, CONFIDENTIAL, DRAFT and more, with optional name and date |
| Watermark, page numbers, Bates numbering | ✅ | diagonal translucent watermarks, `Page {n} of {total}`, `CASE-{n}` |
| Compare files | ✅ | text diff, plus a visual diff that highlights changed pixels |
| Measure objects | ✅ | distances and areas with a drawing scale (e.g. 1:100); save them as markup |
| Add rich media | ✅ | embed any file (video, audio, data) in the document or at a spot on a page; save or remove attachments |
| Use JavaScript | ✅ | list every script (document, open action, page, field), add document scripts, remove all. Amr's PDF Editor itself **never runs** JavaScript |
| Prepare for accessibility | ✅ | checker (tags, language, title, tab order, field and link descriptions, image-only pages) and automatic fixes |
| Apply PDF standards | ✅ | PDF/A-2b checker and converter (sRGB output intent, XMP, removes forbidden content, optionally rasterises pages whose fonts aren't embedded) |
| Use print production | ✅ | preflight (page sizes, image ppi, fonts, colour spaces, spot colours, transparency), trim/bleed boxes, crop marks |
| Add search index | ✅ | index a folder of PDFs and search them all instantly; the index is a file in that folder |
| Use guided actions | ✅ | step lists ("sanitize, flatten, compress 75") run on one or many files, with presets |
| Privacy check / sanitize | ✅ | shows and removes metadata, XMP, JavaScript, auto-run actions and attachments |
| AI Assistant / Generative summary | ❌ by design | no cloud AI. If ever added, it will only use a local model |

## Install and run

You need a recent stable [Rust toolchain](https://rustup.rs).

```sh
git clone https://github.com/amrbGitHub/amrs-pdf-editor
cd amrs-pdf-editor
cargo run --release -p amrpdf-gui           # desktop app
cargo run --release -p amrpdf-cli -- --help # command line
```

The release binaries are `target/release/amrpdf-app` (desktop app) and
`target/release/amrpdf` (command line). On Linux the desktop app needs
`libxkbcommon` and GTK3 development headers for the file dialogs.

### Install on Windows

The installer adds a Start menu entry, the app and PDF-file icons, and
"Open with" for PDFs. Build both programs, then run it:

```powershell
cargo build --release -p amrpdf-gui -p amrpdf-cli
powershell -ExecutionPolicy Bypass -File scripts\install-windows.ps1
```

Settings then opens on the app's page: click **Set default** next to `.pdf` to
make it your PDF app (Windows doesn't let programs do this themselves).
`-Uninstall` removes everything again.

> **Windows note:** if linking fails with `LNK1104` and your checkout is in a
> very deep folder, set `CARGO_TARGET_DIR` to a short path such as `C:\t`.

## Using the desktop app

Open a PDF (or drop a PDF or image onto the window), pick a tool on the left,
and adjust its options on the right.

| Shortcut | Action |
|---|---|
| <kbd>Ctrl</kbd>+<kbd>O</kbd> | Open |
| <kbd>Ctrl</kbd>+<kbd>S</kbd> | Save (typed form answers are written in first) |
| <kbd>Ctrl</kbd>+<kbd>Z</kbd> / <kbd>Ctrl</kbd>+<kbd>Y</kbd> | Undo / redo any edit |
| <kbd>Ctrl</kbd>+<kbd>+</kbd> / <kbd>Ctrl</kbd>+<kbd>−</kbd> | Zoom |
| <kbd>Tab</kbd> | Next form field |

If you opened a password-protected file, it is protected again with the same
password when you save, unless you choose otherwise.

## Command line

The `amrpdf` tool does everything the app does, which is handy for scripts and
batches.

<details>
<summary><b>Show examples</b></summary>

```sh
amrpdf info scan.pdf                      # properties + privacy warnings
amrpdf sanitize scan.pdf -o clean.pdf     # strip metadata, JS, attachments
amrpdf redact passport.pdf -o safe.pdf --area "1:40,120,300,30"   # page:x,y,w,h in points from the top-left
amrpdf protect safe.pdf -o locked.pdf --user-password 'correct horse'
amrpdf --password 'correct horse' unlock locked.pdf -o open.pdf
amrpdf merge a.pdf b.pdf c.pdf -o all.pdf
amrpdf extract all.pdf "1-3,7,10-" -o part.pdf
amrpdf rotate all.pdf --pages 2 --degrees 90 -o rotated.pdf
amrpdf compress big.pdf -o small.pdf --quality 70
amrpdf fields form.pdf
amrpdf fill form.pdf -o filled.pdf "name=Jane Doe" "agree=yes"
amrpdf stamp doc.pdf APPROVED --x 400 --y 100 --note 2026-12-20 -o stamped.pdf
amrpdf watermark doc.pdf CONFIDENTIAL -o wm.pdf
amrpdf number doc.pdf --format "ACME-{n}" --position bottom-right -o bates.pdf
amrpdf create scan1.jpg scan2.jpg --paper a4 -o scans.pdf
amrpdf export doc.pdf -o pages/ --dpi 200
amrpdf compare v1.pdf v2.pdf --visual diffs/

# Edit, forms, review
amrpdf edit-text contract.pdf "2025" "2026" -o fixed.pdf
amrpdf retype scan.pdf --page 1 --area 100,200,180,16 "Jane Doe" -o fixed.pdf
amrpdf add-field doc.pdf client --kind signature --area 300,650,200,50 -o form.pdf
amrpdf flatten filled.pdf -o final.pdf
amrpdf export-comments reviewed.pdf -o alice.xfdf
amrpdf import-comments doc.pdf alice.xfdf bob.xfdf -o merged.pdf

# Certificates
amrpdf new-id "Jane Doe" --email jane@example.org --id-password '…' -o jane.p12
amrpdf sign form.pdf --id jane.p12 --id-password '…' --field client --reason "I agree" -o signed.pdf
amrpdf verify signed.pdf

# OCR, standards, accessibility, print
amrpdf ocr scan.pdf -o searchable.pdf
amrpdf pdfa doc.pdf -o archive.pdf --rasterize
amrpdf accessibility doc.pdf --lang en-US -o accessible.pdf
amrpdf preflight brochure.pdf
amrpdf print-prep brochure.pdf --bleed-mm 3 --marks -o print.pdf

# Media, scripts, conversion, search, automation
amrpdf attach report.pdf video.mp4 data.xlsx -o bundle.pdf
amrpdf scripts suspicious.pdf
amrpdf convert doc.pdf -o doc.docx             # .docx, .html, .md, .txt
amrpdf create letter.docx -o letter.pdf        # needs LibreOffice
amrpdf index ~/Documents && amrpdf find ~/Documents "passport number"
amrpdf batch *.pdf --preset share -o shared/   # see `amrpdf actions`
```

</details>

## OCR models

OCR uses [ocrs](https://github.com/robertknight/ocrs), a pure-Rust engine. Its
two model files (about 12 MB) are **built into Amr's PDF Editor**, so OCR works offline
from the first launch with no setup.

To use different models, put `text-detection.onnx` and `text-recognition.onnx`
in `%APPDATA%\amrpdf\models` (Windows) or `~/.local/share/amrpdf/models`, or
pass `--models DIR` (in the app: Scan & OCR → "Use my own models…"). To build
Amr's PDF Editor without the built-in models, use `--no-default-features` on
`amrpdf-core`.

The built-in models are *Ocrs models (https://github.com/robertknight/ocrs-models),
trained on the HierText dataset by Google Research. Licensed under CC BY-SA 4.0.*
See [`crates/amrpdf-core/models/LICENSE.md`](crates/amrpdf-core/models/LICENSE.md).
They are the only part of Amr's PDF Editor that isn't MIT/Apache.

## Architecture

```
crates/
  amrpdf-core   library: every feature is a function from PDF bytes to PDF bytes
  amrpdf-cli    `amrpdf` command-line tool
  amrpdf-gui    `amrpdf-app` desktop app (egui/eframe)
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
- **Digital signatures** are checked for integrity (the signed bytes are
  unchanged and match the certificate in the signature). Amr's PDF Editor does not ship
  a list of trusted certificate authorities, so it tells you who signed but
  can't vouch for that identity. Signing should be the last step, because
  later edits in Amr's PDF Editor rewrite the file and invalidate the signature.
- **Edit text** changes text stored in the file's own fonts. If a word is split
  into pieces or the font lacks a character, use Retype instead.
- **Accessibility** fixes cover metadata, tab order and descriptions. Adding a
  full structure tree (tags) isn't automated yet.
- **PDF/A** can't embed fonts that aren't in the file. Pages that use such
  fonts can be converted to images instead.
- Text added by Amr's PDF Editor uses the built-in Helvetica font with WinAnsi encoding,
  so characters outside Latin-1 are replaced with `?` for now.
- Merging and reordering do not keep bookmarks (outlines) yet.

## Development

```sh
cargo test --workspace    # unit and end-to-end feature tests
```

The README screenshots come from the app itself. To retake one:

```sh
AMRPDF_SCREENSHOT=shot.png AMRPDF_TOOL="Fill & Sign" AMRPDF_THEME=light amrpdf-app form.pdf
```

Contributions are welcome, especially on items from the limitations above.

## License

Amr's PDF Editor is dual-licensed under [MIT](LICENSE-MIT) or
[Apache-2.0](LICENSE-APACHE), at your option. Unless you say otherwise, any
contribution you submit is dual-licensed the same way, without extra terms.

Parts that come from others keep their own licenses:

| Part | License |
|---|---|
| Built-in OCR models ([ocrs-models](https://github.com/robertknight/ocrs-models), trained on Google Research's HierText) | CC BY-SA 4.0, see [`models/LICENSE.md`](crates/amrpdf-core/models/LICENSE.md) |
| [Allo](https://github.com/joshpuckett/allo) typeface by Josh Puckett (based on Inter), used in the app | SIL Open Font License 1.1, see [`OFL.txt`](crates/amrpdf-gui/assets/fonts/OFL.txt) |
| egui's built-in fallback fonts | SIL Open Font License 1.1 and Ubuntu Font Licence |
| Rust dependencies | Permissive licenses only: MIT, Apache-2.0, BSD, ISC, Zlib, BSL-1.0 and Unicode-3.0. The few that also offer GPL/LGPL are used under their MIT or Apache-2.0 option |

If you ship binaries, include those third-party notices with them (for
example with [`cargo-about`](https://github.com/EmbarkStudios/cargo-about)).
