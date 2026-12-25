use super::LiteMergeApp;
use crate::icons;
use crate::theme::{FONT_BADGE, FONT_BODY, FONT_META, FONT_TITLE, RADIUS_LG};
use crate::wireframe;
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2, vec2};

impl LiteMergeApp {
    pub(super) fn render_about_view(&self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.spacing_mut().item_spacing.y = 14.0;

        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_LG)
            .inner_margin(Margin::symmetric(24, 34))
            .show(ui, |ui| {
                wireframe::paint_brand_showcase(
                    ui.painter(),
                    ui.max_rect().expand2(vec2(24.0, 34.0)),
                    p,
                );
                ui.vertical_centered(|ui| {
                    let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    icons::paint_logo(ui.painter(), logo_r, p);
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new("LiteMerge")
                            .size(FONT_TITLE + 2.0)
                            .strong()
                            .color(p.text_primary),
                    );
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Precision in Every Merge.")
                            .size(FONT_BODY)
                            .color(p.text_secondary),
                    );
                    ui.add_space(8.0);
                    Frame::NONE
                        .fill(p.bg_secondary)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(10)
                        .inner_margin(Margin::symmetric(10, 3))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(concat!("Version ", env!("CARGO_PKG_VERSION")))
                                    .size(FONT_BADGE)
                                    .color(p.text_muted),
                            );
                        });
                });
            });

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let col_w = ((ui.available_width() - 12.0) * 0.5).max(180.0);

            ui.allocate_ui(vec2(col_w, 0.0), |ui| {
                Frame::NONE
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(RADIUS_LG)
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_width(col_w - 32.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(
                            RichText::new("Architecture")
                                .size(FONT_BODY)
                                .strong()
                                .color(p.text_primary),
                        );
                        for line in [
                            "Pure Rust native desktop app",
                            "Zero external Office or WebView2",
                            "Local offline processing only",
                            "Automatic temporary cleanup",
                        ] {
                            ui.label(
                                RichText::new(format!("·  {line}"))
                                    .size(FONT_META)
                                    .color(p.text_secondary),
                            );
                        }
                    });
            });

            ui.allocate_ui(vec2(col_w, 0.0), |ui| {
                Frame::NONE
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(RADIUS_LG)
                    .inner_margin(Margin::same(16))
                    .show(ui, |ui| {
                        ui.set_min_width(col_w - 32.0);
                        ui.spacing_mut().item_spacing.y = 6.0;
                        ui.label(
                            RichText::new("Keyboard shortcuts")
                                .size(FONT_BODY)
                                .strong()
                                .color(p.text_primary),
                        );
                        for (k, v) in [
                            ("Ctrl+O", "Add files"),
                            ("Ctrl+Enter", "Merge documents"),
                            ("Ctrl+,", "Settings"),
                            ("← / →", "Preview page nav"),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(k)
                                        .size(FONT_META)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        RichText::new(v).size(FONT_META).color(p.text_secondary),
                                    );
                                });
                            });
                        }
                    });
            });
        });
    }
}
