use frostbar::core::config::{Config, WmConfig};
use frostbar::wm::rules::{evaluate_rules, matches_pattern, RuleAction, WindowMatchInfo};
use frostbar::wm::tree::{is_desk_name, LayoutMode, MonitorRect, Rect, WindowMode, WmTree};

use super::mon_1080;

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
fn toggle_fullscreen_ignored_when_minimized() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    tree.add_window(10, "A".into(), "app".into(), Rect::default(), false, None);
    assert!(tree.set_minimized(10, true));
    assert!(!tree.toggle_fullscreen());
    assert_eq!(tree.windows[&10].mode, WindowMode::Minimized);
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
