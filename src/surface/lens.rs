//! True SDF bevel optical lens refraction + shared O(1) box-blur cache for Apple Liquid Glass.

use super::GlassKind;
use crate::core::theme::GlassVariant;

/// Blur buffers at or below this pixel count stay at 1:1 resolution (e.g. Bar top strip, tests).
const FULL_RES_BLUR_MAX_PX: usize = 16_384;

/// Pre-blurred glass source shared across an entire Popup / Bento cluster or Bar strip.
/// Uses 3-pass separable integer box blur on a 0.5x buffer for large surfaces so popup opening
/// stays snappy even under `opt-level = "s"`.
pub struct PreparedGlassSource {
    pub source_key: u64,
    pub width: u32,
    pub height: u32,
    /// Vertical slice `[v_origin, v_origin + v_span]` of the full source represented by this buffer.
    pub v_origin: f32,
    pub v_span: f32,
    interior_bgra: Vec<u8>,
    edge_bgra: Vec<u8>,
}

/// Separate bevel geometry & chromatic dispersion scaling for thin bars (`<= 44px`) vs popups.
pub fn compute_bevel_params(w: f32, h: f32, variant: GlassVariant) -> (f32, f32, f32) {
    let min_dim = w.min(h).max(1.0);
    let is_thin = min_dim <= 44.0;
    let bevel_w = if is_thin {
        (min_dim * 0.18).clamp(3.5, 6.5)
    } else {
        (min_dim * 0.30).clamp(7.0, 14.0)
    };
    let (refract_scale, disp_base) = match variant {
        GlassVariant::Clear => (1.25, 1.35),
        GlassVariant::Regular => (1.00, 1.05),
        GlassVariant::Tinted => (0.65, 0.55),
    };
    let disp_px = disp_base * if is_thin { 0.50 } else { 1.0 };
    (bevel_w, refract_scale, disp_px)
}

/// Adaptive neutral achromatic veil alphas `(top, bottom)` for Apple Liquid Glass.
pub fn adaptive_apple_veil(
    kind: GlassKind,
    variant: GlassVariant,
    is_light: bool,
    luma: f32,
) -> (f32, f32) {
    let l = luma.clamp(0.0, 1.0);
    let contrast_t = if is_light { 1.0 - l } else { l };
    let (mut top, mut bot) = match variant {
        GlassVariant::Clear => (0.14 + 0.10 * contrast_t, 0.20 + 0.10 * contrast_t),
        GlassVariant::Regular => (0.38 + 0.12 * contrast_t, 0.44 + 0.12 * contrast_t),
        GlassVariant::Tinted => (0.60 + 0.12 * contrast_t, 0.66 + 0.12 * contrast_t),
    };
    match kind {
        GlassKind::PopupText => {
            let scrim = match variant {
                GlassVariant::Clear => 0.14,
                GlassVariant::Regular => 0.05,
                GlassVariant::Tinted => 0.0,
            };
            top += scrim;
            bot += scrim;
        }
        GlassKind::Tooltip => {
            let scrim = match variant {
                GlassVariant::Clear => 0.12,
                GlassVariant::Regular => 0.08,
                GlassVariant::Tinted => 0.04,
            };
            top += scrim;
            bot += scrim;
        }
        GlassKind::Bar | GlassKind::Osd | GlassKind::Popup => {}
    }
    (top.clamp(0.08, 0.90), bot.clamp(0.10, 0.92))
}

fn to_opaque_bgra(bgra: &[u8], w: u32, h: u32) -> Option<(u32, u32, Vec<u8>)> {
    let total_px = (w as usize).checked_mul(h as usize)?;
    let total_bytes = total_px.checked_mul(4)?;
    if bgra.len() < total_bytes {
        return None;
    }
    let slice = &bgra[..total_bytes];
    if total_px <= FULL_RES_BLUR_MAX_PX || w < 4 || h < 4 {
        let mut out = vec![0u8; total_bytes];
        for (src, dst) in slice
            .as_chunks::<4>()
            .0
            .iter()
            .zip(out.as_chunks_mut::<4>().0.iter_mut())
        {
            let a = src[3] as u32;
            if a == 255 {
                dst[0] = src[0];
                dst[1] = src[1];
                dst[2] = src[2];
            } else if let Some(b) = (src[0] as u32 * 255).checked_div(a) {
                dst[0] = b.min(255) as u8;
                dst[1] = ((src[1] as u32 * 255) / a).min(255) as u8;
                dst[2] = ((src[2] as u32 * 255) / a).min(255) as u8;
            }
            dst[3] = 255;
        }
        return Some((w, h, out));
    }

    // 2x box downsample cuts blur cost by ~4x with zero visible loss on frosted glass.
    let dw = w.div_ceil(2);
    let dh = h.div_ceil(2);
    let iw = w as usize;
    let mut out = vec![0u8; (dw as usize) * (dh as usize) * 4];
    for dy in 0..dh as usize {
        let sy0 = dy * 2;
        let sy1 = (sy0 + 1).min(h as usize - 1);
        let r0 = sy0 * iw * 4;
        let r1 = sy1 * iw * 4;
        for dx in 0..dw as usize {
            let sx0 = dx * 2;
            let sx1 = (sx0 + 1).min(iw - 1);
            let i00 = r0 + sx0 * 4;
            let i10 = r0 + sx1 * 4;
            let i01 = r1 + sx0 * 4;
            let i11 = r1 + sx1 * 4;
            let dst = (dy * dw as usize + dx) * 4;
            out[dst] = ((slice[i00] as u32
                + slice[i10] as u32
                + slice[i01] as u32
                + slice[i11] as u32
                + 2)
                >> 2) as u8;
            out[dst + 1] = ((slice[i00 + 1] as u32
                + slice[i10 + 1] as u32
                + slice[i01 + 1] as u32
                + slice[i11 + 1] as u32
                + 2)
                >> 2) as u8;
            out[dst + 2] = ((slice[i00 + 2] as u32
                + slice[i10 + 2] as u32
                + slice[i01 + 2] as u32
                + slice[i11 + 2] as u32
                + 2)
                >> 2) as u8;
            out[dst + 3] = 255;
        }
    }
    Some((dw, dh, out))
}

fn sigma_to_box_radius(sigma: f32, passes: usize) -> usize {
    if sigma < 0.6 || passes == 0 {
        return 0;
    }
    let w_ideal = ((12.0 * sigma * sigma) / passes as f32 + 1.0).sqrt();
    let mut wl = w_ideal.floor() as isize;
    if wl % 2 == 0 {
        wl -= 1;
    }
    ((wl.max(1) - 1) / 2) as usize
}

/// O(w * h) separable horizontal + vertical running-sum box blur (division-free inner loop).
fn box_blur_bgra(src: &[u8], w: usize, h: usize, radius: usize, passes: usize) -> Vec<u8> {
    if radius == 0 || passes == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut a = src.to_vec();
    let mut b = vec![0u8; src.len()];
    let denom = (radius * 2 + 1) as u64;
    // 20-bit reciprocal multiply avoids division per pixel and cannot overflow u32.
    let inv = (1u64 << 20).div_ceil(denom) as u32;
    let w_max = (w - 1) as isize;
    let h_max = (h - 1) as isize;
    let r = radius as isize;

    for _ in 0..passes {
        // Horizontal pass: a -> b
        for y in 0..h {
            let row = y * w * 4;
            let mut sb = a[row] as u32 * (radius as u32 + 1);
            let mut sg = a[row + 1] as u32 * (radius as u32 + 1);
            let mut sr = a[row + 2] as u32 * (radius as u32 + 1);
            for k in 1..=r {
                let x = k.min(w_max) as usize;
                let off = row + x * 4;
                sb += a[off] as u32;
                sg += a[off + 1] as u32;
                sr += a[off + 2] as u32;
            }
            for x in 0..w {
                let out_off = row + x * 4;
                b[out_off] = ((sb * inv) >> 20).min(255) as u8;
                b[out_off + 1] = ((sg * inv) >> 20).min(255) as u8;
                b[out_off + 2] = ((sr * inv) >> 20).min(255) as u8;
                b[out_off + 3] = 255;

                let x_sub = (x as isize - r).clamp(0, w_max) as usize;
                let x_add = (x as isize + r + 1).clamp(0, w_max) as usize;
                let o_sub = row + x_sub * 4;
                let o_add = row + x_add * 4;
                sb = sb + a[o_add] as u32 - a[o_sub] as u32;
                sg = sg + a[o_add + 1] as u32 - a[o_sub + 1] as u32;
                sr = sr + a[o_add + 2] as u32 - a[o_sub + 2] as u32;
            }
        }
        // Vertical pass: b -> a
        let stride = w * 4;
        for x in 0..w {
            let col = x * 4;
            let mut sb = b[col] as u32 * (radius as u32 + 1);
            let mut sg = b[col + 1] as u32 * (radius as u32 + 1);
            let mut sr = b[col + 2] as u32 * (radius as u32 + 1);
            for k in 1..=r {
                let y = k.min(h_max) as usize;
                let off = y * stride + col;
                sb += b[off] as u32;
                sg += b[off + 1] as u32;
                sr += b[off + 2] as u32;
            }
            for y in 0..h {
                let out_off = y * stride + col;
                a[out_off] = ((sb * inv) >> 20).min(255) as u8;
                a[out_off + 1] = ((sg * inv) >> 20).min(255) as u8;
                a[out_off + 2] = ((sr * inv) >> 20).min(255) as u8;
                a[out_off + 3] = 255;

                let y_sub = (y as isize - r).clamp(0, h_max) as usize;
                let y_add = (y as isize + r + 1).clamp(0, h_max) as usize;
                let o_sub = y_sub * stride + col;
                let o_add = y_add * stride + col;
                sb = sb + b[o_add] as u32 - b[o_sub] as u32;
                sg = sg + b[o_add + 1] as u32 - b[o_sub + 1] as u32;
                sr = sr + b[o_add + 2] as u32 - b[o_sub + 2] as u32;
            }
        }
    }
    a
}

fn apply_vibrancy_in_place(bgra: &mut [u8], boost: f32) {
    let boost_q = (boost * 256.0).round() as i32;
    for px in bgra.as_chunks_mut::<4>().0 {
        let b = px[0] as i32;
        let g = px[1] as i32;
        let r = px[2] as i32;
        let lum = (29 * b + 150 * g + 77 * r) >> 8;
        px[0] = (lum + (((b - lum) * boost_q) >> 8)).clamp(0, 255) as u8;
        px[1] = (lum + (((g - lum) * boost_q) >> 8)).clamp(0, 255) as u8;
        px[2] = (lum + (((r - lum) * boost_q) >> 8)).clamp(0, 255) as u8;
        px[3] = 255;
    }
}

impl PreparedGlassSource {
    /// Blur a full BGRA buffer once into interior + sharper edge buffers.
    pub fn prepare_from_bgra(
        source_key: u64,
        src_w: u32,
        src_h: u32,
        bgra: &[u8],
        variant: GlassVariant,
        is_light: bool,
    ) -> Option<Self> {
        Self::prepare_crop_from_bgra(source_key, src_w, src_h, bgra, 0.0, 1.0, variant, is_light)
    }

    /// Blur only a horizontal band `[v0, v1]` (with blur padding) so the 3 Bar islands share one
    /// fast blur pass without processing the unused lower wallpaper.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare_crop_from_bgra(
        source_key: u64,
        src_w: u32,
        src_h: u32,
        bgra: &[u8],
        v0: f32,
        v1: f32,
        variant: GlassVariant,
        is_light: bool,
    ) -> Option<Self> {
        if src_w == 0 || src_h == 0 {
            return None;
        }
        let sigma = variant.blur_sigma();
        let pad_rows = (sigma * 2.0).ceil() as i32;
        let y0 = ((v0.clamp(0.0, 1.0) * src_h as f32).floor() as i32 - pad_rows)
            .clamp(0, src_h as i32 - 1) as u32;
        let y1 = ((v1.clamp(0.0, 1.0) * src_h as f32).ceil() as i32 + pad_rows)
            .clamp(y0 as i32 + 1, src_h as i32) as u32;
        let crop_h = y1 - y0;
        let row_bytes = (src_w as usize).checked_mul(4)?;
        let start = (y0 as usize).checked_mul(row_bytes)?;
        let end = (y1 as usize).checked_mul(row_bytes)?;
        if bgra.len() < end {
            return None;
        }
        let (bw, bh, base) = to_opaque_bgra(&bgra[start..end], src_w, crop_h)?;
        let scale = bw as f32 / src_w as f32;
        let int_r = sigma_to_box_radius(sigma * scale, 3);
        let edge_r = sigma_to_box_radius((sigma * 0.35 * scale).max(0.6), 2);
        let mut interior_bgra = box_blur_bgra(&base, bw as usize, bh as usize, int_r, 3);
        let mut edge_bgra = box_blur_bgra(&base, bw as usize, bh as usize, edge_r, 2);
        let (int_boost, edge_boost) = if is_light { (1.12, 1.14) } else { (1.18, 1.22) };
        apply_vibrancy_in_place(&mut interior_bgra, int_boost);
        apply_vibrancy_in_place(&mut edge_bgra, edge_boost);
        Some(Self {
            source_key,
            width: bw,
            height: bh,
            v_origin: y0 as f32 / src_h as f32,
            v_span: (crop_h as f32 / src_h as f32).max(1e-4),
            interior_bgra,
            edge_bgra,
        })
    }
}

/// Signed distance and outward unit normal for a centered rounded rectangle.
/// Guards `grad_len < 1e-4` so center/degenerate pixels never produce `NaN`.
#[inline]
pub fn rounded_rect_sdf_and_normal(
    px: f32,
    py: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
) -> (f32, f32, f32) {
    let r = radius.clamp(0.0, half_w.min(half_h));
    let qx = px.abs() - (half_w - r);
    let qy = py.abs() - (half_h - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let out_dist = (ox * ox + oy * oy).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    let sdf = out_dist + in_dist - r;

    let (gx, gy) = if qx > 0.0 || qy > 0.0 {
        (ox * px.signum(), oy * py.signum())
    } else if px.abs() < 1e-4 && py.abs() < 1e-4 {
        (0.0, 0.0)
    } else if qx > qy {
        (px.signum(), 0.0)
    } else {
        (0.0, py.signum())
    };
    let grad_len = (gx * gx + gy * gy).sqrt();
    if grad_len < 1e-4 || !grad_len.is_finite() {
        (sdf, 0.0, 0.0)
    } else {
        (sdf, gx / grad_len, gy / grad_len)
    }
}

#[inline]
fn sample_bilinear_rgb(buf: &[u8], w: u32, h: u32, fx: f32, fy: f32) -> (f32, f32, f32) {
    let max_x = (w - 1) as f32;
    let max_y = (h - 1) as f32;
    let x = fx.clamp(0.0, max_x);
    let y = fy.clamp(0.0, max_y);
    let x0 = x.floor() as usize;
    let y0 = y.floor() as usize;
    let x1 = (x0 + 1).min(w as usize - 1);
    let y1 = (y0 + 1).min(h as usize - 1);
    let tx = x - x0 as f32;
    let ty = y - y0 as f32;
    let iw = w as usize;

    let i00 = (y0 * iw + x0) * 4;
    let i10 = (y0 * iw + x1) * 4;
    let i01 = (y1 * iw + x0) * 4;
    let i11 = (y1 * iw + x1) * 4;

    let w00 = (1.0 - tx) * (1.0 - ty);
    let w10 = tx * (1.0 - ty);
    let w01 = (1.0 - tx) * ty;
    let w11 = tx * ty;

    let r = buf[i00 + 2] as f32 * w00
        + buf[i10 + 2] as f32 * w10
        + buf[i01 + 2] as f32 * w01
        + buf[i11 + 2] as f32 * w11;
    let g = buf[i00 + 1] as f32 * w00
        + buf[i10 + 1] as f32 * w10
        + buf[i01 + 1] as f32 * w01
        + buf[i11 + 1] as f32 * w11;
    let b = buf[i00] as f32 * w00
        + buf[i10] as f32 * w10
        + buf[i01] as f32 * w01
        + buf[i11] as f32 * w11;
    (r, g, b)
}

/// Fast fixed-point bilinear sample for the SDF-free interior span.
#[inline]
fn sample_bilinear_u8_fp(
    buf: &[u8],
    iw: usize,
    w_max: usize,
    h_max: usize,
    fx: u32,
    fy: u32,
) -> (u32, u32, u32) {
    let x0 = ((fx >> 8) as usize).min(w_max);
    let y0 = ((fy >> 8) as usize).min(h_max);
    let x1 = (x0 + 1).min(w_max);
    let y1 = (y0 + 1).min(h_max);
    let tx = fx & 255;
    let ty = fy & 255;
    let itx = 256 - tx;
    let ity = 256 - ty;
    let r0 = y0 * iw * 4;
    let r1 = y1 * iw * 4;
    let i00 = r0 + x0 * 4;
    let i10 = r0 + x1 * 4;
    let i01 = r1 + x0 * 4;
    let i11 = r1 + x1 * 4;

    let ch = |c: usize| -> u32 {
        let top = buf[i00 + c] as u32 * itx + buf[i10 + c] as u32 * tx;
        let bot = buf[i01 + c] as u32 * itx + buf[i11 + c] as u32 * tx;
        (top * ity + bot * ty) >> 16
    };
    (ch(2), ch(1), ch(0))
}

/// Render a premultiplied BGRA rounded-rect lens bitmap from a shared `PreparedGlassSource`.
/// Uses a division/sqrt-free fixed-point fast path across the interior and runs full SDF bevel
/// refraction + RGB chromatic dispersion strictly on the outer bevel ring.
#[allow(clippy::too_many_arguments)]
pub fn render_refracted_lens_bgra(
    src: &PreparedGlassSource,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    dst_w: u32,
    dst_h: u32,
    radius_px: f32,
    variant: GlassVariant,
    kind: GlassKind,
    is_light: bool,
    luma: f32,
) -> Option<Vec<u8>> {
    if dst_w == 0 || dst_h == 0 || src.width == 0 || src.height == 0 {
        return None;
    }
    let out_bytes = (dst_w as usize)
        .checked_mul(dst_h as usize)?
        .checked_mul(4)?;
    let mut out = vec![0u8; out_bytes];

    let wf = dst_w as f32;
    let hf = dst_h as f32;
    let half_w = wf * 0.5;
    let half_h = hf * 0.5;
    let r_clamped = radius_px.clamp(0.0, half_w.min(half_h));
    let (bevel_w, refract_scale, disp_px) = compute_bevel_params(wf, hf, variant);
    let (veil_top, veil_bot) = adaptive_apple_veil(kind, variant, is_light, luma);
    let (veil_r, veil_g, veil_b) = if is_light {
        (246.0f32, 248.0f32, 252.0f32)
    } else {
        (16.0f32, 18.0f32, 22.0f32)
    };

    // Map global UV `[v0, v1]` into the (possibly cropped) `PreparedGlassSource` height.
    let lv0 = ((v0 - src.v_origin) / src.v_span).clamp(0.0, 1.0);
    let lv1 = ((v1 - src.v_origin) / src.v_span).clamp(0.0, 1.0);
    let sx0 = u0.clamp(0.0, 1.0) * (src.width - 1) as f32;
    let sx1 = u1.clamp(0.0, 1.0) * (src.width - 1) as f32;
    let sy0 = lv0 * (src.height - 1) as f32;
    let sy1 = lv1 * (src.height - 1) as f32;
    let span_x = sx1 - sx0;
    let span_y = sy1 - sy0;
    let shift_sx_scale = (span_x.abs() / wf).max(0.25);
    let shift_sy_scale = (span_y.abs() / hf).max(0.25);
    let disp_sx = disp_px * shift_sx_scale;
    let disp_sy = disp_px * shift_sy_scale;
    let fresnel_strength = if is_light { 0.20f32 } else { 0.16f32 };

    // Safe interior margins where SDF <= -bevel_w and alpha == 1.0 everywhere.
    let edge_pad = bevel_w.ceil() as u32 + 1;
    let corner_pad = (r_clamped + bevel_w).ceil() as u32 + 1;
    let iw = src.width as usize;
    let w_max = src.width as usize - 1;
    let h_max = src.height as usize - 1;
    let sx_step_signed = ((span_x / wf) * 256.0) as i32;
    let sx0_fp = (sx0 * 256.0) as i32;

    for y in 0..dst_h {
        let fy_norm = (y as f32 + 0.5) / hf;
        let py = (y as f32 + 0.5) - half_h;
        let base_sy = sy0 + fy_norm * span_y;
        let veil_a = veil_top + (veil_bot - veil_top) * fy_norm;
        let inv_veil = 1.0 - veil_a;
        let veil_q = (veil_a * 256.0).round() as u32;
        let inv_veil_q = 256 - veil_q;
        let vr_q = veil_r as u32 * veil_q;
        let vg_q = veil_g as u32 * veil_q;
        let vb_q = veil_b as u32 * veil_q;
        let fy_fp = (base_sy.max(0.0) * 256.0) as u32;
        let row_off = (y as usize) * (dst_w as usize) * 4;

        let (int_start, int_end) = if y >= edge_pad && y + edge_pad < dst_h {
            let pad_x = if y >= corner_pad && y + corner_pad < dst_h {
                edge_pad
            } else {
                corner_pad
            };
            if pad_x * 2 < dst_w {
                (pad_x, dst_w - pad_x)
            } else {
                (dst_w, dst_w)
            }
        } else {
            (dst_w, dst_w)
        };

        let render_bevel_px = |x: u32, out_buf: &mut [u8]| {
            let fx_norm = (x as f32 + 0.5) / wf;
            let px = (x as f32 + 0.5) - half_w;
            let (d, nx, ny) = rounded_rect_sdf_and_normal(px, py, half_w, half_h, r_clamped);
            let alpha = (0.5 - d).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                return;
            }
            let base_sx = sx0 + fx_norm * span_x;
            let depth = (-d).max(0.0);

            let (mut r, mut g, mut b) = if depth < bevel_w {
                let t = (1.0 - depth / bevel_w).clamp(0.0, 1.0);
                let bend = t * t * (3.0 - 2.0 * t);
                let shift = bend * bevel_w * 0.52 * refract_scale;
                let rx = base_sx - nx * shift * shift_sx_scale;
                let ry = base_sy - ny * shift * shift_sy_scale;

                let (ir, ig, ib) =
                    sample_bilinear_rgb(&src.interior_bgra, src.width, src.height, rx, ry);
                let (er, _, _) = sample_bilinear_rgb(
                    &src.edge_bgra,
                    src.width,
                    src.height,
                    rx + nx * disp_sx * bend,
                    ry + ny * disp_sy * bend,
                );
                let (_, eg, _) = sample_bilinear_rgb(&src.edge_bgra, src.width, src.height, rx, ry);
                let (_, _, eb) = sample_bilinear_rgb(
                    &src.edge_bgra,
                    src.width,
                    src.height,
                    rx - nx * disp_sx * bend,
                    ry - ny * disp_sy * bend,
                );
                let mut cr = ir + (er - ir) * bend;
                let mut cg = ig + (eg - ig) * bend;
                let mut cb = ib + (eb - ib) * bend;

                // Subtle directional Fresnel highlight biased toward upper-left key light.
                let dir_light =
                    ((-nx - ny) * std::f32::consts::FRAC_1_SQRT_2).max(0.0) * 0.65 + 0.35;
                let rim_lit = t * t * fresnel_strength * dir_light;
                cr += (255.0 - cr) * rim_lit;
                cg += (255.0 - cg) * rim_lit;
                cb += (255.0 - cb) * rim_lit;
                (cr, cg, cb)
            } else {
                sample_bilinear_rgb(&src.interior_bgra, src.width, src.height, base_sx, base_sy)
            };

            r = (r * inv_veil + veil_r * veil_a).clamp(0.0, 255.0);
            g = (g * inv_veil + veil_g * veil_a).clamp(0.0, 255.0);
            b = (b * inv_veil + veil_b * veil_a).clamp(0.0, 255.0);

            let off = row_off + (x as usize) * 4;
            out_buf[off] = (b * alpha).round().clamp(0.0, 255.0) as u8;
            out_buf[off + 1] = (g * alpha).round().clamp(0.0, 255.0) as u8;
            out_buf[off + 2] = (r * alpha).round().clamp(0.0, 255.0) as u8;
            out_buf[off + 3] = (alpha * 255.0).round().clamp(0.0, 255.0) as u8;
        };

        if int_start < int_end {
            for x in 0..int_start {
                render_bevel_px(x, &mut out);
            }
            let mut fx_fp = sx0_fp + sx_step_signed * (int_start as i32) + (sx_step_signed >> 1);
            for x in int_start..int_end {
                let (r, g, b) = sample_bilinear_u8_fp(
                    &src.interior_bgra,
                    iw,
                    w_max,
                    h_max,
                    fx_fp.max(0) as u32,
                    fy_fp,
                );
                let off = row_off + (x as usize) * 4;
                out[off] = ((b * inv_veil_q + vb_q) >> 8).min(255) as u8;
                out[off + 1] = ((g * inv_veil_q + vg_q) >> 8).min(255) as u8;
                out[off + 2] = ((r * inv_veil_q + vr_q) >> 8).min(255) as u8;
                out[off + 3] = 255;
                fx_fp += sx_step_signed;
            }
            for x in int_end..dst_w {
                render_bevel_px(x, &mut out);
            }
        } else {
            for x in 0..dst_w {
                render_bevel_px(x, &mut out);
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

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
        let (pt_top, _) =
            adaptive_apple_veil(GlassKind::PopupText, GlassVariant::Clear, false, 0.5);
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
}
