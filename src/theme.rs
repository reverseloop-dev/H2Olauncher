use std::sync::atomic::{AtomicU8, Ordering};

use eframe::egui::{self, Color32, Shadow, Stroke, Visuals};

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
                surface: Color32::from_rgb(30, 34, 40),
                surface_alt: Color32::from_rgb(38, 42, 49),
                card: Color32::from_rgb(38, 42, 49),
                field: Color32::from_rgb(46, 50, 58),
                text: Color32::from_rgb(228, 230, 238),
                muted: Color32::from_rgb(196, 199, 210),
                accent: Color32::from_rgb(174, 200, 255),
                accent_soft: Color32::from_rgb(49, 91, 140),
                border: Color32::from_rgba_unmultiplied(142, 144, 153, 80),
                overlay: Color32::from_rgb(0, 0, 0),
                success: Color32::from_rgb(140, 224, 176),
                warning: Color32::from_rgb(255, 209, 140),
                danger: Color32::from_rgb(255, 180, 171),
                on_accent: Color32::WHITE,
                primary: Color32::from_rgb(174, 200, 255),
                on_primary: Color32::from_rgb(0, 47, 102),
                primary_container: Color32::from_rgb(40, 72, 116),
                on_primary_container: Color32::from_rgb(216, 226, 255),
                secondary: Color32::from_rgb(191, 198, 220),
                on_secondary: Color32::from_rgb(41, 48, 66),
                secondary_container: Color32::from_rgb(63, 71, 89),
                on_secondary_container: Color32::from_rgb(219, 226, 249),
                tertiary: Color32::from_rgb(224, 195, 245),
                on_tertiary: Color32::from_rgb(69, 41, 90),
                tertiary_container: Color32::from_rgb(89, 58, 110),
                on_tertiary_container: Color32::from_rgb(242, 218, 255),
                surface_container_low: Color32::from_rgb(24, 28, 34),
                surface_container: Color32::from_rgb(30, 34, 40),
                surface_container_high: Color32::from_rgb(38, 42, 49),
                surface_container_highest: Color32::from_rgb(46, 50, 58),
                surface_variant: Color32::from_rgb(67, 71, 80),
                on_surface: Color32::from_rgb(228, 230, 238),
                on_surface_variant: Color32::from_rgb(196, 199, 210),
                outline: Color32::from_rgb(142, 144, 153),
                outline_variant: Color32::from_rgb(67, 71, 80),
                error_container: Color32::from_rgb(147, 0, 10),
                on_error_container: Color32::from_rgb(255, 218, 214),
            },
            Theme::Red => Palette {
                bg_top: Color32::from_rgb(30, 11, 13),
                bg_bottom: Color32::from_rgb(13, 5, 7),
                surface: Color32::from_rgb(38, 28, 29),
                surface_alt: Color32::from_rgb(49, 38, 39),
                card: Color32::from_rgb(49, 38, 39),
                field: Color32::from_rgb(60, 49, 50),
                text: Color32::from_rgb(241, 223, 221),
                muted: Color32::from_rgb(216, 194, 192),
                accent: Color32::from_rgb(255, 180, 171),
                accent_soft: Color32::from_rgb(122, 58, 52),
                border: Color32::from_rgba_unmultiplied(160, 140, 138, 80),
                overlay: Color32::from_rgb(15, 3, 4),
                success: Color32::from_rgb(168, 230, 176),
                warning: Color32::from_rgb(255, 208, 160),
                danger: Color32::from_rgb(255, 180, 171),
                on_accent: Color32::from_rgb(255, 240, 238),
                primary: Color32::from_rgb(255, 180, 171),
                on_primary: Color32::from_rgb(105, 0, 5),
                primary_container: Color32::from_rgb(122, 38, 34),
                on_primary_container: Color32::from_rgb(255, 218, 214),
                secondary: Color32::from_rgb(231, 189, 183),
                on_secondary: Color32::from_rgb(68, 42, 39),
                secondary_container: Color32::from_rgb(93, 58, 54),
                on_secondary_container: Color32::from_rgb(255, 218, 214),
                tertiary: Color32::from_rgb(240, 189, 199),
                on_tertiary: Color32::from_rgb(74, 37, 48),
                tertiary_container: Color32::from_rgb(99, 59, 69),
                on_tertiary_container: Color32::from_rgb(255, 217, 225),
                surface_container_low: Color32::from_rgb(34, 24, 25),
                surface_container: Color32::from_rgb(38, 28, 29),
                surface_container_high: Color32::from_rgb(49, 38, 39),
                surface_container_highest: Color32::from_rgb(60, 49, 50),
                surface_variant: Color32::from_rgb(82, 67, 69),
                on_surface: Color32::from_rgb(241, 223, 221),
                on_surface_variant: Color32::from_rgb(216, 194, 192),
                outline: Color32::from_rgb(160, 140, 138),
                outline_variant: Color32::from_rgb(82, 67, 69),
                error_container: Color32::from_rgb(122, 38, 34),
                on_error_container: Color32::from_rgb(255, 218, 214),
            },
            Theme::Blue => Palette {
                bg_top: Color32::from_rgb(10, 20, 38),
                bg_bottom: Color32::from_rgb(4, 9, 19),
                surface: Color32::from_rgb(26, 33, 48),
                surface_alt: Color32::from_rgb(37, 44, 59),
                card: Color32::from_rgb(37, 44, 59),
                field: Color32::from_rgb(48, 55, 70),
                text: Color32::from_rgb(225, 230, 244),
                muted: Color32::from_rgb(194, 200, 218),
                accent: Color32::from_rgb(168, 199, 255),
                accent_soft: Color32::from_rgb(31, 79, 130),
                border: Color32::from_rgba_unmultiplied(140, 147, 166, 80),
                overlay: Color32::from_rgb(2, 5, 12),
                success: Color32::from_rgb(138, 224, 190),
                warning: Color32::from_rgb(255, 208, 160),
                danger: Color32::from_rgb(255, 180, 186),
                on_accent: Color32::from_rgb(240, 247, 255),
                primary: Color32::from_rgb(168, 199, 255),
                on_primary: Color32::from_rgb(0, 50, 88),
                primary_container: Color32::from_rgb(30, 74, 122),
                on_primary_container: Color32::from_rgb(214, 227, 255),
                secondary: Color32::from_rgb(185, 199, 228),
                on_secondary: Color32::from_rgb(38, 49, 67),
                secondary_container: Color32::from_rgb(60, 71, 91),
                on_secondary_container: Color32::from_rgb(214, 227, 255),
                tertiary: Color32::from_rgb(212, 187, 245),
                on_tertiary: Color32::from_rgb(58, 36, 85),
                tertiary_container: Color32::from_rgb(82, 59, 110),
                on_tertiary_container: Color32::from_rgb(240, 219, 255),
                surface_container_low: Color32::from_rgb(22, 29, 43),
                surface_container: Color32::from_rgb(26, 33, 48),
                surface_container_high: Color32::from_rgb(37, 44, 59),
                surface_container_highest: Color32::from_rgb(48, 55, 70),
                surface_variant: Color32::from_rgb(64, 72, 90),
                on_surface: Color32::from_rgb(225, 230, 244),
                on_surface_variant: Color32::from_rgb(194, 200, 218),
                outline: Color32::from_rgb(140, 147, 166),
                outline_variant: Color32::from_rgb(64, 72, 90),
                error_container: Color32::from_rgb(122, 42, 50),
                on_error_container: Color32::from_rgb(255, 218, 214),
            },
            Theme::Green => Palette {
                bg_top: Color32::from_rgb(11, 24, 16),
                bg_bottom: Color32::from_rgb(4, 10, 7),
                surface: Color32::from_rgb(23, 35, 28),
                surface_alt: Color32::from_rgb(33, 46, 39),
                card: Color32::from_rgb(33, 46, 39),
                field: Color32::from_rgb(44, 58, 50),
                text: Color32::from_rgb(223, 230, 224),
                muted: Color32::from_rgb(188, 202, 192),
                accent: Color32::from_rgb(126, 219, 158),
                accent_soft: Color32::from_rgb(46, 107, 74),
                border: Color32::from_rgba_unmultiplied(134, 148, 138, 80),
                overlay: Color32::from_rgb(2, 8, 4),
                success: Color32::from_rgb(140, 227, 165),
                warning: Color32::from_rgb(245, 208, 140),
                danger: Color32::from_rgb(255, 180, 171),
                on_accent: Color32::from_rgb(240, 255, 244),
                primary: Color32::from_rgb(126, 219, 158),
                on_primary: Color32::from_rgb(0, 57, 31),
                primary_container: Color32::from_rgb(27, 94, 60),
                on_primary_container: Color32::from_rgb(182, 245, 206),
                secondary: Color32::from_rgb(180, 204, 187),
                on_secondary: Color32::from_rgb(32, 53, 40),
                secondary_container: Color32::from_rgb(54, 75, 61),
                on_secondary_container: Color32::from_rgb(208, 232, 213),
                tertiary: Color32::from_rgb(166, 208, 200),
                on_tertiary: Color32::from_rgb(10, 55, 51),
                tertiary_container: Color32::from_rgb(39, 78, 74),
                on_tertiary_container: Color32::from_rgb(194, 236, 229),
                surface_container_low: Color32::from_rgb(19, 30, 24),
                surface_container: Color32::from_rgb(23, 35, 28),
                surface_container_high: Color32::from_rgb(33, 46, 39),
                surface_container_highest: Color32::from_rgb(44, 58, 50),
                surface_variant: Color32::from_rgb(60, 74, 66),
                on_surface: Color32::from_rgb(223, 230, 224),
                on_surface_variant: Color32::from_rgb(188, 202, 192),
                outline: Color32::from_rgb(134, 148, 138),
                outline_variant: Color32::from_rgb(60, 74, 66),
                error_container: Color32::from_rgb(122, 42, 40),
                on_error_container: Color32::from_rgb(255, 218, 214),
            },
            Theme::Ink => Palette {
                bg_top: Color32::from_rgb(241, 237, 226),
                bg_bottom: Color32::from_rgb(231, 227, 214),
                surface: Color32::from_rgb(238, 234, 223),
                surface_alt: Color32::from_rgb(232, 228, 216),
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
                primary: Color32::from_rgb(47, 51, 47),
                on_primary: Color32::from_rgb(247, 244, 234),
                primary_container: Color32::from_rgb(217, 216, 204),
                on_primary_container: Color32::from_rgb(30, 32, 29),
                secondary: Color32::from_rgb(92, 95, 88),
                on_secondary: Color32::from_rgb(247, 244, 234),
                secondary_container: Color32::from_rgb(228, 223, 208),
                on_secondary_container: Color32::from_rgb(51, 48, 42),
                tertiary: Color32::from_rgb(95, 91, 78),
                on_tertiary: Color32::from_rgb(247, 244, 234),
                tertiary_container: Color32::from_rgb(230, 223, 204),
                on_tertiary_container: Color32::from_rgb(56, 53, 41),
                surface_container_low: Color32::from_rgb(244, 240, 229),
                surface_container: Color32::from_rgb(238, 234, 223),
                surface_container_high: Color32::from_rgb(232, 228, 216),
                surface_container_highest: Color32::from_rgb(224, 220, 207),
                surface_variant: Color32::from_rgb(221, 215, 201),
                on_surface: Color32::from_rgb(36, 35, 31),
                on_surface_variant: Color32::from_rgb(92, 89, 79),
                outline: Color32::from_rgb(122, 118, 106),
                outline_variant: Color32::from_rgb(204, 198, 182),
                error_container: Color32::from_rgb(242, 214, 208),
                on_error_container: Color32::from_rgb(92, 28, 22),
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
    pub primary: Color32,
    pub on_primary: Color32,
    pub primary_container: Color32,
    pub on_primary_container: Color32,
    pub secondary: Color32,
    pub on_secondary: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub tertiary: Color32,
    pub on_tertiary: Color32,
    pub tertiary_container: Color32,
    pub on_tertiary_container: Color32,
    pub surface_container_low: Color32,
    pub surface_container: Color32,
    pub surface_container_high: Color32,
    pub surface_container_highest: Color32,
    pub surface_variant: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub outline_variant: Color32,
    pub error_container: Color32,
    pub on_error_container: Color32,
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

pub fn primary() -> Color32 {
    palette().primary
}

pub fn on_primary() -> Color32 {
    palette().on_primary
}

pub fn primary_container() -> Color32 {
    palette().primary_container
}

pub fn on_primary_container() -> Color32 {
    palette().on_primary_container
}

pub fn secondary() -> Color32 {
    palette().secondary
}

pub fn on_secondary() -> Color32 {
    palette().on_secondary
}

pub fn secondary_container() -> Color32 {
    palette().secondary_container
}

pub fn on_secondary_container() -> Color32 {
    palette().on_secondary_container
}

pub fn tertiary() -> Color32 {
    palette().tertiary
}

pub fn on_tertiary() -> Color32 {
    palette().on_tertiary
}

pub fn tertiary_container() -> Color32 {
    palette().tertiary_container
}

pub fn on_tertiary_container() -> Color32 {
    palette().on_tertiary_container
}

pub fn surface_container_low() -> Color32 {
    palette().surface_container_low
}

pub fn surface_container() -> Color32 {
    palette().surface_container
}

pub fn surface_container_high() -> Color32 {
    palette().surface_container_high
}

pub fn surface_container_highest() -> Color32 {
    palette().surface_container_highest
}

pub fn surface_variant() -> Color32 {
    palette().surface_variant
}

pub fn on_surface() -> Color32 {
    palette().on_surface
}

pub fn on_surface_variant() -> Color32 {
    palette().on_surface_variant
}

pub fn outline() -> Color32 {
    palette().outline
}

pub fn outline_variant() -> Color32 {
    palette().outline_variant
}

pub fn error_container() -> Color32 {
    palette().error_container
}

pub fn on_error_container() -> Color32 {
    palette().on_error_container
}

pub fn radius_small() -> f32 {
    8.0
}

pub fn radius_medium() -> f32 {
    12.0
}

pub fn radius_large() -> f32 {
    16.0
}

pub fn radius_xl() -> f32 {
    24.0
}

pub fn radius_dialog() -> f32 {
    28.0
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
    visuals.disabled_alpha = 0.72;
    visuals.window_corner_radius = egui::CornerRadius::same(28);
    visuals.menu_corner_radius = egui::CornerRadius::same(16);
    visuals.window_fill = palette.surface_container_high;
    visuals.window_stroke = Stroke::new(1.0, palette.outline_variant);
    visuals.window_shadow = Shadow {
        offset: [0, 6],
        blur: 24,
        spread: 0,
        color: Color32::from_black_alpha(if ink { 55 } else { 120 }),
    };
    visuals.popup_shadow = Shadow {
        offset: [0, 4],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(if ink { 45 } else { 100 }),
    };
    visuals.window_highlight_topmost = false;
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.extreme_bg_color = palette.field;
    visuals.text_edit_bg_color = Some(palette.surface_container_highest);
    visuals.faint_bg_color = palette.surface_container_low;
    visuals.code_bg_color = palette.field;
    visuals.override_text_color = Some(palette.on_surface);
    visuals.weak_text_color = Some(palette.on_surface_variant);
    visuals.warn_fg_color = palette.warning;
    visuals.error_fg_color = palette.danger;
    visuals.hyperlink_color = palette.primary;
    visuals.selection = egui::style::Selection {
        bg_fill: with_alpha(palette.primary, 90),
        stroke: Stroke::new(1.0, palette.primary),
    };
    visuals.button_frame = true;
    visuals.collapsing_header_frame = true;
    visuals.slider_trailing_fill = true;

    let style_widget = |widget: &mut egui::style::WidgetVisuals,
                        bg_fill: Color32,
                        weak_bg_fill: Color32,
                        fg_stroke: Color32,
                        bg_stroke: Color32| {
        widget.bg_fill = bg_fill;
        widget.weak_bg_fill = weak_bg_fill;
        widget.fg_stroke = Stroke::new(1.0, fg_stroke);
        widget.bg_stroke = Stroke::new(1.0, bg_stroke);
        widget.corner_radius = egui::CornerRadius::same(12);
        widget.expansion = 0.0;
    };
    let widgets = &mut visuals.widgets;
    style_widget(
        &mut widgets.noninteractive,
        palette.surface_container,
        palette.surface_container,
        palette.on_surface,
        with_alpha(palette.outline, 160),
    );
    style_widget(
        &mut widgets.inactive,
        palette.outline_variant,
        palette.surface_container_high,
        palette.on_surface,
        with_alpha(palette.outline, 210),
    );
    style_widget(
        &mut widgets.hovered,
        palette.primary_container,
        palette.primary_container,
        palette.on_primary_container,
        palette.outline_variant,
    );
    style_widget(
        &mut widgets.active,
        palette.primary,
        palette.primary,
        palette.on_primary,
        palette.primary,
    );
    style_widget(
        &mut widgets.open,
        palette.surface_container_highest,
        palette.surface_container_highest,
        palette.on_surface,
        palette.outline_variant,
    );

    ctx.all_styles_mut(|style| {
        style.visuals = visuals.clone();
        style.spacing.item_spacing = egui::Vec2::new(8.0, 6.0);
        style.spacing.button_padding = egui::Vec2::new(16.0, 10.0);
        style.spacing.interact_size = egui::Vec2::new(40.0, 44.0);
        style.spacing.window_margin = egui::Margin::same(18);
        style.spacing.menu_margin = egui::Margin::same(8);
        style.spacing.icon_width = 20.0;
        style.spacing.icon_width_inner = 6.0;
        style.spacing.icon_spacing = 8.0;
        style.spacing.slider_rail_height = 6.0;
    });
}
