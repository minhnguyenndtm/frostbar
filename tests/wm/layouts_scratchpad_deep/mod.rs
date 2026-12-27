use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{LayoutMode, MonitorRect, Rect, WmTree};

mod master_scratchpad;
mod merge_resize;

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
