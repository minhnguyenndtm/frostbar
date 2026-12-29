use super::*;
use crate::surface::GlassKind;

#[test]
fn bevel_params_stay_thin_on_bar_surfaces() {
    for v in [
        GlassVariant::Clear,
        GlassVariant::Regular,
        GlassVariant::Tinted,
    ] {
        let (bevel_w, _, disp_thin) = compute_bevel_params(420.0, 32.0, v);
        assert!(
            2.0 * bevel_w < 32.0 * 0.45,
            "bevel too thick on 32px bar for {v:?}: {bevel_w}"
        );
        let (popup_bevel, _, disp_popup) = compute_bevel_params(356.0, 564.0, v);
        assert!((7.0..=14.0).contains(&popup_bevel));
        assert!((disp_thin - disp_popup * 0.5).abs() < 1e-5);
    }
}

#[test]
fn sdf_center_and_degenerate_sizes_never_produce_nan() {
    for (hw, hh, r) in [(0.5, 0.5, 0.5), (16.0, 16.0, 16.0), (178.0, 282.0, 22.0)] {
        let (d, nx, ny) = rounded_rect_sdf_and_normal(0.0, 0.0, hw, hh, r);
        assert!(d.is_finite() && nx.is_finite() && ny.is_finite());
        assert_eq!((nx, ny), (0.0, 0.0));
    }
}

#[test]
fn lens_corners_are_transparent_and_clear_is_less_veiled_than_tinted() {
    let mut bgra = vec![0u8; 64 * 64 * 4];
    for y in 0..64 {
        for x in 0..64 {
            let off = (y * 64 + x) * 4;
            let val = if x < 32 { 235 } else { 25 };
            bgra[off] = val;
            bgra[off + 1] = 120;
            bgra[off + 2] = 255 - val;
            bgra[off + 3] = 255;
        }
    }
    let clear_src =
        PreparedGlassSource::prepare_from_bgra(1, 64, 64, &bgra, GlassVariant::Clear, false)
            .expect("clear prepare");
    let tinted_src =
        PreparedGlassSource::prepare_from_bgra(2, 64, 64, &bgra, GlassVariant::Tinted, false)
            .expect("tinted prepare");

    let clear = render_refracted_lens_bgra(
        &clear_src,
        0.0,
        0.0,
        1.0,
        1.0,
        64,
        64,
        20.0,
        GlassVariant::Clear,
        GlassKind::Popup,
        false,
        0.4,
    )
    .expect("clear lens");
    let tinted = render_refracted_lens_bgra(
        &tinted_src,
        0.0,
        0.0,
        1.0,
        1.0,
        64,
        64,
        20.0,
        GlassVariant::Tinted,
        GlassKind::Popup,
        false,
        0.4,
    )
    .expect("tinted lens");

    for (cx, cy) in [(0, 0), (63, 0), (0, 63), (63, 63)] {
        assert_eq!(clear[(cy * 64 + cx) * 4 + 3], 0);
        assert_eq!(tinted[(cy * 64 + cx) * 4 + 3], 0);
    }

    let contrast = |buf: &[u8]| -> i32 {
        let row = 32 * 64 * 4;
        let (mut lo, mut hi) = (255i32, 0i32);
        for x in 18..46 {
            let r = buf[row + x * 4 + 2] as i32;
            lo = lo.min(r);
            hi = hi.max(r);
        }
        hi - lo
    };
    assert!(contrast(&clear) > contrast(&tinted) + 20);

    let (p_top, _) = adaptive_apple_veil(GlassKind::Popup, GlassVariant::Clear, false, 0.5);
    let (pt_top, _) = adaptive_apple_veil(GlassKind::PopupText, GlassVariant::Clear, false, 0.5);
    assert!((pt_top - p_top - 0.14).abs() < 1e-4);

    let tiny = render_refracted_lens_bgra(
        &clear_src,
        0.0,
        0.0,
        1.0,
        1.0,
        1,
        1,
        4.0,
        GlassVariant::Regular,
        GlassKind::Osd,
        true,
        0.8,
    );
    assert_eq!(tiny.expect("1x1 lens").len(), 4);
}

#[test]
fn cropped_band_prepare_matches_bar_uv_region() {
    let mut bgra = vec![0u8; 80 * 60 * 4];
    for y in 0..60 {
        let val = if y < 12 { 220 } else { 20 };
        for x in 0..80 {
            let off = (y * 80 + x) * 4;
            bgra[off] = val;
            bgra[off + 1] = val;
            bgra[off + 2] = val;
            bgra[off + 3] = 255;
        }
    }
    let band = PreparedGlassSource::prepare_crop_from_bgra(
        7,
        80,
        60,
        &bgra,
        0.0,
        0.12,
        GlassVariant::Regular,
        false,
    )
    .expect("band prepare");
    assert!(band.height < 60);
    let out = render_refracted_lens_bgra(
        &band,
        0.0,
        0.0,
        0.5,
        0.12,
        40,
        32,
        16.0,
        GlassVariant::Regular,
        GlassKind::Bar,
        false,
        0.8,
    )
    .expect("band lens");
    let mid = (16 * 40 + 20) * 4;
    assert!(
        out[mid] > 70,
        "expected bright band sample, got {}",
        out[mid]
    );
}

#[test]
fn row_major_box_blur_matches_reference_across_fast_and_tiny_sizes() {
    fn ref_blur(src: &[u8], w: usize, h: usize, radius: usize, passes: usize) -> Vec<u8> {
        let mut a = src.to_vec();
        let mut b = vec![0u8; src.len()];
        let denom = (radius * 2 + 1) as u64;
        let inv = (1u64 << 20).div_ceil(denom) as u32;
        let w_max = (w - 1) as isize;
        let h_max = (h - 1) as isize;
        let r = radius as isize;
        for _ in 0..passes {
            for y in 0..h {
                for x in 0..w {
                    let (mut sb, mut sg, mut sr) = (0u32, 0u32, 0u32);
                    for k in -r..=r {
                        let xx = (x as isize + k).clamp(0, w_max) as usize;
                        let off = (y * w + xx) * 4;
                        sb += a[off] as u32;
                        sg += a[off + 1] as u32;
                        sr += a[off + 2] as u32;
                    }
                    let o = (y * w + x) * 4;
                    b[o] = ((sb * inv) >> 20).min(255) as u8;
                    b[o + 1] = ((sg * inv) >> 20).min(255) as u8;
                    b[o + 2] = ((sr * inv) >> 20).min(255) as u8;
                    b[o + 3] = 255;
                }
            }
            for y in 0..h {
                for x in 0..w {
                    let (mut sb, mut sg, mut sr) = (0u32, 0u32, 0u32);
                    for k in -r..=r {
                        let yy = (y as isize + k).clamp(0, h_max) as usize;
                        let off = (yy * w + x) * 4;
                        sb += b[off] as u32;
                        sg += b[off + 1] as u32;
                        sr += b[off + 2] as u32;
                    }
                    let o = (y * w + x) * 4;
                    a[o] = ((sb * inv) >> 20).min(255) as u8;
                    a[o + 1] = ((sg * inv) >> 20).min(255) as u8;
                    a[o + 2] = ((sr * inv) >> 20).min(255) as u8;
                    a[o + 3] = 255;
                }
            }
        }
        a
    }

    let mut scratch = Vec::new();
    let mut acc = Vec::new();
    for &(w, h, r, passes) in &[(1, 1, 2, 2), (5, 4, 3, 2), (37, 23, 4, 3)] {
        let mut src = vec![0u8; w * h * 4];
        for (i, px) in src.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            px[0] = ((i * 53 + 17) & 255) as u8;
            px[1] = ((i * 97 + 41) & 255) as u8;
            px[2] = ((i * 131 + 73) & 255) as u8;
            px[3] = 255;
        }
        let fast = box_blur_bgra_with_scratch(&src, w, h, r, passes, &mut scratch, &mut acc);
        let expected = ref_blur(&src, w, h, r, passes);
        assert_eq!(fast, expected, "blur mismatch for {w}x{h} r={r} p={passes}");
    }
}

#[test]
fn sdf_edges_and_corners_match_unit_normals() {
    // Straight top edge (qx <= 0, qy > 0)
    let (d, nx, ny) = rounded_rect_sdf_and_normal(0.0, -90.0, 100.0, 100.0, 20.0);
    assert!((d - (-10.0)).abs() < 1e-4);
    assert!((nx - 0.0).abs() < 1e-4 && (ny - (-1.0)).abs() < 1e-4);
    // Straight right edge (qx > 0, qy <= 0)
    let (d, nx, ny) = rounded_rect_sdf_and_normal(92.0, 10.0, 100.0, 100.0, 20.0);
    assert!((d - (-8.0)).abs() < 1e-4);
    assert!((nx - 1.0).abs() < 1e-4 && (ny - 0.0).abs() < 1e-4);
    // Outer corner arc (qx > 0, qy > 0)
    let (d, nx, ny) = rounded_rect_sdf_and_normal(83.0, 84.0, 100.0, 100.0, 20.0);
    assert!((d - (-15.0)).abs() < 1e-4);
    assert!((nx - 0.6).abs() < 1e-4 && (ny - 0.8).abs() < 1e-4);
}
