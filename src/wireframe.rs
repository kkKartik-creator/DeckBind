use crate::theme::ThemePalette;
use eframe::egui::{Painter, Pos2, Rect, Stroke, pos2};

fn paint_mesh(
    painter: &Painter,
    nodes: &[Pos2],
    edges: &[(usize, usize)],
    line_stroke: Stroke,
    node_color: eframe::egui::Color32,
    node_radius: f32,
) {
    for &(a, b) in edges {
        painter.line_segment([nodes[a], nodes[b]], line_stroke);
    }
    for &n in nodes {
        painter.circle_filled(n, node_radius, node_color);
    }
}

/// Delicate triangulated wireframe constellations anchored strictly in outer canvas corners
/// (top-right and bottom-left) echoing the diagonal reference composition without cluttering text.
pub fn paint_canvas_network(painter: &Painter, rect: Rect, p: ThemePalette) {
    let line = Stroke::new(0.9, p.wire_line);
    let accent_line = Stroke::new(1.0, p.wire_line_strong.gamma_multiply(0.55));

    // Top-right corner constellation
    let r = rect.right();
    let t = rect.top();
    let tr_nodes = [
        pos2(r - 18.0, t + 14.0),
        pos2(r - 78.0, t + 26.0),
        pos2(r - 36.0, t + 72.0),
        pos2(r - 122.0, t + 54.0),
        pos2(r - 86.0, t + 108.0),
        pos2(r - 18.0, t + 132.0),
        pos2(r - 168.0, t + 18.0),
        pos2(r - 152.0, t + 92.0),
    ];
    let tr_edges = [
        (0, 1),
        (0, 2),
        (1, 2),
        (1, 3),
        (2, 4),
        (3, 4),
        (2, 5),
        (4, 5),
        (1, 6),
        (3, 6),
        (3, 7),
        (4, 7),
    ];
    paint_mesh(
        painter,
        &tr_nodes,
        &tr_edges,
        line,
        p.wire_node.gamma_multiply(0.65),
        1.6,
    );
    painter.line_segment([tr_nodes[1], tr_nodes[2]], accent_line);
    painter.circle_filled(tr_nodes[2], 2.2, p.wire_node);

    // Bottom-left corner constellation
    let l = rect.left();
    let b = rect.bottom();
    let bl_nodes = [
        pos2(l + 16.0, b - 18.0),
        pos2(l + 74.0, b - 28.0),
        pos2(l + 32.0, b - 76.0),
        pos2(l + 118.0, b - 56.0),
        pos2(l + 82.0, b - 112.0),
        pos2(l + 14.0, b - 134.0),
        pos2(l + 164.0, b - 20.0),
        pos2(l + 148.0, b - 94.0),
    ];
    let bl_edges = [
        (0, 1),
        (0, 2),
        (1, 2),
        (1, 3),
        (2, 4),
        (3, 4),
        (2, 5),
        (4, 5),
        (1, 6),
        (3, 6),
        (3, 7),
        (4, 7),
    ];
    paint_mesh(
        painter,
        &bl_nodes,
        &bl_edges,
        line,
        p.wire_node.gamma_multiply(0.65),
        1.6,
    );
    painter.line_segment([bl_nodes[1], bl_nodes[2]], accent_line);
    painter.circle_filled(bl_nodes[2], 2.2, p.wire_node);
}

/// Opposing wireframe convergence constellations on the left and right edges of the empty upload card.
pub fn paint_upload_convergence(painter: &Painter, rect: Rect, p: ThemePalette, active: bool) {
    if rect.width() < 320.0 {
        return;
    }
    let mul = if active { 1.45 } else { 0.9 };
    let line = Stroke::new(0.95, p.wire_line_strong.gamma_multiply(0.6 * mul));
    let node_c = p.wire_node.gamma_multiply(0.75 * mul);
    let cy = rect.center().y;

    // Left converging geometric web
    let l = rect.left();
    let left_nodes = [
        pos2(l + 18.0, cy - 52.0),
        pos2(l + 58.0, cy - 30.0),
        pos2(l + 24.0, cy + 4.0),
        pos2(l + 96.0, cy - 6.0),
        pos2(l + 56.0, cy + 36.0),
        pos2(l + 18.0, cy + 56.0),
        pos2(l + 132.0, cy - 22.0),
    ];
    let left_edges = [
        (0, 1),
        (0, 2),
        (1, 2),
        (1, 3),
        (2, 3),
        (2, 4),
        (3, 4),
        (4, 5),
        (2, 5),
        (1, 6),
        (3, 6),
    ];
    paint_mesh(painter, &left_nodes, &left_edges, line, node_c, 1.7);

    // Right converging geometric web (mirrored)
    let r = rect.right();
    let right_nodes = [
        pos2(r - 18.0, cy + 52.0),
        pos2(r - 58.0, cy + 30.0),
        pos2(r - 24.0, cy - 4.0),
        pos2(r - 96.0, cy + 6.0),
        pos2(r - 56.0, cy - 36.0),
        pos2(r - 18.0, cy - 56.0),
        pos2(r - 132.0, cy + 22.0),
    ];
    paint_mesh(painter, &right_nodes, &left_edges, line, node_c, 1.7);
}

/// Refined diagonal two-form convergence graphic for the About hero card.
pub fn paint_brand_showcase(painter: &Painter, rect: Rect, p: ThemePalette) {
    let cx = rect.center().x;
    let cy = rect.center().y;
    let span_x = (rect.width() * 0.42).min(240.0);
    let span_y = (rect.height() * 0.36).min(56.0);

    let line = Stroke::new(1.0, p.wire_line_strong.gamma_multiply(0.85));
    let fine = Stroke::new(0.85, p.wire_line);

    let left_form = [
        pos2(cx - span_x, cy + span_y * 0.9),
        pos2(cx - span_x * 0.72, cy + span_y * 0.1),
        pos2(cx - span_x * 0.34, cy - span_y * 0.18),
        pos2(cx - span_x * 0.22, cy + span_y * 0.48),
        pos2(cx - span_x * 0.56, cy + span_y * 0.56),
    ];
    let right_form = [
        pos2(cx + span_x, cy - span_y * 0.9),
        pos2(cx + span_x * 0.72, cy - span_y * 0.1),
        pos2(cx + span_x * 0.34, cy + span_y * 0.18),
        pos2(cx + span_x * 0.22, cy - span_y * 0.48),
        pos2(cx + span_x * 0.56, cy - span_y * 0.56),
    ];
    let form_edges = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (0, 2),
        (1, 3),
        (4, 1),
        (4, 3),
    ];

    paint_mesh(painter, &left_form, &form_edges, line, p.wire_node, 2.0);
    paint_mesh(painter, &right_form, &form_edges, line, p.wire_node, 2.0);

    // Subtle bridging filaments connecting the opposing geometric forms across the center
    painter.line_segment([left_form[2], right_form[2]], fine);
    painter.line_segment([left_form[3], right_form[3]], fine);
    painter.line_segment([left_form[1], right_form[3]], fine);
    painter.line_segment([right_form[1], left_form[3]], fine);
}

/// Subtle animated node connection accent on the right edge of the processing card.
pub fn paint_processing_mesh(painter: &Painter, rect: Rect, p: ThemePalette, progress: f32) {
    let r = rect.right() - 10.0;
    let cy = rect.center().y;
    let nodes = [
        pos2(r - 78.0, cy - 12.0),
        pos2(r - 52.0, cy + 10.0),
        pos2(r - 28.0, cy - 8.0),
        pos2(r - 6.0, cy + 8.0),
    ];
    let active_idx =
        ((progress.clamp(0.0, 1.0) * (nodes.len() as f32 - 0.01)) as usize).min(nodes.len() - 1);
    for i in 0..nodes.len() - 1 {
        let color = if i < active_idx {
            p.wire_line_strong
        } else {
            p.wire_line
        };
        painter.line_segment([nodes[i], nodes[i + 1]], Stroke::new(1.0, color));
    }
    for (i, &n) in nodes.iter().enumerate() {
        let c = if i <= active_idx {
            p.accent.gamma_multiply(0.75)
        } else {
            p.wire_node.gamma_multiply(0.45)
        };
        painter.circle_filled(n, if i == active_idx { 2.4 } else { 1.6 }, c);
    }
}
