use std::collections::VecDeque;
use std::sync::Arc;

use super::*;
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::state::{
    AppAudioSession, AppState, AudioDevice, AudioState, MediaState, SysInfoState, WmMonitor,
    WmState, WmWindow, WmWorkspace,
};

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

    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    for preset in ["frost", "catppuccin", "nord", "gruvbox"] {
        theme::apply_preset(preset);
        let mut bw = offscreen_bar(&ctx);
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(
            !bw.hits.is_empty(),
            "{preset} bar should register hit rects"
        );
    }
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
