use frostbar::borders::{compute_border_overlay_rect, parse_hex_color, resolve_border_radius};

#[test]
fn parses_rgb_and_rgba_hex_colors() {
    let c6 = parse_hex_color("#7DCFFF").unwrap();
    assert!((c6.r - 0x7D as f32 / 255.0).abs() < 0.002);
    assert!((c6.g - 0xCF as f32 / 255.0).abs() < 0.002);
    assert!((c6.b - 1.0).abs() < 0.002);
    assert!((c6.a - 1.0).abs() < 0.002);

    let c8 = parse_hex_color("#1E293B88").unwrap();
    assert!((c8.a - 0x88 as f32 / 255.0).abs() < 0.002);

    assert!(parse_hex_color("#123").is_none());
    assert!(parse_hex_color("not-a-color").is_none());
}

#[test]
fn resolves_auto_radius_for_win10_win11_and_override() {
    assert_eq!(resolve_border_radius("auto", None, false), 0.0);
    assert_eq!(resolve_border_radius("auto", None, true), 8.0);
    assert_eq!(resolve_border_radius("auto", Some(4.0), true), 4.0);
    assert_eq!(resolve_border_radius("6px", None, false), 6.0);
    assert_eq!(resolve_border_radius("10", Some(0.0), true), 10.0);
}

#[test]
fn computes_overlay_rect_with_width_and_offset() {
    let (x, y, w, h) = compute_border_overlay_rect([100, 200, 900, 800], 2, -1);
    assert_eq!((x, y, w, h), (99, 199, 802, 602));

    let (x2, y2, w2, h2) = compute_border_overlay_rect([100, 200, 900, 800], 3, 2);
    assert_eq!((x2, y2, w2, h2), (95, 195, 810, 610));

    // Negative inset clamped to avoid shrinking inside frame edge.
    let (x3, y3, w3, h3) = compute_border_overlay_rect([100, 200, 900, 800], 2, -5);
    assert_eq!((x3, y3, w3, h3), (100, 200, 800, 600));
}
