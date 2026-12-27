mod glass_state;
pub mod icons;
mod presets;

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

pub use glass_state::{
    active, active_base, apply_preset, clear_glass_backdrop, glass_appearance, glass_backdrop,
    glass_backdrop_rev, glass_variant, resolve_surface_is_light, set_active, set_glass_appearance,
    set_glass_backdrop, set_glass_variant, with_surface_tone, GlassAppearance, GlassBackdrop,
    GlassVariant,
};
pub use icons::process_app_icon;
pub use presets::{ThemePreset, PRESET_NAMES};

pub const FONT_FAMILY: &str = "JetBrainsMono NF";

pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a,
    }
}

pub const BAR_BG: D2D1_COLOR_F = rgba(9, 13, 22, 0.88);
pub const BAR_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.18);
pub const POPUP_BG: D2D1_COLOR_F = rgba(9, 13, 22, 0.95);
pub const POPUP_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.24);
pub const CARD_BG: D2D1_COLOR_F = rgba(20, 29, 47, 0.78);
pub const CARD_HOVER: D2D1_COLOR_F = rgba(30, 44, 70, 0.90);
pub const BORDER_SUBTLE: D2D1_COLOR_F = rgba(148, 163, 184, 0.16);
pub const DIVIDER: D2D1_COLOR_F = rgba(148, 163, 184, 0.22);

pub const TEXT: D2D1_COLOR_F = rgba(226, 232, 240, 1.0); // #E2E8F0
pub const TEXT_BRIGHT: D2D1_COLOR_F = rgba(240, 249, 255, 1.0); // #F0F9FF
pub const TEXT_MUTED: D2D1_COLOR_F = rgba(148, 163, 184, 1.0); // #94A3B8
pub const TEXT_DIM: D2D1_COLOR_F = rgba(148, 163, 184, 0.35);

pub const ACCENT_CYAN: D2D1_COLOR_F = rgba(125, 207, 255, 1.0); // #7DCFFF
pub const ACCENT_SKY: D2D1_COLOR_F = rgba(56, 189, 248, 1.0); // #38BDF8
pub const ACCENT_INDIGO: D2D1_COLOR_F = rgba(129, 140, 248, 1.0); // #818CF8
pub const ACCENT_TEAL: D2D1_COLOR_F = rgba(45, 212, 191, 1.0); // #2DD4BF
pub const ACCENT_WARN: D2D1_COLOR_F = rgba(251, 191, 36, 1.0); // #FBBF24
pub const ACCENT_DANGER: D2D1_COLOR_F = rgba(251, 113, 133, 1.0); // #FB7185

pub const WS_FOCUSED_A: D2D1_COLOR_F = rgba(56, 189, 248, 0.28);
pub const WS_FOCUSED_B: D2D1_COLOR_F = rgba(129, 140, 248, 0.28);
pub const WS_FOCUSED_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.55);
pub const WS_DISPLAYED_BG: D2D1_COLOR_F = rgba(30, 58, 138, 0.28);
pub const WS_PREV_BORDER: D2D1_COLOR_F = rgba(165, 180, 252, 0.85);
pub const WS_PREV_DOT: D2D1_COLOR_F = rgba(165, 180, 252, 1.0);
pub const WS_HOVER_BG: D2D1_COLOR_F = rgba(125, 207, 255, 0.14);
pub const WS_HOVER_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.35);

pub const PILL_BG: D2D1_COLOR_F = rgba(148, 163, 184, 0.08);
pub const PILL_BORDER: D2D1_COLOR_F = rgba(148, 163, 184, 0.14);
pub const PILL_FOCUSED_BG: D2D1_COLOR_F = rgba(56, 189, 248, 0.18);
pub const PILL_FOCUSED_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.45);

pub const BTN_ICON_BG: D2D1_COLOR_F = rgba(148, 163, 184, 0.12);
pub const BTN_ICON_BORDER: D2D1_COLOR_F = rgba(125, 207, 255, 0.18);
pub const BINDING_BG: D2D1_COLOR_F = rgba(129, 140, 248, 0.25);
pub const BINDING_BORDER: D2D1_COLOR_F = rgba(129, 140, 248, 0.50);
pub const PAUSED_BG: D2D1_COLOR_F = rgba(251, 191, 36, 0.20);
pub const PAUSED_BORDER: D2D1_COLOR_F = rgba(251, 191, 36, 0.45);
pub const DANGER_BG: D2D1_COLOR_F = rgba(251, 113, 133, 0.16);
pub const DANGER_BORDER: D2D1_COLOR_F = rgba(251, 113, 133, 0.45);
pub const DANGER_CONFIRM_BG: D2D1_COLOR_F = rgba(251, 113, 133, 0.35);
pub const TOAST_OK_BG: D2D1_COLOR_F = rgba(45, 212, 191, 0.18);
pub const TOAST_OK_BORDER: D2D1_COLOR_F = rgba(45, 212, 191, 0.45);
pub const TOAST_ERR_BG: D2D1_COLOR_F = rgba(251, 113, 133, 0.18);
pub const INPUT_BG: D2D1_COLOR_F = rgba(9, 13, 22, 0.85);
pub const SLIDER_TRACK: D2D1_COLOR_F = rgba(148, 163, 184, 0.25);
pub const SLIDER_THUMB_BORDER: D2D1_COLOR_F = rgba(11, 18, 32, 1.0);
pub const WP_OVERLAY_BG: D2D1_COLOR_F = rgba(5, 9, 18, 0.85);
pub const WP_WEBP_BG: D2D1_COLOR_F = rgba(251, 191, 36, 0.90);
pub const DARK_TEXT: D2D1_COLOR_F = rgba(17, 17, 17, 1.0);
pub const WHITE: D2D1_COLOR_F = rgba(255, 255, 255, 1.0);
pub const TOOLTIP_BG: D2D1_COLOR_F = rgba(12, 18, 31, 0.96);

#[derive(Clone, Copy, Debug)]
pub struct ThemePalette {
    pub bar_bg: D2D1_COLOR_F,
    pub bar_border: D2D1_COLOR_F,
    pub popup_bg: D2D1_COLOR_F,
    pub popup_border: D2D1_COLOR_F,
    pub card_bg: D2D1_COLOR_F,
    pub card_hover: D2D1_COLOR_F,
    pub border_subtle: D2D1_COLOR_F,
    pub divider: D2D1_COLOR_F,
    pub text: D2D1_COLOR_F,
    pub text_bright: D2D1_COLOR_F,
    pub text_muted: D2D1_COLOR_F,
    pub text_dim: D2D1_COLOR_F,
    pub accent_cyan: D2D1_COLOR_F,
    pub accent_sky: D2D1_COLOR_F,
    pub accent_indigo: D2D1_COLOR_F,
    pub accent_teal: D2D1_COLOR_F,
    pub accent_warn: D2D1_COLOR_F,
    pub accent_danger: D2D1_COLOR_F,
    pub ws_focused_a: D2D1_COLOR_F,
    pub ws_focused_b: D2D1_COLOR_F,
    pub ws_focused_border: D2D1_COLOR_F,
    pub ws_displayed_bg: D2D1_COLOR_F,
    pub ws_prev_border: D2D1_COLOR_F,
    pub ws_prev_dot: D2D1_COLOR_F,
    pub ws_hover_bg: D2D1_COLOR_F,
    pub ws_hover_border: D2D1_COLOR_F,
    pub pill_bg: D2D1_COLOR_F,
    pub pill_border: D2D1_COLOR_F,
    pub pill_focused_bg: D2D1_COLOR_F,
    pub pill_focused_border: D2D1_COLOR_F,
    pub btn_icon_bg: D2D1_COLOR_F,
    pub btn_icon_border: D2D1_COLOR_F,
    pub binding_bg: D2D1_COLOR_F,
    pub binding_border: D2D1_COLOR_F,
    pub paused_bg: D2D1_COLOR_F,
    pub paused_border: D2D1_COLOR_F,
    pub danger_bg: D2D1_COLOR_F,
    pub danger_border: D2D1_COLOR_F,
    pub danger_confirm_bg: D2D1_COLOR_F,
    pub toast_ok_bg: D2D1_COLOR_F,
    pub toast_ok_border: D2D1_COLOR_F,
    pub toast_err_bg: D2D1_COLOR_F,
    pub input_bg: D2D1_COLOR_F,
    pub slider_track: D2D1_COLOR_F,
    pub slider_thumb_border: D2D1_COLOR_F,
    pub wp_overlay_bg: D2D1_COLOR_F,
    pub wp_webp_bg: D2D1_COLOR_F,
    pub dark_text: D2D1_COLOR_F,
    pub white: D2D1_COLOR_F,
    pub prominent_text: D2D1_COLOR_F,
    pub tooltip_bg: D2D1_COLOR_F,
    pub liquid_glass: bool,
    pub is_light: bool,
}

pub const BAR_PAD_X: f32 = 8.0;
pub const BAR_RADIUS: f32 = 10.0;
pub const POPUP_RADIUS: f32 = 12.0;

pub fn bar_radius(bar_h: f32) -> f32 {
    if active().liquid_glass {
        (bar_h * 0.5).min(16.0)
    } else {
        BAR_RADIUS
    }
}

pub fn popup_radius() -> f32 {
    if active().liquid_glass {
        22.0
    } else {
        POPUP_RADIUS
    }
}
