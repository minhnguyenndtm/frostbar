use std::collections::VecDeque;
use std::sync::Arc;

use super::*;
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::state::{
    AppAudioSession, AppState, AudioDevice, AudioState, MediaState, SysInfoState, WmMonitor,
    WmState, WmWindow, WmWorkspace,
};

static THEME_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Builds an offscreen bar window with a fake HWND and a 1920x32 surface at 96 DPI.
fn offscreen_bar(ctx: &D2DContext) -> BarWindow {
    offscreen_bar_at_dpi(ctx, 96.0)
}

/// Builds an offscreen bar window with a fake HWND and a 1920x32 logical surface at `dpi`.
fn offscreen_bar_at_dpi(ctx: &D2DContext, dpi: f32) -> BarWindow {
    let monitor = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
        is_primary: true,
        dpi,
    };
    let surface =
        LayeredSurface::new(ctx, 1920, 32, dpi).expect("offscreen bar surface should be created");
    BarWindow {
        hwnd: HWND::default(),
        monitor,
        surface,
        hits: Vec::new(),
        tray_scroll_rect: None,
        ws_scroll_rect: None,
        vol_scroll_rect: None,
        tray_expanded: false,
        tray_scroll_x: 0.0,
        tray_max_scroll_x: 0.0,
        hover_pt: None,
        tray_bmps: HashMap::new(),
        media_marquee_px: 0.0,
        media_full_w: 0.0,
        media_marquee_overflows: false,
        media_marquee_title: String::new(),
        ws_droplet: crate::surface::LiquidDroplet::default(),
        hover_droplet: crate::surface::LiquidDroplet::default(),
        tray_anim: crate::surface::LiquidDroplet::default(),
        hover_island: 0,
        hover_vband: (0.0, 0.0),
        glass_pointer: crate::surface::SmoothPointer::default(),
        press_pulse: crate::surface::PressPulse::default(),
        bleed_top: 0.0,
        island_rects: [D2D_RECT_F::default(); 3],
        dock_hover: crate::surface::DockHover::default(),
        last_glass_light: None,
    }
}

/// Populates a state with monitor/workspaces (including `monocle_indicator`),
/// audio, media, sysinfo, and visualizer bars.
fn populated_state(lang: Lang) -> Arc<AppState> {
    let state = Arc::new(AppState::new(Config::default()));
    state.set_lang(lang);

    if let Ok(mut wm) = state.wm.write() {
        *wm = WmState {
            connected: true,
            paused: false,
            tiling_direction: "horizontal".into(),
            binding_modes: Vec::new(),
            monitors: vec![WmMonitor {
                id: "m1".into(),
                device_name: r"\\.\DISPLAY1".into(),
                x: 0,
                y: 0,
                has_focus: true,
                workspaces: vec![
                    WmWorkspace {
                        name: "1".into(),
                        display_name: None,
                        has_focus: false,
                        is_displayed: false,
                        has_notification: false,
                        windows: Vec::new(),
                        layout_mode: "bsp".into(),
                        monocle_indicator: None,
                    },
                    WmWorkspace {
                        name: "2".into(),
                        display_name: Some("web".into()),
                        has_focus: true,
                        is_displayed: true,
                        has_notification: false,
                        windows: vec![WmWindow {
                            id: "w1".into(),
                            handle: 1234,
                            title: "Frostbar — Docs".into(),
                            process_name: "firefox".into(),
                            has_focus: true,
                            is_minimized: false,
                        }],
                        layout_mode: "monocle".into(),
                        monocle_indicator: Some("[1/2]".into()),
                    },
                ],
            }],
            prev_workspace: None,
            last_focused_ws: None,
            ..Default::default()
        };
    }

    if let Ok(mut audio) = state.audio.write() {
        *audio = AudioState {
            playback: vec![AudioDevice {
                id: "sp1".into(),
                name: "Speakers".into(),
                volume: 65,
                is_muted: false,
                is_default: true,
            }],
            recording: vec![AudioDevice {
                id: "mic1".into(),
                name: "Microphone".into(),
                volume: 40,
                is_muted: true,
                is_default: true,
            }],
            default_playback_id: "sp1".into(),
            default_recording_id: "mic1".into(),
            ..Default::default()
        };
    }

    if let Ok(mut media) = state.media.write() {
        *media = MediaState {
            title: "Midnight City".into(),
            artist: "M83".into(),
            is_playing: true,
            can_prev: true,
            can_next: true,
            ..Default::default()
        };
    }

    if let Ok(mut sys) = state.sysinfo.write() {
        let mut history = VecDeque::new();
        for i in 0..10u8 {
            history.push_back((i * 10, 100 - i * 5));
        }
        *sys = SysInfoState {
            cpu_usage: 37.5,
            mem_usage: 62.0,
            mem_used_gb: 9.9,
            mem_total_gb: 16.0,
            history,
            has_battery: true,
            battery_pct: 81,
            is_charging: false,
            net_kind: crate::core::state::NetworkKind::Wifi,
            net_ssid: "FrostNet".into(),
            wifi_signal: 4,
        };
    }

    state.set_viz_bars([1, 4, 8, 9, 6, 3, 7, 2]);
    state
}

#[test]
fn popup_dims_and_pos_clamps_high_dpi_and_negative_monitor_coords() {
    let kinds = [
        PopupKind::Calendar,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Wallpapers,
        PopupKind::Palette,
        PopupKind::Switcher,
        PopupKind::Media,
        PopupKind::Cheatsheet,
    ];
    let monitors = [
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 120.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 144.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 192.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY2".into(),
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
            is_primary: false,
            dpi: 192.0,
        },
    ];
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    for mon in &monitors {
        let scale = mon.scale();
        let edge_pad = (8.0 * scale).round() as i32;
        for &kind in &kinds {
            let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(kind, mon, 0, 32);
            assert!(lw > 0 && lh > 0 && pw > 0 && ph > 0);
            let max_lw = (mon.logical_width() - 24).max(200);
            let max_lh = (mon.logical_height() - (32 + 16)).max(180);
            match kind {
                PopupKind::Calendar => {
                    assert_eq!(lw, 300.min(max_lw));
                    assert_eq!(lh, 316.min(max_lh));
                }
                PopupKind::Control => {
                    assert_eq!(lw, 344.min(max_lw));
                    assert_eq!(lh, 540.min(max_lh));
                }
                PopupKind::System => {
                    assert_eq!(lw, 420.min(max_lw));
                    assert_eq!(lh, 460.min(max_lh));
                }
                _ => {}
            }
            assert!(x >= mon.left + edge_pad, "{:?} x clipped on {mon:?}", kind);
            assert!(
                x <= (mon.right - pw - edge_pad).max(mon.left),
                "{:?} x overflow on {mon:?}",
                kind
            );
            assert!(y >= mon.top + edge_pad, "{:?} y clipped on {mon:?}", kind);
            assert!(
                y <= (mon.bottom - ph - edge_pad).max(mon.top),
                "{:?} y overflow on {mon:?}",
                kind
            );
        }
    }
}

#[test]
fn popup_top_anchored_stays_below_bar_when_fitting() {
    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: -1920,
        top: -200,
        right: 0,
        bottom: 880,
        is_primary: false,
        dpi: 144.0,
    };
    let (x, y, _lw, _lh, _pw, _ph) = UiShell::popup_dims_and_pos(PopupKind::Calendar, &mon, 0, 32);
    let scale = mon.scale();
    let top_gap = ((32 + 6) as f32 * scale).round() as i32;
    assert_eq!(y, mon.top + top_gap);
    assert!(x >= mon.left);
    assert!(x <= mon.right);
}

#[test]
fn bar_render_offscreen_populates_hits_and_scroll_rects_in_en_and_vi() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    for lang in [Lang::En, Lang::Vi] {
        let state = populated_state(lang);
        let mut bw = offscreen_bar(&ctx);
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(!bw.hits.is_empty(), "bar should register hit rects");
        assert!(bw.ws_scroll_rect.is_some(), "workspace scroll rect missing");
        assert!(bw.vol_scroll_rect.is_some(), "volume scroll rect missing");
    }
}

#[test]
fn bar_render_handles_prev_ws_and_notification_dot_and_marquee_edges() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    if let Ok(mut g) = state.wm.write() {
        g.prev_workspace = Some("2".into());
        g.monitors[0].workspaces[1].has_notification = true;
        g.monitors[0].workspaces[0].has_notification = true;
    }
    let mut bw = offscreen_bar(&ctx);

    // Short title should not overflow.
    if let Ok(mut m) = state.media.write() {
        m.artist.clear();
        m.title = "Hi".into();
    }
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(!bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, "Hi");

    // Artist and title combine into the display label.
    if let Ok(mut m) = state.media.write() {
        m.artist = "Artist".into();
    }
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_title, "Artist – Hi");
    if let Ok(mut m) = state.media.write() {
        m.artist.clear();
    }

    // Long title should overflow and keep positive offset.
    let long_a = "Very Long Track Title One That Definitely Overflows The Center Media Width";
    if let Ok(mut m) = state.media.write() {
        m.title = long_a.into();
    }
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert!(bw.media_full_w > 155.0);
    assert_eq!(bw.media_marquee_px, 0.0);

    bw.media_marquee_px = 42.0;
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 42.0);

    // Track change resets marquee offset even when both tracks overflow.
    let long_b = "Another Very Long Track Title Two That Also Overflows The Center Island";
    if let Ok(mut m) = state.media.write() {
        m.title = long_b.into();
    }
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, long_b);

    // Offset past wrap resets to 0.
    bw.media_marquee_px = bw.media_full_w + 40.0;
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 0.0);

    // Clearing media clears overflow state and offset.
    bw.media_marquee_px = 18.0;
    if let Ok(mut m) = state.media.write() {
        m.title.clear();
    }
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(!bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, "");
}

#[test]
fn bar_render_offscreen_at_125_percent_dpi_with_window_counts_and_custom_names() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    let cfg = Config {
        show_workspace_window_count: true,
        ..Config::default()
    };
    state.update_config(cfg);
    if let Ok(mut g) = state.wm.write() {
        let ws = &mut g.monitors[0].workspaces[1];
        ws.display_name = Some("Dev".into());
        ws.has_notification = true;
    }
    let mut bw = offscreen_bar_at_dpi(&ctx, 120.0);
    crate::ui::bar::render(&ctx, &state, &mut bw);
    assert!(
        !bw.hits.is_empty(),
        "125% DPI bar should register hit rects"
    );
}

#[test]
fn render_bar_across_all_theme_presets() {
    use crate::core::theme::{self, ThemePalette};
    use crate::surface::ScreenRegion;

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
        built.sharp_width,
        built.sharp_height,
        built.sharp_bgra,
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
fn render_bar_dock_hover_across_three_islands_and_themes() {
    use windows::Foundation::Numerics::Matrix3x2;

    use crate::core::theme;

    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    let pad_top = crate::ui::bar::bleed_top(6);
    let surf_h = 32 + pad_top + crate::ui::bar::BAR_BLEED_BOTTOM;

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        let mut bw = offscreen_bar(&ctx);
        bw.surface
            .resize(1920, surf_h, 96.0)
            .expect("resize bar surface with bleed");
        bw.bleed_top = pad_top as f32;

        // Baseline render populates island_rects & hits
        crate::ui::bar::render(&ctx, &state, &mut bw);
        let baseline_hits: Vec<(f32, f32, f32, f32)> = bw
            .hits
            .iter()
            .map(|h| (h.rect.left, h.rect.top, h.rect.right, h.rect.bottom))
            .collect();
        assert!(!baseline_hits.is_empty());
        assert!(bw.island_rects[0].right < bw.island_rects[1].left);
        assert!(bw.island_rects[1].right < bw.island_rects[2].left);

        // Hover across each of the 3 islands and verify transform resets & hit rects stay stable
        for isl_idx in 0..3 {
            let r = bw.island_rects[isl_idx];
            let cx = (r.left + r.right) * 0.5;
            let cy = (r.top + r.bottom) * 0.5;
            bw.hover_pt = Some((cx, cy));
            bw.dock_hover.set_target(isl_idx, cx);
            for _ in 0..30 {
                bw.dock_hover.step(0.016);
            }
            crate::ui::bar::render(&ctx, &state, &mut bw);

            let cur_hits: Vec<(f32, f32, f32, f32)> = bw
                .hits
                .iter()
                .map(|h| (h.rect.left, h.rect.top, h.rect.right, h.rect.bottom))
                .collect();
            assert_eq!(
                cur_hits, baseline_hits,
                "dock lift must not shift hit rects ({preset}, island {isl_idx})"
            );
            assert_eq!(
                bw.surface.get_transform(),
                Matrix3x2::identity(),
                "render must restore identity transform"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn liquid_glass_preset_and_backdrop_math() {
    use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

    use crate::core::theme::{ThemePalette, ThemePreset};
    use crate::surface::{compute_backdrop_transform, ScreenRegion};

    assert_eq!(ThemePreset::parse("liquid-glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("liquid_glass"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::parse("LIQUIDGLASS"), ThemePreset::LiquidGlass);
    assert_eq!(ThemePreset::LiquidGlass.as_str(), "liquid-glass");
    assert!(ThemePalette::liquid_glass().liquid_glass);
    assert!(!ThemePalette::frost().liquid_glass);

    // Negative secondary monitor coordinates (-1920..0) must normalize into [0, 1].
    let reg = ScreenRegion::from_phys_rect(-1900, 8, -1400, 40, -1920, 0, 0, 1080)
        .expect("negative monitor coords should produce valid region");
    assert!(reg.u0 > 0.0 && reg.u1 < 1.0 && reg.u0 < reg.u1);
    assert!(reg.v0 > 0.0 && reg.v1 < 1.0 && reg.v0 < reg.v1);

    let dst = D2D_RECT_F {
        left: 20.0,
        top: 0.0,
        right: 520.0,
        bottom: 32.0,
    };
    let xf =
        compute_backdrop_transform(320.0, 180.0, reg, dst, 1.04).expect("transform should succeed");
    assert!(xf.M11.is_finite() && xf.M11 > 0.0);
    assert!(xf.M22.is_finite() && xf.M22 > 0.0);
    assert!(compute_backdrop_transform(0.0, 180.0, reg, dst, 1.04).is_none());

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

    // Adaptive scrim darkens and softens sheen on bright wallpapers vs dark wallpapers.
    let (dark_top, dark_bot, dark_sheen) =
        crate::surface::adaptive_glass_scrim(crate::surface::GlassKind::Bar, 0.10);
    let (bright_top, bright_bot, bright_sheen) =
        crate::surface::adaptive_glass_scrim(crate::surface::GlassKind::Bar, 0.90);
    assert!(bright_top > dark_top + 0.15 && bright_bot > dark_bot + 0.15);
    assert!(bright_sheen < dark_sheen - 0.20);

    // Backdrop builder downscales large images, emits premultiplied BGRA, and measures luminance.
    let dark_img = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        640,
        360,
        image::Rgba([20, 40, 80, 255]),
    ));
    let built_dark = crate::services::wallpapers::build_blurred_backdrop_from_image(&dark_img)
        .expect("dark backdrop builder should succeed");
    assert_eq!((built_dark.width, built_dark.height), (320, 180));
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

    // Liquid Glass focus border uses specular rim palette when auto_sync_theme is enabled.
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
    use std::time::{Duration, Instant};

    use crate::surface::{FlowEntrance, LiquidDroplet, SmoothPointer};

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
    let mut pulse = crate::surface::PressPulse::default();
    let btn = windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F {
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
fn control_popup_mixer_renders_sessions_offscreen() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    if let Ok(mut audio) = state.audio.write() {
        audio.sessions = vec![
            AppAudioSession {
                id: "app-spotify".into(),
                pid: 1001,
                name: "Spotify".into(),
                volume: 70,
                is_muted: false,
            },
            AppAudioSession {
                id: "app-chrome".into(),
                pid: 1002,
                name: "Chrome".into(),
                volume: 25,
                is_muted: true,
            },
        ];
    }
    let mut popup = PopupState {
        surface: LayeredSurface::new(&ctx, 344, 540, 96.0).ok(),
        control_tab: ControlTab::Mixer,
        ..Default::default()
    };
    crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

    for id in ["app-spotify", "app-chrome"] {
        assert!(popup.hits.iter().any(|h| matches!(
            &h.action,
            HitAction::Slider(SliderKind::AppSession(sid), _) if sid == id
        )));
        assert!(popup.hits.iter().any(|h| matches!(
            &h.action,
            HitAction::ToggleAppSessionMute(sid) if sid == id
        )));
    }
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::SetControlTab(ControlTab::Controls))));
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::SetControlTab(ControlTab::Mixer))));
}

#[test]
fn apple_liquid_glass_renders_all_variants_tones_and_bento_offscreen() {
    use crate::core::theme::{self, GlassAppearance, GlassVariant};
    use crate::surface::{CapturedBackdrop, ScreenRegion};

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
        built.sharp_width,
        built.sharp_height,
        built.sharp_bgra,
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

    // Control Center dimensions: 356x564 for Apple Liquid Glass vs 344x540 for Frost Glass.
    theme::apply_preset("liquid-glass");
    let (_, _, lw_apple, lh_apple, _, _) =
        UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 32);
    assert_eq!((lw_apple, lh_apple), (356, 564));

    theme::apply_preset("frost-glass");
    let (_, _, lw_legacy, lh_legacy, _, _) =
        UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 32);
    assert_eq!((lw_legacy, lh_legacy), (344, 540));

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

    // Legacy frost-glass smoke render
    theme::apply_preset("frost-glass");
    let mut legacy_cc = PopupState {
        surface: LayeredSurface::new(&ctx, 344, 540, 96.0).ok(),
        ..Default::default()
    };
    crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut legacy_cc, 0, 0);
    assert!(!legacy_cc.hits.is_empty());

    // Restore global state
    theme::set_glass_variant(GlassVariant::Regular);
    theme::set_glass_appearance(GlassAppearance::Auto);
    theme::apply_preset("frost");
}
