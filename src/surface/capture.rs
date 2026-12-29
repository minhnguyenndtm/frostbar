//! Live screen capture helper for Apple Liquid Glass Popups & OSD (`BitBlt + CAPTUREBLT`).
//! Uses only `Win32_Graphics_Gdi` APIs already enabled in `Cargo.toml` (`0` new crates).

use std::sync::atomic::{AtomicU64, Ordering};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC,
    ReleaseDC, SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, CAPTUREBLT, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ, ROP_CODE, SRCCOPY,
};

const MAX_CAPTURE_PIXELS: u64 = 240_000;
const DRM_BLACK_LUMA_MAX: f32 = 0.02;
const DRM_BLACK_VAR_MAX: f32 = 0.0004;

// Keep live-capture revisions disjoint from wallpaper `GLASS_BACKDROP_REV` (which starts at 1).
static CAPTURE_REV: AtomicU64 = AtomicU64::new(1 << 40);

pub struct CapturedBackdrop {
    pub rev: u64,
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub luma: f32,
    /// True when capture is near-uniform pitch black (suspected DRM / protected window).
    pub suspected_drm_black: bool,
}

/// Skip live screen capture when switching directly between popups or reopening within 50ms
/// so DWM front-buffer never yields a self-capture of the closing popup.
pub fn should_capture_live(was_open: bool, last_closed_elapsed_ms: Option<u64>) -> bool {
    !was_open && last_closed_elapsed_ms.is_none_or(|ms| ms >= 50)
}

/// Measure perceived luminance (`0.0..=1.0`) and detect near-uniform pitch-black DRM frames.
pub fn analyze_bgra_luma_and_drm(bgra: &[u8], width: u32, height: u32) -> (f32, bool) {
    let total_px = (width as usize).saturating_mul(height as usize);
    if total_px == 0 || bgra.len() < total_px.saturating_mul(4) {
        return (0.25, false);
    }
    // Sample up to ~16k evenly spaced pixels to keep analysis sub-millisecond on large surfaces.
    let stride_px = (total_px / 16_384).max(1);
    let mut sum = 0.0f64;
    let mut sum_sq = 0.0f64;
    let mut count = 0u64;
    let mut i = 0usize;
    while i < total_px {
        let off = i * 4;
        let b = bgra[off] as f64;
        let g = bgra[off + 1] as f64;
        let r = bgra[off + 2] as f64;
        let lum = (0.299 * r + 0.587 * g + 0.114 * b) / 255.0;
        sum += lum;
        sum_sq += lum * lum;
        count += 1;
        i += stride_px;
    }
    if count == 0 {
        return (0.25, false);
    }
    let mean = sum / count as f64;
    let var = (sum_sq / count as f64 - mean * mean).max(0.0);
    let luma = (mean as f32).clamp(0.0, 1.0);
    let suspected_drm_black = luma < DRM_BLACK_LUMA_MAX && (var as f32) < DRM_BLACK_VAR_MAX;
    (luma, suspected_drm_black)
}

fn downscale_opaque_bgra(src: &[u8], src_w: u32, src_h: u32, dst_w: u32, dst_h: u32) -> Vec<u8> {
    if src_w == 0 || src_h == 0 || dst_w == 0 || dst_h == 0 {
        return Vec::new();
    }
    let sw = src_w as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let src_stride = sw * 4;
    let x_spans: Vec<(usize, usize)> = (0..dst_w)
        .map(|dx| {
            let sx0 = ((dx as u64 * src_w as u64) / dst_w as u64) as u32;
            let sx1 = (((dx + 1) as u64 * src_w as u64).div_ceil(dst_w as u64) as u32)
                .max(sx0 + 1)
                .min(src_w);
            (sx0 as usize, sx1 as usize)
        })
        .collect();

    let mut out = vec![0u8; dw * dh * 4];
    for dy in 0..dh {
        let sy0 = ((dy as u64 * src_h as u64) / dst_h as u64) as u32;
        let sy1 = (((dy + 1) as u64 * src_h as u64).div_ceil(dst_h as u64) as u32)
            .max(sy0 + 1)
            .min(src_h);
        let sy0 = sy0 as usize;
        let sy1 = sy1 as usize;
        let sy_cnt = sy1 - sy0;
        let out_row = &mut out[dy * dw * 4..(dy + 1) * dw * 4];
        for (dst, &(sx0, sx1)) in out_row.as_chunks_mut::<4>().0.iter_mut().zip(&x_spans) {
            let mut sb = 0u32;
            let mut sg = 0u32;
            let mut sr = 0u32;
            for sy in sy0..sy1 {
                let row = &src[sy * src_stride..(sy + 1) * src_stride];
                for sx in sx0..sx1 {
                    let off = sx * 4;
                    sb += row[off] as u32;
                    sg += row[off + 1] as u32;
                    sr += row[off + 2] as u32;
                }
            }
            let cnt = (sy_cnt * (sx1 - sx0)) as u32;
            match cnt {
                1 => {
                    dst[0] = sb as u8;
                    dst[1] = sg as u8;
                    dst[2] = sr as u8;
                }
                2 => {
                    dst[0] = (sb >> 1) as u8;
                    dst[1] = (sg >> 1) as u8;
                    dst[2] = (sr >> 1) as u8;
                }
                4 => {
                    dst[0] = (sb >> 2) as u8;
                    dst[1] = (sg >> 2) as u8;
                    dst[2] = (sr >> 2) as u8;
                }
                c => {
                    let c = c.max(1);
                    dst[0] = (sb / c) as u8;
                    dst[1] = (sg / c) as u8;
                    dst[2] = (sr / c) as u8;
                }
            }
            dst[3] = 255;
        }
    }
    out
}

struct CaptureGuard {
    screen_dc: HDC,
    mem_dc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
}

impl Drop for CaptureGuard {
    fn drop(&mut self) {
        unsafe {
            if !self.mem_dc.0.is_null() {
                if !self.old_obj.0.is_null() && self.old_obj.0 as isize != -1 {
                    SelectObject(self.mem_dc, self.old_obj);
                }
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                let _ = DeleteDC(self.mem_dc);
            }
            if !self.screen_dc.0.is_null() {
                ReleaseDC(HWND::default(), self.screen_dc);
            }
        }
    }
}

/// Capture a physical virtual-screen rectangle (supports signed `i32` multi-monitor coords).
/// Returns `None` if dimensions are invalid or GDI fails.
pub fn capture_screen_rect(x: i32, y: i32, w: i32, h: i32) -> Option<CapturedBackdrop> {
    if w <= 0 || h <= 0 {
        return None;
    }
    let uw = w as u32;
    let uh = h as u32;
    let total_bytes = (uw as usize).checked_mul(uh as usize)?.checked_mul(4)?;

    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.0.is_null() {
            return None;
        }
        let mut guard = CaptureGuard {
            screen_dc,
            mem_dc: HDC::default(),
            dib: HBITMAP::default(),
            old_obj: HGDIOBJ::default(),
        };
        let mem_dc = CreateCompatibleDC(screen_dc);
        if mem_dc.0.is_null() {
            return None;
        }
        guard.mem_dc = mem_dc;

        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if dib.0.is_null() || bits.is_null() {
            return None;
        }
        guard.dib = dib;

        let old_obj = SelectObject(mem_dc, HGDIOBJ(dib.0));
        if old_obj.0.is_null() || old_obj.0 as isize == -1 {
            return None;
        }
        guard.old_obj = old_obj;

        let rop = ROP_CODE(SRCCOPY.0 | CAPTUREBLT.0);
        if BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, rop).is_err() {
            return None;
        }
        let _ = GdiFlush();

        let raw = std::slice::from_raw_parts(bits as *const u8, total_bytes);
        let px_count = (uw as u64) * (uh as u64);
        let (out_w, out_h, bgra) = if px_count > MAX_CAPTURE_PIXELS {
            let scale = (MAX_CAPTURE_PIXELS as f64 / px_count as f64).sqrt();
            let dw = ((uw as f64 * scale).round() as u32).max(1);
            let dh = ((uh as f64 * scale).round() as u32).max(1);
            (dw, dh, downscale_opaque_bgra(raw, uw, uh, dw, dh))
        } else {
            let mut copy = raw.to_vec();
            for px in copy.as_chunks_mut::<4>().0 {
                px[3] = 255;
            }
            (uw, uh, copy)
        };

        let (luma, suspected_drm_black) = analyze_bgra_luma_and_drm(&bgra, out_w, out_h);
        let rev = CAPTURE_REV.fetch_add(1, Ordering::AcqRel) + 1;
        Some(CapturedBackdrop {
            rev,
            width: out_w,
            height: out_h,
            bgra,
            luma,
            suspected_drm_black,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_capture_live_guards_fast_switches() {
        assert!(should_capture_live(false, None));
        assert!(should_capture_live(false, Some(50)));
        assert!(should_capture_live(false, Some(200)));
        assert!(!should_capture_live(true, None));
        assert!(!should_capture_live(true, Some(500)));
        assert!(!should_capture_live(false, Some(0)));
        assert!(!should_capture_live(false, Some(49)));
    }

    #[test]
    fn drm_black_guard_flags_uniform_black_only() {
        let black = vec![0u8; 32 * 32 * 4];
        let (luma, drm) = analyze_bgra_luma_and_drm(&black, 32, 32);
        assert!(luma < 0.01);
        assert!(drm);

        // Dark but textured (e.g. IDE background with code highlights) must NOT be flagged as DRM.
        let mut dark_ui = vec![10u8; 32 * 32 * 4];
        for i in (0..32 * 32).step_by(9) {
            dark_ui[i * 4] = 180;
            dark_ui[i * 4 + 1] = 180;
            dark_ui[i * 4 + 2] = 180;
        }
        let (_, drm_ui) = analyze_bgra_luma_and_drm(&dark_ui, 32, 32);
        assert!(!drm_ui);

        // Bright document frame has high luma and is never flagged as DRM.
        let bright = vec![240u8; 16 * 16 * 4];
        let (luma_b, drm_b) = analyze_bgra_luma_and_drm(&bright, 16, 16);
        assert!(luma_b > 0.90);
        assert!(!drm_b);
    }

    #[test]
    fn downscale_opaque_bgra_forces_opaque_alpha() {
        let mut src = vec![0u8; 8 * 8 * 4];
        for px in src.as_chunks_mut::<4>().0 {
            px[0] = 60;
            px[1] = 120;
            px[2] = 200;
            px[3] = 0; // simulate missing alpha from GDI BitBlt
        }
        let out = downscale_opaque_bgra(&src, 8, 8, 4, 4);
        assert_eq!(out.len(), 4 * 4 * 4);
        assert_eq!(&out[0..4], &[60, 120, 200, 255]);
    }

    #[test]
    #[ignore = "live desktop benchmark (run with --release -- --ignored --nocapture)"]
    fn bench_live_capture_and_prepare() {
        use std::time::Instant;

        use crate::core::theme::GlassVariant;
        use crate::surface::lens::{render_refracted_lens_bgra, PreparedGlassSource};
        use crate::surface::GlassKind;

        for (label, w, h) in [("ControlCenter", 356, 564), ("Wallpapers", 780, 540)] {
            let mut cap_ms_sum = 0.0f64;
            let mut prep_ms_sum = 0.0f64;
            let mut sdf_ms_sum = 0.0f64;
            let mut last_luma = 0.0f32;
            let mut last_drm = false;
            let mut last_dims = (0u32, 0u32);
            const ITERS: usize = 5;
            for _ in 0..ITERS {
                let t0 = Instant::now();
                let cap = capture_screen_rect(120, 120, w, h).expect("BitBlt capture");
                let cap_ms = t0.elapsed().as_secs_f64() * 1000.0;
                cap_ms_sum += cap_ms;
                last_luma = cap.luma;
                last_drm = cap.suspected_drm_black;
                last_dims = (cap.width, cap.height);

                let t1 = Instant::now();
                let prep = PreparedGlassSource::prepare_from_bgra(
                    cap.rev,
                    cap.width,
                    cap.height,
                    &cap.bgra,
                    GlassVariant::Regular,
                    cap.luma >= 0.53,
                )
                .expect("prepare");
                let prep_ms = t1.elapsed().as_secs_f64() * 1000.0;
                prep_ms_sum += prep_ms;

                let t2 = Instant::now();
                let _lens = render_refracted_lens_bgra(
                    &prep,
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                    w as u32,
                    h as u32,
                    22.0,
                    GlassVariant::Regular,
                    GlassKind::Popup,
                    cap.luma >= 0.53,
                    cap.luma,
                )
                .expect("lens");
                let sdf_ms = t2.elapsed().as_secs_f64() * 1000.0;
                sdf_ms_sum += sdf_ms;
            }
            println!(
                "BENCH {label} ({w}x{h} -> {}x{}): capture={:.2}ms prepare={:.2}ms sdf={:.2}ms total={:.2}ms luma={:.3} drm={}",
                last_dims.0,
                last_dims.1,
                cap_ms_sum / ITERS as f64,
                prep_ms_sum / ITERS as f64,
                sdf_ms_sum / ITERS as f64,
                (cap_ms_sum + prep_ms_sum + sdf_ms_sum) / ITERS as f64,
                last_luma,
                last_drm
            );
        }
    }
}
