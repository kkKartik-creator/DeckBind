use super::{EngineStatus, LiteMergeApp, ResultPanel};
use crate::files::{open_containing_folder, open_file_in_os};
use crate::icons;
use crate::queue::{MIN_VISIBLE_ROWS_HEIGHT, QueueAction, render_document_queue};
use crate::theme::{
    FONT_BODY, FONT_LABEL, FONT_META, FONT_MICRO, FONT_TITLE, RADIUS_LG, RADIUS_MD, RADIUS_SM,
};
use crate::wireframe;
use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, FontId, Frame, Layout, Margin, Rect, RichText,
    Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use std::sync::atomic::Ordering;

impl LiteMergeApp {
    pub(super) fn render_workspace_view(&mut self, ui: &mut egui::Ui, is_hovering_files: bool) {
        let p = self.palette;
        ui.spacing_mut().item_spacing.y = 14.0;

        self.render_workflow_steps(ui);
        self.render_upload_area(ui, is_hovering_files && !self.is_merging);

        let q_action = render_document_queue(
            ui,
            &mut self.queue,
            &mut self.drag_state,
            p,
            MIN_VISIBLE_ROWS_HEIGHT,
            self.is_merging,
            is_hovering_files,
        );
        match q_action {
            QueueAction::AddFiles => self.spawn_file_picker(ui.ctx()),
            QueueAction::ClearAll => {
                self.result_panel = None;
                self.last_warnings.clear();
                self.engine_status = EngineStatus::Ready;
                self.progress = 0.0;
                self.progress_step.clear();
            }
            QueueAction::Reordered | QueueAction::Removed => {
                if self.queue.is_empty() {
                    self.engine_status = EngineStatus::Ready;
                }
            }
            QueueAction::PreviewPdf { path, name } => {
                let (request_id, path, page_index) = self.preview.open(path, name);
                self.spawn_pdf_render(ui.ctx(), request_id, path, page_index);
            }
            QueueAction::None => {}
        }

        self.render_output_and_merge(ui);

        if self.is_merging {
            self.render_processing_panel(ui);
        } else if self.result_panel.is_some() {
            self.render_result_panel(ui);
        }
    }

    fn render_workflow_steps(&self, ui: &mut egui::Ui) {
        let p = self.palette;
        let step =
            if self.is_merging || matches!(self.result_panel, Some(ResultPanel::Success { .. })) {
                2
            } else if !self.queue.is_empty() {
                1
            } else {
                0
            };

        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            for (idx, (num, label)) in [("01", "Upload"), ("02", "Arrange"), ("03", "Merge")]
                .iter()
                .enumerate()
            {
                let active = idx == step;
                let completed = idx < step;
                let num_color = if active {
                    p.text_primary
                } else if completed {
                    p.success
                } else {
                    p.text_muted
                };
                let lbl_color = if active { p.text_primary } else { p.text_muted };

                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(
                        RichText::new(*num)
                            .size(FONT_MICRO)
                            .strong()
                            .color(num_color),
                    );
                    ui.label(RichText::new(*label).size(FONT_META - 0.5).color(lbl_color));
                });

                if idx < 2 {
                    let (line_r, _) = ui.allocate_exact_size(vec2(22.0, 8.0), Sense::hover());
                    ui.painter().line_segment(
                        [
                            pos2(line_r.left(), line_r.center().y),
                            pos2(line_r.right(), line_r.center().y),
                        ],
                        Stroke::new(1.0, p.border),
                    );
                }
            }
        });
    }

    fn render_upload_area(&mut self, ui: &mut egui::Ui, is_hovering_files: bool) {
        let p = self.palette;
        let is_empty = self.queue.is_empty();
        let bg = if is_hovering_files {
            p.surface_secondary
        } else {
            p.surface
        };
        let border = if is_hovering_files {
            p.accent
        } else {
            p.border
        };

        if is_empty {
            Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(
                    if is_hovering_files { 1.4 } else { 1.0 },
                    border,
                ))
                .corner_radius(RADIUS_LG)
                .inner_margin(Margin::symmetric(24, 38))
                .show(ui, |ui| {
                    wireframe::paint_upload_convergence(
                        ui.painter(),
                        ui.max_rect().expand2(vec2(24.0, 38.0)),
                        p,
                        is_hovering_files,
                    );

                    ui.vertical_centered(|ui| {
                        let (icon_tile, _) =
                            ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                        ui.painter().rect_filled(
                            icon_tile,
                            CornerRadius::same(RADIUS_MD + 2),
                            if is_hovering_files {
                                p.accent_subtle
                            } else {
                                p.surface_secondary
                            },
                        );
                        ui.painter().rect_stroke(
                            icon_tile,
                            CornerRadius::same(RADIUS_MD + 2),
                            Stroke::new(1.0, border),
                            StrokeKind::Inside,
                        );
                        icons::paint_upload(
                            ui.painter(),
                            icon_tile,
                            if is_hovering_files {
                                p.accent
                            } else {
                                p.text_primary
                            },
                        );

                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(if is_hovering_files {
                                "Drop files to add to queue"
                            } else {
                                "Bring your documents together"
                            })
                            .size(FONT_TITLE)
                            .strong()
                            .color(p.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Drop PDF and PowerPoint files here to create one PDF.")
                                .size(FONT_BODY)
                                .color(p.text_secondary),
                        );

                        ui.add_space(16.0);
                        let browse_btn = egui::Button::new(
                            RichText::new("Browse Files")
                                .size(FONT_LABEL)
                                .strong()
                                .color(p.accent_text),
                        )
                        .fill(p.accent)
                        .stroke(Stroke::NONE)
                        .corner_radius(RADIUS_SM)
                        .min_size(Vec2::new(128.0, 33.0));

                        if ui
                            .add_enabled(!self.is_merging && !self.dialog_busy, browse_btn)
                            .on_hover_text("Select PDF or PPTX files (Ctrl+O)")
                            .clicked()
                        {
                            self.spawn_file_picker(ui.ctx());
                        }

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            let badge_group_w = 148.0;
                            let pad = ((ui.available_width() - badge_group_w) * 0.5).max(0.0);
                            ui.add_space(pad);
                            ui.label(
                                RichText::new("Supports")
                                    .size(FONT_META - 0.5)
                                    .color(p.text_muted),
                            );
                            for (label, fg, bg_c, bd_c) in [
                                ("PDF", p.pdf_fg, p.pdf_bg, p.pdf_border),
                                ("PPTX", p.pptx_fg, p.pptx_bg, p.pptx_border),
                            ] {
                                Frame::NONE
                                    .fill(bg_c)
                                    .stroke(Stroke::new(1.0, bd_c))
                                    .corner_radius(4)
                                    .inner_margin(Margin::symmetric(6, 1))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(label)
                                                .size(FONT_MICRO)
                                                .strong()
                                                .color(fg),
                                        );
                                    });
                            }
                        });
                    });
                });
        } else {
            Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(
                    if is_hovering_files { 1.4 } else { 1.0 },
                    border,
                ))
                .corner_radius(RADIUS_MD)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        icons::paint_upload(
                            ui.painter(),
                            icon_rect,
                            if is_hovering_files {
                                p.accent
                            } else {
                                p.text_secondary
                            },
                        );
                        ui.label(
                            RichText::new(if is_hovering_files {
                                "Release to append files to queue"
                            } else {
                                "Drop PDF or PPTX files here to add more"
                            })
                            .size(FONT_META)
                            .color(if is_hovering_files {
                                p.text_primary
                            } else {
                                p.text_secondary
                            }),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let browse_btn = egui::Button::new(
                                RichText::new("Browse Files")
                                    .size(FONT_META)
                                    .color(p.text_primary),
                            )
                            .fill(p.surface_secondary)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(RADIUS_SM)
                            .min_size(Vec2::new(92.0, 24.0));
                            if ui
                                .add_enabled(!self.is_merging && !self.dialog_busy, browse_btn)
                                .clicked()
                            {
                                self.spawn_file_picker(ui.ctx());
                            }
                        });
                    });
                });
        }
    }

    fn render_output_and_merge(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;

        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_LG)
            .inner_margin(Margin::symmetric(14, 12))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;

                let avail_w = ui.available_width();
                let narrow = avail_w < 520.0;

                if narrow {
                    self.render_filename_field(ui, avail_w);
                    self.render_folder_field(ui, avail_w);
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let name_w = (avail_w * 0.38).clamp(155.0, 250.0);
                        let folder_w = (avail_w - name_w - 12.0).max(160.0);

                        ui.allocate_ui(Vec2::new(name_w, 0.0), |ui| {
                            self.render_filename_field(ui, name_w);
                        });
                        ui.allocate_ui(Vec2::new(folder_w, 0.0), |ui| {
                            self.render_folder_field(ui, folder_w);
                        });
                    });
                }

                let (sep, _) =
                    ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
                ui.painter().rect_filled(sep, 0, p.border_subtle);

                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Output format:")
                            .size(FONT_META - 0.5)
                            .color(p.text_muted),
                    );
                    Frame::NONE
                        .fill(p.pdf_bg)
                        .stroke(Stroke::new(1.0, p.pdf_border))
                        .corner_radius(4)
                        .inner_margin(Margin::symmetric(5, 1))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new("PDF")
                                    .size(FONT_MICRO)
                                    .strong()
                                    .color(p.pdf_fg),
                            );
                        });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let enabled = self.can_merge();
                        let btn_w = 176.0;
                        let btn_h = 34.0;
                        let (rect, resp) = ui.allocate_exact_size(
                            Vec2::new(btn_w, btn_h),
                            if enabled {
                                Sense::click()
                            } else {
                                Sense::hover()
                            },
                        );

                        let hovered = enabled && resp.hovered();
                        let pressed = enabled && resp.is_pointer_button_down_on();
                        let fill = if self.is_merging {
                            p.accent.gamma_multiply(0.85)
                        } else if !enabled {
                            p.surface_secondary
                        } else if pressed {
                            p.accent.gamma_multiply(0.92)
                        } else if hovered {
                            p.accent_hover
                        } else {
                            p.accent
                        };
                        let fg = if enabled || self.is_merging {
                            p.accent_text
                        } else {
                            p.text_muted
                        };

                        ui.painter()
                            .rect_filled(rect, CornerRadius::same(RADIUS_SM + 1), fill);
                        if !enabled && !self.is_merging {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(RADIUS_SM + 1),
                                Stroke::new(1.0, p.border),
                                StrokeKind::Inside,
                            );
                        }

                        if self.is_merging {
                            ui.painter().text(
                                rect.center() + vec2(8.0, 0.0),
                                Align2::CENTER_CENTER,
                                "Merging...",
                                FontId::proportional(FONT_LABEL + 0.5),
                                fg,
                            );
                            let spinner_rect = Rect::from_center_size(
                                pos2(rect.center().x - 36.0, rect.center().y),
                                Vec2::splat(13.0),
                            );
                            ui.put(spinner_rect, egui::Spinner::new().size(12.0).color(fg));
                        } else {
                            icons::paint_merge(
                                ui.painter(),
                                Rect::from_center_size(
                                    pos2(rect.left() + 22.0, rect.center().y),
                                    Vec2::splat(14.0),
                                ),
                                fg,
                            );
                            ui.painter().text(
                                pos2(rect.left() + 36.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                "Merge Documents",
                                FontId::proportional(FONT_LABEL + 0.5),
                                fg,
                            );
                        }

                        if hovered {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }

                        let tip = if self.is_merging {
                            "Merging documents..."
                        } else if self.queue.is_empty() {
                            "Add at least one PDF or PPTX file to merge"
                        } else if self.queue.has_invalid_page_ranges() {
                            "Fix invalid page ranges before merging"
                        } else if self.output_dir.trim().is_empty() {
                            "Choose a destination folder first"
                        } else {
                            "Merge queued documents into one PDF (Ctrl+Enter)"
                        };

                        if resp.on_hover_text(tip).clicked() && enabled {
                            self.start_merge(ui.ctx());
                        }
                    });
                });
            });
    }

    fn render_filename_field(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.palette;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                RichText::new("Output filename")
                    .size(FONT_META - 0.5)
                    .color(p.text_secondary),
            );
            ui.add_enabled(
                !self.is_merging,
                egui::TextEdit::singleline(&mut self.output_filename)
                    .hint_text("merged_document.pdf")
                    .desired_width(width)
                    .margin(Margin::symmetric(9, 6)),
            );
        });
    }

    fn render_folder_field(&mut self, ui: &mut egui::Ui, width: f32) {
        let p = self.palette;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.label(
                RichText::new("Destination folder")
                    .size(FONT_META - 0.5)
                    .color(p.text_secondary),
            );
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let browse_w = 80.0;
                let input_w = (width - browse_w - 6.0).max(80.0);
                ui.add_enabled(
                    !self.is_merging,
                    egui::TextEdit::singleline(&mut self.output_dir)
                        .hint_text("Choose folder...")
                        .desired_width(input_w)
                        .margin(Margin::symmetric(9, 6)),
                );

                let enabled = !self.is_merging && !self.dialog_busy;
                let (rect, resp) = ui.allocate_exact_size(
                    Vec2::new(browse_w, 29.0),
                    if enabled {
                        Sense::click()
                    } else {
                        Sense::hover()
                    },
                );
                let hov = enabled && resp.hovered();
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::same(RADIUS_SM),
                    if hov {
                        p.surface_hover
                    } else {
                        p.surface_secondary
                    },
                );
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(RADIUS_SM),
                    Stroke::new(1.0, if hov { p.text_muted } else { p.border }),
                    StrokeKind::Inside,
                );
                let fg = if enabled {
                    p.text_primary
                } else {
                    p.text_muted
                };
                icons::paint_folder(
                    ui.painter(),
                    Rect::from_center_size(
                        pos2(rect.left() + 14.0, rect.center().y),
                        Vec2::splat(13.0),
                    ),
                    fg,
                );
                ui.painter().text(
                    pos2(rect.left() + 26.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    "Browse",
                    FontId::proportional(FONT_META),
                    fg,
                );
                if hov {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
                if resp.on_hover_text("Select destination folder").clicked() && enabled {
                    self.spawn_folder_picker(ui.ctx(), false);
                }
            });
        });
    }

    fn render_processing_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let pct = (self.progress * 100.0).round() as u32;
        let mut request_cancel = false;
        Frame::NONE
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(RADIUS_MD)
            .inner_margin(Margin::symmetric(14, 11))
            .show(ui, |ui| {
                wireframe::paint_processing_mesh(
                    ui.painter(),
                    ui.max_rect().expand2(vec2(14.0, 11.0)),
                    p,
                    self.progress,
                );
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new().size(13.0).color(p.accent));
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.progress_step)
                                .size(FONT_LABEL)
                                .color(p.text_primary),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let cancel_label = if self.cancel_requested {
                            "Cancelling..."
                        } else {
                            "Cancel"
                        };
                        let cancel_btn =
                            egui::Button::new(RichText::new(cancel_label).size(FONT_META).color(
                                if self.cancel_requested {
                                    p.text_muted
                                } else {
                                    p.text_primary
                                },
                            ))
                            .fill(p.surface_secondary)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(RADIUS_SM)
                            .min_size(Vec2::new(72.0, 24.0));
                        if ui
                            .add_enabled(!self.cancel_requested, cancel_btn)
                            .on_hover_text("Cancel after the current step completes")
                            .clicked()
                        {
                            request_cancel = true;
                        }
                        ui.label(
                            RichText::new(format!("{pct}%"))
                                .size(FONT_LABEL)
                                .strong()
                                .color(p.text_primary),
                        );
                    });
                });
                ui.add_space(7.0);
                ui.add(
                    egui::ProgressBar::new(self.progress)
                        .desired_height(5.0)
                        .corner_radius(3)
                        .fill(p.accent)
                        .animate(true),
                );
            });

        if request_cancel {
            if let Some(flag) = &self.cancel_flag {
                flag.store(true, Ordering::Relaxed);
            }
            self.cancel_requested = true;
            self.progress_step = "Cancelling after current step...".to_string();
        }
    }

    fn render_result_panel(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let mut dismiss = false;
        let mut retry = false;
        let mut open_err: Option<String> = None;
        let warnings_expanded = self.warnings_expanded;
        let mut toggle_warnings = false;

        if let Some(panel) = &self.result_panel {
            match panel {
                ResultPanel::Success { summary, doc_count } => {
                    Frame::NONE
                        .fill(p.success_bg)
                        .stroke(Stroke::new(1.0, p.success_border))
                        .corner_radius(RADIUS_LG)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (icon_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(26.0), Sense::hover());
                                icons::paint_check_circle(
                                    ui.painter(),
                                    icon_r,
                                    p.success,
                                    p.success_bg,
                                );

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new("Your PDF is ready.")
                                            .size(FONT_BODY + 0.5)
                                            .strong()
                                            .color(p.text_primary),
                                    );
                                    let out_name = summary
                                        .output_path
                                        .file_name()
                                        .map(|n| n.to_string_lossy().to_string())
                                        .unwrap_or_else(|| {
                                            summary.output_path.display().to_string()
                                        });
                                    let docs_lbl = if *doc_count == 1 {
                                        "1 document".to_string()
                                    } else {
                                        format!("{doc_count} documents")
                                    };
                                    let pages_lbl = if summary.total_pages == 1 {
                                        "1 page".to_string()
                                    } else {
                                        format!("{} pages", summary.total_pages)
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "{out_name}  ·  {docs_lbl}  ·  {pages_lbl}  ·  {}",
                                            summary.file_size_formatted
                                        ))
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;

                                    let (x_r, x_resp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    icons::paint_close(
                                        ui.painter(),
                                        x_r,
                                        if x_resp.hovered() {
                                            p.text_primary
                                        } else {
                                            p.text_muted
                                        },
                                    );
                                    if x_resp.on_hover_text("Dismiss").clicked() {
                                        dismiss = true;
                                    }

                                    let folder_btn = egui::Button::new(
                                        RichText::new("Open Folder")
                                            .size(FONT_META)
                                            .color(p.text_primary),
                                    )
                                    .fill(p.surface)
                                    .stroke(Stroke::new(1.0, p.border))
                                    .corner_radius(RADIUS_SM)
                                    .min_size(Vec2::new(86.0, 26.0));
                                    if ui.add(folder_btn).clicked()
                                        && let Err(e) = open_containing_folder(&summary.output_path)
                                    {
                                        open_err = Some(e);
                                    }

                                    let (pdf_r, pdf_resp) = ui
                                        .allocate_exact_size(Vec2::new(88.0, 26.0), Sense::click());
                                    let hov = pdf_resp.hovered();
                                    ui.painter().rect_filled(
                                        pdf_r,
                                        CornerRadius::same(RADIUS_SM),
                                        if hov { p.accent_hover } else { p.accent },
                                    );
                                    icons::paint_open_external(
                                        ui.painter(),
                                        Rect::from_center_size(
                                            pos2(pdf_r.left() + 14.0, pdf_r.center().y),
                                            Vec2::splat(12.0),
                                        ),
                                        p.accent_text,
                                    );
                                    ui.painter().text(
                                        pos2(pdf_r.left() + 26.0, pdf_r.center().y),
                                        Align2::LEFT_CENTER,
                                        "Open PDF",
                                        FontId::proportional(FONT_META),
                                        p.accent_text,
                                    );
                                    if hov {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    if pdf_resp.clicked()
                                        && let Err(e) = open_file_in_os(&summary.output_path)
                                    {
                                        open_err = Some(e);
                                    }
                                });
                            });

                            if !summary.warnings.is_empty() {
                                ui.add_space(6.0);
                                let w_label = if warnings_expanded {
                                    format!("Hide conversion warnings ({})", summary.warnings.len())
                                } else {
                                    format!("Show conversion warnings ({})", summary.warnings.len())
                                };
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new(w_label)
                                                .size(FONT_META - 0.5)
                                                .color(p.warning),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                                {
                                    toggle_warnings = true;
                                }
                                if warnings_expanded {
                                    Frame::NONE
                                        .fill(p.warning_bg)
                                        .stroke(Stroke::new(1.0, p.warning_border))
                                        .corner_radius(RADIUS_SM)
                                        .inner_margin(Margin::symmetric(10, 8))
                                        .show(ui, |ui| {
                                            for w in &summary.warnings {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(format!("• {w}"))
                                                            .size(FONT_META - 0.5)
                                                            .color(p.warning),
                                                    )
                                                    .wrap(),
                                                );
                                            }
                                        });
                                }
                            }
                        });
                }
                ResultPanel::Cancelled => {
                    Frame::NONE
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(RADIUS_LG)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("Merge cancelled — no output file was created.")
                                        .size(FONT_BODY)
                                        .color(p.text_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (x_r, x_resp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    icons::paint_close(
                                        ui.painter(),
                                        x_r,
                                        if x_resp.hovered() {
                                            p.text_primary
                                        } else {
                                            p.text_muted
                                        },
                                    );
                                    if x_resp.on_hover_text("Dismiss").clicked() {
                                        dismiss = true;
                                    }
                                });
                            });
                        });
                }
                ResultPanel::Error {
                    title,
                    message,
                    can_retry,
                } => {
                    Frame::NONE
                        .fill(p.error_bg)
                        .stroke(Stroke::new(1.0, p.error_border))
                        .corner_radius(RADIUS_LG)
                        .inner_margin(Margin::symmetric(14, 12))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (icon_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                                icons::paint_alert_circle(
                                    ui.painter(),
                                    icon_r,
                                    p.error,
                                    p.error_bg,
                                );

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(
                                        RichText::new(title)
                                            .size(FONT_BODY)
                                            .strong()
                                            .color(p.error),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(message)
                                                .size(FONT_META)
                                                .color(p.text_primary),
                                        )
                                        .wrap(),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let (x_r, x_resp) =
                                        ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                                    icons::paint_close(
                                        ui.painter(),
                                        x_r,
                                        if x_resp.hovered() {
                                            p.text_primary
                                        } else {
                                            p.text_muted
                                        },
                                    );
                                    if x_resp.on_hover_text("Dismiss").clicked() {
                                        dismiss = true;
                                    }
                                    if *can_retry && !self.queue.is_empty() && !self.is_merging {
                                        let retry_btn = egui::Button::new(
                                            RichText::new("Retry")
                                                .size(FONT_META)
                                                .color(p.text_primary),
                                        )
                                        .fill(p.surface)
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(RADIUS_SM);
                                        if ui.add(retry_btn).clicked() {
                                            retry = true;
                                        }
                                    }
                                });
                            });
                        });
                }
            }
        }

        if toggle_warnings {
            self.warnings_expanded = !self.warnings_expanded;
        }
        if dismiss {
            self.result_panel = None;
        } else if let Some(err) = open_err {
            self.result_panel = Some(ResultPanel::Error {
                title: "Unable to open output".to_string(),
                message: err,
                can_retry: false,
            });
        } else if retry {
            self.start_merge(ui.ctx());
        }
    }
}
