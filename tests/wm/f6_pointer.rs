use std::time::{Duration, Instant};

use frostbar::core::config::{Config, WmConfig};
use frostbar::wm::tree::{MonitorRect, Rect, WindowMode, WmTree};
use frostbar::wm::win32::{
    alt_drag_can_start, alt_drag_exceeded_threshold, alt_drag_should_continue, alt_drag_start_kind,
    compute_alt_drag_rect, ffm_step, AltDragKind, FfmInputs, ALT_DRAG_THRESHOLD_PX, FFM_DEBOUNCE,
};

fn base_ffm_inputs() -> FfmInputs {
    FfmInputs {
        enabled: true,
        paused: false,
        popup_open: false,
        in_movesize: false,
        alt_drag_active: false,
        mouse_button_down: false,
        any_fullscreen: false,
        cursor_moved: true,
        hover_hwnd: Some(200),
        focused_hwnd: Some(100),
        is_managed_hover: true,
        is_hover_displayed: true,
    }
}

#[test]
fn pointer_config_defaults_false_and_parses_opt_in() {
    let def = WmConfig::default();
    assert!(!def.focus_follows_mouse);
    assert!(!def.alt_drag_windows);

    let from_empty: Config = serde_json::from_str("{}").unwrap();
    assert!(!from_empty.wm.focus_follows_mouse);
    assert!(!from_empty.wm.alt_drag_windows);

    let opted: Config =
        serde_json::from_str(r#"{"wm": {"focus_follows_mouse": true, "alt_drag_windows": true}}"#)
            .unwrap();
    assert!(opted.wm.focus_follows_mouse);
    assert!(opted.wm.alt_drag_windows);
}

#[test]
fn ffm_debounces_and_ignores_stationary_cursor() {
    let t0 = Instant::now();

    // Stationary cursor after keyboard focus switch must not steal focus back.
    let mut idle = base_ffm_inputs();
    idle.cursor_moved = false;
    let s0 = ffm_step(idle, None, t0);
    assert_eq!(s0.next_pending, None);
    assert_eq!(s0.focus_hwnd, None);

    // Entering window 200 arms pending timer without focusing yet.
    let s1 = ffm_step(base_ffm_inputs(), None, t0);
    assert_eq!(s1.next_pending, Some((200, t0)));
    assert_eq!(s1.focus_hwnd, None);

    // Still waiting before debounce threshold (even if cursor stopped moving).
    let mut still = base_ffm_inputs();
    still.cursor_moved = false;
    let s2 = ffm_step(still, s1.next_pending, t0 + Duration::from_millis(40));
    assert_eq!(s2.next_pending, Some((200, t0)));
    assert_eq!(s2.focus_hwnd, None);

    // Moving within the same window keeps the original timestamp.
    let s2b = ffm_step(
        base_ffm_inputs(),
        s2.next_pending,
        t0 + Duration::from_millis(60),
    );
    assert_eq!(s2b.next_pending, Some((200, t0)));
    assert_eq!(s2b.focus_hwnd, None);

    // Debounce elapsed -> fires focus and clears pending.
    let s3 = ffm_step(still, s2b.next_pending, t0 + FFM_DEBOUNCE);
    assert_eq!(s3.next_pending, None);
    assert_eq!(s3.focus_hwnd, Some(200));

    // Sweeping from 200 to 300 resets the debounce timer.
    let mut sweep = base_ffm_inputs();
    sweep.hover_hwnd = Some(300);
    let s4 = ffm_step(sweep, Some((200, t0)), t0 + Duration::from_millis(50));
    assert_eq!(s4.next_pending, Some((300, t0 + Duration::from_millis(50))));
    assert_eq!(s4.focus_hwnd, None);
}

#[test]
fn ffm_respects_all_safety_guards() {
    let t0 = Instant::now();
    let pending = Some((200, t0));
    let later = t0 + FFM_DEBOUNCE + Duration::from_millis(20);

    let cases: [fn(&mut FfmInputs); 10] = [
        |i| i.enabled = false,
        |i| i.paused = true,
        |i| i.popup_open = true,
        |i| i.in_movesize = true,
        |i| i.alt_drag_active = true,
        |i| i.mouse_button_down = true,
        |i| i.any_fullscreen = true,
        |i| i.is_managed_hover = false,
        |i| i.is_hover_displayed = false,
        |i| i.hover_hwnd = None,
    ];

    for mutate in cases {
        let mut inp = base_ffm_inputs();
        mutate(&mut inp);
        let step = ffm_step(inp, pending, later);
        assert_eq!(step.next_pending, None);
        assert_eq!(step.focus_hwnd, None);
    }

    let mut same = base_ffm_inputs();
    same.hover_hwnd = Some(100);
    let step = ffm_step(same, pending, later);
    assert_eq!(step.next_pending, None);
    assert_eq!(step.focus_hwnd, None);
}

#[test]
fn alt_drag_start_and_continue_guards() {
    assert_eq!(
        alt_drag_start_kind(true, false, false, true, true, false),
        Some(AltDragKind::Move)
    );
    assert_eq!(
        alt_drag_start_kind(true, false, false, true, false, true),
        Some(AltDragKind::Resize)
    );
    assert_eq!(
        alt_drag_start_kind(false, false, false, true, true, false),
        None
    );
    assert_eq!(
        alt_drag_start_kind(true, true, false, true, true, false),
        None
    );
    assert_eq!(
        alt_drag_start_kind(true, false, true, true, true, false),
        None
    );
    assert_eq!(
        alt_drag_start_kind(true, false, false, false, true, false),
        None
    );
    assert_eq!(
        alt_drag_start_kind(true, false, false, true, false, false),
        None
    );

    assert!(alt_drag_can_start(AltDragKind::Move, WindowMode::Tiling));
    assert!(alt_drag_can_start(
        AltDragKind::Move,
        WindowMode::Floating(Rect::default())
    ));
    assert!(!alt_drag_can_start(
        AltDragKind::Move,
        WindowMode::Fullscreen
    ));
    assert!(!alt_drag_can_start(
        AltDragKind::Move,
        WindowMode::Minimized
    ));
    assert!(!alt_drag_can_start(AltDragKind::Resize, WindowMode::Tiling));
    assert!(alt_drag_can_start(
        AltDragKind::Resize,
        WindowMode::Floating(Rect::default())
    ));
    assert!(!alt_drag_can_start(
        AltDragKind::Resize,
        WindowMode::Fullscreen
    ));

    assert!(alt_drag_should_continue(
        true, false, false, true, true, false
    ));
    assert!(!alt_drag_should_continue(
        false, false, false, true, true, false
    ));
    assert!(!alt_drag_should_continue(
        true, true, false, true, true, false
    ));
    assert!(!alt_drag_should_continue(
        true, false, true, true, true, false
    ));
    assert!(!alt_drag_should_continue(
        true, false, false, false, true, false
    ));
    assert!(!alt_drag_should_continue(
        true, false, false, true, false, false
    ));
    assert!(!alt_drag_should_continue(
        true, false, false, true, true, true
    ));
}

#[test]
fn alt_drag_threshold_and_geometry_math() {
    assert!(!alt_drag_exceeded_threshold(
        (100, 100),
        (
            100 + ALT_DRAG_THRESHOLD_PX - 1,
            100 + ALT_DRAG_THRESHOLD_PX - 1
        )
    ));
    assert!(alt_drag_exceeded_threshold(
        (100, 100),
        (100 - ALT_DRAG_THRESHOLD_PX, 100)
    ));
    assert!(alt_drag_exceeded_threshold(
        (100, 100),
        (100, 100 + ALT_DRAG_THRESHOLD_PX)
    ));

    // Move works cleanly with signed negative multi-monitor coordinates.
    let start_rect = Rect {
        left: -1000,
        top: 100,
        right: -400,
        bottom: 500,
    };
    let moved = compute_alt_drag_rect(
        AltDragKind::Move,
        (-800, 200),
        start_rect,
        (0, 0),
        (-650, 150),
    );
    assert_eq!(
        moved,
        Rect {
            left: -850,
            top: 50,
            right: -250,
            bottom: 450,
        }
    );

    // Resize keeps top-left anchored and clamps to max(min_size, 120x80).
    let grown = compute_alt_drag_rect(
        AltDragKind::Resize,
        (500, 500),
        Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        },
        (240, 180),
        (620, 560),
    );
    assert_eq!(
        grown,
        Rect {
            left: 100,
            top: 100,
            right: 620,
            bottom: 460,
        }
    );

    let clamped = compute_alt_drag_rect(
        AltDragKind::Resize,
        (500, 500),
        Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        },
        (240, 180),
        (0, 0),
    );
    assert_eq!(
        clamped,
        Rect {
            left: 100,
            top: 100,
            right: 340,
            bottom: 280,
        }
    );

    let floor_clamped = compute_alt_drag_rect(
        AltDragKind::Resize,
        (500, 500),
        Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        },
        (0, 0),
        (0, 0),
    );
    assert_eq!(
        floor_clamped,
        Rect {
            left: 100,
            top: 100,
            right: 220,
            bottom: 180,
        }
    );
}

#[test]
fn float_window_at_preserves_current_rect() {
    let cfg = WmConfig::default();
    let mon = MonitorRect {
        id: "mon1".into(),
        device_name: "DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    };
    let mut tree = WmTree::new(vec![mon], &cfg);
    let r = Rect {
        left: 120,
        top: 60,
        right: 920,
        bottom: 660,
    };
    assert!(tree.add_window(11, "A".into(), "a.exe".into(), r, false, None));
    assert_eq!(tree.windows[&11].mode, WindowMode::Tiling);

    assert!(tree.float_window_at(11, r));
    assert_eq!(tree.windows[&11].mode, WindowMode::Floating(r));
    assert!(tree.workspaces["1"].floating_order.contains(&11));
    assert!(tree.workspaces["1"].root.is_none());

    // Calling again on an already-floating window is a no-op.
    assert!(!tree.float_window_at(11, r));

    // Fullscreen windows are not auto-floated.
    tree.toggle_fullscreen();
    assert!(!tree.float_window_at(11, r));
}
