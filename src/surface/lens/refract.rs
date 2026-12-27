use super::{adaptive_apple_veil, compute_bevel_params, PreparedGlassSource};
use crate::core::theme::GlassVariant;
use crate::surface::GlassKind;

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
