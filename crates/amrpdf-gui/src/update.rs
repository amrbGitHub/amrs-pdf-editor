//! Finding, checking and installing new versions of the app.
//!
//! This is the only code in the project that uses the internet. It runs only
//! if the user allowed a daily check or pressed "Check for updates". It asks
//! GitHub for the latest release and sends nothing about the user or their
//! documents. A download is used only if its size and SHA-256 match what
//! GitHub lists for the release.

use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const LATEST: &str = "https://api.github.com/repos/amrbGitHub/amrs-pdf-editor/releases/latest";
const DOWNLOADS: &str = "https://github.com/amrbGitHub/amrs-pdf-editor/releases/download/";
pub const PAGE: &str = "https://github.com/amrbGitHub/amrs-pdf-editor/releases/latest";
const MAX_SIZE: u64 = 500 << 20;
const DAY: u64 = 24 * 60 * 60;
const OLD: &str = "amrpdf-old";

/// Where releases come from. Always GitHub, except in tests.
#[derive(Clone)]
pub struct Source {
    latest: String,
    downloads: String,
    https_only: bool,
}

impl Source {
    pub fn github() -> Self {
        #[cfg(feature = "test-updates")]
        if let Ok(base) = std::env::var("AMRPDF_UPDATE_FROM") {
            return Source { latest: format!("{base}latest"), downloads: base, https_only: false };
        }
        Source { latest: LATEST.into(), downloads: DOWNLOADS.into(), https_only: true }
    }

    fn agent(&self) -> ureq::Agent {
        ureq::Agent::config_builder()
            .https_only(self.https_only)
            .user_agent("amrs-pdf-editor")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(30)))
            .timeout_global(Some(Duration::from_secs(30 * 60)))
            .build()
            .into()
    }
}

/// How this copy of the app was installed, which decides how it's updated.
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// By the Windows installer.
    WindowsInstalled,
    /// A folder the user unpacked (Windows or Linux).
    Portable,
    /// The path of the .app.
    MacApp(PathBuf),
    /// A Linux package or a copy built from source: updated from the web page.
    Other,
}

impl Kind {
    pub fn detect() -> Self {
        std::env::current_exe().map(|e| Self::of(&e)).unwrap_or(Kind::Other)
    }

    fn of(exe: &Path) -> Self {
        let Some(dir) = exe.parent() else { return Kind::Other };
        if cfg!(target_os = "macos") {
            let app = dir.parent().and_then(Path::parent);
            return match app {
                Some(a) if dir.ends_with("Contents/MacOS") && a.extension().is_some_and(|e| e == "app") => Kind::MacApp(a.into()),
                _ => Kind::Other,
            };
        }
        if cfg!(windows) && dir.join("amrpdf.ico").is_file() {
            return Kind::WindowsInstalled;
        }
        if dir.join("models").is_dir() && dir.join("licenses").is_dir() {
            return Kind::Portable;
        }
        Kind::Other
    }

    fn file_name(&self, version: &str) -> Option<String> {
        let end = match self {
            Kind::WindowsInstalled => "setup.exe",
            Kind::Portable if cfg!(windows) => "portable.zip",
            Kind::Portable => "linux-x64-portable.tar.gz",
            Kind::MacApp(_) => "macos.dmg",
            Kind::Other => return None,
        };
        Some(format!("AmrsPDFEditor-{version}-{end}"))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Release {
    pub version: String,
    /// The file for this copy of the app, if it can update itself.
    pub file: Option<Asset>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Asset {
    pub name: String,
    pub url: String,
    pub size: u64,
    pub sha256: String,
}

fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let mut p = s.trim_start_matches('v').split('.').map(|n| n.parse().ok());
    let v = (p.next()??, p.next()??, p.next()??);
    p.next().is_none().then_some(v)
}

/// The latest release, if it's newer than `current`.
pub fn check(source: &Source, kind: &Kind, current: &str) -> Result<Option<Release>, String> {
    let text = source
        .agent()
        .get(&source.latest)
        .header("Accept", "application/vnd.github+json")
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(4 << 20).read_to_string())
        .map_err(|e| format!("Couldn't reach GitHub: {e}"))?;
    parse_release(&text, source, kind, current)
}

fn parse_release(text: &str, source: &Source, kind: &Kind, current: &str) -> Result<Option<Release>, String> {
    let odd = || "GitHub's answer about the latest version made no sense.".to_string();
    let json: serde_json::Value = serde_json::from_str(text).map_err(|_| odd())?;
    let tag = json["tag_name"].as_str().ok_or_else(odd)?;
    let (new, now) = (parse_version(tag).ok_or_else(odd)?, parse_version(current).ok_or_else(odd)?);
    if new <= now {
        return Ok(None);
    }
    let version = format!("{}.{}.{}", new.0, new.1, new.2);
    let file = kind.file_name(&version).and_then(|name| {
        let a = json["assets"].as_array()?.iter().find(|a| a["name"] == name.as_str())?;
        let url = a["browser_download_url"].as_str()?;
        let sha256 = a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
        let size = a["size"].as_u64()?;
        let ok = url.starts_with(&source.downloads) && sha256.len() == 64 && (1..=MAX_SIZE).contains(&size);
        ok.then(|| Asset { name, url: url.into(), size, sha256 })
    });
    Ok(Some(Release { version, file }))
}

/// Download into a new private folder and check it. Returns the file.
pub fn download(source: &Source, asset: &Asset, progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    let mut key = [0u8; 8];
    getrandom::fill(&mut key).map_err(|e| e.to_string())?;
    let dir = std::env::temp_dir().join(format!("amrpdf-update-{:016x}", u64::from_le_bytes(key)));
    fs::create_dir(&dir).map_err(|e| format!("Couldn't make a folder for the download: {e}"))?;
    let result = download_to(source, asset, &dir.join(&asset.name), progress);
    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

fn download_to(source: &Source, asset: &Asset, path: &Path, progress: &dyn Fn(u64)) -> Result<PathBuf, String> {
    let response = source.agent().get(&asset.url).call().map_err(|e| format!("The download failed: {e}"))?;
    // One byte more than expected is enough to notice a file that's too long.
    let mut body = response.into_body().into_reader().take(asset.size + 1);
    let mut out = File::create(path).map_err(|e| format!("Couldn't save the download: {e}"))?;
    let (mut hash, mut done, mut buf) = (Sha256::new(), 0u64, vec![0u8; 1 << 16]);
    loop {
        let n = body.read(&mut buf).map_err(|e| format!("The download stopped early: {e}"))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        out.write_all(&buf[..n]).map_err(|e| format!("Couldn't save the download: {e}"))?;
        done += n as u64;
        progress(done);
    }
    out.sync_all().map_err(|e| e.to_string())?;
    let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if done != asset.size || sum != asset.sha256 {
        return Err("The download doesn't match the file GitHub lists, so it was deleted. Nothing was changed.".into());
    }
    Ok(path.into())
}

/// Install a checked download and start the new version. The app must close
/// right after this succeeds.
pub fn install(kind: &Kind, file: &Path) -> Result<(), String> {
    match kind {
        Kind::WindowsInstalled => Command::new(file)
            .args([if cfg!(feature = "test-updates") { "/VERYSILENT" } else { "/SILENT" }, "/SUPPRESSMSGBOXES", "/NORESTART", "/RELAUNCH"])
            .spawn()
            .map(drop)
            .map_err(|e| format!("Couldn't start the installer: {e}")),
        Kind::Portable => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            replace_portable(&exe, file)?;
            Command::new(&exe).spawn().map(drop).map_err(|e| format!("Updated, but the new version didn't start: {e}"))
        }
        Kind::MacApp(app) => {
            replace_mac_app(app, file)?;
            run(Command::new("open").arg("-n").arg(app)).map_err(|e| format!("Updated, but the new version didn't start: {e}"))
        }
        Kind::Other => Err("This copy is updated from the download page.".into()),
    }
}

fn run(c: &mut Command) -> Result<(), String> {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000); // no console window
    let out = c.output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Replace the program's files, leaving the user's `models` folder alone.
/// Everything is put back if a step fails.
fn replace_portable(exe: &Path, archive: &Path) -> Result<(), String> {
    let dir = exe.parent().ok_or("No program folder")?;
    let stage = dir.join(".amrpdf-update");
    let _ = fs::remove_dir_all(&stage);
    fs::create_dir(&stage).map_err(|e| format!("Couldn't write to the app's folder: {e}"))?;
    let result = (|| {
        // Windows 10 and newer include tar, which also opens zip files.
        let tar = if cfg!(windows) { PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32/tar.exe") } else { "tar".into() };
        run(Command::new(tar).arg("-xf").arg(archive).arg("-C").arg(&stage)).map_err(|e| format!("Couldn't unpack the update: {e}"))?;
        let top = fs::read_dir(&stage).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).find(|p| p.is_dir()).ok_or("The update is empty")?;
        let main = if cfg!(windows) { "Amr's PDF Editor.exe" } else { "amrpdf-app" };
        if !top.join(main).is_file() {
            return Err("The update doesn't contain the app".to_string());
        }
        let mut moves = Vec::new();
        for entry in fs::read_dir(&top).map_err(|e| e.to_string())?.flatten() {
            let name = entry.file_name();
            if name == "models" {
                continue;
            }
            // The user may have renamed the program.
            let to = if name == main { exe.to_path_buf() } else { dir.join(&name) };
            moves.push((entry.path(), to));
        }
        swap(&moves)
    })();
    let _ = fs::remove_dir_all(&stage);
    result
}

fn old_name(p: &Path) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(".");
    s.push(OLD);
    s.into()
}

/// Move each `from` to its `to`, keeping what was there as a `.amrpdf-old`
/// file, or change nothing. (A running program can be renamed, not deleted.)
fn swap(moves: &[(PathBuf, PathBuf)]) -> Result<(), String> {
    let mut done: Vec<(&Path, bool)> = Vec::new();
    let mut step = || -> std::io::Result<()> {
        for (from, to) in moves {
            let old = old_name(to);
            remove(&old);
            let had = to.exists();
            if had {
                fs::rename(to, &old)?;
            }
            if let Err(e) = fs::rename(from, to) {
                if had {
                    fs::rename(&old, to)?;
                }
                return Err(e);
            }
            done.push((to, had));
        }
        Ok(())
    };
    let result = step();
    if let Err(e) = result {
        for (to, had) in done.into_iter().rev() {
            remove(to);
            if had {
                let _ = fs::rename(old_name(to), to);
            }
        }
        return Err(format!("Couldn't replace the app's files, so the old version was kept: {e}"));
    }
    Ok(())
}

fn remove(p: &Path) {
    let _ = if p.is_dir() { fs::remove_dir_all(p) } else { fs::remove_file(p) };
}

fn replace_mac_app(app: &Path, dmg: &Path) -> Result<(), String> {
    let folder = app.parent().ok_or("No program folder")?;
    if app.to_string_lossy().contains("/AppTranslocation/") {
        return Err("Move the app to your Applications folder first, then update it.".into());
    }
    let mount = dmg.with_extension("mount");
    fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
    run(Command::new("hdiutil").args(["attach", "-nobrowse", "-readonly", "-mountpoint"]).arg(&mount).arg(dmg)).map_err(|e| format!("Couldn't open the update: {e}"))?;
    let new = folder.join(".amrpdf-update.app");
    remove(&new);
    let result = (|| {
        run(Command::new("ditto").arg(mount.join("Amr's PDF Editor.app")).arg(&new)).map_err(|e| format!("Couldn't copy the update: {e}"))?;
        run(Command::new("codesign").args(["--verify", "--deep", "--strict"]).arg(&new)).map_err(|e| format!("The update is damaged: {e}"))?;
        swap(&[(new.clone(), app.to_path_buf())])
    })();
    let _ = run(Command::new("hdiutil").args(["detach", "-force"]).arg(&mount));
    remove(&new);
    result
}

/// Remove what an earlier update left behind.
pub fn clean_up(kind: &Kind) {
    match kind {
        Kind::Portable => {
            let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) else { return };
            for e in fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path().extension().is_some_and(|x| x == OLD) {
                    remove(&e.path());
                }
            }
        }
        Kind::MacApp(app) => remove(&old_name(app)),
        _ => {}
    }
    for e in fs::read_dir(std::env::temp_dir()).into_iter().flatten().flatten() {
        let old = e.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > DAY);
        if old && e.file_name().to_string_lossy().starts_with("amrpdf-update-") {
            remove(&e.path());
        }
    }
}

/// The few settings the updater remembers, in a small text file.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Settings {
    /// The user's answer to "check automatically?", once given.
    pub automatic: Option<bool>,
    pub last_check: u64,
    pub skip: Option<String>,
}

impl Settings {
    fn parse(text: &str) -> Self {
        let mut s = Settings::default();
        for (k, v) in text.lines().filter_map(|l| l.split_once('=')) {
            match (k.trim(), v.trim()) {
                ("automatic", v) => s.automatic = Some(v == "yes"),
                ("last_check", v) => s.last_check = v.parse().unwrap_or(0),
                ("skip", v) => s.skip = Some(v.into()),
                _ => {}
            }
        }
        s
    }

    fn write(&self) -> String {
        let mut t = String::from("# Update settings of Amr's PDF Editor\n");
        if let Some(a) = self.automatic {
            t += if a { "automatic=yes\n" } else { "automatic=no\n" };
        }
        t += &format!("last_check={}\n", self.last_check);
        if let Some(v) = &self.skip {
            t += &format!("skip={v}\n");
        }
        t
    }

    pub fn load(dir: &Path) -> Self {
        fs::read_to_string(dir.join("updates.txt")).map(|t| Self::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) {
        let _ = fs::write(dir.join("updates.txt"), self.write());
    }

    pub fn due(&self) -> bool {
        let now = now();
        self.automatic == Some(true) && (self.last_check > now || now - self.last_check >= DAY)
    }
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Folder for the settings: next to a portable app, or the user's own.
pub fn settings_dir(kind: &Kind) -> Option<PathBuf> {
    let var = |n: &str| std::env::var_os(n).map(PathBuf::from);
    let usable = |d: PathBuf| (fs::create_dir_all(&d).is_ok() && open_lock(&d).is_some()).then_some(d);
    if *kind == Kind::Portable {
        if let Some(d) = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.join("settings"))).and_then(usable) {
            return Some(d);
        }
    }
    let base = if cfg!(windows) {
        var("APPDATA")?.join("AmrPDF")
    } else if cfg!(target_os = "macos") {
        var("HOME")?.join("Library/Application Support/AmrPDF")
    } else {
        var("XDG_CONFIG_HOME").or_else(|| Some(var("HOME")?.join(".config")))?.join("amrpdf")
    };
    usable(base)
}

fn open_lock(dir: &Path) -> Option<File> {
    File::options().read(true).write(true).create(true).truncate(false).open(dir.join("running.lock")).ok()
}

/// Every open window shares this lock, so an update can tell if it's the last.
pub struct Running(File);

impl Running {
    pub fn new(dir: &Path) -> Option<Self> {
        let f = open_lock(dir)?;
        f.try_lock_shared().ok()?;
        Some(Running(f))
    }

    pub fn only_window(&self) -> bool {
        let _ = self.0.unlock();
        let alone = self.0.try_lock().is_ok();
        if alone {
            let _ = self.0.unlock();
        }
        let _ = self.0.try_lock_shared();
        alone
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("amrpdf-uptest-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    /// Serve fixed answers, one per path.
    fn serve(files: Vec<(&'static str, Vec<u8>)>) -> Source {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut s in l.incoming().flatten() {
                let mut r = BufReader::new(s.try_clone().unwrap());
                let mut first = String::new();
                r.read_line(&mut first).unwrap();
                let mut line = String::from("x");
                while !line.trim().is_empty() {
                    line.clear();
                    r.read_line(&mut line).unwrap();
                }
                let path = first.split(' ').nth(1).unwrap().trim_start_matches('/');
                let (code, body) = files.iter().find(|f| f.0 == path).map(|f| ("200 OK", f.1.as_slice())).unwrap_or(("404 Not Found", b""));
                let _ = write!(s, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = s.write_all(body);
            }
        });
        Source { latest: format!("{base}latest"), downloads: base, https_only: false }
    }

    fn release(source: &Source, kind: &Kind, tag: &str, data: &[u8]) -> String {
        let name = kind.file_name(tag.trim_start_matches('v')).unwrap();
        let sum: String = Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect();
        serde_json::json!({"tag_name": tag, "assets": [{"name": name, "size": data.len(), "digest": format!("sha256:{sum}"), "browser_download_url": format!("{}file", source.downloads)}]}).to_string()
    }

    #[test]
    fn only_newer_versions_from_our_page() {
        let (s, k) = (Source::github(), Kind::WindowsInstalled);
        let new = release(&s, &k, "v0.10.0", b"x");
        assert!(parse_release(&new, &s, &k, "0.9.9").unwrap().unwrap().file.is_some());
        assert_eq!(parse_release(&new, &s, &k, "0.10.0").unwrap(), None);
        assert_eq!(parse_release(&new, &s, &k, "1.0.0").unwrap(), None);
        // Files from elsewhere, or without a fingerprint, are never offered.
        for bad in [new.replace("amrbGitHub", "someone"), new.replace("https://", "http://"), new.replace("sha256:", "md5:")] {
            assert_eq!(parse_release(&bad, &s, &k, "0.9.9").unwrap().unwrap().file, None);
        }
        assert!(parse_release("{}", &s, &k, "0.9.9").is_err());
        assert!(parse_release(&new.replace("v0.10.0", "nightly"), &s, &k, "0.9.9").is_err());
    }

    #[test]
    fn downloads_are_checked() {
        let source = serve(vec![("file", vec![7; 200_000])]);
        let k = Kind::WindowsInstalled;
        let parse = |data: &[u8]| parse_release(&release(&source, &k, "v9.0.0", data), &source, &k, "0.1.0").unwrap().unwrap().file.unwrap();
        let path = download(&source, &parse(&vec![7; 200_000]), &|_| {}).unwrap();
        assert_eq!(fs::read(&path).unwrap().len(), 200_000);
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        // Changed, too long and too short.
        for expected in [vec![8; 200_000], vec![7; 199_999], vec![7; 200_001]] {
            assert!(download(&source, &parse(&expected), &|_| {}).unwrap_err().contains("doesn't match"));
        }
    }

    /// Uses the internet: `cargo test -p amrpdf-gui real_release -- --ignored`
    #[test]
    #[ignore]
    fn real_release_downloads() {
        let s = Source::github();
        let new = check(&s, &Kind::Portable, "0.1.0").unwrap().expect("a newer release");
        let path = download(&s, &new.file.expect("a file for this system"), &|_| {}).unwrap();
        println!("got {} {}", new.version, path.display());
        fs::remove_dir_all(path.parent().unwrap()).unwrap();
        assert_eq!(check(&s, &Kind::Portable, &new.version).unwrap(), None);
    }

    #[test]
    fn offline_is_an_error_not_a_hang() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let s = Source { latest: format!("http://127.0.0.1:{port}/latest"), downloads: String::new(), https_only: false };
        assert!(check(&s, &Kind::Other, "0.1.0").is_err());
    }

    #[test]
    fn github_must_use_https() {
        let mut s = serve(vec![("latest", b"{}".to_vec())]);
        s.https_only = true;
        assert!(check(&s, &Kind::Other, "0.1.0").unwrap_err().contains("Couldn't reach"));
    }

    #[test]
    fn portable_files_are_replaced() {
        let d = folder("portable");
        let main = if cfg!(windows) { "Amr's PDF Editor.exe" } else { "amrpdf-app" };
        let pack = d.join("pack/AmrsPDFEditor-9");
        fs::create_dir_all(pack.join("models")).unwrap();
        fs::create_dir_all(pack.join("licenses")).unwrap();
        for (f, t) in [(main, "new app"), ("models/README.txt", "new"), ("licenses/a.txt", "new licence")] {
            fs::write(pack.join(f), t).unwrap();
        }
        let zip = d.join(if cfg!(windows) { "u.zip" } else { "u.tar.gz" });
        let tar = if cfg!(windows) { "C:\\Windows\\System32\\tar.exe" } else { "tar" };
        run(Command::new(tar).arg("-acf").arg(&zip).arg("-C").arg(d.join("pack")).arg("AmrsPDFEditor-9")).unwrap();
        // Installed under a different name, with the user's own model.
        let app = d.join("app");
        fs::create_dir_all(app.join("models")).unwrap();
        fs::create_dir_all(app.join("licenses")).unwrap();
        fs::write(app.join("My PDF.exe"), "old app").unwrap();
        fs::write(app.join("models/mine.rten"), "mine").unwrap();
        fs::write(app.join("licenses/a.txt"), "old").unwrap();
        replace_portable(&app.join("My PDF.exe"), &zip).unwrap();
        let read = |f: &str| fs::read_to_string(app.join(f)).unwrap();
        assert_eq!((read("My PDF.exe"), read("models/mine.rten"), read("licenses/a.txt")), ("new app".into(), "mine".into(), "new licence".into()));
        assert!(!app.join("models/README.txt").exists() && !app.join(".amrpdf-update").exists());
        // A broken archive changes nothing.
        fs::write(&zip, "junk").unwrap();
        assert!(replace_portable(&app.join("My PDF.exe"), &zip).is_err());
        assert_eq!(read("My PDF.exe"), "new app");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn failed_swap_is_undone() {
        let d = folder("swap");
        for (f, t) in [("a", "old a"), ("b", "old b"), ("a2", "new a")] {
            fs::write(d.join(f), t).unwrap();
        }
        let r = swap(&[(d.join("a2"), d.join("a")), (d.join("missing"), d.join("b"))]);
        assert!(r.is_err());
        assert_eq!(fs::read_to_string(d.join("a")).unwrap(), "old a");
        assert_eq!(fs::read_to_string(d.join("b")).unwrap(), "old b");
        fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn settings_and_open_windows() {
        let d = folder("settings");
        let s = Settings { automatic: Some(true), last_check: now(), skip: Some("0.5.0".into()) };
        s.save(&d);
        assert_eq!(Settings::load(&d), s);
        assert!(!s.due());
        assert!(Settings { last_check: now() - DAY, ..s.clone() }.due());
        assert!(!Settings::default().due(), "never checks before the user agrees");
        let one = Running::new(&d).unwrap();
        assert!(one.only_window());
        let two = Running::new(&d).unwrap();
        assert!(!one.only_window());
        drop(two);
        assert!(one.only_window());
        drop(one);
        fs::remove_dir_all(&d).unwrap();
    }
}
