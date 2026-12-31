use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{
    is_desk_name, Direction, MonitorRect, Rect, WindowMode, WmTree, Workspace,
};
use frostbar::wm::WmCommand;

fn mon_rect(idx: usize, rect: Rect, dpi: f32, is_primary: bool) -> MonitorRect {
    MonitorRect {
        id: format!(r"\\.\DISPLAY{}", idx + 1),
        device_name: format!(r"\\.\DISPLAY{}", idx + 1),
        rect,
        dpi,
        is_primary,
    }
}

fn std_mon(idx: usize, is_primary: bool) -> MonitorRect {
    let left = (idx as i32) * 1920;
    mon_rect(
        idx,
        Rect {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        },
        96.0,
        is_primary,
    )
}

#[test]
fn single_monitor_swap_and_move_workspace_are_noops() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![std_mon(0, true)], &cfg);
    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 700,
            bottom: 500,
        },
        false,
        Some("1"),
    );
    tree.set_focus(10);

    assert!(!tree.swap_active_workspaces(1));
    assert!(!tree.swap_active_workspaces(-1));
    assert!(!tree.move_workspace_to_relative_monitor(1));
    assert!(!tree.move_workspace_to_relative_monitor(-1));
    assert_eq!(tree.focused_monitor_idx, 0);
    assert_eq!(tree.focused_hwnd, Some(10));
}

#[test]
fn swap_active_workspaces_preserves_windows_remaps_floats_and_updates_monitor_bindings() {
    let cfg = WmConfig::default();
    let m0 = mon_rect(
        0,
        Rect {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: 0,
        },
        96.0,
        true,
    );
    let m1 = mon_rect(
        1,
        Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        },
        144.0,
        false,
    );
    let mut tree = WmTree::new(vec![m0.clone(), m1.clone()], &cfg);
    let ws0 = tree.displayed_ws[&m0.id].clone();
    let ws1 = tree.displayed_ws[&m1.id].clone();

    // Add tiled + floating on monitor 0 (negative coords, 96 DPI) and tiled + floating on monitor 1 (144 DPI).
    tree.add_window(
        10,
        "T0".into(),
        "t0.exe".into(),
        Rect {
            left: -1800,
            top: -900,
            right: -1200,
            bottom: -500,
        },
        false,
        Some(&ws0),
    );
    tree.add_window(
        11,
        "F0".into(),
        "f0.exe".into(),
        Rect {
            left: -1720,
            top: -980,
            right: -1120,
            bottom: -580,
        },
        true,
        Some(&ws0),
    );
    tree.add_window(
        20,
        "T1".into(),
        "t1.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 900,
            bottom: 700,
        },
        false,
        Some(&ws1),
    );
    tree.add_window(
        21,
        "F1".into(),
        "f1.exe".into(),
        Rect {
            left: 256,
            top: 144,
            right: 1156,
            bottom: 744,
        },
        true,
        Some(&ws1),
    );
    tree.set_focus(10);

    assert!(!tree.swap_active_workspaces(0));
    assert!(!tree.swap_active_workspaces(2));

    assert!(tree.swap_active_workspaces(1));
    assert_eq!(tree.displayed_ws[&m0.id], ws1);
    assert_eq!(tree.displayed_ws[&m1.id], ws0);
    assert_eq!(tree.workspaces[&ws0].monitor_id, m1.id);
    assert_eq!(tree.workspaces[&ws1].monitor_id, m0.id);
    assert_eq!(tree.focused_monitor_idx, 0);
    assert!(
        matches!(tree.focused_hwnd, Some(20) | Some(21)),
        "focus should move to swapped-in workspace on focused monitor: {:?}",
        tree.focused_hwnd
    );

    // Floating window 11 moved from 96 DPI (-1920..0) to 144 DPI (0..2560): width 600 -> 900, height 400 -> 600.
    match tree.windows[&11].mode {
        WindowMode::Floating(r) => {
            assert_eq!(r.width(), 900);
            assert_eq!(r.height(), 600);
            assert!(r.left >= m1.rect.left && r.right <= m1.rect.right);
            assert!(r.top >= m1.rect.top && r.bottom <= m1.rect.bottom);
        }
        other => panic!("expected floating window 11, got {other:?}"),
    }
    // Floating window 21 moved from 144 DPI (0..2560) to 96 DPI (-1920..0): width 900 -> 600, height 600 -> 400.
    match tree.windows[&21].mode {
        WindowMode::Floating(r) => {
            assert_eq!(r.width(), 600);
            assert_eq!(r.height(), 400);
            assert!(r.left >= m0.rect.left && r.right <= m0.rect.right);
            assert!(r.top >= m0.rect.top && r.bottom <= m0.rect.bottom);
        }
        other => panic!("expected floating window 21, got {other:?}"),
    }

    // Monitor bindings survive a subsequent sync_monitors pass.
    tree.sync_monitors(vec![m0.clone(), m1.clone()]);
    assert_eq!(tree.displayed_ws[&m0.id], ws1);
    assert_eq!(tree.displayed_ws[&m1.id], ws0);
    assert_eq!(tree.workspaces[&ws0].monitor_id, m1.id);
    assert_eq!(tree.workspaces[&ws1].monitor_id, m0.id);
}

#[test]
fn move_workspace_to_relative_monitor_assigns_fallback_and_synthesizes_when_needed() {
    let cfg = WmConfig::default();
    let m0 = std_mon(0, true);
    let m1 = std_mon(1, false);
    let mut tree = WmTree::new(vec![m0.clone(), m1.clone()], &cfg);
    let ws0 = tree.displayed_ws[&m0.id].clone();
    let ws1 = tree.displayed_ws[&m1.id].clone();

    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 700,
            bottom: 500,
        },
        false,
        Some(&ws0),
    );
    tree.add_window(
        11,
        "Float".into(),
        "f.exe".into(),
        Rect {
            left: 200,
            top: 150,
            right: 800,
            bottom: 550,
        },
        true,
        Some(&ws0),
    );
    tree.add_window(
        20,
        "B".into(),
        "b.exe".into(),
        Rect {
            left: 2020,
            top: 100,
            right: 2620,
            bottom: 500,
        },
        false,
        Some(&ws1),
    );
    tree.set_focus(11);

    assert!(tree.move_workspace_to_relative_monitor(1));
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(11));
    assert_eq!(tree.displayed_ws[&m1.id], ws0);
    assert_eq!(tree.workspaces[&ws0].monitor_id, m1.id);
    // Displaced ws1 stays owned by m1 (hidden) rather than moving its window to m0.
    assert_eq!(tree.workspaces[&ws1].monitor_id, m1.id);
    assert!(tree.workspaces[&ws1].contains_hwnd(20));
    let fallback = tree.displayed_ws[&m0.id].clone();
    assert_ne!(fallback, ws0);
    assert_ne!(fallback, ws1);
    assert!(!is_desk_name(&fallback));
    assert_eq!(tree.workspaces[&fallback].monitor_id, m0.id);

    // Floating rect on ws0 remapped into m1 (1920..3840).
    match tree.windows[&11].mode {
        WindowMode::Floating(r) => {
            assert_eq!(r.left, 1920 + 200);
            assert_eq!(r.top, 150);
            assert_eq!(r.width(), 600);
            assert_eq!(r.height(), 400);
        }
        other => panic!("expected floating window 11, got {other:?}"),
    }

    // Minimal 2-workspace config: moving ws1 from m0 to m1 synthesizes a fresh numeric fallback.
    let min_cfg = WmConfig {
        workspaces: vec!["1".into(), "2".into()],
        ..Default::default()
    };
    let mut min_tree = WmTree::new(vec![m0.clone(), m1.clone()], &min_cfg);
    min_tree.add_window(
        30,
        "OnlyOnM1".into(),
        "m1.exe".into(),
        Rect {
            left: 2020,
            top: 100,
            right: 2620,
            bottom: 500,
        },
        false,
        Some("2"),
    );
    min_tree.focused_monitor_idx = 0;
    assert!(min_tree.move_workspace_to_relative_monitor(1));
    assert_eq!(min_tree.displayed_ws[&m1.id], "1");
    assert_eq!(min_tree.workspaces["2"].monitor_id, m1.id);
    let synth = min_tree.displayed_ws[&m0.id].clone();
    assert_eq!(synth, "3");
    assert_eq!(min_tree.workspaces[&synth].monitor_id, m0.id);
    assert!(!is_desk_name(&synth));
}

#[test]
fn desk_guard_blocks_swap_and_moving_desk_workspace() {
    let cfg = WmConfig::default();
    let m0 = std_mon(0, true);
    let m1 = std_mon(1, false);
    let mut tree = WmTree::new(vec![m0.clone(), m1.clone()], &cfg);
    let ws0 = tree.displayed_ws[&m0.id].clone();

    // Both monitors on desk -> swap, move-workspace, and move-workspace-direction are refused.
    assert!(tree.toggle_desktop());
    assert!(!tree.swap_active_workspaces(1));
    assert!(!tree.move_workspace_to_relative_monitor(1));
    assert!(!tree.move_workspace_direction(Direction::Right));
    assert!(tree.toggle_desktop());

    // Target monitor alone on desk -> swap and move-workspace-direction are refused, while moving real ws0 replaces desk cleanly.
    tree.displayed_ws.insert(m1.id.clone(), "0-2".into());
    tree.workspaces.insert(
        "0-2".into(),
        Workspace::new("0-2".into(), Some("0 Desk".into()), m1.id.clone(), false),
    );
    tree.focused_monitor_idx = 0;
    assert!(!tree.swap_active_workspaces(1));
    assert!(!tree.move_workspace_direction(Direction::Right));
    assert!(tree.move_workspace_to_relative_monitor(1));
    assert_eq!(tree.displayed_ws[&m1.id], ws0);
    assert!(!tree.workspaces.contains_key("0-2"));
    assert!(!is_desk_name(&tree.displayed_ws[&m0.id]));
}

#[test]
fn wm_command_parse_rejects_non_finite_resize() {
    assert_eq!(WmCommand::parse("resize --width inf"), None);
    assert_eq!(WmCommand::parse("resize --width -inf"), None);
    assert_eq!(WmCommand::parse("resize --width NaN"), None);
    assert_eq!(WmCommand::parse("resize --width 5 --height inf"), None);
    assert_eq!(WmCommand::parse("resize --width 5 --height NaN"), None);
    assert_eq!(
        WmCommand::parse("resize --width 5% --height -2%"),
        Some(WmCommand::Resize {
            dw_pct: 5.0,
            dh_pct: -2.0
        })
    );
}

#[test]
fn wm_command_parse_f38_monitor_workspace_commands() {
    assert_eq!(
        WmCommand::parse("swap-monitors"),
        Some(WmCommand::SwapMonitorWorkspaces { next: true })
    );
    assert_eq!(
        WmCommand::parse("swap-monitors next"),
        Some(WmCommand::SwapMonitorWorkspaces { next: true })
    );
    assert_eq!(
        WmCommand::parse("swap-monitors prev"),
        Some(WmCommand::SwapMonitorWorkspaces { next: false })
    );
    assert_eq!(
        WmCommand::parse("move-workspace-to-monitor next"),
        Some(WmCommand::MoveWorkspaceToMonitor { next: true })
    );
    assert_eq!(
        WmCommand::parse("move-workspace-to-monitor prev"),
        Some(WmCommand::MoveWorkspaceToMonitor { next: false })
    );

    assert_eq!(WmCommand::parse("swap-monitors left"), None);
    assert_eq!(WmCommand::parse("swap-monitors next extra"), None);
    assert_eq!(WmCommand::parse("move-workspace-to-monitor"), None);
    assert_eq!(WmCommand::parse("move-workspace-to-monitor up"), None);
    assert_eq!(
        WmCommand::parse("move-workspace-to-monitor next extra"),
        None
    );
}
