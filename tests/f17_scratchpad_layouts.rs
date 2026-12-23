use frostbar::config::WmConfig;
use frostbar::wm::hotkeys::{match_hotkey, Modifiers};
use frostbar::wm::tree::{MonitorRect, Rect, WmTree};
use frostbar::wm::WmCommand;

fn monitors() -> Vec<MonitorRect> {
    vec![
        MonitorRect {
            id: "m0".into(),
            device_name: r"\\.\DISPLAY1".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96.0,
            is_primary: true,
        },
        MonitorRect {
            id: "m1".into(),
            device_name: r"\\.\DISPLAY2".into(),
            rect: Rect {
                left: -1080,
                top: -400,
                right: 0,
                bottom: 1520,
            },
            dpi: 120.0,
            is_primary: false,
        },
    ]
}

fn new_tree() -> WmTree {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    let rect = Rect {
        left: 50,
        top: 50,
        right: 650,
        bottom: 450,
    };
    assert!(tree.add_window(100, "A".into(), "app.exe".into(), rect, false, None));
    assert!(tree.add_window(101, "B".into(), "app.exe".into(), rect, false, None));
    tree
}

#[test]
fn move_to_scratchpad_hides_window() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    assert!(tree.move_to_scratchpad(100));
    assert_eq!(tree.scratchpad, vec![100]);
    assert!(!tree.scratchpad_visible);
    assert!(!tree.workspaces.values().any(|ws| ws.contains_hwnd(100)));

    let plan = tree.compute_layout(&cfg);
    assert!(plan.hide_hwnds.contains(&100));
    assert!(!plan.show_hwnds.contains(&100));
}

#[test]
fn toggle_scratchpad_shows_recentered_on_focused_monitor() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    assert!(
        !tree.toggle_scratchpad(),
        "empty scratchpad must not toggle"
    );
    assert!(tree.move_to_scratchpad(100));

    tree.focused_monitor_idx = 1; // m1 has negative coordinates
    assert!(tree.toggle_scratchpad());
    assert!(tree.scratchpad_visible);
    assert_eq!(tree.focused_hwnd, Some(100));

    let plan = tree.compute_layout(&cfg);
    assert!(plan.show_hwnds.contains(&100));
    assert!(!plan.hide_hwnds.contains(&100));
    let placement = plan
        .placements
        .iter()
        .find(|p| p.hwnd == 100 && p.visible)
        .expect("scratchpad placement");
    assert!(placement.is_floating);
    let m1 = monitors()[1].rect;
    let (cx, cy) = placement.rect.center();
    assert!(
        m1.contains_point(cx, cy),
        "rect not on m1: {:?}",
        placement.rect
    );
    let (mx, my) = m1.center();
    assert!((cx - mx).abs() <= 1 && (cy - my).abs() <= 1);

    assert!(tree.toggle_scratchpad());
    assert!(!tree.scratchpad_visible);
    let plan = tree.compute_layout(&cfg);
    assert!(plan.hide_hwnds.contains(&100));
    assert!(!plan.show_hwnds.contains(&100));
}

#[test]
fn removing_scratchpad_window_leaves_no_dangling_hwnd() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    assert!(tree.move_to_scratchpad(100));
    tree.focused_monitor_idx = 1;
    assert!(tree.toggle_scratchpad());

    assert!(tree.remove_window(100));
    assert!(tree.scratchpad.is_empty());
    assert!(!tree.scratchpad_visible);
    assert!(!tree.windows.contains_key(&100));
    assert_ne!(tree.focused_hwnd, Some(100));
    assert!(!tree.toggle_scratchpad());

    let plan = tree.compute_layout(&cfg);
    assert!(!plan.show_hwnds.contains(&100));
    assert!(!plan.hide_hwnds.contains(&100));
    assert!(plan.placements.iter().all(|p| p.hwnd != 100));
}

#[test]
fn scratchpad_hotkeys_and_parsing() {
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey(0xBD, alt, false, false, "wt"),
        Some(WmCommand::ToggleScratchpad)
    );
    assert_eq!(
        match_hotkey(0xBD, alt_shift, false, false, "wt"),
        Some(WmCommand::MoveToScratchpad)
    );
    assert_eq!(
        WmCommand::parse("toggle-scratchpad"),
        Some(WmCommand::ToggleScratchpad)
    );
    assert_eq!(
        WmCommand::parse("move-to-scratchpad"),
        Some(WmCommand::MoveToScratchpad)
    );
}
