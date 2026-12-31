use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{compute_snap_rect, MonitorRect, Rect, SnapPreset, WindowMode, WmTree};
use frostbar::wm::WmCommand;

fn mon(left: i32, top: i32, w: i32, h: i32, dpi: f32, is_primary: bool) -> MonitorRect {
    let idx = if is_primary { 1 } else { 2 };
    MonitorRect {
        id: format!(r"\\.\DISPLAY{idx}"),
        device_name: format!(r"\\.\DISPLAY{idx}"),
        rect: Rect {
            left,
            top,
            right: left + w,
            bottom: top + h,
        },
        dpi,
        is_primary,
    }
}

#[test]
fn snap_command_parses_strictly() {
    for (raw, expected) in [
        ("snap left", SnapPreset::Left),
        ("snap right", SnapPreset::Right),
        ("snap top-left", SnapPreset::TopLeft),
        ("snap top-right", SnapPreset::TopRight),
        ("snap bottom-left", SnapPreset::BottomLeft),
        ("snap bottom-right", SnapPreset::BottomRight),
        ("snap center", SnapPreset::Center),
        ("snap pip", SnapPreset::Pip),
    ] {
        assert_eq!(
            WmCommand::parse(raw),
            Some(WmCommand::SnapFloating(expected)),
            "failed: {raw}"
        );
        assert_eq!(expected.as_str(), raw.strip_prefix("snap ").unwrap());
        assert_eq!(
            WmCommand::parse(&format!("{raw} extra")),
            None,
            "should reject extra arg: {raw}"
        );
    }
    for bad in ["snap", "snap top", "snap middle", "snap LEFT", "snap --pip"] {
        assert_eq!(WmCommand::parse(bad), None, "expected None: {bad}");
    }
}

#[test]
fn compute_snap_rect_all_presets_positive_and_signed_dpi() {
    let usable = Rect {
        left: 8,
        top: 46,
        right: 1912,
        bottom: 1072,
    };
    let gap = 8;
    let left = compute_snap_rect(usable, gap, 1.0, SnapPreset::Left);
    let right = compute_snap_rect(usable, gap, 1.0, SnapPreset::Right);
    assert_eq!(left.left, 8);
    assert_eq!(left.top, 46);
    assert_eq!(left.bottom, 1072);
    assert_eq!(right.right, 1912);
    assert_eq!(right.top, 46);
    assert_eq!(right.bottom, 1072);
    assert_eq!(right.left - left.right, gap);
    assert_eq!(left.width(), right.width());

    let tl = compute_snap_rect(usable, gap, 1.0, SnapPreset::TopLeft);
    let tr = compute_snap_rect(usable, gap, 1.0, SnapPreset::TopRight);
    let bl = compute_snap_rect(usable, gap, 1.0, SnapPreset::BottomLeft);
    let br = compute_snap_rect(usable, gap, 1.0, SnapPreset::BottomRight);
    assert_eq!(tl.left, usable.left);
    assert_eq!(tl.top, usable.top);
    assert_eq!(tr.right, usable.right);
    assert_eq!(tr.top, usable.top);
    assert_eq!(bl.left, usable.left);
    assert_eq!(bl.bottom, usable.bottom);
    assert_eq!(br.right, usable.right);
    assert_eq!(br.bottom, usable.bottom);
    assert_eq!(tr.left - tl.right, gap);
    assert_eq!(bl.top - tl.bottom, gap);
    assert_eq!(br.left - bl.right, gap);
    assert_eq!(br.top - tr.bottom, gap);

    let center = compute_snap_rect(usable, gap, 1.0, SnapPreset::Center);
    assert_eq!(
        center.width(),
        (usable.width() as f32 * 0.70).round() as i32
    );
    assert_eq!(
        center.height(),
        (usable.height() as f32 * 0.75).round() as i32
    );
    assert!((center.center().0 - usable.center().0).abs() <= 1);
    assert!((center.center().1 - usable.center().1).abs() <= 1);

    let pip = compute_snap_rect(usable, gap, 1.0, SnapPreset::Pip);
    assert_eq!(pip.right, usable.right);
    assert_eq!(pip.bottom, usable.bottom);
    assert_eq!(pip.width(), (usable.width() as f32 * 0.28).round() as i32);
    assert_eq!(pip.height(), (usable.height() as f32 * 0.28).round() as i32);

    // Negative multi-monitor coordinates with 1.5x DPI: PiP respects 320x180 * 1.5 = 480x270 min.
    let neg_small = Rect {
        left: -1012,
        top: -700,
        right: -12,
        bottom: -20,
    };
    let pip_hidpi = compute_snap_rect(neg_small, 12, 1.5, SnapPreset::Pip);
    assert_eq!(pip_hidpi.width(), 480);
    assert_eq!(pip_hidpi.height(), 270);
    assert_eq!(pip_hidpi.right, neg_small.right);
    assert_eq!(pip_hidpi.bottom, neg_small.bottom);
    assert!(pip_hidpi.left >= neg_small.left && pip_hidpi.top >= neg_small.top);

    // Tiny usable area: PiP never exceeds usable bounds.
    let tiny = Rect {
        left: -400,
        top: 100,
        right: -100,
        bottom: 260,
    };
    let pip_tiny = compute_snap_rect(tiny, 8, 1.5, SnapPreset::Pip);
    assert_eq!(pip_tiny, tiny);
}

#[test]
fn snap_focused_floating_converts_tiled_and_respects_monitor_dpi() {
    let cfg = WmConfig {
        outer_top: 46,
        outer_bottom: 8,
        outer_left: 8,
        outer_right: 8,
        inner_gap: 8,
        scale_with_dpi: true,
        ..Default::default()
    };

    let left_mon = mon(-1920, 0, 1920, 1080, 144.0, false);
    let primary = mon(0, 0, 1920, 1080, 96.0, true);
    let mut tree = WmTree::new(vec![primary.clone(), left_mon.clone()], &cfg);
    let primary_ws = tree.displayed_ws[&primary.id].clone();
    let left_ws = tree.displayed_ws[&left_mon.id].clone();

    tree.add_window(
        10,
        "Tiled".into(),
        "app.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 800,
            bottom: 600,
        },
        false,
        Some(&primary_ws),
    );
    tree.add_window(
        20,
        "LeftMon".into(),
        "left.exe".into(),
        Rect {
            left: -1800,
            top: 100,
            right: -1000,
            bottom: 600,
        },
        false,
        Some(&left_ws),
    );

    // Tiled window on primary snaps to right half and becomes floating.
    tree.set_focus(10);
    assert!(tree.snap_focused_floating(SnapPreset::Right, &cfg));
    let expected_primary = compute_snap_rect(
        tree.usable_area(&primary, &cfg),
        tree.scaled_inner_gap(&primary, &cfg),
        1.0,
        SnapPreset::Right,
    );
    assert_eq!(
        tree.windows[&10].mode,
        WindowMode::Floating(expected_primary)
    );
    let ws1 = tree.windows[&10].workspace_id.clone();
    assert!(!tree.workspaces[&ws1]
        .root
        .as_ref()
        .is_some_and(|r| r.contains(10)));
    assert_eq!(
        tree.workspaces[&ws1]
            .floating_order
            .iter()
            .filter(|&&h| h == 10)
            .count(),
        1
    );

    // Snapping already-floating window updates rect without duplicating floating_order.
    assert!(tree.snap_focused_floating(SnapPreset::Center, &cfg));
    let expected_center = compute_snap_rect(
        tree.usable_area(&primary, &cfg),
        tree.scaled_inner_gap(&primary, &cfg),
        1.0,
        SnapPreset::Center,
    );
    assert_eq!(
        tree.windows[&10].mode,
        WindowMode::Floating(expected_center)
    );
    assert_eq!(
        tree.workspaces[&ws1]
            .floating_order
            .iter()
            .filter(|&&h| h == 10)
            .count(),
        1
    );

    // Tiled window on negative-X HiDPI monitor snaps to PiP inside that monitor's usable area.
    tree.set_focus(20);
    assert!(tree.snap_focused_floating(SnapPreset::Pip, &cfg));
    let expected_left_pip = compute_snap_rect(
        tree.usable_area(&left_mon, &cfg),
        tree.scaled_inner_gap(&left_mon, &cfg),
        1.5,
        SnapPreset::Pip,
    );
    assert_eq!(
        tree.windows[&20].mode,
        WindowMode::Floating(expected_left_pip)
    );
    assert!(expected_left_pip.left >= -1920 && expected_left_pip.right <= 0);
}

#[test]
fn snap_focused_floating_ignores_empty_desk_minimized_and_fullscreen() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon(0, 0, 1920, 1080, 96.0, true)], &cfg);

    // No focused window.
    assert!(!tree.snap_focused_floating(SnapPreset::Left, &cfg));

    tree.add_window(
        10,
        "A".into(),
        "a.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 700,
            bottom: 500,
        },
        false,
        None,
    );
    tree.set_focus(10);

    // Fullscreen ignored.
    assert!(tree.toggle_fullscreen());
    assert!(!tree.snap_focused_floating(SnapPreset::Left, &cfg));
    assert_eq!(tree.windows[&10].mode, WindowMode::Fullscreen);
    assert!(tree.toggle_fullscreen());

    // Minimized ignored.
    assert!(tree.set_minimized(10, true));
    tree.focused_hwnd = Some(10);
    assert!(!tree.snap_focused_floating(SnapPreset::Right, &cfg));
    assert_eq!(tree.windows[&10].mode, WindowMode::Minimized);
    assert!(tree.set_minimized(10, false));
    tree.set_focus(10);

    // 0 Desk ignored.
    assert!(tree.toggle_desktop());
    assert!(!tree.snap_focused_floating(SnapPreset::Center, &cfg));
    assert!(tree.exit_desktop_all());
    assert_eq!(tree.windows[&10].mode, WindowMode::Tiling);
}
