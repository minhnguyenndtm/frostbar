use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{
    is_desk_name, Direction, MonitorRect, Rect, SplitDir, WindowMode, WmTree,
};
use frostbar::wm::WmCommand;

fn monitors_negative_mixed_dpi() -> Vec<MonitorRect> {
    vec![
        MonitorRect {
            id: "\\\\.\\DISPLAY1".into(),
            device_name: "\\\\.\\DISPLAY1".into(),
            rect: Rect {
                left: -1080,
                top: 0,
                right: 0,
                bottom: 1920,
            },
            dpi: 144.0,
            is_primary: false,
        },
        MonitorRect {
            id: "\\\\.\\DISPLAY2".into(),
            device_name: "\\\\.\\DISPLAY2".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96.0,
            is_primary: true,
        },
    ]
}

fn window(tree: &mut WmTree, hwnd: isize, workspace: &str, floating: bool, rect: Rect) {
    assert!(tree.add_window(
        hwnd,
        format!("Window {hwnd}"),
        "app.exe".into(),
        rect,
        floating,
        Some(workspace),
    ));
}

#[test]
fn mixed_dpi_negative_monitor_keeps_layout_inside_monitor_coordinates() {
    let cfg = WmConfig::default();
    let monitors = monitors_negative_mixed_dpi();
    let mut tree = WmTree::new(monitors.clone(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "1", false, Rect::default());

    let plan = tree.compute_layout(&cfg);
    let first = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let second = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    assert_eq!(first.monitor_dpi, 144.0);
    assert!(first.rect.left < 0 && first.rect.right <= 0);
    assert_eq!(first.rect.left, -1068);
    assert_eq!(first.rect.top, 69);
    assert_eq!(second.rect.right, -12);
    assert_eq!(second.rect.bottom, 1908);

    let primary = monitors.iter().find(|m| m.is_primary).unwrap();
    let primary_area = tree.usable_area(primary, &cfg);
    assert_eq!(primary_area.left, 8);
    assert_eq!(primary_area.top, 46);
    assert_eq!(tree.scaled_inner_gap(primary, &cfg), 8);
    let high_dpi = monitors.iter().find(|m| !m.is_primary).unwrap();
    assert_eq!(tree.usable_area(high_dpi, &cfg).left, -1068);
    assert_eq!(tree.usable_area(high_dpi, &cfg).top, 69);
    assert_eq!(tree.scaled_inner_gap(high_dpi, &cfg), 12);
}

#[test]
fn bsp_deep_reflow_removal_swap_and_minimize_restore_layout() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    for id in 10..15 {
        window(&mut tree, id, "1", false, Rect::default());
    }
    tree.set_focus(14);
    assert!(tree.move_direction(Direction::Left, &cfg));
    assert!(tree.swap_master());
    assert!(tree.balance_tree());

    let root = tree.workspaces["1"].root.as_ref().unwrap();
    let mut leaves = Vec::new();
    root.collect_leaves(&mut leaves);
    assert_eq!(leaves.len(), 5);
    assert!(leaves.contains(&14));

    assert!(tree.set_min_size(10, 480, 700));
    assert!(tree.set_min_size(11, 500, 680));
    assert!(tree.set_min_size(12, 480, 700));
    let before = tree.compute_layout(&cfg);
    assert_eq!(before.placements.len(), 5);
    assert!(before.placements.iter().all(|p| p.rect.left < 0));

    assert!(tree.set_minimized(12, true));
    let minimized = tree.compute_layout(&cfg);
    assert_eq!(minimized.placements.len(), 5);
    let visible: Vec<_> = minimized.placements.iter().filter(|p| p.visible).collect();
    assert_eq!(visible.len(), 4);
    assert!(minimized
        .placements
        .iter()
        .any(|p| p.hwnd == 12 && p.is_minimized));
    assert!(tree.set_minimized(12, false));

    assert!(tree.remove_window(13));
    let after_close = tree.compute_layout(&cfg);
    assert_eq!(after_close.placements.len(), 4);
    assert!(after_close.placements.iter().all(|p| p.rect.left < 0));
}

#[test]
fn layout_filtered_collapses_minimized_leaf_and_inner_gap() {
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &WmConfig::default());
    for id in [1, 2, 3] {
        window(&mut tree, id, "1", false, Rect::default());
    }
    let area = Rect {
        left: -1000,
        top: 0,
        right: 0,
        bottom: 900,
    };
    let root = tree.workspaces["1"].root.as_ref().unwrap();
    let mut full = Vec::new();
    root.layout_filtered(area, 8, &|_| true, &mut full);
    assert_eq!(full.len(), 3);

    assert!(tree.set_minimized(2, true));
    let root = tree.workspaces["1"].root.as_ref().unwrap();
    let mut filtered = Vec::new();
    root.layout_filtered(area, 8, &|hwnd| hwnd != 2, &mut filtered);
    assert_eq!(filtered.len(), 2);
    let mut by_id = filtered;
    by_id.sort_by_key(|(hwnd, _)| *hwnd);
    assert_eq!(by_id[0].1.top, by_id[1].1.top);
    assert_eq!(by_id[0].1.width() + by_id[1].1.width() + 8, area.width());
}

#[test]
fn floating_fullscreen_cross_monitor_move_recenters_and_restores() {
    let mut cfg = WmConfig::default();
    cfg.workspace_monitors
        .insert("1".into(), "secondary".into());
    cfg.workspace_monitors.insert("2".into(), "primary".into());
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(
        &mut tree,
        1,
        "1",
        true,
        Rect {
            left: -900,
            top: 100,
            right: -500,
            bottom: 500,
        },
    );
    assert!(tree.set_focus(1));
    assert!(tree.toggle_fullscreen());
    assert!(tree.move_window_to_workspace(1, "2", true));
    let fullscreen = tree.compute_layout(&cfg);
    let placement = fullscreen.placements.iter().find(|p| p.hwnd == 1).unwrap();
    assert!(placement.is_fullscreen);
    assert_eq!(placement.rect.left, 0);
    assert_eq!(placement.rect.right, 1920);
    assert_eq!(placement.monitor_dpi, 96.0);

    assert!(tree.toggle_fullscreen());
    match tree.windows[&1].mode {
        WindowMode::Floating(rect) => {
            assert!(rect.left >= 0 && rect.top >= 0);
            assert_eq!(rect.width(), 400);
            assert_eq!(rect.height(), 400);
            assert!(rect.right <= 1920 && rect.bottom <= 1080);
        }
        mode => panic!("expected floating mode after fullscreen restore, got {mode:?}"),
    }
}

#[test]
fn desktop_double_toggle_restores_and_new_window_survives_on_desk() {
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &WmConfig::default());
    let before = tree.displayed_ws.clone();
    window(&mut tree, 10, "1", false, Rect::default());
    assert!(tree.toggle_desktop());
    let desk_ws = tree.focused_workspace_name().unwrap();
    assert!(desk_ws.starts_with('0'));
    window(&mut tree, 20, &desk_ws, false, Rect::default());

    assert_eq!(tree.displayed_ws, before);
    assert_eq!(tree.displayed_ws["\\\\.\\DISPLAY2"], "2");
    assert!(tree.windows.contains_key(&10));
    assert!(tree.windows.contains_key(&20));
    assert_ne!(tree.windows[&20].workspace_id, desk_ws);
    assert_eq!(tree.windows[&20].workspace_id, "2");
    assert!(!tree.workspaces.contains_key(&desk_ws));
    assert_eq!(tree.focused_hwnd, Some(20));
    assert_eq!(tree.windows[&20].mode, WindowMode::Tiling);
}

#[test]
fn natural_workspace_order_is_numeric_then_lexical() {
    let cfg = WmConfig {
        workspaces: vec!["1".into(), "2".into(), "10".into(), "a".into()],
        ..WmConfig::default()
    };
    let monitor = MonitorRect {
        id: "\\\\.\\DISPLAY1".into(),
        device_name: "\\\\.\\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    };
    let tree = WmTree::new(vec![monitor], &cfg);
    let state = tree.to_wm_state();
    let names: Vec<&str> = state.monitors[0]
        .workspaces
        .iter()
        .map(|w| w.name.as_str())
        .collect();
    assert_eq!(names, vec!["1", "2", "10", "a"]);
}

#[test]
fn fullscreen_toggle_is_blocked_while_minimized() {
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &WmConfig::default());
    window(&mut tree, 1, "1", false, Rect::default());
    assert!(tree.set_minimized(1, true));
    assert!(!tree.toggle_fullscreen());
    assert_eq!(tree.windows[&1].mode, WindowMode::Minimized);
}

#[test]
fn mixed_dpi_water_filling_respects_minimum_widths_and_reflow() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    for id in [1, 2, 3] {
        window(&mut tree, id, "1", false, Rect::default());
        assert!(tree.set_min_size(id, if id == 2 { 400 } else { 200 }, 300));
    }
    let plan = tree.compute_layout(&cfg);
    let mut tiled: Vec<_> = plan.placements.iter().collect();
    tiled.sort_by_key(|p| p.rect.left);
    assert_eq!(tiled.len(), 3);
    assert!(tiled.iter().all(|p| !p.is_floating));
    assert_eq!(tiled[0].rect.width(), 316);
    assert_eq!(tiled[1].rect.width(), 400);
    assert_eq!(tiled[2].rect.width(), 316);
    assert_eq!(tiled[1].rect.left - tiled[0].rect.right, 12);
    assert_eq!(tiled[2].rect.left - tiled[1].rect.right, 12);

    assert!(tree.remove_window(2));
    let recovered = tree.compute_layout(&cfg);
    assert_eq!(recovered.placements.len(), 2);
    assert!(recovered.placements.iter().all(|p| !p.is_floating));
    let mut widths: Vec<i32> = recovered
        .placements
        .iter()
        .map(|p| p.rect.width())
        .collect();
    widths.sort_unstable();
    assert_eq!(widths, vec![522, 522]);
}

#[test]
fn split_direction_flip_reflows_existing_tree() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    tree.toggle_tiling_dir();
    window(&mut tree, 2, "1", false, Rect::default());
    let plan = tree.compute_layout(&cfg);
    let first = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let second = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    assert_eq!(first.rect.left, second.rect.left);
    assert!(second.rect.top > first.rect.bottom);
    assert_eq!(tree.tiling_direction, SplitDir::Vertical);
}

#[test]
fn new_window_without_override_exits_desk_all_monitors_to_saved_workspace() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    let (mon1, mon2) = ("\\\\.\\DISPLAY1", "\\\\.\\DISPLAY2");
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "2", false, Rect::default());
    let mon1_rect = tree.monitors[0].rect;

    assert!(tree.toggle_desktop());
    assert_eq!(tree.displayed_ws.get(mon1).map(String::as_str), Some("0"));
    assert_eq!(tree.displayed_ws.get(mon2).map(String::as_str), Some("0-2"));

    assert!(tree.add_window(
        3,
        "Window 3".into(),
        "app.exe".into(),
        mon1_rect,
        false,
        None,
    ));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.displayed_ws.get(mon1).map(String::as_str), Some("1"));
    assert_eq!(tree.displayed_ws.get(mon2).map(String::as_str), Some("2"));
    assert_eq!(tree.windows[&3].workspace_id, "1");
    assert_eq!(tree.focused_hwnd, Some(3));
    assert!(tree.workspaces.keys().all(|name| !is_desk_name(name)));
}

#[test]
fn new_window_with_real_workspace_rule_exits_desk_and_focuses_target() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "2", false, Rect::default());
    let mon1_rect = tree.monitors[0].rect;

    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert!(tree.add_window(
        4,
        "Window 4".into(),
        "app.exe".into(),
        mon1_rect,
        false,
        Some("3"),
    ));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.windows[&4].workspace_id, "3");
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("3"));
    assert_eq!(tree.focused_hwnd, Some(4));
    assert!(tree.workspaces.keys().all(|name| !is_desk_name(name)));
}

#[test]
fn move_window_and_desk_override_cannot_place_windows_on_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    let original_ws = tree.windows[&1].workspace_id.clone();
    let mon1_rect = tree.monitors[0].rect;

    assert!(!tree.move_window_to_workspace(1, "0", false));
    assert!(!tree.move_window_to_workspace(1, "0-2", true));
    assert_eq!(tree.windows[&1].workspace_id, original_ws);
    assert!(!tree.workspaces.contains_key("0"));
    assert!(!tree.workspaces.contains_key("0-2"));

    assert!(tree.toggle_desktop());
    assert!(tree.add_window(
        5,
        "Window 5".into(),
        "app.exe".into(),
        mon1_rect,
        false,
        Some("0-2"),
    ));
    let placed_ws = &tree.windows[&5].workspace_id;
    assert!(!is_desk_name(placed_ws));
    assert_eq!(placed_ws, "1");
    assert!(!tree.any_monitor_on_desk());
}

#[test]
fn set_focus_from_desk_exits_all_monitors_and_scratchpad_still_works_on_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    let (mon1, mon2) = ("\\\\.\\DISPLAY1", "\\\\.\\DISPLAY2");
    window(&mut tree, 11, "1", false, Rect::default());
    window(&mut tree, 10, "1", false, Rect::default());
    assert!(tree.move_to_scratchpad(10));

    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert!(tree.toggle_scratchpad());
    assert!(tree.scratchpad_visible);
    assert!(tree.any_monitor_on_desk());
    assert!(tree.toggle_scratchpad());
    assert!(!tree.scratchpad_visible);
    assert!(tree.any_monitor_on_desk());

    assert!(tree.set_focus(11));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.displayed_ws.get(mon1).map(String::as_str), Some("1"));
    assert_eq!(tree.displayed_ws.get(mon2).map(String::as_str), Some("2"));
    assert_eq!(tree.focused_hwnd, Some(11));
}

fn placement_rect(tree: &WmTree, cfg: &WmConfig, hwnd: isize) -> Rect {
    tree.compute_layout(cfg)
        .placements
        .into_iter()
        .find(|p| p.hwnd == hwnd)
        .unwrap()
        .rect
}

#[test]
fn move_window_to_workspace_inserts_at_target_last_focused() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "1", false, Rect::default());
    tree.toggle_tiling_dir();
    window(&mut tree, 3, "1", false, Rect::default());
    window(&mut tree, 4, "2", false, Rect::default());
    assert!(tree.set_focus(1));
    assert_eq!(tree.tiling_direction, SplitDir::Vertical);

    assert!(tree.move_window_to_workspace(4, "1", false));
    let r1 = placement_rect(&tree, &cfg, 1);
    let r2 = placement_rect(&tree, &cfg, 2);
    let r3 = placement_rect(&tree, &cfg, 3);
    let r4 = placement_rect(&tree, &cfg, 4);
    assert_eq!(r1.left, r4.left);
    assert_eq!(r1.right, r4.right);
    assert_ne!(r1.top, r4.top);
    assert_eq!(r2.left, r3.left);
    assert_ne!(r2.top, r3.top);
    assert!(r1.right < r2.left);
}

#[test]
fn merge_direction_left_merges_right_column_pane() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "1", false, Rect::default());
    tree.toggle_tiling_dir();
    window(&mut tree, 3, "1", false, Rect::default());
    window(&mut tree, 4, "1", false, Rect::default());
    assert!(tree.set_focus(3));

    assert!(tree.merge_direction(Direction::Left, &cfg));
    let r1 = placement_rect(&tree, &cfg, 1);
    let r2 = placement_rect(&tree, &cfg, 2);
    let r3 = placement_rect(&tree, &cfg, 3);
    let r4 = placement_rect(&tree, &cfg, 4);
    assert_eq!(r1.left, r3.left);
    assert_eq!(r1.right, r3.right);
    assert_ne!(r1.top, r3.top);
    assert_eq!(r2.left, r4.left);
    assert_eq!(r2.right, r4.right);
    assert_ne!(r2.top, r4.top);
    assert!(r1.right < r2.left);
}

#[test]
fn merge_direction_left_promotes_bottom_left_pane_to_edge() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors_negative_mixed_dpi(), &cfg);
    window(&mut tree, 1, "1", false, Rect::default());
    window(&mut tree, 2, "1", false, Rect::default());
    tree.toggle_tiling_dir();
    window(&mut tree, 3, "1", false, Rect::default());
    assert!(tree.set_focus(1));
    window(&mut tree, 4, "1", false, Rect::default());
    assert!(tree.set_focus(4));

    assert!(tree.merge_direction(Direction::Left, &cfg));
    let root = tree.workspaces["1"].root.as_ref().unwrap();
    assert!(root.is_outermost_edge(4, Direction::Left));
    let r4 = placement_rect(&tree, &cfg, 4);
    let r1 = placement_rect(&tree, &cfg, 1);
    assert!(r4.left < r1.left);
    assert!(r4.right < r1.right);
}

#[test]
fn merge_command_parses_direction() {
    assert_eq!(
        WmCommand::parse("merge --direction left"),
        Some(WmCommand::MergeDirection(Direction::Left))
    );
}
