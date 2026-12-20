use frostbar::surface::{build_font_probe_list, scale_px, TooltipWindow};
use frostbar::ui::bar::vband;
use frostbar::ui::{MonitorInfo, PopupKind, UiShell};
use windows::core::w;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{GetClassInfoW, WNDCLASSW};

#[test]
fn scale_px_scales_cleanly_across_dpis() {
    assert_eq!(scale_px(32, 96.0), 32);
    assert_eq!(scale_px(32, 120.0), 40);
    assert_eq!(scale_px(32, 144.0), 48);
    assert_eq!(scale_px(32, 192.0), 64);
    assert_eq!(scale_px(0, 120.0), 1);
}

#[test]
fn vband_matches_legacy_at_32_and_centers_across_heights() {
    assert_eq!(vband(32.0, 26.0), (3.0, 29.0));
    assert_eq!(vband(32.0, 24.0), (4.0, 28.0));
    assert_eq!(vband(32.0, 22.0), (5.0, 27.0));
    assert_eq!(vband(32.0, 20.0), (6.0, 26.0));
    assert_eq!(vband(32.0, 16.0), (8.0, 24.0));
    assert_eq!(vband(32.0, 14.0), (9.0, 23.0));

    for h in [24.0, 32.0, 40.0, 48.0] {
        let (t, b) = vband(h, 22.0);
        assert!(t >= 1.0 && b <= h - 1.0 && b > t);
        let center = (t + b) * 0.5;
        assert!((center - h * 0.5).abs() < 0.01);
    }
}

#[test]
fn popup_dims_follow_dynamic_bar_height_and_dpi() {
    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY2".into(),
        left: -1080,
        top: -1080,
        right: 840,
        bottom: 0,
        is_primary: false,
        dpi: 120.0,
    };
    let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(PopupKind::Control, &mon, 6, 40);
    assert_eq!(lw, 344);
    assert_eq!(lh, 540);
    assert_eq!(pw, 430);
    assert_eq!(ph, 675);
    assert_eq!(y, -1080 + ((6 + 40 + 6) as f32 * 1.25).round() as i32);
    assert_eq!(x, 840 - 430 - 10);
}

#[test]
fn font_probe_list_deduplicates_and_prioritizes_requested() {
    let list = build_font_probe_list("FiraCode NF");
    assert_eq!(list[0], "FiraCode NF");
    assert_eq!(
        list.iter()
            .filter(|f| f.eq_ignore_ascii_case("FiraCode NF"))
            .count(),
        1
    );
    assert!(list.iter().any(|f| f == "JetBrainsMono NF"));
    assert!(list.iter().any(|f| f == "JetBrainsMono Nerd Font"));
}

#[test]
fn tooltip_window_registers_non_null_arrow_cursor() {
    let hinst = unsafe { GetModuleHandleW(None).unwrap().into() };
    let _tip = TooltipWindow::new(hinst).expect("tooltip");
    let mut wc = WNDCLASSW::default();
    unsafe {
        GetClassInfoW(hinst, w!("FrostBarTooltip"), &mut wc).expect("FrostBarTooltip class");
    }
    assert!(!wc.hCursor.is_invalid());
}
