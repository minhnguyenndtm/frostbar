use std::sync::Arc;

use frostbar::core::config::{Config, WmConfig};
use frostbar::core::i18n::Lang;
use frostbar::core::state::{
    build_switcher_entries, AppState, SwitcherEntry, WmMonitor, WmState, WmWindow, WmWorkspace,
};
use frostbar::core::theme;
use frostbar::surface::{D2DContext, LayeredSurface};
use frostbar::ui::popups::switcher as popup_switcher;
use frostbar::ui::{HitAction, MonitorInfo, PopupKind, PopupState, UiShell};
use frostbar::wm::hotkeys::{match_hotkey_with_map, HotkeyHandle, Modifiers};
use frostbar::wm::tree::{MonitorRect, Rect, WmTree};
use frostbar::wm::win32::is_unread_title_change;
use frostbar::wm::WmCommand;
use windows::Win32::Foundation::HWND;

fn mon_primary() -> MonitorRect {
    MonitorRect {
        id: r"\\.\DISPLAY1".into(),
        device_name: r"\\.\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    }
}

fn mon_left() -> MonitorRect {
    MonitorRect {
        id: r"\\.\DISPLAY2".into(),
        device_name: r"\\.\DISPLAY2".into(),
        rect: Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        },
        dpi: 144.0,
        is_primary: false,
    }
}

fn add_win(tree: &mut WmTree, hwnd: isize, title: &str, proc_name: &str, ws: Option<&str>) {
    tree.add_window(
        hwnd,
        title.into(),
        proc_name.into(),
        Rect {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        },
        false,
        ws,
    );
}

// ---------- Feature #1: Workspace Notification & Previous Border ----------

#[test]
fn notification_ignores_unknown_and_focused_window_and_tracks_per_window_on_focused_ws() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary()], &cfg);
    assert!(!tree.mark_window_notification(9999));

    add_win(&mut tree, 1, "Main", "code", Some("1"));
    add_win(&mut tree, 2, "Side", "discord", Some("1"));
    assert_eq!(tree.focused_hwnd, Some(2));
    // Focused window on focused ws -> ignored.
    assert!(!tree.mark_window_notification(2));
    assert!(!tree.windows[&2].has_notification);
    // Unfocused window on focused ws -> marks per-window dot only, NOT workspace dot.
    assert!(tree.mark_window_notification(1));
    assert!(!tree.mark_window_notification(1));
    assert!(tree.windows[&1].has_notification);
    assert!(!tree.workspaces["1"].has_notification);

    let gs = tree.to_wm_state();
    let w1 = gs.monitors[0].workspaces[0]
        .windows
        .iter()
        .find(|w| w.handle == 1)
        .unwrap();
    assert!(w1.has_notification);

    // Focusing window 1 clears its per-window notification dot.
    assert!(tree.set_focus(1));
    assert!(!tree.windows[&1].has_notification);
}

#[test]
fn focus_or_toggle_minimize_restores_focuses_and_toggles_minimized() {
    use frostbar::wm::tree::WindowClickOutcome;

    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary()], &cfg);
    add_win(&mut tree, 10, "Code", "code.exe", Some("1"));
    add_win(&mut tree, 20, "Chat", "discord.exe", Some("1"));
    assert_eq!(tree.focused_hwnd, Some(20));

    // Clicking unfocused window focuses it.
    assert_eq!(
        tree.focus_or_toggle_minimize(10, false, false),
        Some(WindowClickOutcome::Focused)
    );
    assert_eq!(tree.focused_hwnd, Some(10));

    // Clicking focused window when covered (not foreground) brings it to front without minimizing.
    assert_eq!(
        tree.focus_or_toggle_minimize(10, false, false),
        Some(WindowClickOutcome::Focused)
    );
    assert_eq!(tree.focused_hwnd, Some(10));

    // Clicking focused window when actually foreground minimizes it.
    assert_eq!(
        tree.focus_or_toggle_minimize(10, true, false),
        Some(WindowClickOutcome::Minimized)
    );
    assert!(matches!(
        tree.windows[&10].mode,
        frostbar::wm::tree::WindowMode::Minimized
    ));
    assert_eq!(tree.focused_hwnd, Some(20));

    // Marking notification on minimized window sets per-window flag; clicking restores & clears it.
    assert!(tree.mark_window_notification(10));
    assert!(tree.windows[&10].has_notification);
    assert_eq!(
        tree.focus_or_toggle_minimize(10, false, true),
        Some(WindowClickOutcome::Restored)
    );
    assert_eq!(tree.focused_hwnd, Some(10));
    assert!(!tree.windows[&10].has_notification);
    assert!(!matches!(
        tree.windows[&10].mode,
        frostbar::wm::tree::WindowMode::Minimized
    ));

    // Even if tree lost sync with Win32 minimize state, `is_actually_iconic = true` still restores.
    assert_eq!(
        tree.focus_or_toggle_minimize(10, false, true),
        Some(WindowClickOutcome::Restored)
    );
    assert_eq!(
        WmCommand::parse("focus --toggle-container-id 10"),
        Some(WmCommand::FocusOrToggleContainerId(10))
    );
}

#[test]
fn notification_marks_unfocused_ws_once_and_clears_on_focus_or_set_focus() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary()], &cfg);
    add_win(&mut tree, 1, "Editor", "code", Some("1"));
    add_win(&mut tree, 2, "Discord", "discord", Some("2"));
    tree.focus_workspace("1");
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    assert!(tree.mark_window_notification(2));
    assert!(
        !tree.mark_window_notification(2),
        "second mark must return false"
    );
    let gs = tree.to_wm_state();
    let ws2 = gs.monitors[0]
        .workspaces
        .iter()
        .find(|w| w.name == "2")
        .unwrap();
    assert!(ws2.has_notification);

    // Switching to ws 2 clears its dot and sets ws 1 as prev_workspace without dot.
    assert!(tree.focus_workspace("2"));
    assert!(!tree.workspaces["2"].has_notification);
    assert_eq!(tree.prev_workspace.as_deref(), Some("1"));
    assert!(!tree.workspaces["1"].has_notification);

    // Mark ws 1 while on ws 2; focusing hwnd 1 directly clears ws 1 notification too.
    assert!(tree.mark_window_notification(1));
    assert!(tree.workspaces["1"].has_notification);
    assert!(tree.set_focus(1));
    assert!(!tree.workspaces["1"].has_notification);
}

#[test]
fn notification_isolated_across_multiple_monitors() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary(), mon_left()], &cfg);
    add_win(&mut tree, 10, "PrimaryApp", "app1", Some("1"));
    add_win(&mut tree, 20, "LeftHiddenApp", "zalo", Some("3"));
    tree.focus_workspace("1");
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    assert!(tree.mark_window_notification(20));
    assert!(tree.workspaces["3"].has_notification);
    assert!(!tree.workspaces["1"].has_notification);
    // Workspaces can be simultaneously prev and notified.
    tree.focus_workspace("2");
    assert_eq!(tree.prev_workspace.as_deref(), Some("1"));
    assert!(tree.mark_window_notification(10));
    let gs = tree.to_wm_state();
    assert_eq!(gs.prev_workspace.as_deref(), Some("1"));
    let ws1 = gs
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .find(|w| w.name == "1")
        .unwrap();
    assert!(ws1.has_notification);
}

#[test]
fn unread_title_change_covers_unicode_overflow_and_boundary_cases() {
    // Positive cases
    assert!(is_unread_title_change("Zalo", "(1) Zalo"));
    assert!(is_unread_title_change("Zalo", "(1)"));
    assert!(is_unread_title_change("Mail", "[1]"));
    assert!(is_unread_title_change("Chat", "Chat  (3)"));
    assert!(is_unread_title_change(
        "Nhóm học",
        "(2) Nhóm học - Tin nhắn mới"
    ));
    assert!(is_unread_title_change("Nhóm học", "Nhóm học [10]"));
    assert!(is_unread_title_change("(9) Discord", "(10) Discord"));
    assert!(is_unread_title_change("[1] Mail", "[5] Mail"));
    assert!(is_unread_title_change("(1) App", "App (2)"));
    assert!(is_unread_title_change("App", "  (4) App  "));

    // Negative / false-positive guards
    assert!(!is_unread_title_change(" (2) A ", "(2) A"));
    assert!(!is_unread_title_change("(5) Discord", "(1) Discord"));
    assert!(!is_unread_title_change("(1) Discord", "Discord"));
    assert!(!is_unread_title_change("Foo", "[0] Foo"));
    assert!(!is_unread_title_change("Foo", "(-1) Foo"));
    assert!(!is_unread_title_change("Foo", "(1.5) Foo"));
    assert!(!is_unread_title_change("Foo", "(abc) Foo"));
    assert!(!is_unread_title_change("Foo", "() Foo"));
    assert!(!is_unread_title_change("Foo", "[] Foo"));
    assert!(!is_unread_title_change("Foo", "(12345678901234567890) Foo"));
    assert!(!is_unread_title_change("Foo", "Zalo(1)"));
    assert!(!is_unread_title_change("Foo", "(1)Discord"));
    assert!(!is_unread_title_change("Foo", "(1] Foo"));
    assert!(!is_unread_title_change("Foo", "[1) Foo"));
    assert!(!is_unread_title_change("Video", "Video (75%)"));
}

#[test]
fn theme_prev_border_strengthened_and_dot_kept_opaque() {
    const {
        assert!(theme::WS_PREV_BORDER.a >= 0.84);
        assert!(theme::WS_PREV_DOT.a == 1.0);
    }
}

// ---------- Feature #2: 0 Desk Alt+Tab Switcher ----------

#[test]
fn mru_tracks_add_focus_dedup_and_remove_cleanly() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary()], &cfg);
    assert!(tree.mru_hwnds.is_empty());

    add_win(&mut tree, 1, "A", "a", Some("1"));
    add_win(&mut tree, 2, "B", "b", Some("1"));
    add_win(&mut tree, 3, "C", "c", Some("2"));
    assert_eq!(tree.mru_hwnds, vec![3, 2, 1]);

    // Focusing existing window moves it to front with no duplicate.
    assert!(tree.set_focus(1));
    assert_eq!(tree.mru_hwnds, vec![1, 3, 2]);
    assert!(tree.set_focus(2));
    assert_eq!(tree.mru_hwnds, vec![2, 1, 3]);

    // Remove middle, head, tail.
    assert!(tree.remove_window(1));
    assert_eq!(tree.mru_hwnds, vec![2, 3]);
    assert!(tree.remove_window(2));
    assert_eq!(tree.mru_hwnds, vec![3]);
    assert!(tree.remove_window(3));
    assert!(tree.mru_hwnds.is_empty());
}

#[test]
fn on_desk_flag_tracks_toggle_and_focus_jump_from_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_primary(), mon_left()], &cfg);
    add_win(&mut tree, 11, "Editor", "code", Some("1"));
    add_win(&mut tree, 22, "Browser", "chrome", Some("3"));
    tree.focus_workspace("1");
    assert!(!tree.is_focused_monitor_on_desk());

    assert!(tree.toggle_desktop());
    assert!(tree.is_focused_monitor_on_desk());
    assert!(tree.to_wm_state().on_desk);

    // Jumping directly to a window from 0 Desk switches out of desk on that monitor.
    assert!(tree.set_focus(22));
    assert!(!tree.is_focused_monitor_on_desk());
    assert!(!tree.to_wm_state().on_desk);
}

#[test]
fn build_switcher_entries_handles_empty_stale_dupes_and_display_names() {
    let empty = WmState::default();
    assert!(build_switcher_entries(&empty).is_empty());

    let wm = WmState {
        monitors: vec![
            WmMonitor {
                id: "m1".into(),
                workspaces: vec![
                    WmWorkspace {
                        name: "1".into(),
                        display_name: Some("Code".into()),
                        windows: vec![
                            WmWindow {
                                id: "10".into(),
                                handle: 10,
                                title: "main.rs".into(),
                                process_name: "code".into(),
                                ..Default::default()
                            },
                            WmWindow {
                                id: "11".into(),
                                handle: 11,
                                title: "term".into(),
                                process_name: "wt".into(),
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    },
                    WmWorkspace {
                        name: "__desk_0".into(),
                        display_name: Some("0 Desk".into()),
                        windows: vec![],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            WmMonitor {
                id: "m2".into(),
                workspaces: vec![WmWorkspace {
                    name: "3".into(),
                    display_name: None,
                    windows: vec![WmWindow {
                        id: "30".into(),
                        handle: 30,
                        title: "Docs".into(),
                        process_name: "chrome".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        // Includes stale hwnd 999 and duplicate 30.
        mru_hwnds: vec![999, 30, 30, 10],
        on_desk: true,
        ..Default::default()
    };

    let entries = build_switcher_entries(&wm);
    let hwnds: Vec<isize> = entries.iter().map(|e| e.hwnd).collect();
    assert_eq!(hwnds, vec![30, 10, 11]);
    assert_eq!(entries[0].workspace_label, "3");
    assert_eq!(entries[1].workspace_label, "Code");
    assert_eq!(entries[2].workspace_label, "Code");
}

#[test]
fn switcher_focus_container_id_round_trips_and_rejects_invalid() {
    assert_eq!(
        WmCommand::parse("focus --container-id 123456"),
        Some(WmCommand::FocusContainerId(123456))
    );
    assert_eq!(
        WmCommand::parse("focus --container-id -42"),
        Some(WmCommand::FocusContainerId(-42))
    );
    assert_eq!(WmCommand::parse("focus --container-id"), None);
    assert_eq!(WmCommand::parse("focus --container-id nope"), None);
}

#[test]
fn hotkey_handle_default_setters_safe_and_alt_tab_unmapped_normally() {
    let h = HotkeyHandle::default();
    h.set_on_desk(true);
    h.set_ipc_hwnd(1234);
    h.set_on_desk(false);
    h.set_ipc_hwnd(0);

    // Normal hotkey table must not hijack Alt+Tab (only hook checks on_desk).
    let mods = Modifiers {
        alt: true,
        shift: false,
        ctrl: false,
        lwin: false,
        rwin: false,
    };
    assert_eq!(
        match_hotkey_with_map(0x09, mods, false, false, "wt", None),
        None
    );
}

#[test]
fn popup_switcher_dims_and_pos_centered_across_monitors_and_dpi() {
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
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
            is_primary: false,
            dpi: 144.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY3".into(),
            left: 0,
            top: 0,
            right: 400,
            bottom: 300,
            is_primary: false,
            dpi: 96.0,
        },
    ];
    for mon in cases {
        let (x, y, _lw, _lh, pw, ph) =
            UiShell::popup_dims_and_pos(PopupKind::Switcher, &mon, 4, 32);
        assert!(pw > 0 && ph > 0);
        assert!(x >= mon.left - 4);
        assert!(y >= mon.top);
    }
}

#[test]
fn popup_switcher_render_offscreen_covers_empty_single_many_and_unicode() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    for lang in [Lang::En, Lang::Vi] {
        let state = Arc::new(AppState::new(Config::default()));
        state.set_lang(lang);

        let mut popup = PopupState {
            surface: LayeredSurface::new(&ctx, 520, 420, 96.0).ok(),
            ..Default::default()
        };

        // Empty list: no panic, no hits.
        popup_switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(popup.hits.is_empty());

        // Single entry with empty process name (uses app_fallback) and Vietnamese title.
        popup.switcher_entries = vec![SwitcherEntry {
            hwnd: 1,
            win_id: "1".into(),
            process_name: String::new(),
            title: "Tài liệu rất dài với tiếng Việt có dấu — Kiểm thử 🌟".into(),
            workspace_label: "0".into(),
            ..Default::default()
        }];
        popup.switcher_selected = 0;
        popup.hits.clear();
        popup_switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert_eq!(popup.hits.len(), 1);
        assert!(matches!(popup.hits[0].action, HitAction::FocusWindow(_)));

        // Many entries (20) with selection at start, middle, end, and out-of-bounds.
        popup.switcher_entries = (0..20)
            .map(|i| SwitcherEntry {
                hwnd: 100 + i,
                win_id: (100 + i).to_string(),
                process_name: format!("app{i}"),
                title: format!("Window Title Number {i} - Extra Long Text For Clipping"),
                workspace_label: format!("{}", (i % 6) + 1),
                workspace_name: format!("{}", (i % 6) + 1),
                is_displayed: i % 3 == 0,
                is_minimized: i % 5 == 0,
                ..Default::default()
            })
            .collect();
        for sel in [0usize, 10, 19, 999] {
            popup.switcher_selected = sel;
            popup.hover_pt = Some((100.0, 70.0));
            popup.hits.clear();
            popup_switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(!popup.hits.is_empty());
        }
    }
}

#[test]
fn switcher_first_open_keeps_mru_zero_and_steps_on_subsequent_tabs() {
    use frostbar::ui::popups::next_switcher_index;

    assert_eq!(next_switcher_index(0, 0, false, true), 0);
    assert_eq!(next_switcher_index(0, 1, false, true), 0);
    // First Alt+Tab on 0 Desk targets MRU #0 (most recently used window), not #1.
    assert_eq!(next_switcher_index(0, 4, false, true), 0);
    // First Alt+Shift+Tab jumps to the last window.
    assert_eq!(next_switcher_index(0, 4, true, true), 3);
    // Subsequent Tab presses cycle forward/backward.
    assert_eq!(next_switcher_index(0, 4, false, false), 1);
    assert_eq!(next_switcher_index(3, 4, false, false), 0);
    assert_eq!(next_switcher_index(0, 4, true, false), 3);
}

#[test]
fn switcher_filter_keys_and_workspace_alt_tab_behavior() {
    use frostbar::ui::popups::next_switcher_index_ext;
    use frostbar::ui::popups::switcher::{
        filter_switcher_entries, resolve_switcher_key, SwitcherKeyAction,
    };
    use frostbar::wm::WmCommand;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP,
    };

    let entries = vec![
        SwitcherEntry {
            hwnd: 1,
            win_id: "1".into(),
            process_name: "code.exe".into(),
            title: "frostbar — Báo cáo".into(),
            workspace_label: "Dev".into(),
            workspace_name: "1".into(),
            is_displayed: true,
            is_minimized: false,
            ..Default::default()
        },
        SwitcherEntry {
            hwnd: 2,
            win_id: "2".into(),
            process_name: "notepad.exe".into(),
            title: "notes.md".into(),
            workspace_label: "2".into(),
            workspace_name: "2".into(),
            is_displayed: false,
            is_minimized: false,
            ..Default::default()
        },
    ];
    assert_eq!(filter_switcher_entries(&entries, "", None), vec![0, 1]);
    assert_eq!(filter_switcher_entries(&entries, "báo dev", None), vec![0]);
    assert_eq!(filter_switcher_entries(&entries, "", Some("2")), vec![1]);
    assert!(filter_switcher_entries(&entries, "code", Some("2")).is_empty());

    assert_eq!(
        resolve_switcher_key(VK_ESCAPE.0, false, false, false, true),
        Some(SwitcherKeyAction::ClearFilter)
    );
    assert_eq!(
        resolve_switcher_key(VK_ESCAPE.0, false, false, false, false),
        Some(SwitcherKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_switcher_key(VK_TAB.0, true, false, false, false),
        Some(SwitcherKeyAction::ToggleScope)
    );
    assert_eq!(
        resolve_switcher_key(VK_TAB.0, false, false, true, false),
        Some(SwitcherKeyAction::MoveSelection(-1))
    );
    assert_eq!(
        resolve_switcher_key(VK_DOWN.0, false, false, false, false),
        Some(SwitcherKeyAction::MoveSelection(1))
    );
    assert_eq!(
        resolve_switcher_key(VK_UP.0, false, false, false, false),
        Some(SwitcherKeyAction::MoveSelection(-1))
    );
    assert_eq!(
        resolve_switcher_key(VK_RETURN.0, false, false, false, false),
        Some(SwitcherKeyAction::CommitSelected)
    );
    assert_eq!(
        resolve_switcher_key(VK_DELETE.0, false, false, false, false),
        Some(SwitcherKeyAction::CloseSelected)
    );
    assert_eq!(
        resolve_switcher_key(VK_BACK.0, false, false, false, false),
        Some(SwitcherKeyAction::Backspace)
    );
    assert_eq!(
        resolve_switcher_key(VK_BACK.0, true, false, false, false),
        Some(SwitcherKeyAction::ClearQuery)
    );

    assert_eq!(next_switcher_index_ext(0, 3, false, true, false), 0);
    assert_eq!(next_switcher_index_ext(0, 3, false, true, true), 1);
    assert_eq!(next_switcher_index_ext(0, 1, false, true, true), 0);
    assert_eq!(next_switcher_index_ext(0, 3, true, true, true), 2);

    assert!(!Config::default().wm.workspace_alt_tab);
    assert_eq!(
        WmCommand::parse("open-switcher"),
        Some(WmCommand::OpenSwitcher)
    );
}

#[test]
fn focus_or_restore_and_jump_mark_unminimize_window_and_exit_desk() {
    let mut tree = WmTree::new(vec![mon_primary()], &WmConfig::default());
    add_win(&mut tree, 10, "Notepad", "notepad.exe", Some("1"));
    add_win(&mut tree, 20, "Code", "code.exe", Some("2"));
    assert!(tree.set_mark('a', 10));
    assert!(tree.set_minimized(10, true));

    // Enter 0 Desk; focusing minimized window 10 restores it, exits Desk, and switches to WS 1.
    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.focus_or_restore(10), Some(true));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, Some(10));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
    // Focusing an already-restored window reports was_minimized = false.
    assert_eq!(tree.focus_or_restore(20), Some(false));

    // Minimizing again and using jump_mark('a') also restores and focuses it.
    assert!(tree.set_minimized(10, true));
    assert!(tree.jump_mark('a'));
    assert_eq!(tree.focused_hwnd, Some(10));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
}
