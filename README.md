<p align="center">
  <img src="docs/banner.gif" alt="Amr's PDF Editor: private, offline PDF editing written in Rust" width="100%">
</p>

<p align="center">
  <a href="#license"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-B9D7FF?style=flat-square&labelColor=121212"></a>
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-FFD9A8?style=flat-square&labelColor=121212">
  <img alt="unsafe forbidden in the core" src="https://img.shields.io/badge/unsafe-forbidden-B8F2C8?style=flat-square&labelColor=121212">
  <img alt="Documents are never uploaded" src="https://img.shields.io/badge/uploads-none-FFB3D1?style=flat-square&labelColor=121212">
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
| Your documents are never uploaded, and there are no accounts or telemetry. The app only goes online to check for updates, if you allow it. | Pure Rust from file parsing to rendering. No PDFium, MuPDF or Ghostscript, and the core library forbids `unsafe` code. | Every tool is included, with no paid tier. MIT-licensed: use it, change it and share it, with credit. |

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


## Why I made this
I honestly made this app because I was just so tired of the fact that PDF editors had paywalls to certain features like cropping a PDF, CROPPING...... CROPPING!!!!! You seriously expect me to buy a premium version of a PDF EDITOR just to be able to crop my PDF. This whole project was done in spite of that, so whoever managed to stumble upon this repo. I hope you know I did this for you, please enjoy and reach out to me if you have any feedback (Contributions encouraged).

## Features

### View

| Feature | What it does |
|---|---|
| Read | Pure-Rust renderer ([hayro](https://github.com/LaurenzV/hayro)), continuous scroll, zoom, text search, light and dark mode |
| Compare files | Text differences, plus a visual comparison that highlights changed pixels |
| Search index | Index a folder of PDFs and search them all at once; the index is a file in that folder |
| Measure | Distances and areas with a drawing scale (e.g. 1:100); save them as markup |

### Edit

| Feature | What it does |
|---|---|
| Edit text & links | Find and replace the document's own text, retype any area (works on scans), add web and page links, crop pages |
| Organize pages | Reorder, rotate, delete, duplicate, extract, insert blank pages or other PDFs, split |
| Combine files | Merge any number of PDFs, keeping form fields |
| Scan & OCR | Offline text recognition with the pure-Rust [ocrs](https://github.com/robertknight/ocrs) engine and built-in models; adds an invisible, searchable text layer |
| Rich media | Embed any file (video, audio, data) in the document or at a spot on a page; save or remove attachments |

### Review & sign

| Feature | What it does |
|---|---|
| Comments | Sticky notes, highlights, boxes and text boxes (standard PDF annotations); export comments as XFDF and merge reviewers' comments back in |
| Fill & sign | Click and type into form fields right on the page: text, multi-line, letter-by-letter boxes, checkboxes, radio buttons and drop-downs. Place text and dates, draw a signature or place a signature image. Forms that only work in Adobe Reader (XFA) are detected and flagged |
| Prepare a form | Add text, multi-line, checkbox, drop-down and signature fields; remove fields; flatten |
| Certificates | **Cryptographic signatures** (PAdES, `ETSI.CAdES.detached`) with your `.p12`/`.pfx` ID or a self-signed one the app creates; RSA and ECDSA P-256; verify signatures. Several people can each sign their own field, offline |
| Stamps | APPROVED, CONFIDENTIAL, DRAFT and more, with optional name and date |

### Protect

| Feature | What it does |
|---|---|
| Redact | **Real redaction**: affected pages are flattened so the hidden content is gone from the file, not just covered |
| Find private info | Lists names, birth dates, ID, card and social insurance numbers, passport code lines, emails, phone numbers and addresses for you to check, then redacts the ones you keep. Works on scans too, all on your computer |
| Password protection | **AES-256** (PDF 2.0) with print, copy and edit permissions; remove a password you know |
| Privacy check | Shows and removes hidden metadata, scripts, auto-run actions and attachments |
| JavaScript | Lists every script in a document; add or remove them. The app itself **never runs** JavaScript |

### Output

| Feature | What it does |
|---|---|
| Create PDFs | From images (JPEGs aren't re-encoded), text and Markdown; **web pages (HTML)** through the Edge, Chrome, Chromium or Brave already on your computer, kept offline; Word, Excel, PowerPoint, ODF and RTF through a local [LibreOffice](https://www.libreoffice.org), if installed |
| Export | Word (.docx), HTML, Markdown, text, and PNG/JPEG pages at any resolution |
| Compress | Drops unused data, re-encodes and downsamples images; never makes a file larger |
| Watermarks & page numbers | Diagonal see-through watermarks, `Page {n} of {total}`, legal (Bates) numbering like `CASE-{n}` |
| Accessibility | Checker (tags, language, title, tab order, field and link descriptions, image-only pages) with automatic fixes |
| PDF/A archiving | PDF/A-2b checker and converter |
| Print preparation | Pre-print check (page sizes, image resolution, fonts, colours, transparency), bleed areas and crop marks |

### Automate

| Feature | What it does |
|---|---|
| Guided actions | Step lists such as "sanitize, flatten, compress 75" run on one or many files, with ready-made presets |
| Command line | Everything above is also available from the `amrpdf` command-line tool |

## Download

Get the app from the
[Releases page](https://github.com/amrbGitHub/amrs-pdf-editor/releases/latest):

| System | File | What it is |
|---|---|---|
| **Windows** 10 or 11 | `AmrsPDFEditor-…-setup.exe` | Installer. Adds the app to the Start menu and to "Open with" for PDFs; no administrator rights needed |
| | `AmrsPDFEditor-…-portable.zip` | Portable: unzip and open `Amr's PDF Editor.exe`, even from a USB stick |
| **macOS** 11 or newer | `AmrsPDFEditor-…-macos.dmg` | Drag the app to Applications. Runs on Apple silicon and Intel |
| **Linux** (64-bit, 2022 or newer) | `AmrsPDFEditor-…-linux-x64.deb` | Package for Debian, Ubuntu, Mint and relatives |
| | `AmrsPDFEditor-…-linux-x64-portable.tar.gz` | Portable: unpack and run `./amrpdf-app` |

**The macOS and Linux versions are new.** They're built, opened and tested
automatically, but haven't had everyday use yet. Please
[report anything odd](https://github.com/amrbGitHub/amrs-pdf-editor/issues).

The app isn't registered with Microsoft or Apple, so your system may stop it
the first time:

- **Windows:** choose **More info**, then **Run anyway**.
- **macOS:** open **System Settings → Privacy & Security** and choose
  **Open Anyway**.

You can check any file against `SHA256SUMS.txt` on the same page. To make this
your PDF app on Windows, choose it under **Settings → Apps → Default apps**. On
a Mac, open PDFs from inside the app or drag them onto its window; opening them
from Finder isn't supported yet.

## Build and run from source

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

### Make the downloads

Each script puts its files in `dist/`:

| System | Script | Also needs |
|---|---|---|
| Windows | `scripts\package-windows.ps1` | [Inno Setup 6](https://jrsoftware.org/isinfo.php) |
| macOS | `scripts/package-macos.sh` | Xcode command line tools, PowerShell |
| Linux | `scripts/package-linux.sh` | `dpkg-deb`, PowerShell |

Pushing a tag such as `v0.2.0` makes all of them on GitHub and creates a draft
release. To install your own Windows build directly, use
`scripts\install-windows.ps1` (`-Uninstall` removes it again).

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
amrpdf find-private letter.pdf                                     # list names, ID numbers, emails...
amrpdf find-private letter.pdf --redact safe.pdf --skip phones     # ...and black them out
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
amrpdf create page.html -o page.pdf            # needs Edge, Chrome, Chromium or Brave
amrpdf index ~/Documents && amrpdf find ~/Documents "passport number"
amrpdf batch *.pdf --preset share -o shared/   # see `amrpdf actions`
```

</details>

## OCR models

OCR uses [ocrs](https://github.com/robertknight/ocrs), a pure-Rust engine. Its
two model files (about 12 MB) are **built into Amr's PDF Editor**, so OCR works offline
from the first launch with no setup.

To use different models, put `text-detection.onnx` and `text-recognition.onnx`
in `%APPDATA%\amrpdf\models` (Windows), the `models` folder next to the
portable app, or `~/.local/share/amrpdf/models`, or
pass `--models DIR` (in the app: Scan & OCR → "Use my own models…"). To build
Amr's PDF Editor without the built-in models, use `--no-default-features` on
`amrpdf-core`.

The built-in models are *Ocrs models (https://github.com/robertknight/ocrs-models),
trained on the HierText dataset by Google Research. Licensed under CC BY-SA 4.0.*
See [`crates/amrpdf-core/models/LICENSE.md`](crates/amrpdf-core/models/LICENSE.md).
They are the only part of Amr's PDF Editor that isn't MIT-licensed
(apart from the fonts, see [License](#license)).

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

- **Find private info** uses rules, not AI: numbers with check digits are
  verified, and names are found next to labels such as "Surname:" and then
  wherever they appear again. A name that never follows a label is missed, so
  always read the pages yourself before sharing a file.
- **Redaction** turns each affected page into an image (150 DPI by default) and
  deletes its text, vector content, annotations and form fields. Text on
  those pages can no longer be selected. Pages without redactions are not
  changed.
- **Updates** are the only thing the app uses the internet for. It asks first,
  then checks GitHub once a day, or only when you choose Help > Check for
  updates. Nothing about you or your documents is sent, though GitHub sees your
  IP address. A download is used only if its size and SHA-256 match what GitHub
  lists for the release. That protects against damaged or altered downloads, but
  not against someone taking over the project's GitHub account.
- **HTML files** are laid out by a browser that's already installed, running
  hidden with an empty profile and no internet access. Images, fonts and scripts
  a page loads from the web are left out, and the app tells you how many. Files
  in the same folder as the page, or in folders inside it, are used. Browsers
  installed as a Linux snap aren't supported.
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

Amr's PDF Editor is free and open source under the [MIT License](LICENSE). You
can download it, change it, share it and use it in your own projects, even
commercial ones, as long as you keep the copyright and license notice.
Contributions are welcome and are shared under the same license.

Parts that come from others keep their own licenses:

| Part | License |
|---|---|
| Built-in OCR models ([ocrs-models](https://github.com/robertknight/ocrs-models), trained on Google Research's HierText) | CC BY-SA 4.0, see [`models/LICENSE.md`](crates/amrpdf-core/models/LICENSE.md) |
| [Allo](https://github.com/joshpuckett/allo) typeface by Josh Puckett (based on Inter), used in the app | SIL Open Font License 1.1, see [`OFL.txt`](crates/amrpdf-gui/assets/fonts/OFL.txt) |
| egui's built-in fallback fonts | SIL Open Font License 1.1 and Ubuntu Font Licence |
| Rust dependencies | Permissive licenses only: MIT, Apache-2.0, BSD, ISC, Zlib, BSL-1.0 and Unicode-3.0. The few that also offer GPL/LGPL are used under their MIT or Apache-2.0 option |

If you ship binaries, include those third-party notices with them (for
example with [`cargo-about`](https://github.com/EmbarkStudios/cargo-about)).
