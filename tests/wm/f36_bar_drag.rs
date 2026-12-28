use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{MonitorRect, Rect, WindowMode, WmTree};

fn mon(idx: usize, left: i32, top: i32, w: i32, h: i32, is_primary: bool) -> MonitorRect {
    MonitorRect {
        id: format!(r"\\.\DISPLAY{idx}"),
        device_name: format!(r"\\.\DISPLAY{idx}"),
        rect: Rect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        },
        dpi: 96.0,
        is_primary,
    }
}

fn sample_rect() -> Rect {
    Rect {
        left: 100,
        top: 100,
        right: 700,
        bottom: 500,
    }
}

#[test]
fn move_window_by_hwnd_moves_non_focused_and_guards_desk() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(
        vec![
            mon(1, 0, 0, 1920, 1080, true),
            mon(2, 1920, 0, 1920, 1080, false),
        ],
        &cfg,
    );
    assert!(tree.add_window(
        101,
        "First".into(),
        "code.exe".into(),
        sample_rect(),
        false,
        None
    ));
    assert!(tree.add_window(
        102,
        "Second".into(),
        "msedge.exe".into(),
        sample_rect(),
        false,
        None
    ));
    tree.set_focus(102);

    // Desk workspaces and blank workspace names are strictly rejected.
    assert!(!tree.move_window_to_workspace(101, "0", false));
    assert!(!tree.move_window_to_workspace(101, "0-1", false));
    assert!(!tree.move_window_to_workspace(101, "   ", false));
    assert_eq!(tree.windows[&101].workspace_id, "1");

    // Moving a non-focused window by HWND keeps focus on 102 in workspace "1".
    assert!(tree.move_window_to_workspace(101, "2", false));
    assert_eq!(tree.windows[&101].workspace_id, "2");
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));
    assert_eq!(tree.focused_hwnd, Some(102));
    assert!(tree.workspaces["2"].contains_hwnd(101));
    assert!(!tree.workspaces["1"].contains_hwnd(101));

    // Moving a floating window to a workspace on monitor 2 recenters it on monitor 2.
    assert!(tree.add_window(
        103,
        "Float".into(),
        "notepad.exe".into(),
        sample_rect(),
        true,
        None
    ));
    assert!(tree.move_window_to_workspace(103, "2", false));
    let WindowMode::Floating(r) = tree.windows[&103].mode else {
        panic!("window 103 should remain floating");
    };
    let (cx, _) = r.center();
    assert!(
        (1920..3840).contains(&cx),
        "floating window should recenter onto monitor 2, got center x={cx}"
    );
}

#[test]
fn swap_windows_reorders_tiled_and_floating_and_rejects_invalid_pairs() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(1, 0, 0, 1920, 1080, true)], &cfg);

    assert!(tree.add_window(
        201,
        "Tiled A".into(),
        "code.exe".into(),
        sample_rect(),
        false,
        None
    ));
    assert!(tree.add_window(
        202,
        "Tiled B".into(),
        "msedge.exe".into(),
        sample_rect(),
        false,
        None
    ));
    assert!(tree.add_window(
        203,
        "Float A".into(),
        "notepad.exe".into(),
        sample_rect(),
        true,
        None
    ));
    assert!(tree.add_window(
        204,
        "Float B".into(),
        "calc.exe".into(),
        sample_rect(),
        true,
        None
    ));

    let before_order: Vec<isize> = tree.to_wm_state().monitors[0].workspaces[0]
        .windows
        .iter()
        .map(|w| w.handle)
        .collect();
    assert_eq!(before_order, vec![201, 202, 203, 204]);

    let rects_before = tree.current_tiled_rects("1", &cfg);
    let r201_before = rects_before.iter().find(|&&(h, _)| h == 201).unwrap().1;
    let r202_before = rects_before.iter().find(|&&(h, _)| h == 202).unwrap().1;

    // Swapping two tiled windows swaps both their bar order and tiled layout rects.
    assert!(tree.swap_windows(201, 202));
    let rects_after = tree.current_tiled_rects("1", &cfg);
    assert_eq!(
        rects_after.iter().find(|&&(h, _)| h == 201).unwrap().1,
        r202_before
    );
    assert_eq!(
        rects_after.iter().find(|&&(h, _)| h == 202).unwrap().1,
        r201_before
    );

    // Swapping two floating windows reorders floating_order.
    assert!(tree.swap_windows(203, 204));
    let after_order: Vec<isize> = tree.to_wm_state().monitors[0].workspaces[0]
        .windows
        .iter()
        .map(|w| w.handle)
        .collect();
    assert_eq!(after_order, vec![202, 201, 204, 203]);

    // Invalid pairs are rejected cleanly without mutating order.
    assert!(!tree.swap_windows(201, 201)); // self
    assert!(!tree.swap_windows(201, 9999)); // missing
    assert!(!tree.swap_windows(201, 203)); // mixed tiled + floating

    // Different workspaces are rejected.
    assert!(tree.move_window_to_workspace(202, "2", false));
    assert!(!tree.swap_windows(201, 202));

    // Scratchpad windows are rejected.
    assert!(tree.move_to_scratchpad(204));
    assert!(!tree.swap_windows(203, 204));
}
