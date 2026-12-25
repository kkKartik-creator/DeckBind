use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontFamily, Stroke, Theme,
    epaint::text::{FontInsert, FontPriority, InsertFontFamily},
};
use std::path::PathBuf;

pub const RADIUS_SM: u8 = 6;
pub const RADIUS_MD: u8 = 8;
pub const RADIUS_LG: u8 = 10;

pub const FONT_TITLE: f32 = 18.0;
pub const FONT_HEADING: f32 = 14.0;
pub const FONT_BODY: f32 = 13.0;
pub const FONT_LABEL: f32 = 12.0;
pub const FONT_META: f32 = 11.5;
pub const FONT_BADGE: f32 = 10.5;
pub const FONT_MICRO: f32 = 10.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppearanceMode {
    Light,
    Dark,
    System,
}

impl AppearanceMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::System => "System",
        }
    }
}

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub bg: Color32,
    pub bg_secondary: Color32,
    pub surface: Color32,
    pub surface_secondary: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub border_subtle: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_hover: Color32,
    pub accent_text: Color32,
    pub accent_subtle: Color32,
    pub wire_line: Color32,
    pub wire_line_strong: Color32,
    pub wire_node: Color32,
    pub success: Color32,
    pub success_bg: Color32,
    pub success_border: Color32,
    pub warning: Color32,
    pub warning_bg: Color32,
    pub warning_border: Color32,
    pub error: Color32,
    pub error_bg: Color32,
    pub error_border: Color32,
    pub pdf_fg: Color32,
    pub pdf_bg: Color32,
    pub pdf_border: Color32,
    pub pptx_fg: Color32,
    pub pptx_bg: Color32,
    pub pptx_border: Color32,
    pub shadow: Color32,
}

impl ThemePalette {
    /// Monochromatic deep-black futuristic wireframe palette.
    pub fn dark() -> Self {
        Self {
            bg: Color32::from_rgb(0x09, 0x09, 0x09),
            bg_secondary: Color32::from_rgb(0x11, 0x11, 0x11),
            surface: Color32::from_rgb(0x17, 0x17, 0x17),
            surface_secondary: Color32::from_rgb(0x20, 0x20, 0x20),
            surface_hover: Color32::from_rgb(0x28, 0x28, 0x28),
            border: Color32::from_rgb(0x30, 0x30, 0x30),
            border_subtle: Color32::from_rgb(0x22, 0x22, 0x22),
            text_primary: Color32::from_rgb(0xF5, 0xF5, 0xF5),
            text_secondary: Color32::from_rgb(0xA1, 0xA1, 0xAA),
            text_muted: Color32::from_rgb(0x6B, 0x6B, 0x73),
            accent: Color32::from_rgb(0xED, 0xED, 0xED),
            accent_hover: Color32::WHITE,
            accent_text: Color32::from_rgb(0x09, 0x09, 0x09),
            accent_subtle: Color32::from_rgba_unmultiplied(0xED, 0xED, 0xED, 20),
            wire_line: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 22),
            wire_line_strong: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 48),
            wire_node: Color32::from_rgba_unmultiplied(0xFF, 0xFF, 0xFF, 62),
            success: Color32::from_rgb(0x52, 0xB7, 0x88),
            success_bg: Color32::from_rgb(0x10, 0x1C, 0x16),
            success_border: Color32::from_rgb(0x21, 0x3B, 0x2E),
            warning: Color32::from_rgb(0xD4, 0xA3, 0x59),
            warning_bg: Color32::from_rgb(0x1D, 0x19, 0x12),
            warning_border: Color32::from_rgb(0x3B, 0x32, 0x20),
            error: Color32::from_rgb(0xD9, 0x6B, 0x70),
            error_bg: Color32::from_rgb(0x1E, 0x13, 0x15),
            error_border: Color32::from_rgb(0x40, 0x23, 0x27),
            pdf_fg: Color32::from_rgb(0xD9, 0x6B, 0x70),
            pdf_bg: Color32::from_rgb(0x1C, 0x14, 0x16),
            pdf_border: Color32::from_rgb(0x36, 0x22, 0x26),
            pptx_fg: Color32::from_rgb(0xD9, 0x95, 0x5B),
            pptx_bg: Color32::from_rgb(0x1C, 0x17, 0x13),
            pptx_border: Color32::from_rgb(0x36, 0x2A, 0x20),
            shadow: Color32::from_black_alpha(155),
        }
    }

    /// Clean monochromatic light counterpart.
    pub fn light() -> Self {
        Self {
            bg: Color32::from_rgb(0xF7, 0xF7, 0xF8),
            bg_secondary: Color32::from_rgb(0xEF, 0xEF, 0xF1),
            surface: Color32::WHITE,
            surface_secondary: Color32::from_rgb(0xF2, 0xF2, 0xF4),
            surface_hover: Color32::from_rgb(0xE9, 0xE9, 0xEC),
            border: Color32::from_rgb(0xD6, 0xD6, 0xDC),
            border_subtle: Color32::from_rgb(0xE6, 0xE6, 0xEB),
            text_primary: Color32::from_rgb(0x0F, 0x0F, 0x11),
            text_secondary: Color32::from_rgb(0x62, 0x62, 0x6B),
            text_muted: Color32::from_rgb(0x8E, 0x8E, 0x98),
            accent: Color32::from_rgb(0x17, 0x17, 0x17),
            accent_hover: Color32::from_rgb(0x09, 0x09, 0x09),
            accent_text: Color32::from_rgb(0xF5, 0xF5, 0xF5),
            accent_subtle: Color32::from_rgba_unmultiplied(0x17, 0x17, 0x17, 14),
            wire_line: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 18),
            wire_line_strong: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 38),
            wire_node: Color32::from_rgba_unmultiplied(0x00, 0x00, 0x00, 48),
            success: Color32::from_rgb(0x2D, 0x7A, 0x56),
            success_bg: Color32::from_rgb(0xEE, 0xF7, 0xF2),
            success_border: Color32::from_rgb(0xC2, 0xDF, 0xCE),
            warning: Color32::from_rgb(0x9A, 0x6A, 0x1A),
            warning_bg: Color32::from_rgb(0xFA, 0xF5, 0xEA),
            warning_border: Color32::from_rgb(0xE6, 0xD5, 0xAE),
            error: Color32::from_rgb(0xB8, 0x42, 0x49),
            error_bg: Color32::from_rgb(0xFB, 0xEF, 0xF0),
            error_border: Color32::from_rgb(0xEB, 0xC4, 0xC7),
            pdf_fg: Color32::from_rgb(0xB8, 0x42, 0x49),
            pdf_bg: Color32::from_rgb(0xFA, 0xEE, 0xEF),
            pdf_border: Color32::from_rgb(0xE9, 0xC8, 0xCB),
            pptx_fg: Color32::from_rgb(0xB0, 0x64, 0x26),
            pptx_bg: Color32::from_rgb(0xFA, 0xF2, 0xEA),
            pptx_border: Color32::from_rgb(0xE9, 0xD1, 0xB8),
            shadow: Color32::from_black_alpha(30),
        }
    }
}

/// Resolves whether the current appearance mode renders in dark mode.
pub fn resolve_is_dark(ctx: &egui::Context, mode: AppearanceMode) -> bool {
    match mode {
        AppearanceMode::Dark => true,
        AppearanceMode::Light => false,
        AppearanceMode::System => ctx.system_theme().map(|t| t == Theme::Dark).unwrap_or(true),
    }
}

/// Applies design system tokens onto `egui::Visuals` and `Spacing`.
pub fn apply_theme(ctx: &egui::Context, mode: AppearanceMode) -> (ThemePalette, bool) {
    let is_dark = resolve_is_dark(ctx, mode);
    let p = if is_dark {
        ThemePalette::dark()
    } else {
        ThemePalette::light()
    };

    let mut visuals = if is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    visuals.panel_fill = p.bg;
    visuals.window_fill = p.surface;
    visuals.extreme_bg_color = p.bg_secondary;
    visuals.faint_bg_color = p.surface_secondary;
    visuals.override_text_color = Some(p.text_primary);
    visuals.hyperlink_color = p.text_primary;
    visuals.selection.bg_fill = p.accent_subtle;
    visuals.selection.stroke = Stroke::new(1.0, p.accent);

    visuals.window_corner_radius = CornerRadius::same(RADIUS_LG);
    visuals.window_stroke = Stroke::new(1.0, p.border);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_MD);

    visuals.widgets.noninteractive.bg_fill = p.surface;
    visuals.widgets.noninteractive.weak_bg_fill = p.surface;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border_subtle);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.inactive.bg_fill = p.surface_secondary;
    visuals.widgets.inactive.weak_bg_fill = p.surface_secondary;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.hovered.bg_fill = p.surface_hover;
    visuals.widgets.hovered.weak_bg_fill = p.surface_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, p.text_muted);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.active.bg_fill = p.surface_hover;
    visuals.widgets.active.weak_bg_fill = p.surface_hover;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.active.corner_radius = CornerRadius::same(RADIUS_SM);

    visuals.widgets.open.bg_fill = p.surface_hover;
    visuals.widgets.open.weak_bg_fill = p.surface_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, p.border);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, p.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(RADIUS_SM);

    ctx.set_visuals(visuals);

    ctx.global_style_mut(|style| {
        style.spacing.scroll = egui::style::ScrollStyle {
            floating: true,
            bar_width: 5.0,
            handle_min_length: 28.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            floating_width: 4.0,
            floating_allocated_width: 8.0,
            foreground_color: false,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.12,
            interact_background_opacity: 0.22,
            dormant_handle_opacity: 0.18,
            active_handle_opacity: 0.45,
            interact_handle_opacity: 0.72,
            ..Default::default()
        };
    });

    (p, is_dark)
}

/// Loads a locally installed modern sans font (Inter, Manrope, Geist, or Segoe UI) if available.
/// Falls back cleanly to egui's bundled default font without failing or adding dependencies.
pub fn configure_fonts(ctx: &egui::Context) {
    let mut dirs = Vec::<PathBuf>::new();
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        dirs.push(
            PathBuf::from(local_app_data)
                .join("Microsoft")
                .join("Windows")
                .join("Fonts"),
        );
    }
    if let Ok(windir) = std::env::var("WINDIR") {
        dirs.push(PathBuf::from(windir).join("Fonts"));
    } else {
        dirs.push(PathBuf::from(r"C:\Windows\Fonts"));
    }

    const CANDIDATES: &[&str] = &[
        "Inter-Regular.ttf",
        "InterVariable.ttf",
        "Manrope-Regular.ttf",
        "Manrope-VariableFont_wght.ttf",
        "Geist-Regular.ttf",
        "GeistVariable.ttf",
        "segoeui.ttf",
    ];

    for file in CANDIDATES {
        for dir in &dirs {
            let candidate = dir.join(file);
            if candidate.is_file() {
                if let Ok(bytes) = std::fs::read(&candidate) {
                    ctx.add_font(FontInsert::new(
                        "ui-sans",
                        FontData::from_owned(bytes),
                        vec![InsertFontFamily {
                            family: FontFamily::Proportional,
                            priority: FontPriority::Highest,
                        }],
                    ));
                    return;
                }
            }
        }
    }
}
