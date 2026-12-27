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
    tree.add_window(10, "A".into(), "a.exe".into(), rect_on(0), false, None);
    tree.add_window(20, "B".into(), "b.exe".into(), rect_on(1), false, None);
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
    tree.add_window(10, "A".into(), "a.exe".into(), rect_on(0), false, None);
    tree.add_window(11, "B".into(), "b.exe".into(), rect_on(0), true, None);
    tree.add_window(20, "C".into(), "c.exe".into(), rect_on(1), false, None);
    let ws1 = tree.displayed_ws[&mon(0, true).id].clone();
    let ws2 = tree.displayed_ws[&mon(1, false).id].clone();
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
    tree.add_window(10, "A".into(), "a.exe".into(), rect_on(0), false, None);
    tree.add_window(20, "B".into(), "b.exe".into(), rect_on(1), false, None);
    let real_ws2 = tree.displayed_ws[&mon(1, false).id].clone();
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
