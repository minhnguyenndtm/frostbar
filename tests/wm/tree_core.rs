use frostbar::core::config::{Config, WmConfig};
use frostbar::wm::rules::{evaluate_rules, matches_pattern, RuleAction, WindowMatchInfo};
use frostbar::wm::tree::{
    desk_name, is_desk_name, resolve_monitor_target, BspNode, Direction, LayoutMode, MonitorRect,
    Rect, WindowMode, WmTree,
};
use frostbar::wm::WmCommand;

fn mon_1080() -> MonitorRect {
    MonitorRect {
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
    }
}

fn dual_monitors() -> Vec<MonitorRect> {
    vec![
        mon_1080(),
        MonitorRect {
            id: "\\\\.\\DISPLAY2".into(),
            device_name: "\\\\.\\DISPLAY2".into(),
            rect: Rect {
                left: 1920,
                top: 0,
                right: 3840,
                bottom: 1080,
            },
            dpi: 120.0,
            is_primary: false,
        },
    ]
}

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
fn add_window_without_rule_uses_monitor_rect_not_focused_workspace() {
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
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

    // Window rect lies inside the primary monitor, so it must go to WS "5".
    let primary_rect = Rect {
        left: 100,
        top: 100,
        right: 500,
        bottom: 500,
    };
    assert!(tree.add_window(7, "P".into(), "app".into(), primary_rect, false, None));
    assert!(
        tree.workspaces
            .get("5")
            .and_then(|ws| ws.root.as_ref())
            .is_some_and(|r| r.contains(7)),
        "window should be placed on the primary monitor's WS 5"
    );
    assert!(
        !tree
            .workspaces
            .get("2")
            .and_then(|ws| ws.root.as_ref())
            .is_some_and(|r| r.contains(7)),
        "window must not be placed on focused WS 2"
    );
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
fn rules_match_ignore_floating_and_tiling() {
    let mut cfg = WmConfig::default();
    cfg.extra_ignore_processes.push("MyOverlay.exe".into());
    cfg.extra_floating_processes.push("MyTool*".into());

    assert!(matches_pattern("PowerToys.*", "PowerToys.ColorPickerUI"));
    assert!(!matches_pattern("PowerToys.*", "Notepad"));

    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "frostbar.exe",
                class: "FrostBar",
                title: ""
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "UniKeyNT.exe",
                class: "UniKey",
                title: "UniKey"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "EXCEL.EXE",
                class: "NetUIHWND",
                title: ""
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "EXCEL.EXE",
                class: "XLMAIN",
                title: "Book1"
            },
            &cfg
        ),
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "Taskmgr.exe",
                class: "TaskManagerWindow",
                title: "Task Manager"
            },
            &cfg
        ),
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "MyOverlay",
                class: "Overlay",
                title: ""
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "MyToolAlpha.exe",
                class: "Main",
                title: "Tool"
            },
            &cfg
        ),
        RuleAction::Floating
    );
}

#[test]
fn config_backward_compatible_defaults() {
    let old_json = r#"{"language":"vi","bar_height":32,"glazewm_port":6123}"#;
    let mut cfg: Config = serde_json::from_str(old_json).unwrap();
    cfg.normalize();
    assert_eq!(cfg.language, "vi");
    assert_eq!(cfg.wm.inner_gap, 8);
    assert_eq!(cfg.wm.outer_top, 46);
    assert_eq!(cfg.borders.width, 2);
    assert!(cfg.borders_enabled());

    let legacy_json = r#"{"wm_mode":"glazewm"}"#;
    let legacy_cfg: Config = serde_json::from_str(legacy_json).unwrap();
    assert!(legacy_cfg.borders_enabled());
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
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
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
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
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
fn minimizing_tiled_window_expands_sibling_and_moves_focus() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    assert_eq!(tree.focused_hwnd, Some(20));

    assert!(tree.set_minimized(20, true));
    assert_eq!(tree.focused_hwnd, Some(10));
    let plan = tree.compute_layout(&cfg);
    let a = plan.placements.iter().find(|p| p.hwnd == 10).unwrap();
    let b = plan.placements.iter().find(|p| p.hwnd == 20).unwrap();
    assert!(a.visible);
    assert_eq!(a.rect.left, 8);
    assert_eq!(a.rect.right, 1912);
    assert!(!b.visible);
    assert!(b.is_minimized);

    assert!(tree.set_minimized(20, false));
    let plan2 = tree.compute_layout(&cfg);
    let a2 = plan2.placements.iter().find(|p| p.hwnd == 10).unwrap().rect;
    let b2 = plan2.placements.iter().find(|p| p.hwnd == 20).unwrap().rect;
    assert_eq!(b2.left - a2.right, cfg.inner_gap);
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
fn toggle_fullscreen_ignored_when_minimized() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.set_minimized(10, true));
    assert!(!tree.toggle_fullscreen());
    assert_eq!(tree.windows[&10].mode, WindowMode::Minimized);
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
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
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
fn rules_cover_office_pip_explorer_uwp_and_wildcard_edges() {
    let cfg = WmConfig::default();
    assert!(matches_pattern("*", "anything"));
    assert!(matches_pattern("**", ""));
    assert!(matches_pattern("", ""));
    assert!(!matches_pattern("", "x"));
    assert!(matches_pattern("a*b*c", "AXxxBYyyC"));

    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "WINWORD.EXE",
                class: "OpusApp",
                title: "Doc1"
            },
            &cfg
        ),
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "WINWORD.EXE",
                class: "MSO_BORDEREFFECT",
                title: ""
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "POWERPNT.EXE",
                class: "PPTFrameClass",
                title: "Deck"
            },
            &cfg
        ),
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "POWERPNT.EXE",
                class: "Splash",
                title: ""
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "chrome.exe",
                class: "Chrome_WidgetWin_1",
                title: "Picture in picture"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "firefox.exe",
                class: "MozillaDialogClass",
                title: "Picture-in-Picture"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "PowerToys.CommandPalette.exe",
                class: "WinUIDesktopWin32WindowClass",
                title: "Command Palette"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "explorer.exe",
                class: "#32770",
                title: "Properties"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "explorer.exe",
                class: "OperationStatusWindow",
                title: "Copying"
            },
            &cfg
        ),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "ApplicationFrameHost.exe",
                class: "ApplicationFrameWindow",
                title: "Settings"
            },
            &cfg
        ),
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "ApplicationFrameHost.exe",
                class: "ApplicationFrameWindow",
                title: "Microsoft Store"
            },
            &cfg
        ),
        RuleAction::Tiling
    );
}

fn display2_neg() -> MonitorRect {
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
    }
}

#[test]
fn b015_three_horizontal_windows_balance_and_borrow_min_width() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    // Open A, B, then focus A and open C (exact trigger that produced 25/25/50 before).
    tree.add_window(
        1,
        "Antigravity".into(),
        "Antigravity.exe".into(),
        Rect::default(),
        false,
        None,
    );
    tree.add_window(
        2,
        "Edge".into(),
        "msedge.exe".into(),
        Rect::default(),
        false,
        None,
    );
    tree.set_focus(1);
    tree.add_window(
        3,
        "arke".into(),
        "arke.exe".into(),
        Rect::default(),
        false,
        None,
    );

    // Without min sizes, all 3 windows split 1/3 - 1/3 - 1/3 (usable 1904, gaps 16 -> 1888).
    let equal = tree.compute_layout(&cfg);
    let widths_eq: Vec<i32> = [1, 3, 2]
        .iter()
        .map(|h| {
            equal
                .placements
                .iter()
                .find(|p| p.hwnd == *h)
                .unwrap()
                .rect
                .width()
        })
        .collect();
    assert_eq!(widths_eq.iter().sum::<i32>() + 16, 1904);
    assert!(
        widths_eq.iter().all(|&w| (629..=630).contains(&w)),
        "{widths_eq:?}"
    );

    // Apply exact visible minimum widths measured on DISPLAY2: 502, 722, 543.
    assert!(tree.set_min_size(1, 502, 394));
    assert!(tree.set_min_size(3, 722, 474));
    assert!(tree.set_min_size(2, 543, 148));
    assert!(!tree.set_min_size(3, 722, 474));

    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let r3 = plan.placements.iter().find(|p| p.hwnd == 3).unwrap();
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    assert!(!r1.is_floating && !r3.is_floating && !r2.is_floating);
    assert_eq!(r1.rect.left, -1072);
    assert_eq!(r1.rect.width(), 583);
    assert_eq!(r3.rect.left - r1.rect.right, 8);
    assert_eq!(r3.rect.width(), 722);
    assert_eq!(r2.rect.left - r3.rect.right, 8);
    assert_eq!(r2.rect.width(), 583);
    assert_eq!(r2.rect.right, 832);
}

#[test]
fn b015_min_size_overflow_reflows_to_rows_and_recovers_on_close() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    // 700 + 750 + 700 + 16 = 2166 > 1904, but 2 rows fit vertically (480 + 8 + 400 = 888 <= 1026).
    tree.set_min_size(1, 700, 400);
    tree.set_min_size(2, 750, 480);
    tree.set_min_size(3, 700, 400);

    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    let r3 = plan.placements.iter().find(|p| p.hwnd == 3).unwrap();
    assert!(!r1.is_floating && !r2.is_floating && !r3.is_floating);
    assert_eq!(r1.rect.top, r2.rect.top);
    assert_eq!(r2.rect.left - r1.rect.right, 8);
    assert!(r1.rect.width() >= 700 && r2.rect.width() >= 750);
    assert_eq!(r3.rect.top - r1.rect.bottom, 8);
    assert_eq!(r3.rect.width(), 1904);
    assert!(r3.rect.bottom <= -8);

    // Closing B returns A and C to a single horizontal row without changing their mode.
    assert!(tree.remove_window(2));
    let plan2 = tree.compute_layout(&cfg);
    let a = plan2.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let c = plan2.placements.iter().find(|p| p.hwnd == 3).unwrap().rect;
    assert_eq!(a.top, c.top);
    assert_eq!(a.width(), 948);
    assert_eq!(c.width(), 948);
    assert_eq!(c.left - a.right, 8);
}

#[test]
fn b015_two_dimensional_overflow_temp_floats_without_mutating_mode() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    for id in [1, 2, 3, 4] {
        tree.add_window(
            id,
            "Big".into(),
            "big.exe".into(),
            Rect::default(),
            false,
            None,
        );
        tree.set_min_size(id, 1000, 600);
    }
    let plan = tree.compute_layout(&cfg);
    assert_eq!(plan.placements.len(), 4);
    let tiled: Vec<_> = plan.placements.iter().filter(|p| !p.is_floating).collect();
    let temp_floats: Vec<_> = plan.placements.iter().filter(|p| p.is_floating).collect();
    assert_eq!(tiled.len(), 1);
    assert_eq!(temp_floats.len(), 3);
    // Underlying tree mode stays Tiling so closing siblings restores tiling cleanly.
    for id in [1, 2, 3, 4] {
        assert_eq!(tree.windows[&id].mode, WindowMode::Tiling);
    }
    for f in temp_floats {
        assert!(
            f.rect.left >= -1072
                && f.rect.top >= -1034
                && f.rect.right <= 832
                && f.rect.bottom <= -8
        );
    }

    // Lone window wider than monitor stays tiled at usable area rather than shrinking to floating.
    tree.remove_window(2);
    tree.remove_window(3);
    tree.remove_window(4);
    tree.set_min_size(1, 2400, 1400);
    let lone = &tree.compute_layout(&cfg).placements[0];
    assert!(!lone.is_floating);
    assert_eq!(lone.rect.width(), 1904);
}

#[test]
fn b015_minimize_middle_and_resize_respect_min_size() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    tree.set_min_size(3, 722, 474);

    // Minimizing middle leaf 3 splits remaining 1 and 2 evenly 50/50.
    assert!(tree.set_minimized(3, true));
    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap().rect;
    assert_eq!(r1.width(), 948);
    assert_eq!(r2.width(), 948);

    // Restoring 3 and shrinking it heavily via resize never pushes 3 below 722 px.
    assert!(tree.set_minimized(3, false));
    tree.set_focus(3);
    for _ in 0..20 {
        tree.resize_focused(-5.0, 0.0);
    }
    let plan2 = tree.compute_layout(&cfg);
    let r3 = plan2.placements.iter().find(|p| p.hwnd == 3).unwrap().rect;
    assert!(r3.width() >= 722, "expected >= 722, got {}", r3.width());
}

#[test]
fn b015_nested_perpendicular_split_rebalances_only_same_dir_run() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.resize_focused(15.0, 0.0); // root H ratio = 0.65
    let before = tree.compute_layout(&cfg);
    let b_before = before
        .placements
        .iter()
        .find(|p| p.hwnd == 2)
        .unwrap()
        .rect
        .width();

    // Split inside A vertically into A, C, D; root H split width of B must remain unchanged.
    tree.toggle_tiling_dir();
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.add_window(4, "D".into(), "d.exe".into(), Rect::default(), false, None);

    let after = tree.compute_layout(&cfg);
    let b_after = after
        .placements
        .iter()
        .find(|p| p.hwnd == 2)
        .unwrap()
        .rect
        .width();
    assert_eq!(b_after, b_before);
    let heights: Vec<i32> = [1, 4, 3]
        .iter()
        .map(|h| {
            after
                .placements
                .iter()
                .find(|p| p.hwnd == *h)
                .unwrap()
                .rect
                .height()
        })
        .collect();
    assert!(
        heights.iter().all(|&h| (336..=338).contains(&h)),
        "{heights:?}"
    );
}

#[test]
fn empty_ws_fallback_guard_blocks_os_cascade_but_allows_user_click() {
    use frostbar::wm::win32::should_ignore_empty_ws_fallback;

    // Not on an empty workspace or window is already in focused workspace -> never ignore.
    assert!(!should_ignore_empty_ws_fallback(
        false, false, true, true, false, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, true, true, true, false, false
    ));

    // Switch guard blocks OS fallback unless user is actively clicking the target window.
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, false, false, false
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, false, true, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, true, false, true, true
    ));

    // After dismissing an ignored overlay (launcher/Start Menu), ignore fallback when cursor is outside.
    assert!(should_ignore_empty_ws_fallback(
        true, false, false, true, false, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, true, true, false
    ));

    // Normal Alt+Tab / deliberate switch outside guard and overlay is allowed.
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, false, false, false
    ));
}

#[test]
fn minimized_window_stays_unhidden_across_workspace_switch_and_alt_m_restores() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(
        10,
        "A".into(),
        "msedge".into(),
        Rect::default(),
        false,
        None,
    );
    assert_eq!(tree.focused_hwnd, Some(10));

    assert_eq!(tree.toggle_minimized_focused(), Some((10, true)));
    assert_eq!(tree.focused_hwnd, None);
    assert_eq!(tree.windows[&10].mode, WindowMode::Minimized);

    // Switch to WS 2 and open another window: minimized 10 must NOT be in hide_hwnds.
    assert!(tree.focus_workspace("2"));
    tree.add_window(
        20,
        "B".into(),
        "notepad".into(),
        Rect::default(),
        false,
        None,
    );
    let plan_ws2 = tree.compute_layout(&cfg);
    assert!(!plan_ws2.hide_hwnds.contains(&10));

    // Switch back to WS 1: focused_hwnd must stay None (do not focus minimized 10).
    assert!(tree.focus_workspace("1"));
    assert_eq!(tree.focused_hwnd, None);
    let plan_ws1 = tree.compute_layout(&cfg);
    assert!(plan_ws1.hide_hwnds.contains(&20));

    // Pressing Alt+M with focused_hwnd == None restores the minimized window in WS 1.
    assert_eq!(tree.toggle_minimized_focused(), Some((10, false)));
    assert_eq!(tree.focused_hwnd, Some(10));
    assert_eq!(tree.windows[&10].mode, WindowMode::Tiling);
    let plan_restored = tree.compute_layout(&cfg);
    let p10 = plan_restored
        .placements
        .iter()
        .find(|p| p.hwnd == 10)
        .unwrap();
    assert!(p10.visible);
    assert!(!p10.is_minimized);
}

#[test]
fn restoring_minimized_window_from_other_workspace_switches_and_focuses() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(
        10,
        "Edge".into(),
        "msedge".into(),
        Rect::default(),
        false,
        None,
    );
    assert!(tree.set_minimized(10, true));

    assert!(tree.focus_workspace("2"));
    tree.add_window(20, "Term".into(), "wt".into(), Rect::default(), false, None);
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));

    // Simulate EVENT_SYSTEM_MINIMIZEEND for window 10 while on WS 2.
    assert!(tree.set_minimized(10, false));
    assert!(tree.set_focus(10));

    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
    assert_eq!(tree.focused_hwnd, Some(10));
    let plan = tree.compute_layout(&cfg);
    let p10 = plan.placements.iter().find(|p| p.hwnd == 10).unwrap();
    assert!(p10.visible);
    assert!(plan.hide_hwnds.contains(&20));
}

#[test]
fn matches_pattern_handles_pathological_wildcards_linearly() {
    let pat = format!("*{}b", "a".repeat(2_000));
    let txt = format!("{}c", "a".repeat(20_000));
    let t0 = std::time::Instant::now();
    assert!(!matches_pattern(&pat, &txt));
    assert!(t0.elapsed().as_millis() < 200);
    assert!(!matches_pattern("a*a", "a"));
    assert!(matches_pattern("đ*ơ", "ĐỒNG Ơ"));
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
fn layout_with_zero_min_sibling_stays_inside_usable_area() {
    let cfg = WmConfig::default();
    let laptop = MonitorRect {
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
    };
    let mut tree = WmTree::new(vec![laptop.clone()], &cfg);
    tree.toggle_tiling_dir();
    tree.add_window(103, "A".into(), "app".into(), Rect::default(), false, None);
    tree.set_min_size(103, 0, 200);
    tree.add_window(105, "B".into(), "app".into(), Rect::default(), false, None);
    tree.toggle_tiling_dir();
    tree.add_window(106, "C".into(), "app".into(), Rect::default(), false, None);
    tree.set_min_size(106, 800, 600);
    tree.add_window(
        114,
        "D".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );

    let usable = tree.usable_area(&laptop, &cfg);
    let plan = tree.compute_layout(&cfg);
    for p in plan
        .placements
        .iter()
        .filter(|p| p.visible && !p.is_floating && !p.is_fullscreen)
    {
        assert!(p.rect.left >= usable.left && p.rect.right <= usable.right);
        assert!(p.rect.top >= usable.top && p.rect.bottom <= usable.bottom);
    }
}

fn split(
    dir: frostbar::wm::tree::SplitDir,
    ratio: f32,
    first: BspNode,
    second: BspNode,
) -> BspNode {
    BspNode::Split {
        dir,
        ratio,
        first: Box::new(first),
        second: Box::new(second),
    }
}

#[test]
fn insert_before_places_new_leaf_before_target_in_both_dirs() {
    use frostbar::wm::tree::SplitDir;
    let mut root = BspNode::Leaf(1);
    assert!(root.insert_before(1, 2, SplitDir::Horizontal));
    let mut leaves = Vec::new();
    root.collect_leaves(&mut leaves);
    assert_eq!(leaves, vec![2, 1]);
    match &root {
        BspNode::Split { ratio, .. } => assert!((ratio - 0.5).abs() < 1e-6),
        _ => panic!("expected split"),
    }

    let mut vroot = BspNode::Leaf(10);
    assert!(vroot.insert_before(10, 20, SplitDir::Vertical));
    let mut vleaves = Vec::new();
    vroot.collect_leaves(&mut vleaves);
    assert_eq!(vleaves, vec![20, 10]);
}

#[test]
fn resize_ancestor_edge_shifts_identically_and_clamps() {
    use frostbar::wm::tree::SplitDir;
    let mut first_tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    let mut second_tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    assert!(first_tree.resize_ancestor_edge(1, SplitDir::Horizontal, 0.1));
    assert!(second_tree.resize_ancestor_edge(2, SplitDir::Horizontal, 0.1));
    let ratio_of = |n: &BspNode| match n {
        BspNode::Split { ratio, .. } => *ratio,
        _ => panic!("expected split"),
    };
    assert!((ratio_of(&first_tree) - 0.6).abs() < 1e-6);
    assert!((ratio_of(&second_tree) - 0.6).abs() < 1e-6);

    let mut tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    assert!(tree.resize_ancestor_edge(1, SplitDir::Horizontal, 1.0));
    assert!((ratio_of(&tree) - 0.85).abs() < 1e-6);
    assert!(!tree.resize_ancestor_edge(1, SplitDir::Horizontal, 1.0));
    assert!(tree.resize_ancestor_edge(2, SplitDir::Horizontal, -5.0));
    assert!((ratio_of(&tree) - 0.15).abs() < 1e-6);
    assert!(!tree.resize_ancestor_edge(2, SplitDir::Horizontal, -5.0));

    let mut vtree = split(SplitDir::Vertical, 0.5, BspNode::Leaf(1), BspNode::Leaf(2));
    assert!(vtree.resize_ancestor_edge(2, SplitDir::Vertical, 0.2));
    assert!((ratio_of(&vtree) - 0.7).abs() < 1e-6);
}

#[test]
fn promote_to_edge_moves_corner_leaf_and_rejects_outermost_or_single() {
    use frostbar::wm::tree::SplitDir;
    let mut root = Some(split(
        SplitDir::Horizontal,
        0.5,
        split(SplitDir::Vertical, 0.5, BspNode::Leaf(1), BspNode::Leaf(2)),
        split(SplitDir::Vertical, 0.5, BspNode::Leaf(3), BspNode::Leaf(4)),
    ));
    assert!(BspNode::promote_to_edge(&mut root, 2, Direction::Right));
    let tree = root.as_ref().unwrap();
    assert!(tree.is_outermost_edge(2, Direction::Right));
    let mut leaves = Vec::new();
    tree.collect_leaves(&mut leaves);
    assert_eq!(leaves, vec![1, 3, 4, 2]);

    // Already outermost: reject.
    assert!(!BspNode::promote_to_edge(&mut root, 2, Direction::Right));

    // Single-leaf tree: reject.
    let mut single = Some(BspNode::Leaf(9));
    assert!(!BspNode::promote_to_edge(&mut single, 9, Direction::Left));
    assert!(single.is_some());
}

fn pinned_dual_monitor_cfg() -> WmConfig {
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
    cfg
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

#[test]
fn smart_gaps_disabled_keeps_outer_margins_on_single_window() {
    let cfg = WmConfig::default();
    assert!(!cfg.smart_gaps);
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);

    let plan = tree.compute_layout(&cfg);
    let rect = plan.placements[0].rect;
    assert_eq!(rect.left, 8);
    assert_eq!(rect.top, 46);
    assert_eq!(rect.right, 1912);
    assert_eq!(rect.bottom, 1072);
}

#[test]
fn smart_gaps_enabled_expands_single_window_keeping_scaled_outer_top() {
    let cfg = WmConfig {
        smart_gaps: true,
        ..WmConfig::default()
    };
    let hd_monitor = MonitorRect {
        id: "\\\\.\\DISPLAY1".into(),
        device_name: "\\\\.\\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 120.0,
        is_primary: true,
    };
    let mut tree = WmTree::new(vec![hd_monitor], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);

    let plan = tree.compute_layout(&cfg);
    let rect = plan.placements[0].rect;
    assert_eq!(rect.left, 0);
    assert_eq!(rect.top, 58);
    assert_eq!(rect.right, 1920);
    assert_eq!(rect.bottom, 1080);
}

#[test]
fn smart_gaps_enabled_keeps_outer_margins_with_two_tiled_windows() {
    let cfg = WmConfig {
        smart_gaps: true,
        ..WmConfig::default()
    };
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);

    let plan = tree.compute_layout(&cfg);
    let a = plan.placements.iter().find(|p| p.hwnd == 10).unwrap().rect;
    let b = plan.placements.iter().find(|p| p.hwnd == 20).unwrap().rect;
    assert_eq!(a.left, 8);
    assert_eq!(a.top, 46);
    assert_eq!(b.right, 1912);
    assert_eq!(b.bottom, 1072);
    assert_eq!(b.left - a.right, cfg.inner_gap);
}

#[test]
fn smart_gaps_enabled_expands_monocle_with_two_windows() {
    let cfg = WmConfig {
        smart_gaps: true,
        ..WmConfig::default()
    };
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    tree.add_window(20, "B".into(), "app".into(), Rect::default(), false, None);
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Monocle;

    let plan = tree.compute_layout(&cfg);
    let shown: Vec<_> = plan.placements.iter().filter(|p| p.visible).collect();
    assert_eq!(shown.len(), 1);
    let rect = shown[0].rect;
    assert_eq!(rect.left, 0);
    assert_eq!(rect.top, 46);
    assert_eq!(rect.right, 1920);
    assert_eq!(rect.bottom, 1080);
}

#[test]
fn sticky_tiled_window_converts_to_floating_and_follows_workspaces() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    let tiled_rect = tree
        .compute_layout(&cfg)
        .placements
        .iter()
        .find(|p| p.hwnd == 10)
        .unwrap()
        .rect;

    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.windows[&10].sticky);
    match tree.windows[&10].mode {
        WindowMode::Floating(r) => assert_eq!(r, tiled_rect),
        other => panic!("expected Floating, got {other:?}"),
    }

    assert!(tree.focus_workspace("2"));
    let plan = tree.compute_layout(&cfg);
    assert!(plan.show_hwnds.contains(&10));
    assert!(!plan.hide_hwnds.contains(&10));
    let placement = plan.placements.iter().find(|p| p.hwnd == 10).unwrap();
    assert!(placement.is_floating);
    assert_eq!(placement.rect, tiled_rect);
}

#[test]
fn sticky_window_hidden_on_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.toggle_sticky(&cfg));

    assert!(tree.toggle_desktop());
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));
    let plan = tree.compute_layout(&cfg);
    assert!(!plan.show_hwnds.contains(&10));
    assert!(plan.hide_hwnds.contains(&10));
}

#[test]
fn unpinning_sticky_window_reattaches_to_displayed_workspace() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.focus_workspace("2"));
    assert!(tree.compute_layout(&cfg).show_hwnds.contains(&10));

    tree.focused_hwnd = Some(10);
    assert!(tree.toggle_sticky(&cfg));
    assert!(!tree.windows[&10].sticky);
    assert_eq!(tree.windows[&10].workspace_id, "2");
    assert!(tree.compute_layout(&cfg).show_hwnds.contains(&10));

    assert!(tree.focus_workspace("3"));
    let plan = tree.compute_layout(&cfg);
    assert!(plan.hide_hwnds.contains(&10));
    assert!(!plan.show_hwnds.contains(&10));
}

#[test]
fn set_tiling_clears_sticky() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.windows[&10].sticky);
    assert!(matches!(tree.windows[&10].mode, WindowMode::Floating(_)));

    assert!(tree.set_tiling());
    assert!(!tree.windows[&10].sticky);
    assert_eq!(tree.windows[&10].mode, WindowMode::Tiling);
}

#[test]
fn focusing_sticky_window_on_another_workspace_stays_on_current_workspace() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.focus_workspace("2"));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));

    assert!(tree.set_focus(10));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));
    assert_eq!(tree.focused_hwnd, Some(10));

    assert!(tree.toggle_sticky(&cfg));
    assert_eq!(tree.windows[&10].workspace_id, "2");
}
