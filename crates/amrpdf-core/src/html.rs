//! HTML -> PDF, laid out by a browser that is already on the computer (Edge,
//! Chrome, Chromium or Brave), running hidden with an empty profile.
//!
//! The browser gets no network access. Its only "proxy" is a small server in
//! this module, listening on this computer alone. It hands out the page and
//! the files in the same folder, and refuses everything else, so trackers in a
//! page learn nothing and scripts can't send a document anywhere.

use crate::{Error, Result};
use std::collections::HashSet;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const TIME_LIMIT: Duration = Duration::from_secs(90);

/// A converted page.
pub struct Converted {
    pub pdf: Vec<u8>,
    /// Online items (images, scripts, fonts…) that were left out.
    pub blocked: usize,
}

/// Is this a file [`to_pdf`] can convert?
pub fn is_html(path: &Path) -> bool {
    path.extension().is_some_and(|e| ["html", "htm", "xhtml"].iter().any(|h| e.eq_ignore_ascii_case(h)))
}

/// Find an installed browser that can print to PDF.
pub fn find_browser() -> Option<PathBuf> {
    let mut found = Vec::new();
    if cfg!(windows) {
        for base in ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"].iter().filter_map(std::env::var_os) {
            for exe in ["Microsoft/Edge/Application/msedge.exe", "Google/Chrome/Application/chrome.exe", "BraveSoftware/Brave-Browser/Application/brave.exe"] {
                found.push(Path::new(&base).join(exe));
            }
        }
    } else if cfg!(target_os = "macos") {
        for name in ["Google Chrome", "Microsoft Edge", "Chromium", "Brave Browser"] {
            found.push(format!("/Applications/{name}.app/Contents/MacOS/{name}").into());
        }
    } else {
        for name in ["google-chrome", "google-chrome-stable", "microsoft-edge", "brave-browser", "chromium", "chromium-browser"] {
            found.push(Path::new("/usr/bin").join(name));
        }
    }
    found.into_iter().find(|p| p.is_file())
}

/// Convert an HTML file to PDF without any network access.
pub fn to_pdf(input: &Path) -> Result<Converted> {
    let browser = find_browser().ok_or_else(|| {
        Error::Other("Converting HTML needs Microsoft Edge, Google Chrome, Chromium or Brave on this computer. The page is converted here and nothing is sent online.".into())
    })?;
    let input = input.canonicalize()?;
    let folder = input.parent().unwrap_or(Path::new("/")).to_path_buf();
    let name = input.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();

    let mut key = [0u8; 16];
    getrandom::fill(&mut key).map_err(|e| Error::Other(format!("random number generator failed: {e}")))?;
    let key: String = key.iter().map(|b| format!("{b:02x}")).collect();
    let server = Server::start(folder, &key)?;
    let work = WorkDir::new(&key)?;
    let out = work.0.join("page.pdf");
    let mut out_arg = std::ffi::OsString::from("--print-to-pdf=");
    out_arg.push(&out);
    let mut profile = std::ffi::OsString::from("--user-data-dir=");
    profile.push(work.0.join("profile"));

    let mut child = Command::new(&browser)
        .args(["--headless=new", "--disable-gpu", "--no-first-run", "--no-default-browser-check", "--no-pdf-header-footer"])
        .args(["--disable-extensions", "--disable-sync", "--disable-background-networking", "--disable-component-update"])
        // Every request, even to this computer, goes to our server.
        .arg(format!("--proxy-server=http://127.0.0.1:{}", server.port))
        .arg("--proxy-bypass-list=<-loopback>")
        .arg("--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1")
        // WebRTC would otherwise go around the proxy.
        .args(["--force-webrtc-ip-handling-policy=disable_non_proxied_udp", "--webrtc-ip-handling-policy=disable_non_proxied_udp"])
        // Let scripts draw the page (up to five of its seconds) first.
        .arg("--virtual-time-budget=5000")
        .args([profile, out_arg])
        .arg(format!("{}{}", server.origin, percent_encode(&name)))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > TIME_LIMIT {
            let _ = child.kill();
            let _ = child.wait();
            return Err(Error::Other("The page took too long to convert, so it was stopped.".into()));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    // If the browser ignored the proxy (a company policy can do that), our
    // server never handed out the page and there's nothing worth keeping.
    if !server.shared.page_sent.load(Ordering::Relaxed) {
        return Err(Error::Other("The browser on this computer couldn't be kept offline, so the page wasn't converted.".into()));
    }
    let pdf = std::fs::read(&out).map_err(|_| Error::Other("The browser couldn't turn this page into a PDF.".into()))?;
    let pdf = tidy_links(&pdf, &server.origin)?;
    let blocked = server.shared.blocked.lock().map(|b| b.len()).unwrap_or(0);
    Ok(Converted { pdf, blocked })
}

/// Links to neighbouring files point at our server; make them relative again.
fn tidy_links(pdf: &[u8], origin: &str) -> Result<Vec<u8>> {
    let mut doc = lopdf::Document::load_mem(pdf)?;
    let mut changed = false;
    for object in doc.objects.values_mut() {
        changed |= relative_uris(object, origin.as_bytes());
    }
    if !changed {
        return Ok(pdf.to_vec());
    }
    let mut out = Vec::new();
    doc.save_to(&mut out)?;
    Ok(out)
}

fn relative_uris(object: &mut lopdf::Object, origin: &[u8]) -> bool {
    match object {
        lopdf::Object::Dictionary(d) => {
            let mut changed = false;
            for (key, value) in d.iter_mut() {
                match value {
                    lopdf::Object::String(s, _) if key.as_slice() == b"URI" && s.starts_with(origin) => {
                        s.drain(..origin.len());
                        changed = true;
                    }
                    v => changed |= relative_uris(v, origin),
                }
            }
            changed
        }
        lopdf::Object::Array(a) => a.iter_mut().fold(false, |c, o| relative_uris(o, origin) | c),
        _ => false,
    }
}

/// A private temporary folder, removed afterwards.
struct WorkDir(PathBuf);

impl WorkDir {
    fn new(key: &str) -> Result<Self> {
        let dir = std::env::temp_dir().join(format!("amrpdf-html-{key}"));
        std::fs::create_dir(&dir)?;
        Ok(WorkDir(dir))
    }
}

impl Drop for WorkDir {
    fn drop(&mut self) {
        // The browser's helper processes can hold files for a moment longer.
        for _ in 0..30 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

struct Shared {
    folder: PathBuf,
    /// `http://127.0.0.1:port/key/`
    origin: String,
    page_sent: AtomicBool,
    stop: AtomicBool,
    blocked: Mutex<HashSet<String>>,
}

struct Server {
    port: u16,
    origin: String,
    shared: Arc<Shared>,
}

impl Server {
    fn start(folder: PathBuf, key: &str) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        let port = listener.local_addr()?.port();
        let origin = format!("http://127.0.0.1:{port}/{key}/");
        let shared = Arc::new(Shared { folder, origin: origin.clone(), page_sent: false.into(), stop: false.into(), blocked: Default::default() });
        let s = shared.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                if s.stop.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(stream) = stream {
                    let s = s.clone();
                    std::thread::spawn(move || answer(stream, &s));
                }
            }
        });
        Ok(Server { port, origin, shared })
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        let _ = TcpStream::connect(("127.0.0.1", self.port)); // wake the listener
    }
}

/// Answer one request from the browser.
fn answer(mut stream: TcpStream, s: &Shared) -> Option<()> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?).take(1 << 20);
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let mut length = 0u64;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                length = v.trim().parse().unwrap_or(0);
            }
        }
    }
    let mut parts = first.split_whitespace();
    let (method, url) = (parts.next()?, parts.next()?);
    // Only full addresses count: they show the browser is using us as its proxy.
    let Some(path) = url.strip_prefix(&s.origin) else {
        return reply(&mut stream, "403 Forbidden", "text/plain", b"");
    };
    if method == "POST" && path == "blocked-report" {
        let mut body = String::new();
        reader.take(length).read_to_string(&mut body).ok()?;
        if let (Some(uri), Ok(mut b)) = (blocked_uri(&body), s.blocked.lock()) {
            b.insert(uri);
        }
        return reply(&mut stream, "204 No Content", "text/plain", b"");
    }
    if method != "GET" {
        return reply(&mut stream, "403 Forbidden", "text/plain", b"");
    }
    match read_local(&s.folder, path) {
        Some((file, data)) => {
            s.page_sent.store(true, Ordering::Relaxed);
            let kind = content_type(&file, &data);
            reply_page(&mut stream, "200 OK", &kind, &data)
        }
        None => reply(&mut stream, "404 Not Found", "text/plain", b""),
    }
}

/// A file inside `folder`, never outside it (also not through a link).
fn read_local(folder: &Path, url_path: &str) -> Option<(PathBuf, Vec<u8>)> {
    let path = percent_decode(url_path.split(['?', '#']).next()?)?;
    let file = folder.join(path).canonicalize().ok()?;
    if !file.starts_with(folder) || !file.is_file() {
        return None;
    }
    let data = std::fs::read(&file).ok()?;
    Some((file, data))
}

fn reply(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> Option<()> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).ok()?;
    stream.write_all(body).ok()
}

fn reply_page(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> Option<()> {
    // Only the page's own folder. Scripts may run, but can't read files.
    const POLICY: &str = "default-src 'self' 'unsafe-inline' 'unsafe-eval' data: blob:; connect-src 'none'; object-src 'none'; form-action 'none'; report-uri blocked-report";
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {POLICY}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n",
        body.len()
    )
    .ok()?;
    stream.write_all(body).ok()
}

/// The address in a browser's report about something it refused to load.
fn blocked_uri(report: &str) -> Option<String> {
    let rest = report.split("\"blocked-uri\":\"").nth(1)?;
    let uri = &rest[..rest.find('"')?];
    ["http:", "https:", "ws:", "wss:", "file:"].iter().any(|p| uri.starts_with(p)).then(|| uri.to_string())
}

fn content_type(file: &Path, data: &[u8]) -> String {
    let ext = file.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let kind = match ext.as_str() {
        "html" | "htm" => "text/html",
        "xhtml" => "application/xhtml+xml",
        "css" => "text/css",
        "js" | "mjs" => "text/javascript",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => "application/octet-stream",
    };
    // Pages that don't name their encoding are nearly always UTF-8.
    if kind.starts_with("text/") && std::str::from_utf8(data).is_ok() {
        format!("{kind}; charset=utf-8")
    } else {
        kind.into()
    }
}

fn percent_encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

fn percent_decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' {
            out.push(u8::from_str_radix(std::str::from_utf8(b.get(i + 1..i + 3)?).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_in_the_folder() {
        let dir = std::env::temp_dir().join(format!("amrpdf-html-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("site")).unwrap();
        std::fs::write(dir.join("secret.txt"), "no").unwrap();
        std::fs::write(dir.join("site/a b.css"), "x").unwrap();
        let site = dir.join("site").canonicalize().unwrap();
        assert!(read_local(&site, "a%20b.css?v=2").is_some());
        let outside = dir.canonicalize().unwrap().join("secret.txt");
        for bad in ["../secret.txt", "%2e%2e/secret.txt", "..%5Csecret.txt", "", ".", "%", &percent_encode(&outside.to_string_lossy())] {
            assert!(read_local(&site, bad).is_none(), "{bad}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn reads_reports() {
        assert_eq!(blocked_uri(r#"{"csp-report":{"blocked-uri":"https://a.example/x.png","x":1}}"#).as_deref(), Some("https://a.example/x.png"));
        assert_eq!(blocked_uri(r#"{"csp-report":{"blocked-uri":"inline"}}"#), None);
    }
}
