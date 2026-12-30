use frostbar::core::theme::{
    active, apply_preset, glass_appearance, glass_variant, icons, popup_radius, process_app_icon,
    resolve_surface_is_light, set_active, set_glass_appearance, set_glass_variant,
    with_surface_tone, GlassAppearance, GlassVariant, ThemePalette, ThemePreset, BAR_BG,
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
    assert_eq!(process_app_icon("SystemSettings.exe"), icons::COG);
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
    assert_eq!(ThemePreset::parse("apple-glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("tahoe"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("tahoe-glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("frost-glass"), ThemePreset::LiquidGlass);
    assert_eq!(
        ThemePreset::parse("liquid-glass-legacy"),
        ThemePreset::LiquidGlass
    );
    assert!(ThemePreset::LiquidGlass.uses_glass());
    assert!(!ThemePreset::Frost.uses_glass());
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
    assert_eq!(ThemePreset::Frost.next(), ThemePreset::Catppuccin);
    assert_eq!(ThemePreset::Catppuccin.next(), ThemePreset::Nord);
    assert_eq!(ThemePreset::Nord.next(), ThemePreset::Gruvbox);
    assert_eq!(ThemePreset::Gruvbox.next(), ThemePreset::Wallpaper);
    assert_eq!(ThemePreset::Wallpaper.next(), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::LiquidGlass.next(), ThemePreset::Frost);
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

#[test]
fn glass_variant_appearance_config_compat_and_wcag() {
    assert_eq!(
        GlassVariant::parse_strict("CLEAR"),
        Some(GlassVariant::Clear)
    );
    assert_eq!(
        GlassVariant::parse_strict("regular"),
        Some(GlassVariant::Regular)
    );
    assert_eq!(
        GlassVariant::parse_strict("tinted"),
        Some(GlassVariant::Tinted)
    );
    assert_eq!(GlassVariant::parse_strict("invalid"), None);
    assert_eq!(GlassVariant::parse("bad"), GlassVariant::Regular);

    assert_eq!(
        GlassAppearance::parse_strict("auto"),
        Some(GlassAppearance::Auto)
    );
    assert_eq!(
        GlassAppearance::parse_strict("LIGHT"),
        Some(GlassAppearance::Light)
    );
    assert_eq!(
        GlassAppearance::parse_strict("dark"),
        Some(GlassAppearance::Dark)
    );
    assert_eq!(GlassAppearance::parse_strict("sepia"), None);
    assert_eq!(GlassAppearance::parse("bad"), GlassAppearance::Auto);

    assert_eq!(GlassVariant::Regular.next(), GlassVariant::Clear);
    assert_eq!(GlassVariant::Clear.next(), GlassVariant::Tinted);
    assert_eq!(GlassVariant::Tinted.next(), GlassVariant::Regular);

    assert_eq!(GlassAppearance::Auto.next(), GlassAppearance::Light);
    assert_eq!(GlassAppearance::Light.next(), GlassAppearance::Dark);
    assert_eq!(GlassAppearance::Dark.next(), GlassAppearance::Auto);

    // Backward compatibility: older config.json missing both new fields must default cleanly.
    let mut cfg: frostbar::core::config::Config =
        serde_json::from_str(r#"{"theme":"tahoe"}"#).expect("parse legacy config");
    cfg.normalize();
    assert_eq!(cfg.theme, "liquid-glass");
    assert_eq!(cfg.glass_variant, "regular");
    assert_eq!(cfg.glass_appearance, "auto");

    // Hysteresis thresholds in Auto mode.
    set_glass_appearance(GlassAppearance::Auto);
    assert!(resolve_surface_is_light(0.53, None));
    assert!(!resolve_surface_is_light(0.52, None));
    assert!(resolve_surface_is_light(0.50, Some(true)));
    assert!(!resolve_surface_is_light(0.49, Some(true)));
    assert!(!resolve_surface_is_light(0.56, Some(false)));
    assert!(resolve_surface_is_light(0.57, Some(false)));

    set_glass_appearance(GlassAppearance::Light);
    assert!(resolve_surface_is_light(0.05, Some(false)));
    set_glass_appearance(GlassAppearance::Dark);
    assert!(!resolve_surface_is_light(0.95, Some(true)));
    set_glass_appearance(GlassAppearance::Auto);

    // Light/Dark crystal palettes preserve strong text contrast and white prominent labels.
    let light = ThemePalette::apple_liquid_light();
    let dark = ThemePalette::apple_liquid_dark();
    assert!(light.is_light && !dark.is_light);
    assert!(light.liquid_glass && dark.liquid_glass);
    assert_eq!(color_tuple(light.prominent_text), (1.0, 1.0, 1.0, 1.0));
    assert_eq!(color_tuple(dark.prominent_text), (1.0, 1.0, 1.0, 1.0));

    let srgb_to_lin = |v: f32| -> f32 {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    let wcag_lum = |c: D2D1_COLOR_F| -> f32 {
        0.2126 * srgb_to_lin(c.r) + 0.7152 * srgb_to_lin(c.g) + 0.0722 * srgb_to_lin(c.b)
    };
    let wcag_ratio = |a: D2D1_COLOR_F, b: D2D1_COLOR_F| -> f32 {
        let la = wcag_lum(a) + 0.05;
        let lb = wcag_lum(b) + 0.05;
        la.max(lb) / la.min(lb)
    };
    assert!(wcag_ratio(light.text, light.bar_bg) > 10.0);
    assert!(wcag_ratio(light.prominent_text, light.ws_focused_a) >= 4.5);
    assert!(wcag_ratio(dark.text, dark.bar_bg) > 10.0);
    assert!(wcag_ratio(dark.prominent_text, dark.ws_focused_a) >= 4.5);

    // Popup radii by glass mode.
    set_glass_variant(GlassVariant::Regular);
    assert_eq!(glass_variant(), GlassVariant::Regular);
    assert_eq!(glass_appearance(), GlassAppearance::Auto);
    let _ = apply_preset("liquid-glass");
    assert_eq!(popup_radius(), 22.0);
    let _ = apply_preset("frost-glass");
    assert_eq!(popup_radius(), 22.0);
    let _ = apply_preset("frost");
    assert_eq!(popup_radius(), 12.0);
}

#[test]
fn with_surface_tone_restores_on_nested_and_panic_unwind() {
    let _ = apply_preset("liquid-glass");
    set_glass_appearance(GlassAppearance::Auto);
    assert!(!active().is_light);

    with_surface_tone(true, || {
        assert!(active().is_light);
        with_surface_tone(false, || {
            assert!(!active().is_light);
        });
        assert!(active().is_light);
    });
    assert!(!active().is_light);

    let caught = std::panic::catch_unwind(|| {
        with_surface_tone(true, || {
            assert!(active().is_light);
            panic!("simulated render panic");
        });
    });
    assert!(caught.is_err());
    assert!(
        !active().is_light,
        "RAII guard must restore palette after unwind"
    );

    let _ = apply_preset("frost");
}

fn srgb_to_lin(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn rel_lum(c: D2D1_COLOR_F) -> f32 {
    0.2126 * srgb_to_lin(c.r.clamp(0.0, 1.0))
        + 0.7152 * srgb_to_lin(c.g.clamp(0.0, 1.0))
        + 0.0722 * srgb_to_lin(c.b.clamp(0.0, 1.0))
}

fn blend_over(fg: D2D1_COLOR_F, bg: D2D1_COLOR_F) -> D2D1_COLOR_F {
    let a = fg.a.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: fg.r * a + bg.r * (1.0 - a),
        g: fg.g * a + bg.g * (1.0 - a),
        b: fg.b * a + bg.b * (1.0 - a),
        a: 1.0,
    }
}

fn contrast_ratio(a: D2D1_COLOR_F, b: D2D1_COLOR_F) -> f32 {
    let la = rel_lum(a);
    let lb = rel_lum(b);
    let (hi, lo) = if la >= lb { (la, lb) } else { (lb, la) };
    (hi + 0.05) / (lo + 0.05)
}

#[test]
fn all_themes_meet_wcag_aa_contrast_and_bottom_luma_works() {
    let palettes = [
        ("frost", ThemePalette::frost()),
        ("apple_liquid_dark", ThemePalette::apple_liquid_dark()),
        ("apple_liquid_light", ThemePalette::apple_liquid_light()),
        ("catppuccin", ThemePalette::catppuccin()),
        ("nord", ThemePalette::nord()),
        ("gruvbox", ThemePalette::gruvbox()),
        (
            "wallpaper_dark_accent",
            ThemePalette::from_wallpaper_rgb([25, 35, 90], [100, 18, 40], [18, 22, 30]),
        ),
    ];

    for (name, p) in &palettes {
        let base_bg = if p.is_light {
            frostbar::core::theme::rgba(248, 250, 252, 1.0)
        } else {
            frostbar::core::theme::rgba(12, 14, 18, 1.0)
        };
        let popup_bg = blend_over(p.popup_bg, base_bg);
        let card_bg = blend_over(p.card_bg, popup_bg);
        let fg = blend_over(p.text, popup_bg);
        let fg_muted = blend_over(p.text_muted, card_bg);
        let accent = blend_over(p.accent_cyan, card_bg);

        assert!(
            contrast_ratio(fg, popup_bg) >= 4.5,
            "{name}: text vs popup_bg contrast {:.2} < 4.5",
            contrast_ratio(fg, popup_bg)
        );
        assert!(
            contrast_ratio(fg_muted, card_bg) >= 4.5,
            "{name}: text_muted vs card_bg contrast {:.2} < 4.5",
            contrast_ratio(fg_muted, card_bg)
        );
        assert!(
            contrast_ratio(accent, card_bg) >= 3.0,
            "{name}: accent_cyan vs card_bg contrast {:.2} < 3.0",
            contrast_ratio(accent, card_bg)
        );
        assert!(
            p.text_dim.a >= 0.60,
            "{name}: text_dim alpha {:.2} < 0.60",
            p.text_dim.a
        );
        let track_over_popup = blend_over(p.slider_track, popup_bg);
        assert!(
            contrast_ratio(track_over_popup, popup_bg) >= 3.0
                || contrast_ratio(blend_over(p.slider_track, card_bg), card_bg) >= 3.0,
            "{name}: slider_track contrast vs popup_bg ({:.2}) and card_bg ({:.2}) < 3.0",
            contrast_ratio(track_over_popup, popup_bg),
            contrast_ratio(blend_over(p.slider_track, card_bg), card_bg)
        );
        if p.is_light {
            assert!(
                contrast_ratio(blend_over(p.accent_teal, popup_bg), popup_bg) >= 4.5,
                "{name}: accent_teal vs popup_bg contrast {:.2} < 4.5",
                contrast_ratio(blend_over(p.accent_teal, popup_bg), popup_bg)
            );
        }
    }

    // Verify bottom_luma is measured independently from top_luma.
    let mut img = image::RgbaImage::new(64, 64);
    for (_, y, px) in img.enumerate_pixels_mut() {
        *px = if y < 32 {
            image::Rgba([20, 20, 24, 255])
        } else {
            image::Rgba([245, 245, 248, 255])
        };
    }
    let dyn_img = image::DynamicImage::ImageRgba8(img);
    let built = frostbar::services::wallpapers::build_blurred_backdrop_from_image(&dyn_img)
        .expect("backdrop built");
    assert!(
        built.top_luma < 0.2 && built.bottom_luma > 0.9,
        "expected dark top ({:.2}) and bright bottom ({:.2})",
        built.top_luma,
        built.bottom_luma
    );
    let _rev = frostbar::core::theme::set_glass_backdrop_bands(
        built.width,
        built.height,
        built.bgra,
        built.top_luma,
        built.bottom_luma,
        built.avg_luma,
    );
    let stored = frostbar::core::theme::glass_backdrop().expect("stored backdrop");
    assert!((stored.top_luma - built.top_luma).abs() < 1e-4);
    assert!((stored.bottom_luma - built.bottom_luma).abs() < 1e-4);
    frostbar::core::theme::clear_glass_backdrop();
}
