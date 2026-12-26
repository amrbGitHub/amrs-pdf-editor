//! Amr's PDF Editor desktop app.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod icons;
mod theme;
mod update;
mod util;

fn main() -> eframe::Result {
    let initial = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    let mut viewport = eframe::egui::ViewportBuilder::default();
    // `AMRPDF_WINDOW_POS=x,y` opens the window at a given screen position
    // (used to keep test windows on a particular monitor).
    if let Some((x, y)) = std::env::var("AMRPDF_WINDOW_POS").ok().and_then(|v| {
        let (x, y) = v.split_once(',')?;
        Some((x.trim().parse::<f32>().ok()?, y.trim().parse::<f32>().ok()?))
    }) {
        viewport = viewport.with_position([x, y]);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Amr's PDF Editor")
            .with_app_id("amrpdf") // matches amrpdf.desktop on Linux
            .with_inner_size([1280.0, 860.0])
            .with_min_inner_size([720.0, 480.0])
            .with_decorations(false)
            .with_drag_and_drop(true)
            .with_icon(std::sync::Arc::new(theme::window_icon())),
        ..Default::default()
    };
    eframe::run_native("Amr's PDF Editor", options, Box::new(move |cc| Ok(Box::new(app::App::new(cc, initial)))))
}
