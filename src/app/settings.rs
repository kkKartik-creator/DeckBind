use super::LiteMergeApp;
use crate::theme::{AppearanceMode, FONT_BODY, FONT_META, RADIUS_LG, RADIUS_SM};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, Vec2};

impl LiteMergeApp {
    pub(super) fn render_settings_view(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let mut next_appearance: Option<AppearanceMode> = None;
        let mut pick_default_dir = false;
        let mut clear_default_dir = false;

        ui.spacing_mut().item_spacing.y = 14.0;

        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_LG)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new("Appearance")
                        .size(FONT_BODY)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new("Choose the visual theme for the LiteMerge workspace.")
                        .size(FONT_META)
                        .color(p.text_secondary),
                );
                Frame::NONE
                    .fill(p.bg_secondary)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(RADIUS_SM + 1)
                    .inner_margin(Margin::same(3))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let seg_w = ((ui.available_width() - 6.0) / 3.0).max(70.0);
                            for mode in [
                                AppearanceMode::Dark,
                                AppearanceMode::Light,
                                AppearanceMode::System,
                            ] {
                                let selected = self.appearance == mode;
                                let btn = egui::Button::new(
                                    RichText::new(mode.label()).size(FONT_META).strong().color(
                                        if selected {
                                            p.text_primary
                                        } else {
                                            p.text_secondary
                                        },
                                    ),
                                )
                                .fill(if selected {
                                    p.surface_secondary
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::new(
                                    1.0,
                                    if selected {
                                        p.border
                                    } else {
                                        Color32::TRANSPARENT
                                    },
                                ))
                                .corner_radius(RADIUS_SM - 1)
                                .min_size(Vec2::new(seg_w, 30.0));
                                if ui.add(btn).clicked() {
                                    next_appearance = Some(mode);
                                }
                            }
                        });
                    });
            });

        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_LG)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                ui.label(
                    RichText::new("Default output directory")
                        .size(FONT_BODY)
                        .strong()
                        .color(p.text_primary),
                );
                ui.label(
                    RichText::new("Automatically applied when your first document is queued.")
                        .size(FONT_META)
                        .color(p.text_secondary),
                );
                let display = self
                    .default_output_dir
                    .as_ref()
                    .map(|d| d.to_string_lossy().to_string())
                    .unwrap_or_else(|| "Same folder as first document".to_string());
                ui.horizontal(|ui| {
                    Frame::NONE
                        .fill(p.bg_secondary)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(RADIUS_SM)
                        .inner_margin(Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width() - 148.0).max(120.0));
                            ui.add(
                                egui::Label::new(
                                    RichText::new(display)
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                )
                                .truncate(),
                            );
                        });
                    if ui
                        .add_enabled(
                            !self.dialog_busy,
                            egui::Button::new(RichText::new("Browse").size(FONT_META))
                                .min_size(Vec2::new(68.0, 29.0)),
                        )
                        .clicked()
                    {
                        pick_default_dir = true;
                    }
                    if ui
                        .add_enabled(
                            self.default_output_dir.is_some(),
                            egui::Button::new(RichText::new("Reset").size(FONT_META))
                                .min_size(Vec2::new(62.0, 29.0)),
                        )
                        .clicked()
                    {
                        clear_default_dir = true;
                    }
                });
            });

        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_LG)
            .inner_margin(Margin::same(18))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.label(
                    RichText::new("Conversion engine")
                        .size(FONT_BODY)
                        .strong()
                        .color(p.text_primary),
                );
                for (k, v) in [
                    ("PPTX conversion", "Native Rust (office2pdf)"),
                    ("PDF merging", "Pure Rust page merge (lopdf)"),
                    ("PDF preview", "In-process Rust rasterizer (hayro)"),
                    ("File collisions", "Auto-numbered (name (1).pdf)"),
                    ("Processing mode", "100% offline, local only"),
                ] {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(k).size(FONT_META).color(p.text_muted));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(v).size(FONT_META).color(p.text_secondary));
                        });
                    });
                }
            });

        if let Some(mode) = next_appearance {
            self.set_appearance(ui.ctx(), mode);
        }
        if pick_default_dir {
            self.spawn_folder_picker(ui.ctx(), true);
        }
        if clear_default_dir {
            self.default_output_dir = None;
        }
    }
}
