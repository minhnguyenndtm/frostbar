use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{Direction, Rect, WindowMode, WmTree};
use frostbar::wm::WmCommand;

use super::mon_1080;

#[test]
fn bsp_insert_and_layout_with_gaps() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    assert!(tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None));
    assert!(tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None));

    let plan = tree.compute_layout(&cfg);
    assert_eq!(plan.placements.len(), 2);
    let a = plan.placements.iter().find(|p| p.hwnd == 10).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 20).unwrap().rect;
    // Outer top gap = 46, left = 8, right = 8, bottom = 8
    assert_eq!(a.left, 8);
    assert_eq!(a.top, 46);
    assert_eq!(b.right, 1912);
    assert_eq!(b.bottom, 1072);
    // Inner gap = 8 between A and B
    assert_eq!(b.left - a.right, 8);
}

#[test]
fn bsp_vertical_split_and_remove_collapses() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(1, "A".into(), "app".into(), Rect::default(), false, None);
    tree.toggle_tiling_dir();
    tree.add_window(2, "B".into(), "app".into(), Rect::default(), false, None);

    let plan = tree.compute_layout(&cfg);
    let a = plan.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 2).unwrap().rect;
    assert_eq!(a.left, b.left);
    assert_eq!(b.top - a.bottom, cfg.inner_gap);

    tree.remove_window(1);
    let plan2 = tree.compute_layout(&cfg);
    assert_eq!(plan2.placements.len(), 1);
    let only = plan2.placements[0].rect;
    assert_eq!(only.top, 46);
    assert_eq!(only.bottom, 1072);
}

#[test]
fn bsp_focus_and_move_four_directions() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(1, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "app".into(), Rect::default(), false, None);
    assert_eq!(tree.focused_hwnd, Some(2));

    assert!(tree.focus_direction(Direction::Left, &cfg));
    assert_eq!(tree.focused_hwnd, Some(1));
    assert!(tree.focus_direction(Direction::Right, &cfg));
    assert_eq!(tree.focused_hwnd, Some(2));

    // Move B left should swap A and B positions.
    assert!(tree.move_direction(Direction::Left, &cfg));
    let plan = tree.compute_layout(&cfg);
    let a = plan.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 2).unwrap().rect;
    assert!(b.left < a.left);
}

#[test]
fn bsp_resize_clamps_ratio() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(1, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "app".into(), Rect::default(), false, None);
    tree.set_focus(1);
    for _ in 0..50 {
        tree.resize_focused(5.0, 0.0);
    }
    let plan = tree.compute_layout(&cfg);
    let a = plan.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 2).unwrap().rect;
    // Ratio clamped to 0.85 so B keeps at least ~14% of usable width.
    assert!(b.width() > 250);
    assert!(a.width() < 1700);
}

#[test]
fn bsp_floating_and_fullscreen_roundtrip() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(1, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.toggle_floating(true, &cfg));
    assert!(matches!(tree.windows[&1].mode, WindowMode::Floating(_)));
    assert!(tree.toggle_fullscreen());
    let fs_rect = tree.compute_layout(&cfg).placements[0].rect;
    assert_eq!(fs_rect, mon_1080().rect);
    assert!(tree.toggle_fullscreen());
    assert!(matches!(tree.windows[&1].mode, WindowMode::Floating(_)));
    assert!(tree.set_tiling());
    assert_eq!(tree.windows[&1].mode, WindowMode::Tiling);
}

#[test]
fn workspace_switch_recent_and_relative() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(1, "A".into(), "app".into(), Rect::default(), false, None);
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    assert!(tree.focus_workspace("2"));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));
    let plan = tree.compute_layout(&cfg);
    assert!(plan.hide_hwnds.contains(&1));

    assert!(tree.focus_recent_workspace());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
    assert!(tree.compute_layout(&cfg).show_hwnds.contains(&1));

    assert!(tree.focus_relative_active_workspace(-1));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("6"));
    assert!(tree.focus_relative_active_workspace(1));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
}

#[test]
fn glaze_state_snapshot_reflects_tree() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(
        42,
        "Term".into(),
        "WindowsTerminal".into(),
        Rect::default(),
        false,
        None,
    );
    tree.toggle_pause();
    tree.set_binding_mode(Some("resize".into()));
    let gs = tree.to_wm_state();
    assert!(gs.connected);
    assert!(gs.paused);
    assert_eq!(gs.binding_modes.len(), 1);
    assert_eq!(gs.total_windows(), 1);
}

#[test]
fn wm_command_parser_covers_preset_commands() {
    assert_eq!(
        WmCommand::parse("focus --workspace 3"),
        Some(WmCommand::FocusWorkspace("3".into()))
    );
    assert_eq!(
        WmCommand::parse("focus --direction left"),
        Some(WmCommand::FocusDirection(Direction::Left))
    );
    assert_eq!(
        WmCommand::parse("move --workspace 2"),
        Some(WmCommand::MoveToWorkspace {
            name: "2".into(),
            follow: true
        })
    );
    assert_eq!(
        WmCommand::parse("resize --width -2%"),
        Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        WmCommand::parse("toggle-floating --centered"),
        Some(WmCommand::ToggleFloating { centered: true })
    );
    assert_eq!(
        WmCommand::parse("wm-disable-binding-mode --name resize"),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        WmCommand::parse("focus --container-id 99"),
        Some(WmCommand::FocusContainerId(99))
    );
    assert_eq!(
        WmCommand::parse("shell-exec wt"),
        Some(WmCommand::ShellExec("wt".into()))
    );
    assert_eq!(WmCommand::parse("unknown-cmd"), None);
}

#[test]
fn bsp_three_and_four_windows_toggle_floating_preserves_siblings() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(30, "C".into(), "app".into(), Rect::default(), false, None);
    assert_eq!(tree.compute_layout(&cfg).placements.len(), 3);

    // Float depth-2 leaf 30; 10 and 20 must remain tiled 50/50.
    tree.set_focus(30);
    assert!(tree.toggle_floating(true, &cfg));
    let plan = tree.compute_layout(&cfg);
    assert_eq!(plan.placements.len(), 3);
    let a = plan.placements.iter().find(|p| p.hwnd == 10).unwrap();
    let b = plan.placements.iter().find(|p| p.hwnd == 20).unwrap();
    let c = plan.placements.iter().find(|p| p.hwnd == 30).unwrap();
    assert!(!a.is_floating);
    assert!(!b.is_floating);
    assert!(c.is_floating);
    assert_eq!(a.rect.left, 8);
    assert_eq!(b.rect.right, 1912);
    assert_eq!(b.rect.left - a.rect.right, cfg.inner_gap);

    // Toggle 30 back to tiling, add 4th window 40, then float 40.
    assert!(tree.toggle_floating(true, &cfg));
    assert_eq!(
        tree.compute_layout(&cfg)
            .placements
            .iter()
            .filter(|p| !p.is_floating)
            .count(),
        3
    );
    tree.add_window(40, "D".into(), "app".into(), Rect::default(), false, None);
    tree.set_focus(40);
    assert!(tree.toggle_floating(true, &cfg));
    let plan4 = tree.compute_layout(&cfg);
    assert_eq!(plan4.placements.len(), 4);
    assert_eq!(
        plan4.placements.iter().filter(|p| !p.is_floating).count(),
        3
    );
    assert_eq!(plan4.placements.iter().filter(|p| p.is_floating).count(), 1);
}

#[test]
fn bsp_three_windows_remove_and_move_workspace_preserves_siblings() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(30, "C".into(), "app".into(), Rect::default(), false, None);

    assert!(tree.move_window_to_workspace(30, "2", false));
    let plan = tree.compute_layout(&cfg);
    assert_eq!(plan.placements.len(), 2);
    let a = plan.placements.iter().find(|p| p.hwnd == 10).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 20).unwrap().rect;
    assert_eq!(a.left, 8);
    assert_eq!(b.right, 1912);
    assert_eq!(b.left - a.right, cfg.inner_gap);

    // Move 30 back to workspace "1" and remove it; 10 and 20 must remain tiled 50/50.
    assert!(tree.move_window_to_workspace(30, "1", true));
    assert!(tree.remove_window(30));
    let plan2 = tree.compute_layout(&cfg);
    assert_eq!(plan2.placements.len(), 2);
    let a2 = plan2.placements.iter().find(|p| p.hwnd == 10).unwrap().rect;
    let b2 = plan2.placements.iter().find(|p| p.hwnd == 20).unwrap().rect;
    assert_eq!(a2.left, 8);
    assert_eq!(b2.right, 1912);
    assert_eq!(b2.left - a2.right, cfg.inner_gap);
}

#[test]
fn bsp_deep_mixed_splits_resize_swap_and_remove_every_position() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    tree.toggle_tiling_dir();
    tree.add_window(30, "C".into(), "app".into(), Rect::default(), false, None);
    tree.toggle_tiling_dir();
    tree.add_window(40, "D".into(), "app".into(), Rect::default(), false, None);
    assert_eq!(tree.compute_layout(&cfg).placements.len(), 4);

    tree.set_focus(40);
    assert!(tree.resize_focused(-5.0, 0.0));
    assert!(tree.resize_focused(0.0, 5.0));
    assert!(tree.move_direction(Direction::Left, &cfg));

    // Remove deep leaf 30, then 20, then 40; remaining windows must never vanish.
    assert!(tree.remove_window(30));
    assert_eq!(tree.compute_layout(&cfg).placements.len(), 3);
    assert!(tree.remove_window(20));
    assert_eq!(tree.compute_layout(&cfg).placements.len(), 2);
    assert!(tree.remove_window(40));
    let last = tree.compute_layout(&cfg).placements;
    assert_eq!(last.len(), 1);
    assert_eq!(last[0].hwnd, 10);
    assert_eq!(last[0].rect.left, 8);
    assert_eq!(last[0].rect.right, 1912);
}

#[test]
fn multiple_floating_windows_cycle_focus_and_workspace_isolation() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "T1".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "T2".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(30, "F1".into(), "app".into(), Rect::default(), true, None);
    tree.add_window(40, "F2".into(), "app".into(), Rect::default(), true, None);

    let mut seen = Vec::new();
    for _ in 0..4 {
        let cur = tree.focused_hwnd.unwrap();
        if !seen.contains(&cur) {
            seen.push(cur);
        }
        assert!(tree.cycle_focus());
    }
    assert_eq!(seen.len(), 4);

    assert!(tree.focus_workspace("2"));
    let hide_plan = tree.compute_layout(&cfg);
    for h in [10, 20, 30, 40] {
        assert!(hide_plan.hide_hwnds.contains(&h));
    }
    assert!(tree.focus_workspace("1"));
    let show_plan = tree.compute_layout(&cfg);
    for h in [10, 20, 30, 40] {
        assert!(show_plan.show_hwnds.contains(&h));
    }
}

#[test]
fn set_tiling_and_toggle_floating_edge_modes() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.update_title(10, "B".into()));
    assert!(!tree.update_title(10, "B".into()));

    assert!(tree.toggle_fullscreen());
    assert!(!tree.toggle_floating(true, &cfg));
    assert!(tree.set_tiling());
    assert_eq!(tree.windows[&10].mode, WindowMode::Tiling);

    assert!(tree.set_minimized(10, true));
    assert_eq!(tree.focused_hwnd, None);
    assert!(!tree.set_focus(10));
    tree.focused_hwnd = Some(10);
    assert!(!tree.toggle_floating(true, &cfg));
    assert!(tree.set_tiling());
    assert_eq!(tree.windows[&10].mode, WindowMode::Tiling);

    // Non-keep-alive workspace "9" is pruned when empty and undisplayed; keep-alive "1" remains.
    tree.add_window(
        20,
        "D".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("9"),
    );
    tree.workspaces.get_mut("9").unwrap().keep_alive = false;
    assert!(tree.focus_workspace("1"));
    assert!(tree.remove_window(20));
    assert!(!tree.workspaces.contains_key("9"));
    assert!(tree.remove_window(10));
    assert!(tree.workspaces.contains_key("1"));
}

#[test]
fn add_window_on_hidden_workspace_preserves_focus() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    assert!(tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None));
    assert_eq!(tree.focused_hwnd, Some(10));
    assert!(tree.add_window(
        20,
        "B".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("5")
    ));
    assert_eq!(tree.focused_hwnd, Some(10));
}

#[test]
fn notification_marks_unfocused_workspace_once_and_focus_clears_it() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(
        20,
        "B".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("5"),
    );
    assert_eq!(tree.focused_hwnd, Some(10));

    // Focused workspace and focused window never get a notification.
    assert!(!tree.mark_window_notification(10));
    assert!(!tree.workspaces["1"].has_notification);

    // Unfocused workspace is marked once, then reports no further transition.
    assert!(tree.mark_window_notification(20));
    assert!(tree.workspaces["5"].has_notification);
    assert!(!tree.mark_window_notification(20));

    // Switching to the workspace clears the flag.
    assert!(tree.focus_workspace("5"));
    assert!(!tree.workspaces["5"].has_notification);
}

#[test]
fn set_focus_and_cycle_focus_skip_minimized_windows() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.set_minimized(20, true));
    assert_eq!(tree.focused_hwnd, Some(10));
    assert!(!tree.set_focus(20));
    assert_eq!(tree.focused_hwnd, Some(10));
    assert!(!tree.cycle_focus());
    assert_eq!(tree.focused_hwnd, Some(10));
}
