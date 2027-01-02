use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::{offscreen_bar, offscreen_bar_at_dpi, populated_state, THEME_TEST_LOCK};
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::theme::{self, GlassAppearance, ThemePalette};
use crate::surface::D2DContext;
use crate::ui::{bar, HitAction};

#[test]
fn bar_render_offscreen_populates_hits_and_scroll_rects_in_en_and_vi() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    for lang in [Lang::En, Lang::Vi] {
        let state = populated_state(lang);
        let mut bw = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw);
        assert!(!bw.hits.is_empty(), "bar should register hit rects");
        assert!(bw.ws_scroll_rect.is_some(), "workspace scroll rect missing");
        assert!(bw.win_scroll_rect.is_some(), "window scroll rect missing");
        assert!(bw.vol_scroll_rect.is_some(), "volume scroll rect missing");
    }
}

#[test]
fn bar_render_app_icons_fit_dynamically_cache_prune_and_state_tooltips() {
    use crate::core::state::WmWindow;
    use crate::ui::PopupKind;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");

    for (lang, min_tag) in [(Lang::En, "(Minimized)"), (Lang::Vi, "(Đang thu nhỏ)")] {
        let state = populated_state(lang);
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[1].windows = (1..=6)
                .map(|i| WmWindow {
                    id: format!("w{i}"),
                    handle: 1000 + i,
                    pid: 0,
                    title: format!("App {i}"),
                    process_name: if i % 2 == 0 {
                        "code.exe".into()
                    } else {
                        "msedge.exe".into()
                    },
                    has_focus: i == 1,
                    is_minimized: i == 3,
                    has_notification: i == 2 || i == 3,
                })
                .collect();
        }
        let mut bw = offscreen_bar(&ctx);
        for preset in ["liquid-glass", "frost"] {
            theme::apply_preset(preset);
            bar::render(&ctx, &state, &mut bw);
            let win_hits: Vec<_> = bw
                .hits
                .iter()
                .filter(|h| matches!(h.action, HitAction::ToggleBarWindow(_)))
                .collect();
            assert_eq!(win_hits.len(), 6, "all 6 app icons should fit dynamically");
            assert!(bw.win_scroll_rect.is_some());
            assert_eq!(bw.app_icon_bmps.len(), 6);
            let min_tip = win_hits[2].tooltip.as_deref().unwrap_or("");
            assert!(
                min_tip.contains(min_tag),
                "minimized icon tooltip should include {min_tag}, got {min_tip}"
            );
            assert!(
                !win_hits[0]
                    .tooltip
                    .as_deref()
                    .unwrap_or("")
                    .contains(min_tag),
                "active icon tooltip must not have minimized tag"
            );
        }

        // Closing windows prunes stale cached icon bitmaps immediately.
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[1].windows.truncate(2);
        }
        bar::render(&ctx, &state, &mut bw);
        assert_eq!(bw.app_icon_bmps.len(), 2);

        // Many windows overflow cleanly into the +N badge without overlapping center island.
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[1].windows = (1..=30)
                .map(|i| WmWindow {
                    id: format!("o{i}"),
                    handle: 2000 + i,
                    pid: 0,
                    title: format!("Overflow {i}"),
                    process_name: "notepad.exe".into(),
                    has_focus: i == 1,
                    is_minimized: false,
                    has_notification: false,
                })
                .collect();
        }
        bar::render(&ctx, &state, &mut bw);
        assert!(bw.island_rects[0].right < bw.island_rects[1].left);
        assert!(bw
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::System))));
    }
    theme::apply_preset("frost");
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
    bar::render(&ctx, &state, &mut bw);
    assert!(!bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, "Hi");

    // Artist and title combine into the display label.
    if let Ok(mut m) = state.media.write() {
        m.artist = "Artist".into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_title, "Artist – Hi");
    if let Ok(mut m) = state.media.write() {
        m.artist.clear();
    }

    // Long title should overflow and keep positive offset.
    let long_a = "Very Long Track Title One That Definitely Overflows The Center Media Width";
    if let Ok(mut m) = state.media.write() {
        m.title = long_a.into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert!(bw.media_full_w > 155.0);
    assert_eq!(bw.media_marquee_px, 0.0);

    bw.media_marquee_px = 42.0;
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 42.0);

    // Track change resets marquee offset even when both tracks overflow.
    let long_b = "Another Very Long Track Title Two That Also Overflows The Center Island";
    if let Ok(mut m) = state.media.write() {
        m.title = long_b.into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, long_b);

    // Offset past wrap resets to 0.
    bw.media_marquee_px = bw.media_full_w + 40.0;
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 0.0);

    // Clearing media clears overflow state and offset.
    bw.media_marquee_px = 18.0;
    if let Ok(mut m) = state.media.write() {
        m.title.clear();
    }
    bar::render(&ctx, &state, &mut bw);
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
    bar::render(&ctx, &state, &mut bw);
    assert!(
        !bw.hits.is_empty(),
        "125% DPI bar should register hit rects"
    );
}

#[test]
fn render_bar_dock_hover_across_three_islands_and_themes() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    let pad_top = bar::bleed_top(6);
    let surf_h = 32 + pad_top + bar::BAR_BLEED_BOTTOM;

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        let mut bw = offscreen_bar(&ctx);
        bw.surface
            .resize(1920, surf_h, 96.0)
            .expect("resize bar surface with bleed");
        bw.bleed_top = pad_top as f32;

        // Baseline render populates island_rects & hits
        bar::render(&ctx, &state, &mut bw);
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
            bar::render(&ctx, &state, &mut bw);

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
fn bar_viz_only_fast_path_runs_in_classic_and_falls_back_on_hover_or_glass() {
    let _g = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    theme::apply_preset("frost");
    let Ok(ctx) = D2DContext::new("Segoe UI") else {
        return;
    };
    let state = populated_state(Lang::En);
    let mut bw = offscreen_bar(&ctx);
    assert!(!bar::render_viz_only(&state, &mut bw));
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.viz_rect.is_some());
    assert!(bar::render_viz_only(&state, &mut bw));

    bw.hover_pt = Some((100.0, 16.0));
    assert!(!bar::render_viz_only(&state, &mut bw));
    bw.hover_pt = None;

    theme::apply_preset("liquid-glass");
    assert!(!bar::render_viz_only(&state, &mut bw));
    theme::apply_preset("frost");
}

#[test]
fn bar_ws_prev_uses_bottom_bar_instead_of_dashed_border_across_themes() {
    let _g = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(ctx) = D2DContext::new("Segoe UI") else {
        return;
    };

    // Geometry checks: narrow (24px) and wide (80px) workspace buttons clamp cleanly to 10..=18px.
    let narrow = bar::ws_prev_indicator_rect(D2D_RECT_F {
        left: 10.0,
        top: 5.0,
        right: 34.0,
        bottom: 27.0,
    });
    assert!((narrow.right - narrow.left - 10.0).abs() <= 2.0);
    assert_eq!(narrow.top, 24.0);
    assert_eq!(narrow.bottom, 26.0);

    let wide = bar::ws_prev_indicator_rect(D2D_RECT_F {
        left: 10.0,
        top: 5.0,
        right: 90.0,
        bottom: 27.0,
    });
    assert_eq!(wide.right - wide.left, 18.0);

    let scenarios: &[(&str, Option<GlassAppearance>)] = &[
        ("liquid-glass", Some(GlassAppearance::Dark)),
        ("liquid-glass", Some(GlassAppearance::Light)),
        ("frost", None),
    ];

    for &(preset, app) in scenarios {
        theme::apply_preset(preset);
        if let Some(a) = app {
            theme::set_glass_appearance(a);
            let tone = match a {
                GlassAppearance::Light => ThemePalette::apple_liquid_light(),
                _ => ThemePalette::apple_liquid_dark(),
            };
            theme::set_active(tone);
        }

        let state = populated_state(Lang::En);
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[0].has_focus = false;
            g.monitors[0].workspaces[0].is_displayed = false;
            g.monitors[0].workspaces[0].has_notification = false;
            g.prev_workspace = None;
        }
        let mut bw_none = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw_none);
        let ws1_rect = bw_none
            .hits
            .iter()
            .find(|h| matches!(&h.action, HitAction::FocusWorkspace(n) if n == "1"))
            .expect("workspace 1 hit rect")
            .rect;

        if let Ok(mut g) = state.wm.write() {
            g.prev_workspace = Some("1".into());
        }
        let mut bw_prev = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw_prev);

        let ind = bar::ws_prev_indicator_rect(ws1_rect);
        let cx = ((ind.left + ind.right) * 0.5).round() as i32;
        let cy = ((ind.top + ind.bottom) * 0.5).round() as i32;
        let px_none = bw_none.surface.pixel_bgra(cx, cy);
        let px_prev = bw_prev.surface.pixel_bgra(cx, cy);
        let bottom_diff: i32 = (0..4)
            .map(|i| (px_prev[i] as i32 - px_none[i] as i32).abs())
            .sum();
        assert!(
            bottom_diff > 20,
            "{preset}/{app:?}: bottom prev-ws indicator must visibly render at ({cx},{cy}), none={px_none:?} prev={px_prev:?}"
        );

        // Top border edge must NOT have the old dashed outline.
        let top_y = ws1_rect.top.round() as i32;
        let top_diff: i32 = (cx - 4..=cx + 4)
            .map(|x| {
                let a = bw_none.surface.pixel_bgra(x, top_y);
                let b = bw_prev.surface.pixel_bgra(x, top_y);
                (0..4)
                    .map(|i| (b[i] as i32 - a[i] as i32).abs())
                    .sum::<i32>()
            })
            .sum();
        assert_eq!(
            top_diff, 0,
            "{preset}/{app:?}: top border edge should stay free of dashed outline"
        );
    }

    theme::set_glass_appearance(GlassAppearance::Auto);
    theme::apply_preset("frost");
}

#[test]
fn bar_modules_hide_sections_and_empty_islands_cleanly() {
    use crate::core::config::BarModulesConfig;
    use crate::ui::PopupKind;

    let _g = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let Ok(ctx) = D2DContext::new("Segoe UI") else {
        return;
    };

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            let mut bw = offscreen_bar(&ctx);

            // Minimal mode: only workspaces + clock; right island completely hidden.
            state.update_config(Config {
                bar_modules: BarModulesConfig {
                    workspaces: true,
                    tiling_dir: false,
                    window_icons: false,
                    clock: true,
                    visualizer: false,
                    media: false,
                    volume: false,
                    network: false,
                    cpu: false,
                    ram: false,
                    gpu: false,
                    battery: false,
                    bluetooth_battery: false,
                    tray: false,
                    quick_actions: false,
                },
                ..Config::default()
            });
            bar::render(&ctx, &state, &mut bw);
            assert!(bw.island_rects[0].right > bw.island_rects[0].left);
            assert!(bw.island_rects[1].right > bw.island_rects[1].left);
            assert_eq!(bw.island_rects[2].right, bw.island_rects[2].left);
            assert!(bw.island_rects[0].right < bw.island_rects[1].left);
            assert!(bw.ws_scroll_rect.is_some());
            assert!(bw.win_scroll_rect.is_none());
            assert!(bw.vol_scroll_rect.is_none());
            assert!(bw.tray_scroll_rect.is_none());
            assert!(bw.viz_rect.is_none());
            assert!(!bar::render_viz_only(&state, &mut bw));
            assert!(bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::FocusWorkspace(_))));
            assert!(bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::Calendar))));
            assert!(!bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ToggleTilingDir)));
            assert!(!bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ToggleBarWindow(_))));
            assert!(!bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaToggle)));
            assert!(!bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::TogglePlaybackMute)));
            assert!(!bw
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::Control))));

            // All modules disabled: all 3 islands empty, no hits, no panics, transparent pixels.
            state.update_config(Config {
                bar_modules: BarModulesConfig {
                    workspaces: false,
                    tiling_dir: false,
                    window_icons: false,
                    clock: false,
                    visualizer: false,
                    media: false,
                    volume: false,
                    network: false,
                    cpu: false,
                    ram: false,
                    gpu: false,
                    battery: false,
                    bluetooth_battery: false,
                    tray: false,
                    quick_actions: false,
                },
                ..Config::default()
            });
            bar::render(&ctx, &state, &mut bw);
            for isl in bw.island_rects {
                assert_eq!(isl.right, isl.left);
            }
            assert!(bw.hits.is_empty());
            assert_eq!(bw.surface.pixel_bgra(960, 16)[3], 0);
        }
    }

    // Center-only / right-only subsets keep correct ordering and no overlap.
    theme::apply_preset("frost");
    let state = populated_state(Lang::En);
    let mut bw = offscreen_bar(&ctx);
    state.update_config(Config {
        bar_modules: BarModulesConfig {
            workspaces: false,
            tiling_dir: false,
            window_icons: true,
            clock: false,
            visualizer: false,
            media: true,
            volume: true,
            network: false,
            cpu: false,
            ram: true,
            gpu: false,
            battery: false,
            bluetooth_battery: false,
            tray: false,
            quick_actions: false,
        },
        ..Config::default()
    });
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.island_rects[0].right > bw.island_rects[0].left);
    assert!(bw.island_rects[1].right > bw.island_rects[1].left);
    assert!(bw.island_rects[2].right > bw.island_rects[2].left);
    assert!(bw.island_rects[0].right < bw.island_rects[1].left);
    assert!(bw.island_rects[1].right < bw.island_rects[2].left);
    assert!(bw.viz_rect.is_none());
    assert!(bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::ToggleBarWindow(_))));
    assert!(bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::MediaToggle)));
    assert!(bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::TogglePlaybackMute)));
    assert!(bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::System))));
    assert!(!bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::Calendar))));
    assert!(!bw
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::OpenPopup(PopupKind::Control))));
}

#[test]
fn bar_render_populates_network_speed_and_battery_remaining_tooltips() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    for (lang, expected_bat, expected_net) in [
        (Lang::En, "1h 30m left", "1.5 KB/s"),
        (Lang::Vi, "Còn 1g 30p", "1.5 KB/s"),
    ] {
        let state = populated_state(lang);
        let mut bw = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw);

        let net_tip = bw
            .hits
            .iter()
            .find(|h| matches!(h.action, HitAction::NetworkInfo))
            .and_then(|h| h.tooltip.as_deref())
            .expect("network tooltip should be registered");
        assert!(
            net_tip.contains(expected_net) && net_tip.contains("512 B/s"),
            "unexpected net tooltip for {lang:?}: {net_tip}"
        );

        let bat_tip = bw
            .hits
            .iter()
            .find(|h| matches!(h.action, HitAction::BatteryInfo))
            .and_then(|h| h.tooltip.as_deref())
            .expect("battery tooltip should be registered");
        assert!(
            bat_tip.contains(expected_bat),
            "unexpected battery tooltip for {lang:?}: {bat_tip}"
        );
    }
}

#[test]
fn bar_minimized_focused_window_keeps_notification_dot() {
    use crate::core::state::WmWindow;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    theme::apply_preset("frost");

    let render_with_notif = |has_notification: bool| -> Vec<u8> {
        let state = populated_state(Lang::En);
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[1].windows = vec![WmWindow {
                id: "w_min".into(),
                handle: 4242,
                pid: 0,
                title: "Min Focused".into(),
                process_name: "notepad.exe".into(),
                has_focus: true,
                is_minimized: true,
                has_notification,
            }];
        }
        let mut bw = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw);
        let hit = bw
            .hits
            .iter()
            .find(|h| matches!(h.action, HitAction::ToggleBarWindow(4242)))
            .expect("minimized icon hit should exist");
        let nx = (hit.rect.right - 4.0).round() as i32;
        let ny = (hit.rect.top + 4.0 + bw.bleed_top).round() as i32;
        bw.surface.pixel_bgra(nx, ny).to_vec()
    };

    let without_dot = render_with_notif(false);
    let with_dot = render_with_notif(true);
    assert_ne!(
        with_dot, without_dot,
        "minimized window with stale has_focus=true should still render notification dot"
    );
}

#[test]
fn bar_render_app_audio_indicator_en_vi_and_themes() {
    use crate::core::state::{AppAudioSession, WmWindow};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");

    let build_state = |lang: Lang, sessions: Vec<AppAudioSession>| {
        let state = populated_state(lang);
        if let Ok(mut g) = state.wm.write() {
            g.monitors[0].workspaces[1].windows = vec![
                WmWindow {
                    id: "w_play".into(),
                    handle: 5001,
                    pid: 7001,
                    title: "Spotify".into(),
                    process_name: "spotify.exe".into(),
                    has_focus: true,
                    is_minimized: false,
                    has_notification: false,
                },
                WmWindow {
                    id: "w_muted".into(),
                    handle: 5002,
                    pid: 7002,
                    title: "Browser".into(),
                    process_name: "msedge.exe".into(),
                    has_focus: false,
                    is_minimized: false,
                    has_notification: false,
                },
                WmWindow {
                    id: "w_min_combo".into(),
                    handle: 5003,
                    pid: 7003,
                    title: "Discord".into(),
                    process_name: "discord.exe".into(),
                    has_focus: false,
                    is_minimized: true,
                    has_notification: true,
                },
            ];
        }
        if let Ok(mut a) = state.audio.write() {
            a.sessions = sessions;
        }
        state
    };

    let sample_patch = |bw: &crate::ui::BarWindow, r: D2D_RECT_F| -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        let x0 = r.left.round() as i32;
        let x1 = r.right.round() as i32;
        let y0 = (r.top + bw.bleed_top).round() as i32;
        let y1 = (r.bottom + bw.bleed_top).round() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                out.push(bw.surface.pixel_bgra(x, y));
            }
        }
        out
    };

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for (lang, audio_tag, min_tag) in [
            (Lang::En, "Playing audio", "(Minimized)"),
            (Lang::Vi, "Đang phát âm thanh", "(Đang thu nhỏ)"),
        ] {
            let silent_state = build_state(lang, Vec::new());
            let mut bw_silent = offscreen_bar(&ctx);
            bar::render(&ctx, &silent_state, &mut bw_silent);

            let active_sessions = vec![
                AppAudioSession {
                    id: "s1".into(),
                    pid: 7001,
                    name: "Spotify".into(),
                    volume: 80,
                    is_muted: false,
                    is_active: true,
                },
                AppAudioSession {
                    id: "s2".into(),
                    pid: 7002,
                    name: "msedge".into(),
                    volume: 80,
                    is_muted: true,
                    is_active: true,
                },
                AppAudioSession {
                    id: "s3".into(),
                    pid: 7003,
                    name: "Discord".into(),
                    volume: 60,
                    is_muted: false,
                    is_active: true,
                },
            ];
            let active_state = build_state(lang, active_sessions);
            let mut bw_active = offscreen_bar(&ctx);
            bar::render(&ctx, &active_state, &mut bw_active);

            fn hit_for(bw: &crate::ui::BarWindow, hwnd: isize) -> &crate::ui::HitRect {
                bw.hits
                    .iter()
                    .find(|h| matches!(h.action, HitAction::ToggleBarWindow(h_id) if h_id == hwnd))
                    .expect("bar window hit rect")
            }

            // Active unmuted window: badge visibly renders and tooltip includes audio tag.
            let play_hit_silent = hit_for(&bw_silent, 5001);
            let play_hit_active = hit_for(&bw_active, 5001);
            let play_badge = bar::app_audio_badge_rect(play_hit_active.rect);
            assert_ne!(
                sample_patch(&bw_silent, play_badge),
                sample_patch(&bw_active, play_badge),
                "{preset}/{lang:?}: active audio app must draw badge pixels"
            );
            assert!(play_hit_active
                .tooltip
                .as_deref()
                .unwrap_or("")
                .contains(audio_tag));
            assert!(!play_hit_silent
                .tooltip
                .as_deref()
                .unwrap_or("")
                .contains(audio_tag));

            // Muted session: no badge pixels drawn and no audio tooltip tag.
            let muted_hit_silent = hit_for(&bw_silent, 5002);
            let muted_hit_active = hit_for(&bw_active, 5002);
            let muted_badge = bar::app_audio_badge_rect(muted_hit_active.rect);
            assert_eq!(
                sample_patch(&bw_silent, muted_badge),
                sample_patch(&bw_active, muted_badge),
                "{preset}/{lang:?}: muted audio app must not draw badge"
            );
            assert!(!muted_hit_active
                .tooltip
                .as_deref()
                .unwrap_or("")
                .contains(audio_tag));
            assert_eq!(muted_hit_silent.tooltip, muted_hit_active.tooltip);

            // Minimized + notification + active audio: both badge and tooltip tags present.
            let combo_hit = hit_for(&bw_active, 5003);
            let combo_badge = bar::app_audio_badge_rect(combo_hit.rect);
            assert_ne!(
                sample_patch(&bw_silent, combo_badge),
                sample_patch(&bw_active, combo_badge),
                "{preset}/{lang:?}: minimized + notif + audio app must still draw audio badge"
            );
            let combo_tip = combo_hit.tooltip.as_deref().unwrap_or("");
            assert!(
                combo_tip.contains(min_tag) && combo_tip.contains(audio_tag),
                "unexpected combo tooltip ({lang:?}): {combo_tip}"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn bar_autohide_hysteresis_signed_coords_and_popup_override() {
    // Primary monitor at y = 0: reveal band 4px (0..=4), keep visible down to 48px.
    assert!(bar::should_show_autohide_bar(0, 0, 4, 48, false, false));
    assert!(bar::should_show_autohide_bar(4, 0, 4, 48, false, false));
    assert!(!bar::should_show_autohide_bar(5, 0, 4, 48, false, false));
    assert!(!bar::should_show_autohide_bar(-1, 0, 4, 48, false, false));

    // Hysteresis: while shown, stays visible across the bar band and hides past bar_bottom_px.
    assert!(bar::should_show_autohide_bar(24, 0, 4, 48, true, false));
    assert!(bar::should_show_autohide_bar(48, 0, 4, 48, true, false));
    assert!(!bar::should_show_autohide_bar(49, 0, 4, 48, true, false));
    assert!(!bar::should_show_autohide_bar(-1, 0, 4, 48, true, false));

    // Signed negative coordinates (monitor stacked above primary: top = -1080).
    assert!(bar::should_show_autohide_bar(
        -1080, -1080, 4, -1032, false, false
    ));
    assert!(bar::should_show_autohide_bar(
        -1076, -1080, 4, -1032, false, false
    ));
    assert!(!bar::should_show_autohide_bar(
        -1075, -1080, 4, -1032, false, false
    ));
    assert!(bar::should_show_autohide_bar(
        -1050, -1080, 4, -1032, true, false
    ));
    assert!(!bar::should_show_autohide_bar(
        -1031, -1080, 4, -1032, true, false
    ));
    assert!(!bar::should_show_autohide_bar(
        -1081, -1080, 4, -1032, true, false
    ));

    // Open popup on the monitor always forces the bar visible regardless of cursor_y.
    assert!(bar::should_show_autohide_bar(900, 0, 4, 48, false, true));
    assert!(bar::should_show_autohide_bar(
        500, -1080, 4, -1032, false, true
    ));
}

#[test]
fn bar_autohide_monitor_isolation_and_multidpi_present_params() {
    use crate::ui::MonitorInfo;

    let left_mon = MonitorInfo {
        device_name: r"\\.\DISPLAY2".into(),
        left: -1920,
        top: -200,
        right: 0,
        bottom: 880,
        is_primary: false,
        dpi: 144.0, // 150% DPI -> reveal_band = 6px, bar_h(32)+off(6)+margin(10) = 48*1.5 = 72px
    };
    let right_mon = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
        is_primary: true,
        dpi: 96.0,
    };

    // Cursor at top edge of left monitor reveals ONLY left_mon, not right_mon.
    let c_left = Some((-800, -194)); // 6px below -200 (within 150% DPI 6px reveal band)
    assert!(bar::should_show_autohide_bar_for_monitor(
        c_left, &left_mon, 32, 6, false, false
    ));
    assert!(!bar::should_show_autohide_bar_for_monitor(
        c_left, &right_mon, 32, 6, false, false
    ));
    // 7px below -200 is outside reveal band when hidden, but stays shown when already visible.
    assert!(!bar::should_show_autohide_bar_for_monitor(
        Some((-800, -193)),
        &left_mon,
        32,
        6,
        false,
        false
    ));
    assert!(bar::should_show_autohide_bar_for_monitor(
        Some((-800, -130)),
        &left_mon,
        32,
        6,
        true,
        false
    ));
    assert!(!bar::should_show_autohide_bar_for_monitor(
        Some((-800, -120)),
        &left_mon,
        32,
        6,
        true,
        false
    ));

    // Unknown cursor hides unless popup is open on that monitor.
    assert!(!bar::should_show_autohide_bar_for_monitor(
        None, &right_mon, 32, 6, true, false
    ));
    assert!(bar::should_show_autohide_bar_for_monitor(
        None, &right_mon, 32, 6, false, true
    ));

    // Present transform params: 0.0 fully hidden above top, 1.0 settled at (0, 255), monotonic easing.
    let (dy0, a0) = bar::autohide_present_params(32, 6, 1.0, 0.0);
    let (dy_mid, a_mid) = bar::autohide_present_params(32, 6, 1.0, 0.5);
    let (dy1, a1) = bar::autohide_present_params(32, 6, 1.0, 1.0);
    assert_eq!((dy0, a0), (-38, 0));
    assert_eq!((dy1, a1), (0, 255));
    assert!(dy0 < dy_mid && dy_mid < dy1);
    assert!(a0 < a_mid && a_mid < a1);

    // 150% DPI scales slide distance proportionally and clamps out-of-range progress.
    assert_eq!(bar::autohide_present_params(32, 6, 1.5, -0.5), (-57, 0));
    assert_eq!(bar::autohide_present_params(32, 6, 1.5, 1.5), (0, 255));
}

#[test]
fn bar_drag_threshold_distinguishes_click_from_drag() {
    assert!(!bar::exceeded_drag_threshold((100.0, 16.0), (100.0, 16.0)));
    assert!(!bar::exceeded_drag_threshold((100.0, 16.0), (105.9, 16.0)));
    assert!(!bar::exceeded_drag_threshold((100.0, 16.0), (104.0, 20.0)));
    assert!(bar::exceeded_drag_threshold((100.0, 16.0), (106.0, 16.0)));
    assert!(bar::exceeded_drag_threshold((100.0, 16.0), (94.0, 16.0)));
    assert!(bar::exceeded_drag_threshold((100.0, 16.0), (104.3, 20.3)));
}

#[test]
fn bar_drag_drop_target_resolution_guards_desk_self_and_current_ws() {
    use crate::ui::{BarDropTarget, HitRect};

    let rect = |l: f32, r: f32| D2D_RECT_F {
        left: l,
        top: 5.0,
        right: r,
        bottom: 27.0,
    };
    let hits = vec![
        HitRect {
            rect: rect(10.0, 34.0),
            action: HitAction::FocusWorkspace("0".into()),
            tooltip: None,
        },
        HitRect {
            rect: rect(38.0, 62.0),
            action: HitAction::FocusWorkspace("0-2".into()),
            tooltip: None,
        },
        HitRect {
            rect: rect(66.0, 90.0),
            action: HitAction::FocusWorkspace("1".into()),
            tooltip: None,
        },
        HitRect {
            rect: rect(94.0, 118.0),
            action: HitAction::FocusWorkspace("2".into()),
            tooltip: None,
        },
        HitRect {
            rect: rect(126.0, 150.0),
            action: HitAction::ToggleTilingDir,
            tooltip: None,
        },
        HitRect {
            rect: rect(160.0, 186.0),
            action: HitAction::ToggleBarWindow(2001),
            tooltip: None,
        },
        HitRect {
            rect: rect(190.0, 216.0),
            action: HitAction::ToggleBarWindow(2002),
            tooltip: None,
        },
    ];

    // Desk workspaces ("0", "0-2") and currently displayed workspace ("2") are rejected.
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 20.0, 16.0, 2001, Some("2")),
        None
    );
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 50.0, 16.0, 2001, Some("2")),
        None
    );
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 106.0, 16.0, 2001, Some("2")),
        None
    );

    // Other valid workspace resolves cleanly.
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 78.0, 16.0, 2001, Some("2")),
        Some(BarDropTarget::Workspace("1".into()))
    );

    // Non-drop button and empty space return None.
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 138.0, 16.0, 2001, Some("2")),
        None
    );
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 400.0, 16.0, 2001, Some("2")),
        None
    );

    // Self icon is rejected; another app icon resolves as reorder target.
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 173.0, 16.0, 2001, Some("2")),
        None
    );
    assert_eq!(
        bar::resolve_bar_drop_target(&hits, 203.0, 16.0, 2001, Some("2")),
        Some(BarDropTarget::Window(2002))
    );
}

#[test]
fn bar_render_app_drag_highlights_source_and_drop_targets_across_themes() {
    use crate::core::state::WmWindow;
    use crate::ui::{BarDragState, BarDropTarget};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");

    let sample_patch = |bw: &crate::ui::BarWindow, r: D2D_RECT_F| -> Vec<[u8; 4]> {
        let mut out = Vec::new();
        let x0 = r.left.round() as i32;
        let x1 = r.right.round() as i32;
        let y0 = (r.top + bw.bleed_top).round() as i32;
        let y1 = (r.bottom + bw.bleed_top).round() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                out.push(bw.surface.pixel_bgra(x, y));
            }
        }
        out
    };

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            if let Ok(mut g) = state.wm.write() {
                g.monitors[0].workspaces[1].windows = vec![
                    WmWindow {
                        id: "w1".into(),
                        handle: 3001,
                        pid: 0,
                        title: "Code".into(),
                        process_name: "code.exe".into(),
                        has_focus: true,
                        is_minimized: false,
                        has_notification: false,
                    },
                    WmWindow {
                        id: "w2".into(),
                        handle: 3002,
                        pid: 0,
                        title: "Browser".into(),
                        process_name: "msedge.exe".into(),
                        has_focus: false,
                        is_minimized: false,
                        has_notification: false,
                    },
                ];
            }

            let mut bw_idle = offscreen_bar(&ctx);
            bar::render(&ctx, &state, &mut bw_idle);
            let ws1_rect = bw_idle
                .hits
                .iter()
                .find(|h| matches!(&h.action, HitAction::FocusWorkspace(n) if n == "1"))
                .expect("ws 1 hit")
                .rect;
            let win1_rect = bw_idle
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::ToggleBarWindow(3001)))
                .expect("win 1 hit")
                .rect;
            let win2_rect = bw_idle
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::ToggleBarWindow(3002)))
                .expect("win 2 hit")
                .rect;

            // Pending drag (active: false) must render identically to idle.
            let mut bw_pending = offscreen_bar(&ctx);
            bw_pending.drag = Some(BarDragState {
                source_hwnd: 3001,
                source_pin_idx: None,
                start_pt: (win1_rect.left + 4.0, 16.0),
                current_pt: (win1_rect.left + 6.0, 16.0),
                active: false,
                target: Some(BarDropTarget::Workspace("1".into())),
            });
            bar::render(&ctx, &state, &mut bw_pending);
            assert_eq!(
                sample_patch(&bw_idle, ws1_rect),
                sample_patch(&bw_pending, ws1_rect),
                "{preset}/{lang:?}: inactive drag must not highlight drop target"
            );

            // Active drag targeting workspace "1": highlights workspace 1 & source icon, disables viz-only fast path.
            let mut bw_drag_ws = offscreen_bar(&ctx);
            bw_drag_ws.drag = Some(BarDragState {
                source_hwnd: 3001,
                source_pin_idx: None,
                start_pt: (win1_rect.left + 4.0, 16.0),
                current_pt: (ws1_rect.left + 4.0, 16.0),
                active: true,
                target: Some(BarDropTarget::Workspace("1".into())),
            });
            bar::render(&ctx, &state, &mut bw_drag_ws);
            assert!(!bar::render_viz_only(&state, &mut bw_drag_ws));
            assert_ne!(
                sample_patch(&bw_idle, ws1_rect),
                sample_patch(&bw_drag_ws, ws1_rect),
                "{preset}/{lang:?}: workspace drop target must visibly highlight"
            );
            assert_ne!(
                sample_patch(&bw_idle, win1_rect),
                sample_patch(&bw_drag_ws, win1_rect),
                "{preset}/{lang:?}: dragged source icon must visibly change"
            );

            // Active drag targeting another app icon (3002): highlights target icon.
            let mut bw_drag_win = offscreen_bar(&ctx);
            bw_drag_win.drag = Some(BarDragState {
                source_hwnd: 3001,
                source_pin_idx: None,
                start_pt: (win1_rect.left + 4.0, 16.0),
                current_pt: (win2_rect.left + 4.0, 16.0),
                active: true,
                target: Some(BarDropTarget::Window(3002)),
            });
            bar::render(&ctx, &state, &mut bw_drag_win);
            assert_ne!(
                sample_patch(&bw_idle, win2_rect),
                sample_patch(&bw_drag_win, win2_rect),
                "{preset}/{lang:?}: app icon drop target must visibly highlight"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn bottom_bar_geometry_autohide_and_popup_flip() {
    use crate::ui::{MonitorInfo, PopupKind, UiShell};
    use crate::wm::tree::{MonitorRect, Rect, WmTree};

    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY2".into(),
        left: -1920,
        top: -100,
        right: 0,
        bottom: 980,
        is_primary: false,
        dpi: 120.0, // 1.25x
    };
    let top_y = bar::bar_edge_y(&mon, 32, 6, false);
    let bot_y = bar::bar_edge_y(&mon, 32, 6, true);
    assert_eq!(top_y, -100 + 8);
    assert_eq!(bot_y, 980 - 48);
    assert_eq!(bar::bar_window_y(&mon, 32, 6, 6.0, true), bot_y - 8);

    // Autohide bottom reveal / hide hysteresis
    assert!(!bar::should_show_autohide_bar_for_monitor_edge(
        Some((-500, -100)),
        &mon,
        32,
        6,
        false,
        false,
        true
    ));
    assert!(bar::should_show_autohide_bar_for_monitor_edge(
        Some((-500, 978)),
        &mon,
        32,
        6,
        false,
        false,
        true
    ));
    assert!(bar::should_show_autohide_bar_for_monitor_edge(
        Some((-500, 930)),
        &mon,
        32,
        6,
        true,
        false,
        true
    ));
    assert!(!bar::should_show_autohide_bar_for_monitor_edge(
        Some((-500, 800)),
        &mon,
        32,
        6,
        true,
        false,
        true
    ));
    let (dy_top, a0) = bar::autohide_present_params_for_edge(32, 6, 1.0, 0.0, false);
    let (dy_bot, _) = bar::autohide_present_params_for_edge(32, 6, 1.0, 0.0, true);
    assert!(dy_top < 0 && dy_bot > 0 && a0 == 0);
    assert_eq!(
        bar::autohide_present_params_for_edge(32, 6, 1.25, 1.0, true),
        (0, 255)
    );

    // Bar-anchored popups flip cleanly above the bottom bar at 125% DPI and negative coords
    for kind in [
        PopupKind::Calendar,
        PopupKind::Media,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Palette,
    ] {
        let (x, y, _lw, _lh, pw, ph) =
            UiShell::popup_dims_and_pos_for_edge(kind, &mon, 6, 32, true);
        assert!(x >= mon.left && x + pw <= mon.right);
        assert!(
            y >= mon.top && y + ph <= bot_y,
            "{kind:?} overlapped bottom bar"
        );
    }

    // WM usable_area swaps outer_top/outer_bottom when bar_at_bottom = true
    let cfg = crate::core::config::WmConfig {
        outer_top: 46,
        outer_bottom: 8,
        smart_gaps: true,
        bar_at_bottom: true,
        ..Default::default()
    };
    let wm_mon = MonitorRect {
        id: "m1".into(),
        device_name: r"\\.\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        is_primary: true,
        dpi: 96.0,
    };
    let tree = WmTree::new(vec![wm_mon.clone()], &cfg);
    let usable = tree.usable_area(&wm_mon, &cfg);
    assert_eq!(usable.top, 8);
    assert_eq!(usable.bottom, 1080 - 46);
    // Solo workspace with smart_gaps=true & bar_at_bottom=true expands top to mon.top, keeps bottom reserved.
    let mut tree_solo = tree;
    tree_solo.add_window(
        101,
        "Solo".into(),
        "notepad.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 700,
            bottom: 500,
        },
        false,
        None,
    );
    let plan = tree_solo.compute_layout(&cfg);
    let p = plan
        .placements
        .iter()
        .find(|p| p.hwnd == 101)
        .expect("solo placement");
    assert_eq!(p.rect.top, 0);
    assert_eq!(p.rect.bottom, 1080 - 46);
}

#[test]
fn pinned_apps_smart_merge_drop_targets_and_offscreen_render() {
    use crate::core::config::PinnedAppConfig;
    use crate::core::state::WmWindow;
    use crate::ui::{BarDropTarget, HitRect};

    let pins = vec![
        PinnedAppConfig {
            process: "notepad.exe".into(),
            command: "notepad.exe".into(),
            label: "Notepad".into(),
        },
        PinnedAppConfig {
            process: "code.exe".into(),
            command: "code.exe".into(),
            label: "Code".into(),
        },
    ];
    let wins = vec![
        WmWindow {
            id: "w1".into(),
            handle: 10,
            pid: 1,
            title: "Code BG".into(),
            process_name: "Code".into(),
            has_focus: false,
            is_minimized: true,
            has_notification: false,
        },
        WmWindow {
            id: "w2".into(),
            handle: 20,
            pid: 2,
            title: "Code Focus".into(),
            process_name: "code.exe".into(),
            has_focus: true,
            is_minimized: false,
            has_notification: false,
        },
        WmWindow {
            id: "w3".into(),
            handle: 30,
            pid: 3,
            title: "Browser".into(),
            process_name: "msedge.exe".into(),
            has_focus: false,
            is_minimized: false,
            has_notification: false,
        },
    ];
    let merged = bar::merge_bar_app_slots(&pins, &wins);
    assert_eq!(merged.len(), 4);
    assert!(matches!(
        merged[0],
        bar::BarAppSlot::PinnedIdle { pin_idx: 0, .. }
    ));
    assert!(matches!(
        &merged[1],
        bar::BarAppSlot::PinnedRunning { pin_idx: 1, win, .. } if win.handle == 20
    ));
    assert!(matches!(&merged[2], bar::BarAppSlot::Running { win } if win.handle == 10));
    assert!(matches!(&merged[3], bar::BarAppSlot::Running { win } if win.handle == 30));

    let hits = vec![
        HitRect {
            rect: D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: 30.0,
                bottom: 24.0,
            },
            action: HitAction::PinnedBarApp {
                pin_idx: 0,
                hwnd: None,
            },
            tooltip: None,
        },
        HitRect {
            rect: D2D_RECT_F {
                left: 34.0,
                top: 0.0,
                right: 64.0,
                bottom: 24.0,
            },
            action: HitAction::PinnedBarApp {
                pin_idx: 1,
                hwnd: Some(20),
            },
            tooltip: None,
        },
        HitRect {
            rect: D2D_RECT_F {
                left: 68.0,
                top: 0.0,
                right: 100.0,
                bottom: 24.0,
            },
            action: HitAction::FocusWorkspace("2".into()),
            tooltip: None,
        },
    ];
    assert_eq!(
        bar::resolve_bar_drop_target_for_drag(&hits, 40.0, 10.0, 0, Some(0), Some("1")),
        Some(BarDropTarget::PinnedSlot(1))
    );
    assert_eq!(
        bar::resolve_bar_drop_target_for_drag(&hits, 10.0, 10.0, 0, Some(0), Some("1")),
        None
    );
    assert_eq!(
        bar::resolve_bar_drop_target_for_drag(&hits, 80.0, 10.0, 20, Some(1), Some("1")),
        Some(BarDropTarget::Workspace("2".into()))
    );
    assert_eq!(
        bar::resolve_bar_drop_target_for_drag(&hits, 80.0, 10.0, 0, Some(0), Some("1")),
        None
    );

    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    state.set_try_mode(true);
    let mut cfg = state.config_snapshot();
    cfg.bar_position = "bottom".into();
    cfg.pinned_apps = pins;
    cfg.normalize();
    state.update_config(cfg);

    let mut bw = offscreen_bar(&ctx);
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.hits.iter().any(|h| matches!(
        h.action,
        HitAction::PinnedBarApp {
            pin_idx: 0,
            hwnd: None
        }
    )));
    assert!(bw.hits.iter().any(|h| matches!(
        h.action,
        HitAction::PinnedBarApp {
            pin_idx: 1,
            hwnd: Some(_)
        } | HitAction::PinnedBarApp {
            pin_idx: 1,
            hwnd: None
        }
    )));
}

#[test]
fn render_viz_only_works_in_liquid_glass_and_matches_full_render() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    state.set_viz_bars([2, 6, 9, 4, 7, 3, 8, 5]);
    theme::apply_preset("liquid-glass");

    let mut bw_fast = offscreen_bar(&ctx);
    let mut bw_full = offscreen_bar(&ctx);
    bar::render(&ctx, &state, &mut bw_fast);
    let vr = bw_fast.viz_rect.expect("viz_rect should be populated");

    let next_bars = [8, 3, 5, 9, 2, 7, 4, 6];
    state.set_viz_bars(next_bars);
    assert!(
        bar::render_viz_only(&state, &mut bw_fast),
        "render_viz_only should run fast-path under idle liquid-glass"
    );
    bw_fast.ws_droplet.active = true;
    assert!(
        !bar::render_viz_only(&state, &mut bw_fast),
        "render_viz_only must bail out while ws_droplet is animating"
    );
    bw_fast.ws_droplet.active = false;
    bw_fast.tray_anim.active = true;
    assert!(
        !bar::render_viz_only(&state, &mut bw_fast),
        "render_viz_only must bail out while tray_anim is animating"
    );
    bw_fast.tray_anim.active = false;
    bar::render(&ctx, &state, &mut bw_full);

    let pad_y = bw_fast.bleed_top.round() as i32;
    let x0 = vr.left.floor() as i32;
    let x1 = vr.right.ceil() as i32;
    let y0 = (vr.top.floor() as i32) + pad_y;
    let y1 = (vr.bottom.ceil() as i32) + pad_y;
    for y in y0..y1 {
        for x in x0..x1 {
            assert_eq!(
                bw_fast.surface.pixel_bgra(x, y),
                bw_full.surface.pixel_bgra(x, y),
                "viz fast-path pixel mismatch at ({x}, {y})"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn bar_hits_stay_within_islands_and_visualizer_gate_tracks_config() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    theme::apply_preset("frost");

    let mut cfg = crate::core::config::Config {
        visualizer_enabled: false,
        ..Default::default()
    };
    cfg.bar_modules.visualizer = true;
    cfg.custom_pill.enabled = true;
    cfg.custom_pill.label = "NET".into();
    let state = populated_state(Lang::En);
    state.update_config(cfg);
    assert!(!state.viz_wanted());
    if let Ok(mut cp) = state.custom_pill_text.write() {
        *cp = "VeryLongCustomStatusTextThatMustBeClampedOnLaptopScreens".into();
    }
    if let Ok(mut sys) = state.sysinfo.write() {
        sys.net_ssid = "VeryLongCorporateWifiNetworkName2026".into();
        sys.mic_in_use = true;
        sys.cam_in_use = true;
    }

    for width in [1536, 1366, 1280, 960] {
        let mut bw = offscreen_bar(&ctx);
        bw.monitor.right = width;
        bw.surface
            .resize(width, 44, 96.0)
            .expect("resize offscreen bar");
        bw.tray_expanded = true;
        bar::render(&ctx, &state, &mut bw);
        assert!(
            bw.viz_rect.is_none(),
            "visualizer should not render when visualizer_enabled=false"
        );
        let [left_r, center_r, right_r] = bw.island_rects;
        if left_r.right > left_r.left && center_r.right > center_r.left {
            assert!(
                left_r.right <= center_r.left + 0.5,
                "w={width}: left overlaps center"
            );
        }
        if right_r.right > right_r.left && center_r.right > center_r.left {
            assert!(
                right_r.left >= center_r.right - 0.5,
                "w={width}: right overlaps center"
            );
        }
        for hit in &bw.hits {
            assert!(hit.rect.left >= 0.0 && hit.rect.right <= width as f32);
            if hit.rect.right <= left_r.right + 0.5 {
                assert!(hit.rect.right <= left_r.right - 3.5 || left_r.right <= left_r.left);
            } else if hit.rect.left >= right_r.left - 0.5 {
                assert!(hit.rect.left >= right_r.left + 3.5 || right_r.right <= right_r.left);
            }
        }
    }

    let mut cfg_on = state.config_snapshot();
    cfg_on.visualizer_enabled = true;
    state.update_config(cfg_on);
    assert!(state.viz_wanted());
}

#[test]
fn bar_render_viz_only_matches_full_render_at_120_dpi() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    state.set_viz_bars([3, 7, 5, 9, 2, 6, 4, 8]);
    theme::apply_preset("liquid-glass");

    let mut bw_fast = offscreen_bar(&ctx);
    let mut bw_full = offscreen_bar(&ctx);
    bw_fast.monitor.dpi = 120.0;
    bw_full.monitor.dpi = 120.0;
    bw_fast
        .surface
        .resize(1536, 44, 120.0)
        .expect("resize 120dpi fast");
    bw_full
        .surface
        .resize(1536, 44, 120.0)
        .expect("resize 120dpi full");

    bar::render(&ctx, &state, &mut bw_fast);
    let vr = bw_fast.viz_rect.expect("viz_rect populated");
    state.set_viz_bars([9, 2, 6, 4, 8, 1, 7, 5]);
    assert!(bar::render_viz_only(&state, &mut bw_fast));
    bar::render(&ctx, &state, &mut bw_full);

    let scale = bw_fast.monitor.scale();
    let pad_y = (bw_fast.bleed_top * scale).round() as i32;
    let x0 = (vr.left * scale).floor() as i32;
    let x1 = (vr.right * scale).ceil() as i32;
    let y0 = (vr.top * scale).floor() as i32 + pad_y;
    let y1 = (vr.bottom * scale).ceil() as i32 + pad_y;
    for y in y0..y1 {
        for x in x0..x1 {
            assert_eq!(
                bw_fast.surface.pixel_bgra(x, y),
                bw_full.surface.pixel_bgra(x, y),
                "120dpi viz mismatch at ({x}, {y})"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn bar_renders_privacy_mic_and_cam_indicators_when_active() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    theme::apply_preset("frost");

    let state = populated_state(Lang::Vi);
    if let Ok(mut a) = state.audio.write() {
        for d in &mut a.recording {
            d.is_muted = false;
        }
    }
    let mut bw_idle = offscreen_bar(&ctx);
    bar::render(&ctx, &state, &mut bw_idle);
    assert!(!bw_idle.hits.iter().any(|h| matches!(
        h.action,
        HitAction::PrivacyMicInfo | HitAction::PrivacyCamInfo
    )));

    if let Ok(mut s) = state.sysinfo.write() {
        s.mic_in_use = true;
        s.mic_apps = vec!["Discord".into()];
        s.cam_in_use = true;
        s.cam_apps = vec!["OBS".into()];
    }
    let mut bw_active = offscreen_bar(&ctx);
    bar::render(&ctx, &state, &mut bw_active);
    let mic_hit = bw_active
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::PrivacyMicInfo))
        .expect("mic privacy hit");
    let cam_hit = bw_active
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::PrivacyCamInfo))
        .expect("cam privacy hit");
    assert!(mic_hit.tooltip.as_deref().unwrap_or("").contains("Discord"));
    assert!(cam_hit.tooltip.as_deref().unwrap_or("").contains("OBS"));

    // Mic muted indicator stays visible even when no app is actively using the mic.
    let muted_state = populated_state(Lang::En);
    if let Ok(mut a) = muted_state.audio.write() {
        a.default_recording_id = "{mic-1}".into();
        a.recording = vec![crate::core::state::AudioDevice {
            id: "{mic-1}".into(),
            name: "Mic".into(),
            volume: 80,
            is_muted: true,
            is_default: true,
        }];
    }
    let mut bw_muted = offscreen_bar(&ctx);
    bar::render(&ctx, &muted_state, &mut bw_muted);
    let muted_hit = bw_muted
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::PrivacyMicInfo))
        .expect("muted mic hit should remain visible when idle");
    assert!(muted_hit
        .tooltip
        .as_deref()
        .unwrap_or("")
        .contains("Mic muted"));
}
