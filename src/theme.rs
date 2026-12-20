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
pub const WS_PREV_BORDER: D2D1_COLOR_F = rgba(165, 180, 252, 0.60);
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

pub const BAR_PAD_X: f32 = 8.0;
pub const BAR_RADIUS: f32 = 10.0;
pub const POPUP_RADIUS: f32 = 12.0;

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

    #[cfg(test)]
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
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::DirectWrite::{
        DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
        DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
    };

    #[test]
    fn all_icons_exist_in_jetbrains_mono_nf() {
        unsafe {
            let factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DWriteCreateFactory");
            let mut collection = None;
            factory
                .GetSystemFontCollection(&mut collection, false)
                .expect("GetSystemFontCollection");
            let collection = collection.expect("system font collection");
            let wide: Vec<u16> = FONT_FAMILY.encode_utf16().chain(std::iter::once(0)).collect();
            let mut idx = 0u32;
            let mut exists = false.into();
            collection
                .FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
                .expect("FindFamilyName");
            assert!(exists.as_bool(), "Font '{}' not installed", FONT_FAMILY);

            let family = collection.GetFontFamily(idx).expect("GetFontFamily");
            let font = family
                .GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                )
                .expect("GetFirstMatchingFont");

            let mut missing = Vec::new();
            for (name, glyph) in icons::ALL {
                let ch = glyph.chars().next().unwrap() as u32;
                let has = font.HasCharacter(ch).expect("HasCharacter");
                if !has.as_bool() {
                    missing.push(format!("{name} (U+{ch:04X})"));
                }
            }
            assert!(
                missing.is_empty(),
                "Missing glyphs in {}: {}",
                FONT_FAMILY,
                missing.join(", ")
            );
        }
    }
}
