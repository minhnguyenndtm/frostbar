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
