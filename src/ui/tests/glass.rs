use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::{offscreen_bar, populated_state, THEME_TEST_LOCK};
use crate::core::i18n::Lang;
use crate::core::state::{AppAudioSession, AudioDevice};
use crate::core::theme::{self, GlassAppearance, GlassVariant, ThemePalette, ThemePreset};
use crate::surface::{
    CapturedBackdrop, D2DContext, FlowEntrance, LayeredSurface, LiquidDroplet, PressPulse,
    ScreenRegion, SmoothPointer,
};
use crate::ui::{ControlTab, MonitorInfo, PopupKind, PopupState, UiShell};

#[test]
fn render_bar_across_all_theme_presets() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    for preset in ["frost", "catppuccin", "nord", "gruvbox", "liquid-glass"] {
        theme::apply_preset(preset);
        let mut bw = offscreen_bar(&ctx);
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(
            !bw.hits.is_empty(),
            "{preset} bar should register hit rects"
        );
    }

    // Exercise Liquid Glass with a real blurred backdrop across bar, popup, and OSD.
    let synthetic = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(64, 36, |x, y| {
        image::Rgba([(x * 4) as u8, (y * 7) as u8, 210, 255])
    }));
    let built = crate::services::wallpapers::build_blurred_backdrop_from_image(&synthetic)
        .expect("synthetic backdrop should build");
    theme::apply_preset("liquid-glass");
    theme::set_glass_backdrop(
        built.width,
        built.height,
        built.bgra,
        built.top_luma,
        built.avg_luma,
    );
    assert!(theme::active().liquid_glass);
    assert!(theme::glass_backdrop().is_some());

    let mut bw = offscreen_bar(&ctx);
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(
        !bw.hits.is_empty(),
        "liquid-glass bar with backdrop should render"
    );

    let mut popup = PopupState {
        surface: LayeredSurface::new(&ctx, 344, 420, 96.0).ok(),
        ..Default::default()
    };
    if let Some(s) = popup.surface.as_ref() {
        s.set_backdrop_region(ScreenRegion::from_phys_rect(
            1500, 46, 1844, 466, 0, 0, 1920, 1080,
        ));
    }
    crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 1500, 46);
    assert!(
        !popup.hits.is_empty(),
        "liquid-glass popup should register hits"
    );

    let osd_surf = LayeredSurface::new(&ctx, 220, 44, 96.0).expect("OSD surface");
    osd_surf.set_backdrop_region(ScreenRegion::from_phys_rect(
        850, 960, 1070, 1004, 0, 0, 1920, 1080,
    ));
    osd_surf.begin();
    crate::ui::osd::draw_osd(
        &ctx,
        &osd_surf,
        &crate::ui::osd::OsdPayload::Volume {
            pct: 65,
            muted: false,
        },
        Lang::En,
    );
    let _ = osd_surf.end_and_present(HWND::default(), 0, 0);

    theme::set_active(ThemePalette::from_wallpaper_rgb(
        [220, 90, 40],
        [60, 180, 210],
        [18, 12, 10],
    ));
    let mut bw = offscreen_bar(&ctx);
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(
        !bw.hits.is_empty(),
        "wallpaper bar should register hit rects"
    );
    theme::apply_preset("frost");
    assert!(
        theme::glass_backdrop().is_none(),
        "switching away from liquid-glass must release backdrop RAM"
    );
}

#[test]
fn liquid_glass_preset_and_backdrop_math() {
    assert_eq!(ThemePreset::parse("liquid-glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("liquid_glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("LIQUIDGLASS"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("frost-glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::LiquidGlass.as_str(), "liquid-glass");
    assert!(ThemePalette::liquid_glass().liquid_glass);
    assert!(!ThemePalette::frost().liquid_glass);

    // Negative secondary monitor coordinates (-1920..0) must normalize into [0, 1].
    let reg = ScreenRegion::from_phys_rect(-1900, 8, -1400, 40, -1920, 0, 0, 1080)
        .expect("negative monitor coords should produce valid region");
    assert!(reg.u0 > 0.0 && reg.u1 < 1.0 && reg.u0 < reg.u1);
    assert!(reg.v0 > 0.0 && reg.v1 < 1.0 && reg.v0 < reg.v1);

    // Sub-region mapping keeps nested overlays (e.g. audio device dropdowns) aligned with parent.
    let sub = reg
        .sub_region(
            344.0,
            540.0,
            D2D_RECT_F {
                left: 22.0,
                top: 260.0,
                right: 322.0,
                bottom: 340.0,
            },
        )
        .expect("sub_region should succeed");
    assert!(sub.u0 > reg.u0 && sub.u1 < reg.u1 && sub.v0 > reg.v0 && sub.v1 < reg.v1);
    assert!((sub.mon_aspect - reg.mon_aspect).abs() < 1e-6);

    // Backdrop builder downscales large images (<= 480px), emits premultiplied BGRA, and measures luminance.
    let dark_img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        640,
        360,
        image::Rgba([20, 40, 80, 255]),
    ));
    let built_dark = crate::services::wallpapers::build_blurred_backdrop_from_image(&dark_img)
        .expect("dark backdrop builder should succeed");
    assert_eq!((built_dark.width, built_dark.height), (480, 270));
    assert_eq!(
        built_dark.bgra.len(),
        (built_dark.width * built_dark.height * 4) as usize
    );
    assert_eq!(built_dark.bgra[3], 255);
    assert!(built_dark.avg_luma < 0.30 && built_dark.top_luma < 0.30);

    let bright_img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        640,
        360,
        image::Rgba([235, 240, 245, 255]),
    ));
    let built_bright = crate::services::wallpapers::build_blurred_backdrop_from_image(&bright_img)
        .expect("bright backdrop builder should succeed");
    assert!(built_bright.avg_luma > 0.85 && built_bright.top_luma > 0.85);

    // Liquid Glass focus border uses crystal specular rim palette when auto_sync_theme is enabled.
    let border_cfg = crate::core::config::BorderConfig {
        auto_sync_theme: true,
        ..Default::default()
    };
    let (lg_active, lg_inactive) =
        crate::ui::borders::resolve_border_colors(&border_cfg, &ThemePalette::liquid_glass());
    assert_eq!(lg_active.len(), 4);
    assert!(lg_active[0].r > 0.95 && lg_inactive.a < 0.30);
}

#[test]
fn liquid_motion_droplet_pointer_and_entrance_settle_smoothly() {
    // Droplet snaps on first target, stretches while flowing slowly, and settles cleanly.
    let mut drop = LiquidDroplet::default();
    drop.set_target(10.0, 24.0);
    assert!(!drop.active);
    drop.set_target(90.0, 32.0);
    assert!(drop.active);
    let mut saw_stretch = false;
    let mut steps = 0;
    while drop.step(1.0 / 60.0) && steps < 120 {
        steps += 1;
        if let Some(r) = drop.render_rect(5.0, 27.0) {
            if (r.right - r.left) > drop.w + 0.5 && (r.bottom - r.top) < 22.0 {
                saw_stretch = true;
            }
        }
    }
    assert!(
        saw_stretch,
        "droplet should stretch and pinch while flowing"
    );
    assert!(
        steps > 10 && steps < 120,
        "droplet should settle slowly ({steps} frames)"
    );
    assert!(!drop.active);
    assert!((drop.x - 90.0).abs() < 0.1);
    assert!((drop.w - 32.0).abs() < 0.1);

    // Coarse busy-GPU frame deltas (e.g. 80ms) must sub-step to the same spring curve as 60fps.
    let mut drop_fine = LiquidDroplet::default();
    let mut drop_coarse = LiquidDroplet::default();
    drop_fine.set_target(10.0, 24.0);
    drop_coarse.set_target(10.0, 24.0);
    drop_fine.set_target(90.0, 24.0);
    drop_coarse.set_target(90.0, 24.0);
    for _ in 0..6 {
        drop_fine.step(1.0 / 60.0);
    }
    drop_coarse.step(0.10);
    assert!(
        (drop_fine.x - drop_coarse.x).abs() < 0.05 && (drop_fine.vx - drop_coarse.vx).abs() < 0.5,
        "100ms coarse step should match 6x 1/60s sub-steps (fine={}, coarse={})",
        drop_fine.x,
        drop_coarse.x
    );
    let mut coarse_steps = 0;
    while drop_coarse.step(0.08) && coarse_steps < 12 {
        coarse_steps += 1;
    }
    assert!(
        !drop_coarse.active && (drop_coarse.x - 90.0).abs() < 0.1,
        "droplet should settle cleanly under 80ms frame stalls ({coarse_steps} steps)"
    );
    let vr = drop
        .render_rect_vertical(10.0, 500.0)
        .expect("vertical droplet rect should be valid");
    assert!(vr.bottom > vr.top && vr.right > vr.left);

    // SmoothPointer chases target and fades cleanly to None on leave.
    let mut ptr = SmoothPointer::default();
    ptr.set_target(40.0, 16.0);
    for _ in 0..30 {
        ptr.step(1.0 / 60.0);
    }
    assert!(ptr.glass_pointer().is_some());
    ptr.set_target(180.0, 16.0);
    ptr.step(1.0 / 60.0);
    assert!(
        ptr.x > 40.0 && ptr.x < 180.0,
        "pointer should chase smoothly"
    );
    ptr.clear_target();
    let mut fade_steps = 0;
    while ptr.step(1.0 / 60.0) && fade_steps < 120 {
        fade_steps += 1;
    }
    assert!(!ptr.active);
    assert!(ptr.glass_pointer().is_none());

    // FlowEntrance starts offset/translucent and ends at (0, 255, false).
    let mut flow = FlowEntrance::default();
    let t0 = Instant::now();
    flow.start(-10.0, 280);
    let (dy0, a0, active0) = flow.sample(t0);
    assert!(active0 && dy0 <= 0 && a0 < 255);
    let (dy1, a1, active1) = flow.sample(t0 + Duration::from_millis(320));
    assert_eq!((dy1, a1, active1), (0, 255, false));

    // PressPulse swells and flashes on trigger, then settles cleanly to None.
    let mut pulse = PressPulse::default();
    let btn = D2D_RECT_F {
        left: 10.0,
        top: 5.0,
        right: 40.0,
        bottom: 27.0,
    };
    pulse.trigger(btn);
    let mid = pulse
        .sample(Instant::now() + Duration::from_millis(60))
        .expect("press pulse should be active mid-envelope");
    assert!(mid.inflate_px > 0.2 && mid.glow > 0.05);
    assert!(pulse
        .sample(Instant::now() + Duration::from_millis(300))
        .is_none());
    assert!(!pulse.is_active());

    // snap_to settles droplet immediately for Reduce Motion.
    drop.snap_to(200.0, 40.0);
    assert!(!drop.active && (drop.x - 200.0).abs() < 0.01 && (drop.w - 40.0).abs() < 0.01);
}

#[test]
fn apple_liquid_glass_renders_all_variants_tones_and_bento_offscreen() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    if let Ok(mut ctrl) = state.control.write() {
        ctrl.brightness = Some(72);
        ctrl.bluetooth = Some(true);
        ctrl.caffeine = true;
    }
    if let Ok(mut audio) = state.audio.write() {
        audio.playback = vec![
            AudioDevice {
                id: "out-1".into(),
                name: "Speakers".into(),
                volume: 65,
                is_muted: false,
                is_default: true,
            },
            AudioDevice {
                id: "out-2".into(),
                name: "Headphones".into(),
                volume: 40,
                is_muted: false,
                is_default: false,
            },
        ];
        audio.sessions = vec![AppAudioSession {
            id: "sess-1".into(),
            pid: 4242,
            name: "Spotify".into(),
            volume: 80,
            is_muted: false,
            is_active: true,
        }];
    }

    let synth = image::DynamicImage::ImageRgba8(image::RgbaImage::from_fn(96, 54, |x, y| {
        image::Rgba([(x * 2) as u8, (y * 4) as u8, 220, 255])
    }));
    let built = crate::services::wallpapers::build_blurred_backdrop_from_image(&synth)
        .expect("backdrop build");
    theme::set_glass_backdrop(
        built.width,
        built.height,
        built.bgra,
        built.top_luma,
        built.avg_luma,
    );

    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
        is_primary: true,
        dpi: 96.0,
    };

    // Control Center dimensions: 356x564 for Apple Liquid Glass vs 344x540 for classic Frost.
    theme::apply_preset("liquid-glass");
    let (_, _, lw_apple, lh_apple, _, _) =
        UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 32);
    assert_eq!((lw_apple, lh_apple), (356, 564));

    // Legacy alias `frost-glass` maps cleanly to Apple Liquid Glass.
    theme::apply_preset("frost-glass");
    let (_, _, lw_alias, lh_alias, _, _) =
        UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 32);
    assert_eq!((lw_alias, lh_alias), (356, 564));

    theme::apply_preset("frost");
    let (_, _, lw_classic, lh_classic, _, _) =
        UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 32);
    assert_eq!((lw_classic, lh_classic), (344, 540));

    // Exercise Apple Liquid Glass across all 3 variants x Light/Dark tones.
    theme::apply_preset("liquid-glass");
    let cap_dark = std::sync::Arc::new(CapturedBackdrop {
        rev: 9_001,
        width: 64,
        height: 64,
        bgra: vec![24; 64 * 64 * 4]
            .into_iter()
            .enumerate()
            .map(|(i, v)| if i % 4 == 3 { 255 } else { v })
            .collect(),
        luma: 0.12,
        suspected_drm_black: false,
    });
    let cap_light = std::sync::Arc::new(CapturedBackdrop {
        rev: 9_002,
        width: 64,
        height: 64,
        bgra: vec![235; 64 * 64 * 4]
            .into_iter()
            .enumerate()
            .map(|(i, v)| if i % 4 == 3 { 255 } else { v })
            .collect(),
        luma: 0.90,
        suspected_drm_black: false,
    });

    for variant in [
        GlassVariant::Clear,
        GlassVariant::Regular,
        GlassVariant::Tinted,
    ] {
        theme::set_glass_variant(variant);
        for (is_light, cap) in [(false, cap_dark.clone()), (true, cap_light.clone())] {
            theme::set_glass_appearance(if is_light {
                GlassAppearance::Light
            } else {
                GlassAppearance::Dark
            });
            theme::with_surface_tone(is_light, || {
                let mut bw = offscreen_bar(&ctx);
                crate::ui::bar::render(&ctx, &state, &mut bw);
                assert!(!bw.hits.is_empty());

                // Control Center Bento (Controls & Mixer)
                for tab in [ControlTab::Controls, ControlTab::Mixer] {
                    let mut popup = PopupState {
                        surface: LayeredSurface::new(&ctx, 356, 564, 96.0).ok(),
                        control_tab: tab,
                        show_out_menu: tab == ControlTab::Controls,
                        ..Default::default()
                    };
                    if let Some(s) = popup.surface.as_ref() {
                        s.set_captured_backdrop(Some(cap.clone()));
                        s.set_backdrop_region(ScreenRegion::from_phys_rect(
                            1556, 44, 1912, 608, 0, 0, 1920, 1080,
                        ));
                    }
                    crate::ui::popups::control::render(
                        &ctx,
                        HWND::default(),
                        &state,
                        &mut popup,
                        0,
                        0,
                    );
                    assert!(!popup.hits.is_empty());
                    for hit in &popup.hits {
                        assert!(hit.rect.left >= 0.0 && hit.rect.right <= 356.0);
                        assert!(hit.rect.top >= 0.0 && hit.rect.bottom <= 564.0);
                    }
                }

                // Palette, Calendar, Media, OSD
                let mut pal = PopupState {
                    surface: LayeredSurface::new(&ctx, 560, 400, 96.0).ok(),
                    ..Default::default()
                };
                if let Some(s) = pal.surface.as_ref() {
                    s.set_captured_backdrop(Some(cap.clone()));
                }
                crate::ui::popups::palette::render(&ctx, HWND::default(), &state, &mut pal, 0, 0);

                let mut cal = PopupState {
                    surface: LayeredSurface::new(&ctx, 300, 316, 96.0).ok(),
                    ..Default::default()
                };
                if let Some(s) = cal.surface.as_ref() {
                    s.set_captured_backdrop(Some(cap.clone()));
                }
                crate::ui::popups::calendar::render(
                    &ctx,
                    HWND::default(),
                    Lang::En,
                    &state,
                    &mut cal,
                    0,
                    0,
                );

                let mut med = PopupState {
                    surface: LayeredSurface::new(&ctx, 348, 224, 96.0).ok(),
                    ..Default::default()
                };
                if let Some(s) = med.surface.as_ref() {
                    s.set_captured_backdrop(Some(cap.clone()));
                }
                crate::ui::popups::media::render(&ctx, HWND::default(), &state, &mut med, 0, 0);

                let osd_surf = LayeredSurface::new(&ctx, 228, 46, 96.0).expect("osd surf");
                osd_surf.set_captured_backdrop(Some(cap));
                osd_surf.begin();
                crate::ui::osd::draw_osd(
                    &ctx,
                    &osd_surf,
                    &crate::ui::osd::OsdPayload::Volume {
                        pct: 64,
                        muted: false,
                    },
                    Lang::En,
                );
                let _ = osd_surf.end_and_present(HWND::default(), 0, 0);
            });
        }
    }

    // Restore global state
    theme::set_glass_variant(GlassVariant::Regular);
    theme::set_glass_appearance(GlassAppearance::Auto);
    theme::apply_preset("frost");
}
