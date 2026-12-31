use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1GradientStopCollection, ID2D1SolidColorBrush,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE, D2D1_RENDER_TARGET_TYPE_DEFAULT,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::core::theme;

pub mod capture;
mod draw;
mod effects;
pub mod font;
pub mod lens;
mod motion;
pub mod tooltip;
pub use capture::{capture_screen_rect, should_capture_live, CapturedBackdrop};
pub use effects::{GlassControlStyle, GlassKind, GlassPointer, ScreenRegion, TAHOE_VALUE_W};
pub use font::*;
pub use lens::{
    adaptive_apple_veil, compute_bevel_params, render_refracted_lens_bgra,
    rounded_rect_sdf_and_normal, PreparedGlassSource,
};
pub use motion::*;
pub use tooltip::*;

static SOFTWARE_RENDER: AtomicBool = AtomicBool::new(false);

pub fn set_software_render(enabled: bool) {
    SOFTWARE_RENDER.store(enabled, Ordering::Release);
}

pub fn software_render_enabled() -> bool {
    SOFTWARE_RENDER.load(Ordering::Acquire)
}

pub fn scale_px(logical: i32, dpi: f32) -> i32 {
    let scale = (dpi / 96.0).max(0.5);
    ((logical as f32) * scale).round().max(1.0) as i32
}

pub struct LayeredSurface {
    hdc: HDC,
    dib: HBITMAP,
    old_obj: HGDIOBJ,
    pub target: ManuallyDrop<ID2D1DCRenderTarget>,
    brush: ManuallyDrop<ID2D1SolidColorBrush>,
    /// Logical DIP width used by UI layouts.
    pub width: i32,
    /// Logical DIP height used by UI layouts.
    pub height: i32,
    /// Physical backing DIB width in device pixels.
    pub phys_width: i32,
    /// Physical backing DIB height in device pixels.
    pub phys_height: i32,
    pub dpi: f32,
    pub(crate) captured_backdrop: RefCell<Option<Arc<CapturedBackdrop>>>,
    pub(crate) prepared_glass: RefCell<Option<(u64, PreparedGlassSource)>>,
    pub(crate) lens_cache: RefCell<HashMap<u64, ID2D1Bitmap>>,
    pub(crate) grad_stops_cache: RefCell<HashMap<u64, ID2D1GradientStopCollection>>,
    pub(crate) backdrop_region: Cell<Option<ScreenRegion>>,
    pub(crate) glass_pointer: Cell<Option<GlassPointer>>,
    pub(crate) glass_press: Cell<Option<GlassPress>>,
    present_alpha: Cell<u8>,
    present_offset_y: Cell<i32>,
    transform: Cell<Matrix3x2>,
}

impl LayeredSurface {
    pub fn new(
        ctx: &D2DContext,
        logical_width: i32,
        logical_height: i32,
        dpi: f32,
    ) -> windows::core::Result<Self> {
        if software_render_enabled() {
            return Self::new_with_type(
                ctx,
                logical_width,
                logical_height,
                dpi,
                D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            );
        }
        match Self::new_with_type(
            ctx,
            logical_width,
            logical_height,
            dpi,
            D2D1_RENDER_TARGET_TYPE_DEFAULT,
        ) {
            Ok(surf) => Ok(surf),
            Err(_) => {
                // Auto-fallback to WARP when hardware D3D11/Direct2D initialization fails.
                SOFTWARE_RENDER.store(true, Ordering::Release);
                Self::new_with_type(
                    ctx,
                    logical_width,
                    logical_height,
                    dpi,
                    D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                )
            }
        }
    }

    fn new_with_type(
        ctx: &D2DContext,
        logical_width: i32,
        logical_height: i32,
        dpi: f32,
        rt_type: D2D1_RENDER_TARGET_TYPE,
    ) -> windows::core::Result<Self> {
        let lw = logical_width.max(1);
        let lh = logical_height.max(1);
        let safe_dpi = dpi.max(48.0);
        let pw = scale_px(lw, safe_dpi);
        let ph = scale_px(lh, safe_dpi);
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let hdc = CreateCompatibleDC(screen_dc);
            ReleaseDC(HWND::default(), screen_dc);
            if hdc.0.is_null() {
                return Err(windows::core::Error::from_win32());
            }

            let Some((dib, old_obj)) = create_dib(hdc, pw, ph) else {
                let _ = DeleteDC(hdc);
                return Err(windows::core::Error::from_win32());
            };
            // Ensure GDI objects are released if Direct2D creation or BindDC fails (e.g. WARP fallback).
            struct GdiCleanupGuard {
                hdc: HDC,
                dib: HBITMAP,
                old_obj: HGDIOBJ,
                armed: bool,
            }
            impl Drop for GdiCleanupGuard {
                fn drop(&mut self) {
                    if self.armed {
                        unsafe {
                            if !self.old_obj.0.is_null() {
                                SelectObject(self.hdc, self.old_obj);
                            }
                            if !self.dib.0.is_null() {
                                let _ = DeleteObject(HGDIOBJ(self.dib.0));
                            }
                            if !self.hdc.0.is_null() {
                                let _ = DeleteDC(self.hdc);
                            }
                        }
                    }
                }
            }
            let mut gdi_guard = GdiCleanupGuard {
                hdc,
                dib,
                old_obj,
                armed: true,
            };

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: rt_type,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: safe_dpi,
                dpiY: safe_dpi,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = ctx.d2d.CreateDCRenderTarget(&rt_props)?;
            // CRITICAL: ClearType breaks alpha on UpdateLayeredWindow!
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            let rc = windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: pw,
                bottom: ph,
            };
            target.BindDC(hdc, &rc)?;
            let brush = target.CreateSolidColorBrush(&theme::TEXT, None)?;
            gdi_guard.armed = false;

            Ok(Self {
                hdc,
                dib,
                old_obj,
                target: ManuallyDrop::new(target),
                brush: ManuallyDrop::new(brush),
                width: lw,
                height: lh,
                phys_width: pw,
                phys_height: ph,
                dpi: safe_dpi,
                captured_backdrop: RefCell::new(None),
                prepared_glass: RefCell::new(None),
                lens_cache: RefCell::new(HashMap::new()),
                grad_stops_cache: RefCell::new(HashMap::new()),
                backdrop_region: Cell::new(None),
                glass_pointer: Cell::new(None),
                glass_press: Cell::new(None),
                present_alpha: Cell::new(255),
                present_offset_y: Cell::new(0),
                transform: Cell::new(Matrix3x2::identity()),
            })
        }
    }

    pub fn resize(
        &mut self,
        logical_width: i32,
        logical_height: i32,
        dpi: f32,
    ) -> windows::core::Result<()> {
        let lw = logical_width.max(1);
        let lh = logical_height.max(1);
        let safe_dpi = dpi.max(48.0);
        let pw = scale_px(lw, safe_dpi);
        let ph = scale_px(lh, safe_dpi);
        if lw == self.width
            && lh == self.height
            && pw == self.phys_width
            && ph == self.phys_height
            && (safe_dpi - self.dpi).abs() < 0.01
        {
            return Ok(());
        }
        unsafe {
            if pw != self.phys_width || ph != self.phys_height {
                let Some((new_dib, _)) = create_dib(self.hdc, pw, ph) else {
                    return Err(windows::core::Error::from_win32());
                };
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                self.dib = new_dib;
            }
            self.width = lw;
            self.height = lh;
            self.phys_width = pw;
            self.phys_height = ph;
            if (safe_dpi - self.dpi).abs() >= 0.01 {
                self.dpi = safe_dpi;
                self.target.SetDpi(safe_dpi, safe_dpi);
            }
            let rc = windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: pw,
                bottom: ph,
            };
            self.target.BindDC(self.hdc, &rc)?;
        }
        self.invalidate_captured_backdrop();
        Ok(())
    }

    pub fn set_backdrop_region(&self, region: Option<ScreenRegion>) {
        self.backdrop_region.set(region);
    }

    pub fn set_captured_backdrop(&self, cap: Option<Arc<CapturedBackdrop>>) {
        let changed = match (self.captured_backdrop.borrow().as_ref(), cap.as_ref()) {
            (Some(a), Some(b)) => a.rev != b.rev,
            (None, None) => false,
            _ => true,
        };
        *self.captured_backdrop.borrow_mut() = cap;
        if changed {
            self.clear_lens_cache();
        }
    }

    pub fn captured_backdrop(&self) -> Option<Arc<CapturedBackdrop>> {
        self.captured_backdrop.borrow().clone()
    }

    pub fn invalidate_captured_backdrop(&self) {
        self.captured_backdrop.borrow_mut().take();
        self.clear_lens_cache();
    }

    pub fn clear_lens_cache(&self) {
        self.prepared_glass.borrow_mut().take();
        self.lens_cache.borrow_mut().clear();
    }

    /// Maps a child rect in logical surface coordinates to its exact sub-slice of `backdrop_region`.
    pub fn sub_backdrop_region(&self, child: D2D_RECT_F) -> Option<ScreenRegion> {
        self.backdrop_region
            .get()?
            .sub_region(self.width as f32, self.height as f32, child)
    }

    pub(crate) fn cached_gradient_stops(
        &self,
        stops: &[D2D1_GRADIENT_STOP],
    ) -> Option<ID2D1GradientStopCollection> {
        if stops.is_empty() {
            return None;
        }
        let mut h: u64 = 0xcbf29ce484222325 ^ (stops.len() as u64);
        let mut mix = |v: u32| {
            h ^= v as u64;
            h = h.wrapping_mul(0x100000001b3);
        };
        for st in stops {
            mix(st.position.to_bits());
            mix(st.color.r.to_bits());
            mix(st.color.g.to_bits());
            mix(st.color.b.to_bits());
            mix(st.color.a.to_bits());
        }
        if let Some(existing) = self.grad_stops_cache.borrow().get(&h) {
            return Some(existing.clone());
        }
        let col = unsafe {
            self.target
                .CreateGradientStopCollection(stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                .ok()?
        };
        let mut cache = self.grad_stops_cache.borrow_mut();
        if cache.len() >= 96 {
            cache.clear();
        }
        cache.insert(h, col.clone());
        Some(col)
    }

    pub fn set_glass_pointer(&self, pointer: Option<GlassPointer>) {
        self.glass_pointer.set(pointer);
    }

    pub fn set_glass_press(&self, press: Option<GlassPress>) {
        self.glass_press.set(press);
    }

    pub fn set_present_transform(&self, offset_y: i32, alpha: u8) {
        self.present_offset_y.set(offset_y);
        self.present_alpha.set(alpha);
    }

    pub fn present_only(&self, hwnd: HWND, x: i32, y: i32, alpha: u8) -> windows::core::Result<()> {
        unsafe {
            let screen_dc = GetDC(HWND::default());
            let dst_pt = POINT { x, y };
            let size = SIZE {
                cx: self.phys_width,
                cy: self.phys_height,
            };
            let src_pt = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&dst_pt),
                Some(&size),
                self.hdc,
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            ReleaseDC(HWND::default(), screen_dc);
        }
        Ok(())
    }

    pub fn begin(&self) {
        let th = theme::active();
        if !th.liquid_glass {
            self.captured_backdrop.borrow_mut().take();
            self.clear_lens_cache();
            if self.grad_stops_cache.borrow().len() > 16 {
                self.grad_stops_cache.borrow_mut().clear();
            }
        }
        let id = Matrix3x2::identity();
        self.transform.set(id);
        unsafe {
            self.target.BeginDraw();
            self.target.SetTransform(&id);
            self.target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    /// Starts a partial redraw over the retained DIB without clearing the full surface.
    pub fn begin_partial(&self) {
        let id = Matrix3x2::identity();
        self.transform.set(id);
        unsafe {
            self.target.BeginDraw();
            self.target.SetTransform(&id);
        }
    }

    /// Clears only the current axis-aligned clip rectangle to transparent.
    pub fn clear_clipped_transparent(&self) {
        unsafe {
            self.target.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
        }
    }

    pub fn end_and_present(&self, hwnd: HWND, x: i32, y: i32) -> windows::core::Result<()> {
        unsafe {
            self.target.EndDraw(None, None)?;
        }
        let dy = self.present_offset_y.get();
        let alpha = self.present_alpha.get();
        self.present_only(hwnd, x, y + dy, alpha)
    }

    #[cfg(test)]
    pub(crate) fn pixel_bgra(&self, x: i32, y: i32) -> [u8; 4] {
        use windows::Win32::Graphics::Gdi::{GetObjectW, DIBSECTION};
        if x < 0 || y < 0 || x >= self.phys_width || y >= self.phys_height || self.dib.0.is_null() {
            return [0; 4];
        }
        let mut ds = DIBSECTION::default();
        let got = unsafe {
            GetObjectW(
                HGDIOBJ(self.dib.0),
                std::mem::size_of::<DIBSECTION>() as i32,
                Some((&mut ds as *mut DIBSECTION).cast()),
            )
        };
        if got == 0 || ds.dsBm.bmBits.is_null() {
            return [0; 4];
        }
        let stride = ds.dsBm.bmWidthBytes as usize;
        let off = (y as usize) * stride + (x as usize) * 4;
        unsafe {
            let ptr = ds.dsBm.bmBits.cast::<u8>().add(off);
            [*ptr, *ptr.add(1), *ptr.add(2), *ptr.add(3)]
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        // Release render-target-bound COM resources before dropping target.
        self.captured_backdrop.borrow_mut().take();
        self.prepared_glass.borrow_mut().take();
        self.lens_cache.borrow_mut().clear();
        self.grad_stops_cache.borrow_mut().clear();
        unsafe {
            ManuallyDrop::drop(&mut self.brush);
            ManuallyDrop::drop(&mut self.target);
            if !self.hdc.0.is_null() {
                if !self.old_obj.0.is_null() {
                    SelectObject(self.hdc, self.old_obj);
                }
                if !self.dib.0.is_null() {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}

pub fn checked_bgra_len(w: u32, h: u32) -> Option<(u32, usize)> {
    if w == 0 || h == 0 {
        return None;
    }
    let stride = w.checked_mul(4)?;
    let total = (stride as usize).checked_mul(h as usize)?;
    Some((stride, total))
}

unsafe fn create_dib(hdc: HDC, width: i32, height: i32) -> Option<(HBITMAP, HGDIOBJ)> {
    if hdc.0.is_null() || width <= 0 || height <= 0 {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    let dib = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    if dib.0.is_null() {
        return None;
    }
    let old = SelectObject(hdc, HGDIOBJ(dib.0));
    // GDI returns NULL or HGDI_ERROR (-1) on failure.
    if old.0.is_null() || old.0 as isize == -1 {
        let _ = DeleteObject(HGDIOBJ(dib.0));
        return None;
    }
    Some((dib, old))
}

pub fn rect_contains(r: D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x <= r.right && y >= r.top && y <= r.bottom
}

pub fn decode_image_rgba_bounded(
    bytes: &[u8],
    max_dim: u32,
    max_alloc_bytes: u64,
) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(max_dim);
    limits.max_image_height = Some(max_dim);
    limits.max_alloc = Some(max_alloc_bytes);
    reader.limits(limits);
    let img = reader.decode().ok()?;
    if img.width() == 0 || img.height() == 0 || img.width() > max_dim || img.height() > max_dim {
        return None;
    }
    Some(img.to_rgba8())
}

pub fn rgba_to_premul_bgra(rgba: &[u8]) -> Vec<u8> {
    let mut out = vec![0u8; rgba.len()];
    for (src, dst) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = src[3] as u32;
        dst[0] = ((src[2] as u32 * a + 127) / 255) as u8;
        dst[1] = ((src[1] as u32 * a + 127) / 255) as u8;
        dst[2] = ((src[0] as u32 * a + 127) / 255) as u8;
        dst[3] = src[3];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::decode_image_rgba_bounded;

    fn encode_png(w: u32, h: u32) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba([10, 20, 30, 255]));
        let mut out = Vec::new();
        img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .expect("encode png");
        out
    }

    #[test]
    fn decode_image_rgba_bounded_accepts_valid_and_rejects_oversized() {
        let small = encode_png(4, 3);
        let decoded = decode_image_rgba_bounded(&small, 16, 1024 * 1024).expect("valid png");
        assert_eq!(decoded.dimensions(), (4, 3));

        let too_wide = encode_png(32, 4);
        assert!(decode_image_rgba_bounded(&too_wide, 16, 1024 * 1024).is_none());
    }
}
