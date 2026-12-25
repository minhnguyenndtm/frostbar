use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{BspNode, LayoutMode, MonitorRect, Rect, WindowMode, WmTree};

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

fn rect0() -> Rect {
    Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    }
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

/// Builds a workspace "1" with `n` tiled windows (hwnds 1..=n) in MasterStack layout.
fn master_tree(n: isize) -> WmTree {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    for h in 1..=n {
        assert!(tree.add_window(h, format!("W{h}"), "w.exe".into(), rect0(), false, None));
    }
    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.55 };
    tree
}

fn expected_master_right(usable: Rect, gap: i32, ratio: f32) -> i32 {
    usable.left + (((usable.width() - gap).max(0) as f32) * ratio).round() as i32
}

fn indicator(tree: &WmTree) -> Option<String> {
    tree.to_wm_state()
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .find(|w| w.name == "1")
        .and_then(|w| w.monocle_indicator.clone())
}

#[test]
fn master_stack_zero_windows_yields_no_rects() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    assert!(tree.focus_workspace("1"));
    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.55 };
    assert!(tree.current_tiled_rects("1", &cfg).is_empty());
    let plan = tree.compute_layout(&cfg);
    assert!(plan.show_hwnds.is_empty());
}

#[test]
fn master_stack_two_windows_split_master_and_stack() {
    let cfg = WmConfig::default();
    let tree = master_tree(2);
    let usable = tree.usable_area(&monitors()[0], &cfg);
    let gap = tree.scaled_inner_gap(&monitors()[0], &cfg);
    let rects = tree.current_tiled_rects("1", &cfg);
    assert_eq!(rects.len(), 2);

    let master = rects.iter().find(|(h, _)| *h == 1).unwrap().1;
    let stack = rects.iter().find(|(h, _)| *h == 2).unwrap().1;
    assert_eq!(master.left, usable.left);
    assert_eq!(master.top, usable.top);
    assert_eq!(master.bottom, usable.bottom);
    assert_eq!(master.right, expected_master_right(usable, gap, 0.55));
    assert_eq!(stack.left, master.right + gap);
    assert_eq!(stack.right, usable.right);
    assert_eq!(stack.top, usable.top);
    assert_eq!(stack.bottom, usable.bottom);
}

#[test]
fn master_stack_five_windows_stack_is_stacked_without_gaps_overlap() {
    let cfg = WmConfig::default();
    let tree = master_tree(5);
    let usable = tree.usable_area(&monitors()[0], &cfg);
    let gap = tree.scaled_inner_gap(&monitors()[0], &cfg);
    let rects = tree.current_tiled_rects("1", &cfg);
    assert_eq!(rects.len(), 5);

    let master = rects.iter().find(|(h, _)| *h == 1).unwrap().1;
    assert_eq!(master.top, usable.top);
    assert_eq!(master.bottom, usable.bottom);

    let stack: Vec<Rect> = rects
        .iter()
        .filter(|(h, _)| *h != 1)
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(stack.len(), 4);
    assert_eq!(stack[0].top, usable.top);
    assert_eq!(stack[3].bottom, usable.bottom);
    for s in &stack {
        assert_eq!(s.left, master.right + gap);
        assert_eq!(s.right, usable.right);
        assert!(s.top < s.bottom);
    }
    for pair in stack.windows(2) {
        assert_eq!(pair[1].top, pair[0].bottom + gap);
    }
}

#[test]
fn master_ratio_is_clamped_to_quarter_and_four_fifths() {
    let cfg = WmConfig::default();
    let mut tree = master_tree(2);
    let usable = tree.usable_area(&monitors()[0], &cfg);
    let gap = tree.scaled_inner_gap(&monitors()[0], &cfg);

    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.0 };
    let low = tree.current_tiled_rects("1", &cfg);
    let low_master = low.iter().find(|(h, _)| *h == 1).unwrap().1;
    assert_eq!(low_master.right, expected_master_right(usable, gap, 0.25));

    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 1.0 };
    let high = tree.current_tiled_rects("1", &cfg);
    let high_master = high.iter().find(|(h, _)| *h == 1).unwrap().1;
    assert_eq!(high_master.right, expected_master_right(usable, gap, 0.80));
}

#[test]
fn master_stack_swap_master_respects_master_stack_and_floating_rules() {
    let mut tree = master_tree(3);
    let cfg = WmConfig::default();
    let before = tree.current_tiled_rects("1", &cfg);
    let master = before[0].0;
    let stack_first = before[1].0;

    tree.focused_hwnd = Some(master);
    assert!(!tree.swap_master(), "master focus must not swap");

    tree.focused_hwnd = Some(stack_first);
    assert!(tree.swap_master(), "stack focus must swap with master");
    let after = tree.current_tiled_rects("1", &cfg);
    assert_eq!(after[0].0, stack_first);

    assert!(tree.add_window(99, "F".into(), "f.exe".into(), rect0(), true, None));
    tree.focused_hwnd = Some(99);
    assert!(!tree.swap_master(), "floating focus must not swap");
}

#[test]
fn master_stack_closing_master_promotes_stack_window() {
    let cfg = WmConfig::default();
    let mut tree = master_tree(3);
    let usable = tree.usable_area(&monitors()[0], &cfg);
    let before = tree.current_tiled_rects("1", &cfg);
    let master = before[0].0;
    let promoted = before[1].0;

    assert!(tree.remove_window(master));
    let after = tree.current_tiled_rects("1", &cfg);
    let gap = tree.scaled_inner_gap(&monitors()[0], &cfg);
    assert_eq!(after.len(), 2);
    assert_eq!(after[0].0, promoted);
    assert_eq!(after[0].1.left, usable.left);
    assert_eq!(after[0].1.top, usable.top);
    assert_eq!(after[0].1.bottom, usable.bottom);
    assert_eq!(after[0].1.right, expected_master_right(usable, gap, 0.55));
    assert_ne!(after[0].1.right, usable.right);
}

#[test]
fn cycle_layout_walks_bsp_master_grid_monocle_and_back() {
    let mut tree = new_tree();
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::Bsp
    );
    assert!(tree.cycle_layout());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.55 }
    );
    assert!(tree.cycle_layout());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::Grid
    );
    assert!(tree.cycle_layout());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::Monocle
    );
    assert!(tree.cycle_layout());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::Bsp
    );
}

#[test]
fn monocle_indicator_counts_only_visible_tiled_windows() {
    let cfg = WmConfig::default();
    let mut tree = new_tree(); // tiled 100, 101
    assert!(tree.add_window(102, "C".into(), "c.exe".into(), rect0(), false, None));
    assert!(tree.add_window(103, "F".into(), "f.exe".into(), rect0(), true, None));
    assert!(tree.add_window(104, "S".into(), "s.exe".into(), rect0(), false, None));
    assert!(tree.move_to_scratchpad(104));
    assert!(tree.set_minimized(101, true));
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Monocle;

    // Visible tiled leaves: 100 and 102 only (floating 103, minimized 101, scratchpad 104 excluded).
    tree.focused_hwnd = Some(102);
    assert_eq!(indicator(&tree), Some("[2/2]".to_string()));
    tree.focused_hwnd = Some(100);
    assert_eq!(indicator(&tree), Some("[1/2]".to_string()));

    let plan = tree.compute_layout(&cfg);
    assert!(plan.show_hwnds.contains(&103));
    assert!(!plan.show_hwnds.contains(&104));
    assert!(plan.hide_hwnds.contains(&104));
    assert!(!plan.show_hwnds.contains(&101));

    assert!(tree.set_minimized(101, false));
    tree.focused_hwnd = Some(101);
    assert_eq!(indicator(&tree), Some("[2/3]".to_string()));
}

#[test]
fn toggle_scratchpad_on_empty_returns_false() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    assert!(!tree.toggle_scratchpad());
    assert!(!tree.scratchpad_visible);
    assert!(tree.scratchpad.is_empty());
}

#[test]
fn scratchpad_recenters_onto_focused_monitor_across_monitors() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    assert!(tree.move_to_scratchpad(100));
    let scratch_size = match tree.windows[&100].mode {
        WindowMode::Floating(r) => (r.width(), r.height()),
        _ => panic!("scratchpad window must be floating"),
    };
    assert_eq!(scratch_size, (1152, 648));

    tree.focused_monitor_idx = 1;
    assert!(tree.toggle_scratchpad());
    let plan = tree.compute_layout(&cfg);
    let placement = plan
        .placements
        .iter()
        .find(|p| p.hwnd == 100 && p.visible)
        .expect("scratchpad placement on m1");
    let m1 = monitors()[1].rect;
    let on_m1 = m1.centered(scratch_size.0, scratch_size.1);
    assert_eq!(placement.rect, on_m1);
    assert!(m1.contains_point(placement.rect.left, placement.rect.top));
    let resized = (on_m1.width(), on_m1.height());
    assert_eq!(resized.0, m1.width());

    assert!(tree.toggle_scratchpad());
    tree.focused_monitor_idx = 0;
    assert!(tree.toggle_scratchpad());
    let plan = tree.compute_layout(&cfg);
    let placement = plan
        .placements
        .iter()
        .find(|p| p.hwnd == 100 && p.visible)
        .expect("scratchpad placement on m0");
    let m0 = monitors()[0].rect;
    assert_eq!(placement.rect, m0.centered(resized.0, resized.1));
    assert!(m0.contains_point(placement.rect.left, placement.rect.top));
}

#[test]
fn removing_hidden_scratchpad_window_leaves_no_dangling_hwnd() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    assert!(tree.move_to_scratchpad(100));
    assert!(!tree.scratchpad_visible);

    assert!(tree.remove_window(100));
    assert!(tree.scratchpad.is_empty());
    assert!(!tree.windows.contains_key(&100));
    assert!(!tree.workspaces.values().any(|ws| ws.contains_hwnd(100)));
    assert_ne!(tree.focused_hwnd, Some(100));
    assert!(!tree.toggle_scratchpad());

    let plan = tree.compute_layout(&cfg);
    assert!(!plan.show_hwnds.contains(&100));
    assert!(!plan.hide_hwnds.contains(&100));
    assert!(plan.placements.iter().all(|p| p.hwnd != 100));
}

#[test]
fn moving_already_scratchpad_window_is_idempotent() {
    let mut tree = new_tree();
    assert!(tree.move_to_scratchpad(100));
    let mode_before = tree.windows[&100].mode;
    assert!(matches!(mode_before, WindowMode::Floating(_)));

    assert!(tree.move_to_scratchpad(100));
    assert_eq!(tree.scratchpad, vec![100]);
    assert_eq!(tree.windows[&100].mode, mode_before);
    assert!(!tree.scratchpad_visible);
    assert!(!tree.workspaces.values().any(|ws| ws.contains_hwnd(100)));
}

#[test]
fn balance_tree_resets_split_ratio_to_even() {
    let mut tree = new_tree();
    {
        let root = tree.workspaces.get_mut("1").unwrap().root.as_mut().unwrap();
        match root {
            BspNode::Split { ratio, .. } => *ratio = 0.9,
            BspNode::Leaf(_) => panic!("two windows must form a split"),
        }
    }
    assert!(tree.balance_tree());
    let root = tree.workspaces.get("1").unwrap().root.as_ref().unwrap();
    match root {
        BspNode::Split { ratio, .. } => assert!((ratio - 0.5).abs() < 1e-6),
        BspNode::Leaf(_) => panic!("expected split root"),
    }
}
