use frostbar::config::{Config, WmConfig, WmMode};
use frostbar::wm::rules::{evaluate_rules, matches_pattern, RuleAction, WindowMatchInfo};
use frostbar::wm::tree::{
    desk_name, is_desk_name, resolve_monitor_target, Direction, MonitorRect, Rect, WindowMode,
    WmTree,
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
    let gs = tree.to_glaze_state();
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
    assert_eq!(cfg.wm_mode, WmMode::Builtin);
    assert_eq!(cfg.wm.inner_gap, 8);
    assert_eq!(cfg.wm.outer_top, 46);
    assert_eq!(cfg.borders.width, 2);
    assert!(cfg.borders_enabled());

    let glaze_json = r#"{"wm_mode":"glazewm"}"#;
    let glaze_cfg: Config = serde_json::from_str(glaze_json).unwrap();
    assert_eq!(glaze_cfg.wm_mode, WmMode::Glazewm);
    assert!(!glaze_cfg.borders_enabled());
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
