use crate::icons;
use crate::theme::{
    FONT_BADGE, FONT_BODY, FONT_LABEL, FONT_META, RADIUS_LG, RADIUS_MD, RADIUS_SM, ThemePalette,
};
use eframe::egui::{
    self, Align, Align2, Color32, ColorImage, CornerRadius, CursorIcon, FontId, Frame, Id, Key,
    Layout, Margin, Modal, Modifiers, Rect, RichText, Sense, Stroke, StrokeKind, TextureHandle,
    TextureOptions, Vec2, epaint::Shadow, pos2, vec2,
};
use hayro::hayro_interpret::InterpreterSettings;
use hayro::hayro_syntax::Pdf;
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{RenderCache, RenderSettings, render};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

const MAX_RENDER_EDGE_PX: f32 = 1800.0;

pub struct RenderedPage {
    pub width: usize,
    pub height: usize,
    pub rgba_premul: Vec<u8>,
    pub page_index: usize,
    pub total_pages: usize,
}

/// Renders a single PDF page to a premultiplied RGBA bitmap offline using `hayro`.
pub fn render_pdf_page(
    path: &Path,
    page_index: usize,
    render_scale: f32,
) -> Result<RenderedPage, String> {
    if !path.is_file() {
        return Err(format!("File not found: {}", path.display()));
    }

    let data = std::fs::read(path).map_err(|e| format!("Failed to read PDF: {e}"))?;
    let pdf = Pdf::new(data).map_err(|e| {
        format!("Unable to open PDF for preview ({e:?}). It may be encrypted or corrupted.")
    })?;

    let pages = pdf.pages();
    let total_pages = pages.len();
    if total_pages == 0 {
        return Err("This PDF contains no pages.".to_string());
    }

    let idx = page_index.min(total_pages - 1);
    let page = pages
        .get(idx)
        .ok_or_else(|| format!("Page {} is unavailable.", idx + 1))?;

    let (base_w, base_h) = page.render_dimensions();
    let max_dim = base_w.max(base_h).max(1.0);
    let safe_scale = render_scale
        .clamp(0.25, 3.0)
        .min(MAX_RENDER_EDGE_PX / max_dim);

    let render_settings = RenderSettings {
        x_scale: safe_scale,
        y_scale: safe_scale,
        bg_color: WHITE,
        ..Default::default()
    };

    let pixmap = catch_unwind(AssertUnwindSafe(|| {
        let cache = RenderCache::new();
        let interpreter_settings = InterpreterSettings::default();
        render(page, &cache, &interpreter_settings, &render_settings)
    }))
    .map_err(|_| "Unexpected error while rendering PDF page.".to_string())?;

    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    if width == 0 || height == 0 {
        return Err("Rendered PDF page is empty.".to_string());
    }

    Ok(RenderedPage {
        width,
        height,
        rgba_premul: pixmap.data_as_u8_slice().to_vec(),
        page_index: idx,
        total_pages,
    })
}

#[derive(Default)]
pub struct PdfPreviewState {
    pub is_open: bool,
    request_id: u64,
    pub path: PathBuf,
    pub file_name: String,
    pub current_page: usize,
    pub total_pages: usize,
    pub zoom: f32,
    pub loading: bool,
    pub error: Option<String>,
    texture: Option<TextureHandle>,
    page_aspect: f32,
}

impl PdfPreviewState {
    pub fn open(&mut self, path: PathBuf, file_name: String) -> (u64, PathBuf, usize) {
        self.is_open = true;
        self.request_id = self.request_id.wrapping_add(1);
        self.path = path.clone();
        self.file_name = file_name;
        self.current_page = 0;
        self.total_pages = 0;
        self.zoom = 1.0;
        self.loading = true;
        self.error = None;
        self.texture = None;
        self.page_aspect = 0.707;
        (self.request_id, path, 0)
    }

    pub fn request_page(&mut self, page_index: usize) -> (u64, PathBuf, usize) {
        self.request_id = self.request_id.wrapping_add(1);
        self.current_page = page_index;
        self.loading = true;
        self.error = None;
        (self.request_id, self.path.clone(), page_index)
    }

    pub fn apply_render_result(
        &mut self,
        ctx: &egui::Context,
        request_id: u64,
        result: Result<RenderedPage, String>,
    ) {
        if !self.is_open || request_id != self.request_id {
            return;
        }
        self.loading = false;
        match result {
            Ok(page) => {
                self.current_page = page.page_index;
                self.total_pages = page.total_pages;
                self.page_aspect = (page.width as f32 / page.height.max(1) as f32).clamp(0.2, 5.0);
                let image = ColorImage::from_rgba_premultiplied(
                    [page.width, page.height],
                    &page.rgba_premul,
                );
                self.texture =
                    Some(ctx.load_texture("pdf_preview_page", image, TextureOptions::LINEAR));
                self.error = None;
            }
            Err(err) => {
                self.texture = None;
                self.error = Some(err);
            }
        }
    }

    pub fn close(&mut self) {
        self.is_open = false;
        self.loading = false;
        self.error = None;
        self.texture = None;
        self.request_id = self.request_id.wrapping_add(1);
    }
}

pub enum PreviewAction {
    None,
    RequestPage {
        request_id: u64,
        path: PathBuf,
        page_index: usize,
    },
    OpenExternal(PathBuf),
}

pub fn render_pdf_preview_modal(
    ctx: &egui::Context,
    state: &mut PdfPreviewState,
    p: ThemePalette,
) -> PreviewAction {
    if !state.is_open {
        return PreviewAction::None;
    }

    let mut action = PreviewAction::None;
    let mut close = false;
    let mut target_page: Option<usize> = None;

    // Keyboard page navigation inside preview modal
    if state.total_pages > 1 {
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowLeft))
            && state.current_page > 0
        {
            target_page = Some(state.current_page - 1);
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowRight))
            && state.current_page + 1 < state.total_pages
        {
            target_page = Some(state.current_page + 1);
        }
    }

    let content_rect = ctx.content_rect();
    let modal_w = (content_rect.width() * 0.88).clamp(460.0, 780.0);
    let modal_h = (content_rect.height() * 0.86).clamp(420.0, 680.0);
    let canvas_h = (modal_h - 118.0).max(200.0);

    let modal = Modal::new(Id::unique("pdf_preview_modal"))
        .backdrop_color(Color32::from_black_alpha(150))
        .frame(
            Frame::NONE
                .fill(p.surface)
                .stroke(Stroke::new(1.0, p.border))
                .corner_radius(RADIUS_LG)
                .inner_margin(Margin::same(14)),
        )
        .show(ctx, |ui| {
            ui.set_width(modal_w);
            ui.spacing_mut().item_spacing.y = 10.0;

            // Header bar
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon_r, _) = ui.allocate_exact_size(Vec2::splat(28.0), Sense::hover());
                icons::paint_file_type(ui.painter(), icon_r, false, p);

                let right_reserve = 190.0;
                let name_w = (modal_w - 44.0 - right_reserve).max(120.0);
                ui.allocate_ui(vec2(name_w, 28.0), |ui| {
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                RichText::new(&state.file_name)
                                    .size(FONT_BODY)
                                    .strong()
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        )
                        .on_hover_text(state.path.to_string_lossy().to_string());
                    });
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    let (x_r, x_resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    if x_resp.hovered() {
                        ui.painter().rect_filled(
                            x_r,
                            CornerRadius::same(RADIUS_SM),
                            p.surface_hover,
                        );
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    icons::paint_close(
                        ui.painter(),
                        x_r,
                        if x_resp.hovered() {
                            p.text_primary
                        } else {
                            p.text_secondary
                        },
                    );
                    if x_resp.on_hover_text("Close preview (Esc)").clicked() {
                        close = true;
                    }

                    // Open in external viewer button
                    let (open_r, open_resp) =
                        ui.allocate_exact_size(vec2(68.0, 26.0), Sense::click());
                    let open_hov = open_resp.hovered();
                    ui.painter().rect_filled(
                        open_r,
                        CornerRadius::same(RADIUS_SM),
                        if open_hov {
                            p.surface_hover
                        } else {
                            p.surface_secondary
                        },
                    );
                    ui.painter().rect_stroke(
                        open_r,
                        CornerRadius::same(RADIUS_SM),
                        Stroke::new(1.0, if open_hov { p.text_muted } else { p.border }),
                        StrokeKind::Inside,
                    );
                    let fg = if open_hov {
                        p.text_primary
                    } else {
                        p.text_secondary
                    };
                    icons::paint_open_external(
                        ui.painter(),
                        Rect::from_center_size(
                            pos2(open_r.left() + 14.0, open_r.center().y),
                            Vec2::splat(12.0),
                        ),
                        fg,
                    );
                    ui.painter().text(
                        pos2(open_r.left() + 25.0, open_r.center().y),
                        Align2::LEFT_CENTER,
                        "Open",
                        FontId::proportional(FONT_META),
                        fg,
                    );
                    if open_hov {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    }
                    if open_resp
                        .on_hover_text("Open PDF in default viewer")
                        .clicked()
                    {
                        action = PreviewAction::OpenExternal(state.path.clone());
                    }

                    if state.total_pages > 0 {
                        Frame::NONE
                            .fill(p.surface_secondary)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(10)
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "Page {} of {}",
                                        state.current_page + 1,
                                        state.total_pages
                                    ))
                                    .size(FONT_BADGE)
                                    .color(p.text_secondary),
                                );
                            });
                    }
                });
            });

            // Subtle divider
            let (sep, _) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
            ui.painter().rect_filled(sep, 0, p.border_subtle);

            // Scrollable PDF page canvas
            Frame::NONE
                .fill(p.bg)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(RADIUS_MD)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    let inner_w = (modal_w - 26.0).max(200.0);
                    ui.set_min_size(vec2(inner_w, canvas_h));

                    if state.loading && state.texture.is_none() {
                        ui.allocate_ui_with_layout(
                            vec2(inner_w, canvas_h),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.add_space(canvas_h * 0.42);
                                ui.add(egui::Spinner::new().size(24.0).color(p.accent));
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Rendering page...")
                                        .size(FONT_META)
                                        .color(p.text_secondary),
                                );
                            },
                        );
                    } else if let Some(err) = &state.error {
                        ui.allocate_ui_with_layout(
                            vec2(inner_w, canvas_h),
                            Layout::top_down(Align::Center),
                            |ui| {
                                ui.add_space(canvas_h * 0.34);
                                let (ic_r, _) =
                                    ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
                                icons::paint_alert_circle(ui.painter(), ic_r, p.error, p.error_bg);
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new("Unable to preview PDF")
                                        .size(FONT_BODY)
                                        .strong()
                                        .color(p.text_primary),
                                );
                                ui.add_space(4.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(err).size(FONT_META).color(p.text_secondary),
                                    )
                                    .wrap(),
                                );
                                ui.add_space(12.0);
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Open in default viewer")
                                                .size(FONT_META)
                                                .color(p.accent_text),
                                        )
                                        .fill(p.accent)
                                        .stroke(Stroke::NONE)
                                        .corner_radius(RADIUS_SM),
                                    )
                                    .clicked()
                                {
                                    action = PreviewAction::OpenExternal(state.path.clone());
                                }
                            },
                        );
                    } else if let Some(tex) = &state.texture {
                        egui::ScrollArea::both()
                            .id_salt("pdf_preview_scroll")
                            .auto_shrink([false, false])
                            .max_height(canvas_h)
                            .show(ui, |ui| {
                                let base_fit_w = (inner_w - 24.0).max(200.0);
                                let base_fit_h = (canvas_h - 24.0).max(200.0);
                                let (fit_w, fit_h) = if base_fit_w / base_fit_h > state.page_aspect
                                {
                                    (base_fit_h * state.page_aspect, base_fit_h)
                                } else {
                                    (base_fit_w, base_fit_w / state.page_aspect)
                                };
                                let draw_size = vec2(fit_w * state.zoom, fit_h * state.zoom);

                                let pad_x = ((ui.available_width() - draw_size.x) * 0.5).max(0.0);
                                let pad_y = ((canvas_h - draw_size.y) * 0.5).max(4.0);

                                ui.vertical(|ui| {
                                    ui.add_space(pad_y);
                                    ui.horizontal(|ui| {
                                        ui.add_space(pad_x);
                                        let (page_r, _) =
                                            ui.allocate_exact_size(draw_size, Sense::hover());
                                        let shadow = Shadow {
                                            offset: [0, 4],
                                            blur: 14,
                                            spread: 0,
                                            color: p.shadow,
                                        };
                                        ui.painter()
                                            .add(shadow.as_shape(page_r, CornerRadius::same(3)));
                                        ui.painter().image(
                                            tex.id(),
                                            page_r,
                                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                        ui.painter().rect_stroke(
                                            page_r,
                                            CornerRadius::same(3),
                                            Stroke::new(1.0, p.border),
                                            StrokeKind::Outside,
                                        );
                                        if state.loading {
                                            ui.painter().rect_filled(
                                                page_r,
                                                CornerRadius::same(3),
                                                Color32::from_black_alpha(70),
                                            );
                                            let sp_r = Rect::from_center_size(
                                                page_r.center(),
                                                Vec2::splat(24.0),
                                            );
                                            ui.put(
                                                sp_r,
                                                egui::Spinner::new()
                                                    .size(20.0)
                                                    .color(Color32::WHITE),
                                            );
                                        }
                                    });
                                    ui.add_space(pad_y);
                                });
                            });
                    }
                });

            // Bottom toolbar: pagination + zoom
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                let has_prev = state.current_page > 0 && state.total_pages > 1;
                let has_next = state.total_pages > 1 && state.current_page + 1 < state.total_pages;

                let prev_btn = egui::Button::new(RichText::new("← Prev").size(FONT_META))
                    .corner_radius(RADIUS_SM)
                    .min_size(vec2(64.0, 26.0));
                if ui
                    .add_enabled(has_prev, prev_btn)
                    .on_hover_text("Previous page (←)")
                    .clicked()
                {
                    target_page = Some(state.current_page - 1);
                }

                let page_text = if state.total_pages > 0 {
                    format!("{} / {}", state.current_page + 1, state.total_pages)
                } else {
                    "—".to_string()
                };
                ui.label(
                    RichText::new(page_text)
                        .size(FONT_META)
                        .color(p.text_secondary),
                );

                let next_btn = egui::Button::new(RichText::new("Next →").size(FONT_META))
                    .corner_radius(RADIUS_SM)
                    .min_size(vec2(64.0, 26.0));
                if ui
                    .add_enabled(has_next, next_btn)
                    .on_hover_text("Next page (→)")
                    .clicked()
                {
                    target_page = Some(state.current_page + 1);
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;

                    let zoom_in = egui::Button::new(RichText::new("+").size(FONT_LABEL).strong())
                        .corner_radius(RADIUS_SM)
                        .min_size(Vec2::splat(26.0));
                    if ui
                        .add_enabled(state.zoom < 2.5, zoom_in)
                        .on_hover_text("Zoom in")
                        .clicked()
                    {
                        state.zoom = (state.zoom + 0.25).min(2.5);
                    }

                    let zoom_pct = (state.zoom * 100.0).round() as u32;
                    let reset_btn = egui::Button::new(
                        RichText::new(format!("{zoom_pct}%"))
                            .size(FONT_META)
                            .color(p.text_secondary),
                    )
                    .fill(Color32::TRANSPARENT)
                    .stroke(Stroke::NONE)
                    .min_size(vec2(44.0, 26.0));
                    if ui
                        .add(reset_btn)
                        .on_hover_text("Reset zoom to 100%")
                        .clicked()
                    {
                        state.zoom = 1.0;
                    }

                    let zoom_out = egui::Button::new(RichText::new("−").size(FONT_LABEL).strong())
                        .corner_radius(RADIUS_SM)
                        .min_size(Vec2::splat(26.0));
                    if ui
                        .add_enabled(state.zoom > 0.5, zoom_out)
                        .on_hover_text("Zoom out")
                        .clicked()
                    {
                        state.zoom = (state.zoom - 0.25).max(0.5);
                    }
                });
            });
        });

    if modal.should_close() || close {
        state.close();
        return PreviewAction::None;
    }

    if let Some(page_idx) = target_page {
        let (request_id, path, page_index) = state.request_page(page_idx);
        return PreviewAction::RequestPage {
            request_id,
            path,
            page_index,
        };
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{
        Document, Object, Stream,
        content::{Content, Operation},
        dictionary,
    };

    fn make_two_page_pdf(path: &Path) {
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
        let mut kids = Vec::new();
        for label in ["PREVIEW_PAGE_ONE", "PREVIEW_PAGE_TWO"] {
            let content = Content {
                operations: vec![
                    Operation::new("BT", vec![]),
                    Operation::new("Tf", vec!["F1".into(), 24.into()]),
                    Operation::new("Td", vec![50.into(), 700.into()]),
                    Operation::new("Tj", vec![Object::string_literal(label)]),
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
            kids.push(page_id.into());
        }
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => kids,
                "Count" => 2,
            }),
        );
        let catalog_id = doc.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => pages_id,
        });
        doc.trailer.set("Root", catalog_id);
        doc.save(path).expect("save pdf");
    }

    #[test]
    fn test_render_pdf_page_valid_and_bounds() {
        let dir = tempfile::Builder::new()
            .prefix("litemerge_preview_test_")
            .tempdir()
            .expect("create temp dir");
        let pdf_path = dir.path().join("sample.pdf");
        make_two_page_pdf(&pdf_path);

        let p0 = render_pdf_page(&pdf_path, 0, 1.0).expect("render page 0");
        assert!(p0.width > 0 && p0.height > 0);
        assert_eq!(p0.rgba_premul.len(), p0.width * p0.height * 4);
        assert_eq!(p0.page_index, 0);
        assert_eq!(p0.total_pages, 2);

        let clamped = render_pdf_page(&pdf_path, 99, 1.0).expect("render clamped page");
        assert_eq!(clamped.page_index, 1);
        assert_eq!(clamped.total_pages, 2);
    }

    #[test]
    fn test_render_pdf_page_corrupted_returns_error() {
        let dir = tempfile::Builder::new()
            .prefix("litemerge_preview_bad_")
            .tempdir()
            .expect("create temp dir");
        let bad_path = dir.path().join("broken.pdf");
        std::fs::write(&bad_path, b"not a valid pdf").expect("write bad pdf");
        assert!(render_pdf_page(&bad_path, 0, 1.0).is_err());
    }
}
