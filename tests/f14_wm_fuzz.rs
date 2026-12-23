use std::collections::HashSet;
use std::env;

use frostbar::config::WmConfig;
use frostbar::wm::rules::matches_pattern;
use frostbar::wm::tree::{BspNode, Direction, MonitorRect, Rect, WindowMode, WmTree};

struct SplitMix64(u64);
impl SplitMix64 {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn range(&mut self, n: usize) -> usize {
        (self.next_u64() as usize) % n
    }
    fn bool(&mut self) -> bool {
        (self.next_u64() & 1) == 1
    }
}

#[derive(Clone, Copy, Debug)]
enum FuzzOp {
    Add {
        hwnd: isize,
        floating: bool,
        min_w: i32,
        min_h: i32,
    },
    Remove(isize),
    Focus(isize),
    Resize(f32, f32),
    ToggleFloating(bool),
    SetTiling,
    ToggleFullscreen,
    ToggleMinimize(isize),
    TogglePause,
    ToggleDir,
    ToggleDesktop,
    CycleFocus,
    CycleLayout,
    SwapMaster,
    BalanceTree,
    FocusDir(Direction),
    MoveDir(Direction),
    FocusWs(u8),
    MoveToWs(isize, u8, bool),
    MoveWsDir(Direction),
    SyncMonitors(u8),
    UpdateGap(i32),
}

fn check_node(node: &BspNode, seen: &mut HashSet<isize>) {
    match node {
        BspNode::Leaf(h) => assert!(seen.insert(*h), "duplicate leaf hwnd {h}"),
        BspNode::Split {
            ratio,
            first,
            second,
            ..
        } => {
            assert!(
                ratio.is_finite() && *ratio > 0.0 && *ratio < 1.0,
                "bad ratio {ratio}"
            );
            check_node(first, seen);
            check_node(second, seen);
        }
    }
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom
}

fn assert_invariants(tree: &WmTree, cfg: &WmConfig, ctx: &str) {
    let mut tree_hwnds = HashSet::new();
    for (ws_name, ws) in &tree.workspaces {
        if let Some(root) = &ws.root {
            check_node(root, &mut tree_hwnds);
        }
        for &fh in &ws.floating_order {
            assert!(
                tree_hwnds.insert(fh),
                "{ctx}: dup floating hwnd {fh} in {ws_name}"
            );
        }
    }
    for &sh in &tree.scratchpad {
        assert!(tree_hwnds.insert(sh), "{ctx}: dup scratchpad hwnd {sh}");
    }
    let map_hwnds: HashSet<isize> = tree.windows.keys().copied().collect();
    assert_eq!(tree_hwnds, map_hwnds, "{ctx}: tree/window-map mismatch");
    if let Some(fh) = tree.focused_hwnd {
        assert!(tree.windows.contains_key(&fh), "{ctx}: dangling focus {fh}");
    }
    let plan = tree.compute_layout(cfg);
    let tiled: Vec<_> = plan
        .placements
        .iter()
        .filter(|p| p.visible && !p.is_floating && !p.is_fullscreen && !p.is_minimized)
        .collect();
    for (i, a) in tiled.iter().enumerate() {
        assert!(
            a.rect.width() >= 0 && a.rect.height() >= 0,
            "{ctx}: negative rect {:?}",
            a.rect
        );
        for b in &tiled[i + 1..] {
            assert!(
                !rects_overlap(a.rect, b.rect),
                "{ctx}: overlap {:?} vs {:?}",
                a.rect,
                b.rect
            );
        }
        if let Some(ws) = tree
            .windows
            .get(&a.hwnd)
            .and_then(|w| tree.workspaces.get(&w.workspace_id))
        {
            if let Some(mon) = tree.monitors.iter().find(|m| m.id == ws.monitor_id) {
                let u = tree.usable_area(mon, cfg);
                assert!(
                    a.rect.left >= u.left
                        && a.rect.top >= u.top
                        && a.rect.right <= u.right
                        && a.rect.bottom <= u.bottom,
                    "{ctx}: rect {:?} escaped usable {:?}",
                    a.rect,
                    u
                );
            }
        }
    }
    // Mode-container coherence: Floating must live in floating_order, Tiling in root.
    for (h, w) in &tree.windows {
        if tree.scratchpad.contains(h) {
            continue;
        }
        let ws = &tree.workspaces[&w.workspace_id];
        match w.mode {
            WindowMode::Floating(_) => assert!(
                ws.floating_order.contains(h),
                "{ctx}: float not in floating_order"
            ),
            WindowMode::Tiling => assert!(
                ws.root.as_ref().is_some_and(|r| r.contains(*h)),
                "{ctx}: tiled not in root"
            ),
            _ => {}
        }
    }
}

fn monitor_set(variant: u8) -> Vec<MonitorRect> {
    let m0 = MonitorRect {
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
    };
    let m1 = MonitorRect {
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
    };
    let m2 = MonitorRect {
        id: "m2".into(),
        device_name: r"\\.\DISPLAY3".into(),
        rect: Rect {
            left: 1920,
            top: -200,
            right: 3360,
            bottom: 700,
        },
        dpi: 144.0,
        is_primary: false,
    };
    match variant % 4 {
        0 => vec![m0],
        1 => vec![m0, m1],
        2 => vec![m0, m1, m2],
        _ => vec![m1, m0],
    }
}

fn apply_op(tree: &mut WmTree, cfg: &mut WmConfig, op: FuzzOp) {
    match op {
        FuzzOp::Add {
            hwnd,
            floating,
            min_w,
            min_h,
        } => {
            if tree.add_window(
                hwnd,
                format!("T{hwnd}"),
                "app.exe".into(),
                Rect {
                    left: 50,
                    top: 50,
                    right: 650,
                    bottom: 450,
                },
                floating,
                None,
            ) {
                tree.set_min_size(hwnd, min_w, min_h);
            }
        }
        FuzzOp::Remove(h) => {
            tree.remove_window(h);
        }
        FuzzOp::Focus(h) => {
            tree.set_focus(h);
        }
        FuzzOp::Resize(dw, dh) => {
            tree.resize_focused(dw, dh);
        }
        FuzzOp::ToggleFloating(c) => {
            tree.toggle_floating(c, cfg);
        }
        FuzzOp::SetTiling => {
            tree.set_tiling();
        }
        FuzzOp::ToggleFullscreen => {
            tree.toggle_fullscreen();
        }
        FuzzOp::ToggleMinimize(h) => {
            if let Some(w) = tree.windows.get(&h) {
                let min = !matches!(w.mode, WindowMode::Minimized);
                tree.set_minimized(h, min);
            }
        }
        FuzzOp::TogglePause => tree.toggle_pause(),
        FuzzOp::ToggleDir => tree.toggle_tiling_dir(),
        FuzzOp::ToggleDesktop => {
            tree.toggle_desktop();
        }
        FuzzOp::CycleFocus => {
            tree.cycle_focus();
        }
        FuzzOp::CycleLayout => {
            tree.cycle_layout();
        }
        FuzzOp::SwapMaster => {
            tree.swap_master();
        }
        FuzzOp::BalanceTree => {
            tree.balance_tree();
        }
        FuzzOp::FocusDir(d) => {
            tree.focus_direction(d, cfg);
        }
        FuzzOp::MoveDir(d) => {
            tree.move_direction(d, cfg);
        }
        FuzzOp::FocusWs(n) => {
            tree.focus_workspace(&n.to_string());
        }
        FuzzOp::MoveToWs(h, n, f) => {
            tree.move_window_to_workspace(h, &n.to_string(), f);
        }
        FuzzOp::MoveWsDir(d) => {
            tree.move_workspace_direction(d);
        }
        FuzzOp::SyncMonitors(v) => tree.sync_monitors(monitor_set(v)),
        FuzzOp::UpdateGap(g) => {
            cfg.inner_gap = g;
            cfg.normalize();
            tree.update_config(cfg);
        }
    }
}

fn gen_ops(seed: u64, steps: usize) -> Vec<FuzzOp> {
    let mut rng = SplitMix64(seed);
    let dirs = [
        Direction::Left,
        Direction::Right,
        Direction::Up,
        Direction::Down,
    ];
    let mut next_hwnd = 100isize;
    let mut ops = Vec::with_capacity(steps);
    for _ in 0..steps {
        let op = match rng.range(23) {
            0..=3 => {
                let h = next_hwnd;
                next_hwnd += 1;
                FuzzOp::Add {
                    hwnd: h,
                    floating: rng.bool(),
                    min_w: (rng.range(900)) as i32,
                    min_h: (rng.range(600)) as i32,
                }
            }
            4 => FuzzOp::Remove(100 + rng.range((next_hwnd - 100).max(1) as usize) as isize),
            5 => FuzzOp::Focus(100 + rng.range((next_hwnd - 100).max(1) as usize) as isize),
            6 => FuzzOp::Resize(
                ((rng.range(21) as i32) - 10) as f32 * 2.0,
                ((rng.range(21) as i32) - 10) as f32 * 2.0,
            ),
            7 => FuzzOp::ToggleFloating(rng.bool()),
            8 => FuzzOp::SetTiling,
            9 => FuzzOp::ToggleFullscreen,
            10 => {
                FuzzOp::ToggleMinimize(100 + rng.range((next_hwnd - 100).max(1) as usize) as isize)
            }
            11 => FuzzOp::TogglePause,
            12 => FuzzOp::ToggleDir,
            13 => FuzzOp::ToggleDesktop,
            14 => FuzzOp::CycleFocus,
            15 => FuzzOp::FocusDir(dirs[rng.range(4)]),
            16 => FuzzOp::MoveDir(dirs[rng.range(4)]),
            17 => FuzzOp::FocusWs((rng.range(6) + 1) as u8),
            18 => FuzzOp::CycleLayout,
            19 => FuzzOp::SwapMaster,
            20 => FuzzOp::BalanceTree,
            21 => FuzzOp::MoveToWs(
                100 + rng.range((next_hwnd - 100).max(1) as usize) as isize,
                (rng.range(6) + 1) as u8,
                rng.bool(),
            ),
            _ => match rng.range(3) {
                0 => FuzzOp::MoveWsDir(dirs[rng.range(4)]),
                1 => FuzzOp::SyncMonitors(rng.range(4) as u8),
                _ => FuzzOp::UpdateGap(rng.range(24) as i32),
            },
        };
        ops.push(op);
    }
    ops
}

#[test]
fn wm_tree_fuzz_preserves_invariants_across_seeds() {
    let seeds: usize = env::var("FROSTBAR_FUZZ_SEEDS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20);
    let steps: usize = env::var("FROSTBAR_FUZZ_STEPS")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(1_000);
    for seed in 0..seeds as u64 {
        let mut cfg = WmConfig::default();
        let mut tree = WmTree::new(monitor_set(1), &cfg);
        let ops = gen_ops(seed, steps);
        for (idx, op) in ops.into_iter().enumerate() {
            apply_op(&mut tree, &mut cfg, op);
            assert_invariants(&tree, &cfg, &format!("seed={seed} step={idx} op={op:?}"));
        }
    }
}

#[test]
fn rules_wildcard_unicode_and_adversarial_inputs() {
    let long_pat = format!("*{}z", "a".repeat(1_000));
    let long_txt = format!("{}x", "a".repeat(10_000));
    assert!(!matches_pattern(&long_pat, &long_txt));
    assert!(matches_pattern("cửa*sổ", "CỬA SỔ"));
    assert!(matches_pattern("***", ""));
    assert!(!matches_pattern("ab*ab", "ab"));
}
