use frostbar::services::actions::SysAction;
use frostbar::ui::popups::palette::clamp_palette_scroll;
use frostbar::ui::{HitAction, HitRect, MonitorInfo, PopupKind, PowerOp, UiShell};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

fn monitor(left: i32, top: i32, right: i32, bottom: i32, dpi: f32) -> MonitorInfo {
    MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left,
        top,
        right,
        bottom,
        is_primary: left == 0 && top == 0,
        dpi,
    }
}

fn hit(rect: D2D_RECT_F, tooltip: &str) -> HitRect {
    HitRect {
        rect,
        action: HitAction::Settings,
        tooltip: Some(tooltip.into()),
    }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

#[test]
fn monitor_info_reports_dimensions_and_clamped_scale() {
    let normal = monitor(0, 0, 1920, 1080, 96.0);
    assert_eq!((normal.width(), normal.height()), (1920, 1080));
    assert_eq!(normal.scale(), 1.0);
    assert_eq!(
        (normal.logical_width(), normal.logical_height()),
        (1920, 1080)
    );

    for (dpi, scale) in [(120.0, 1.25), (144.0, 1.5), (192.0, 2.0)] {
        let mon = monitor(0, 0, 1920, 1080, dpi);
        assert_eq!(mon.scale(), scale);
        assert_eq!(mon.logical_width(), (1920.0 / scale).round() as i32);
        assert_eq!(mon.logical_height(), (1080.0 / scale).round() as i32);
    }

    let negative = monitor(-1080, -200, 0, 0, 96.0);
    assert_eq!((negative.width(), negative.height()), (1080, 200));
    assert_eq!(
        (negative.logical_width(), negative.logical_height()),
        (1080, 200)
    );

    let low_dpi = monitor(0, 0, 1920, 1080, 24.0);
    assert_eq!(low_dpi.scale(), 0.5);
    assert_eq!(
        (low_dpi.logical_width(), low_dpi.logical_height()),
        (3840, 2160)
    );
}

#[test]
fn hit_test_handles_empty_single_overlap_and_edges() {
    assert!(UiShell::hit_test(&[], 5.0, 5.0).is_none());

    let one = [hit(rect(0.0, 0.0, 10.0, 10.0), "single")];
    assert_eq!(
        UiShell::hit_test(&one, 5.0, 5.0)
            .unwrap()
            .tooltip
            .as_deref(),
        Some("single")
    );

    let overlapping = [
        hit(rect(0.0, 0.0, 20.0, 20.0), "first"),
        hit(rect(5.0, 5.0, 15.0, 15.0), "last"),
    ];
    assert_eq!(
        UiShell::hit_test(&overlapping, 10.0, 10.0)
            .unwrap()
            .tooltip
            .as_deref(),
        Some("last")
    );
    assert_eq!(
        UiShell::hit_test(&overlapping, 20.0, 10.0)
            .unwrap()
            .tooltip
            .as_deref(),
        Some("first")
    );
    assert!(UiShell::hit_test(&overlapping, 20.1, 10.0).is_none());
}

#[test]
fn power_operations_map_to_system_actions() {
    assert!(matches!(PowerOp::Lock.to_sys_action(), SysAction::Lock));
    assert!(matches!(PowerOp::Sleep.to_sys_action(), SysAction::Sleep));
    assert!(matches!(
        PowerOp::Restart.to_sys_action(),
        SysAction::Restart
    ));
    assert!(matches!(
        PowerOp::Shutdown.to_sys_action(),
        SysAction::Shutdown
    ));
}

#[test]
fn popup_positions_cover_all_kinds_and_monitor_geometries() {
    let primary = monitor(0, 0, 1920, 1080, 96.0);
    let negative = monitor(-1080, -200, 0, 880, 96.0);
    let hidpi = monitor(0, 0, 2560, 1440, 144.0);
    let small = monitor(0, 0, 320, 240, 96.0);
    let kinds = [
        PopupKind::Calendar,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Wallpapers,
        PopupKind::Palette,
        PopupKind::Switcher,
        PopupKind::Media,
        PopupKind::Cheatsheet,
        PopupKind::Notes,
        PopupKind::Overview,
        PopupKind::Clipboard,
    ];

    for mon in [&primary, &negative, &hidpi, &small] {
        let scale = mon.scale();
        let top_gap = (44.0 * scale).round() as i32;
        let edge_pad = (8.0 * scale).round() as i32;
        for kind in kinds {
            let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(kind, mon, 6, 32);
            assert!(lw >= 200 && lh >= 180, "{kind:?}: logical dimensions");
            assert!(pw > 0 && ph > 0, "{kind:?}: physical dimensions");
            let (raw_x, raw_y) = match kind {
                PopupKind::Calendar | PopupKind::Media => {
                    (mon.left + (mon.width() - pw) / 2, mon.top + top_gap)
                }
                PopupKind::Control | PopupKind::System => {
                    (mon.right - pw - edge_pad, mon.top + top_gap)
                }
                PopupKind::Wallpapers => (
                    mon.left + (mon.width() - pw) / 2,
                    mon.top + (mon.height() - ph) / 2,
                ),
                PopupKind::Palette => (
                    mon.left + (mon.width() - pw) / 2,
                    (mon.top + ((mon.height() - ph) as f32 * 0.22).round() as i32)
                        .max(mon.top + top_gap)
                        .min((mon.bottom - ph - edge_pad).max(mon.top)),
                ),
                PopupKind::Switcher
                | PopupKind::Cheatsheet
                | PopupKind::Notes
                | PopupKind::Overview
                | PopupKind::Clipboard
                | PopupKind::Settings => (
                    mon.left + (mon.width() - pw) / 2,
                    mon.top + (mon.height() - ph) / 2,
                ),
            };
            let expected_x = raw_x.clamp(
                mon.left + edge_pad,
                (mon.right - pw - edge_pad).max(mon.left),
            );
            let expected_y = raw_y.clamp(
                mon.top + edge_pad,
                (mon.bottom - ph - edge_pad).max(mon.top),
            );
            assert_eq!(x, expected_x, "{kind:?}: x position");
            assert_eq!(y, expected_y, "{kind:?}: y position");
        }
    }

    let (_, _, lw, lh, _, _) = UiShell::popup_dims_and_pos(PopupKind::Wallpapers, &small, 6, 32);
    assert_eq!((lw, lh), (296, 200));
    let (_, _, lw, lh, _, _) = UiShell::popup_dims_and_pos(PopupKind::Palette, &small, 6, 32);
    assert_eq!((lw, lh), (296, 200));
}

#[test]
fn palette_scroll_handles_empty_zero_visible_and_selection_window() {
    assert_eq!(clamp_palette_scroll(0, 0, 0, 8), 0);
    assert_eq!(clamp_palette_scroll(4, 3, 12, 0), 0);
    assert_eq!(clamp_palette_scroll(2, 3, 5, 8), 0);
    assert_eq!(clamp_palette_scroll(2, 3, 12, 8), 2);
    assert_eq!(clamp_palette_scroll(8, 0, 12, 8), 1);
    assert_eq!(clamp_palette_scroll(11, 0, 12, 8), 4);
    assert_eq!(clamp_palette_scroll(5, 99, 12, 8), 4);
    assert_eq!(clamp_palette_scroll(6, 2, 12, 8), 2);
}
