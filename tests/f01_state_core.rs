use std::time::Instant;

use frostbar::config::Config;
use frostbar::i18n::Lang;
use frostbar::state::{
    build_switcher_entries, AppState, AudioDevice, AudioState, GlazeMonitor, GlazeState,
    GlazeWindow, GlazeWorkspace, DIRTY_AUDIO, DIRTY_GLAZEWM, DIRTY_TOAST,
};

#[test]
fn find_monitor_idx_prefers_case_insensitive_device_name_then_coordinates() {
    let state = GlazeState {
        monitors: vec![
            GlazeMonitor {
                device_name: "DISPLAY-A".into(),
                x: -1920,
                y: -20,
                ..Default::default()
            },
            GlazeMonitor {
                device_name: "Display-B".into(),
                x: 0,
                y: 0,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    assert_eq!(state.find_monitor_idx("display-a", 0, 0), Some(0));
    assert_eq!(state.find_monitor_idx("", -1916, -24), Some(0));
    assert_eq!(state.find_monitor_idx("missing", 4, -4), Some(1));
    assert_eq!(state.find_monitor_idx("", -1915, -20), None);
}

#[test]
fn focused_monitor_uses_monitor_or_workspace_focus() {
    let monitor_focus = GlazeMonitor {
        has_focus: true,
        ..Default::default()
    };
    let workspace_focus = GlazeMonitor {
        id: "workspace-focused".into(),
        workspaces: vec![GlazeWorkspace {
            has_focus: true,
            ..Default::default()
        }],
        ..Default::default()
    };
    let state = GlazeState {
        monitors: vec![monitor_focus, workspace_focus.clone()],
        ..Default::default()
    };
    assert!(state.focused_monitor().unwrap().has_focus);

    let state = GlazeState {
        monitors: vec![workspace_focus],
        ..Default::default()
    };
    assert_eq!(state.focused_monitor().unwrap().id, "workspace-focused");
    assert!(GlazeState::default().focused_monitor().is_none());
}

#[test]
fn total_windows_sums_every_workspace_and_monitor() {
    let window = GlazeWindow::default();
    assert_eq!(GlazeState::default().total_windows(), 0);
    let state = GlazeState {
        monitors: vec![
            GlazeMonitor {
                workspaces: vec![
                    GlazeWorkspace {
                        windows: vec![window.clone(), window.clone()],
                        ..Default::default()
                    },
                    GlazeWorkspace {
                        windows: vec![window.clone()],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            GlazeMonitor {
                workspaces: vec![GlazeWorkspace {
                    windows: vec![window; 3],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    assert_eq!(state.total_windows(), 6);
}

#[test]
fn audio_defaults_select_marked_or_matching_device_then_first() {
    let state = AudioState {
        playback: vec![
            AudioDevice {
                id: "first".into(),
                ..Default::default()
            },
            AudioDevice {
                id: "marked".into(),
                is_default: true,
                ..Default::default()
            },
        ],
        recording: vec![
            AudioDevice {
                id: "first-r".into(),
                ..Default::default()
            },
            AudioDevice {
                id: "matched-r".into(),
                ..Default::default()
            },
        ],
        default_recording_id: "matched-r".into(),
        ..Default::default()
    };
    assert_eq!(state.default_playback().unwrap().id, "marked");
    assert_eq!(state.default_recording().unwrap().id, "matched-r");
    let fallback = AudioState {
        playback: vec![AudioDevice {
            id: "first".into(),
            ..Default::default()
        }],
        recording: vec![AudioDevice {
            id: "first-r".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(fallback.default_playback().unwrap().id, "first");
    assert_eq!(fallback.default_recording().unwrap().id, "first-r");
    assert!(AudioState::default().default_playback().is_none());
    assert!(AudioState::default().default_recording().is_none());
}

#[test]
fn app_state_core_methods_keep_config_and_runtime_values_in_sync() {
    let config = Config::default();
    let state = AppState::new(config.clone());
    assert_eq!(state.lang(), config.lang());
    assert_eq!(
        state.bar_metrics(),
        (config.bar_height, config.bar_offset_y)
    );
    assert_eq!(state.config_snapshot().bar_height, config.bar_height);
    assert_eq!(state.hide_taskbar(), config.hide_taskbar);
    assert!(state.borders.read().unwrap().is_empty());
    {
        let cfg = state.live_borders_cfg.read().unwrap();
        assert_eq!(cfg.enabled, config.borders.enabled);
        assert_eq!(cfg.width, config.borders.width);
    }

    state.set_lang(Lang::Vi);
    assert_eq!(state.lang(), Lang::Vi);

    state.notify(DIRTY_GLAZEWM);
    state.notify(DIRTY_AUDIO);
    assert_eq!(state.take_dirty(), DIRTY_GLAZEWM | DIRTY_AUDIO);
    assert_eq!(state.take_dirty(), 0);
    assert_eq!(state.ipc_hwnd.load(std::sync::atomic::Ordering::Relaxed), 0);

    let bars = [1, 2, 3, 4, 5, 6, 7, 8];
    state.set_viz_bars(bars);
    assert_eq!(state.get_viz_bars(), bars);

    let before = Instant::now();
    state.set_toast("hello", true, 5000);
    let toast = state.toast.read().unwrap();
    let toast = toast.as_ref().unwrap();
    assert_eq!(toast.text, "hello");
    assert!(toast.is_error);
    assert!(toast.expires_at >= before + std::time::Duration::from_millis(5000));
    assert_eq!(state.take_dirty(), DIRTY_TOAST);

    let updated = Config {
        bar_height: 41,
        bar_offset_y: 9,
        hide_taskbar: !config.hide_taskbar,
        language: "vi".into(),
        ..Default::default()
    };
    let expected_borders = updated.borders.clone();
    state.update_config(updated);
    assert_eq!(state.lang(), Lang::Vi);
    assert_eq!(state.bar_metrics(), (41, 9));
    assert_eq!(state.config_snapshot().bar_height, 41);
    assert_eq!(state.hide_taskbar(), !config.hide_taskbar);
    {
        let cfg = state.live_borders_cfg.read().unwrap();
        assert_eq!(cfg.width, expected_borders.width);
    }
}

#[test]
fn build_switcher_entries_orders_by_mru_and_labels_workspaces() {
    let win = |handle: isize, title: &str| GlazeWindow {
        id: format!("w{handle}"),
        handle,
        title: title.into(),
        process_name: "app.exe".into(),
        ..Default::default()
    };
    let state = GlazeState {
        monitors: vec![
            GlazeMonitor {
                id: "m1".into(),
                has_focus: true,
                workspaces: vec![
                    GlazeWorkspace {
                        name: "1".into(),
                        display_name: Some("Main".into()),
                        windows: vec![win(10, "one"), win(11, "two")],
                        ..Default::default()
                    },
                    GlazeWorkspace {
                        name: "0".into(),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            GlazeMonitor {
                id: "m2".into(),
                workspaces: vec![GlazeWorkspace {
                    name: "2".into(),
                    windows: vec![win(20, "other"), win(21, "more")],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        // 21 (m2) first, then 11 (m1); 20 and 10 stay in monitor/workspace order.
        mru_hwnds: vec![21, 11],
        ..Default::default()
    };

    let entries = build_switcher_entries(&state);
    let hwnds: Vec<isize> = entries.iter().map(|e| e.hwnd).collect();
    assert_eq!(hwnds, vec![21, 11, 10, 20]);

    let labels: Vec<&str> = entries.iter().map(|e| e.workspace_label.as_str()).collect();
    assert_eq!(labels, vec!["2", "Main", "Main", "2"]);
    assert_eq!(entries[0].win_id, "w21");
    assert_eq!(entries[0].title, "more");
    assert_eq!(entries[0].process_name, "app.exe");
}
