//! Screenshot mode, used to make the README images:
//!
//! ```text
//! AMRPDF_SCREENSHOT=out.png AMRPDF_TOOL="Fill & Sign" AMRPDF_THEME=light amrpdf-app file.pdf
//! ```
//!
//! The app opens, waits for the pages to render, saves a PNG of the window
//! and quits. With `AMRPDF_FIND=1` it first runs "Find private info". Nothing happens unless `AMRPDF_SCREENSHOT` is set.

use eframe::egui;
use std::path::PathBuf;

pub struct Shot {
    path: PathBuf,
    frames: u32,
}

impl Shot {
    pub fn from_env() -> Option<Self> {
        Some(Shot { path: std::env::var_os("AMRPDF_SCREENSHOT")?.into(), frames: 0 })
    }

    pub fn tool() -> Option<String> {
        std::env::var("AMRPDF_TOOL").ok()
    }

    pub fn theme() -> Option<egui::Theme> {
        match std::env::var("AMRPDF_THEME").ok()?.as_str() {
            "light" => Some(egui::Theme::Light),
            "dark" => Some(egui::Theme::Dark),
            _ => None,
        }
    }

    pub fn find_private_info() -> bool {
        std::env::var_os("AMRPDF_FIND").is_some()
    }

    pub fn frames_seen(&self) -> u32 {
        self.frames
    }

    /// Call once per frame.
    pub fn tick(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 1 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1440.0, 900.0)));
        }
        if self.frames == 60 {
            let path = self.path.clone();
            let ctx2 = ctx.clone();
            ctx.request_screenshot(move |img| {
                let [w, h] = img.resolution();
                let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
                match image::RgbaImage::from_raw(w as u32, h as u32, rgba).map(|i| i.save(&path)) {
                    Some(Ok(())) => eprintln!("saved {}", path.display()),
                    other => eprintln!("could not save screenshot: {other:?}"),
                }
                ctx2.send_viewport_cmd(egui::ViewportCommand::Close);
                ctx2.request_repaint();
            });
        }
    }
}
