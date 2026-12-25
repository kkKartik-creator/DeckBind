use crate::files::{
    self, FileInfo, MergeSummary, PipelineError, parse_file_info, pick_input_files,
    pick_save_location,
};
use crate::libreoffice::find_libreoffice_executable;
use eframe::egui::{
    self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Sense, Stroke, Vec2,
};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};

enum WorkerEvent {
    FilesPicked(Vec<FileInfo>),
    OutputPicked(Option<PathBuf>),
    MergeProgress { progress: f32, step: String },
    MergeFinished(Result<MergeSummary, PipelineError>),
}

enum EngineStatus {
    Ready,
    Converting,
    Success,
    Failed,
    UnsupportedFormat,
}

enum StatusBanner {
    Success { title: String, detail: String },
    Error { message: String },
}

#[derive(Clone, Copy)]
struct ThemePalette {
    bg_primary: Color32,
    bg_card: Color32,
    bg_card_hover: Color32,
    bg_input: Color32,
    border: Color32,
    text_primary: Color32,
    text_secondary: Color32,
    text_muted: Color32,
    primary: Color32,
    primary_text: Color32,
    success_bg: Color32,
    success_border: Color32,
    success_text: Color32,
    warning_bg: Color32,
    warning_border: Color32,
    warning_text: Color32,
    error_bg: Color32,
    error_border: Color32,
    error_text: Color32,
    badge_pdf_bg: Color32,
    badge_pdf_text: Color32,
    badge_ppt_bg: Color32,
    badge_ppt_text: Color32,
    drop_hover_bg: Color32,
}

impl ThemePalette {
    fn dark() -> Self {
        Self {
            bg_primary: Color32::from_rgb(15, 20, 28),
            bg_card: Color32::from_rgb(24, 32, 44),
            bg_card_hover: Color32::from_rgb(31, 42, 58),
            bg_input: Color32::from_rgb(18, 24, 34),
            border: Color32::from_rgb(43, 56, 76),
            text_primary: Color32::from_rgb(240, 246, 252),
            text_secondary: Color32::from_rgb(145, 158, 176),
            text_muted: Color32::from_rgb(98, 114, 136),
            primary: Color32::from_rgb(47, 129, 247),
            primary_text: Color32::WHITE,
            success_bg: Color32::from_rgb(13, 40, 26),
            success_border: Color32::from_rgb(31, 107, 59),
            success_text: Color32::from_rgb(63, 185, 80),
            warning_bg: Color32::from_rgb(41, 30, 10),
            warning_border: Color32::from_rgb(109, 75, 18),
            warning_text: Color32::from_rgb(210, 153, 34),
            error_bg: Color32::from_rgb(43, 17, 20),
            error_border: Color32::from_rgb(110, 32, 37),
            error_text: Color32::from_rgb(248, 81, 73),
            badge_pdf_bg: Color32::from_rgb(61, 22, 26),
            badge_pdf_text: Color32::from_rgb(248, 81, 73),
            badge_ppt_bg: Color32::from_rgb(60, 36, 21),
            badge_ppt_text: Color32::from_rgb(240, 136, 62),
            drop_hover_bg: Color32::from_rgb(22, 38, 60),
        }
    }

    fn light() -> Self {
        Self {
            bg_primary: Color32::from_rgb(246, 248, 250),
            bg_card: Color32::WHITE,
            bg_card_hover: Color32::from_rgb(241, 244, 248),
            bg_input: Color32::WHITE,
            border: Color32::from_rgb(216, 222, 228),
            text_primary: Color32::from_rgb(31, 35, 40),
            text_secondary: Color32::from_rgb(101, 109, 118),
            text_muted: Color32::from_rgb(140, 149, 159),
            primary: Color32::from_rgb(9, 105, 218),
            primary_text: Color32::WHITE,
            success_bg: Color32::from_rgb(218, 251, 225),
            success_border: Color32::from_rgb(172, 238, 187),
            success_text: Color32::from_rgb(26, 127, 55),
            warning_bg: Color32::from_rgb(255, 248, 197),
            warning_border: Color32::from_rgb(248, 227, 161),
            warning_text: Color32::from_rgb(154, 103, 0),
            error_bg: Color32::from_rgb(255, 235, 233),
            error_border: Color32::from_rgb(255, 193, 186),
            error_text: Color32::from_rgb(207, 34, 46),
            badge_pdf_bg: Color32::from_rgb(255, 235, 233),
            badge_pdf_text: Color32::from_rgb(207, 34, 46),
            badge_ppt_bg: Color32::from_rgb(255, 241, 229),
            badge_ppt_text: Color32::from_rgb(188, 76, 0),
            drop_hover_bg: Color32::from_rgb(228, 240, 255),
        }
    }
}

fn apply_theme(ctx: &egui::Context, dark_mode: bool) {
    let p = if dark_mode {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    };

    let mut visuals = if dark_mode {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.bg_primary;
    visuals.window_fill = p.bg_card;
    visuals.extreme_bg_color = p.bg_input;
    visuals.faint_bg_color = p.bg_card_hover;
    visuals.override_text_color = Some(p.text_primary);
    visuals.selection.bg_fill = p.primary;
    visuals.selection.stroke = Stroke::new(1.0, p.primary_text);

    visuals.widgets.noninteractive.bg_fill = p.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = p.bg_card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = p.bg_card_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.text_muted);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = p.bg_card_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.primary);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);
}

fn path_key(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.to_string_lossy().to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        path.to_string_lossy().to_string()
    }
}

pub struct LiteMergeApp {
    dark_mode: bool,
    engine_status: EngineStatus,
    has_legacy_ppt_fallback: bool,
    files: Vec<FileInfo>,
    output_path_str: String,
    is_merging: bool,
    dialog_busy: bool,
    progress: f32,
    progress_step: String,
    banner: Option<StatusBanner>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl LiteMergeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let dark_mode = true;
        apply_theme(&cc.egui_ctx, dark_mode);

        let (tx, rx) = mpsc::channel();
        // Pure filesystem check (no subprocess) solely for optional legacy .ppt fallback
        let has_legacy_ppt_fallback = find_libreoffice_executable().is_some();

        Self {
            dark_mode,
            engine_status: EngineStatus::Ready,
            has_legacy_ppt_fallback,
            files: Vec::new(),
            output_path_str: String::new(),
            is_merging: false,
            dialog_busy: false,
            progress: 0.0,
            progress_step: String::new(),
            banner: None,
            tx,
            rx,
        }
    }

    fn poll_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                WorkerEvent::FilesPicked(picked) => {
                    self.dialog_busy = false;
                    self.add_files(picked, 0);
                }
                WorkerEvent::OutputPicked(maybe_path) => {
                    self.dialog_busy = false;
                    if let Some(path) = maybe_path {
                        self.output_path_str = path.to_string_lossy().to_string();
                        self.banner = None;
                    }
                }
                WorkerEvent::MergeProgress { progress, step } => {
                    self.progress = progress.clamp(0.0, 1.0);
                    self.progress_step = step;
                }
                WorkerEvent::MergeFinished(result) => {
                    self.is_merging = false;
                    match result {
                        Ok(summary) => {
                            self.engine_status = EngineStatus::Success;
                            self.progress = 1.0;
                            self.progress_step = "Conversion successful!".to_string();
                            let count = self.files.len();
                            let plural = if count == 1 { "" } else { "s" };
                            let mut detail = format!("Saved to: {}", summary.output_path.display());
                            if !summary.warnings.is_empty() {
                                detail.push_str(&format!(
                                    "\nNotes ({}): {}",
                                    summary.warnings.len(),
                                    summary.warnings[0]
                                ));
                            }
                            self.banner = Some(StatusBanner::Success {
                                title: format!(
                                    "Merged {count} document{plural} ({} pages, {})",
                                    summary.total_pages, summary.file_size_formatted
                                ),
                                detail,
                            });
                        }
                        Err(PipelineError::UnsupportedFormat(err)) => {
                            self.engine_status = EngineStatus::UnsupportedFormat;
                            self.progress = 0.0;
                            self.progress_step.clear();
                            self.banner = Some(StatusBanner::Error { message: err });
                        }
                        Err(PipelineError::Failed(err)) => {
                            self.engine_status = EngineStatus::Failed;
                            self.progress = 0.0;
                            self.progress_step.clear();
                            self.banner = Some(StatusBanner::Error { message: err });
                        }
                    }
                }
            }
        }
    }

    fn add_files(&mut self, incoming: Vec<FileInfo>, rejected_count: usize) {
        let mut added = 0usize;
        let mut has_legacy_ppt_without_fallback = false;

        for info in incoming {
            let key = path_key(&info.path);
            if !self
                .files
                .iter()
                .any(|existing| path_key(&existing.path) == key)
            {
                if info.is_legacy_ppt() && !self.has_legacy_ppt_fallback {
                    has_legacy_ppt_without_fallback = true;
                }
                self.files.push(info);
                added += 1;
            }
        }

        if added > 0 {
            self.banner = None;
            self.engine_status = EngineStatus::Ready;
            if self.output_path_str.trim().is_empty() {
                if let Some(first) = self.files.first() {
                    if let Some(parent) = first.path.parent() {
                        self.output_path_str = parent
                            .join("merged_document.pdf")
                            .to_string_lossy()
                            .to_string();
                    }
                }
            }

            if has_legacy_ppt_without_fallback {
                self.engine_status = EngineStatus::UnsupportedFormat;
                self.banner = Some(StatusBanner::Error {
                    message: "Legacy .ppt files are not supported by the native PPTX engine. Save them as .pptx (or install LibreOffice for optional legacy .ppt fallback).".to_string(),
                });
            }
        } else if rejected_count > 0 {
            self.engine_status = EngineStatus::UnsupportedFormat;
            self.banner = Some(StatusBanner::Error {
                message: "Only .pdf and .pptx files are natively supported (legacy .ppt requires optional LibreOffice fallback or saving as .pptx).".to_string(),
            });
        }
    }

    fn spawn_file_picker(&mut self, ctx: &egui::Context) {
        if self.dialog_busy || self.is_merging {
            return;
        }
        self.dialog_busy = true;
        self.banner = None;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let picked = pick_input_files();
            let _ = tx.send(WorkerEvent::FilesPicked(picked));
            ctx.request_repaint();
        });
    }

    fn spawn_save_picker(&mut self, ctx: &egui::Context) {
        if self.dialog_busy || self.is_merging {
            return;
        }
        self.dialog_busy = true;
        self.banner = None;
        let default_name = Path::new(self.output_path_str.trim())
            .file_name()
            .and_then(|n| n.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or("merged_document.pdf")
            .to_string();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let chosen = pick_save_location(&default_name);
            let _ = tx.send(WorkerEvent::OutputPicked(chosen));
            ctx.request_repaint();
        });
    }

    fn start_merge(&mut self, ctx: &egui::Context) {
        if self.is_merging || self.files.is_empty() {
            return;
        }
        let output_str = self.output_path_str.trim();
        if output_str.is_empty() {
            self.banner = Some(StatusBanner::Error {
                message: "Please choose an output save location and filename.".to_string(),
            });
            return;
        }
        if self.files.iter().any(|f| f.is_legacy_ppt()) && !self.has_legacy_ppt_fallback {
            self.engine_status = EngineStatus::UnsupportedFormat;
            self.banner = Some(StatusBanner::Error {
                message: "Legacy .ppt files are not supported by the native PPTX engine. Save them as .pptx (or install LibreOffice for optional legacy .ppt fallback).".to_string(),
            });
            return;
        }

        self.is_merging = true;
        self.engine_status = EngineStatus::Converting;
        self.banner = None;
        self.progress = 0.0;
        self.progress_step = "Initializing merger...".to_string();

        let paths: Vec<PathBuf> = self.files.iter().map(|f| f.path.clone()).collect();
        let output_path = PathBuf::from(output_str);
        let tx = self.tx.clone();
        let ctx = ctx.clone();

        std::thread::spawn(move || {
            let prog_tx = tx.clone();
            let prog_ctx = ctx.clone();
            let result = files::run_merge_pipeline(&paths, &output_path, |progress, step| {
                let _ = prog_tx.send(WorkerEvent::MergeProgress { progress, step });
                prog_ctx.request_repaint();
            });
            let _ = tx.send(WorkerEvent::MergeFinished(result));
            ctx.request_repaint();
        });
    }

    fn render_header(&mut self, ui: &mut egui::Ui, p: ThemePalette) {
        Frame::NONE
            .fill(p.bg_card)
            .inner_margin(Margin::symmetric(18, 12))
            .stroke(Stroke::new(1.0, p.border))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    // Brand block
                    let (icon_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                    ui.painter()
                        .rect_filled(icon_rect, CornerRadius::same(7), p.primary);
                    ui.painter().text(
                        icon_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "LM",
                        egui::FontId::proportional(13.0),
                        Color32::WHITE,
                    );

                    ui.add_space(4.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new("LiteMerge")
                                .size(16.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new("Lightweight PDF & PPTX Merger")
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Theme toggle
                        let toggle_label = if self.dark_mode { "Light" } else { "Dark" };
                        let toggle_btn = egui::Button::new(
                            RichText::new(toggle_label)
                                .size(12.0)
                                .color(p.text_secondary),
                        )
                        .fill(p.bg_card)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(6)
                        .min_size(Vec2::new(54.0, 28.0));

                        if ui
                            .add(toggle_btn)
                            .on_hover_text("Toggle Light / Dark theme")
                            .clicked()
                        {
                            self.dark_mode = !self.dark_mode;
                            apply_theme(ui.ctx(), self.dark_mode);
                        }

                        ui.add_space(6.0);

                        // Native PPTX engine status pill
                        let (label, bg, border, fg, tooltip) = match self.engine_status {
                            EngineStatus::Ready => (
                                "Native PPTX Engine Ready",
                                p.success_bg,
                                p.success_border,
                                p.success_text,
                                if self.has_legacy_ppt_fallback {
                                    "Built-in pure-Rust PPTX-to-PDF engine (office2pdf) is ready offline.\nNo LibreOffice required for .pptx. Optional LibreOffice fallback detected for legacy .ppt."
                                } else {
                                    "Built-in pure-Rust PPTX-to-PDF engine (office2pdf) is ready offline.\nNo LibreOffice or Microsoft Office required for .pptx."
                                },
                            ),
                            EngineStatus::Converting => (
                                "Converting...",
                                p.drop_hover_bg,
                                p.primary,
                                p.primary,
                                "Converting and merging documents locally...",
                            ),
                            EngineStatus::Success => (
                                "Conversion Successful",
                                p.success_bg,
                                p.success_border,
                                p.success_text,
                                "Last conversion and merge completed successfully.",
                            ),
                            EngineStatus::Failed => (
                                "Conversion Failed",
                                p.error_bg,
                                p.error_border,
                                p.error_text,
                                "Last conversion failed. See the error banner below for details.",
                            ),
                            EngineStatus::UnsupportedFormat => (
                                "Unsupported Format",
                                p.warning_bg,
                                p.warning_border,
                                p.warning_text,
                                "Only .pdf and .pptx files are natively supported (legacy .ppt requires optional LibreOffice fallback or saving as .pptx).",
                            ),
                        };

                        let pill_resp = Frame::NONE
                            .fill(bg)
                            .stroke(Stroke::new(1.0, border))
                            .corner_radius(12)
                            .inner_margin(Margin::symmetric(10, 5))
                            .show(ui, |ui| {
                                ui.label(RichText::new(label).size(11.0).strong().color(fg));
                            })
                            .response;
                        pill_resp.on_hover_text(tooltip);
                    });
                });
            });
    }

    fn render_footer(&mut self, ui: &mut egui::Ui, p: ThemePalette) {
        let count = self.files.len();
        let can_merge = !self.is_merging && count >= 1 && !self.output_path_str.trim().is_empty();

        let btn_text = if self.is_merging {
            "Merging...".to_string()
        } else if count == 1 {
            "Merge 1 File into PDF".to_string()
        } else if count > 1 {
            format!("Merge {count} Files into PDF")
        } else {
            "Merge Files".to_string()
        };

        Frame::NONE
            .fill(p.bg_card)
            .inner_margin(Margin::symmetric(18, 12))
            .stroke(Stroke::new(1.0, p.border))
            .show(ui, |ui| {
                let fill = if can_merge {
                    p.primary
                } else {
                    p.primary.gamma_multiply(0.45)
                };
                let btn = egui::Button::new(
                    RichText::new(btn_text)
                        .size(14.0)
                        .strong()
                        .color(p.primary_text),
                )
                .fill(fill)
                .stroke(Stroke::NONE)
                .corner_radius(7)
                .min_size(Vec2::new(ui.available_width(), 40.0));

                if ui.add_enabled(can_merge, btn).clicked() {
                    self.start_merge(ui.ctx());
                }
            });
    }

    fn render_drop_zone(&mut self, ui: &mut egui::Ui, p: ThemePalette, is_hovering_files: bool) {
        let fill = if is_hovering_files {
            p.drop_hover_bg
        } else {
            p.bg_card
        };
        let border_color = if is_hovering_files {
            p.primary
        } else {
            p.border
        };

        Frame::NONE
            .fill(fill)
            .stroke(Stroke::new(
                if is_hovering_files { 2.0 } else { 1.5 },
                border_color,
            ))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(16, 16))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    let prompt = if is_hovering_files {
                        "Release to add files"
                    } else {
                        "Drag & drop PDF or PPTX files here"
                    };
                    ui.label(RichText::new(prompt).size(13.5).strong().color(
                        if is_hovering_files {
                            p.primary
                        } else {
                            p.text_primary
                        },
                    ));
                    ui.add_space(6.0);

                    let browse_btn = egui::Button::new(
                        RichText::new("Browse Files")
                            .size(12.5)
                            .color(p.text_primary),
                    )
                    .fill(p.bg_card_hover)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(6)
                    .min_size(Vec2::new(112.0, 28.0));

                    if ui
                        .add_enabled(!self.is_merging && !self.dialog_busy, browse_btn)
                        .clicked()
                    {
                        self.spawn_file_picker(ui.ctx());
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        let total_width = 112.0;
                        let pad = ((ui.available_width() - total_width) * 0.5).max(0.0);
                        ui.add_space(pad);
                        ui.label(RichText::new("Supports").size(11.0).color(p.text_muted));
                        for tag in [".PDF", ".PPTX"] {
                            Frame::NONE
                                .fill(p.bg_primary)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(4)
                                .inner_margin(Margin::symmetric(5, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(tag)
                                            .size(10.0)
                                            .strong()
                                            .color(p.text_secondary),
                                    );
                                });
                        }
                    });
                });
            });
    }

    fn render_file_list(&mut self, ui: &mut egui::Ui, p: ThemePalette, max_list_height: f32) {
        let count = self.files.len();

        // Section header
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("FILES TO MERGE")
                    .size(11.5)
                    .strong()
                    .color(p.text_secondary),
            );
            Frame::NONE
                .fill(p.bg_card_hover)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(10)
                .inner_margin(Margin::symmetric(7, 1))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(count.to_string())
                            .size(10.5)
                            .strong()
                            .color(p.text_primary),
                    );
                });

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if count > 0 {
                    let clear_btn = egui::Button::new(
                        RichText::new("Clear All")
                            .size(11.5)
                            .color(p.text_secondary),
                    )
                    .frame(false);
                    if ui.add_enabled(!self.is_merging, clear_btn).clicked() {
                        self.files.clear();
                        self.banner = None;
                        self.engine_status = EngineStatus::Ready;
                        self.progress = 0.0;
                        self.progress_step.clear();
                    }
                }
            });
        });

        ui.add_space(4.0);

        let has_legacy_ppt_fallback = self.has_legacy_ppt_fallback;
        let mut swap_action: Option<(usize, usize)> = None;
        let mut remove_idx: Option<usize> = None;

        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(10)
            .inner_margin(Margin::same(4))
            .show(ui, |ui| {
                if count == 0 {
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 120.0),
                        Layout::top_down(Align::Center),
                        |ui| {
                            ui.add_space(34.0);
                            ui.label(
                                RichText::new("No documents added yet")
                                    .size(13.0)
                                    .strong()
                                    .color(p.text_secondary),
                            );
                            ui.add_space(3.0);
                            ui.label(
                                RichText::new(
                                    "Add PDF or presentation files in the order you want them merged.",
                                )
                                .size(11.5)
                                .color(p.text_muted),
                            );
                        },
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, true])
                        .max_height(max_list_height.max(120.0))
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for (idx, file) in self.files.iter().enumerate() {
                                let (badge_bg, badge_fg) = if file.is_presentation {
                                    (p.badge_ppt_bg, p.badge_ppt_text)
                                } else {
                                    (p.badge_pdf_bg, p.badge_pdf_text)
                                };

                                Frame::NONE
                                    .fill(p.bg_card)
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            // Index
                                            ui.add_sized(
                                                Vec2::new(18.0, 24.0),
                                                egui::Label::new(
                                                    RichText::new((idx + 1).to_string())
                                                        .size(11.0)
                                                        .strong()
                                                        .color(p.text_muted),
                                                ),
                                            );

                                            // Type badge
                                            Frame::NONE
                                                .fill(badge_bg)
                                                .corner_radius(4)
                                                .inner_margin(Margin::symmetric(6, 3))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        RichText::new(
                                                            file.extension.to_ascii_uppercase(),
                                                        )
                                                        .size(10.0)
                                                        .strong()
                                                        .color(badge_fg),
                                                    );
                                                });

                                            // Action buttons on right
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;

                                                    let rm_btn = egui::Button::new(
                                                        RichText::new("×")
                                                            .size(14.0)
                                                            .color(p.text_secondary),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::new(1.0, p.border))
                                                    .corner_radius(5)
                                                    .min_size(Vec2::splat(26.0));
                                                    if ui
                                                        .add_enabled(!self.is_merging, rm_btn)
                                                        .on_hover_text("Remove file")
                                                        .clicked()
                                                    {
                                                        remove_idx = Some(idx);
                                                    }

                                                    let down_btn = egui::Button::new(
                                                        RichText::new("↓")
                                                            .size(12.0)
                                                            .color(p.text_secondary),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::new(1.0, p.border))
                                                    .corner_radius(5)
                                                    .min_size(Vec2::splat(26.0));
                                                    if ui
                                                        .add_enabled(
                                                            !self.is_merging && idx + 1 < count,
                                                            down_btn,
                                                        )
                                                        .on_hover_text("Move down")
                                                        .clicked()
                                                    {
                                                        swap_action = Some((idx, idx + 1));
                                                    }

                                                    let up_btn = egui::Button::new(
                                                        RichText::new("↑")
                                                            .size(12.0)
                                                            .color(p.text_secondary),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::new(1.0, p.border))
                                                    .corner_radius(5)
                                                    .min_size(Vec2::splat(26.0));
                                                    if ui
                                                        .add_enabled(
                                                            !self.is_merging && idx > 0,
                                                            up_btn,
                                                        )
                                                        .on_hover_text("Move up")
                                                        .clicked()
                                                    {
                                                        swap_action = Some((idx, idx - 1));
                                                    }

                                                    // File name & meta fill remaining space
                                                    ui.with_layout(
                                                        Layout::left_to_right(Align::Center),
                                                        |ui| {
                                                            let info_resp = ui
                                                                .vertical(|ui| {
                                                                    ui.spacing_mut()
                                                                        .item_spacing
                                                                        .y = 1.0;
                                                                    ui.add(
                                                                        egui::Label::new(
                                                                            RichText::new(
                                                                                &file.name,
                                                                            )
                                                                            .size(12.5)
                                                                            .color(p.text_primary),
                                                                        )
                                                                        .truncate(),
                                                                    );
                                                                    ui.horizontal(|ui| {
                                                                        ui.spacing_mut()
                                                                            .item_spacing
                                                                            .x = 6.0;
                                                                        ui.label(
                                                                            RichText::new(
                                                                                &file.size_formatted,
                                                                            )
                                                                            .size(11.0)
                                                                            .color(p.text_muted),
                                                                        );
                                                                        if file.is_legacy_ppt()
                                                                            && !has_legacy_ppt_fallback
                                                                        {
                                                                            ui.label(
                                                                                RichText::new("(Legacy .ppt: save as .pptx)")
                                                                                    .size(11.0)
                                                                                    .strong()
                                                                                    .color(p.warning_text),
                                                                            );
                                                                        }
                                                                    });
                                                                })
                                                                .response;
                                                            info_resp.on_hover_text(
                                                                file.path
                                                                    .to_string_lossy()
                                                                    .to_string(),
                                                            );
                                                        },
                                                    );
                                                },
                                            );
                                        });
                                    });

                                if idx + 1 < count {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(ui.available_width(), 1.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect_filled(rect, 0, p.border);
                                }
                            }
                        });
                }
            });

        if let Some((a, b)) = swap_action {
            self.files.swap(a, b);
        } else if let Some(idx) = remove_idx {
            self.files.remove(idx);
        }
    }

    fn render_output_section(&mut self, ui: &mut egui::Ui, p: ThemePalette) {
        ui.label(
            RichText::new("Save Merged PDF To:")
                .size(12.0)
                .strong()
                .color(p.text_secondary),
        );
        ui.add_space(4.0);

        ui.horizontal(|ui| {
            let button_width = 122.0;
            let input_width = (ui.available_width() - button_width - 8.0).max(120.0);

            ui.add_enabled(
                !self.is_merging,
                egui::TextEdit::singleline(&mut self.output_path_str)
                    .hint_text("Choose destination and filename...")
                    .desired_width(input_width)
                    .margin(Margin::symmetric(10, 7)),
            );

            let choose_btn = egui::Button::new(
                RichText::new("Select Location")
                    .size(12.5)
                    .color(p.text_primary),
            )
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(6)
            .min_size(Vec2::new(button_width, 32.0));

            if ui
                .add_enabled(!self.is_merging && !self.dialog_busy, choose_btn)
                .clicked()
            {
                self.spawn_save_picker(ui.ctx());
            }
        });
    }

    fn render_progress(&self, ui: &mut egui::Ui, p: ThemePalette) {
        let pct = (self.progress * 100.0).round() as u32;
        Frame::NONE
            .fill(p.bg_card)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(14, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            RichText::new(&self.progress_step)
                                .size(12.0)
                                .color(p.text_primary),
                        )
                        .truncate(),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new(format!("{pct}%"))
                                .size(12.0)
                                .strong()
                                .color(p.primary),
                        );
                    });
                });
                ui.add_space(6.0);
                ui.add(
                    egui::ProgressBar::new(self.progress)
                        .desired_height(8.0)
                        .corner_radius(4)
                        .fill(p.primary)
                        .animate(self.is_merging),
                );
            });
    }

    fn render_banner(&mut self, ui: &mut egui::Ui, p: ThemePalette) {
        let mut dismiss = false;
        if let Some(banner) = &self.banner {
            let (bg, border, fg, title, detail) = match banner {
                StatusBanner::Success { title, detail } => (
                    p.success_bg,
                    p.success_border,
                    p.success_text,
                    title.as_str(),
                    detail.as_str(),
                ),
                StatusBanner::Error { message } => (
                    p.error_bg,
                    p.error_border,
                    p.error_text,
                    "Operation Failed",
                    message.as_str(),
                ),
            };

            Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(1.0, border))
                .corner_radius(8)
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                            let close_btn =
                                egui::Button::new(RichText::new("×").size(15.0).color(fg))
                                    .frame(false);
                            if ui.add(close_btn).clicked() {
                                dismiss = true;
                            }

                            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.label(RichText::new(title).size(12.5).strong().color(fg));
                                ui.add(
                                    egui::Label::new(RichText::new(detail).size(11.5).color(fg))
                                        .wrap(),
                                );
                            });
                        });
                    });
                });
        }
        if dismiss {
            self.banner = None;
        }
    }
}

impl eframe::App for LiteMergeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_events();

        // Handle OS drag-and-drop files
        let (is_hovering_files, dropped_paths) = ui.ctx().input(|i| {
            let hovering = !i.raw.hovered_files.is_empty();
            let dropped: Vec<PathBuf> = i
                .raw
                .dropped_files
                .iter()
                .map(|f| f.path().to_path_buf())
                .collect();
            (hovering, dropped)
        });

        if !self.is_merging && !dropped_paths.is_empty() {
            let mut valid = Vec::new();
            let mut rejected = 0usize;
            for path in dropped_paths {
                if let Some(info) = parse_file_info(&path) {
                    valid.push(info);
                } else {
                    rejected += 1;
                }
            }
            self.add_files(valid, rejected);
        }

        let p = if self.dark_mode {
            ThemePalette::dark()
        } else {
            ThemePalette::light()
        };

        // Top Header Panel
        egui::Panel::top("header")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| {
                self.render_header(ui, p);
            });

        // Bottom Footer Panel
        egui::Panel::bottom("footer")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE)
            .show(ui, |ui| {
                self.render_footer(ui, p);
            });

        // Central Main Area
        egui::CentralPanel::default()
            .frame(
                Frame::NONE
                    .fill(p.bg_primary)
                    .inner_margin(Margin::symmetric(18, 14)),
            )
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 12.0;

                self.render_drop_zone(ui, p, is_hovering_files && !self.is_merging);

                // Allocate sensible scrolling height for the file list
                let reserve_below = 155.0
                    + if self.is_merging || self.progress > 0.0 {
                        58.0
                    } else {
                        0.0
                    }
                    + if self.banner.is_some() { 68.0 } else { 0.0 };
                let max_list_h = (ui.available_height() - reserve_below).max(120.0);

                self.render_file_list(ui, p, max_list_h);
                self.render_output_section(ui, p);

                if self.is_merging || self.progress > 0.0 {
                    self.render_progress(ui, p);
                }

                if self.banner.is_some() {
                    self.render_banner(ui, p);
                }
            });
    }
}
