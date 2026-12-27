use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{Direction, LayoutMode, Rect, SplitDir, WindowMode, WmTree};
use frostbar::wm::WmCommand;

use super::{master_tree, monitors, new_tree, rect0};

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
