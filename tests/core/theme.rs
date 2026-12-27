use frostbar::core::theme::{
    active, apply_preset, icons, process_app_icon, set_active, ThemePalette, ThemePreset, BAR_BG,
    FONT_FAMILY, PRESET_NAMES,
};
use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F;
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
        let wide: Vec<u16> = FONT_FAMILY
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut idx = 0u32;
        let mut exists = false.into();
        collection
            .FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
            .expect("FindFamilyName");
        if !exists.as_bool() {
            // CI runners (e.g. windows-latest) do not preinstall Nerd Fonts.
            eprintln!(
                "skipping glyph check: font '{}' is not installed",
                FONT_FAMILY
            );
            return;
        }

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

#[test]
fn process_app_icon_maps_known_and_unknown() {
    assert_eq!(process_app_icon("MSEDGE.EXE"), icons::APP_WEB);
    assert_eq!(process_app_icon("wt.exe"), icons::APP_TERM);
    assert_eq!(process_app_icon("code"), icons::APP_CODE);
    assert_eq!(process_app_icon("Telegram.EXE"), icons::APP_CHAT);
    assert_eq!(process_app_icon("spotify.exe"), icons::APP_MUSIC);
    assert_eq!(process_app_icon("explorer.exe"), icons::APP_FOLDER);
    assert_eq!(process_app_icon("vlc.exe"), icons::APP_VIDEO);
    assert_eq!(process_app_icon("outlook.exe"), icons::APP_MAIL);
    assert_eq!(process_app_icon("Obsidian.exe"), icons::APP_DOC);
    assert_eq!(process_app_icon("unknown.exe"), icons::APP_DEFAULT);
    assert_eq!(process_app_icon(""), icons::APP_DEFAULT);
}

fn color_tuple(c: D2D1_COLOR_F) -> (f32, f32, f32, f32) {
    (c.r, c.g, c.b, c.a)
}

fn luminance(c: D2D1_COLOR_F) -> f32 {
    0.2126 * c.r + 0.7152 * c.g + 0.0722 * c.b
}

#[test]
fn theme_preset_parse_is_case_insensitive_with_frost_default() {
    assert_eq!(ThemePreset::parse("frost"), ThemePreset::Frost);
    assert_eq!(ThemePreset::parse(" Catppuccin "), ThemePreset::Catppuccin);
    assert_eq!(ThemePreset::parse("NORD"), ThemePreset::Nord);
    assert_eq!(ThemePreset::parse("gruvbox"), ThemePreset::Gruvbox);
    assert_eq!(ThemePreset::parse("Wallpaper"), ThemePreset::Wallpaper);
    assert_eq!(
        ThemePreset::parse(" Liquid-Glass "),
        ThemePreset::LiquidGlass
    );
    assert_eq!(ThemePreset::parse("unknown"), ThemePreset::Frost);
    assert_eq!(ThemePreset::parse(""), ThemePreset::Frost);
    assert_eq!(
        PRESET_NAMES,
        &[
            "frost",
            "catppuccin",
            "nord",
            "gruvbox",
            "wallpaper",
            "liquid-glass"
        ]
    );
    for name in PRESET_NAMES {
        assert_eq!(ThemePreset::parse(name).as_str(), *name);
    }
}

#[test]
fn theme_palettes_are_distinct_and_high_contrast() {
    let palettes = [
        ("frost", ThemePalette::frost()),
        ("catppuccin", ThemePalette::catppuccin()),
        ("nord", ThemePalette::nord()),
        ("gruvbox", ThemePalette::gruvbox()),
        ("liquid-glass", ThemePalette::liquid_glass()),
        (
            "wallpaper",
            ThemePalette::from_wallpaper_rgb([30, 110, 235], [240, 120, 25], [48, 36, 30]),
        ),
    ];

    for (name, p) in &palettes {
        assert_eq!(
            p.ws_prev_dot.a, 1.0,
            "{name}: ws_prev_dot alpha must be 1.0"
        );
        assert!(
            p.ws_prev_border.a >= 0.85,
            "{name}: ws_prev_border alpha must be >= 0.85"
        );
        assert!(
            luminance(p.text) > luminance(p.bar_bg) + 0.5,
            "{name}: text must be much brighter than bar background"
        );
        assert!(
            luminance(p.text) > 0.6,
            "{name}: text must remain legible/light"
        );
        assert!(
            luminance(p.bar_bg) < 0.35,
            "{name}: bar background must be dark"
        );
        if *name == "wallpaper" {
            for channel in [p.bar_bg.r, p.bar_bg.g, p.bar_bg.b] {
                assert!(
                    (10.0 / 255.0..=28.0 / 255.0 + 0.001).contains(&channel),
                    "{name}: wallpaper-tinted bar background channel out of dark range: {channel}"
                );
            }
        }
    }

    for i in 0..palettes.len() {
        for j in (i + 1)..palettes.len() {
            assert_ne!(
                color_tuple(palettes[i].1.bar_bg),
                color_tuple(palettes[j].1.bar_bg),
                "{} and {} should have distinct bar backgrounds",
                palettes[i].0,
                palettes[j].0
            );
            assert_ne!(
                color_tuple(palettes[i].1.accent_cyan),
                color_tuple(palettes[j].1.accent_cyan),
                "{} and {} should have distinct accents",
                palettes[i].0,
                palettes[j].0
            );
        }
    }

    let frost = ThemePalette::frost();
    assert_eq!(color_tuple(frost.bar_bg), color_tuple(BAR_BG));
}

#[test]
fn apply_preset_updates_active_palette_and_restores_frost() {
    let _ = apply_preset("nord");
    assert_eq!(
        color_tuple(active().bar_bg),
        color_tuple(ThemePalette::nord().bar_bg)
    );
    assert_eq!(apply_preset("Gruvbox"), ThemePreset::Gruvbox);
    assert_eq!(
        color_tuple(active().accent_cyan),
        color_tuple(ThemePalette::gruvbox().accent_cyan)
    );

    set_active(ThemePalette::catppuccin());
    let before = active();
    assert_eq!(apply_preset("wallpaper"), ThemePreset::Wallpaper);
    assert_eq!(color_tuple(active().bar_bg), color_tuple(before.bar_bg));

    set_active(ThemePalette::from_wallpaper_rgb(
        [20, 90, 220],
        [245, 130, 30],
        [40, 30, 25],
    ));
    assert_eq!(active().ws_prev_dot.a, 1.0);

    // Restore default palette so other tests are unaffected.
    assert_eq!(apply_preset("frost"), ThemePreset::Frost);
    assert_eq!(
        color_tuple(active().bar_bg),
        color_tuple(ThemePalette::frost().bar_bg)
    );
}
