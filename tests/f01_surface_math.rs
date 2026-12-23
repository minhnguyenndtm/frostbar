use frostbar::surface::{
    build_font_probe_list, checked_bgra_len, rect_contains, rgba_to_premul_bgra, scale_px,
    NERD_FONT_CANDIDATES,
};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

// ---- checked_bgra_len ----

#[test]
fn checked_bgra_len_rejects_zero_width_or_height() {
    assert_eq!(checked_bgra_len(0, 0), None);
    assert_eq!(checked_bgra_len(0, 10), None);
    assert_eq!(checked_bgra_len(10, 0), None);
}

#[test]
fn checked_bgra_len_computes_stride_and_total_for_normal_dims() {
    assert_eq!(checked_bgra_len(1, 1), Some((4, 4)));
    assert_eq!(checked_bgra_len(3, 2), Some((12, 24)));
    assert_eq!(checked_bgra_len(1920, 1080), Some((7680, 7680 * 1080)));
}

#[test]
fn checked_bgra_len_returns_none_on_u32_overflow() {
    // stride = u32::MAX * 4 overflows u32
    assert_eq!(checked_bgra_len(u32::MAX, 1), None);
    assert_eq!(checked_bgra_len(u32::MAX, u32::MAX), None);
    // w * 4 is exactly representable as u32 only up to u32::MAX / 4
    assert_eq!(checked_bgra_len((u32::MAX / 4) + 1, 1), None);
}

// ---- rect_contains ----

#[test]
fn rect_contains_strictly_inside_point() {
    let r = rect(10.0, 20.0, 30.0, 40.0);
    assert!(rect_contains(r, 15.0, 25.0));
}

#[test]
fn rect_contains_rejects_points_outside_each_side() {
    let r = rect(10.0, 20.0, 30.0, 40.0);
    assert!(!rect_contains(r, 9.9, 25.0)); // left
    assert!(!rect_contains(r, 30.1, 25.0)); // right
    assert!(!rect_contains(r, 15.0, 19.9)); // top
    assert!(!rect_contains(r, 15.0, 40.1)); // bottom
}

#[test]
fn rect_contains_includes_exact_edges_and_corners() {
    let r = rect(10.0, 20.0, 30.0, 40.0);
    assert!(rect_contains(r, 10.0, 25.0)); // left edge
    assert!(rect_contains(r, 30.0, 25.0)); // right edge
    assert!(rect_contains(r, 15.0, 20.0)); // top edge
    assert!(rect_contains(r, 15.0, 40.0)); // bottom edge
    assert!(rect_contains(r, 10.0, 20.0)); // top-left corner
    assert!(rect_contains(r, 30.0, 40.0)); // bottom-right corner
    assert!(rect_contains(r, 30.0, 20.0)); // top-right corner
    assert!(rect_contains(r, 10.0, 40.0)); // bottom-left corner
}

#[test]
fn rect_contains_inverted_rect_contains_nothing() {
    // left > right
    let inverted_x = rect(30.0, 20.0, 10.0, 40.0);
    assert!(!rect_contains(inverted_x, 20.0, 30.0));
    assert!(!rect_contains(inverted_x, 10.0, 30.0));
    assert!(!rect_contains(inverted_x, 30.0, 30.0));

    // top > bottom
    let inverted_y = rect(10.0, 40.0, 30.0, 20.0);
    assert!(!rect_contains(inverted_y, 20.0, 30.0));
    assert!(!rect_contains(inverted_y, 20.0, 40.0));
    assert!(!rect_contains(inverted_y, 20.0, 20.0));
}

#[test]
fn rect_contains_handles_negative_coordinates() {
    let r = rect(-20.0, -10.0, -5.0, 5.0);
    assert!(rect_contains(r, -10.0, 0.0));
    assert!(rect_contains(r, -20.0, -10.0));
    assert!(!rect_contains(r, -21.0, 0.0));
    assert!(!rect_contains(r, -4.0, 0.0));
}

// ---- rgba_to_premul_bgra ----

#[test]
fn rgba_to_premul_bgra_opaque_swaps_red_and_blue() {
    // RGBA: R=10, G=20, B=30, A=255  ->  BGRA: B=30, G=20, R=10, A=255
    let out = rgba_to_premul_bgra(&[10, 20, 30, 255]);
    assert_eq!(out, vec![30, 20, 10, 255]);
}

#[test]
fn rgba_to_premul_bgra_zero_alpha_zeroes_rgb() {
    let out = rgba_to_premul_bgra(&[200, 100, 50, 0]);
    assert_eq!(out, vec![0, 0, 0, 0]);
}

#[test]
fn rgba_to_premul_bgra_semi_transparent_rounds_premultiplied() {
    // a = 128:
    // B = (50*128 + 127) / 255 = 25 (25.6 rounded down)
    // G = (100*128 + 127) / 255 = 50 (50.69 rounded down)
    // R = (200*128 + 127) / 255 = 100 (100.89 rounded down)
    let out = rgba_to_premul_bgra(&[200, 100, 50, 128]);
    assert_eq!(out, vec![25, 50, 100, 128]);

    // Half-white: (255*128 + 127) / 255 = 128
    let white = rgba_to_premul_bgra(&[255, 255, 255, 128]);
    assert_eq!(white, vec![128, 128, 128, 128]);
}

#[test]
fn rgba_to_premul_bgra_empty_input_returns_empty() {
    assert!(rgba_to_premul_bgra(&[]).is_empty());
}

#[test]
fn rgba_to_premul_bgra_trailing_bytes_are_zeroed() {
    // 5 bytes: one full pixel plus one trailing byte that is not converted.
    let out = rgba_to_premul_bgra(&[10, 20, 30, 255, 77]);
    assert_eq!(out.len(), 5);
    assert_eq!(&out[..4], &[30, 20, 10, 255]);
    assert_eq!(out[4], 0);

    // 2 bytes: no full pixel, output is all zeros of the same length.
    let short = rgba_to_premul_bgra(&[9, 9]);
    assert_eq!(short, vec![0, 0]);
}

// ---- scale_px ----

#[test]
fn scale_px_zero_and_negative_logical_clamp_to_one() {
    assert_eq!(scale_px(0, 96.0), 1);
    assert_eq!(scale_px(0, 192.0), 1);
    assert_eq!(scale_px(-5, 96.0), 1);
    assert_eq!(scale_px(-100, 192.0), 1);
}

#[test]
fn scale_px_invalid_dpi_uses_minimum_half_scale() {
    // dpi 0 and negative dpi clamp the scale factor to 0.5
    assert_eq!(scale_px(32, 0.0), 16);
    assert_eq!(scale_px(32, -120.0), 16);
}

#[test]
fn scale_px_standard_dpi_values() {
    assert_eq!(scale_px(32, 96.0), 32);
    assert_eq!(scale_px(32, 120.0), 40);
    assert_eq!(scale_px(32, 144.0), 48);
    assert_eq!(scale_px(32, 192.0), 64);
}

#[test]
fn scale_px_negative_coordinates_clamp_to_one() {
    assert_eq!(scale_px(-1, 144.0), 1);
    assert_eq!(scale_px(-64, 96.0), 1);
}

// ---- build_font_probe_list ----

#[test]
fn build_font_probe_list_empty_request_returns_candidates_only() {
    let list = build_font_probe_list("");
    let expected: Vec<String> = NERD_FONT_CANDIDATES.iter().map(|s| s.to_string()).collect();
    assert_eq!(list, expected);
}

#[test]
fn build_font_probe_list_whitespace_request_is_ignored() {
    let list = build_font_probe_list("   \t  ");
    let expected: Vec<String> = NERD_FONT_CANDIDATES.iter().map(|s| s.to_string()).collect();
    assert_eq!(list, expected);
}

#[test]
fn build_font_probe_list_removes_case_insensitive_duplicates() {
    // Requested name matches a candidate case-insensitively and must not appear twice.
    let list = build_font_probe_list("jetbrainsmono nerd font");
    assert_eq!(list.len(), NERD_FONT_CANDIDATES.len());
    let count = list
        .iter()
        .filter(|x| x.eq_ignore_ascii_case("JetBrainsMono Nerd Font"))
        .count();
    assert_eq!(count, 1);
    // The trimmed requested value keeps priority at index 0.
    assert_eq!(list[0], "jetbrainsmono nerd font");
}

#[test]
fn build_font_probe_list_custom_font_has_priority_at_index_zero() {
    let list = build_font_probe_list("  My Custom Font  ");
    assert_eq!(list.len(), NERD_FONT_CANDIDATES.len() + 1);
    assert_eq!(list[0], "My Custom Font");
    for (i, cand) in NERD_FONT_CANDIDATES.iter().enumerate() {
        assert_eq!(list[i + 1], *cand);
    }
}
