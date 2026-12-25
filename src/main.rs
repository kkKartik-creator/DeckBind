#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod converter;
mod files;
mod icons;
mod merger;
mod preview;
mod queue;
mod theme;
mod wireframe;

use eframe::egui;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LiteMerge — Precision in Every Merge")
        .with_inner_size([920.0, 740.0])
        .with_min_inner_size([620.0, 600.0])
        .with_drag_and_drop(true);

    if let Ok(icon) = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")) {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "LiteMerge",
        options,
        Box::new(|cc| Ok(Box::new(app::LiteMergeApp::new(cc)))),
    )
}
