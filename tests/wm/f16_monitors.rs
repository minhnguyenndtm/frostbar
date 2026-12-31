use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{is_desk_name, MonitorRect, Rect, WindowMode, WmTree};
use frostbar::wm::WmCommand;

fn mon(idx: usize, is_primary: bool) -> MonitorRect {
    let left = (idx as i32) * 1920;
    MonitorRect {
        id: format!(r"\\.\DISPLAY{}", idx + 1),
        device_name: format!(r"\\.\DISPLAY{}", idx + 1),
        rect: Rect {
            left,
            top: 0,
            right: left + 1920,
            bottom: 1080,
        },
        dpi: 1.0,
        is_primary,
    }
}

fn rect_on(idx: usize) -> Rect {
    let left = (idx as i32) * 1920 + 100;
    Rect {
        left,
        top: 100,
        right: left + 600,
        bottom: 500,
    }
}

#[test]
fn single_monitor_is_noop() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, true)], &cfg);
    tree.add_window(10, "A".into(), "a.exe".into(), rect_on(0), false, Some("1"));
    tree.set_focus(10);

    assert!(!tree.focus_relative_monitor(1));
    assert!(!tree.focus_relative_monitor(-1));
    assert!(!tree.move_focused_to_relative_monitor(1, true));
    assert!(!tree.move_focused_to_relative_monitor(-1, false));
    assert_eq!(tree.focused_monitor_idx, 0);
    assert_eq!(tree.focused_hwnd, Some(10));
}

#[test]
fn focus_relative_monitor_wraps_and_restores_focus() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, true), mon(1, false), mon(2, false)], &cfg);
    let ws1 = tree.displayed_ws[&mon(0, true).id].clone();
    let ws2 = tree.displayed_ws[&mon(1, false).id].clone();
    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        rect_on(0),
        false,
        Some(&ws1),
    );
    tree.add_window(
        20,
        "B".into(),
        "b.exe".into(),
        rect_on(1),
        false,
        Some(&ws2),
    );
    // Leave monitor 2 empty to verify focused_hwnd becomes None.
    tree.set_focus(10);

    assert!(!tree.focus_relative_monitor(0));
    assert!(!tree.focus_relative_monitor(3));

    assert!(tree.focus_relative_monitor(1));
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(20));

    assert!(tree.focus_relative_monitor(1));
    assert_eq!(tree.focused_monitor_idx, 2);
    assert_eq!(tree.focused_hwnd, None);

    assert!(tree.focus_relative_monitor(1));
    assert_eq!(tree.focused_monitor_idx, 0);
    assert_eq!(tree.focused_hwnd, Some(10));

    assert!(tree.focus_relative_monitor(-1));
    assert_eq!(tree.focused_monitor_idx, 2);
    assert_eq!(tree.focused_hwnd, None);

    assert!(tree.focus_relative_monitor(-1));
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(20));
}

#[test]
fn move_focused_to_relative_monitor_follow_and_no_follow() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, true), mon(1, false)], &cfg);
    let ws1 = tree.displayed_ws[&mon(0, true).id].clone();
    let ws2 = tree.displayed_ws[&mon(1, false).id].clone();
    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        rect_on(0),
        false,
        Some(&ws1),
    );
    tree.add_window(11, "B".into(), "b.exe".into(), rect_on(0), true, Some(&ws1));
    tree.add_window(
        20,
        "C".into(),
        "c.exe".into(),
        rect_on(1),
        false,
        Some(&ws2),
    );
    tree.set_focus(11);

    // Move floating window to monitor 1 without following.
    assert!(tree.move_focused_to_relative_monitor(1, false));
    assert_eq!(tree.focused_monitor_idx, 0);
    assert_eq!(tree.focused_hwnd, Some(10));
    assert_eq!(tree.windows[&11].workspace_id, ws2);
    if let WindowMode::Floating(r) = tree.windows[&11].mode {
        assert!(
            r.left >= 1920 && r.right <= 3840,
            "floating rect should recenter on monitor 2: {r:?}"
        );
    } else {
        panic!("expected floating window");
    }

    // Move remaining window with follow=true.
    assert!(tree.move_focused_to_relative_monitor(-1, true));
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(10));
    assert_eq!(tree.windows[&10].workspace_id, ws2);
    assert!(tree.workspaces[&ws1].is_empty());

    // No focused window on monitor 0 -> no-op.
    assert!(tree.focus_relative_monitor(1));
    assert_eq!(tree.focused_hwnd, None);
    assert!(!tree.move_focused_to_relative_monitor(1, true));
}

#[test]
fn desk_guard_exits_desk_on_focus_and_never_moves_onto_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, true), mon(1, false)], &cfg);
    let ws1 = tree.displayed_ws[&mon(0, true).id].clone();
    let real_ws2 = tree.displayed_ws[&mon(1, false).id].clone();
    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        rect_on(0),
        false,
        Some(&ws1),
    );
    tree.add_window(
        20,
        "B".into(),
        "b.exe".into(),
        rect_on(1),
        false,
        Some(&real_ws2),
    );
    tree.set_focus(10);

    // Both monitors on desk: focus_relative_monitor exits desk cleanly and focuses monitor 1.
    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert!(tree.focus_relative_monitor(1));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(20));

    // Only target monitor on desk with follow=false: moves to real_ws2, keeps desk empty.
    tree.set_focus(10);
    tree.displayed_ws
        .insert(mon(1, false).id.clone(), "0-2".into());
    tree.workspaces.insert(
        "0-2".into(),
        frostbar::wm::tree::Workspace::new(
            "0-2".into(),
            Some("0 Desk".into()),
            mon(1, false).id.clone(),
            false,
        ),
    );
    assert!(tree.move_focused_to_relative_monitor(1, false));
    assert_eq!(tree.windows[&10].workspace_id, real_ws2);
    assert!(!is_desk_name(&tree.windows[&10].workspace_id));
    assert!(tree.workspaces["0-2"].is_empty());
    assert_eq!(tree.focused_monitor_idx, 0);

    // Move with follow=true when target monitor is on desk: exits desk and focuses moved window.
    tree.add_window(12, "D".into(), "d.exe".into(), rect_on(0), false, None);
    tree.set_focus(12);
    tree.displayed_ws
        .insert(mon(1, false).id.clone(), "0-2".into());
    tree.workspaces.insert(
        "0-2".into(),
        frostbar::wm::tree::Workspace::new(
            "0-2".into(),
            Some("0 Desk".into()),
            mon(1, false).id.clone(),
            false,
        ),
    );
    assert!(tree.move_focused_to_relative_monitor(1, true));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.focused_hwnd, Some(12));
    assert_eq!(tree.windows[&12].workspace_id, real_ws2);
}

#[test]
fn wm_command_parse_monitor_commands() {
    assert_eq!(
        WmCommand::parse("focus-monitor next"),
        Some(WmCommand::FocusMonitor { next: true })
    );
    assert_eq!(
        WmCommand::parse("focus-monitor prev"),
        Some(WmCommand::FocusMonitor { next: false })
    );
    assert_eq!(
        WmCommand::parse("move-to-monitor next"),
        Some(WmCommand::MoveToMonitor {
            next: true,
            follow: true
        })
    );
    assert_eq!(
        WmCommand::parse("move-to-monitor prev --no-follow"),
        Some(WmCommand::MoveToMonitor {
            next: false,
            follow: false
        })
    );
    assert_eq!(WmCommand::parse("focus-monitor"), None);
    assert_eq!(WmCommand::parse("focus-monitor left"), None);
    assert_eq!(WmCommand::parse("focus-monitor next extra"), None);
    assert_eq!(WmCommand::parse("move-to-monitor"), None);
    assert_eq!(WmCommand::parse("move-to-monitor up"), None);
    assert_eq!(WmCommand::parse("move-to-monitor next --bogus"), None);
}

#[test]
fn new_window_opens_on_focused_workspace_regardless_of_rect_and_respects_rules() {
    let cfg = WmConfig::default();
    let m0 = MonitorRect {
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
    };
    let m1 = MonitorRect {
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
    };
    let mut tree = WmTree::new(vec![m0.clone(), m1.clone()], &cfg);
    let ws0 = tree.displayed_ws[&m0.id].clone();
    let ws1 = tree.displayed_ws[&m1.id].clone();
    let rect_m1 = Rect {
        left: -1620,
        top: 150,
        right: -720,
        bottom: 750,
    };
    let rect_m0 = Rect {
        left: 200,
        top: 120,
        right: 800,
        bottom: 520,
    };

    // Focused monitor is m0: tiled window with rect on m1 still lands on ws0.
    assert_eq!(tree.focused_monitor_idx, 0);
    assert!(tree.add_window(10, "Tiled".into(), "t.exe".into(), rect_m1, false, None));
    assert_eq!(tree.windows[&10].workspace_id, ws0);
    assert_eq!(tree.focused_hwnd, Some(10));

    // Floating window with rect on m1 (144 DPI) while m0 (96 DPI) is focused lands on ws0 and remaps into m0.
    assert!(tree.add_window(11, "Float".into(), "f.exe".into(), rect_m1, true, None));
    assert_eq!(tree.windows[&11].workspace_id, ws0);
    if let WindowMode::Floating(r) = tree.windows[&11].mode {
        assert!(
            r.left >= m0.rect.left
                && r.top >= m0.rect.top
                && r.right <= m0.rect.right
                && r.bottom <= m0.rect.bottom,
            "floating rect should remap onto focused monitor m0: {r:?}"
        );
        assert_eq!(r.width(), 600);
        assert_eq!(r.height(), 400);
    } else {
        panic!("expected floating window");
    }

    // Explicit rule workspace overrides focused workspace.
    assert!(tree.add_window(
        12,
        "Rule".into(),
        "r.exe".into(),
        rect_m0,
        false,
        Some(&ws1),
    ));
    assert_eq!(tree.windows[&12].workspace_id, ws1);

    // Focus m1: new window with rect on m0 now lands on ws1.
    assert!(tree.focus_relative_monitor(1));
    assert_eq!(tree.focused_monitor_idx, 1);
    assert!(tree.add_window(13, "OnM1".into(), "m1.exe".into(), rect_m0, false, None));
    assert_eq!(tree.windows[&13].workspace_id, ws1);
}

#[test]
fn new_and_background_windows_on_desk_use_focused_monitor_saved_workspace() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, true), mon(1, false)], &cfg);
    let ws0 = tree.displayed_ws[&mon(0, true).id].clone();
    let ws1 = tree.displayed_ws[&mon(1, false).id].clone();
    assert!(tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        rect_on(0),
        false,
        Some(&ws0)
    ));
    assert!(tree.add_window(
        20,
        "B".into(),
        "b.exe".into(),
        rect_on(1),
        false,
        Some(&ws1)
    ));
    assert!(tree.set_focus(20));
    assert_eq!(tree.focused_monitor_idx, 1);

    // Background window on 0 Desk with rect on monitor 0 stays on 0 Desk, targets ws1, remaps float to monitor 1.
    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, None);
    assert!(tree.add_window_background(30, "Bg".into(), "bg.exe".into(), rect_on(0), true));
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, None);
    assert_eq!(tree.windows[&30].workspace_id, ws1);
    if let WindowMode::Floating(r) = tree.windows[&30].mode {
        assert!(
            r.left >= 1920 && r.right <= 3840,
            "background floating rect should remap onto monitor 1: {r:?}"
        );
    } else {
        panic!("expected floating background window");
    }

    // Foreground/normal new window on 0 Desk with rect on monitor 0 exits desk all and lands on ws1.
    assert!(tree.add_window(40, "Fg".into(), "fg.exe".into(), rect_on(0), false, None));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_monitor_idx, 1);
    assert_eq!(tree.windows[&40].workspace_id, ws1);
    assert_eq!(tree.focused_hwnd, Some(40));
    assert!(tree.workspaces.keys().all(|name| !is_desk_name(name)));
}
