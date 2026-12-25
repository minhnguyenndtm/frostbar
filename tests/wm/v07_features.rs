use std::collections::{HashMap, HashSet};

use frostbar::core::config::WmConfig;
use frostbar::core::i18n::Lang;
use frostbar::core::palette::{build_entries, PaletteAction};
use frostbar::core::state::WmState;
use frostbar::surface::clamp_tooltip_pos;
use frostbar::ui::{MonitorInfo, PopupKind, UiShell};
use frostbar::wm::hotkeys::{match_hotkey, Modifiers};
use frostbar::wm::session::{apply_session, capture_session, WmSessionSnapshot};
use frostbar::wm::tree::{is_desk_name, MonitorRect, Rect, WmTree};
use frostbar::wm::WmCommand;

fn monitor_rect(
    id: &str,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: f32,
    is_primary: bool,
) -> MonitorRect {
    MonitorRect {
        id: id.into(),
        device_name: id.into(),
        rect: Rect {
            left,
            top,
            right,
            bottom,
        },
        dpi,
        is_primary,
    }
}

fn monitors() -> Vec<MonitorRect> {
    vec![
        monitor_rect(r"\\.\DISPLAY1", 0, 0, 1920, 1080, 96.0, true),
        monitor_rect(r"\\.\DISPLAY2", -1920, 0, 0, 1080, 144.0, false),
    ]
}

fn monitor_info(
    device_name: &str,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    dpi: f32,
) -> MonitorInfo {
    MonitorInfo {
        device_name: device_name.into(),
        left,
        top,
        right,
        bottom,
        is_primary: left == 0 && top == 0,
        dpi,
    }
}

fn add_win(tree: &mut WmTree, hwnd: isize, ws: Option<&str>) -> bool {
    tree.add_window(
        hwnd,
        format!("Window {hwnd}"),
        "app.exe".into(),
        Rect {
            left: 0,
            top: 0,
            right: 800,
            bottom: 600,
        },
        false,
        ws,
    )
}

// ---------- FocusUrgentWorkspace ----------

#[test]
fn urgent_workspace_jumps_to_lowest_natural_notified_and_clears_on_arrival() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_win(&mut tree, 1, Some("1"));
    add_win(&mut tree, 2, Some("2"));
    add_win(&mut tree, 10, Some("10"));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    assert!(tree.mark_window_notification(2));
    assert!(tree.mark_window_notification(10));

    // Natural ordering picks "2" before "10".
    assert!(tree.focus_urgent_workspace());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));
    assert!(!tree.workspaces["2"].has_notification);
    assert!(tree.workspaces["10"].has_notification);

    assert!(tree.focus_urgent_workspace());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("10"));
    assert!(!tree.workspaces["10"].has_notification);

    assert!(!tree.focus_urgent_workspace());

    // A notification flag on the already focused workspace is ignored.
    tree.workspaces.get_mut("10").unwrap().has_notification = true;
    assert!(!tree.focus_urgent_workspace());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("10"));
}

#[test]
fn urgent_workspace_exits_desk_on_all_monitors_before_focusing() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_win(&mut tree, 1, Some("1"));
    add_win(&mut tree, 3, Some("3"));
    assert!(tree.mark_window_notification(3));

    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.displayed_ws.len(), 2);
    assert!(tree.displayed_ws.values().all(|ws| is_desk_name(ws)));

    assert!(tree.focus_urgent_workspace());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("3"));
    assert!(!tree.any_monitor_on_desk());
    assert!(tree.displayed_ws.values().all(|ws| !is_desk_name(ws)));
    assert!(!tree.workspaces["3"].has_notification);

    // Everything should be back on regular workspaces for both monitors.
    assert_eq!(tree.displayed_ws.len(), 2);
    assert!(!tree.focus_urgent_workspace());
}

#[test]
fn urgent_workspace_command_and_hotkey_are_wired() {
    assert_eq!(
        WmCommand::parse("focus --urgent-workspace"),
        Some(WmCommand::FocusUrgentWorkspace)
    );

    let alt = Modifiers {
        alt: true,
        ..Modifiers::default()
    };
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::default()
    };
    assert_eq!(
        match_hotkey(b'U' as u32, alt_shift, false, false, "wt"),
        Some(WmCommand::FocusUrgentWorkspace)
    );
    assert_eq!(
        match_hotkey(b'U' as u32, alt, false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0,
        })
    );
}

// ---------- RenameWorkspace & workspace_names ----------

#[test]
fn wm_config_normalize_sanitizes_workspace_names() {
    let long_label = "abcdefghijklmnopqrstuvwxyz0123456789";
    let mut cfg = WmConfig {
        workspace_names: HashMap::from([
            (" 1 ".into(), "  Editor  ".into()),
            ("2".into(), long_label.into()),
            ("3".into(), "   ".into()),
            (" ".into(), "Orphan".into()),
            ("0".into(), "Desk".into()),
            ("0-2".into(), "Desk 2".into()),
        ]),
        ..WmConfig::default()
    };

    cfg.normalize();

    assert_eq!(cfg.workspace_names.len(), 2);
    assert_eq!(
        cfg.workspace_names.get("1").map(String::as_str),
        Some("Editor")
    );
    let capped = cfg.workspace_names.get("2").expect("capped label");
    assert_eq!(capped, &long_label[..24]);
    assert_eq!(capped.chars().count(), 24);
    assert!(!cfg.workspace_names.contains_key("3"));
    assert!(!cfg.workspace_names.contains_key("0"));
    assert!(!cfg.workspace_names.contains_key("0-2"));
    assert!(cfg.workspace_names.keys().all(|k| !k.trim().is_empty()));
}

#[test]
fn workspace_names_apply_in_new_and_update_config() {
    let mut cfg = WmConfig {
        workspace_names: HashMap::from([("1".into(), "Main".into()), ("2".into(), "Chat".into())]),
        ..WmConfig::default()
    };

    let mut tree = WmTree::new(monitors(), &cfg);
    assert_eq!(tree.workspaces["1"].display_name.as_deref(), Some("Main"));
    assert_eq!(tree.workspaces["2"].display_name.as_deref(), Some("Chat"));

    cfg.workspace_names.insert("1".into(), "Editor".into());
    cfg.workspace_names.insert("3".into(), "Docs".into());
    tree.update_config(&cfg);
    assert_eq!(tree.workspaces["1"].display_name.as_deref(), Some("Editor"));
    assert_eq!(tree.workspaces["2"].display_name.as_deref(), Some("Chat"));
    assert_eq!(tree.workspaces["3"].display_name.as_deref(), Some("Docs"));
}

#[test]
fn rename_focused_workspace_updates_and_refuses_desk_workspaces() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    assert!(tree.rename_focused_workspace(Some("  Dev  ".into())));
    assert_eq!(tree.workspaces["1"].display_name.as_deref(), Some("Dev"));
    assert!(!tree.rename_focused_workspace(Some("Dev".into())));

    let long_label = "dev-workspace-name-that-is-too-long";
    assert!(tree.rename_focused_workspace(Some(long_label.into())));
    assert_eq!(
        tree.workspaces["1"].display_name.as_deref(),
        Some(&long_label[..24])
    );

    assert!(tree.rename_focused_workspace(None));
    assert_eq!(tree.workspaces["1"].display_name, None);
    assert!(!tree.rename_focused_workspace(None));

    assert!(tree.toggle_desktop());
    let desk_ws = tree.focused_workspace_name().expect("desk workspace");
    assert!(is_desk_name(&desk_ws));
    assert!(!tree.rename_focused_workspace(Some("Nope".into())));
    assert_eq!(
        tree.workspaces[&desk_ws].display_name.as_deref(),
        Some("0 Desk")
    );
}

#[test]
fn workspace_name_survives_session_snapshot_roundtrip() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_win(&mut tree, 7, Some("1"));
    assert!(tree.rename_focused_workspace(Some("Coding".into())));

    let snap = capture_session(&tree);
    assert_eq!(snap.workspaces["1"].display_name.as_deref(), Some("Coding"));

    let json = serde_json::to_string(&snap).expect("serialize snapshot");
    let decoded: WmSessionSnapshot = serde_json::from_str(&json).expect("deserialize snapshot");
    assert_eq!(decoded, snap);
    assert_eq!(
        decoded.workspaces["1"].display_name.as_deref(),
        Some("Coding")
    );

    let mut restored = WmTree::new(monitors(), &cfg);
    add_win(&mut restored, 7, Some("1"));
    let live: HashSet<isize> = [7].into_iter().collect();
    apply_session(&mut restored, &decoded, &live);
    assert_eq!(
        restored.workspaces["1"].display_name.as_deref(),
        Some("Coding")
    );
}

#[test]
fn rename_workspace_command_parses_label_and_clear() {
    assert_eq!(
        WmCommand::parse("rename-workspace dev"),
        Some(WmCommand::RenameWorkspace(Some("dev".into())))
    );
    assert_eq!(
        WmCommand::parse("rename-workspace dev tools"),
        Some(WmCommand::RenameWorkspace(Some("dev tools".into())))
    );
    assert_eq!(
        WmCommand::parse("rename-workspace --clear"),
        Some(WmCommand::RenameWorkspace(None))
    );
    assert_eq!(WmCommand::parse("rename-workspace"), None);
    assert_eq!(WmCommand::parse("rename-workspace   "), None);
}

// ---------- Palette ----------

#[test]
fn palette_rename_workspace_query_builds_action() {
    let state = WmState::default();
    let entries = build_entries("> rename coding", &state, Lang::En);
    assert!(
        entries
            .iter()
            .any(|e| e.action == PaletteAction::RenameWorkspace(Some("coding".into()))),
        "missing rename workspace entry: {entries:?}"
    );
    assert_eq!(
        entries[0].action,
        PaletteAction::RenameWorkspace(Some("coding".into()))
    );
}

#[test]
fn palette_workspace_commands_match_in_both_languages() {
    let cases = [
        (Lang::En, "Clear workspace name", "Focus urgent workspace"),
        (Lang::Vi, "Xóa tên workspace", "Tới workspace khẩn cấp"),
    ];
    for (lang, clear_title, urgent_title) in cases {
        let state = WmState::default();

        let clear = build_entries(&format!(">{clear_title}"), &state, lang);
        assert!(
            clear
                .iter()
                .any(|e| e.action == PaletteAction::RenameWorkspace(None)),
            "{lang:?}: missing clear workspace name entry"
        );

        let urgent = build_entries(&format!(">{urgent_title}"), &state, lang);
        assert!(
            urgent
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(WmCommand::FocusUrgentWorkspace)),
            "{lang:?}: missing focus urgent workspace entry"
        );
    }
}

// ---------- follow_on_move ----------

#[test]
fn follow_on_move_defaults_true_and_no_follow_parses() {
    assert!(WmConfig::default().follow_on_move);
    let parsed: WmConfig = serde_json::from_str("{}").expect("empty config");
    assert!(parsed.follow_on_move);

    assert_eq!(
        WmCommand::parse("move --workspace 3 --no-follow"),
        Some(WmCommand::MoveToWorkspace {
            name: "3".into(),
            follow: false,
        })
    );
    assert_eq!(
        WmCommand::parse("move --workspace 3"),
        Some(WmCommand::MoveToWorkspace {
            name: "3".into(),
            follow: true,
        })
    );
}

// ---------- DPI clamping ----------

#[test]
fn popup_dims_stay_within_signed_monitor_bounds_across_dpis() {
    let kinds = [
        PopupKind::Calendar,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Wallpapers,
        PopupKind::Palette,
        PopupKind::Switcher,
        PopupKind::Media,
    ];
    let geometries = [
        (r"\\.\DISPLAY1", 0, 0, 1920, 1080),
        (r"\\.\DISPLAY2", -1920, -1080, 0, 0),
        (r"\\.\DISPLAY3", -3440, 0, -880, 1440),
    ];

    for dpi in [120.0f32, 144.0, 192.0] {
        for (device, left, top, right, bottom) in geometries {
            let mon = monitor_info(device, left, top, right, bottom, dpi);
            for kind in kinds {
                let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(kind, &mon, 6, 32);
                assert!(lw >= 200 && lh >= 180, "{kind:?} @ {dpi} DPI: logical size");
                assert!(pw > 0 && ph > 0, "{kind:?} @ {dpi} DPI: physical size");
                assert!(
                    x >= mon.left && y >= mon.top,
                    "{kind:?} @ {dpi} DPI on {device}: top-left ({x},{y}) outside ({},{})",
                    mon.left,
                    mon.top
                );
                assert!(
                    x + pw <= mon.right && y + ph <= mon.bottom,
                    "{kind:?} @ {dpi} DPI on {device}: bottom-right ({}, {}) outside ({},{})",
                    x + pw,
                    y + ph,
                    mon.right,
                    mon.bottom
                );
            }
        }
    }
}

#[test]
fn clamp_tooltip_pos_handles_positive_and_negative_monitors() {
    // Positive-origin monitor.
    assert_eq!(
        clamp_tooltip_pos(100, 120, 120, 32, 0, 0, 1920, 1080, 4),
        (100, 120)
    );
    assert_eq!(
        clamp_tooltip_pos(-50, -50, 120, 32, 0, 0, 1920, 1080, 4),
        (4, 4)
    );
    assert_eq!(
        clamp_tooltip_pos(5000, 5000, 120, 32, 0, 0, 1920, 1080, 4),
        (1796, 1044)
    );

    // Negative-origin monitor: (-1920, -1080) .. (0, 0).
    assert_eq!(
        clamp_tooltip_pos(-500, -500, 120, 32, -1920, -1080, 0, 0, 4),
        (-500, -500)
    );
    assert_eq!(
        clamp_tooltip_pos(-9999, -9999, 120, 32, -1920, -1080, 0, 0, 4),
        (-1916, -1076)
    );
    assert_eq!(
        clamp_tooltip_pos(500, 500, 120, 32, -1920, -1080, 0, 0, 4),
        (-124, -36)
    );

    // Oversized tooltips fall back to the monitor origin plus padding.
    assert_eq!(
        clamp_tooltip_pos(100, 100, 3000, 3000, 0, 0, 1920, 1080, 5),
        (5, 5)
    );
    assert_eq!(
        clamp_tooltip_pos(-100, -100, 3000, 3000, -1920, -1080, 0, 0, 5),
        (-1915, -1075)
    );
}
