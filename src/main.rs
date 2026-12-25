#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod converter;
mod files;
mod libreoffice;
mod merger;

use eframe::egui;

fn main() -> eframe::Result {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("LiteMerge - PDF & PPTX Merger")
        .with_inner_size([640.0, 700.0])
        .with_min_inner_size([500.0, 540.0])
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
