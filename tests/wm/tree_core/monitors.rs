use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{
    desk_name, is_desk_name, resolve_monitor_target, Direction, MonitorRect, Rect, WindowMode,
    WmTree,
};

use super::{dual_monitors, mon_1080, pinned_dual_monitor_cfg};

#[test]
fn dpi_scales_gaps_on_secondary_monitor() {
    let cfg = WmConfig::default();
    let mons = dual_monitors();
    let tree = WmTree::new(mons.clone(), &cfg);
    let area = tree.usable_area(&mons[1], &cfg);
    // 120 DPI = 1.25x -> outer_top 46 * 1.25 = 57.5 -> 58, inner 8 * 1.25 = 10
    assert_eq!(area.top, 58);
    assert_eq!(area.left, 1920 + 10);
    assert_eq!(tree.scaled_inner_gap(&mons[1], &cfg), 10);
}

#[test]
fn add_window_without_rule_uses_focused_workspace_not_monitor_rect() {
    let cfg = pinned_dual_monitor_cfg();
    // Secondary monitor sits at negative x coordinates, left of the primary.
    let secondary = MonitorRect {
        id: "\\\\.\\DISPLAY2".into(),
        device_name: "\\\\.\\DISPLAY2".into(),
        rect: Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: false,
    };
    let mut tree = WmTree::new(vec![mon_1080(), secondary], &cfg);
    assert!(tree.focus_workspace("2"));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));
    assert_eq!(
        tree.displayed_ws.get("\\\\.\\DISPLAY1").map(String::as_str),
        Some("5")
    );

    // Even when window rect lies inside the primary monitor, S13 places it on focused WS "2".
    let primary_rect = Rect {
        left: 100,
        top: 100,
        right: 500,
        bottom: 500,
    };
    assert!(tree.add_window(7, "P".into(), "app".into(), primary_rect, false, None));
    assert!(
        tree.workspaces
            .get("2")
            .and_then(|ws| ws.root.as_ref())
            .is_some_and(|r| r.contains(7)),
        "window should be placed on focused WS 2"
    );
    assert!(
        !tree
            .workspaces
            .get("5")
            .and_then(|ws| ws.root.as_ref())
            .is_some_and(|r| r.contains(7)),
        "window must not follow rect to primary monitor's WS 5"
    );
}

#[test]
fn desktop_toggle_saves_and_restores_dual_monitors() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    tree.focus_workspace("3");
    assert!(tree.toggle_desktop());
    assert!(is_desk_name(&desk_name(0)));
    assert!(tree.displayed_ws.values().all(|wn| is_desk_name(wn)));

    assert!(tree.toggle_desktop());
    assert_eq!(
        tree.displayed_ws.get("\\\\.\\DISPLAY1").map(String::as_str),
        Some("3")
    );
}

#[test]
fn resolve_monitor_target_variants_and_fallback() {
    let mons = dual_monitors();
    assert_eq!(
        resolve_monitor_target("primary", &mons).as_deref(),
        Some("\\\\.\\DISPLAY1")
    );
    assert_eq!(
        resolve_monitor_target("secondary", &mons).as_deref(),
        Some("\\\\.\\DISPLAY2")
    );
    assert_eq!(
        resolve_monitor_target("1", &mons).as_deref(),
        Some("\\\\.\\DISPLAY2")
    );
    assert_eq!(
        resolve_monitor_target("DISPLAY2", &mons).as_deref(),
        Some("\\\\.\\DISPLAY2")
    );
    assert_eq!(
        resolve_monitor_target("\\\\.\\DISPLAY2", &mons).as_deref(),
        Some("\\\\.\\DISPLAY2")
    );
    assert_eq!(
        resolve_monitor_target("nonexistent", &mons).as_deref(),
        Some("\\\\.\\DISPLAY1")
    );
    // Single monitor: secondary falls back cleanly to primary.
    assert_eq!(
        resolve_monitor_target("secondary", &[mon_1080()]).as_deref(),
        Some("\\\\.\\DISPLAY1")
    );
}

#[test]
fn workspace_monitors_assigns_1_to_4_secondary_and_5_6_primary() {
    let mut cfg = pinned_dual_monitor_cfg();
    cfg.normalize();

    let tree = WmTree::new(dual_monitors(), &cfg);
    // No synthetic workspace "7" created.
    assert_eq!(tree.workspaces.len(), 6);
    assert!(!tree.workspaces.contains_key("7"));
    for ws in ["1", "2", "3", "4"] {
        assert_eq!(tree.workspaces[ws].monitor_id, "\\\\.\\DISPLAY2");
    }
    for ws in ["5", "6"] {
        assert_eq!(tree.workspaces[ws].monitor_id, "\\\\.\\DISPLAY1");
    }
    assert_eq!(
        tree.displayed_ws.get("\\\\.\\DISPLAY2").map(String::as_str),
        Some("1")
    );
    assert_eq!(
        tree.displayed_ws.get("\\\\.\\DISPLAY1").map(String::as_str),
        Some("5")
    );
}

#[test]
fn cross_monitor_move_and_hot_update_config() {
    let mut cfg = pinned_dual_monitor_cfg();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    tree.focus_workspace("2");
    tree.add_window(
        77,
        "App".into(),
        "notepad".into(),
        Rect::default(),
        false,
        Some("2"),
    );
    let r_sec = tree
        .compute_layout(&cfg)
        .placements
        .into_iter()
        .find(|p| p.hwnd == 77)
        .unwrap()
        .rect;
    assert!(r_sec.left >= 1920);

    // Move window 77 to workspace 5 (primary).
    assert!(tree.move_window_to_workspace(77, "5", true));
    let r_pri = tree
        .compute_layout(&cfg)
        .placements
        .into_iter()
        .find(|p| p.hwnd == 77)
        .unwrap()
        .rect;
    assert!(r_pri.left >= 0 && r_pri.right <= 1920);

    // Move back to workspace 2 (secondary).
    assert!(tree.move_window_to_workspace(77, "2", true));
    assert_eq!(tree.workspaces["2"].monitor_id, "\\\\.\\DISPLAY2");

    // Flip binding live via update_config: workspace 2 -> primary.
    cfg.workspace_monitors.insert("2".into(), "primary".into());
    tree.update_config(&cfg);
    assert_eq!(tree.workspaces["2"].monitor_id, "\\\\.\\DISPLAY1");
}

#[test]
fn config_normalizes_workspace_monitors_and_unpinned_dual_monitor() {
    let mut cfg = WmConfig::default();
    cfg.workspace_monitors
        .insert(" 8 ".into(), " secondary ".into());
    cfg.workspace_monitors.insert("".into(), "primary".into());
    cfg.normalize();
    assert_eq!(
        cfg.workspace_monitors.get("8").map(String::as_str),
        Some("secondary")
    );
    assert!(cfg.workspaces.iter().any(|w| w == "8"));

    // Unpinned dual monitor reuses an existing keep-alive workspace instead of creating "7".
    let default_cfg = WmConfig::default();
    let tree = WmTree::new(dual_monitors(), &default_cfg);
    assert_eq!(tree.workspaces.len(), 6);
    assert!(!tree.workspaces.contains_key("7"));
}

#[test]
fn focus_direction_from_floating_jumps_to_tiled_and_respects_monitor_neighbor() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(30, "C".into(), "app".into(), Rect::default(), false, None);
    tree.set_focus(30);
    assert!(tree.toggle_floating(true, &cfg));

    assert!(tree.focus_direction(Direction::Left, &cfg));
    assert_eq!(tree.focused_hwnd, Some(10));

    tree.set_focus(30);
    assert!(tree.focus_direction(Direction::Right, &cfg));
    assert_eq!(tree.focused_hwnd, Some(20));

    // Single monitor: 1 tiled + 1 centered floating (coincident centers) falls back to tiled.
    let mut single_tree = WmTree::new(vec![mon_1080()], &cfg);
    single_tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    single_tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    single_tree.set_focus(20);
    assert!(single_tree.toggle_floating(true, &cfg));
    assert!(single_tree.focus_direction(Direction::Left, &cfg));
    assert_eq!(single_tree.focused_hwnd, Some(10));

    // Dual monitors: monitor neighbor takes precedence over center-overlap fallback.
    let mut dual_tree = WmTree::new(dual_monitors(), &cfg);
    dual_tree.focus_workspace("1");
    dual_tree.add_window(
        10,
        "A".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );
    dual_tree.add_window(
        20,
        "B".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );
    dual_tree.set_focus(20);
    assert!(dual_tree.toggle_floating(true, &cfg));
    assert!(dual_tree.focus_direction(Direction::Right, &cfg));
    assert_eq!(dual_tree.focused_monitor_idx, 1);

    // Focusing back on floating 20 and pressing Left (no monitor left) falls back to 10.
    dual_tree.set_focus(20);
    assert!(dual_tree.focus_direction(Direction::Left, &cfg));
    assert_eq!(dual_tree.focused_hwnd, Some(10));
}

#[test]
fn move_fullscreen_floating_window_preserves_container_and_recenters_monitor() {
    let mut cfg = WmConfig::default();
    cfg.workspace_monitors.insert("1".into(), "primary".into());
    cfg.workspace_monitors
        .insert("2".into(), "secondary".into());
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    tree.focus_workspace("1");
    tree.add_window(
        10,
        "A".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );
    tree.add_window(
        20,
        "B".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );
    tree.set_focus(20);
    assert!(tree.toggle_floating(true, &cfg));
    assert!(tree.toggle_fullscreen());
    assert!(tree.move_window_to_workspace(20, "2", true));
    assert!(tree.workspaces["2"].floating_order.contains(&20));
    assert!(tree.workspaces["2"]
        .root
        .as_ref()
        .is_none_or(|r| !r.contains(20)));

    assert!(tree.toggle_fullscreen());
    match tree.windows[&20].mode {
        WindowMode::Floating(r) => assert!(r.left >= 1920 && r.right <= 3840),
        other => panic!("expected Floating on secondary monitor, got {other:?}"),
    }
}

#[test]
fn toggle_desktop_with_window_opened_on_desk_and_partial_switch() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    let m1 = "\\\\.\\DISPLAY1";
    let m2 = "\\\\.\\DISPLAY2";
    tree.workspaces.get_mut("1").unwrap().monitor_id = m1.into();
    tree.workspaces.get_mut("2").unwrap().monitor_id = m1.into();
    tree.workspaces.get_mut("3").unwrap().monitor_id = m2.into();
    tree.displayed_ws.insert(m1.into(), "1".into());
    tree.displayed_ws.insert(m2.into(), "3".into());

    assert!(tree.toggle_desktop());
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));

    // Opening a window on "0" immediately exits Desk across all monitors.
    tree.add_window(
        99,
        "Temp".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("0"),
    );
    assert_eq!(tree.displayed_ws.get(m1).map(String::as_str), Some("1"));
    assert_eq!(tree.displayed_ws.get(m2).map(String::as_str), Some("3"));
    assert_eq!(tree.windows[&99].workspace_id, "1");
    assert!(!tree.workspaces.contains_key("0"));
    assert!(!tree.workspaces.contains_key("0-2"));

    // Re-enter Desk, switch m1 to "2" (partial switch), then toggle again:
    // save "2" for m1 while preserving m2's saved "3".
    assert!(tree.toggle_desktop());
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));
    assert!(tree.focus_workspace("2"));
    assert!(tree.toggle_desktop());
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));
    assert_eq!(
        tree.desktop_toggle.workspaces.get(m1).map(String::as_str),
        Some("2")
    );
    assert_eq!(
        tree.desktop_toggle.workspaces.get(m2).map(String::as_str),
        Some("3")
    );
    assert!(tree.workspaces.contains_key("0"));

    // Restore brings m1 -> "2", m2 -> "3" and drops empty "0".
    assert!(tree.toggle_desktop());
    assert_eq!(tree.displayed_ws.get(m1).map(String::as_str), Some("2"));
    assert_eq!(tree.displayed_ws.get(m2).map(String::as_str), Some("3"));
    assert!(!tree.workspaces.contains_key("0"));
}

#[test]
fn sync_monitors_hotplug_disconnect_and_reconnect_preserves_windows_and_pins() {
    let cfg = pinned_dual_monitor_cfg();
    let mons = dual_monitors();
    let mut tree = WmTree::new(mons.clone(), &cfg);
    tree.add_window(
        10,
        "Sec".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );
    tree.add_window(
        20,
        "Pri".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("5"),
    );

    // Disconnect secondary -> all workspaces & windows fall back safely to primary.
    tree.sync_monitors(vec![mons[0].clone()]);
    assert_eq!(tree.workspaces["1"].monitor_id, "\\\\.\\DISPLAY1");
    assert_eq!(tree.workspaces["5"].monitor_id, "\\\\.\\DISPLAY1");
    assert!(tree.windows.contains_key(&10) && tree.windows.contains_key(&20));

    // Reconnect secondary -> pinned 1..4 return to secondary.
    tree.sync_monitors(mons);
    for ws in ["1", "2", "3", "4"] {
        assert_eq!(tree.workspaces[ws].monitor_id, "\\\\.\\DISPLAY2");
    }
    for ws in ["5", "6"] {
        assert_eq!(tree.workspaces[ws].monitor_id, "\\\\.\\DISPLAY1");
    }
    assert!(tree.windows.contains_key(&10) && tree.windows.contains_key(&20));
}

#[test]
fn vertical_dual_monitor_focus_move_and_move_workspace_direction() {
    let cfg = WmConfig::default();
    let mons = vec![
        MonitorRect {
            id: "\\\\.\\DISPLAY2".into(),
            device_name: "\\\\.\\DISPLAY2".into(),
            rect: Rect {
                left: -1080,
                top: -1080,
                right: 840,
                bottom: 0,
            },
            dpi: 96.0,
            is_primary: false,
        },
        MonitorRect {
            id: "\\\\.\\DISPLAY1".into(),
            device_name: "\\\\.\\DISPLAY1".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1366,
                bottom: 768,
            },
            dpi: 96.0,
            is_primary: true,
        },
    ];
    let mut tree = WmTree::new(mons, &cfg);
    let top_ws = tree.displayed_ws["\\\\.\\DISPLAY2"].clone();
    let bot_ws = tree.displayed_ws["\\\\.\\DISPLAY1"].clone();

    tree.add_window(
        10,
        "Top".into(),
        "app".into(),
        Rect::default(),
        false,
        Some(&top_ws),
    );
    tree.add_window(
        20,
        "TopFloat".into(),
        "app".into(),
        Rect {
            left: -500,
            top: -800,
            right: -100,
            bottom: -400,
        },
        true,
        Some(&top_ws),
    );
    tree.add_window(
        30,
        "Bot".into(),
        "app".into(),
        Rect::default(),
        false,
        Some(&bot_ws),
    );

    tree.set_focus(10);
    assert!(tree.focus_direction(Direction::Down, &cfg));
    assert_eq!(tree.focused_monitor().unwrap().id, "\\\\.\\DISPLAY1");

    assert!(tree.focus_direction(Direction::Up, &cfg));
    assert_eq!(tree.focused_monitor().unwrap().id, "\\\\.\\DISPLAY2");

    // Move workspace downward swaps DISPLAY2 <-> DISPLAY1 and recenters floating 20 onto DISPLAY1.
    assert!(tree.move_workspace_direction(Direction::Down));
    assert_eq!(tree.displayed_ws["\\\\.\\DISPLAY1"], top_ws);
    assert_eq!(tree.displayed_ws["\\\\.\\DISPLAY2"], bot_ws);
    match tree.windows[&20].mode {
        WindowMode::Floating(r) => {
            assert!(r.left >= 0 && r.top >= 0 && r.right <= 1366 && r.bottom <= 768)
        }
        other => panic!("expected Floating on DISPLAY1, got {other:?}"),
    }

    // Move tiled window 30 down across monitors.
    tree.set_focus(30);
    assert!(tree.move_direction(Direction::Down, &cfg));
    assert_eq!(tree.windows[&30].workspace_id, top_ws);
}

#[test]
fn sync_monitors_reconciles_focus_when_secondary_unplugged() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    let ws2 = tree.displayed_ws.get("\\\\.\\DISPLAY2").unwrap().clone();
    tree.add_window(
        10,
        "Secondary".into(),
        "app".into(),
        Rect::default(),
        true,
        Some(&ws2),
    );
    assert_eq!(tree.focused_hwnd, Some(10));

    // Unplug DISPLAY2: ws2 becomes hidden on DISPLAY1, so focus must not remain on 10.
    tree.sync_monitors(vec![mon_1080()]);
    assert_ne!(tree.focused_hwnd, Some(10));
}

#[test]
fn monitor_idx_for_drop_prefers_negative_coordinate_secondary_monitor() {
    let cfg = WmConfig::default();
    let secondary = MonitorRect {
        id: "\\\\.\\DISPLAY2".into(),
        device_name: "\\\\.\\DISPLAY2".into(),
        rect: Rect {
            left: -1920,
            top: 0,
            right: 0,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: false,
    };
    let tree = WmTree::new(vec![mon_1080(), secondary], &cfg);
    let rect = Rect {
        left: -700,
        top: 300,
        right: -300,
        bottom: 600,
    };
    assert_eq!(tree.monitor_idx_for_drop(rect), Some(1));
}

#[test]
fn monitor_idx_for_drop_falls_back_to_nearest_outside_monitors() {
    let cfg = WmConfig::default();
    let tree = WmTree::new(dual_monitors(), &cfg);
    let left_outside = Rect {
        left: -400,
        top: 100,
        right: -200,
        bottom: 300,
    };
    assert_eq!(tree.monitor_idx_for_drop(left_outside), Some(0));
    let right_outside = Rect {
        left: 4000,
        top: 100,
        right: 4200,
        bottom: 300,
    };
    assert_eq!(tree.monitor_idx_for_drop(right_outside), Some(1));
}

#[test]
fn relocate_tiled_window_to_drop_monitor_switches_displayed_workspace() {
    let cfg = pinned_dual_monitor_cfg();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    assert!(tree.add_window(
        10,
        "A".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("5"),
    ));
    let secondary_ws = tree.displayed_ws["\\\\.\\DISPLAY2"].clone();
    assert_eq!(tree.windows[&10].workspace_id, "5");

    let dropped = Rect {
        left: 2200,
        top: 200,
        right: 2800,
        bottom: 600,
    };
    assert!(tree.relocate_window_to_drop_monitor(10, dropped));
    assert_eq!(tree.windows[&10].workspace_id, secondary_ws);
    assert_eq!(tree.workspaces[&secondary_ws].monitor_id, "\\\\.\\DISPLAY2");
}

#[test]
fn relocate_window_to_drop_monitor_rejects_same_workspace() {
    let cfg = pinned_dual_monitor_cfg();
    let mut tree = WmTree::new(dual_monitors(), &cfg);
    assert!(tree.add_window(
        10,
        "A".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    ));
    let dropped = Rect {
        left: 2200,
        top: 200,
        right: 2800,
        bottom: 600,
    };
    assert!(!tree.relocate_window_to_drop_monitor(10, dropped));
    assert_eq!(tree.windows[&10].workspace_id, "1");
}
