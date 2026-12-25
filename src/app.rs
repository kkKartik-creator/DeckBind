use crate::files::{
    self, FileInfo, MergeSummary, PipelineError, compose_output_path, count_document_pages,
    open_containing_folder, open_file_in_os, parse_file_info, pick_input_files, pick_output_folder,
};
use crate::icons;
use crate::preview::{self, PdfPreviewState, PreviewAction, RenderedPage};
use crate::queue::{
    DocumentQueue, DragReorderState, MIN_VISIBLE_ROWS_HEIGHT, QueueAction, render_document_queue,
};
use crate::theme::{
    self, AppearanceMode, FONT_BADGE, FONT_BODY, FONT_HEADING, FONT_LABEL, FONT_META, FONT_MICRO,
    FONT_TITLE, RADIUS_LG, RADIUS_MD, RADIUS_SM, ThemePalette,
};
use crate::wireframe;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, FontId, Frame, Key, KeyboardShortcut,
    Layout, Margin, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};

enum WorkerEvent {
    FilesPicked(Vec<FileInfo>),
    FolderPicked {
        for_settings: bool,
        path: Option<PathBuf>,
    },
    FilePageCount {
        path: PathBuf,
        pages: u32,
    },
    PdfPageRendered {
        request_id: u64,
        result: Result<RenderedPage, String>,
    },
    MergeProgress {
        progress: f32,
        step: String,
    },
    MergeFinished(Result<MergeSummary, PipelineError>),
}

enum EngineStatus {
    Ready,
    Converting,
    Success,
    Failed,
    UnsupportedFormat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActiveView {
    Workspace,
    Settings,
    About,
}

enum ResultPanel {
    Success {
        summary: MergeSummary,
        doc_count: usize,
    },
    Error {
        title: String,
        message: String,
        can_retry: bool,
    },
}

pub struct LiteMergeApp {
    appearance: AppearanceMode,
    is_dark: bool,
    palette: ThemePalette,
    active_view: ActiveView,
    default_output_dir: Option<PathBuf>,
    warnings_expanded: bool,
    queue: DocumentQueue,
    drag_state: DragReorderState,
    preview: PdfPreviewState,
    output_dir: String,
    output_filename: String,
    engine_status: EngineStatus,
    is_merging: bool,
    dialog_busy: bool,
    progress: f32,
    progress_step: String,
    result_panel: Option<ResultPanel>,
    last_warnings: Vec<String>,
    tx: Sender<WorkerEvent>,
    rx: Receiver<WorkerEvent>,
}

impl LiteMergeApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::configure_fonts(&cc.egui_ctx);
        let appearance = AppearanceMode::Dark;
        let (palette, is_dark) = theme::apply_theme(&cc.egui_ctx, appearance);

        let (tx, rx) = mpsc::channel();

        Self {
            appearance,
            is_dark,
            palette,
            active_view: ActiveView::Workspace,
            default_output_dir: None,
            warnings_expanded: false,
            queue: DocumentQueue::default(),
            drag_state: DragReorderState::default(),
            preview: PdfPreviewState::default(),
            output_dir: String::new(),
            output_filename: "merged_document.pdf".to_string(),
            engine_status: EngineStatus::Ready,
            is_merging: false,
            dialog_busy: false,
            progress: 0.0,
            progress_step: String::new(),
            result_panel: None,
            last_warnings: Vec::new(),
            tx,
            rx,
        }
    }

    fn set_appearance(&mut self, ctx: &egui::Context, mode: AppearanceMode) {
        self.appearance = mode;
        let (palette, is_dark) = theme::apply_theme(ctx, mode);
        self.palette = palette;
        self.is_dark = is_dark;
    }

    fn poll_events(&mut self, ctx: &egui::Context) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                WorkerEvent::FilesPicked(picked) => {
                    self.dialog_busy = false;
                    let added = self.add_files(picked, 0);
                    self.spawn_page_count_workers(ctx, added);
                }
                WorkerEvent::FolderPicked { for_settings, path } => {
                    self.dialog_busy = false;
                    if let Some(dir) = path {
                        if for_settings {
                            let dir_str = dir.to_string_lossy().to_string();
                            self.default_output_dir = Some(dir);
                            if self.output_dir.trim().is_empty() {
                                self.output_dir = dir_str;
                            }
                        } else {
                            self.output_dir = dir.to_string_lossy().to_string();
                            if matches!(self.result_panel, Some(ResultPanel::Error { .. })) {
                                self.result_panel = None;
                            }
                        }
                    }
                }
                WorkerEvent::FilePageCount { path, pages } => {
                    self.queue.set_page_count(&path, pages);
                }
                WorkerEvent::PdfPageRendered { request_id, result } => {
                    self.preview.apply_render_result(ctx, request_id, result);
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
                            self.progress_step = "Complete".to_string();
                            self.last_warnings = summary.warnings.clone();
                            self.warnings_expanded = false;
                            self.result_panel = Some(ResultPanel::Success {
                                doc_count: self.queue.len(),
                                summary,
                            });
                        }
                        Err(PipelineError::UnsupportedFormat(err)) => {
                            self.engine_status = EngineStatus::UnsupportedFormat;
                            self.progress = 0.0;
                            self.progress_step.clear();
                            self.result_panel = Some(ResultPanel::Error {
                                title: "Unsupported file format".to_string(),
                                message: err,
                                can_retry: false,
                            });
                        }
                        Err(PipelineError::Failed(err)) => {
                            self.engine_status = EngineStatus::Failed;
                            self.progress = 0.0;
                            self.progress_step.clear();
                            self.result_panel = Some(ResultPanel::Error {
                                title: "Merge failed".to_string(),
                                message: err,
                                can_retry: true,
                            });
                        }
                    }
                }
            }
        }
    }

    fn spawn_page_count_workers(&self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for path in paths {
                if let Some(pages) = count_document_pages(&path) {
                    if tx.send(WorkerEvent::FilePageCount { path, pages }).is_err() {
                        break;
                    }
                    ctx.request_repaint();
                }
            }
        });
    }

    fn spawn_pdf_render(
        &self,
        ctx: &egui::Context,
        request_id: u64,
        path: PathBuf,
        page_index: usize,
    ) {
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result = preview::render_pdf_page(&path, page_index, 1.5);
            let _ = tx.send(WorkerEvent::PdfPageRendered { request_id, result });
            ctx.request_repaint();
        });
    }

    fn add_files(&mut self, incoming: Vec<FileInfo>, rejected_count: usize) -> Vec<PathBuf> {
        let added = self.queue.add_files(incoming);
        if !added.is_empty() {
            self.active_view = ActiveView::Workspace;
            self.result_panel = None;
            self.engine_status = EngineStatus::Ready;
            if self.output_dir.trim().is_empty() {
                if let Some(default_dir) = &self.default_output_dir {
                    self.output_dir = default_dir.to_string_lossy().to_string();
                } else if let Some(first) = self.queue.items().first() {
                    if let Some(parent) = first.info.path.parent() {
                        self.output_dir = parent.to_string_lossy().to_string();
                    }
                }
            }
        } else if rejected_count > 0 {
            self.active_view = ActiveView::Workspace;
            self.engine_status = EngineStatus::UnsupportedFormat;
            self.result_panel = Some(ResultPanel::Error {
                title: "Unsupported file format".to_string(),
                message:
                    "Only .pdf and .pptx files are supported. Save legacy .ppt files as .pptx before importing."
                        .to_string(),
                can_retry: false,
            });
        }
        added
    }

    fn spawn_file_picker(&mut self, ctx: &egui::Context) {
        if self.dialog_busy || self.is_merging {
            return;
        }
        self.dialog_busy = true;
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let picked = pick_input_files();
            let _ = tx.send(WorkerEvent::FilesPicked(picked));
            ctx.request_repaint();
        });
    }

    fn spawn_folder_picker(&mut self, ctx: &egui::Context, for_settings: bool) {
        if self.dialog_busy || self.is_merging {
            return;
        }
        self.dialog_busy = true;
        let initial = if for_settings {
            self.default_output_dir.clone()
        } else {
            let trimmed = self.output_dir.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(PathBuf::from(trimmed))
            }
        };
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let chosen = pick_output_folder(initial.as_deref());
            let _ = tx.send(WorkerEvent::FolderPicked {
                for_settings,
                path: chosen,
            });
            ctx.request_repaint();
        });
    }

    fn can_merge(&self) -> bool {
        !self.is_merging && !self.queue.is_empty() && !self.output_dir.trim().is_empty()
    }

    fn start_merge(&mut self, ctx: &egui::Context) {
        if self.is_merging || self.queue.is_empty() {
            return;
        }
        let dir_str = self.output_dir.trim();
        if dir_str.is_empty() {
            self.result_panel = Some(ResultPanel::Error {
                title: "Destination folder required".to_string(),
                message: "Select a destination folder before merging documents.".to_string(),
                can_retry: false,
            });
            return;
        }

        let output_path = compose_output_path(&PathBuf::from(dir_str), &self.output_filename);
        let paths = self.queue.paths();

        self.active_view = ActiveView::Workspace;
        self.is_merging = true;
        self.engine_status = EngineStatus::Converting;
        self.result_panel = None;
        self.last_warnings.clear();
        self.warnings_expanded = false;
        self.progress = 0.0;
        self.progress_step = "Preparing documents...".to_string();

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

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl_o = KeyboardShortcut::new(Modifiers::COMMAND, Key::O);
        let ctrl_enter = KeyboardShortcut::new(Modifiers::COMMAND, Key::Enter);
        let ctrl_comma = KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);
        let text_focused = ctx.egui_wants_keyboard_input();

        if self.preview.is_open {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.preview.close();
            }
            return;
        }

        if ctx.input_mut(|i| i.consume_shortcut(&ctrl_comma)) {
            self.active_view = if self.active_view == ActiveView::Settings {
                ActiveView::Workspace
            } else {
                ActiveView::Settings
            };
        }

        if self.active_view != ActiveView::Workspace
            && ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.active_view = ActiveView::Workspace;
            return;
        }

        if !text_focused && ctx.input_mut(|i| i.consume_shortcut(&ctrl_o)) {
            self.spawn_file_picker(ctx);
        }

        if ctx.input_mut(|i| i.consume_shortcut(&ctrl_enter)) && self.can_merge() {
            self.start_merge(ctx);
        }
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui, compact: bool) {
        let p = self.palette;
        let width = if compact { 56.0 } else { 180.0 };

        Frame::NONE
            .fill(p.bg_secondary)
            .inner_margin(Margin::symmetric(if compact { 8 } else { 12 }, 14))
            .show(ui, |ui| {
                ui.set_width(width - if compact { 16.0 } else { 24.0 });
                ui.set_min_height(ui.available_height());

                // Brand mark header
                if compact {
                    ui.vertical_centered(|ui| {
                        let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        icons::paint_logo(ui.painter(), logo_r, p);
                    });
                } else {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (logo_r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
                        icons::paint_logo(ui.painter(), logo_r, p);

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(
                                RichText::new("LiteMerge")
                                    .size(FONT_HEADING)
                                    .strong()
                                    .color(p.text_primary),
                            );
                            ui.label(
                                RichText::new(concat!(
                                    "v",
                                    env!("CARGO_PKG_VERSION"),
                                    "  ·  Local"
                                ))
                                .size(FONT_MICRO)
                                .color(p.text_muted),
                            );
                        });
                    });
                }

                ui.add_space(20.0);

                // Section label
                if !compact {
                    ui.label(
                        RichText::new("WORKSPACE")
                            .size(FONT_MICRO - 0.5)
                            .strong()
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                }

                // Navigation items
                let items = [
                    (ActiveView::Workspace, "Merger", "Document Workspace (Esc)"),
                    (ActiveView::Settings, "Settings", "Settings (Ctrl+,)"),
                    (ActiveView::About, "About", "About LiteMerge"),
                ];

                ui.spacing_mut().item_spacing.y = 4.0;
                for (view, label, tip) in items {
                    let active = self.active_view == view;
                    let row_h = 34.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), row_h), Sense::click());
                    let hov = resp.hovered();

                    if active || hov {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(RADIUS_SM),
                            if active {
                                p.surface_secondary
                            } else {
                                p.surface
                            },
                        );
                    }
                    if active {
                        let indicator = Rect::from_min_size(
                            pos2(rect.left() + 1.0, rect.top() + 8.0),
                            vec2(2.0, row_h - 16.0),
                        );
                        ui.painter().rect_filled(indicator, 1, p.accent);
                    }

                    let fg = if active || hov {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };

                    let icon_rect = if compact {
                        Rect::from_center_size(rect.center(), Vec2::splat(16.0))
                    } else {
                        Rect::from_center_size(
                            pos2(rect.left() + 18.0, rect.center().y),
                            Vec2::splat(16.0),
                        )
                    };
                    match view {
                        ActiveView::Workspace => {
                            icons::paint_workspace_icon(ui.painter(), icon_rect, fg);
                        }
                        ActiveView::Settings => {
                            icons::paint_settings(ui.painter(), icon_rect, fg);
                        }
                        ActiveView::About => {
                            icons::paint_info_icon(ui.painter(), icon_rect, fg);
                        }
                    }

                    if !compact {
                        ui.painter().text(
                            pos2(rect.left() + 34.0, rect.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            FontId::proportional(FONT_LABEL + 0.5),
                            fg,
                        );
                    }

                    if hov {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if resp.on_hover_text(tip).clicked() {
                        self.active_view = view;
                    }
                }

                // Bottom pinned controls
                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

                    // Theme toggle row
                    let toggle_h = 32.0;
                    let (t_rect, t_resp) = ui
                        .allocate_exact_size(vec2(ui.available_width(), toggle_h), Sense::click());
                    let t_hov = t_resp.hovered();
                    ui.painter().rect_filled(
                        t_rect,
                        CornerRadius::same(RADIUS_SM),
                        if t_hov {
                            p.surface_secondary
                        } else {
                            p.surface
                        },
                    );
                    ui.painter().rect_stroke(
                        t_rect,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(1.0, if t_hov { p.border } else { p.border_subtle }),
                        StrokeKind::Inside,
                    );
                    let t_fg = if t_hov {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    let t_icon = if compact {
                        Rect::from_center_size(t_rect.center(), Vec2::splat(16.0))
                    } else {
                        Rect::from_center_size(
                            pos2(t_rect.left() + 18.0, t_rect.center().y),
                            Vec2::splat(16.0),
                        )
                    };
                    icons::paint_theme_toggle(ui.painter(), t_icon, self.is_dark, t_fg);
                    if !compact {
                        let lbl = if self.is_dark {
                            "Light theme"
                        } else {
                            "Dark theme"
                        };
                        ui.painter().text(
                            pos2(t_rect.left() + 34.0, t_rect.center().y),
                            Align2::LEFT_CENTER,
                            lbl,
                            FontId::proportional(FONT_META),
                            t_fg,
                        );
                    }
                    if t_hov {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let t_tip = if self.is_dark {
                        "Switch to Light theme"
                    } else {
                        "Switch to Dark theme"
                    };
                    if t_resp.on_hover_text(t_tip).clicked() {
                        let next = if self.is_dark {
                            AppearanceMode::Light
                        } else {
                            AppearanceMode::Dark
                        };
                        self.set_appearance(ui.ctx(), next);
                    }

                    // Offline badge
                    if !compact {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (dot, _) = ui.allocate_exact_size(Vec2::splat(7.0), Sense::hover());
                            ui.painter().circle_filled(dot.center(), 2.8, p.success);
                            ui.label(
                                RichText::new("Offline engine")
                                    .size(FONT_MICRO)
                                    .color(p.text_muted),
                            );
                        });
                    }
                });
            });

        // Subtle right hairline separator
        let panel_rect = ui.min_rect();
        ui.painter().line_segment(
            [
                pos2(panel_rect.right(), panel_rect.top()),
                pos2(panel_rect.right(), panel_rect.bottom()),
            ],
            Stroke::new(1.0, p.border_subtle),
        );
    }

    fn render_header(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let (title, subtitle) = match self.active_view {
            ActiveView::Workspace => ("Document Workspace", "Precision in Every Merge."),
            ActiveView::Settings => ("Settings", "Appearance and workspace defaults."),
            ActiveView::About => (
                "About LiteMerge",
                "Minimal, offline-first document merging.",
            ),
        };

        Frame::NONE
            .fill(p.bg_secondary)
            .inner_margin(Margin::symmetric(22, 12))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(title)
                                .size(FONT_HEADING + 1.0)
                                .strong()
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(subtitle)
                                .size(FONT_META - 0.5)
                                .color(p.text_muted),
                        );
                    });

                    if self.active_view == ActiveView::Workspace {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;

                            let can_add = !self.is_merging && !self.dialog_busy;
                            let add_btn = egui::Button::new(
                                RichText::new("+ Add files").size(FONT_META).strong().color(
                                    if can_add {
                                        p.text_primary
                                    } else {
                                        p.text_muted
                                    },
                                ),
                            )
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(RADIUS_SM)
                            .min_size(vec2(86.0, 28.0));
                            if ui
                                .add_enabled(can_add, add_btn)
                                .on_hover_text("Add PDF or PPTX files (Ctrl+O)")
                                .clicked()
                            {
                                self.spawn_file_picker(ui.ctx());
                            }

                            if !self.queue.is_empty() {
                                let count = self.queue.len();
                                let lbl = if count == 1 {
                                    "1 document".to_string()
                                } else {
                                    format!("{count} documents")
                                };
                                Frame::NONE
                                    .fill(p.surface)
                                    .stroke(Stroke::new(1.0, p.border_subtle))
                                    .corner_radius(10)
                                    .inner_margin(Margin::symmetric(9, 3))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(lbl)
                                                .size(FONT_BADGE)
                                                .color(p.text_secondary),
                                        );
                                    });
                            }
                        });
                    }
                });
            });

        let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(sep, 0, p.border_subtle);
    }

    fn render_status_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let (sep, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(sep, 0, p.border_subtle);

        Frame::NONE
            .fill(p.bg_secondary)
            .inner_margin(Margin::symmetric(20, 6))
            .show(ui, |ui| {
                let avail_w = ui.available_width();
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 7.0;

                    let (dot_color, status_text) = match self.engine_status {
                        EngineStatus::Ready => (p.success, "Native PPTX engine ready"),
                        EngineStatus::Converting => (p.accent, "Processing documents..."),
                        EngineStatus::Success => (p.success, "Merge complete"),
                        EngineStatus::Failed => (p.error, "Merge failed"),
                        EngineStatus::UnsupportedFormat => (p.warning, "Unsupported format"),
                    };
                    let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter()
                        .circle_filled(dot_rect.center(), 3.0, dot_color);
                    ui.label(
                        RichText::new(status_text)
                            .size(FONT_META - 0.5)
                            .color(p.text_secondary),
                    );

                    if !self.last_warnings.is_empty() {
                        let w_count = self.last_warnings.len();
                        let label = if w_count == 1 {
                            "1 warning".to_string()
                        } else {
                            format!("{w_count} warnings")
                        };
                        let resp = ui.add(
                            egui::Button::new(
                                RichText::new(label)
                                    .size(FONT_MICRO)
                                    .strong()
                                    .color(p.warning),
                            )
                            .fill(p.warning_bg)
                            .stroke(Stroke::new(1.0, p.warning_border))
                            .corner_radius(4),
                        );
                        if resp
                            .on_hover_text("Click to toggle conversion warning details")
                            .clicked()
                        {
                            self.active_view = ActiveView::Workspace;
                            self.warnings_expanded = !self.warnings_expanded;
                        }
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if avail_w >= 620.0 {
                            ui.label(
                                RichText::new(
                                    "Ctrl+O Add  ·  Ctrl+Enter Merge  ·  Ctrl+, Settings",
                                )
                                .size(FONT_MICRO)
                                .color(p.text_muted),
                            );
                        }
                        let q_text = match self.queue.len() {
                            0 => "No files queued".to_string(),
                            1 => "1 file queued".to_string(),
                            n => format!("{n} files queued"),
                        };
                        ui.label(
                            RichText::new(q_text)
                                .size(FONT_META - 0.5)
                                .color(p.text_secondary),
                        );
                    });
                });
            });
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
            let frame_resp = Frame::NONE
                .fill(bg)
                .stroke(Stroke::new(
                    if is_hovering_files { 1.4 } else { 1.0 },
                    border,
                ))
                .corner_radius(RADIUS_LG)
                .inner_margin(Margin::symmetric(24, 38))
                .show(ui, |ui| {
                    // Draw subtle opposing wireframe constellations behind outer card edges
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
            let _ = frame_resp;
        } else {
            // Compact secondary drop strip once files are queued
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

    fn render_processing_panel(&self, ui: &mut egui::Ui) {
        let p = self.palette;
        let pct = (self.progress * 100.0).round() as u32;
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
                                    if ui.add(folder_btn).clicked() {
                                        if let Err(e) = open_containing_folder(&summary.output_path)
                                        {
                                            open_err = Some(e);
                                        }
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
                                    if pdf_resp.clicked() {
                                        if let Err(e) = open_file_in_os(&summary.output_path) {
                                            open_err = Some(e);
                                        }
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

    fn render_workspace_view(&mut self, ui: &mut egui::Ui, is_hovering_files: bool) {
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

    fn render_settings_view(&mut self, ui: &mut egui::Ui) {
        let p = self.palette;
        let mut next_appearance: Option<AppearanceMode> = None;
        let mut pick_default_dir = false;
        let mut clear_default_dir = false;

        ui.spacing_mut().item_spacing.y = 14.0;

        // Appearance card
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

        // Default output directory card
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

        // Engine info card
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
                    ("PDF merging", "Lossless Rust (lopdf)"),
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

    fn render_about_view(&self, ui: &mut egui::Ui) {
        let p = self.palette;
        ui.spacing_mut().item_spacing.y = 14.0;

        // Wireframe brand showcase hero card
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

        // Two-column capabilities & shortcuts summary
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

impl eframe::App for LiteMergeApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_events(ui.ctx());

        if self.appearance == AppearanceMode::System {
            let sys_dark = theme::resolve_is_dark(ui.ctx(), self.appearance);
            if sys_dark != self.is_dark {
                self.set_appearance(ui.ctx(), self.appearance);
            }
        }

        self.handle_shortcuts(ui.ctx());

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
            let added = self.add_files(valid, rejected);
            self.spawn_page_count_workers(ui.ctx(), added);
        }

        let p = self.palette;
        let window_w = ui.ctx().content_rect().width();
        let compact_sidebar = window_w < 740.0;

        // Left navigation sidebar
        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(if compact_sidebar { 56.0 } else { 180.0 })
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_sidebar(ui, compact_sidebar);
            });

        // Top Application Header
        egui::Panel::top("header")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_header(ui);
            });

        // Bottom Status Area
        egui::Panel::bottom("status_bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_status_bar(ui);
            });

        // Main Workspace Canvas with subtle corner wireframe constellations
        egui::CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg))
            .show(ui, |ui| {
                wireframe::paint_canvas_network(ui.painter(), ui.max_rect(), p);

                egui::ScrollArea::vertical()
                    .id_salt("workspace_outer_scroll")
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let pad_x = 22.0;
                        let pad_y = 18.0;
                        let avail_rect = ui.available_rect_before_wrap();
                        let max_content_w = 760.0;
                        let inner_avail = (avail_rect.width() - pad_x * 2.0).max(280.0);
                        let content_w = inner_avail.min(max_content_w);
                        let side_pad = ((avail_rect.width() - content_w) * 0.5).max(pad_x);
                        let content_rect = Rect::from_min_size(
                            pos2(avail_rect.left() + side_pad, avail_rect.top() + pad_y),
                            vec2(content_w, (avail_rect.height() - pad_y * 2.0).max(120.0)),
                        );

                        ui.scope_builder(
                            egui::UiBuilder::new()
                                .max_rect(content_rect)
                                .layout(Layout::top_down(Align::Min)),
                            |ui| match self.active_view {
                                ActiveView::Workspace => {
                                    self.render_workspace_view(ui, is_hovering_files);
                                }
                                ActiveView::Settings => {
                                    self.render_settings_view(ui);
                                }
                                ActiveView::About => {
                                    self.render_about_view(ui);
                                }
                            },
                        );
                    });
            });

        match preview::render_pdf_preview_modal(ui.ctx(), &mut self.preview, p) {
            PreviewAction::RequestPage {
                request_id,
                path,
                page_index,
            } => self.spawn_pdf_render(ui.ctx(), request_id, path, page_index),
            PreviewAction::OpenExternal(path) => {
                if let Err(err) = open_file_in_os(&path) {
                    self.preview.error = Some(err);
                }
            }
            PreviewAction::None => {}
        }
    }
}
