mod bsp;
mod min_size;
mod monitors;
mod opacity_topmost;
mod rules_sticky;

use frostbar::core::config::WmConfig;
use frostbar::wm::tree::{MonitorRect, Rect};

fn mon_1080() -> MonitorRect {
    MonitorRect {
        id: "\\\\.\\DISPLAY1".into(),
        device_name: "\\\\.\\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    }
}

fn dual_monitors() -> Vec<MonitorRect> {
    vec![
        mon_1080(),
        MonitorRect {
            id: "\\\\.\\DISPLAY2".into(),
            device_name: "\\\\.\\DISPLAY2".into(),
            rect: Rect {
                left: 1920,
                top: 0,
                right: 3840,
                bottom: 1080,
            },
            dpi: 120.0,
            is_primary: false,
        },
    ]
}

fn display2_neg() -> MonitorRect {
    MonitorRect {
        id: "\\\\.\\DISPLAY2".into(),
        device_name: "\\\\.\\DISPLAY2".into(),
        rect: Rect {
            left: -1080,
            top: -1080,
            right: 840,
            bottom: 0,
        },
        dpi: 96.0,
        is_primary: false,
    }
}

fn pinned_dual_monitor_cfg() -> WmConfig {
    let mut cfg = WmConfig::default();
    for ws in ["1", "2", "3", "4"] {
        cfg.workspace_monitors.insert(ws.into(), "secondary".into());
    }
    for ws in ["5", "6"] {
        cfg.workspace_monitors.insert(ws.into(), "primary".into());
    }
    cfg
}
