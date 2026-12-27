//! True SDF bevel optical lens refraction + shared O(1) box-blur cache for Apple Liquid Glass.

mod refract;

use super::GlassKind;
use crate::core::theme::GlassVariant;

pub use refract::{render_refracted_lens_bgra, rounded_rect_sdf_and_normal};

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

#[cfg(test)]
mod tests;
