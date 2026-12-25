use std::mem::ManuallyDrop;

use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1DCRenderTarget, ID2D1SolidColorBrush, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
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

mod draw;
mod effects;
pub mod font;
pub mod tooltip;
pub use font::*;
pub use tooltip::*;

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
}

impl LayeredSurface {
    pub fn new(
        ctx: &D2DContext,
        logical_width: i32,
        logical_height: i32,
        dpi: f32,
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

            let rt_props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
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
        Ok(())
    }

    pub fn begin(&self) {
        unsafe {
            self.target.BeginDraw();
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
                SourceConstantAlpha: 255,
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
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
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
