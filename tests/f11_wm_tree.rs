use frostbar::config::{Config, WmConfig, WmMode};
use frostbar::wm::rules::{evaluate_rules, matches_pattern, RuleAction, WindowMatchInfo};
use frostbar::wm::tree::{
    desk_name, is_desk_name, Direction, MonitorRect, Rect, WindowMode, WmTree,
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
