use crate::theme::{RADIUS_SM, ThemePalette};
use eframe::egui::{
    self, Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Vec2, pos2,
};

/// LiteMerge minimalist wireframe convergence brand mark matching the app icon.
pub fn paint_logo(painter: &Painter, rect: Rect, p: ThemePalette) {
    painter.rect_filled(
        rect,
        CornerRadius::same(RADIUS_SM + 1),
        Color32::from_rgb(0x09, 0x09, 0x09),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(RADIUS_SM + 1),
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );

    let c = rect.center();
    let s = rect.height() * 0.34;
    let stroke = Stroke::new(1.15, Color32::from_rgb(0xF5, 0xF5, 0xF5));
    let fine = Stroke::new(0.85, Color32::from_white_alpha(130));

    // Lower-left converging wireframe facet
    let a = [
        pos2(c.x - s, c.y + s * 0.85),
        pos2(c.x - s * 0.72, c.y - s * 0.05),
        pos2(c.x - s * 0.08, c.y - s * 0.08),
        pos2(c.x - s * 0.14, c.y + s * 0.56),
    ];
    // Upper-right converging wireframe facet
    let b = [
        pos2(c.x + s, c.y - s * 0.85),
        pos2(c.x + s * 0.72, c.y + s * 0.05),
        pos2(c.x + s * 0.08, c.y + s * 0.08),
        pos2(c.x + s * 0.14, c.y - s * 0.56),
    ];

    for poly in [&a, &b] {
        for i in 0..4 {
            painter.line_segment([poly[i], poly[(i + 1) % 4]], stroke);
        }
        painter.line_segment([poly[0], poly[2]], fine);
    }
    painter.line_segment([a[2], b[2]], stroke);

    // Central luminous merge nexus
    painter.circle_filled(c, s * 0.28, Color32::from_white_alpha(55));
    painter.circle_filled(c, s * 0.16, Color32::WHITE);
}

/// Clean layered sheets icon for Workspace navigation.
pub fn paint_workspace_icon(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.35, color);
    let back = Rect::from_center_size(pos2(c.x - 1.8, c.y - 1.8), Vec2::new(9.5, 11.0));
    let front = Rect::from_center_size(pos2(c.x + 1.8, c.y + 1.8), Vec2::new(9.5, 11.0));
    painter.rect_stroke(back, CornerRadius::same(2), stroke, StrokeKind::Middle);
    painter.rect_filled(front, CornerRadius::same(2), Color32::from_black_alpha(0));
    painter.rect_stroke(front, CornerRadius::same(2), stroke, StrokeKind::Middle);
}

/// Minimal info/node circle icon for About navigation.
pub fn paint_info_icon(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.35, color);
    painter.circle_stroke(c, 5.8, stroke);
    painter.circle_filled(pos2(c.x, c.y - 2.4), 0.95, color);
    painter.line_segment([pos2(c.x, c.y - 0.3), pos2(c.x, c.y + 3.2)], stroke);
}

/// Upward arrow emerging from a shallow U-tray.
pub fn paint_upload(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let w = rect.width() * 0.34;
    let h = rect.height() * 0.32;
    let stroke = Stroke::new(1.6, color);

    painter.line_segment(
        [pos2(c.x - w, c.y + h * 0.35), pos2(c.x - w, c.y + h)],
        stroke,
    );
    painter.line_segment([pos2(c.x - w, c.y + h), pos2(c.x + w, c.y + h)], stroke);
    painter.line_segment(
        [pos2(c.x + w, c.y + h), pos2(c.x + w, c.y + h * 0.35)],
        stroke,
    );

    painter.line_segment([pos2(c.x, c.y + h * 0.35), pos2(c.x, c.y - h)], stroke);
    painter.line_segment(
        [pos2(c.x - w * 0.55, c.y - h * 0.4), pos2(c.x, c.y - h)],
        stroke,
    );
    painter.line_segment(
        [pos2(c.x + w * 0.55, c.y - h * 0.4), pos2(c.x, c.y - h)],
        stroke,
    );
}

/// Rounded file-type icon tile with restrained red PDF / orange PPTX vector glyph.
pub fn paint_file_type(painter: &Painter, rect: Rect, is_pptx: bool, p: ThemePalette) {
    let (bg, border, fg) = if is_pptx {
        (p.pptx_bg, p.pptx_border, p.pptx_fg)
    } else {
        (p.pdf_bg, p.pdf_border, p.pdf_fg)
    };

    painter.rect_filled(rect, CornerRadius::same(7), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(7),
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );

    let c = rect.center();
    let stroke = Stroke::new(1.3, fg);

    if is_pptx {
        let slide = Rect::from_center_size(c, Vec2::new(15.0, 11.5));
        painter.rect_stroke(slide, CornerRadius::same(2), stroke, StrokeKind::Middle);
        painter.line_segment(
            [
                pos2(slide.left() + 3.0, slide.bottom() - 3.0),
                pos2(slide.left() + 3.0, slide.bottom() - 5.5),
            ],
            Stroke::new(1.5, fg),
        );
        painter.line_segment(
            [
                pos2(slide.left() + 6.5, slide.bottom() - 3.0),
                pos2(slide.left() + 6.5, slide.bottom() - 7.5),
            ],
            Stroke::new(1.5, fg),
        );
        painter.line_segment(
            [
                pos2(slide.left() + 10.0, slide.bottom() - 3.0),
                pos2(slide.left() + 10.0, slide.bottom() - 4.5),
            ],
            Stroke::new(1.5, fg),
        );
    } else {
        let left = c.x - 5.5;
        let right = c.x + 5.5;
        let top = c.y - 7.0;
        let bottom = c.y + 7.0;
        let fold = 3.5;

        let pts = vec![
            pos2(left, top),
            pos2(right - fold, top),
            pos2(right, top + fold),
            pos2(right, bottom),
            pos2(left, bottom),
            pos2(left, top),
        ];
        painter.add(egui::Shape::line(pts, stroke));
        painter.line_segment(
            [pos2(right - fold, top), pos2(right - fold, top + fold)],
            stroke,
        );
        painter.line_segment(
            [pos2(right - fold, top + fold), pos2(right, top + fold)],
            stroke,
        );

        let line_stroke = Stroke::new(1.2, fg.gamma_multiply(0.9));
        painter.line_segment(
            [pos2(left + 2.5, c.y + 0.2), pos2(right - 2.5, c.y + 0.2)],
            line_stroke,
        );
        painter.line_segment(
            [pos2(left + 2.5, c.y + 3.3), pos2(right - 4.0, c.y + 3.3)],
            line_stroke,
        );
    }
}

/// 2x3 grip dots for drag-and-drop handle.
pub fn paint_drag_handle(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let dx = 2.6;
    let dy = 3.8;
    for row in -1..=1 {
        for col in [-1, 1] {
            let pos = pos2(c.x + col as f32 * dx * 0.85, c.y + row as f32 * dy);
            painter.circle_filled(pos, 1.25, color);
        }
    }
}

pub fn paint_chevron_up(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([pos2(c.x - 4.0, c.y + 1.8), pos2(c.x, c.y - 2.2)], stroke);
    painter.line_segment([pos2(c.x, c.y - 2.2), pos2(c.x + 4.0, c.y + 1.8)], stroke);
}

pub fn paint_chevron_down(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([pos2(c.x - 4.0, c.y - 1.8), pos2(c.x, c.y + 2.2)], stroke);
    painter.line_segment([pos2(c.x, c.y + 2.2), pos2(c.x + 4.0, c.y - 1.8)], stroke);
}

pub fn paint_close(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = 3.7;
    let stroke = Stroke::new(1.5, color);
    painter.line_segment([pos2(c.x - r, c.y - r), pos2(c.x + r, c.y + r)], stroke);
    painter.line_segment([pos2(c.x + r, c.y - r), pos2(c.x - r, c.y + r)], stroke);
}

pub fn paint_plus(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = 4.2;
    let stroke = Stroke::new(1.6, color);
    painter.line_segment([pos2(c.x - r, c.y), pos2(c.x + r, c.y)], stroke);
    painter.line_segment([pos2(c.x, c.y - r), pos2(c.x, c.y + r)], stroke);
}

pub fn paint_folder(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let left = c.x - 6.0;
    let right = c.x + 6.0;
    let top = c.y - 4.5;
    let bottom = c.y + 4.5;
    let pts = vec![
        pos2(left, bottom),
        pos2(left, top),
        pos2(left + 4.6, top),
        pos2(left + 6.0, top + 1.8),
        pos2(right, top + 1.8),
        pos2(right, bottom),
        pos2(left, bottom),
    ];
    painter.add(egui::Shape::line(pts, Stroke::new(1.4, color)));
}

/// Two inputs converging into a single output line.
pub fn paint_merge(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.6, color);
    let left = c.x - 5.5;
    let mid = c.x + 0.5;
    let right = c.x + 5.5;

    painter.line_segment([pos2(left, c.y - 3.8), pos2(mid, c.y)], stroke);
    painter.line_segment([pos2(left, c.y + 3.8), pos2(mid, c.y)], stroke);
    painter.line_segment([pos2(mid, c.y), pos2(right, c.y)], stroke);
    painter.line_segment([pos2(right - 2.6, c.y - 2.6), pos2(right, c.y)], stroke);
    painter.line_segment([pos2(right - 2.6, c.y + 2.6), pos2(right, c.y)], stroke);
}

/// Clean 3-row sliders icon.
pub fn paint_settings(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.4, color);
    let rows = [
        (c.y - 4.2, c.x - 2.0),
        (c.y, c.x + 2.2),
        (c.y + 4.2, c.x - 0.8),
    ];
    for (y, knob_x) in rows {
        painter.line_segment([pos2(c.x - 5.5, y), pos2(knob_x - 2.0, y)], stroke);
        painter.line_segment([pos2(knob_x + 2.0, y), pos2(c.x + 5.5, y)], stroke);
        painter.circle_stroke(pos2(knob_x, y), 1.8, stroke);
    }
}

/// Sun (when in dark mode) or moon (when in light mode).
pub fn paint_theme_toggle(painter: &Painter, rect: Rect, is_dark: bool, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.4, color);
    if is_dark {
        painter.circle_stroke(c, 3.3, stroke);
        for i in 0..8 {
            let angle = i as f32 * core::f32::consts::FRAC_PI_4;
            let dir = Vec2::new(angle.cos(), angle.sin());
            painter.line_segment([c + dir * 5.2, c + dir * 6.8], stroke);
        }
    } else {
        let mut pts = Vec::new();
        for i in 0..=16 {
            let a = 0.65 + (i as f32 / 16.0) * 4.5;
            pts.push(c + Vec2::new(a.cos(), a.sin()) * 5.2);
        }
        for i in (0..=12).rev() {
            let a = 0.35 + (i as f32 / 12.0) * 3.85;
            pts.push(pos2(c.x + 2.3, c.y - 1.6) + Vec2::new(a.cos(), a.sin()) * 4.0);
        }
        painter.add(egui::Shape::closed_line(pts, stroke));
    }
}

pub fn paint_check_circle(painter: &Painter, rect: Rect, color: Color32, bg: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    painter.circle_filled(c, r, bg);
    painter.circle_stroke(c, r, Stroke::new(1.5, color));
    let s = r * 0.48;
    let stroke = Stroke::new(1.8, color);
    painter.line_segment(
        [
            pos2(c.x - s, c.y + s * 0.08),
            pos2(c.x - s * 0.22, c.y + s * 0.78),
        ],
        stroke,
    );
    painter.line_segment(
        [
            pos2(c.x - s * 0.22, c.y + s * 0.78),
            pos2(c.x + s, c.y - s * 0.68),
        ],
        stroke,
    );
}

pub fn paint_alert_circle(painter: &Painter, rect: Rect, color: Color32, bg: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    painter.circle_filled(c, r, bg);
    painter.circle_stroke(c, r, Stroke::new(1.5, color));
    painter.line_segment(
        [pos2(c.x, c.y - r * 0.44), pos2(c.x, c.y + r * 0.14)],
        Stroke::new(1.7, color),
    );
    painter.circle_filled(pos2(c.x, c.y + r * 0.44), 1.15, color);
}

pub fn paint_open_external(painter: &Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let stroke = Stroke::new(1.4, color);
    let l = c.x - 5.0;
    let r = c.x + 5.0;
    let t = c.y - 5.0;
    let b = c.y + 5.0;
    let box_pts: Vec<Pos2> = vec![
        pos2(c.x - 0.5, t),
        pos2(l, t),
        pos2(l, b),
        pos2(r, b),
        pos2(r, c.y + 0.5),
    ];
    painter.add(egui::Shape::line(box_pts, stroke));
    painter.line_segment([pos2(c.x - 1.0, c.y + 1.0), pos2(r, t)], stroke);
    painter.line_segment([pos2(r - 3.6, t), pos2(r, t)], stroke);
    painter.line_segment([pos2(r, t + 3.6), pos2(r, t)], stroke);
}
