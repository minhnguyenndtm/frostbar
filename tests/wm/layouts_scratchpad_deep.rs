use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{
    BspNode, Direction, LayoutMode, MonitorRect, Rect, SplitDir, WindowMode, WmTree,
};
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

fn add_ws_window(tree: &mut WmTree, hwnd: isize, ws: &str, floating: bool) {
    assert!(tree.add_window(
        hwnd,
        format!("W{hwnd}"),
        "w.exe".into(),
        rect0(),
        floating,
        Some(ws)
    ));
}

fn rect_of(tree: &WmTree, cfg: &WmConfig, ws: &str, hwnd: isize) -> Rect {
    tree.current_tiled_rects(ws, cfg)
        .into_iter()
        .find(|(h, _)| *h == hwnd)
        .map(|(_, r)| r)
        .expect("placed window")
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

#[test]
fn method1_one_two_plus_vertical_workspace_builds_two_by_two() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    // ws1 starts as 1|2 (100 left, 101 right); D arrives on ws2.
    add_ws_window(&mut tree, 103, "2", false);
    assert!(tree.set_focus(100));
    assert_eq!(tree.tiling_direction, SplitDir::Horizontal);
    tree.toggle_tiling_dir();
    assert_eq!(tree.tiling_direction, SplitDir::Vertical);
    assert!(tree.move_window_to_workspace(103, "1", false));

    let a = rect_of(&tree, &cfg, "1", 100);
    let d = rect_of(&tree, &cfg, "1", 103);
    let b = rect_of(&tree, &cfg, "1", 101);
    // Left column has 100 above 103, right column is 101.
    assert_eq!(a.left, d.left);
    assert_eq!(a.right, d.right);
    assert!(a.bottom < d.top);
    assert_eq!(
        d.top,
        a.bottom + tree.scaled_inner_gap(&monitors()[0], &cfg)
    );
    assert!(b.left > a.right);
    assert_eq!(b.top, a.top);
    assert_eq!(b.bottom, d.bottom);
}

#[test]
fn method2_merge_direction_left_turns_one_three_into_two_by_two() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_ws_window(&mut tree, 1, "1", false);
    add_ws_window(&mut tree, 2, "1", false);
    tree.toggle_tiling_dir();
    add_ws_window(&mut tree, 3, "1", false);
    add_ws_window(&mut tree, 4, "2", false);
    assert!(tree.move_window_to_workspace(4, "1", false));

    // 1 on the left, 2/3/4 stacked on the right: 1|3.
    let r1 = rect_of(&tree, &cfg, "1", 1);
    let r2 = rect_of(&tree, &cfg, "1", 2);
    let r3 = rect_of(&tree, &cfg, "1", 3);
    let r4 = rect_of(&tree, &cfg, "1", 4);
    assert_eq!(r2.left, r3.left);
    assert_eq!(r3.left, r4.left);
    assert!(r1.right < r2.left);
    assert!(r2.top < r3.top && r3.top < r4.top);

    assert!(tree.set_focus(4));
    assert!(tree.merge_direction(Direction::Left, &cfg));
    let r1 = rect_of(&tree, &cfg, "1", 1);
    let r2 = rect_of(&tree, &cfg, "1", 2);
    let r3 = rect_of(&tree, &cfg, "1", 3);
    let r4 = rect_of(&tree, &cfg, "1", 4);
    // 2|2: left column 1/4, right column 2/3.
    assert_eq!(r1.left, r4.left);
    assert_eq!(r1.right, r4.right);
    assert!(r1.bottom < r4.top);
    assert_eq!(r2.left, r3.left);
    assert_eq!(r2.right, r3.right);
    assert!(r2.bottom < r3.top);
    assert!(r1.right < r2.left);
    assert_eq!(r1.top, r2.top);
    assert_eq!(r4.bottom, r3.bottom);
}

#[test]
fn outer_edge_merge_direction_up_and_left_promote_panes() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_ws_window(&mut tree, 1, "1", false);
    add_ws_window(&mut tree, 2, "1", false);
    tree.toggle_tiling_dir();
    add_ws_window(&mut tree, 3, "1", false);
    // 1|2, then 3 stacked under 2; 4 joins 1's column -> 2|2 (left 1/4, right 2/3).
    assert!(tree.set_focus(1));
    add_ws_window(&mut tree, 4, "1", false);
    assert!(tree.set_focus(4));
    // 4 is not on the outer left edge yet; merge Left promotes it out of the column.
    assert!(tree.merge_direction(Direction::Left, &cfg));
    let root = tree.workspaces["1"].root.as_ref().unwrap();
    assert!(root.is_outermost_edge(4, Direction::Left));
    let r1 = rect_of(&tree, &cfg, "1", 1);
    let r4 = rect_of(&tree, &cfg, "1", 4);
    assert!(r4.left < r1.left);
    assert_eq!(r4.top, r1.top);
    assert_eq!(r4.bottom, r1.bottom);

    // 1/3 -> 2/2 via merge_direction(Up).
    let mut tree2 = WmTree::new(monitors(), &cfg);
    add_ws_window(&mut tree2, 1, "1", false);
    tree2.toggle_tiling_dir();
    add_ws_window(&mut tree2, 2, "1", false);
    tree2.toggle_tiling_dir();
    add_ws_window(&mut tree2, 3, "1", false);
    add_ws_window(&mut tree2, 4, "1", false);
    // Layout: 1 on top; 2|3|4 in a row below (1/3).
    let top = rect_of(&tree2, &cfg, "1", 1);
    let row = [
        rect_of(&tree2, &cfg, "1", 2),
        rect_of(&tree2, &cfg, "1", 3),
        rect_of(&tree2, &cfg, "1", 4),
    ];
    assert!(row.iter().all(|r| r.left > top.left || r.right < top.right));
    assert!(row
        .iter()
        .all(|r| r.left >= top.left && r.right <= top.right));
    assert!(row.iter().all(|r| r.top > top.top));
    assert!(tree2.set_focus(4));
    assert!(tree2.merge_direction(Direction::Up, &cfg));
    let a = rect_of(&tree2, &cfg, "1", 1);
    let b = rect_of(&tree2, &cfg, "1", 4);
    let c = rect_of(&tree2, &cfg, "1", 2);
    let d = rect_of(&tree2, &cfg, "1", 3);
    // 2x2: top row 1|4, bottom row 2|3.
    assert_eq!(a.top, b.top);
    assert_eq!(a.bottom, b.bottom);
    assert!(a.right < b.left);
    assert_eq!(c.top, d.top);
    assert_eq!(c.bottom, d.bottom);
    assert!(c.right < d.left);
    assert!(a.bottom < c.top);
    assert_eq!(a.left, c.left);
    assert_eq!(b.right, d.right);
}

#[test]
fn resize_edge_bsp_moves_dividers_in_arrow_directions() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_ws_window(&mut tree, 1, "1", false);
    add_ws_window(&mut tree, 2, "1", false);
    tree.toggle_tiling_dir();
    add_ws_window(&mut tree, 3, "1", false);
    // Root horizontal: 1 | (2/3).

    // Left pane grows -> divider moves right.
    assert!(tree.set_focus(1));
    let before = rect_of(&tree, &cfg, "1", 1).right;
    assert!(tree.resize_edge(5.0, 0.0, &cfg));
    let after = rect_of(&tree, &cfg, "1", 1).right;
    assert!(after > before);

    // Right pane shrinks from its left edge -> divider moves left.
    assert!(tree.set_focus(2));
    let before = rect_of(&tree, &cfg, "1", 2).left;
    assert!(tree.resize_edge(-5.0, 0.0, &cfg));
    let after = rect_of(&tree, &cfg, "1", 2).left;
    assert!(after < before);

    // Top-right pane grows -> vertical divider moves down.
    assert!(tree.set_focus(2));
    let before = rect_of(&tree, &cfg, "1", 2).bottom;
    assert!(tree.resize_edge(0.0, 5.0, &cfg));
    let after = rect_of(&tree, &cfg, "1", 2).bottom;
    assert!(after > before);

    // Bottom-right pane shrinks from its top edge -> divider moves up.
    assert!(tree.set_focus(3));
    let before = rect_of(&tree, &cfg, "1", 3).top;
    assert!(tree.resize_edge(0.0, -5.0, &cfg));
    let after = rect_of(&tree, &cfg, "1", 3).top;
    assert!(after < before);
}

#[test]
fn resize_edge_grid_aligns_columns_shifts_rows_and_balance_resets() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    for h in 1..=4 {
        add_ws_window(&mut tree, h, "1", false);
    }
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Grid;
    assert!(tree.set_focus(1));

    let before = tree.current_tiled_rects("1", &cfg);
    let row0_before = rect_of(&tree, &cfg, "1", 1);
    let row1_before = rect_of(&tree, &cfg, "1", 3);

    assert!(tree.resize_edge(5.0, 5.0, &cfg));
    let after = tree.current_tiled_rects("1", &cfg);
    assert_eq!(after.len(), 4);
    let r1 = rect_of(&tree, &cfg, "1", 1);
    let r2 = rect_of(&tree, &cfg, "1", 2);
    let r3 = rect_of(&tree, &cfg, "1", 3);
    let r4 = rect_of(&tree, &cfg, "1", 4);
    // Column divider stays aligned across both rows and shifted horizontally.
    assert_eq!(
        r1.right,
        r2.left - tree.scaled_inner_gap(&monitors()[0], &cfg)
    );
    assert_eq!(
        r3.right,
        r4.left - tree.scaled_inner_gap(&monitors()[0], &cfg)
    );
    assert_eq!(r1.right, r3.right);
    assert_ne!(r1.right, row0_before.right);
    // Row divider shifted vertically.
    assert!(r1.bottom != row0_before.bottom || r3.top != row1_before.top);
    assert_eq!(
        r1.bottom,
        r3.top - tree.scaled_inner_gap(&monitors()[0], &cfg)
    );
    assert_eq!(
        r2.bottom,
        r4.top - tree.scaled_inner_gap(&monitors()[0], &cfg)
    );
    assert_eq!(r1.bottom, r2.bottom);
    assert_eq!(r3.top, r4.top);
    assert!(!tree.workspaces["1"].grid_row_weights.is_empty());
    assert!(!tree.workspaces["1"].grid_col_weights.is_empty());
    assert_eq!(before.len(), after.len());

    assert!(tree.balance_tree());
    assert!(tree.workspaces["1"].grid_row_weights.is_empty());
    assert!(tree.workspaces["1"].grid_col_weights.is_empty());
    let balanced = tree.current_tiled_rects("1", &cfg);
    let b1 = balanced.iter().find(|(h, _)| *h == 1).unwrap().1;
    let b3 = balanced.iter().find(|(h, _)| *h == 3).unwrap().1;
    assert_eq!(b1.right, row0_before.right);
    assert_eq!(b3.top, row1_before.top);
}

#[test]
fn resize_edge_master_stack_adjusts_ratio_and_stack_weights() {
    let cfg = WmConfig::default();
    let mut tree = master_tree(4);
    assert!(tree.set_focus(1));
    let before_master = rect_of(&tree, &cfg, "1", 1).right;
    assert!(tree.resize_edge(5.0, 0.0, &cfg));
    let LayoutMode::MasterStack { master_ratio } = tree.workspaces["1"].layout_mode else {
        panic!("master stack mode expected");
    };
    assert!(master_ratio > 0.55);
    assert!(rect_of(&tree, &cfg, "1", 1).right > before_master);

    // Stack pane 2 adjusts vertical weights.
    assert!(tree.set_focus(2));
    let before_stack = rect_of(&tree, &cfg, "1", 2).bottom;
    assert!(tree.resize_edge(0.0, 5.0, &cfg));
    assert!(!tree.workspaces["1"].stack_weights.is_empty());
    assert!(tree.workspaces["1"].stack_weights[0] > 1.0);
    let after_stack = rect_of(&tree, &cfg, "1", 2).bottom;
    assert_ne!(before_stack, after_stack);

    assert!(tree.balance_tree());
    assert_eq!(
        tree.workspaces["1"].layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.55 }
    );
    assert!(tree.workspaces["1"].stack_weights.is_empty());
}

#[test]
fn resize_edge_floating_adjusts_and_clamps_to_monitor_and_min_size() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    add_ws_window(&mut tree, 9, "1", true);
    tree.windows.get_mut(&9).unwrap().mode = WindowMode::Floating(Rect {
        left: 800,
        top: 400,
        right: 1000,
        bottom: 600,
    });
    assert!(tree.set_focus(9));

    assert!(tree.resize_edge(10.0, 10.0, &cfg));
    let WindowMode::Floating(grown) = tree.windows[&9].mode else {
        panic!("floating window expected");
    };
    assert!(grown.width() > 200);
    assert!(grown.height() > 200);

    // Huge growth clamps to monitor bounds.
    assert!(tree.resize_edge(500.0, 500.0, &cfg));
    let WindowMode::Floating(big) = tree.windows[&9].mode else {
        panic!("floating window expected");
    };
    let mon = monitors()[0].rect;
    assert!(big.left >= mon.left && big.right <= mon.right);
    assert!(big.top >= mon.top && big.bottom <= mon.bottom);
    assert_eq!(big.width(), mon.width());
    assert_eq!(big.height(), mon.height());

    // Minimum size clamps shrink; default floor is 160x120 when min_size is unset.
    tree.windows.get_mut(&9).unwrap().min_size = (700, 500);
    assert!(tree.resize_edge(-500.0, -500.0, &cfg));
    let WindowMode::Floating(minimum) = tree.windows[&9].mode else {
        panic!("floating window expected");
    };
    assert_eq!(minimum.width(), 700);
    assert_eq!(minimum.height(), 500);
    assert!(minimum.left >= mon.left && minimum.right <= mon.right);
    assert!(minimum.top >= mon.top && minimum.bottom <= mon.bottom);

    tree.windows.get_mut(&9).unwrap().min_size = (0, 0);
    assert!(tree.resize_edge(-500.0, -500.0, &cfg));
    let WindowMode::Floating(floor) = tree.windows[&9].mode else {
        panic!("floating window expected");
    };
    assert_eq!(floor.width(), 160);
    assert_eq!(floor.height(), 120);
}

#[test]
fn resize_step_normalization_clamps_nan_and_parses_resize_edge_command() {
    let mut cfg = WmConfig::default();
    assert_eq!(cfg.resize_step, 5.0);
    for (value, expected) in [(0.0, 1.0), (30.0, 25.0), (f32::NAN, 5.0)] {
        cfg.resize_step = value;
        cfg.normalize();
        assert_eq!(cfg.resize_step, expected, "resize_step {value}");
    }
    assert_eq!(
        WmCommand::parse("resize-edge --x -5% --y 10%"),
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 10.0
        })
    );
    assert_eq!(WmCommand::parse("resize-edge --x 0 --y 0"), None);
}
