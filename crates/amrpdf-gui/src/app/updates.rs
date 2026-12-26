//! The update card: asks once about automatic checks, says when there's a new
//! version, and installs it.

use super::App;
use crate::theme;
use crate::update::{self, Asset, Kind, Release, Running, Settings, Source};
use eframe::egui::{self, RichText, Vec2};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Default)]
enum State {
    #[default]
    Idle,
    Asking,
    /// `true` if the user asked, so they hear about "no updates" and errors.
    Checking(mpsc::Receiver<Result<Option<Release>, String>>, bool),
    Newest,
    Found(Release),
    Downloading(Release, Asset, Arc<AtomicU64>, mpsc::Receiver<Result<PathBuf, String>>),
    Ready(Release, PathBuf),
    Failed(String),
}

pub(super) struct Updates {
    state: State,
    kind: Kind,
    settings: Settings,
    dir: Option<PathBuf>,
    running: Option<Running>,
}

enum Click {
    Allow(bool),
    Download,
    Install,
    Skip,
    Retry,
    Page,
    Close,
}

impl Updates {
    /// No checks, no settings: for tests and screenshots.
    pub(super) fn off() -> Self {
        let mut state = State::Idle;
        match std::env::var("AMRPDF_UPDATE_DEMO").as_deref() {
            Ok("ask") => state = State::Asking,
            Ok(version) => state = State::Found(Release { version: version.into(), file: Some(Asset { size: 41_000_000, ..Default::default() }) }),
            _ => {}
        }
        Updates { state, kind: Kind::Other, settings: Settings::default(), dir: None, running: None }
    }

    pub(super) fn start() -> Self {
        let kind = Kind::detect();
        let dir = update::settings_dir(&kind);
        let settings = dir.as_deref().map(Settings::load).unwrap_or_default();
        let running = dir.as_deref().and_then(Running::new);
        let k = kind.clone();
        std::thread::spawn(move || update::clean_up(&k));
        let mut u = Updates { state: State::Idle, kind, settings, dir, running };
        if u.settings.due() || cfg!(feature = "test-updates") {
            u.check(false);
        } else if u.settings.automatic.is_none() && u.dir.is_some() {
            u.state = State::Asking;
        }
        u
    }

    pub(super) fn check(&mut self, asked: bool) {
        if matches!(self.state, State::Checking(..) | State::Downloading(..) | State::Ready(..)) {
            return;
        }
        let (tx, rx) = mpsc::channel();
        let kind = self.kind.clone();
        std::thread::spawn(move || {
            let _ = tx.send(update::check(&Source::github(), &kind, VERSION));
        });
        self.state = State::Checking(rx, asked);
    }

    pub(super) fn automatic(&self) -> bool {
        self.settings.automatic == Some(true)
    }

    pub(super) fn set_automatic(&mut self, on: bool) {
        self.settings.automatic = Some(on);
        self.save();
        if matches!(self.state, State::Asking) {
            self.state = State::Idle;
        }
    }

    fn save(&self) {
        if let Some(d) = &self.dir {
            self.settings.save(d);
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let gone = "The update stopped unexpectedly.";
        let next = match &self.state {
            State::Checking(rx, asked) => match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                r => {
                    let asked = *asked;
                    let r = r.unwrap_or_else(|_| Err(gone.into()));
                    if r.is_ok() {
                        self.settings.last_check = update::now();
                        self.save();
                    }
                    Some(match r {
                        Ok(Some(new)) if asked || self.settings.skip.as_ref() != Some(&new.version) => State::Found(new),
                        Ok(_) if asked => State::Newest,
                        Err(e) if asked => State::Failed(e),
                        // A check in the background fails quietly, e.g. offline.
                        _ => State::Idle,
                    })
                }
            },
            State::Downloading(new, _, _, rx) => match rx.try_recv() {
                Err(mpsc::TryRecvError::Empty) => None,
                r => Some(match r.unwrap_or_else(|_| Err(gone.into())) {
                    Ok(path) => State::Ready(new.clone(), path),
                    Err(e) => State::Failed(e),
                }),
            },
            _ => None,
        };
        if let Some(s) = next {
            self.state = s;
        }
        if matches!(self.state, State::Checking(..) | State::Downloading(..)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
    }

    fn download(&mut self) {
        let State::Found(new) = &self.state else { return };
        let Some(file) = new.file.clone() else { return };
        let done = Arc::new(AtomicU64::new(0));
        let (tx, rx) = mpsc::channel();
        let (d, f) = (done.clone(), file.clone());
        std::thread::spawn(move || {
            let _ = tx.send(update::download(&Source::github(), &f, &|n| d.store(n, Ordering::Relaxed)));
        });
        self.state = State::Downloading(new.clone(), file, done, rx);
    }
}

impl App {
    /// The card at the bottom of the window. Draws nothing most of the time.
    pub(super) fn update_card(&mut self, ctx: &egui::Context) {
        self.updates.poll(ctx);
        let unsaved = self.doc.as_ref().is_some_and(|d| d.dirty) || !self.changed_form_values().is_empty();
        let u = &self.updates;
        if matches!(u.state, State::Idle) {
            return;
        }
        // In a corner of the home screen, clear of its buttons.
        let corner = if self.doc.is_some() { (egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -58.0)) } else { (egui::Align2::RIGHT_BOTTOM, Vec2::new(-30.0, -58.0)) };
        let mut click = None;
        egui::Area::new(egui::Id::unique("update-card")).order(egui::Order::Middle).anchor(corner.0, corner.1).show(ctx, |ui| {
            let p = theme::pal(ui);
            theme::card(p).inner_margin(16).show(ui, |ui| {
                ui.set_width(430.0);
                let title = |ui: &mut egui::Ui, t: &str| ui.label(RichText::new(t).font(theme::bold(18.0)));
                let mut buttons = |ui: &mut egui::Ui, list: &mut Vec<(&str, bool, Click)>| {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        for (i, (text, enabled, c)) in list.drain(..).enumerate() {
                            let mut b = egui::Button::new(RichText::new(text).color(if i == 0 { p.primary_fg } else { p.text }));
                            if i == 0 {
                                b = b.fill(p.primary_bg);
                            }
                            if ui.add_enabled(enabled, b).clicked() {
                                click = Some(c);
                            }
                        }
                    });
                };
                match &u.state {
                    State::Idle => {}
                    State::Asking => {
                        title(ui, "Check for updates automatically?");
                        ui.label("Once a day, the app would ask GitHub if there's a new version. It sends nothing about you or your documents, but GitHub sees your IP address, as any website does.");
                        buttons(ui, &mut vec![("Yes, check daily", true, Click::Allow(true)), ("No, stay offline", true, Click::Allow(false))]);
                    }
                    State::Checking(_, false) => {}
                    State::Checking(_, true) => {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label("Checking for updates…");
                        });
                    }
                    State::Newest => {
                        title(ui, "You have the newest version");
                        ui.label(format!("Version {VERSION}"));
                        buttons(ui, &mut vec![("OK", true, Click::Close)]);
                    }
                    State::Found(new) => {
                        title(ui, &format!("Version {} is available", new.version));
                        match &new.file {
                            Some(f) => ui.label(format!("You have {VERSION}. The update is {:.0} MB.", f.size as f64 / 1e6)),
                            None => ui.label(format!("You have {VERSION}. Get the new version from the download page.")),
                        };
                        let first = if new.file.is_some() { ("Update now", true, Click::Download) } else { ("Open download page", true, Click::Page) };
                        let mut list = vec![first];
                        if new.file.is_some() {
                            list.push(("What's new", true, Click::Page));
                        }
                        list.push(("Later", true, Click::Close));
                        list.push(("Skip this version", true, Click::Skip));
                        buttons(ui, &mut list);
                    }
                    State::Downloading(new, file, done, _) => {
                        title(ui, &format!("Downloading version {}", new.version));
                        let part = done.load(Ordering::Relaxed) as f32 / file.size as f32;
                        ui.add(egui::ProgressBar::new(part).show_percentage());
                        ui.label(RichText::new("You can keep working.").small().weak());
                    }
                    State::Ready(new, _) => {
                        title(ui, &format!("Version {} is ready", new.version));
                        let alone = u.running.as_ref().is_none_or(Running::only_window);
                        ui.label(if unsaved {
                            "Save your document first. The app closes to update, then opens again."
                        } else if !alone {
                            "Close the app's other windows first, so no work in them is lost."
                        } else {
                            "The app closes to update, then opens again."
                        });
                        if !alone {
                            ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                        }
                        buttons(ui, &mut vec![("Restart and update", !unsaved && alone, Click::Install), ("Not now", true, Click::Close)]);
                    }
                    State::Failed(e) => {
                        title(ui, "The update didn't work");
                        ui.label(e);
                        buttons(ui, &mut vec![("Try again", true, Click::Retry), ("Open download page", true, Click::Page), ("Close", true, Click::Close)]);
                    }
                }
            });
        });
        #[cfg(feature = "test-updates")]
        if std::env::var_os("AMRPDF_UPDATE_AUTO").is_some() {
            match &u.state {
                State::Found(_) => click = Some(Click::Download),
                State::Ready(..) => click = Some(Click::Install),
                State::Failed(e) => {
                    eprintln!("update failed: {e}");
                    std::process::exit(3);
                }
                _ => {}
            }
        }
        let u = &mut self.updates;
        match click {
            None => {}
            Some(Click::Allow(on)) => {
                u.set_automatic(on);
                if on {
                    u.check(false);
                }
            }
            Some(Click::Download) => u.download(),
            Some(Click::Skip) => {
                if let State::Found(new) = &u.state {
                    u.settings.skip = Some(new.version.clone());
                }
                u.save();
                u.state = State::Idle;
            }
            Some(Click::Retry) => {
                u.state = State::Idle;
                u.check(true);
            }
            Some(Click::Page) => ctx.open_url(egui::OpenUrl::new_tab(update::PAGE)),
            Some(Click::Close) => u.state = State::Idle,
            Some(Click::Install) => {
                // Leaving `Ready` first means a double click can't install twice.
                let State::Ready(_, path) = std::mem::take(&mut u.state) else { return };
                match update::install(&u.kind, &path) {
                    Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Err(e) => u.state = State::Failed(e),
                }
            }
        }
    }
}
