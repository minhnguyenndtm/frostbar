use frostbar::core::config::Config;
use frostbar::core::state::{
    AppState, AudioDevice, AudioState, WmMonitor, WmState, WmWindow, WmWorkspace,
};
use frostbar::surface::{
    build_font_probe_list, rect_contains, rgba_to_premul_bgra, scale_px, TooltipWindow,
};
use frostbar::ui::bar::vband;
use frostbar::ui::{HitAction, HitRect, MonitorInfo, PopupKind, UiShell};
use windows::core::w;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{GetClassInfoW, WNDCLASSW};

#[test]
fn scale_px_scales_cleanly_across_dpis() {
    assert_eq!(scale_px(32, 96.0), 32);
    assert_eq!(scale_px(32, 120.0), 40);
    assert_eq!(scale_px(32, 144.0), 48);
    assert_eq!(scale_px(32, 192.0), 64);
    assert_eq!(scale_px(0, 120.0), 1);
}

#[test]
fn vband_matches_legacy_at_32_and_centers_across_heights() {
    assert_eq!(vband(32.0, 26.0), (3.0, 29.0));
    assert_eq!(vband(32.0, 24.0), (4.0, 28.0));
    assert_eq!(vband(32.0, 22.0), (5.0, 27.0));
    assert_eq!(vband(32.0, 20.0), (6.0, 26.0));
    assert_eq!(vband(32.0, 16.0), (8.0, 24.0));
    assert_eq!(vband(32.0, 14.0), (9.0, 23.0));

    for h in [24.0, 32.0, 40.0, 48.0] {
        let (t, b) = vband(h, 22.0);
        assert!(t >= 1.0 && b <= h - 1.0 && b > t);
        let center = (t + b) * 0.5;
        assert!((center - h * 0.5).abs() < 0.01);
    }
}

#[test]
fn popup_dims_follow_dynamic_bar_height_and_dpi() {
    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY2".into(),
        left: -1080,
        top: -1080,
        right: 840,
        bottom: 0,
        is_primary: false,
        dpi: 120.0,
    };
    let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 40);
    assert_eq!(lw, 344);
    assert_eq!(lh, 540);
    assert_eq!(pw, 430);
    assert_eq!(ph, 675);
    assert_eq!(y, -1080 + ((6 + 40 + 6) as f32 * 1.25).round() as i32);
    assert_eq!(x, 840 - 430 - 10);
}

#[test]
fn font_probe_list_deduplicates_and_prioritizes_requested() {
    let list = build_font_probe_list("FiraCode NF");
    assert_eq!(list[0], "FiraCode NF");
    assert_eq!(
        list.iter()
            .filter(|f| f.eq_ignore_ascii_case("FiraCode NF"))
            .count(),
        1
    );
    assert!(list.iter().any(|f| f == "JetBrainsMono NF"));
    assert!(list.iter().any(|f| f == "JetBrainsMono Nerd Font"));
}

#[test]
fn tooltip_window_registers_non_null_arrow_cursor() {
    let hinst = unsafe { GetModuleHandleW(None).unwrap().into() };
    let _tip = TooltipWindow::new(hinst).expect("tooltip");
    let mut wc = WNDCLASSW::default();
    unsafe {
        GetClassInfoW(hinst, w!("FrostBarTooltip"), &mut wc).expect("FrostBarTooltip class");
    }
    assert!(!wc.hCursor.is_invalid());
}

#[test]
fn popup_dims_clamps_wallpapers_on_small_and_high_dpi_monitor() {
    let small = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: 0,
        top: 0,
        right: 800,
        bottom: 600,
        is_primary: true,
        dpi: 144.0, // 1.5x -> logical 533x400
    };
    let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(PopupKind::Wallpapers, &small, 6, 32);
    assert!((200..=533 - 24).contains(&lw));
    assert!((200..=400 - 60).contains(&lh));
    assert!(x >= small.left && x + pw <= small.right);
    assert!(y >= small.top && y + ph <= small.bottom);

    for kind in [PopupKind::Calendar, PopupKind::Control, PopupKind::System] {
        let (px, py, _, _, _, _) = UiShell::popup_dims_and_pos(kind, &small, 6, 32);
        assert!(py > small.top);
        assert!(px >= small.left - 100);
    }

    // Ultra-small / high-DPI monitor where popup exceeds physical bounds must not panic on clamp.
    let tiny = MonitorInfo {
        device_name: r"\\.\DISPLAY_TINY".into(),
        left: -200,
        top: -150,
        right: 0,
        bottom: 0,
        is_primary: false,
        dpi: 192.0,
    };
    let edge_pad = (8.0 * tiny.scale()).round() as i32;
    for kind in [
        PopupKind::Calendar,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Wallpapers,
        PopupKind::Palette,
        PopupKind::Switcher,
        PopupKind::Media,
        PopupKind::Cheatsheet,
        PopupKind::Notes,
        PopupKind::Overview,
        PopupKind::Clipboard,
        PopupKind::Settings,
    ] {
        let (px, py, _, _, _, _) = UiShell::popup_dims_and_pos(kind, &tiny, 6, 32);
        assert_eq!(px, tiny.left + edge_pad, "kind={kind:?}");
        assert_eq!(py, tiny.top + edge_pad, "kind={kind:?}");
    }
}

#[test]
fn popup_dims_matrix_holds_across_dpis_portrait_ultrawide_and_negative_monitors() {
    let geoms: [(i32, i32, i32, i32); 3] = [
        (-540, -960, 540, 960),   // portrait 1080x1920
        (0, 0, 3440, 1440),       // ultrawide 3440x1440
        (-3440, -500, -880, 940), // 3-monitor rig, negative origin
    ];
    for dpi in [96.0f32, 120.0, 144.0, 192.0] {
        for &(l, t, r, b) in &geoms {
            let mon = MonitorInfo {
                device_name: r"\\.\DISPLAY3".into(),
                left: l,
                top: t,
                right: r,
                bottom: b,
                is_primary: false,
                dpi,
            };
            let scale = mon.scale();
            let edge_pad = (8.0 * scale).round() as i32;
            let top_gap = ((6 + 32 + 6) as f32 * scale).round() as i32;
            for kind in [
                PopupKind::Calendar,
                PopupKind::Control,
                PopupKind::System,
                PopupKind::Wallpapers,
                PopupKind::Palette,
                PopupKind::Switcher,
                PopupKind::Media,
                PopupKind::Cheatsheet,
                PopupKind::Notes,
                PopupKind::Overview,
                PopupKind::Clipboard,
                PopupKind::Settings,
            ] {
                let (x, y, _lw, _lh, pw, ph) = UiShell::popup_dims_and_pos(kind, &mon, 6, 32);
                assert!(pw > 0 && ph > 0, "dpi {dpi} geom ({l},{t},{r},{b})");
                match kind {
                    PopupKind::Wallpapers => {
                        assert_eq!(
                            x,
                            mon.left + (mon.width() - pw) / 2,
                            "wallpapers centered at dpi {dpi}"
                        );
                        assert_eq!(
                            y,
                            mon.top + (mon.height() - ph) / 2,
                            "wallpapers vcentered at dpi {dpi}"
                        );
                    }
                    PopupKind::Calendar | PopupKind::Media => {
                        assert_eq!(
                            x,
                            mon.left + (mon.width() - pw) / 2,
                            "calendar centered at dpi {dpi}"
                        );
                        assert_eq!(y, mon.top + top_gap, "calendar below bar at dpi {dpi}");
                    }
                    PopupKind::Control | PopupKind::System => {
                        assert_eq!(
                            x,
                            mon.right - pw - edge_pad,
                            "{kind:?} right-anchored at dpi {dpi}"
                        );
                        assert_eq!(y, mon.top + top_gap, "{kind:?} below bar at dpi {dpi}");
                    }
                    PopupKind::Palette => {
                        assert_eq!(
                            x,
                            mon.left + (mon.width() - pw) / 2,
                            "palette centered at dpi {dpi}"
                        );
                        assert!(y >= mon.top + top_gap, "palette below bar at dpi {dpi}");
                        assert!(
                            y + ph <= mon.bottom - edge_pad,
                            "palette above bottom edge at dpi {dpi}"
                        );
                    }
                    PopupKind::Switcher
                    | PopupKind::Cheatsheet
                    | PopupKind::Notes
                    | PopupKind::Overview
                    | PopupKind::Clipboard
                    | PopupKind::Settings => {
                        assert_eq!(
                            x,
                            mon.left + (mon.width() - pw) / 2,
                            "{kind:?} centered at dpi {dpi}"
                        );
                        assert_eq!(
                            y,
                            mon.top + (mon.height() - ph) / 2,
                            "{kind:?} vcentered at dpi {dpi}"
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn hit_test_returns_topmost_overlapping_rect_and_rgba_premul_bgra() {
    let r_back = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: 100.0,
        bottom: 40.0,
    };
    let r_front = D2D_RECT_F {
        left: 20.0,
        top: 10.0,
        right: 60.0,
        bottom: 30.0,
    };
    let hits = vec![
        HitRect {
            rect: r_back,
            action: HitAction::ClosePopup,
            tooltip: None,
        },
        HitRect {
            rect: r_front,
            action: HitAction::TogglePause,
            tooltip: None,
        },
    ];
    assert!(matches!(
        UiShell::hit_test(&hits, 30.0, 20.0).map(|h| &h.action),
        Some(HitAction::TogglePause)
    ));
    assert!(matches!(
        UiShell::hit_test(&hits, 5.0, 20.0).map(|h| &h.action),
        Some(HitAction::ClosePopup)
    ));
    assert!(UiShell::hit_test(&hits, 120.0, 20.0).is_none());
    assert!(rect_contains(r_back, 0.0, 0.0));
    assert!(rect_contains(r_back, 100.0, 40.0));
    assert!(!rect_contains(r_back, 100.1, 40.0));

    let rgba = [
        200, 100, 50, 0, // transparent -> all 0
        200, 100, 50, 128, // half alpha -> premul BGRA
        200, 100, 50, 255, // opaque -> exact BGRA
    ];
    let bgra = rgba_to_premul_bgra(&rgba);
    assert_eq!(&bgra[0..4], &[0, 0, 0, 0]);
    assert_eq!(bgra[7], 128);
    assert!(bgra[4] < bgra[5] && bgra[5] < bgra[6]);
    assert_eq!(&bgra[8..12], &[50, 100, 200, 255]);
}

#[test]
fn glaze_state_monitor_lookup_and_audio_default_fallbacks() {
    let gs = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: r"\\.\DISPLAY2".into(),
            x: -1080,
            y: -1080,
            has_focus: false,
            workspaces: vec![WmWorkspace {
                name: "1".into(),
                display_name: None,
                has_focus: true,
                is_displayed: true,
                has_notification: false,
                windows: vec![WmWindow::default(), WmWindow::default()],
                layout_mode: "bsp".into(),
                monocle_indicator: None,
            }],
        }],
        ..Default::default()
    };
    assert_eq!(gs.find_monitor_idx(r"\\.\display2", 0, 0), Some(0));
    assert_eq!(gs.find_monitor_idx("", -1077, -1083), Some(0));
    assert_eq!(gs.find_monitor_idx("", 500, 500), None);
    assert_eq!(gs.focused_monitor().map(|m| m.id.as_str()), Some("m1"));
    assert_eq!(gs.total_windows(), 2);

    let audio = AudioState {
        playback: vec![AudioDevice {
            id: "sp1".into(),
            name: "Speakers".into(),
            volume: 50,
            is_muted: false,
            is_default: false,
        }],
        recording: vec![AudioDevice {
            id: "mic1".into(),
            name: "Mic".into(),
            volume: 80,
            is_muted: true,
            is_default: false,
        }],
        default_playback_id: "missing".into(),
        default_recording_id: "missing".into(),
        ..Default::default()
    };
    assert_eq!(audio.default_playback().map(|d| d.id.as_str()), Some("sp1"));
    assert_eq!(
        audio.default_recording().map(|d| d.id.as_str()),
        Some("mic1")
    );

    let st = AppState::new(Config::default());
    let bars = [0, 1, 2, 3, 5, 7, 8, 9];
    st.set_viz_bars(bars);
    assert_eq!(st.get_viz_bars(), bars);
}

#[test]
fn popup_dims_clamps_palette_across_dpis_and_negative_monitor() {
    let cases = [
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            is_primary: true,
            dpi: 96.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY2".into(),
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
            is_primary: false,
            dpi: 144.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY3".into(),
            left: -1080,
            top: -1920,
            right: 0,
            bottom: 0,
            is_primary: false,
            dpi: 120.0,
        },
    ];
    for mon in cases {
        let scale = mon.scale();
        let top_gap = ((6 + 32 + 6) as f32 * scale).round() as i32;
        let edge_pad = (8.0 * scale).round() as i32;
        let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(PopupKind::Palette, &mon, 6, 32);
        assert!((200..=560).contains(&lw));
        assert!((200..=400).contains(&lh));
        assert!(x >= mon.left && x + pw <= mon.right);
        assert!(y >= mon.top + top_gap);
        assert!(y + ph <= mon.bottom - edge_pad);
    }
}

#[test]
fn checked_bgra_len_rejects_zero_and_u32_overflow() {
    use frostbar::surface::checked_bgra_len;
    assert_eq!(checked_bgra_len(0, 10), None);
    assert_eq!(checked_bgra_len(10, 0), None);
    assert_eq!(checked_bgra_len(10, 5), Some((40, 200)));
    assert_eq!(checked_bgra_len(u32::MAX, 2), None);
    assert_eq!(checked_bgra_len(0x4000_0001, 1), None);
}
