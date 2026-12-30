use frostbar::ui::borders::{compute_border_overlay_rect, parse_hex_color, resolve_border_radius};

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

    // Negative offset beyond width pulls inward over the frame edge.
    let (x3, y3, w3, h3) = compute_border_overlay_rect([100, 200, 900, 800], 2, -5);
    assert_eq!((x3, y3, w3, h3), (103, 203, 794, 594));
}

#[test]
fn parse_hex_and_radius_handle_whitespace_invalid_and_negative_inputs() {
    let c = parse_hex_color("  7dcfff  ").expect("no hash with spaces");
    assert!((c.b - 1.0).abs() < 0.002);
    assert!(parse_hex_color("").is_none());
    assert!(parse_hex_color("#GGGGGG").is_none());
    assert!(parse_hex_color("#1234567").is_none());

    assert_eq!(resolve_border_radius("0", Some(8.0), true), 0.0);
    assert_eq!(resolve_border_radius("0px", Some(8.0), true), 0.0);
    assert_eq!(resolve_border_radius("AUTO", None, true), 8.0);
    assert_eq!(resolve_border_radius("AUTO", None, false), 0.0);
    assert_eq!(resolve_border_radius("-4", None, true), 8.0);
    assert_eq!(resolve_border_radius("NaN", None, false), 0.0);
    assert_eq!(resolve_border_radius("inf", None, true), 8.0);
    assert_eq!(resolve_border_radius("abc", None, false), 0.0);
}

#[test]
fn compute_border_overlay_rect_handles_negative_coords_and_zero_size() {
    assert_eq!(
        compute_border_overlay_rect([-1072, -1034, -124, -8], 2, -1),
        (-1073, -1035, 950, 1028)
    );
    assert_eq!(
        compute_border_overlay_rect([50, 50, 50, 50], 0, 0),
        (49, 49, 2, 2)
    );
    assert_eq!(
        compute_border_overlay_rect([100, 100, 20, 20], 0, -5),
        (100, 100, 1, 1)
    );
}

#[test]
fn overlay_rect_survives_i32_extreme_and_negative_portrait_ultrawide_frames() {
    // i32::MIN/2 origin, frame as [left, top, right, bottom]: pad math must not overflow.
    let half_min = i32::MIN / 2;
    assert_eq!(
        compute_border_overlay_rect([half_min, half_min, half_min + 800, half_min + 600], 2, -1),
        (half_min - 1, half_min - 1, 802, 602)
    );

    // Negative portrait 1080x1920 frame.
    assert_eq!(
        compute_border_overlay_rect([-540, -960, 540, 960], 3, 1),
        (-544, -964, 1088, 1928)
    );

    // Negative ultrawide 3440x1440 frame.
    assert_eq!(
        compute_border_overlay_rect([-3440, -720, 0, 720], 1, 0),
        (-3441, -721, 3442, 1442)
    );

    assert_eq!(resolve_border_radius("12.5px", Some(4.0), true), 12.5);
    assert_eq!(resolve_border_radius("  12.5px  ", Some(4.0), false), 12.5);
    // Unit match is case-sensitive: uppercase PX fails to parse and falls back.
    assert_eq!(resolve_border_radius("12.5PX", None, true), 8.0);
    assert_eq!(resolve_border_radius("12.5PX", None, false), 0.0);
}
