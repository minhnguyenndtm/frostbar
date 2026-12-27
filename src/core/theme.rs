use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GlassMode {
    None = 0,
    FrostGlass = 1,
    AppleLiquid = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GlassVariant {
    Regular = 0,
    Clear = 1,
    Tinted = 2,
}

impl GlassVariant {
    pub fn parse_strict(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "regular" => Some(Self::Regular),
            "clear" => Some(Self::Clear),
            "tinted" => Some(Self::Tinted),
            _ => None,
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::parse_strict(name).unwrap_or(Self::Regular)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Clear => "clear",
            Self::Tinted => "tinted",
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Clear,
            2 => Self::Tinted,
            _ => Self::Regular,
        }
    }

    pub fn blur_sigma(self) -> f32 {
        match self {
            Self::Clear => 2.4,
            Self::Regular => 5.8,
            Self::Tinted => 9.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GlassAppearance {
    Auto = 0,
    Light = 1,
    Dark = 2,
}

impl GlassAppearance {
    pub fn parse_strict(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::parse_strict(name).unwrap_or(Self::Auto)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::Auto,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePreset {
    Frost,
    Catppuccin,
    Nord,
    Gruvbox,
    Wallpaper,
    LiquidGlass,
    FrostGlass,
}

pub const PRESET_NAMES: &[&str] = &[
    "frost",
    "catppuccin",
    "nord",
    "gruvbox",
    "wallpaper",
    "liquid-glass",
    "frost-glass",
];

impl ThemePreset {
    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "catppuccin" => Self::Catppuccin,
            "nord" => Self::Nord,
            "gruvbox" => Self::Gruvbox,
            "wallpaper" => Self::Wallpaper,
            "liquid-glass" | "liquid_glass" | "liquidglass" | "apple-glass" | "apple_glass"
            | "tahoe" | "tahoe-glass" | "tahoe_glass" => Self::LiquidGlass,
            "frost-glass" | "frost_glass" | "frostglass" | "liquid-glass-legacy" => {
                Self::FrostGlass
            }
            _ => Self::Frost,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Frost => "frost",
            Self::Catppuccin => "catppuccin",
            Self::Nord => "nord",
            Self::Gruvbox => "gruvbox",
            Self::Wallpaper => "wallpaper",
            Self::LiquidGlass => "liquid-glass",
            Self::FrostGlass => "frost-glass",
        }
    }

    pub fn uses_glass(self) -> bool {
        matches!(self, Self::LiquidGlass | Self::FrostGlass)
    }
}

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
    pub glass_mode: GlassMode,
    pub is_light: bool,
}

fn rgb_of(rgb: [u8; 3], a: f32) -> D2D1_COLOR_F {
    rgba(rgb[0], rgb[1], rgb[2], a)
}

fn mix_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let mix = |x: u8, y: u8| -> u8 {
        (x as f32 + (y as f32 - x as f32) * t)
            .round()
            .clamp(0.0, 255.0) as u8
    };
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

fn vivid_rgb(rgb: [u8; 3]) -> [u8; 3] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    if max <= 0.0 {
        return [125, 207, 255];
    }
    let d = max - min;
    let s = if d == 0.0 { 0.0 } else { d / max };
    let mut h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d) % 6.0
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    if h < 0.0 {
        h += 6.0;
    }
    let s = s.max(0.62);
    let v = max.max(0.90);
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let sector = h as i32;
    let (r1, g1, b1) = match sector {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

impl ThemePalette {
    pub fn frost() -> Self {
        Self {
            bar_bg: BAR_BG,
            bar_border: BAR_BORDER,
            popup_bg: POPUP_BG,
            popup_border: POPUP_BORDER,
            card_bg: CARD_BG,
            card_hover: CARD_HOVER,
            border_subtle: BORDER_SUBTLE,
            divider: DIVIDER,
            text: TEXT,
            text_bright: TEXT_BRIGHT,
            text_muted: TEXT_MUTED,
            text_dim: TEXT_DIM,
            accent_cyan: ACCENT_CYAN,
            accent_sky: ACCENT_SKY,
            accent_indigo: ACCENT_INDIGO,
            accent_teal: ACCENT_TEAL,
            accent_warn: ACCENT_WARN,
            accent_danger: ACCENT_DANGER,
            ws_focused_a: WS_FOCUSED_A,
            ws_focused_b: WS_FOCUSED_B,
            ws_focused_border: WS_FOCUSED_BORDER,
            ws_displayed_bg: WS_DISPLAYED_BG,
            ws_prev_border: WS_PREV_BORDER,
            ws_prev_dot: WS_PREV_DOT,
            ws_hover_bg: WS_HOVER_BG,
            ws_hover_border: WS_HOVER_BORDER,
            pill_bg: PILL_BG,
            pill_border: PILL_BORDER,
            pill_focused_bg: PILL_FOCUSED_BG,
            pill_focused_border: PILL_FOCUSED_BORDER,
            btn_icon_bg: BTN_ICON_BG,
            btn_icon_border: BTN_ICON_BORDER,
            binding_bg: BINDING_BG,
            binding_border: BINDING_BORDER,
            paused_bg: PAUSED_BG,
            paused_border: PAUSED_BORDER,
            danger_bg: DANGER_BG,
            danger_border: DANGER_BORDER,
            danger_confirm_bg: DANGER_CONFIRM_BG,
            toast_ok_bg: TOAST_OK_BG,
            toast_ok_border: TOAST_OK_BORDER,
            toast_err_bg: TOAST_ERR_BG,
            input_bg: INPUT_BG,
            slider_track: SLIDER_TRACK,
            slider_thumb_border: SLIDER_THUMB_BORDER,
            wp_overlay_bg: WP_OVERLAY_BG,
            wp_webp_bg: WP_WEBP_BG,
            dark_text: DARK_TEXT,
            white: WHITE,
            prominent_text: TEXT_BRIGHT,
            tooltip_bg: TOOLTIP_BG,
            liquid_glass: false,
            glass_mode: GlassMode::None,
            is_light: false,
        }
    }

    pub fn is_apple_glass(&self) -> bool {
        self.glass_mode == GlassMode::AppleLiquid
    }

    pub fn is_frost_glass(&self) -> bool {
        self.glass_mode == GlassMode::FrostGlass
    }

    /// Legacy v2 Liquid Glass palette (preserved verbatim as `frost-glass` for A/B comparison).
    pub fn frost_glass() -> Self {
        Self {
            bar_bg: rgba(12, 17, 28, 0.58),
            bar_border: rgba(255, 255, 255, 0.34),
            popup_bg: rgba(12, 17, 28, 0.72),
            popup_border: rgba(255, 255, 255, 0.30),
            card_bg: rgba(255, 255, 255, 0.08),
            card_hover: rgba(255, 255, 255, 0.15),
            border_subtle: rgba(255, 255, 255, 0.15),
            divider: rgba(255, 255, 255, 0.18),
            text: rgba(241, 245, 249, 0.96),
            text_bright: rgba(255, 255, 255, 1.0),
            text_muted: rgba(203, 213, 225, 0.82),
            text_dim: rgba(203, 213, 225, 0.42),
            accent_cyan: rgba(155, 231, 255, 1.0),
            accent_sky: rgba(96, 205, 255, 1.0),
            accent_indigo: rgba(165, 180, 252, 1.0),
            accent_teal: rgba(94, 234, 212, 1.0),
            accent_warn: rgba(253, 224, 71, 1.0),
            accent_danger: rgba(251, 113, 133, 1.0),
            ws_focused_a: rgba(155, 231, 255, 0.24),
            ws_focused_b: rgba(165, 180, 252, 0.26),
            ws_focused_border: rgba(255, 255, 255, 0.48),
            ws_displayed_bg: rgba(255, 255, 255, 0.12),
            ws_prev_border: rgba(210, 230, 255, 0.88),
            ws_prev_dot: rgba(210, 230, 255, 1.0),
            ws_hover_bg: rgba(255, 255, 255, 0.14),
            ws_hover_border: rgba(255, 255, 255, 0.34),
            pill_bg: rgba(255, 255, 255, 0.08),
            pill_border: rgba(255, 255, 255, 0.16),
            pill_focused_bg: rgba(155, 231, 255, 0.20),
            pill_focused_border: rgba(255, 255, 255, 0.42),
            btn_icon_bg: rgba(255, 255, 255, 0.10),
            btn_icon_border: rgba(255, 255, 255, 0.20),
            binding_bg: rgba(165, 180, 252, 0.24),
            binding_border: rgba(224, 231, 255, 0.48),
            paused_bg: rgba(253, 224, 71, 0.20),
            paused_border: rgba(253, 224, 71, 0.48),
            danger_bg: rgba(251, 113, 133, 0.18),
            danger_border: rgba(251, 113, 133, 0.48),
            danger_confirm_bg: rgba(251, 113, 133, 0.38),
            toast_ok_bg: rgba(94, 234, 212, 0.20),
            toast_ok_border: rgba(94, 234, 212, 0.50),
            toast_err_bg: rgba(251, 113, 133, 0.22),
            input_bg: rgba(10, 15, 26, 0.46),
            slider_track: rgba(255, 255, 255, 0.22),
            slider_thumb_border: rgba(15, 23, 42, 0.90),
            wp_overlay_bg: rgba(8, 12, 22, 0.72),
            wp_webp_bg: rgba(253, 224, 71, 0.90),
            dark_text: rgba(12, 16, 26, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(255, 255, 255, 1.0),
            tooltip_bg: rgba(14, 20, 34, 0.84),
            liquid_glass: true,
            glass_mode: GlassMode::FrostGlass,
            is_light: false,
        }
    }

    /// Apple WWDC 2025 / macOS Tahoe 26 Dark Crystal neutral glass palette.
    pub fn apple_liquid_dark() -> Self {
        Self {
            bar_bg: rgba(14, 16, 20, 0.52),
            bar_border: rgba(255, 255, 255, 0.30),
            popup_bg: rgba(16, 18, 22, 0.62),
            popup_border: rgba(255, 255, 255, 0.28),
            card_bg: rgba(255, 255, 255, 0.08),
            card_hover: rgba(255, 255, 255, 0.14),
            border_subtle: rgba(255, 255, 255, 0.14),
            divider: rgba(255, 255, 255, 0.16),
            text: rgba(242, 245, 250, 0.96),
            text_bright: rgba(255, 255, 255, 1.0),
            text_muted: rgba(210, 218, 230, 0.74),
            text_dim: rgba(210, 218, 230, 0.40),
            accent_cyan: rgba(64, 156, 255, 1.0),  // #409CFF
            accent_sky: rgba(10, 132, 255, 1.0),   // #0A84FF Apple Dark System Blue
            accent_indigo: rgba(94, 92, 230, 1.0), // #5E5CE6
            accent_teal: rgba(48, 209, 88, 1.0),   // #30D158
            accent_warn: rgba(255, 214, 10, 1.0),  // #FFD60A
            accent_danger: rgba(255, 69, 58, 1.0), // #FF453A
            ws_focused_a: rgba(0, 102, 214, 0.92),
            ws_focused_b: rgba(10, 132, 255, 0.88),
            ws_focused_border: rgba(255, 255, 255, 0.46),
            ws_displayed_bg: rgba(255, 255, 255, 0.12),
            ws_prev_border: rgba(220, 234, 255, 0.88),
            ws_prev_dot: rgba(64, 156, 255, 1.0),
            ws_hover_bg: rgba(255, 255, 255, 0.13),
            ws_hover_border: rgba(255, 255, 255, 0.30),
            pill_bg: rgba(255, 255, 255, 0.08),
            pill_border: rgba(255, 255, 255, 0.14),
            pill_focused_bg: rgba(10, 132, 255, 0.86),
            pill_focused_border: rgba(255, 255, 255, 0.42),
            btn_icon_bg: rgba(255, 255, 255, 0.10),
            btn_icon_border: rgba(255, 255, 255, 0.18),
            binding_bg: rgba(94, 92, 230, 0.30),
            binding_border: rgba(175, 174, 255, 0.52),
            paused_bg: rgba(255, 214, 10, 0.22),
            paused_border: rgba(255, 214, 10, 0.52),
            danger_bg: rgba(255, 69, 58, 0.20),
            danger_border: rgba(255, 69, 58, 0.50),
            danger_confirm_bg: rgba(255, 69, 58, 0.84),
            toast_ok_bg: rgba(48, 209, 88, 0.22),
            toast_ok_border: rgba(48, 209, 88, 0.52),
            toast_err_bg: rgba(255, 69, 58, 0.24),
            input_bg: rgba(12, 14, 18, 0.46),
            slider_track: rgba(255, 255, 255, 0.20),
            slider_thumb_border: rgba(16, 18, 24, 0.88),
            wp_overlay_bg: rgba(12, 14, 20, 0.72),
            wp_webp_bg: rgba(255, 214, 10, 0.92),
            dark_text: rgba(15, 20, 28, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(255, 255, 255, 1.0),
            tooltip_bg: rgba(18, 20, 26, 0.88),
            liquid_glass: true,
            glass_mode: GlassMode::AppleLiquid,
            is_light: false,
        }
    }

    /// Apple WWDC 2025 / macOS Tahoe 26 Light Crystal neutral glass palette (WCAG AA+ dark ink).
    pub fn apple_liquid_light() -> Self {
        Self {
            bar_bg: rgba(244, 246, 250, 0.62),
            bar_border: rgba(255, 255, 255, 0.80),
            popup_bg: rgba(248, 250, 252, 0.72),
            popup_border: rgba(15, 20, 28, 0.16),
            card_bg: rgba(15, 20, 28, 0.05),
            card_hover: rgba(15, 20, 28, 0.10),
            border_subtle: rgba(15, 20, 28, 0.12),
            divider: rgba(15, 20, 28, 0.14),
            text: rgba(29, 36, 48, 1.0),        // #1D2430
            text_bright: rgba(15, 20, 28, 1.0), // #0F141C
            text_muted: rgba(30, 38, 52, 0.86),
            text_dim: rgba(30, 38, 52, 0.50),
            accent_cyan: rgba(0, 102, 214, 1.0),   // #0066D6
            accent_sky: rgba(0, 122, 255, 1.0),    // #007AFF Apple Light System Blue
            accent_indigo: rgba(88, 86, 214, 1.0), // #5856D6
            accent_teal: rgba(36, 138, 61, 1.0),   // #248A3D
            accent_warn: rgba(178, 80, 0, 1.0),    // #B25000
            accent_danger: rgba(215, 0, 21, 1.0),  // #D70015
            ws_focused_a: rgba(0, 102, 214, 0.94),
            ws_focused_b: rgba(0, 122, 255, 0.90),
            ws_focused_border: rgba(0, 80, 180, 0.45),
            ws_displayed_bg: rgba(15, 20, 28, 0.09),
            ws_prev_border: rgba(0, 102, 214, 0.90),
            ws_prev_dot: rgba(0, 102, 214, 1.0),
            ws_hover_bg: rgba(15, 20, 28, 0.08),
            ws_hover_border: rgba(15, 20, 28, 0.20),
            pill_bg: rgba(15, 20, 28, 0.055),
            pill_border: rgba(15, 20, 28, 0.12),
            pill_focused_bg: rgba(0, 102, 214, 0.92),
            pill_focused_border: rgba(0, 80, 180, 0.42),
            btn_icon_bg: rgba(15, 20, 28, 0.06),
            btn_icon_border: rgba(15, 20, 28, 0.13),
            binding_bg: rgba(88, 86, 214, 0.16),
            binding_border: rgba(88, 86, 214, 0.46),
            paused_bg: rgba(178, 80, 0, 0.16),
            paused_border: rgba(178, 80, 0, 0.46),
            danger_bg: rgba(215, 0, 21, 0.14),
            danger_border: rgba(215, 0, 21, 0.44),
            danger_confirm_bg: rgba(215, 0, 21, 0.88),
            toast_ok_bg: rgba(36, 138, 61, 0.16),
            toast_ok_border: rgba(36, 138, 61, 0.45),
            toast_err_bg: rgba(215, 0, 21, 0.16),
            input_bg: rgba(255, 255, 255, 0.56),
            slider_track: rgba(15, 20, 28, 0.16),
            slider_thumb_border: rgba(15, 20, 28, 0.24),
            wp_overlay_bg: rgba(15, 20, 28, 0.72),
            wp_webp_bg: rgba(255, 214, 10, 0.92),
            dark_text: rgba(15, 20, 28, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(255, 255, 255, 1.0),
            tooltip_bg: rgba(246, 248, 252, 0.90),
            liquid_glass: true,
            glass_mode: GlassMode::AppleLiquid,
            is_light: true,
        }
    }

    pub fn liquid_glass() -> Self {
        Self::apple_liquid_dark()
    }

    pub fn catppuccin() -> Self {
        Self {
            bar_bg: rgba(30, 30, 46, 0.88),
            bar_border: rgba(137, 220, 235, 0.18),
            popup_bg: rgba(30, 30, 46, 0.95),
            popup_border: rgba(137, 220, 235, 0.24),
            card_bg: rgba(49, 50, 68, 0.78),
            card_hover: rgba(69, 71, 90, 0.90),
            border_subtle: rgba(147, 153, 178, 0.16),
            divider: rgba(147, 153, 178, 0.22),
            text: rgba(205, 214, 244, 1.0),
            text_bright: rgba(245, 247, 255, 1.0),
            text_muted: rgba(166, 173, 200, 1.0),
            text_dim: rgba(166, 173, 200, 0.35),
            accent_cyan: rgba(137, 220, 235, 1.0),
            accent_sky: rgba(137, 180, 250, 1.0),
            accent_indigo: rgba(203, 166, 247, 1.0),
            accent_teal: rgba(148, 226, 213, 1.0),
            accent_warn: rgba(249, 226, 175, 1.0),
            accent_danger: rgba(243, 139, 168, 1.0),
            ws_focused_a: rgba(137, 180, 250, 0.28),
            ws_focused_b: rgba(203, 166, 247, 0.28),
            ws_focused_border: rgba(137, 220, 235, 0.55),
            ws_displayed_bg: rgba(48, 60, 110, 0.28),
            ws_prev_border: rgba(203, 166, 247, 0.85),
            ws_prev_dot: rgba(203, 166, 247, 1.0),
            ws_hover_bg: rgba(137, 220, 235, 0.14),
            ws_hover_border: rgba(137, 220, 235, 0.35),
            pill_bg: rgba(147, 153, 178, 0.08),
            pill_border: rgba(147, 153, 178, 0.14),
            pill_focused_bg: rgba(137, 180, 250, 0.18),
            pill_focused_border: rgba(137, 220, 235, 0.45),
            btn_icon_bg: rgba(147, 153, 178, 0.12),
            btn_icon_border: rgba(137, 220, 235, 0.18),
            binding_bg: rgba(203, 166, 247, 0.25),
            binding_border: rgba(203, 166, 247, 0.50),
            paused_bg: rgba(249, 226, 175, 0.20),
            paused_border: rgba(249, 226, 175, 0.45),
            danger_bg: rgba(243, 139, 168, 0.16),
            danger_border: rgba(243, 139, 168, 0.45),
            danger_confirm_bg: rgba(243, 139, 168, 0.35),
            toast_ok_bg: rgba(148, 226, 213, 0.18),
            toast_ok_border: rgba(148, 226, 213, 0.45),
            toast_err_bg: rgba(243, 139, 168, 0.18),
            input_bg: rgba(30, 30, 46, 0.85),
            slider_track: rgba(147, 153, 178, 0.25),
            slider_thumb_border: rgba(17, 17, 27, 1.0),
            wp_overlay_bg: rgba(17, 17, 27, 0.85),
            wp_webp_bg: rgba(249, 226, 175, 0.90),
            dark_text: rgba(17, 17, 27, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(245, 247, 255, 1.0),
            tooltip_bg: rgba(36, 38, 56, 0.96),
            liquid_glass: false,
            glass_mode: GlassMode::None,
            is_light: false,
        }
    }

    pub fn nord() -> Self {
        Self {
            bar_bg: rgba(46, 52, 64, 0.88),
            bar_border: rgba(136, 192, 208, 0.18),
            popup_bg: rgba(46, 52, 64, 0.95),
            popup_border: rgba(136, 192, 208, 0.24),
            card_bg: rgba(59, 66, 82, 0.78),
            card_hover: rgba(76, 86, 106, 0.90),
            border_subtle: rgba(216, 222, 233, 0.16),
            divider: rgba(216, 222, 233, 0.22),
            text: rgba(236, 239, 244, 1.0),
            text_bright: rgba(250, 252, 255, 1.0),
            text_muted: rgba(176, 188, 204, 1.0),
            text_dim: rgba(176, 188, 204, 0.35),
            accent_cyan: rgba(136, 192, 208, 1.0),
            accent_sky: rgba(129, 161, 193, 1.0),
            accent_indigo: rgba(94, 129, 172, 1.0),
            accent_teal: rgba(143, 188, 187, 1.0),
            accent_warn: rgba(235, 203, 139, 1.0),
            accent_danger: rgba(191, 97, 106, 1.0),
            ws_focused_a: rgba(129, 161, 193, 0.28),
            ws_focused_b: rgba(94, 129, 172, 0.28),
            ws_focused_border: rgba(136, 192, 208, 0.55),
            ws_displayed_bg: rgba(94, 129, 172, 0.28),
            ws_prev_border: rgba(216, 222, 233, 0.85),
            ws_prev_dot: rgba(216, 222, 233, 1.0),
            ws_hover_bg: rgba(136, 192, 208, 0.14),
            ws_hover_border: rgba(136, 192, 208, 0.35),
            pill_bg: rgba(216, 222, 233, 0.08),
            pill_border: rgba(216, 222, 233, 0.14),
            pill_focused_bg: rgba(136, 192, 208, 0.18),
            pill_focused_border: rgba(136, 192, 208, 0.45),
            btn_icon_bg: rgba(216, 222, 233, 0.12),
            btn_icon_border: rgba(136, 192, 208, 0.18),
            binding_bg: rgba(94, 129, 172, 0.25),
            binding_border: rgba(94, 129, 172, 0.50),
            paused_bg: rgba(235, 203, 139, 0.20),
            paused_border: rgba(235, 203, 139, 0.45),
            danger_bg: rgba(191, 97, 106, 0.16),
            danger_border: rgba(191, 97, 106, 0.45),
            danger_confirm_bg: rgba(191, 97, 106, 0.35),
            toast_ok_bg: rgba(143, 188, 187, 0.18),
            toast_ok_border: rgba(143, 188, 187, 0.45),
            toast_err_bg: rgba(191, 97, 106, 0.18),
            input_bg: rgba(46, 52, 64, 0.85),
            slider_track: rgba(216, 222, 233, 0.25),
            slider_thumb_border: rgba(34, 39, 49, 1.0),
            wp_overlay_bg: rgba(34, 39, 49, 0.85),
            wp_webp_bg: rgba(235, 203, 139, 0.90),
            dark_text: rgba(34, 39, 49, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(250, 252, 255, 1.0),
            tooltip_bg: rgba(59, 66, 82, 0.96),
            liquid_glass: false,
            glass_mode: GlassMode::None,
            is_light: false,
        }
    }

    pub fn gruvbox() -> Self {
        Self {
            bar_bg: rgba(40, 40, 40, 0.88),
            bar_border: rgba(131, 165, 152, 0.18),
            popup_bg: rgba(40, 40, 40, 0.95),
            popup_border: rgba(131, 165, 152, 0.24),
            card_bg: rgba(60, 56, 54, 0.78),
            card_hover: rgba(80, 73, 69, 0.90),
            border_subtle: rgba(168, 153, 132, 0.16),
            divider: rgba(168, 153, 132, 0.22),
            text: rgba(235, 219, 178, 1.0),
            text_bright: rgba(251, 241, 199, 1.0),
            text_muted: rgba(168, 153, 132, 1.0),
            text_dim: rgba(168, 153, 132, 0.35),
            accent_cyan: rgba(131, 165, 152, 1.0),
            accent_sky: rgba(69, 133, 136, 1.0),
            accent_indigo: rgba(211, 134, 155, 1.0),
            accent_teal: rgba(142, 192, 124, 1.0),
            accent_warn: rgba(250, 189, 47, 1.0),
            accent_danger: rgba(251, 73, 52, 1.0),
            ws_focused_a: rgba(69, 133, 136, 0.28),
            ws_focused_b: rgba(211, 134, 155, 0.28),
            ws_focused_border: rgba(131, 165, 152, 0.55),
            ws_displayed_bg: rgba(69, 133, 136, 0.28),
            ws_prev_border: rgba(250, 189, 47, 0.85),
            ws_prev_dot: rgba(250, 189, 47, 1.0),
            ws_hover_bg: rgba(131, 165, 152, 0.14),
            ws_hover_border: rgba(131, 165, 152, 0.35),
            pill_bg: rgba(168, 153, 132, 0.08),
            pill_border: rgba(168, 153, 132, 0.14),
            pill_focused_bg: rgba(131, 165, 152, 0.18),
            pill_focused_border: rgba(131, 165, 152, 0.45),
            btn_icon_bg: rgba(168, 153, 132, 0.12),
            btn_icon_border: rgba(131, 165, 152, 0.18),
            binding_bg: rgba(211, 134, 155, 0.25),
            binding_border: rgba(211, 134, 155, 0.50),
            paused_bg: rgba(250, 189, 47, 0.20),
            paused_border: rgba(250, 189, 47, 0.45),
            danger_bg: rgba(251, 73, 52, 0.16),
            danger_border: rgba(251, 73, 52, 0.45),
            danger_confirm_bg: rgba(251, 73, 52, 0.35),
            toast_ok_bg: rgba(142, 192, 124, 0.18),
            toast_ok_border: rgba(142, 192, 124, 0.45),
            toast_err_bg: rgba(251, 73, 52, 0.18),
            input_bg: rgba(40, 40, 40, 0.85),
            slider_track: rgba(168, 153, 132, 0.25),
            slider_thumb_border: rgba(28, 28, 28, 1.0),
            wp_overlay_bg: rgba(24, 24, 24, 0.85),
            wp_webp_bg: rgba(250, 189, 47, 0.90),
            dark_text: rgba(28, 28, 28, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgba(251, 241, 199, 1.0),
            tooltip_bg: rgba(60, 56, 54, 0.96),
            liquid_glass: false,
            glass_mode: GlassMode::None,
            is_light: false,
        }
    }

    pub fn from_wallpaper_rgb(primary: [u8; 3], secondary: [u8; 3], bg_tint: [u8; 3]) -> Self {
        let p = vivid_rgb(primary);
        let s = vivid_rgb(secondary);
        let indigo = vivid_rgb(mix_rgb(p, s, 0.5));
        let teal = vivid_rgb(mix_rgb(p, [45, 212, 191], 0.5));
        let tint = [
            bg_tint[0].clamp(10, 28),
            bg_tint[1].clamp(10, 28),
            bg_tint[2].clamp(10, 28),
        ];
        let card = [
            (tint[0] + 14).min(56),
            (tint[1] + 14).min(56),
            (tint[2] + 14).min(56),
        ];
        let card_hover = [
            (tint[0] + 28).min(72),
            (tint[1] + 28).min(72),
            (tint[2] + 28).min(72),
        ];
        let tooltip = [
            (tint[0] + 4).min(40),
            (tint[1] + 4).min(40),
            (tint[2] + 4).min(40),
        ];
        let darker = [
            tint[0].saturating_sub(6).max(8),
            tint[1].saturating_sub(6).max(8),
            tint[2].saturating_sub(6).max(8),
        ];
        let muted = mix_rgb(p, [150, 158, 174], 0.72);
        let text = [233, 239, 249];
        let text_bright = [248, 251, 255];
        let warn = [251, 191, 36];
        let danger = [251, 113, 133];
        Self {
            bar_bg: rgb_of(tint, 0.88),
            bar_border: rgb_of(p, 0.18),
            popup_bg: rgb_of(tint, 0.95),
            popup_border: rgb_of(p, 0.24),
            card_bg: rgb_of(card, 0.78),
            card_hover: rgb_of(card_hover, 0.90),
            border_subtle: rgb_of(muted, 0.16),
            divider: rgb_of(muted, 0.22),
            text: rgb_of(text, 1.0),
            text_bright: rgb_of(text_bright, 1.0),
            text_muted: rgb_of(muted, 1.0),
            text_dim: rgb_of(muted, 0.35),
            accent_cyan: rgb_of(p, 1.0),
            accent_sky: rgb_of(s, 1.0),
            accent_indigo: rgb_of(indigo, 1.0),
            accent_teal: rgb_of(teal, 1.0),
            accent_warn: rgb_of(warn, 1.0),
            accent_danger: rgb_of(danger, 1.0),
            ws_focused_a: rgb_of(s, 0.28),
            ws_focused_b: rgb_of(p, 0.28),
            ws_focused_border: rgb_of(p, 0.55),
            ws_displayed_bg: rgb_of(s, 0.28),
            ws_prev_border: rgb_of(p, 0.90),
            ws_prev_dot: rgb_of(p, 1.0),
            ws_hover_bg: rgb_of(p, 0.14),
            ws_hover_border: rgb_of(p, 0.35),
            pill_bg: rgb_of(p, 0.08),
            pill_border: rgb_of(p, 0.14),
            pill_focused_bg: rgb_of(s, 0.18),
            pill_focused_border: rgb_of(p, 0.45),
            btn_icon_bg: rgb_of(p, 0.12),
            btn_icon_border: rgb_of(p, 0.18),
            binding_bg: rgb_of(s, 0.25),
            binding_border: rgb_of(s, 0.50),
            paused_bg: rgb_of(warn, 0.20),
            paused_border: rgb_of(warn, 0.45),
            danger_bg: rgb_of(danger, 0.16),
            danger_border: rgb_of(danger, 0.45),
            danger_confirm_bg: rgb_of(danger, 0.35),
            toast_ok_bg: rgb_of(teal, 0.18),
            toast_ok_border: rgb_of(teal, 0.45),
            toast_err_bg: rgb_of(danger, 0.18),
            input_bg: rgb_of(tint, 0.85),
            slider_track: rgb_of(muted, 0.25),
            slider_thumb_border: rgb_of(darker, 1.0),
            wp_overlay_bg: rgb_of(darker, 0.85),
            wp_webp_bg: rgb_of(warn, 0.90),
            dark_text: rgba(14, 14, 18, 1.0),
            white: rgba(255, 255, 255, 1.0),
            prominent_text: rgb_of(text_bright, 1.0),
            tooltip_bg: rgb_of(tooltip, 0.96),
            liquid_glass: false,
            glass_mode: GlassMode::None,
            is_light: false,
        }
    }
}

pub struct GlassBackdrop {
    pub rev: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Clean unblurred wallpaper slice (<= 480px wide/tall) for Apple Liquid Glass optical lensing.
    pub sharp_width: u32,
    pub sharp_height: u32,
    pub sharp_bgra: Vec<u8>,
    /// Mean perceived luminance (`0.0..=1.0`) of top band (drives Bar adaptive scrim).
    pub top_luma: f32,
    /// Mean perceived luminance (`0.0..=1.0`) of full wallpaper (drives Popup/OSD/Tooltip scrim).
    pub avg_luma: f32,
}

static GLASS_BACKDROP: OnceLock<RwLock<Option<Arc<GlassBackdrop>>>> = OnceLock::new();
static GLASS_BACKDROP_REV: AtomicU64 = AtomicU64::new(0);
static GLASS_VARIANT: AtomicU8 = AtomicU8::new(GlassVariant::Regular as u8);
static GLASS_APPEARANCE: AtomicU8 = AtomicU8::new(GlassAppearance::Auto as u8);

thread_local! {
    static SURFACE_PALETTE_OVERRIDE: Cell<Option<ThemePalette>> = const { Cell::new(None) };
}

struct SurfaceToneGuard(Option<ThemePalette>);

impl Drop for SurfaceToneGuard {
    fn drop(&mut self) {
        SURFACE_PALETTE_OVERRIDE.with(|c| c.set(self.0));
    }
}

pub fn glass_variant() -> GlassVariant {
    GlassVariant::from_u8(GLASS_VARIANT.load(Ordering::Acquire))
}

pub fn set_glass_variant(variant: GlassVariant) {
    GLASS_VARIANT.store(variant.as_u8(), Ordering::Release);
}

pub fn glass_appearance() -> GlassAppearance {
    GlassAppearance::from_u8(GLASS_APPEARANCE.load(Ordering::Acquire))
}

pub fn set_glass_appearance(appearance: GlassAppearance) {
    GLASS_APPEARANCE.store(appearance.as_u8(), Ordering::Release);
    if active_base().is_apple_glass() {
        let next = match appearance {
            GlassAppearance::Light => ThemePalette::apple_liquid_light(),
            GlassAppearance::Dark | GlassAppearance::Auto => ThemePalette::apple_liquid_dark(),
        };
        set_active(next);
    }
}

/// Hysteresis-guarded light/dark selection for an Apple Liquid Glass surface.
pub fn resolve_surface_is_light(luma: f32, prev_is_light: Option<bool>) -> bool {
    match glass_appearance() {
        GlassAppearance::Light => true,
        GlassAppearance::Dark => false,
        GlassAppearance::Auto => {
            let l = luma.clamp(0.0, 1.0);
            match prev_is_light {
                Some(true) => l > 0.49,
                Some(false) => l >= 0.57,
                None => l >= 0.53,
            }
        }
    }
}

/// Temporarily overrides `theme::active()` with the matching Light or Dark Apple crystal ink
/// palette for the duration of `f`. Restores safely on panic/unwind and supports nesting.
pub fn with_surface_tone<R>(is_light: bool, f: impl FnOnce() -> R) -> R {
    if active_base().glass_mode != GlassMode::AppleLiquid {
        return f();
    }
    let next = if is_light {
        ThemePalette::apple_liquid_light()
    } else {
        ThemePalette::apple_liquid_dark()
    };
    let prev = SURFACE_PALETTE_OVERRIDE.with(|c| c.replace(Some(next)));
    let _guard = SurfaceToneGuard(prev);
    f()
}

fn glass_backdrop_slot() -> &'static RwLock<Option<Arc<GlassBackdrop>>> {
    GLASS_BACKDROP.get_or_init(|| RwLock::new(None))
}

#[allow(clippy::too_many_arguments)]
pub fn set_glass_backdrop(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    sharp_width: u32,
    sharp_height: u32,
    sharp_bgra: Vec<u8>,
    top_luma: f32,
    avg_luma: f32,
) -> u64 {
    let rev = GLASS_BACKDROP_REV.fetch_add(1, Ordering::AcqRel) + 1;
    if let Ok(mut guard) = glass_backdrop_slot().write() {
        *guard = Some(Arc::new(GlassBackdrop {
            rev,
            width,
            height,
            bgra,
            sharp_width,
            sharp_height,
            sharp_bgra,
            top_luma: top_luma.clamp(0.0, 1.0),
            avg_luma: avg_luma.clamp(0.0, 1.0),
        }));
    }
    rev
}

pub fn clear_glass_backdrop() {
    GLASS_BACKDROP_REV.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut guard) = glass_backdrop_slot().write() {
        *guard = None;
    }
}

pub fn glass_backdrop() -> Option<Arc<GlassBackdrop>> {
    glass_backdrop_slot().read().ok().and_then(|g| g.clone())
}

pub fn glass_backdrop_rev() -> u64 {
    GLASS_BACKDROP_REV.load(Ordering::Acquire)
}

static ACTIVE_PALETTE: OnceLock<RwLock<ThemePalette>> = OnceLock::new();

fn active_slot() -> &'static RwLock<ThemePalette> {
    ACTIVE_PALETTE.get_or_init(|| RwLock::new(ThemePalette::frost()))
}

pub fn active_base() -> ThemePalette {
    active_slot()
        .read()
        .map(|guard| *guard)
        .unwrap_or_else(|_| ThemePalette::frost())
}

pub fn active() -> ThemePalette {
    SURFACE_PALETTE_OVERRIDE
        .with(|c| c.get())
        .unwrap_or_else(active_base)
}

pub fn set_active(palette: ThemePalette) {
    if let Ok(mut guard) = active_slot().write() {
        *guard = palette;
    }
}

pub fn apply_preset(name: &str) -> ThemePreset {
    let preset = ThemePreset::parse(name);
    let palette = match preset {
        ThemePreset::Frost => Some(ThemePalette::frost()),
        ThemePreset::Catppuccin => Some(ThemePalette::catppuccin()),
        ThemePreset::Nord => Some(ThemePalette::nord()),
        ThemePreset::Gruvbox => Some(ThemePalette::gruvbox()),
        ThemePreset::Wallpaper => None,
        ThemePreset::FrostGlass => Some(ThemePalette::frost_glass()),
        ThemePreset::LiquidGlass => Some(match glass_appearance() {
            GlassAppearance::Light => ThemePalette::apple_liquid_light(),
            GlassAppearance::Dark | GlassAppearance::Auto => ThemePalette::apple_liquid_dark(),
        }),
    };
    if let Some(palette) = palette {
        set_active(palette);
    }
    if !preset.uses_glass() {
        clear_glass_backdrop();
    }
    preset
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
    match active().glass_mode {
        GlassMode::AppleLiquid => 22.0,
        GlassMode::FrostGlass => 16.0,
        GlassMode::None => POPUP_RADIUS,
    }
}

// Nerd Font v3 glyphs (verified against installed JetBrainsMono NF by unit test)
pub mod icons {
    pub const SWAP_H: &str = "\u{F04E1}";
    pub const SWAP_V: &str = "\u{F04E2}";
    pub const CLOCK: &str = "\u{F0150}";
    pub const PREV: &str = "\u{F04AE}";
    pub const NEXT: &str = "\u{F04AD}";
    pub const PLAY: &str = "\u{F040A}";
    pub const PAUSE: &str = "\u{F03E4}";
    pub const VOL_OFF: &str = "\u{F0581}";
    pub const VOL_LOW: &str = "\u{F057F}";
    pub const VOL_MED: &str = "\u{F0580}";
    pub const VOL_HIGH: &str = "\u{F057E}";
    pub const ETHERNET: &str = "\u{F0200}";
    pub const VPN: &str = "\u{F0CC4}";
    pub const WIFI_4: &str = "\u{F0928}";
    pub const WIFI_3: &str = "\u{F0925}";
    pub const WIFI_2: &str = "\u{F0922}";
    pub const WIFI_1: &str = "\u{F091F}";
    pub const WIFI_0: &str = "\u{F092B}";
    pub const WIFI_OFF: &str = "\u{F092E}";
    pub const CPU: &str = "\u{F4BC}";
    pub const RAM: &str = "\u{F035B}";
    pub const BOLT: &str = "\u{F140B}";
    pub const BAT_4: &str = "\u{F240}";
    pub const BAT_3: &str = "\u{F241}";
    pub const BAT_2: &str = "\u{F242}";
    pub const BAT_1: &str = "\u{F243}";
    pub const BAT_0: &str = "\u{F244}";
    pub const CHEV_L: &str = "\u{F0141}";
    pub const CHEV_R: &str = "\u{F0142}";
    pub const BT: &str = "\u{F00AF}";
    pub const BT_OFF: &str = "\u{F00B2}";
    pub const IMG: &str = "\u{F02EB}";
    pub const TUNE: &str = "\u{F1542}";
    pub const BELL: &str = "\u{F009C}";
    pub const BELL_OFF: &str = "\u{F0A91}";
    pub const COFFEE: &str = "\u{F0176}";
    pub const CLOSE: &str = "\u{F0156}";
    pub const REFRESH: &str = "\u{F0450}";
    pub const MOON: &str = "\u{F0594}";
    pub const SUN: &str = "\u{F05A8}";
    pub const CROP: &str = "\u{F019E}";
    pub const COG: &str = "\u{F08BB}";
    pub const WIN: &str = "\u{F05B3}";
    pub const BRIGHT: &str = "\u{F00DF}";
    pub const MIC: &str = "\u{F036C}";
    pub const MIC_OFF: &str = "\u{F036D}";
    pub const CHECK_CIRCLE: &str = "\u{F05E0}";
    pub const CIRCLE_O: &str = "\u{F0766}";
    pub const LOCK: &str = "\u{F0341}";
    pub const SLEEP: &str = "\u{F0904}";
    pub const RESTART: &str = "\u{F0709}";
    pub const POWER: &str = "\u{F0425}";
    pub const CHEV_DOWN: &str = "\u{F0140}";
    pub const APP_WEB: &str = "\u{F059F}";
    pub const APP_TERM: &str = "\u{F018D}";
    pub const APP_CODE: &str = "\u{F0174}";
    pub const APP_CHAT: &str = "\u{F0361}";
    pub const APP_MUSIC: &str = "\u{F075A}";
    pub const APP_FOLDER: &str = "\u{F024B}";
    pub const APP_VIDEO: &str = "\u{F0567}";
    pub const APP_MAIL: &str = "\u{F01EE}";
    pub const APP_DOC: &str = "\u{F0219}";
    pub const APP_DEFAULT: &str = "\u{F05AF}";

    pub const ALL: &[(&str, &str)] = &[
        ("SWAP_H", SWAP_H),
        ("SWAP_V", SWAP_V),
        ("CLOCK", CLOCK),
        ("PREV", PREV),
        ("NEXT", NEXT),
        ("PLAY", PLAY),
        ("PAUSE", PAUSE),
        ("VOL_OFF", VOL_OFF),
        ("VOL_LOW", VOL_LOW),
        ("VOL_MED", VOL_MED),
        ("VOL_HIGH", VOL_HIGH),
        ("ETHERNET", ETHERNET),
        ("VPN", VPN),
        ("WIFI_4", WIFI_4),
        ("WIFI_3", WIFI_3),
        ("WIFI_2", WIFI_2),
        ("WIFI_1", WIFI_1),
        ("WIFI_0", WIFI_0),
        ("WIFI_OFF", WIFI_OFF),
        ("CPU", CPU),
        ("RAM", RAM),
        ("BOLT", BOLT),
        ("BAT_4", BAT_4),
        ("BAT_3", BAT_3),
        ("BAT_2", BAT_2),
        ("BAT_1", BAT_1),
        ("BAT_0", BAT_0),
        ("CHEV_L", CHEV_L),
        ("CHEV_R", CHEV_R),
        ("BT", BT),
        ("BT_OFF", BT_OFF),
        ("IMG", IMG),
        ("TUNE", TUNE),
        ("BELL", BELL),
        ("BELL_OFF", BELL_OFF),
        ("COFFEE", COFFEE),
        ("CLOSE", CLOSE),
        ("REFRESH", REFRESH),
        ("MOON", MOON),
        ("SUN", SUN),
        ("CROP", CROP),
        ("COG", COG),
        ("WIN", WIN),
        ("BRIGHT", BRIGHT),
        ("MIC", MIC),
        ("MIC_OFF", MIC_OFF),
        ("CHECK_CIRCLE", CHECK_CIRCLE),
        ("CIRCLE_O", CIRCLE_O),
        ("LOCK", LOCK),
        ("SLEEP", SLEEP),
        ("RESTART", RESTART),
        ("POWER", POWER),
        ("CHEV_DOWN", CHEV_DOWN),
        ("APP_WEB", APP_WEB),
        ("APP_TERM", APP_TERM),
        ("APP_CODE", APP_CODE),
        ("APP_CHAT", APP_CHAT),
        ("APP_MUSIC", APP_MUSIC),
        ("APP_FOLDER", APP_FOLDER),
        ("APP_VIDEO", APP_VIDEO),
        ("APP_MAIL", APP_MAIL),
        ("APP_DOC", APP_DOC),
        ("APP_DEFAULT", APP_DEFAULT),
    ];
}

/// Map a process name (with optional case-insensitive `.exe` suffix) to a workspace app icon.
pub fn process_app_icon(process_name: &str) -> &'static str {
    let lower = process_name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "msedge" | "chrome" | "firefox" | "brave" | "vivaldi" | "opera" | "zen" | "arc" => {
            icons::APP_WEB
        }
        "windowsterminal" | "wt" | "cmd" | "powershell" | "pwsh" | "alacritty" | "wezterm"
        | "kitty" | "mintty" => icons::APP_TERM,
        "code" | "cursor" | "antigravity" | "windsurf" | "devenv" | "idea64" | "rider64"
        | "rustrover64" | "zed" | "sublime_text" | "notepad++" => icons::APP_CODE,
        "telegram" | "discord" | "slack" | "teams" | "ms-teams" | "whatsapp" | "zalo"
        | "signal" => icons::APP_CHAT,
        "spotify" | "foobar2000" | "musicbee" | "aimp" => icons::APP_MUSIC,
        "explorer" | "files" | "totalcmd" => icons::APP_FOLDER,
        "vlc" | "mpv" | "obs64" | "potplayermini64" => icons::APP_VIDEO,
        "outlook" | "olk" | "thunderbird" => icons::APP_MAIL,
        "obsidian" | "notion" | "winword" | "excel" | "powerpnt" | "notepad" | "acrobat"
        | "sumatrapdf" => icons::APP_DOC,
        _ => icons::APP_DEFAULT,
    }
}
