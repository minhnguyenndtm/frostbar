use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;

use super::{
    rgba, ThemePalette, ACCENT_CYAN, ACCENT_DANGER, ACCENT_INDIGO, ACCENT_SKY, ACCENT_TEAL,
    ACCENT_WARN, BAR_BG, BAR_BORDER, BINDING_BG, BINDING_BORDER, BORDER_SUBTLE, BTN_ICON_BG,
    BTN_ICON_BORDER, CARD_BG, CARD_HOVER, DANGER_BG, DANGER_BORDER, DANGER_CONFIRM_BG, DARK_TEXT,
    DIVIDER, INPUT_BG, PAUSED_BG, PAUSED_BORDER, PILL_BG, PILL_BORDER, PILL_FOCUSED_BG,
    PILL_FOCUSED_BORDER, POPUP_BG, POPUP_BORDER, SLIDER_THUMB_BORDER, SLIDER_TRACK, TEXT,
    TEXT_BRIGHT, TEXT_DIM, TEXT_MUTED, TOAST_ERR_BG, TOAST_OK_BG, TOAST_OK_BORDER, TOOLTIP_BG,
    WP_OVERLAY_BG, WP_WEBP_BG, WS_DISPLAYED_BG, WS_FOCUSED_A, WS_FOCUSED_B, WS_FOCUSED_BORDER,
    WS_HOVER_BG, WS_HOVER_BORDER, WS_PREV_BORDER, WS_PREV_DOT,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemePreset {
    Frost,
    Catppuccin,
    Nord,
    Gruvbox,
    Wallpaper,
    LiquidGlass,
}

pub const PRESET_NAMES: &[&str] = &[
    "frost",
    "catppuccin",
    "nord",
    "gruvbox",
    "wallpaper",
    "liquid-glass",
];

impl ThemePreset {
    pub fn parse(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "catppuccin" => Self::Catppuccin,
            "nord" => Self::Nord,
            "gruvbox" => Self::Gruvbox,
            "wallpaper" => Self::Wallpaper,
            "liquid-glass"
            | "liquid_glass"
            | "liquidglass"
            | "apple-glass"
            | "apple_glass"
            | "tahoe"
            | "tahoe-glass"
            | "tahoe_glass"
            | "frost-glass"
            | "frost_glass"
            | "frostglass"
            | "liquid-glass-legacy" => Self::LiquidGlass,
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
        }
    }

    pub fn uses_glass(self) -> bool {
        matches!(self, Self::LiquidGlass)
    }

    pub fn next(self) -> Self {
        match self {
            Self::Frost => Self::Catppuccin,
            Self::Catppuccin => Self::Nord,
            Self::Nord => Self::Gruvbox,
            Self::Gruvbox => Self::Wallpaper,
            Self::Wallpaper => Self::LiquidGlass,
            Self::LiquidGlass => Self::Frost,
        }
    }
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
    let mut out = [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ];
    let srgb_rel_lum = |c: [u8; 3]| -> f32 {
        let lin = |u: u8| {
            let s = u as f32 / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    };
    let mut step = 0;
    while srgb_rel_lum(out) < 0.34 && step < 12 {
        out = mix_rgb(out, [255, 255, 255], 0.14);
        step += 1;
    }
    out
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
            prominent_text: TEXT_BRIGHT,
            tooltip_bg: TOOLTIP_BG,
            liquid_glass: false,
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
            ws_prev_border: rgba(242, 248, 255, 0.86),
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
            prominent_text: rgba(255, 255, 255, 1.0),
            tooltip_bg: rgba(18, 20, 26, 0.88),
            liquid_glass: true,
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
            accent_sky: rgba(0, 110, 232, 1.0),    // #006EE8 Apple Light System Blue
            accent_indigo: rgba(88, 86, 214, 1.0), // #5856D6
            accent_teal: rgba(26, 122, 48, 1.0),   // #1A7A30
            accent_warn: rgba(178, 80, 0, 1.0),    // #B25000
            accent_danger: rgba(215, 0, 21, 1.0),  // #D70015
            ws_focused_a: rgba(0, 102, 214, 0.94),
            ws_focused_b: rgba(0, 122, 255, 0.90),
            ws_focused_border: rgba(0, 80, 180, 0.45),
            ws_displayed_bg: rgba(15, 20, 28, 0.09),
            ws_prev_border: rgba(24, 34, 50, 0.85),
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
            prominent_text: rgba(255, 255, 255, 1.0),
            tooltip_bg: rgba(246, 248, 252, 0.90),
            liquid_glass: true,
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
            prominent_text: rgba(245, 247, 255, 1.0),
            tooltip_bg: rgba(36, 38, 56, 0.96),
            liquid_glass: false,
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
            accent_danger: rgba(232, 138, 146, 1.0),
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
            prominent_text: rgba(250, 252, 255, 1.0),
            tooltip_bg: rgba(59, 66, 82, 0.96),
            liquid_glass: false,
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
            text_muted: rgba(189, 174, 147, 1.0),
            text_dim: rgba(189, 174, 147, 0.35),
            accent_cyan: rgba(131, 165, 152, 1.0),
            accent_sky: rgba(104, 172, 175, 1.0),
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
            prominent_text: rgba(251, 241, 199, 1.0),
            tooltip_bg: rgba(60, 56, 54, 0.96),
            liquid_glass: false,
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
            prominent_text: rgb_of(text_bright, 1.0),
            tooltip_bg: rgb_of(tooltip, 0.96),
            liquid_glass: false,
            is_light: false,
        }
    }
}
