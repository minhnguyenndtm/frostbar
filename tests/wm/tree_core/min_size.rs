use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{BspNode, Direction, MonitorRect, Rect, SplitDir, WindowMode, WmTree};

use super::display2_neg;

fn split(dir: SplitDir, ratio: f32, first: BspNode, second: BspNode) -> BspNode {
    BspNode::Split {
        dir,
        ratio,
        first: Box::new(first),
        second: Box::new(second),
    }
}

#[test]
fn b015_three_horizontal_windows_balance_and_borrow_min_width() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    // Open A, B, then focus A and open C (exact trigger that produced 25/25/50 before).
    tree.add_window(
        1,
        "Antigravity".into(),
        "Antigravity.exe".into(),
        Rect::default(),
        false,
        None,
    );
    tree.add_window(
        2,
        "Edge".into(),
        "msedge.exe".into(),
        Rect::default(),
        false,
        None,
    );
    tree.set_focus(1);
    tree.add_window(
        3,
        "arke".into(),
        "arke.exe".into(),
        Rect::default(),
        false,
        None,
    );

    // Without min sizes, all 3 windows split 1/3 - 1/3 - 1/3 (usable 1904, gaps 16 -> 1888).
    let equal = tree.compute_layout(&cfg);
    let widths_eq: Vec<i32> = [1, 3, 2]
        .iter()
        .map(|h| {
            equal
                .placements
                .iter()
                .find(|p| p.hwnd == *h)
                .unwrap()
                .rect
                .width()
        })
        .collect();
    assert_eq!(widths_eq.iter().sum::<i32>() + 16, 1904);
    assert!(
        widths_eq.iter().all(|&w| (629..=630).contains(&w)),
        "{widths_eq:?}"
    );

    // Apply exact visible minimum widths measured on DISPLAY2: 502, 722, 543.
    assert!(tree.set_min_size(1, 502, 394));
    assert!(tree.set_min_size(3, 722, 474));
    assert!(tree.set_min_size(2, 543, 148));
    assert!(!tree.set_min_size(3, 722, 474));

    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let r3 = plan.placements.iter().find(|p| p.hwnd == 3).unwrap();
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    assert!(!r1.is_floating && !r3.is_floating && !r2.is_floating);
    assert_eq!(r1.rect.left, -1072);
    assert_eq!(r1.rect.width(), 583);
    assert_eq!(r3.rect.left - r1.rect.right, 8);
    assert_eq!(r3.rect.width(), 722);
    assert_eq!(r2.rect.left - r3.rect.right, 8);
    assert_eq!(r2.rect.width(), 583);
    assert_eq!(r2.rect.right, 832);
}

#[test]
fn b015_min_size_overflow_reflows_to_rows_and_recovers_on_close() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    // 700 + 750 + 700 + 16 = 2166 > 1904, but 2 rows fit vertically (480 + 8 + 400 = 888 <= 1026).
    tree.set_min_size(1, 700, 400);
    tree.set_min_size(2, 750, 480);
    tree.set_min_size(3, 700, 400);

    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap();
    let r3 = plan.placements.iter().find(|p| p.hwnd == 3).unwrap();
    assert!(!r1.is_floating && !r2.is_floating && !r3.is_floating);
    assert_eq!(r1.rect.top, r2.rect.top);
    assert_eq!(r2.rect.left - r1.rect.right, 8);
    assert!(r1.rect.width() >= 700 && r2.rect.width() >= 750);
    assert_eq!(r3.rect.top - r1.rect.bottom, 8);
    assert_eq!(r3.rect.width(), 1904);
    assert!(r3.rect.bottom <= -8);

    // Closing B returns A and C to a single horizontal row without changing their mode.
    assert!(tree.remove_window(2));
    let plan2 = tree.compute_layout(&cfg);
    let a = plan2.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let c = plan2.placements.iter().find(|p| p.hwnd == 3).unwrap().rect;
    assert_eq!(a.top, c.top);
    assert_eq!(a.width(), 948);
    assert_eq!(c.width(), 948);
    assert_eq!(c.left - a.right, 8);
}

#[test]
fn b015_two_dimensional_overflow_temp_floats_without_mutating_mode() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    for id in [1, 2, 3, 4] {
        tree.add_window(
            id,
            "Big".into(),
            "big.exe".into(),
            Rect::default(),
            false,
            None,
        );
        tree.set_min_size(id, 1000, 600);
    }
    let plan = tree.compute_layout(&cfg);
    assert_eq!(plan.placements.len(), 4);
    let tiled: Vec<_> = plan.placements.iter().filter(|p| !p.is_floating).collect();
    let temp_floats: Vec<_> = plan.placements.iter().filter(|p| p.is_floating).collect();
    assert_eq!(tiled.len(), 1);
    assert_eq!(temp_floats.len(), 3);
    // Underlying tree mode stays Tiling so closing siblings restores tiling cleanly.
    for id in [1, 2, 3, 4] {
        assert_eq!(tree.windows[&id].mode, WindowMode::Tiling);
    }
    for f in temp_floats {
        assert!(
            f.rect.left >= -1072
                && f.rect.top >= -1034
                && f.rect.right <= 832
                && f.rect.bottom <= -8
        );
    }

    // Lone window wider than monitor stays tiled at usable area rather than shrinking to floating.
    tree.remove_window(2);
    tree.remove_window(3);
    tree.remove_window(4);
    tree.set_min_size(1, 2400, 1400);
    let lone = &tree.compute_layout(&cfg).placements[0];
    assert!(!lone.is_floating);
    assert_eq!(lone.rect.width(), 1904);
}

#[test]
fn b015_minimize_middle_and_resize_respect_min_size() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    tree.set_min_size(3, 722, 474);

    // Minimizing middle leaf 3 splits remaining 1 and 2 evenly 50/50.
    assert!(tree.set_minimized(3, true));
    let plan = tree.compute_layout(&cfg);
    let r1 = plan.placements.iter().find(|p| p.hwnd == 1).unwrap().rect;
    let r2 = plan.placements.iter().find(|p| p.hwnd == 2).unwrap().rect;
    assert_eq!(r1.width(), 948);
    assert_eq!(r2.width(), 948);

    // Restoring 3 and shrinking it heavily via resize never pushes 3 below 722 px.
    assert!(tree.set_minimized(3, false));
    tree.set_focus(3);
    for _ in 0..20 {
        tree.resize_focused(-5.0, 0.0);
    }
    let plan2 = tree.compute_layout(&cfg);
    let r3 = plan2.placements.iter().find(|p| p.hwnd == 3).unwrap().rect;
    assert!(r3.width() >= 722, "expected >= 722, got {}", r3.width());
}

#[test]
fn b015_nested_perpendicular_split_rebalances_only_same_dir_run() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![display2_neg()], &cfg);
    tree.add_window(1, "A".into(), "a.exe".into(), Rect::default(), false, None);
    tree.add_window(2, "B".into(), "b.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.resize_focused(15.0, 0.0); // root H ratio = 0.65
    let before = tree.compute_layout(&cfg);
    let b_before = before
        .placements
        .iter()
        .find(|p| p.hwnd == 2)
        .unwrap()
        .rect
        .width();

    // Split inside A vertically into A, C, D; root H split width of B must remain unchanged.
    tree.toggle_tiling_dir();
    tree.add_window(3, "C".into(), "c.exe".into(), Rect::default(), false, None);
    tree.set_focus(1);
    tree.add_window(4, "D".into(), "d.exe".into(), Rect::default(), false, None);

    let after = tree.compute_layout(&cfg);
    let b_after = after
        .placements
        .iter()
        .find(|p| p.hwnd == 2)
        .unwrap()
        .rect
        .width();
    assert_eq!(b_after, b_before);
    let heights: Vec<i32> = [1, 4, 3]
        .iter()
        .map(|h| {
            after
                .placements
                .iter()
                .find(|p| p.hwnd == *h)
                .unwrap()
                .rect
                .height()
        })
        .collect();
    assert!(
        heights.iter().all(|&h| (336..=338).contains(&h)),
        "{heights:?}"
    );
}

#[test]
fn layout_with_zero_min_sibling_stays_inside_usable_area() {
    let cfg = WmConfig::default();
    let laptop = MonitorRect {
        id: "\\\\.\\DISPLAY1".into(),
        device_name: "\\\\.\\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1366,
            bottom: 768,
        },
        dpi: 96.0,
        is_primary: true,
    };
    let mut tree = WmTree::new(vec![laptop.clone()], &cfg);
    tree.toggle_tiling_dir();
    tree.add_window(103, "A".into(), "app".into(), Rect::default(), false, None);
    tree.set_min_size(103, 0, 200);
    tree.add_window(105, "B".into(), "app".into(), Rect::default(), false, None);
    tree.toggle_tiling_dir();
    tree.add_window(106, "C".into(), "app".into(), Rect::default(), false, None);
    tree.set_min_size(106, 800, 600);
    tree.add_window(
        114,
        "D".into(),
        "app".into(),
        Rect::default(),
        false,
        Some("1"),
    );

    let usable = tree.usable_area(&laptop, &cfg);
    let plan = tree.compute_layout(&cfg);
    for p in plan
        .placements
        .iter()
        .filter(|p| p.visible && !p.is_floating && !p.is_fullscreen)
    {
        assert!(p.rect.left >= usable.left && p.rect.right <= usable.right);
        assert!(p.rect.top >= usable.top && p.rect.bottom <= usable.bottom);
    }
}

#[test]
fn insert_before_places_new_leaf_before_target_in_both_dirs() {
    let mut root = BspNode::Leaf(1);
    assert!(root.insert_before(1, 2, SplitDir::Horizontal));
    let mut leaves = Vec::new();
    root.collect_leaves(&mut leaves);
    assert_eq!(leaves, vec![2, 1]);
    match &root {
        BspNode::Split { ratio, .. } => assert!((ratio - 0.5).abs() < 1e-6),
        _ => panic!("expected split"),
    }

    let mut vroot = BspNode::Leaf(10);
    assert!(vroot.insert_before(10, 20, SplitDir::Vertical));
    let mut vleaves = Vec::new();
    vroot.collect_leaves(&mut vleaves);
    assert_eq!(vleaves, vec![20, 10]);
}

#[test]
fn resize_ancestor_edge_shifts_identically_and_clamps() {
    let mut first_tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    let mut second_tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    assert!(first_tree.resize_ancestor_edge(1, SplitDir::Horizontal, 0.1));
    assert!(second_tree.resize_ancestor_edge(2, SplitDir::Horizontal, 0.1));
    let ratio_of = |n: &BspNode| match n {
        BspNode::Split { ratio, .. } => *ratio,
        _ => panic!("expected split"),
    };
    assert!((ratio_of(&first_tree) - 0.6).abs() < 1e-6);
    assert!((ratio_of(&second_tree) - 0.6).abs() < 1e-6);

    let mut tree = split(
        SplitDir::Horizontal,
        0.5,
        BspNode::Leaf(1),
        BspNode::Leaf(2),
    );
    assert!(tree.resize_ancestor_edge(1, SplitDir::Horizontal, 1.0));
    assert!((ratio_of(&tree) - 0.85).abs() < 1e-6);
    assert!(!tree.resize_ancestor_edge(1, SplitDir::Horizontal, 1.0));
    assert!(tree.resize_ancestor_edge(2, SplitDir::Horizontal, -5.0));
    assert!((ratio_of(&tree) - 0.15).abs() < 1e-6);
    assert!(!tree.resize_ancestor_edge(2, SplitDir::Horizontal, -5.0));

    let mut vtree = split(SplitDir::Vertical, 0.5, BspNode::Leaf(1), BspNode::Leaf(2));
    assert!(vtree.resize_ancestor_edge(2, SplitDir::Vertical, 0.2));
    assert!((ratio_of(&vtree) - 0.7).abs() < 1e-6);
}

#[test]
fn promote_to_edge_moves_corner_leaf_and_rejects_outermost_or_single() {
    let mut root = Some(split(
        SplitDir::Horizontal,
        0.5,
        split(SplitDir::Vertical, 0.5, BspNode::Leaf(1), BspNode::Leaf(2)),
        split(SplitDir::Vertical, 0.5, BspNode::Leaf(3), BspNode::Leaf(4)),
    ));
    assert!(BspNode::promote_to_edge(&mut root, 2, Direction::Right));
    let tree = root.as_ref().unwrap();
    assert!(tree.is_outermost_edge(2, Direction::Right));
    let mut leaves = Vec::new();
    tree.collect_leaves(&mut leaves);
    assert_eq!(leaves, vec![1, 3, 4, 2]);

    // Already outermost: reject.
    assert!(!BspNode::promote_to_edge(&mut root, 2, Direction::Right));

    // Single-leaf tree: reject.
    let mut single = Some(BspNode::Leaf(9));
    assert!(!BspNode::promote_to_edge(&mut single, 9, Direction::Left));
    assert!(single.is_some());
}
