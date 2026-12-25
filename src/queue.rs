use crate::files::{FileInfo, MergeFileRequest, format_file_size};
use crate::icons;
use crate::theme::{
    FONT_BADGE, FONT_BODY, FONT_HEADING, FONT_META, FONT_MICRO, RADIUS_LG, RADIUS_SM, ThemePalette,
};
use eframe::egui::{
    self, Align, Align2, Area, Color32, CornerRadius, CursorIcon, FontId, Frame, Id, Key, Layout,
    Margin, Order, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2, epaint::Shadow, pos2,
    vec2,
};
use litemerge_core::validate_page_range_syntax;
use std::path::{Path, PathBuf};

pub const ROW_HEIGHT: f32 = 54.0;
pub const ROW_GAP: f32 = 6.0;
pub const ROW_STRIDE: f32 = ROW_HEIGHT + ROW_GAP;
pub const MIN_VISIBLE_ROWS_HEIGHT: f32 = 3.0 * ROW_STRIDE - ROW_GAP;
const RANGE_INPUT_WIDTH: f32 = 76.0;
const ACTIONS_WIDTH: f32 = 88.0 + RANGE_INPUT_WIDTH + 10.0;

#[derive(Debug, Clone)]
pub struct QueuedFile {
    pub id: u64,
    pub info: FileInfo,
    pub page_range: String,
}

#[derive(Debug, Default)]
pub struct DocumentQueue {
    next_id: u64,
    items: Vec<QueuedFile>,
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

impl DocumentQueue {
    /// Appends non-duplicate files without replacing existing queued items.
    /// Returns paths of newly added files so metadata (page/slide counts) can load asynchronously.
    pub fn add_files(&mut self, incoming: Vec<FileInfo>) -> Vec<PathBuf> {
        let mut added_paths = Vec::new();
        for info in incoming {
            let key = path_key(&info.path);
            let exists = self.items.iter().any(|q| path_key(&q.info.path) == key);
            if !exists {
                let path = info.path.clone();
                let id = self.next_id;
                self.next_id = self.next_id.wrapping_add(1);
                self.items.push(QueuedFile {
                    id,
                    info,
                    page_range: String::new(),
                });
                added_paths.push(path);
            }
        }
        added_paths
    }

    pub fn set_page_count(&mut self, path: &Path, pages: u32) {
        let key = path_key(path);
        for item in &mut self.items {
            if path_key(&item.info.path) == key {
                item.info.page_count = Some(pages);
            }
        }
    }

    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.items.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        true
    }

    /// Moves item at `from` into insertion slot `drop_slot` (in `0..=len`).
    pub fn move_by_drop_slot(&mut self, from: usize, drop_slot: usize) -> bool {
        let len = self.items.len();
        if from >= len || drop_slot > len {
            return false;
        }
        let to = if drop_slot > from {
            drop_slot - 1
        } else {
            drop_slot
        };
        self.move_item(from, to)
    }

    #[cfg(test)]
    pub fn move_up(&mut self, idx: usize) -> bool {
        if idx == 0 || idx >= self.items.len() {
            return false;
        }
        self.move_item(idx, idx - 1)
    }

    #[cfg(test)]
    pub fn move_down(&mut self, idx: usize) -> bool {
        if idx + 1 >= self.items.len() {
            return false;
        }
        self.move_item(idx, idx + 1)
    }

    pub fn remove(&mut self, idx: usize) -> Option<FileInfo> {
        if idx >= self.items.len() {
            return None;
        }
        Some(self.items.remove(idx).info)
    }

    pub fn clear(&mut self) {
        self.items.clear();
    }

    #[cfg(test)]
    pub fn paths(&self) -> Vec<PathBuf> {
        self.items.iter().map(|q| q.info.path.clone()).collect()
    }

    pub fn merge_requests(&self) -> Vec<MergeFileRequest> {
        self.items
            .iter()
            .map(|q| {
                let trimmed = q.page_range.trim();
                MergeFileRequest {
                    path: q.info.path.clone(),
                    page_range: (!trimmed.is_empty()).then(|| trimmed.to_string()),
                }
            })
            .collect()
    }

    pub fn first_invalid_page_range(&self) -> Option<(&str, String)> {
        for item in &self.items {
            if let Err(err) = validate_page_range_syntax(&item.page_range, item.info.page_count) {
                return Some((item.info.name.as_str(), err));
            }
        }
        None
    }

    pub fn has_invalid_page_ranges(&self) -> bool {
        self.first_invalid_page_range().is_some()
    }

    pub fn items(&self) -> &[QueuedFile] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|q| q.info.size).sum()
    }

    pub fn total_known_pages(&self) -> u32 {
        self.items.iter().filter_map(|q| q.info.page_count).sum()
    }
}

#[derive(Default)]
pub struct DragReorderState {
    active_id: Option<u64>,
    grab_offset_y: f32,
    drop_slot: Option<usize>,
    drag_width: f32,
}

impl DragReorderState {
    pub fn is_dragging(&self) -> bool {
        self.active_id.is_some()
    }

    pub fn cancel(&mut self) {
        self.active_id = None;
        self.drop_slot = None;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueAction {
    None,
    AddFiles,
    ClearAll,
    Reordered,
    Removed,
    PreviewPdf { path: PathBuf, name: String },
}

/// Computes visual vertical displacement (in px) for a sibling row while dragging.
fn preview_row_offset(idx: usize, drag_from: usize, drop_slot: usize) -> f32 {
    if idx == drag_from {
        return 0.0;
    }
    if drop_slot > drag_from && idx > drag_from && idx < drop_slot {
        -ROW_STRIDE
    } else if drop_slot <= drag_from && idx >= drop_slot && idx < drag_from {
        ROW_STRIDE
    } else {
        0.0
    }
}

fn page_count_label(file: &FileInfo) -> Option<String> {
    let count = file.page_count?;
    let unit = if file.is_presentation {
        if count == 1 { "slide" } else { "slides" }
    } else if count == 1 {
        "page"
    } else {
        "pages"
    };
    Some(format!("{count} {unit}"))
}

struct RowColors {
    bg: Color32,
    border: Color32,
    handle: Color32,
}

struct IconBtnStyle {
    hover_bg: Color32,
    border_hover: Color32,
}

fn paint_row_visuals(
    painter: &egui::Painter,
    rect: Rect,
    display_order: usize,
    file: &FileInfo,
    p: ThemePalette,
    colors: RowColors,
    actions_width: f32,
) {
    painter.rect_filled(rect, CornerRadius::same(RADIUS_SM + 2), colors.bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM + 2),
        Stroke::new(1.0, colors.border),
        StrokeKind::Inside,
    );

    // Drag handle (left)
    let handle_rect = Rect::from_min_size(
        pos2(rect.left() + 6.0, rect.top()),
        vec2(20.0, rect.height()),
    );
    icons::paint_drag_handle(painter, handle_rect, colors.handle);

    // Order number
    let order_pos = pos2(rect.left() + 40.0, rect.center().y);
    painter.text(
        order_pos,
        Align2::RIGHT_CENTER,
        display_order.to_string(),
        FontId::proportional(FONT_META),
        p.text_muted,
    );

    // File type icon tile
    let icon_rect =
        Rect::from_center_size(pos2(rect.left() + 66.0, rect.center().y), Vec2::splat(32.0));
    icons::paint_file_type(painter, icon_rect, file.is_presentation, p);

    // Text column bounds
    let text_left = icon_rect.right() + 12.0;
    let text_right = (rect.right() - actions_width - 10.0).max(text_left + 40.0);
    let max_text_w = text_right - text_left;

    // Filename (truncated with ellipsis using galley)
    let name_job = {
        let mut job = egui::text::LayoutJob::single_section(
            file.name.clone(),
            egui::TextFormat {
                font_id: FontId::proportional(FONT_BODY),
                color: p.text_primary,
                ..Default::default()
            },
        );
        job.wrap = egui::text::TextWrapping {
            max_width: max_text_w,
            max_rows: 1,
            break_anywhere: false,
            overflow_character: Some('…'),
        };
        job
    };
    let name_galley = painter.layout_job(name_job);
    painter.galley(
        pos2(text_left, rect.top() + 10.0),
        name_galley,
        p.text_primary,
    );

    // Metadata line: [PDF/PPTX] · size · N pages
    let meta_y = rect.bottom() - 15.0;
    let mut cursor_x = text_left;

    let ext_label = file.extension.to_ascii_uppercase();
    let (ext_bg, ext_fg) = if file.is_presentation {
        (p.pptx_bg, p.pptx_fg)
    } else {
        (p.pdf_bg, p.pdf_fg)
    };
    let ext_galley =
        painter.layout_no_wrap(ext_label, FontId::proportional(FONT_MICRO - 0.5), ext_fg);
    let pill_w = ext_galley.size().x + 9.0;
    let pill_rect = Rect::from_min_size(pos2(cursor_x, meta_y - 7.0), vec2(pill_w, 14.0));
    painter.rect_filled(pill_rect, CornerRadius::same(3), ext_bg);
    painter.galley(
        pos2(
            pill_rect.left() + 4.5,
            pill_rect.center().y - ext_galley.size().y * 0.5,
        ),
        ext_galley,
        ext_fg,
    );
    cursor_x = pill_rect.right() + 7.0;

    let mut meta_text = format!("·  {}", file.size_formatted);
    if let Some(pages) = page_count_label(file) {
        meta_text.push_str(&format!("  ·  {pages}"));
    }
    if cursor_x < text_right {
        painter.text(
            pos2(cursor_x, meta_y),
            Align2::LEFT_CENTER,
            meta_text,
            FontId::proportional(FONT_META - 0.5),
            p.text_muted,
        );
    }
}

fn paint_icon_button(
    ui: &mut egui::Ui,
    rect: Rect,
    id: Id,
    enabled: bool,
    tooltip: &str,
    style: IconBtnStyle,
    draw_icon: impl FnOnce(&egui::Painter, Rect, bool),
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let resp = ui.interact(rect, id, sense);
    let is_hovered = enabled && resp.hovered();
    let is_down = enabled && resp.is_pointer_button_down_on();

    if is_hovered || is_down {
        let bg = if is_down {
            style.hover_bg.gamma_multiply(1.3)
        } else {
            style.hover_bg
        };
        ui.painter()
            .rect_filled(rect, CornerRadius::same(RADIUS_SM - 1), bg);
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(RADIUS_SM - 1),
            Stroke::new(1.0, style.border_hover),
            StrokeKind::Inside,
        );
    }

    draw_icon(ui.painter(), rect, is_hovered);

    if enabled && is_hovered {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }

    resp.on_hover_text(tooltip)
}

pub fn render_document_queue(
    ui: &mut egui::Ui,
    queue: &mut DocumentQueue,
    drag: &mut DragReorderState,
    p: ThemePalette,
    max_list_height: f32,
    disabled: bool,
    os_files_hovering: bool,
) -> QueueAction {
    let mut action = QueueAction::None;
    let count = queue.len();

    // Queue Header
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;

        ui.label(
            RichText::new("Documents")
                .size(FONT_HEADING)
                .strong()
                .color(p.text_primary),
        );

        let count_text = if count == 1 {
            "1 file".to_string()
        } else {
            format!("{count} files")
        };
        Frame::NONE
            .fill(p.surface_secondary)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(10)
            .inner_margin(Margin::symmetric(8, 2))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(count_text)
                        .size(FONT_BADGE)
                        .strong()
                        .color(p.text_secondary),
                );
            });

        if count > 0 {
            let mut summary = format_file_size(queue.total_bytes());
            let known_pages = queue.total_known_pages();
            if known_pages > 0 {
                let unit = if known_pages == 1 { "page" } else { "pages" };
                summary.push_str(&format!("  ·  {known_pages} {unit}"));
            }
            ui.label(RichText::new(summary).size(FONT_META).color(p.text_muted));
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;

            if count > 0 {
                let clear_btn =
                    egui::Button::new(RichText::new("Clear all").size(FONT_META).color(
                        if disabled {
                            p.text_muted
                        } else {
                            p.text_secondary
                        },
                    ))
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .corner_radius(RADIUS_SM)
                    .min_size(Vec2::new(58.0, 26.0));

                if ui
                    .add_enabled(!disabled, clear_btn)
                    .on_hover_text("Remove all documents from the queue")
                    .clicked()
                {
                    queue.clear();
                    drag.cancel();
                    action = QueueAction::ClearAll;
                }
            }

            // "Add files" button with vector '+' icon
            let add_size = Vec2::new(84.0, 26.0);
            let (add_rect, add_resp) = ui.allocate_exact_size(
                add_size,
                if disabled {
                    Sense::hover()
                } else {
                    Sense::click()
                },
            );
            let add_hover = !disabled && add_resp.hovered();
            ui.painter().rect_filled(
                add_rect,
                CornerRadius::same(RADIUS_SM),
                if add_hover {
                    p.surface_hover
                } else {
                    p.surface_secondary
                },
            );
            ui.painter().rect_stroke(
                add_rect,
                CornerRadius::same(RADIUS_SM),
                Stroke::new(1.0, if add_hover { p.text_muted } else { p.border }),
                StrokeKind::Inside,
            );
            let fg = if disabled {
                p.text_muted
            } else {
                p.text_primary
            };
            icons::paint_plus(
                ui.painter(),
                Rect::from_center_size(
                    pos2(add_rect.left() + 14.0, add_rect.center().y),
                    Vec2::splat(12.0),
                ),
                fg,
            );
            ui.painter().text(
                pos2(add_rect.left() + 26.0, add_rect.center().y),
                Align2::LEFT_CENTER,
                "Add files",
                FontId::proportional(FONT_META),
                fg,
            );
            if add_hover {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }
            if add_resp
                .on_hover_text("Add PDF or PPTX files (Ctrl+O)")
                .clicked()
            {
                action = QueueAction::AddFiles;
            }
        });
    });

    ui.add_space(6.0);

    // Subtle separator beneath header
    let (sep_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(sep_rect, 0, p.border_subtle);
    ui.add_space(8.0);

    if queue.is_empty() {
        return action;
    }

    // Cancel drag with Escape
    if drag.is_dragging() && ui.ctx().input(|i| i.key_pressed(Key::Escape)) {
        drag.cancel();
    }

    // Queue container surface
    let mut pending_move: Option<(usize, usize)> = None;
    let mut pending_remove: Option<usize> = None;
    let mut pending_preview: Option<(PathBuf, String)> = None;
    let mut pending_drop_commit: Option<(usize, usize)> = None;
    let mut pending_range_edit: Option<(usize, String)> = None;
    let mut started_drag: Option<(u64, f32, f32)> = None;
    let mut ghost_info: Option<(usize, FileInfo, f32, f32)> = None;

    let pointer_pos: Option<Pos2> = ui.ctx().input(|i| i.pointer.interact_pos());
    let pointer_released = ui.ctx().input(|i| i.pointer.any_released());

    let drag_from_idx = drag
        .active_id
        .and_then(|aid| queue.items.iter().position(|q| q.id == aid));
    if drag.active_id.is_some() && drag_from_idx.is_none() {
        drag.cancel();
    }

    let outer_frame = Frame::NONE
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(RADIUS_LG)
        .inner_margin(Margin::same(8));

    outer_frame.show(ui, |ui| {
        let scroll_h = max_list_height.min(MIN_VISIBLE_ROWS_HEIGHT);
        egui::ScrollArea::vertical()
            .id_salt("document_queue_scroll")
            .auto_shrink([false, true])
            .max_height(scroll_h)
            .show(ui, |ui| {
                let total_width = ui.available_width();
                let total_height = count as f32 * ROW_STRIDE - ROW_GAP;
                let (list_rect, _) =
                    ui.allocate_exact_size(Vec2::new(total_width, total_height), Sense::hover());

                // Determine current drop slot from pointer Y
                if let (Some(_from), Some(ptr)) = (drag_from_idx, pointer_pos) {
                    let rel_y = (ptr.y - list_rect.top()).clamp(0.0, total_height);
                    let mut slot = 0usize;
                    for i in 0..count {
                        let mid = i as f32 * ROW_STRIDE + ROW_HEIGHT * 0.5;
                        if rel_y > mid {
                            slot = i + 1;
                        }
                    }
                    drag.drop_slot = Some(slot.min(count));
                }

                let active_drop_slot = drag.drop_slot.unwrap_or(0);
                let actions_w = ACTIONS_WIDTH;

                for (idx, queued) in queue.items.iter().enumerate() {
                    let item_id = queued.id;
                    let file = queued.info.clone();
                    let is_dragged = drag_from_idx == Some(idx);

                    let target_offset = match drag_from_idx {
                        Some(from) => preview_row_offset(idx, from, active_drop_slot),
                        None => 0.0,
                    };
                    let anim_offset = ui.ctx().animate_value_with_time(
                        Id::unique(("queue_row_offset", item_id)),
                        target_offset,
                        0.12,
                    );

                    let row_top = list_rect.top() + idx as f32 * ROW_STRIDE + anim_offset;
                    let row_rect = Rect::from_min_size(
                        pos2(list_rect.left(), row_top),
                        vec2(total_width, ROW_HEIGHT),
                    );

                    let base_rect = Rect::from_min_size(
                        pos2(list_rect.left(), list_rect.top() + idx as f32 * ROW_STRIDE),
                        vec2(total_width, ROW_HEIGHT),
                    );
                    let is_hovered = !disabled
                        && drag_from_idx.is_none()
                        && pointer_pos.is_some_and(|pos| base_rect.contains(pos));

                    let hover_t = ui.ctx().animate_bool_responsive(
                        Id::unique(("queue_row_hover", item_id)),
                        is_hovered,
                    );

                    // Draw placeholder slot or normal row
                    if is_dragged {
                        ui.painter().rect_filled(
                            base_rect,
                            CornerRadius::same(RADIUS_SM + 2),
                            p.accent_subtle.gamma_multiply(0.55),
                        );
                        ui.painter().rect_stroke(
                            base_rect,
                            CornerRadius::same(RADIUS_SM + 2),
                            Stroke::new(1.2, p.accent.gamma_multiply(0.65)),
                            StrokeKind::Inside,
                        );

                        if let Some(ptr) = pointer_pos {
                            let ghost_y = (ptr.y - drag.grab_offset_y).clamp(
                                list_rect.top() - 8.0,
                                list_rect.bottom() - ROW_HEIGHT + 8.0,
                            );
                            ghost_info = Some((idx, file.clone(), list_rect.left(), ghost_y));
                        }
                        continue;
                    }

                    let row_bg = p.surface_secondary.lerp_to_gamma(p.surface_hover, hover_t);
                    let row_border = p.border_subtle.lerp_to_gamma(p.border, hover_t);
                    let handle_alpha = 0.48 + 0.52 * hover_t;
                    let handle_color = p.text_muted.gamma_multiply(handle_alpha);

                    paint_row_visuals(
                        ui.painter(),
                        row_rect,
                        idx + 1,
                        &file,
                        p,
                        RowColors {
                            bg: row_bg,
                            border: row_border,
                            handle: handle_color,
                        },
                        actions_w,
                    );

                    // Metadata area: clickable to preview PDF files; hover tooltip shows full path
                    let info_rect = Rect::from_min_max(
                        pos2(row_rect.left() + 28.0, row_rect.top()),
                        pos2(
                            (row_rect.right() - actions_w - 6.0).max(row_rect.left() + 40.0),
                            row_rect.bottom(),
                        ),
                    );
                    let can_preview = !file.is_presentation && !disabled && !drag.is_dragging();
                    let info_resp = ui.interact(
                        info_rect,
                        Id::unique(("queue_row_info", item_id)),
                        if can_preview {
                            Sense::click()
                        } else {
                            Sense::hover()
                        },
                    );
                    if can_preview && info_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    let tip = if can_preview {
                        format!("{}\nClick to preview PDF", file.path.display())
                    } else {
                        file.path.to_string_lossy().to_string()
                    };
                    if info_resp.clone().on_hover_text(tip).clicked() && can_preview {
                        pending_preview = Some((file.path.clone(), file.name.clone()));
                    }

                    // Context menu on right-click
                    if !disabled {
                        info_resp.context_menu(|ui| {
                            ui.set_min_width(148.0);
                            if !file.is_presentation
                                && ui.add(egui::Button::new("Preview PDF")).clicked()
                            {
                                pending_preview = Some((file.path.clone(), file.name.clone()));
                                ui.close();
                            }
                            if !file.is_presentation {
                                ui.separator();
                            }
                            if ui
                                .add_enabled(idx > 0, egui::Button::new("Move up"))
                                .clicked()
                            {
                                pending_move = Some((idx, idx - 1));
                                ui.close();
                            }
                            if ui
                                .add_enabled(idx + 1 < count, egui::Button::new("Move down"))
                                .clicked()
                            {
                                pending_move = Some((idx, idx + 1));
                                ui.close();
                            }
                            if ui
                                .add_enabled(idx > 0, egui::Button::new("Move to top"))
                                .clicked()
                            {
                                pending_move = Some((idx, 0));
                                ui.close();
                            }
                            if ui
                                .add_enabled(idx + 1 < count, egui::Button::new("Move to bottom"))
                                .clicked()
                            {
                                pending_move = Some((idx, count - 1));
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add(egui::Button::new(RichText::new("Remove").color(p.error)))
                                .clicked()
                            {
                                pending_remove = Some(idx);
                                ui.close();
                            }
                        });
                    }

                    // Dedicated drag handle hit zone
                    let handle_rect = Rect::from_min_size(
                        pos2(row_rect.left() + 2.0, row_rect.top()),
                        vec2(26.0, row_rect.height()),
                    );
                    let handle_resp = ui.interact(
                        handle_rect,
                        Id::unique(("queue_drag_handle", item_id)),
                        if disabled || os_files_hovering {
                            Sense::hover()
                        } else {
                            Sense::drag()
                        },
                    );
                    if !disabled && !os_files_hovering && handle_resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::Grab);
                    }
                    if handle_resp.drag_started() && !disabled && !os_files_hovering {
                        let grab_y = pointer_pos
                            .map(|pt| pt.y - row_rect.top())
                            .unwrap_or(ROW_HEIGHT * 0.5);
                        started_drag = Some((item_id, grab_y, total_width));
                    }
                    handle_resp.on_hover_text("Drag to reorder");

                    // Right action buttons: Move up, Move down, Remove
                    let btn_size = Vec2::splat(26.0);
                    let btn_y = row_rect.center().y - btn_size.y * 0.5;
                    let rm_rect =
                        Rect::from_min_size(pos2(row_rect.right() - 8.0 - 26.0, btn_y), btn_size);
                    let down_rect =
                        Rect::from_min_size(pos2(rm_rect.left() - 3.0 - 26.0, btn_y), btn_size);
                    let up_rect =
                        Rect::from_min_size(pos2(down_rect.left() - 3.0 - 26.0, btn_y), btn_size);

                    // Per-file page range input (e.g. "1-3,5")
                    let range_rect = Rect::from_min_size(
                        pos2(up_rect.left() - 8.0 - RANGE_INPUT_WIDTH, btn_y),
                        vec2(RANGE_INPUT_WIDTH, 26.0),
                    );
                    let mut range_text = queued.page_range.clone();
                    let range_validation = validate_page_range_syntax(&range_text, file.page_count);
                    let range_resp = ui.put(
                        range_rect,
                        egui::TextEdit::singleline(&mut range_text)
                            .id(Id::unique(("queue_range", item_id)))
                            .hint_text("All")
                            .font(FontId::proportional(FONT_META - 0.5))
                            .align(Align2::CENTER_CENTER)
                            .margin(Margin::symmetric(5, 4))
                            .interactive(!disabled),
                    );
                    if let Err(err) = &range_validation {
                        ui.painter().rect_stroke(
                            range_rect,
                            CornerRadius::same(RADIUS_SM - 1),
                            Stroke::new(1.0, p.error),
                            StrokeKind::Outside,
                        );
                        range_resp
                            .on_hover_text(format!("Invalid page range: {err}\nExample: 1-3,5"));
                    } else {
                        range_resp
                            .on_hover_text("Page range (e.g. 1-3,5). Leave blank for all pages.");
                    }
                    if range_text != queued.page_range {
                        pending_range_edit = Some((idx, range_text));
                    }

                    let icon_alpha = 0.58 + 0.42 * hover_t;
                    let up_enabled = !disabled && idx > 0;
                    let down_enabled = !disabled && idx + 1 < count;

                    if paint_icon_button(
                        ui,
                        up_rect,
                        Id::unique(("queue_up", item_id)),
                        up_enabled,
                        "Move up",
                        IconBtnStyle {
                            hover_bg: p.surface_hover,
                            border_hover: p.border,
                        },
                        |painter, r, hov| {
                            let c = if !up_enabled {
                                p.text_muted.gamma_multiply(0.35)
                            } else if hov {
                                p.text_primary
                            } else {
                                p.text_secondary.gamma_multiply(icon_alpha)
                            };
                            icons::paint_chevron_up(painter, r, c);
                        },
                    )
                    .clicked()
                    {
                        pending_move = Some((idx, idx - 1));
                    }

                    if paint_icon_button(
                        ui,
                        down_rect,
                        Id::unique(("queue_down", item_id)),
                        down_enabled,
                        "Move down",
                        IconBtnStyle {
                            hover_bg: p.surface_hover,
                            border_hover: p.border,
                        },
                        |painter, r, hov| {
                            let c = if !down_enabled {
                                p.text_muted.gamma_multiply(0.35)
                            } else if hov {
                                p.text_primary
                            } else {
                                p.text_secondary.gamma_multiply(icon_alpha)
                            };
                            icons::paint_chevron_down(painter, r, c);
                        },
                    )
                    .clicked()
                    {
                        pending_move = Some((idx, idx + 1));
                    }

                    if paint_icon_button(
                        ui,
                        rm_rect,
                        Id::unique(("queue_rm", item_id)),
                        !disabled,
                        "Remove file",
                        IconBtnStyle {
                            hover_bg: p.error_bg,
                            border_hover: p.error_border,
                        },
                        |painter, r, hov| {
                            let c = if disabled {
                                p.text_muted.gamma_multiply(0.35)
                            } else if hov {
                                p.error
                            } else {
                                p.text_secondary.gamma_multiply(icon_alpha)
                            };
                            icons::paint_close(painter, r, c);
                        },
                    )
                    .clicked()
                    {
                        pending_remove = Some(idx);
                    }
                }

                // Crisp accent drop-position indicator line
                if let Some(from) = drag_from_idx {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    if let Some(slot) = drag.drop_slot {
                        let line_y = if slot == 0 {
                            list_rect.top() - 2.0
                        } else if slot >= count {
                            list_rect.bottom() + 2.0
                        } else {
                            list_rect.top() + slot as f32 * ROW_STRIDE - ROW_GAP * 0.5
                        };

                        // Only draw line when dropping somewhere that actually changes order
                        let target_idx = if slot > from { slot - 1 } else { slot };
                        if target_idx != from {
                            let left_x = list_rect.left() + 4.0;
                            let right_x = list_rect.right() - 4.0;
                            ui.painter().line_segment(
                                [pos2(left_x, line_y), pos2(right_x, line_y)],
                                Stroke::new(2.0, p.accent),
                            );
                            ui.painter()
                                .circle_filled(pos2(left_x, line_y), 3.0, p.accent);
                            ui.painter()
                                .circle_filled(pos2(right_x, line_y), 3.0, p.accent);
                        }

                        if pointer_released {
                            pending_drop_commit = Some((from, slot));
                        }
                    }
                }
            });
    });

    // Render elevated floating ghost row while dragging
    if let Some((from_idx, file, ghost_x, ghost_y)) = ghost_info {
        let w = drag.drag_width.max(240.0);
        Area::new(Id::unique("drag_row_ghost"))
            .order(Order::Tooltip)
            .interactable(false)
            .fixed_pos(pos2(ghost_x, ghost_y))
            .show(ui.ctx(), |ui| {
                let shadow = Shadow {
                    offset: [0, 8],
                    blur: 18,
                    spread: 0,
                    color: p.shadow,
                };
                let (rect, _) = ui.allocate_exact_size(vec2(w, ROW_HEIGHT), Sense::hover());
                ui.painter()
                    .add(shadow.as_shape(rect, CornerRadius::same(RADIUS_SM + 2)));
                paint_row_visuals(
                    ui.painter(),
                    rect,
                    from_idx + 1,
                    &file,
                    p,
                    RowColors {
                        bg: p.surface_hover,
                        border: p.accent,
                        handle: p.accent,
                    },
                    ACTIONS_WIDTH,
                );
            });
    }

    // Apply state transitions cleanly after iteration
    if let Some((idx, new_range)) = pending_range_edit
        && let Some(item) = queue.items.get_mut(idx)
    {
        item.page_range = new_range;
    }

    if let Some((id, grab_offset_y, width)) = started_drag {
        drag.active_id = Some(id);
        drag.grab_offset_y = grab_offset_y;
        drag.drag_width = width;
    }

    if let Some((from, slot)) = pending_drop_commit {
        drag.cancel();
        if queue.move_by_drop_slot(from, slot) {
            action = QueueAction::Reordered;
        }
    } else if let Some((from, to)) = pending_move {
        if queue.move_item(from, to) {
            action = QueueAction::Reordered;
        }
    } else if let Some(idx) = pending_remove {
        if queue.remove(idx).is_some() {
            action = QueueAction::Removed;
        }
    } else if let Some((path, name)) = pending_preview {
        action = QueueAction::PreviewPdf { path, name };
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::files::run_merge_pipeline;
    use lopdf::{
        Document, Object, Stream,
        content::{Content, Operation},
        dictionary,
    };
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn fake_info(name: &str, is_pptx: bool, size: u64) -> FileInfo {
        FileInfo {
            path: PathBuf::from(format!("C:/tmp/{name}")),
            name: name.to_string(),
            size,
            size_formatted: format_file_size(size),
            extension: if is_pptx { "pptx" } else { "pdf" }.to_string(),
            is_presentation: is_pptx,
            page_count: Some(1),
        }
    }

    fn make_pdf_with_text(path: &Path, text: &str) {
        let mut doc = Document::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font_id = doc.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Helvetica",
        });
        let resources_id = doc.add_object(dictionary! {
            "Font" => dictionary! { "F1" => font_id },
        });
        let content = Content {
            operations: vec![
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec!["F1".into(), 24.into()]),
                Operation::new("Td", vec![50.into(), 700.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ],
        };
        let content_id = doc.add_object(Stream::new(dictionary! {}, content.encode().unwrap()));
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
            "Resources" => resources_id,
            "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        });
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![page_id.into()],
                "Count" => 1,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).expect("save pdf");
    }

    fn make_minimal_pptx_with_text(path: &Path, text: &str) {
        let mut buf = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut buf);
            let mut zip = zip::ZipWriter::new(cursor);
            let opts = SimpleFileOptions::default();

            let mut write = |name: &str, body: &str| {
                zip.start_file(name, opts).expect("start file");
                zip.write_all(body.as_bytes()).expect("write body");
            };

            write(
                "[Content_Types].xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Default Extension="xml" ContentType="application/xml"/>
  <Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>
  <Override PartName="/ppt/slides/slide1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slide+xml"/>
  <Override PartName="/ppt/slideLayouts/slideLayout1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml"/>
  <Override PartName="/ppt/slideMasters/slideMaster1.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml"/>
  <Override PartName="/ppt/theme/theme1.xml" ContentType="application/vnd.openxmlformats-officedocument.theme+xml"/>
</Types>"#,
            );
            write(
                "_rels/.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="ppt/presentation.xml"/>
</Relationships>"#,
            );
            write(
                "ppt/presentation.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:presentation xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst>
  <p:sldIdLst><p:sldId id="256" r:id="rId2"/></p:sldIdLst>
  <p:sldSz cx="12192000" cy="6858000" type="screen16x9"/>
  <p:notesSz cx="6858000" cy="9144000"/>
</p:presentation>"#,
            );
            write(
                "ppt/_rels/presentation.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="slideMasters/slideMaster1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide1.xml"/>
  <Relationship Id="rId3" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="theme/theme1.xml"/>
</Relationships>"#,
            );
            write(
                "ppt/slideMasters/slideMaster1.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldMaster xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
  <p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
  <p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
</p:sldMaster>"#,
            );
            write(
                "ppt/slideMasters/_rels/slideMaster1.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
  <Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme" Target="../theme/theme1.xml"/>
</Relationships>"#,
            );
            write(
                "ppt/slideLayouts/slideLayout1.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sldLayout xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" type="blank">
  <p:cSld><p:spTree><p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/></p:spTree></p:cSld>
</p:sldLayout>"#,
            );
            write(
                "ppt/slideLayouts/_rels/slideLayout1.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideMaster" Target="../slideMasters/slideMaster1.xml"/>
</Relationships>"#,
            );
            write(
                "ppt/theme/theme1.xml",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="LiteMerge">
  <a:themeElements>
    <a:clrScheme name="Office">
      <a:dk1><a:srgbClr val="000000"/></a:dk1><a:lt1><a:srgbClr val="FFFFFF"/></a:lt1>
      <a:dk2><a:srgbClr val="1F497D"/></a:dk2><a:lt2><a:srgbClr val="EEECE1"/></a:lt2>
      <a:accent1><a:srgbClr val="4F81BD"/></a:accent1><a:accent2><a:srgbClr val="C0504D"/></a:accent2>
      <a:accent3><a:srgbClr val="9BBB59"/></a:accent3><a:accent4><a:srgbClr val="8064A2"/></a:accent4>
      <a:accent5><a:srgbClr val="4BACC6"/></a:accent5><a:accent6><a:srgbClr val="F79646"/></a:accent6>
      <a:hlink><a:srgbClr val="0000FF"/></a:hlink><a:folHlink><a:srgbClr val="800080"/></a:folHlink>
    </a:clrScheme>
    <a:fontScheme name="Office">
      <a:majorFont><a:latin typeface="Calibri"/></a:majorFont>
      <a:minorFont><a:latin typeface="Calibri"/></a:minorFont>
    </a:fontScheme>
    <a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst><a:lnStyleLst><a:ln w="9525"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>
  </a:themeElements>
</a:theme>"#,
            );
            let slide = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<p:sld xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main">
  <p:cSld><p:spTree>
    <p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr/>
    <p:sp>
      <p:nvSpPr><p:cNvPr id="2" name="Title"/><p:cNvSpPr/><p:nvPr/></p:nvSpPr>
      <p:spPr><a:xfrm><a:off x="914400" y="914400"/><a:ext cx="9144000" cy="1200000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr>
      <p:txBody><a:bodyPr/><a:lstStyle/><a:p><a:r><a:rPr lang="en-US" sz="2800"/><a:t>{text}</a:t></a:r></a:p></p:txBody>
    </p:sp>
  </p:spTree></p:cSld>
</p:sld>"#
            );
            write("ppt/slides/slide1.xml", &slide);
            write(
                "ppt/slides/_rels/slide1.xml.rels",
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slideLayout" Target="../slideLayouts/slideLayout1.xml"/>
</Relationships>"#,
            );

            zip.finish().expect("finish zip");
        }
        std::fs::write(path, buf).expect("write pptx");
    }

    #[test]
    fn test_reorder_pdfs_and_pptxs_and_mixed() {
        // 1. Two PDFs
        let mut q = DocumentQueue::default();
        q.add_files(vec![
            fake_info("a.pdf", false, 100),
            fake_info("b.pdf", false, 200),
        ]);
        assert!(q.move_by_drop_slot(0, 2));
        assert_eq!(q.items()[0].info.name, "b.pdf");
        assert_eq!(q.items()[1].info.name, "a.pdf");

        // 2. Two PPTXs
        let mut qp = DocumentQueue::default();
        qp.add_files(vec![
            fake_info("deck1.pptx", true, 300),
            fake_info("deck2.pptx", true, 400),
        ]);
        assert!(qp.move_by_drop_slot(1, 0));
        assert_eq!(qp.items()[0].info.name, "deck2.pptx");
        assert_eq!(qp.items()[1].info.name, "deck1.pptx");

        // 3. Mixed PDF & PPTX with drop-slot edge cases
        let mut qm = DocumentQueue::default();
        qm.add_files(vec![
            fake_info("one.pdf", false, 10),
            fake_info("two.pptx", true, 20),
            fake_info("three.pdf", false, 30),
            fake_info("four.pptx", true, 40),
        ]);
        // Dropping onto own slot or immediately adjacent slot is a no-op
        assert!(!qm.move_by_drop_slot(1, 1));
        assert!(!qm.move_by_drop_slot(1, 2));
        // Move index 0 down past index 2 (drop_slot 3 -> target index 2)
        assert!(qm.move_by_drop_slot(0, 3));
        assert_eq!(
            qm.items()
                .iter()
                .map(|i| i.info.name.as_str())
                .collect::<Vec<_>>(),
            vec!["two.pptx", "three.pdf", "one.pdf", "four.pptx"]
        );
        // Move index 3 up before index 1 (drop_slot 1 -> target index 1)
        assert!(qm.move_by_drop_slot(3, 1));
        assert_eq!(
            qm.items()
                .iter()
                .map(|i| i.info.name.as_str())
                .collect::<Vec<_>>(),
            vec!["two.pptx", "four.pptx", "three.pdf", "one.pdf"]
        );
    }

    #[test]
    fn test_move_up_down_remove_clear_and_large_queue() {
        let mut q = DocumentQueue::default();
        let batch: Vec<FileInfo> = (0..150)
            .map(|i| {
                fake_info(
                    &format!("doc_{i}.{}", if i % 2 == 0 { "pdf" } else { "pptx" }),
                    i % 2 == 1,
                    1000 + i as u64,
                )
            })
            .collect();
        let added = q.add_files(batch);
        assert_eq!(added.len(), 150);
        assert_eq!(q.len(), 150);

        // Duplicate add is ignored
        assert!(
            q.add_files(vec![fake_info("doc_0.pdf", false, 1000)])
                .is_empty()
        );
        assert_eq!(q.len(), 150);

        // Boundary no-ops
        assert!(!q.move_up(0));
        assert!(!q.move_down(149));

        // Move up & down
        assert!(q.move_down(0));
        assert_eq!(q.items()[0].info.name, "doc_1.pptx");
        assert_eq!(q.items()[1].info.name, "doc_0.pdf");
        assert!(q.move_up(1));
        assert_eq!(q.items()[0].info.name, "doc_0.pdf");

        // Remove individual file
        let removed = q.remove(50).expect("remove item 50");
        assert_eq!(removed.name, "doc_50.pdf");
        assert_eq!(q.len(), 149);

        // Clear all
        q.clear();
        assert!(q.is_empty());
        assert_eq!(q.total_bytes(), 0);
    }

    #[test]
    fn test_reorder_mixed_queue_preserves_merge_order() {
        let dir = tempfile::Builder::new()
            .prefix("litemerge_reorder_merge_")
            .tempdir()
            .expect("create temp dir");

        let p_pdf = dir.path().join("alpha.pdf");
        let p_pptx = dir.path().join("beta.pptx");
        let out = dir.path().join("merged.pdf");

        make_pdf_with_text(&p_pdf, "ALPHA_PDF_FIRST");
        make_minimal_pptx_with_text(&p_pptx, "BETA_PPTX_SECOND");

        let mut q = DocumentQueue::default();
        q.add_files(vec![
            FileInfo {
                path: p_pdf.clone(),
                name: "alpha.pdf".into(),
                size: 100,
                size_formatted: "100 B".into(),
                extension: "pdf".into(),
                is_presentation: false,
                page_count: Some(1),
            },
            FileInfo {
                path: p_pptx.clone(),
                name: "beta.pptx".into(),
                size: 100,
                size_formatted: "100 B".into(),
                extension: "pptx".into(),
                is_presentation: true,
                page_count: Some(1),
            },
        ]);

        // Reorder so PPTX comes before PDF
        assert!(q.move_by_drop_slot(1, 0));
        assert_eq!(q.items()[0].info.name, "beta.pptx");
        assert_eq!(q.items()[1].info.name, "alpha.pdf");

        let summary = run_merge_pipeline(&q.paths(), &out, |_, _| {})
            .expect("merge after reorder should succeed");
        assert_eq!(summary.total_pages, 2);

        let merged = Document::load(&summary.output_path).expect("load merged pdf");
        let p1 = merged.extract_text(&[1]).unwrap_or_default();
        let p2 = merged.extract_text(&[2]).unwrap_or_default();
        let norm = |s: String| s.split_whitespace().collect::<Vec<_>>().join(" ");
        assert!(
            norm(p1.clone()).contains("BETA_PPTX_SECOND"),
            "page 1 was: {p1}"
        );
        assert!(
            norm(p2.clone()).contains("ALPHA_PDF_FIRST"),
            "page 2 was: {p2}"
        );
    }

    #[test]
    fn test_min_visible_rows_height_fits_three_rows() {
        const {
            assert!(MIN_VISIBLE_ROWS_HEIGHT >= 3.0 * ROW_HEIGHT + 2.0 * ROW_GAP);
        }
    }

    #[test]
    fn test_page_ranges_follow_reorder_and_validate() {
        let mut q = DocumentQueue::default();
        let mut pdf_info = fake_info("a.pdf", false, 100);
        pdf_info.page_count = Some(5);
        let mut pptx_info = fake_info("b.pptx", true, 200);
        pptx_info.page_count = Some(3);
        q.add_files(vec![pdf_info, pptx_info]);

        q.items[0].page_range = "1-2,5".to_string();
        q.items[1].page_range = "2".to_string();
        assert!(!q.has_invalid_page_ranges());

        // Reorder preserves each file's attached page range
        assert!(q.move_by_drop_slot(1, 0));
        let reqs = q.merge_requests();
        assert_eq!(reqs[0].page_range.as_deref(), Some("2"));
        assert_eq!(reqs[1].page_range.as_deref(), Some("1-2,5"));

        // Invalid syntax and out-of-bounds are detected
        q.items[0].page_range = "1-9".to_string();
        assert!(q.has_invalid_page_ranges());
        let (bad_name, _) = q.first_invalid_page_range().expect("should detect invalid");
        assert_eq!(bad_name, "b.pptx");
    }
}
