mod bar;
mod glass;
mod popups;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::{BarWindow, MonitorInfo};
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::state::{
    AppState, AudioDevice, AudioState, MediaState, SysInfoState, WmMonitor, WmState, WmWindow,
    WmWorkspace,
};
use crate::surface::{D2DContext, LayeredSurface};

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
        win_scroll_rect: None,
        vol_scroll_rect: None,
        tray_expanded: false,
        tray_scroll_x: 0.0,
        tray_max_scroll_x: 0.0,
        hover_pt: None,
        tray_bmps: HashMap::new(),
        app_icon_bmps: HashMap::new(),
        app_icon_light: None,
        pinned_icon_bmps: HashMap::new(),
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
        viz_rect: None,
        autohide_shown: true,
        autohide_visible: true,
        autohide_progress: 1.0,
        drag: None,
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
                            pid: 0,
                            title: "Frostbar — Docs".into(),
                            process_name: "firefox".into(),
                            has_focus: true,
                            is_minimized: false,
                            has_notification: false,
                        }],
                        layout_mode: "monocle".into(),
                        monocle_indicator: Some("[1/2]".into()),
                    },
                ],
            }],
            prev_workspace: None,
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
            battery_secs_left: Some(5400),
            net_kind: crate::core::state::NetworkKind::Wifi,
            net_ssid: "FrostNet".into(),
            wifi_signal: 4,
            net_rx_bps: 1536,
            net_tx_bps: 512,
            disks: Vec::new(),
            ..Default::default()
        };
    }

    state.set_viz_bars([1, 4, 8, 9, 6, 3, 7, 2]);
    state
}

#[test]
fn reload_theme_schedule_preserves_slot_on_unrelated_setting() {
    use super::{resolve_reload_theme_schedule, ReloadThemeDecision};
    use crate::core::config::ScheduleSlot;

    let mut fresh = Config {
        theme: "frost".into(),
        glass_appearance: "auto".into(),
        theme_schedule: crate::core::config::ThemeScheduleConfig {
            enabled: true,
            mode: "hours".into(),
            day_theme: "liquid-glass".into(),
            day_appearance: "light".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let old_sched = fresh.theme_schedule.clone();
    let last_disk = ("frost".to_string(), "auto".to_string());

    // Unrelated reload (e.g. toggling GPU pill / smart_gaps / pinning app):
    // must keep active scheduled theme/appearance and slot.
    let res = resolve_reload_theme_schedule(
        "liquid-glass",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        false,
        false,
        &fresh,
        || panic!("eval_slot should not run when last_schedule_slot is already active"),
    );
    assert_eq!(
        res,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Day),
            theme: "liquid-glass".into(),
            appearance: "light".into(),
        }
    );

    // Same invariant when last_schedule_slot was lost/None while enabled (e.g. windows mode).
    fresh.theme_schedule.mode = "windows".into();
    let old_win_sched = fresh.theme_schedule.clone();
    let recovered = resolve_reload_theme_schedule(
        "frost",
        "auto",
        &old_win_sched,
        None,
        &last_disk,
        false,
        false,
        &fresh,
        || Some(ScheduleSlot::Day),
    );
    assert_eq!(
        recovered,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Day),
            theme: "liquid-glass".into(),
            appearance: "light".into(),
        }
    );
}

#[test]
fn reload_theme_schedule_respects_manual_and_schedule_changes() {
    use super::{resolve_reload_theme_schedule, ReloadThemeDecision};
    use crate::core::config::ScheduleSlot;

    let fresh = Config {
        theme: "frost".into(),
        glass_appearance: "auto".into(),
        theme_schedule: crate::core::config::ThemeScheduleConfig {
            enabled: true,
            day_theme: "liquid-glass".into(),
            day_appearance: "light".into(),
            night_theme: "liquid-glass".into(),
            night_appearance: "dark".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    let old_sched = fresh.theme_schedule.clone();
    let last_disk = ("frost".to_string(), "auto".to_string());

    // Manual theme switch via UI to the exact static disk value ("frost") still wins
    // and keeps last_schedule_slot so it sticks until the next boundary.
    let manual_same = resolve_reload_theme_schedule(
        "liquid-glass",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        true,
        false,
        &fresh,
        || Some(ScheduleSlot::Day),
    );
    assert_eq!(
        manual_same,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Day),
            theme: "frost".into(),
            appearance: "light".into(),
        }
    );

    // Manual appearance switch while disk theme is still "frost" must not revert theme.
    let mut fresh_dark = fresh.clone();
    fresh_dark.glass_appearance = "dark".into();
    let manual_app = resolve_reload_theme_schedule(
        "liquid-glass",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        false,
        true,
        &fresh_dark,
        || Some(ScheduleSlot::Day),
    );
    assert_eq!(
        manual_app,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Day),
            theme: "liquid-glass".into(),
            appearance: "dark".into(),
        }
    );

    // External config edit changing theme to "nord" applies "nord" and keeps slot.
    let mut fresh_nord = fresh.clone();
    fresh_nord.theme = "nord".into();
    let ext_edit = resolve_reload_theme_schedule(
        "liquid-glass",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        false,
        false,
        &fresh_nord,
        || Some(ScheduleSlot::Day),
    );
    assert_eq!(
        ext_edit,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Day),
            theme: "nord".into(),
            appearance: "light".into(),
        }
    );

    // Schedule edit re-evaluates slot immediately.
    let mut fresh_sched = fresh.clone();
    fresh_sched.theme_schedule.night_theme = "catppuccin".into();
    let sched_edit = resolve_reload_theme_schedule(
        "nord",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        false,
        false,
        &fresh_sched,
        || Some(ScheduleSlot::Night),
    );
    assert_eq!(
        sched_edit,
        ReloadThemeDecision {
            slot: Some(ScheduleSlot::Night),
            theme: "catppuccin".into(),
            appearance: "dark".into(),
        }
    );

    // Disabling schedule clears slot and restores static config theme/appearance.
    let mut fresh_off = fresh.clone();
    fresh_off.theme_schedule.enabled = false;
    let disabled = resolve_reload_theme_schedule(
        "liquid-glass",
        "light",
        &old_sched,
        Some(ScheduleSlot::Day),
        &last_disk,
        false,
        false,
        &fresh_off,
        || panic!("eval_slot must not run when schedule is disabled"),
    );
    assert_eq!(
        disabled,
        ReloadThemeDecision {
            slot: None,
            theme: "frost".into(),
            appearance: "auto".into(),
        }
    );
}
