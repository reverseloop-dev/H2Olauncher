use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::{self, Color32, Stroke, Visuals};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Default,
    Red,
    Blue,
    Green,
    Ink,
}

impl Theme {
    pub fn as_str(self) -> &'static str {
        match self {
            Theme::Default => "default",
            Theme::Red => "red",
            Theme::Blue => "blue",
            Theme::Green => "green",
            Theme::Ink => "ink",
        }
    }

    pub fn from_str(value: &str) -> Self {
        match value {
            "red" => Theme::Red,
            "blue" => Theme::Blue,
            "green" => Theme::Green,
            "ink" => Theme::Ink,
            _ => Theme::Default,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Theme::Default => "Default (attuale)",
            Theme::Red => "Rosso",
            Theme::Blue => "Blu",
            Theme::Green => "Verde",
            Theme::Ink => "Ink Paper — carta e inchiostro",
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Theme::Default => Palette {
                bg_top: Color32::from_rgb(15, 20, 28),
                bg_bottom: Color32::from_rgb(9, 13, 18),
                surface: Color32::from_rgb(20, 25, 34),
                surface_alt: Color32::from_rgb(20, 27, 37),
                card: Color32::from_rgb(20, 27, 37),
                field: Color32::from_rgb(18, 24, 33),
                text: Color32::WHITE,
                muted: Color32::from_rgb(190, 200, 214),
                accent: Color32::from_rgb(156, 196, 255),
                accent_soft: Color32::from_rgb(60, 104, 158),
                border: Color32::from_rgba_unmultiplied(255, 255, 255, 45),
                overlay: Color32::from_rgb(0, 0, 0),
                success: Color32::from_rgb(130, 240, 160),
                warning: Color32::from_rgb(255, 190, 120),
                danger: Color32::from_rgb(255, 130, 130),
                on_accent: Color32::WHITE,
            },
            Theme::Red => Palette {
                bg_top: Color32::from_rgb(30, 8, 10),
                bg_bottom: Color32::from_rgb(12, 5, 7),
                surface: Color32::from_rgb(38, 16, 18),
                surface_alt: Color32::from_rgb(42, 18, 20),
                card: Color32::from_rgb(42, 18, 20),
                field: Color32::from_rgb(48, 20, 22),
                text: Color32::from_rgb(255, 238, 235),
                muted: Color32::from_rgb(235, 190, 185),
                accent: Color32::from_rgb(255, 120, 110),
                accent_soft: Color32::from_rgb(200, 70, 65),
                border: Color32::from_rgba_unmultiplied(255, 220, 215, 45),
                overlay: Color32::from_rgb(15, 3, 4),
                success: Color32::from_rgb(170, 225, 170),
                warning: Color32::from_rgb(255, 180, 120),
                danger: Color32::from_rgb(255, 120, 120),
                on_accent: Color32::from_rgb(255, 240, 238),
            },
            Theme::Blue => Palette {
                bg_top: Color32::from_rgb(6, 15, 32),
                bg_bottom: Color32::from_rgb(3, 8, 18),
                surface: Color32::from_rgb(12, 24, 48),
                surface_alt: Color32::from_rgb(14, 28, 54),
                card: Color32::from_rgb(14, 28, 54),
                field: Color32::from_rgb(18, 34, 66),
                text: Color32::from_rgb(235, 244, 255),
                muted: Color32::from_rgb(175, 200, 230),
                accent: Color32::from_rgb(120, 190, 255),
                accent_soft: Color32::from_rgb(60, 130, 210),
                border: Color32::from_rgba_unmultiplied(200, 225, 255, 45),
                overlay: Color32::from_rgb(2, 5, 12),
                success: Color32::from_rgb(130, 230, 190),
                warning: Color32::from_rgb(255, 195, 125),
                danger: Color32::from_rgb(255, 135, 145),
                on_accent: Color32::from_rgb(240, 247, 255),
            },
            Theme::Green => Palette {
                bg_top: Color32::from_rgb(6, 24, 14),
                bg_bottom: Color32::from_rgb(3, 10, 7),
                surface: Color32::from_rgb(14, 38, 24),
                surface_alt: Color32::from_rgb(16, 42, 26),
                card: Color32::from_rgb(16, 42, 26),
                field: Color32::from_rgb(20, 52, 32),
                text: Color32::from_rgb(235, 255, 240),
                muted: Color32::from_rgb(170, 210, 185),
                accent: Color32::from_rgb(120, 230, 160),
                accent_soft: Color32::from_rgb(60, 160, 100),
                border: Color32::from_rgba_unmultiplied(210, 255, 225, 40),
                overlay: Color32::from_rgb(2, 8, 4),
                success: Color32::from_rgb(140, 235, 165),
                warning: Color32::from_rgb(245, 200, 120),
                danger: Color32::from_rgb(255, 130, 130),
                on_accent: Color32::from_rgb(240, 255, 244),
            },
            Theme::Ink => Palette {
                bg_top: Color32::from_rgb(241, 237, 226),
                bg_bottom: Color32::from_rgb(231, 227, 214),
                surface: Color32::from_rgb(233, 229, 217),
                surface_alt: Color32::from_rgb(236, 232, 220),
                card: Color32::from_rgb(247, 244, 234),
                field: Color32::from_rgb(236, 232, 220),
                text: Color32::from_rgb(36, 35, 31),
                muted: Color32::from_rgb(92, 89, 79),
                accent: Color32::from_rgb(47, 51, 47),
                accent_soft: Color32::from_rgb(76, 81, 75),
                border: Color32::from_rgba_unmultiplied(110, 105, 92, 220),
                overlay: Color32::from_rgb(28, 26, 22),
                success: Color32::from_rgb(72, 78, 68),
                warning: Color32::from_rgb(110, 92, 60),
                danger: Color32::from_rgb(120, 62, 56),
                on_accent: Color32::from_rgb(247, 244, 234),
            },
        }
    }

    pub fn is_ink(self) -> bool {
        self == Theme::Ink
    }
}

pub struct Palette {
    pub bg_top: Color32,
    pub bg_bottom: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub card: Color32,
    pub field: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub border: Color32,
    pub overlay: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub on_accent: Color32,
}

static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn current() -> Theme {
    match CURRENT.load(Ordering::SeqCst) {
        1 => Theme::Red,
        2 => Theme::Blue,
        3 => Theme::Green,
        4 => Theme::Ink,
        _ => Theme::Default,
    }
}

pub fn set_current(theme: Theme) {
    CURRENT.store(
        match theme {
            Theme::Default => 0,
            Theme::Red => 1,
            Theme::Blue => 2,
            Theme::Green => 3,
            Theme::Ink => 4,
        },
        Ordering::SeqCst,
    );
}

pub fn palette() -> Palette {
    current().palette()
}

pub fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

pub fn fg() -> Color32 {
    palette().text
}

pub fn fg_alpha(a: u8) -> Color32 {
    let alpha = if is_ink() && a >= 100 {
        a.max(170)
    } else {
        a
    };
    with_alpha(palette().text, alpha)
}

pub fn on_accent() -> Color32 {
    palette().on_accent
}

pub fn accent() -> Color32 {
    palette().accent
}

pub fn accent_soft() -> Color32 {
    palette().accent_soft
}

pub fn card() -> Color32 {
    palette().card
}

pub fn surface() -> Color32 {
    palette().surface
}

pub fn border() -> Color32 {
    palette().border
}

pub fn overlay() -> Color32 {
    palette().overlay
}

pub fn overlay_alpha(a: u8) -> Color32 {
    let alpha = if is_ink() {
        ((a as u16) * 2 / 3).min(120) as u8
    } else {
        a
    };
    with_alpha(overlay(), alpha)
}

pub fn success() -> Color32 {
    palette().success
}

pub fn warning() -> Color32 {
    palette().warning
}

pub fn danger() -> Color32 {
    palette().danger
}

pub fn is_ink() -> bool {
    current().is_ink()
}

pub fn paper_bg() -> Color32 {
    palette().bg_top
}

pub fn image_tint(a: u8) -> Color32 {
    if is_ink() {
        Color32::WHITE
    } else {
        Color32::from_white_alpha(a)
    }
}

fn luminance(color: Color32) -> f32 {
    (0.299 * color.r() as f32 + 0.587 * color.g() as f32 + 0.114 * color.b() as f32)
        / 255.0
}

pub fn adapt(color: Color32) -> Color32 {
    if !is_ink() {
        return color;
    }
    let t = luminance(color).clamp(0.0, 1.0);
    let dark = (38.0_f32, 36.0_f32, 32.0_f32);
    let light = (236.0_f32, 231.0_f32, 219.0_f32);
    Color32::from_rgba_unmultiplied(
        (dark.0 + (light.0 - dark.0) * t) as u8,
        (dark.1 + (light.1 - dark.1) * t) as u8,
        (dark.2 + (light.2 - dark.2) * t) as u8,
        color.a(),
    )
}

pub fn adapt_note_bg(color: Color32) -> Color32 {
    if !is_ink() {
        return color;
    }
    let t = luminance(color).clamp(0.0, 1.0);
    let dark = (188.0_f32, 184.0_f32, 173.0_f32);
    let light = (240.0_f32, 236.0_f32, 224.0_f32);
    Color32::from_rgba_unmultiplied(
        (dark.0 + (light.0 - dark.0) * t) as u8,
        (dark.1 + (light.1 - dark.1) * t) as u8,
        (dark.2 + (light.2 - dark.2) * t) as u8,
        color.a(),
    )
}

pub fn adapt_readable(color: Color32) -> Color32 {
    if is_ink() && luminance(color) > 0.58 {
        palette().text
    } else {
        adapt(color)
    }
}

pub fn apply_theme_visuals(ctx: &egui::Context) {
    let palette = palette();
    let ink = is_ink();
    let mut visuals = if ink {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    visuals.dark_mode = !ink;
    visuals.window_fill = palette.surface;
    visuals.window_stroke = Stroke::new(if ink { 1.6 } else { 1.0 }, palette.border);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = palette.field;
    visuals.text_edit_bg_color = Some(palette.field);
    visuals.faint_bg_color = palette.surface_alt;
    visuals.code_bg_color = palette.field;
    visuals.override_text_color = Some(palette.text);
    visuals.weak_text_color = Some(palette.muted);
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.hyperlink_color = palette.accent;
    visuals.selection = egui::style::Selection {
        bg_fill: with_alpha(palette.accent, 95),
        stroke: Stroke::new(1.0, palette.text),
    };

    let style_widget = |widget: &mut egui::style::WidgetVisuals,
                            bg_fill: Color32,
                            weak_bg_fill: Color32,
                            fg_stroke: Color32,
                            bg_stroke: Color32| {
        widget.bg_fill = bg_fill;
        widget.weak_bg_fill = weak_bg_fill;
        widget.fg_stroke = Stroke::new(1.0, fg_stroke);
        widget.bg_stroke = Stroke::new(if ink { 1.2 } else { 1.0 }, bg_stroke);
        widget.corner_radius = egui::CornerRadius::same(8);
    };
    let widgets = &mut visuals.widgets;
    style_widget(
        &mut widgets.noninteractive,
        palette.surface,
        palette.surface,
        palette.text,
        palette.border,
    );
    style_widget(
        &mut widgets.inactive,
        palette.field,
        palette.surface_alt,
        palette.text,
        palette.border,
    );
    style_widget(
        &mut widgets.hovered,
        palette.accent_soft,
        palette.accent_soft,
        palette.on_accent,
        palette.accent,
    );
    style_widget(
        &mut widgets.active,
        palette.accent,
        palette.accent,
        palette.on_accent,
        palette.accent,
    );
    style_widget(
        &mut widgets.open,
        palette.surface_alt,
        palette.surface_alt,
        palette.text,
        palette.border,
    );
    ctx.set_visuals(visuals);
}
