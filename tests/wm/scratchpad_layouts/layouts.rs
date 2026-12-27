use frostbar::core::config::WmConfig;
use frostbar::wm::hotkeys::{match_hotkey, Modifiers};
use frostbar::wm::session::{capture_session, WmSessionSnapshot};
use frostbar::wm::tree::{LayoutMode, Rect, WmTree};
use frostbar::wm::WmCommand;

use super::{monitors, new_tree};

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

#[test]
fn master_stack_geometry_one_and_three_leaves() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    let r = Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    assert!(tree.add_window(1, "A".into(), "a.exe".into(), r, false, None));
    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.5 };
    let one = tree.current_tiled_rects("1", &cfg);
    assert_eq!(one.len(), 1);
    let usable = tree.usable_area(&monitors()[0], &cfg);
    assert_eq!(one[0].1, usable);

    assert!(tree.add_window(2, "B".into(), "b.exe".into(), r, false, None));
    assert!(tree.add_window(3, "C".into(), "c.exe".into(), r, false, None));
    let three = tree.current_tiled_rects("1", &cfg);
    assert_eq!(three.len(), 3);
    let master = three.iter().find(|(h, _)| *h == 1).unwrap().1;
    assert_eq!(master.top, usable.top);
    assert_eq!(master.bottom, usable.bottom);
    let stack: Vec<_> = three
        .iter()
        .filter(|(h, _)| *h != 1)
        .map(|(_, r)| *r)
        .collect();
    assert_eq!(stack.len(), 2);
    assert!(stack.iter().all(|s| s.left > master.right - 1));
    assert!(stack[0].bottom <= stack[1].top);
}

#[test]
fn monocle_shows_only_active_and_indicator() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Monocle;
    tree.focused_hwnd = Some(101);
    let plan = tree.compute_layout(&cfg);
    assert!(plan.show_hwnds.contains(&101));
    assert!(!plan.show_hwnds.contains(&100));
    assert!(plan.hide_hwnds.contains(&100));
    let visible: Vec<_> = plan
        .placements
        .iter()
        .filter(|p| p.visible && !p.is_floating)
        .collect();
    assert_eq!(visible.len(), 1);
    assert_eq!(visible[0].hwnd, 101);

    let gs = tree.to_wm_state();
    let ws = gs
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .find(|w| w.name == "1")
        .unwrap();
    assert_eq!(ws.layout_mode, "monocle");
    assert_eq!(ws.monocle_indicator, Some("[2/2]".to_string()));

    tree.focused_hwnd = Some(100);
    let gs2 = tree.to_wm_state();
    let ws2 = gs2
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .find(|w| w.name == "1")
        .unwrap();
    assert_eq!(ws2.monocle_indicator, Some("[1/2]".to_string()));

    assert!(tree.remove_window(101));
    let gs3 = tree.to_wm_state();
    let ws3 = gs3
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .find(|w| w.name == "1")
        .unwrap();
    assert_eq!(ws3.monocle_indicator, None);
}

#[test]
fn swap_master_and_balance_tree() {
    let cfg = WmConfig::default();
    let mut tree = new_tree();
    tree.focused_hwnd = Some(101);
    assert!(tree.swap_master());
    let rects = tree.current_tiled_rects("1", &cfg);
    assert_eq!(rects.first().map(|(h, _)| *h), Some(101));
    tree.focused_hwnd = Some(101);
    assert!(!tree.swap_master());
    assert!(tree.balance_tree());
}

#[test]
fn layout_commands_parse_and_hotkeys() {
    assert_eq!(
        WmCommand::parse("cycle-layout"),
        Some(WmCommand::CycleLayout)
    );
    assert_eq!(
        WmCommand::parse("set-layout bsp"),
        Some(WmCommand::SetLayout("bsp".into()))
    );
    assert_eq!(WmCommand::parse("swap-master"), Some(WmCommand::SwapMaster));
    assert_eq!(
        WmCommand::parse("balance-tree"),
        Some(WmCommand::BalanceTree)
    );
    assert_eq!(
        LayoutMode::from_name("master"),
        Some(LayoutMode::MasterStack { master_ratio: 0.55 })
    );
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey(0x47, alt_shift, false, false, "wt"),
        Some(WmCommand::CycleLayout)
    );
    assert_eq!(
        match_hotkey(0x4D, alt_shift, false, false, "wt"),
        Some(WmCommand::SwapMaster)
    );
    assert_eq!(
        match_hotkey(0x42, alt_shift, false, false, "wt"),
        Some(WmCommand::BalanceTree)
    );
}

#[test]
fn grid_layout_geometry_one_to_six_and_portrait() {
    let cfg = WmConfig::default();
    let r = Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    let expected_rows_landscape = [
        vec![1usize],
        vec![2],
        vec![2, 1],
        vec![2, 2],
        vec![3, 2],
        vec![3, 3],
    ];
    for (n, expected_row_counts) in (1..=6).zip(expected_rows_landscape.iter()) {
        let mut tree = WmTree::new(monitors(), &cfg);
        tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Grid;
        for i in 1..=n {
            assert!(tree.add_window(
                i as isize,
                format!("W{i}"),
                "app.exe".into(),
                r,
                false,
                None
            ));
        }
        let usable = tree.usable_area(&monitors()[0], &cfg);
        let rects = tree.current_tiled_rects("1", &cfg);
        assert_eq!(rects.len(), n);
        for (i, &(_, ri)) in rects.iter().enumerate() {
            assert!(ri.left >= usable.left && ri.right <= usable.right);
            assert!(ri.top >= usable.top && ri.bottom <= usable.bottom);
            for &(_, rj) in &rects[i + 1..] {
                assert!(
                    !rects_overlap(ri, rj),
                    "grid overlap for n={n}: {ri:?} vs {rj:?}"
                );
            }
        }
        let mut idx = 0usize;
        for (row_i, &rc) in expected_row_counts.iter().enumerate() {
            let row = &rects[idx..idx + rc];
            assert_eq!(row[0].1.left, usable.left, "n={n} row {row_i} left");
            assert_eq!(row[rc - 1].1.right, usable.right, "n={n} row {row_i} right");
            let top = row[0].1.top;
            let bottom = row[0].1.bottom;
            assert!(row
                .iter()
                .all(|(_, rr)| rr.top == top && rr.bottom == bottom));
            if row_i == 0 {
                assert_eq!(top, usable.top);
            }
            if row_i + 1 == expected_row_counts.len() {
                assert_eq!(bottom, usable.bottom);
            }
            idx += rc;
        }
    }

    // Portrait monitor (m1: 1080x1920)
    let portrait_mon = vec![monitors()[1].clone()];
    let mut tree2 = WmTree::new(portrait_mon.clone(), &cfg);
    tree2.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Grid;
    assert!(tree2.add_window(1, "A".into(), "a.exe".into(), r, false, None));
    assert!(tree2.add_window(2, "B".into(), "b.exe".into(), r, false, None));
    let p_usable = tree2.usable_area(&portrait_mon[0], &cfg);
    let p2 = tree2.current_tiled_rects("1", &cfg);
    assert_eq!(p2.len(), 2);
    assert_eq!(p2[0].1.left, p_usable.left);
    assert_eq!(p2[0].1.right, p_usable.right);
    assert_eq!(p2[1].1.left, p_usable.left);
    assert_eq!(p2[1].1.right, p_usable.right);
    assert!(
        p2[0].1.bottom < p2[1].1.top,
        "portrait n=2 must stack vertically"
    );

    for i in 3..=6 {
        assert!(tree2.add_window(i, format!("W{i}"), "app.exe".into(), r, false, None));
    }
    let p6 = tree2.current_tiled_rects("1", &cfg);
    assert_eq!(p6.len(), 6);
    for chunk in p6.chunks(2) {
        assert_eq!(chunk[0].1.top, chunk[1].1.top);
        assert_eq!(chunk[0].1.bottom, chunk[1].1.bottom);
        assert!(chunk[0].1.right < chunk[1].1.left);
    }
}

#[test]
fn grid_and_master_respect_min_size_and_overflow_cascade() {
    let cfg = WmConfig::default();
    let r = Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };

    // Grid water-filling gives wide window >= min_w without overlap.
    let mut tree = WmTree::new(monitors(), &cfg);
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Grid;
    for i in 1..=3 {
        assert!(tree.add_window(i, format!("W{i}"), "app.exe".into(), r, false, None));
    }
    tree.set_min_size(1, 1300, 200);
    let plan = tree.compute_layout(&cfg);
    let tiled: Vec<_> = plan
        .placements
        .iter()
        .filter(|p| p.visible && !p.is_floating)
        .collect();
    assert_eq!(tiled.len(), 3);
    let p1 = tiled.iter().find(|p| p.hwnd == 1).unwrap().rect;
    assert!(
        p1.width() >= 1300,
        "wide window must get >= min_w, got {}",
        p1.width()
    );
    for (i, a) in tiled.iter().enumerate() {
        for b in &tiled[i + 1..] {
            assert!(!rects_overlap(a.rect, b.rect));
        }
    }

    // Extreme min_size overflows trailing window to temp-floating instead of overlapping.
    tree.set_min_size(1, 1100, 700);
    tree.set_min_size(2, 1100, 700);
    tree.set_min_size(3, 1100, 700);
    let overflow_plan = tree.compute_layout(&cfg);
    let floating: Vec<_> = overflow_plan
        .placements
        .iter()
        .filter(|p| p.visible && p.is_floating)
        .collect();
    assert!(
        !floating.is_empty(),
        "grid overflow must float trailing windows"
    );

    // MasterStack respects min_size and overflows trailing window when stack exceeds usable height.
    let mut mtree = WmTree::new(monitors(), &cfg);
    mtree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.3 };
    for i in 1..=3 {
        assert!(mtree.add_window(i, format!("M{i}"), "app.exe".into(), r, false, None));
    }
    mtree.set_min_size(1, 1000, 200);
    let mplan = mtree.compute_layout(&cfg);
    let m1 = mplan.placements.iter().find(|p| p.hwnd == 1).unwrap();
    assert!(!m1.is_floating);
    assert!(
        m1.rect.width() >= 1000,
        "master must get >= min_w, got {}",
        m1.rect.width()
    );

    mtree.set_min_size(2, 400, 600);
    mtree.set_min_size(3, 400, 600);
    let m_overflow = mtree.compute_layout(&cfg);
    let m3 = m_overflow.placements.iter().find(|p| p.hwnd == 3).unwrap();
    assert!(m3.is_floating, "overflowing stack window must float");
}

#[test]
fn master_stack_resize_and_balance_adjust_ratio() {
    let mut tree = new_tree(); // hwnds 100, 101
    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.55 };

    // Resize from master grows ratio.
    tree.focused_hwnd = Some(100);
    assert!(tree.resize_focused(15.0, 0.0));
    match tree.workspaces.get("1").unwrap().layout_mode {
        LayoutMode::MasterStack { master_ratio } => {
            assert!((master_ratio - 0.70).abs() < 1e-4, "got {master_ratio}");
        }
        other => panic!("expected MasterStack, got {other:?}"),
    }

    // Resized MasterStack still cycles to Grid (not back to Bsp).
    assert!(tree.cycle_layout());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::Grid
    );

    // Switch back to resized MasterStack, test stack resize (opposite sign) and clamp.
    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.70 };
    tree.focused_hwnd = Some(101);
    assert!(tree.resize_focused(10.0, 0.0));
    match tree.workspaces.get("1").unwrap().layout_mode {
        LayoutMode::MasterStack { master_ratio } => {
            assert!((master_ratio - 0.60).abs() < 1e-4);
        }
        other => panic!("expected MasterStack, got {other:?}"),
    }
    assert!(tree.resize_focused(80.0, 0.0));
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.25 }
    );
    assert!(!tree.resize_focused(5.0, 0.0), "already clamped at 0.25");

    // Balance resets master_ratio to 0.55; second balance is a no-op.
    assert!(tree.balance_tree());
    assert_eq!(
        tree.workspaces.get("1").unwrap().layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.55 }
    );
    assert!(!tree.balance_tree());
}

#[test]
fn custom_layout_cycle_config_normalization_and_hot_reload() {
    let mut cfg = WmConfig {
        layout_cycle: vec![
            " GRID ".into(),
            "bogus".into(),
            "grid".into(),
            "Monocle".into(),
        ],
        ..Default::default()
    };
    cfg.normalize();
    assert_eq!(cfg.layout_cycle, vec!["grid", "monocle"]);

    let mut invalid_cfg = WmConfig {
        layout_cycle: vec!["nope".into(), "".into()],
        ..Default::default()
    };
    invalid_cfg.normalize();
    assert_eq!(
        invalid_cfg.layout_cycle,
        vec!["bsp", "master", "grid", "monocle"]
    );

    let mut tree = new_tree();
    tree.update_config(&cfg);
    // Starting on Bsp (outside ["grid", "monocle"]) jumps to cycle[0] ("grid").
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
        LayoutMode::Grid
    );

    // 1-item cycle returns false when already on that layout.
    cfg.layout_cycle = vec!["grid".into()];
    tree.update_config(&cfg);
    assert!(!tree.cycle_layout());
}

#[test]
fn grid_session_roundtrip_and_palette_commands() {
    let mut tree = new_tree();
    tree.workspaces.get_mut("1").unwrap().layout_mode = LayoutMode::Grid;
    let snap = capture_session(&tree);
    let json = serde_json::to_string(&snap).unwrap();
    let decoded: WmSessionSnapshot = serde_json::from_str(&json).unwrap();
    assert_eq!(decoded.workspaces["1"].layout_mode, LayoutMode::Grid);

    assert_eq!(
        WmCommand::parse("set-layout grid"),
        Some(WmCommand::SetLayout("grid".into()))
    );
    assert_eq!(LayoutMode::from_name(" GRID "), Some(LayoutMode::Grid));

    let gs = tree.to_wm_state();
    let entries =
        frostbar::core::palette::build_entries(">grid", &gs, frostbar::core::i18n::Lang::En);
    assert!(entries.iter().any(|e| e.title == "Layout: Grid"
        && e.action
            == frostbar::core::palette::PaletteAction::WmCmd(WmCommand::SetLayout("grid".into()))));
}
