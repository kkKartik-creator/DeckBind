mod about;
mod settings;
mod workspace;

use crate::files::{
    self, FileInfo, MergeSummary, PipelineError, compose_output_path, count_document_pages,
    open_file_in_os, parse_file_info, pick_input_files, pick_output_folder,
};
use crate::icons;
use crate::preview::{self, PdfPreviewState, PreviewAction, RenderedPage};
use crate::queue::{DocumentQueue, DragReorderState};
use crate::theme::{
    self, AppearanceMode, FONT_BADGE, FONT_HEADING, FONT_LABEL, FONT_META, FONT_MICRO, RADIUS_SM,
    ThemePalette,
};
use crate::wireframe;
use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, FontId, Frame, Key, KeyboardShortcut, Layout,
    Margin, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, pos2, vec2,
};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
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
    Cancelled,
    Error {
        title: String,
        message: String,
        can_retry: bool,
    },
}

/// Ensures a worker panic is converted into a clean `PipelineError` so the UI never hangs.
fn run_merge_guarded<F>(f: F) -> Result<MergeSummary, PipelineError>
where
    F: FnOnce() -> Result<MergeSummary, PipelineError>,
{
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| {
        Err(PipelineError::Failed(
            "An unexpected internal error occurred during conversion/merging.".to_string(),
        ))
    })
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
    cancel_flag: Option<Arc<AtomicBool>>,
    cancel_requested: bool,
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
            cancel_flag: None,
            cancel_requested: false,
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
                    self.cancel_flag = None;
                    self.cancel_requested = false;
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
                        Err(PipelineError::Cancelled) => {
                            self.engine_status = EngineStatus::Ready;
                            self.progress = 0.0;
                            self.progress_step.clear();
                            self.result_panel = Some(ResultPanel::Cancelled);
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
                } else if let Some(first) = self.queue.items().first()
                    && let Some(parent) = first.info.path.parent()
                {
                    self.output_dir = parent.to_string_lossy().to_string();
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
        !self.is_merging
            && !self.queue.is_empty()
            && !self.output_dir.trim().is_empty()
            && !self.queue.has_invalid_page_ranges()
    }

    fn start_merge(&mut self, ctx: &egui::Context) {
        if self.is_merging || self.queue.is_empty() {
            return;
        }
        if let Some((name, err)) = self.queue.first_invalid_page_range() {
            self.result_panel = Some(ResultPanel::Error {
                title: format!("Invalid page range for '{name}'"),
                message: format!("{err} Example: 1-3,5 (or leave blank for all pages)."),
                can_retry: false,
            });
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
        let requests = self.queue.merge_requests();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let worker_cancel = Arc::clone(&cancel_flag);

        self.active_view = ActiveView::Workspace;
        self.is_merging = true;
        self.cancel_flag = Some(cancel_flag);
        self.cancel_requested = false;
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
            let result = run_merge_guarded(|| {
                files::run_merge_pipeline_with_options(
                    &requests,
                    &output_path,
                    Some(&worker_cancel),
                    |progress, step| {
                        let _ = prog_tx.send(WorkerEvent::MergeProgress { progress, step });
                        prog_ctx.request_repaint();
                    },
                )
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

                if !compact {
                    ui.label(
                        RichText::new("WORKSPACE")
                            .size(FONT_MICRO - 0.5)
                            .strong()
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);
                }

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

                ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;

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

        egui::Panel::left("sidebar")
            .resizable(false)
            .exact_size(if compact_sidebar { 56.0 } else { 180.0 })
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_sidebar(ui, compact_sidebar);
            });

        egui::Panel::top("header")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_header(ui);
            });

        egui::Panel::bottom("status_bar")
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(p.bg_secondary))
            .show(ui, |ui| {
                self.render_status_bar(ui);
            });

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_run_merge_guarded_recovers_from_panic() {
        let res = run_merge_guarded(|| panic!("simulated converter panic"));
        match res {
            Err(PipelineError::Failed(msg)) => {
                assert!(msg.contains("unexpected internal error"), "got: {msg}");
            }
            other => panic!("expected PipelineError::Failed, got {other:?}"),
        }
    }
}
