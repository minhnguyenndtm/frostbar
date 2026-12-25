use std::mem::ManuallyDrop;

use windows::core::Interface;
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1DCRenderTarget, ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteInlineObject, IDWriteTextLayout, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

use crate::core::theme;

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

    pub fn set_color(&self, color: D2D1_COLOR_F) {
        unsafe {
            self.brush.SetColor(&color);
        }
    }

    pub fn fill_rounded_rect(&self, rect: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F) {
        self.set_color(color);
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target.FillRoundedRectangle(&rr, &*self.brush);
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        color: D2D1_COLOR_F,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) {
        self.set_color(color);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left + 0.5,
                top: rect.top + 0.5,
                right: rect.right - 0.5,
                bottom: rect.bottom - 0.5,
            },
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            self.target
                .DrawRoundedRectangle(&rr, &*self.brush, width, style);
        }
    }

    pub fn stroke_rounded_rect_gradient(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        colors: &[D2D1_COLOR_F],
        angle_deg: f32,
        stroke_width: f32,
    ) {
        if colors.is_empty() {
            return;
        }
        if colors.len() == 1 {
            self.stroke_rounded_rect(rect, radius, colors[0], stroke_width, None);
            return;
        }
        let half = (stroke_width * 0.5).max(0.5);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left + half,
                top: rect.top + half,
                right: (rect.right - half).max(rect.left + half),
                bottom: (rect.bottom - half).max(rect.top + half),
            },
            radiusX: radius,
            radiusY: radius,
        };
        let denom = (colors.len() - 1) as f32;
        let stops: Vec<D2D1_GRADIENT_STOP> = colors
            .iter()
            .enumerate()
            .map(|(i, &color)| D2D1_GRADIENT_STOP {
                position: (i as f32) / denom,
                color,
            })
            .collect();
        let cx = (rect.left + rect.right) * 0.5;
        let cy = (rect.top + rect.bottom) * 0.5;
        let hw = (rect.right - rect.left) * 0.5;
        let hh = (rect.bottom - rect.top) * 0.5;
        let rad = angle_deg.to_radians();
        let dx = rad.cos();
        let dy = rad.sin();
        let extent = (hw * dx.abs() + hh * dy.abs()).max(1.0);
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: D2D_POINT_2F {
                x: cx - dx * extent,
                y: cy - dy * extent,
            },
            endPoint: D2D_POINT_2F {
                x: cx + dx * extent,
                y: cy + dy * extent,
            },
        };
        unsafe {
            if let Ok(col) = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                if let Ok(grad) = self.target.CreateLinearGradientBrush(&props, None, &col) {
                    self.target
                        .DrawRoundedRectangle(&rr, &grad, stroke_width, None);
                }
            }
        }
    }

    pub fn fill_gradient_rounded_rect(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        color_a: D2D1_COLOR_F,
        color_b: D2D1_COLOR_F,
        vertical: bool,
    ) {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: color_a,
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: color_b,
            },
        ];
        unsafe {
            let Ok(collection) = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) else {
                self.fill_rounded_rect(rect, radius, color_a);
                return;
            };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                startPoint: D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                endPoint: if vertical {
                    D2D_POINT_2F {
                        x: rect.left,
                        y: rect.bottom,
                    }
                } else {
                    D2D_POINT_2F {
                        x: rect.right,
                        y: rect.bottom,
                    }
                },
            };
            let Ok(grad) = self
                .target
                .CreateLinearGradientBrush(&props, None, &collection)
            else {
                self.fill_rounded_rect(rect, radius, color_a);
                return;
            };
            let rr = D2D1_ROUNDED_RECT {
                rect,
                radiusX: radius,
                radiusY: radius,
            };
            self.target.FillRoundedRectangle(&rr, &grad);
        }
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        self.set_color(color);
        let el = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.target.FillEllipse(&el, &*self.brush);
        }
    }

    pub fn stroke_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F, width: f32) {
        self.set_color(color);
        let el = windows::Win32::Graphics::Direct2D::D2D1_ELLIPSE {
            point: D2D_POINT_2F { x: cx, y: cy },
            radiusX: r,
            radiusY: r,
        };
        unsafe {
            self.target.DrawEllipse(&el, &*self.brush, width, None);
        }
    }

    pub fn fill_rect(&self, rect: D2D_RECT_F, color: D2D1_COLOR_F) {
        self.set_color(color);
        unsafe {
            self.target.FillRectangle(&rect, &*self.brush);
        }
    }

    pub fn draw_line(
        &self,
        p1: (f32, f32),
        p2: (f32, f32),
        color: D2D1_COLOR_F,
        width: f32,
        style: Option<&ID2D1StrokeStyle>,
    ) {
        self.set_color(color);
        unsafe {
            self.target.DrawLine(
                D2D_POINT_2F { x: p1.0, y: p1.1 },
                D2D_POINT_2F { x: p2.0, y: p2.1 },
                &*self.brush,
                width,
                style,
            );
        }
    }

    pub fn draw_text(
        &self,
        ctx: &D2DContext,
        text: &str,
        rect: D2D_RECT_F,
        kind: FontKind,
        color: D2D1_COLOR_F,
        align: TextAlign,
    ) {
        if text.is_empty() {
            return;
        }
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let fmt = ctx.format(kind);
            let Ok(layout): windows::core::Result<IDWriteTextLayout> =
                ctx.dwrite.CreateTextLayout(&wide, fmt, max_w, max_h)
            else {
                return;
            };
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let _ = layout.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let _ = layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let sign: Option<IDWriteInlineObject> = ctx.dwrite.CreateEllipsisTrimmingSign(fmt).ok();
            let _ = layout.SetTrimming(&trim, sign.as_ref());
            self.set_color(color);
            self.target.DrawTextLayout(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.top,
                },
                &layout,
                &*self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
            );
        }
        let _ = (DWRITE_WORD_WRAPPING_WRAP, DWRITE_PARAGRAPH_ALIGNMENT_NEAR);
    }

    pub fn create_bitmap_bgra(&self, w: u32, h: u32, bgra: &[u8]) -> Option<ID2D1Bitmap> {
        let (stride, total) = checked_bgra_len(w, h)?;
        if bgra.len() < total {
            return None;
        }
        let safe_dpi = self.dpi.max(48.0);
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: safe_dpi,
            dpiY: safe_dpi,
        };
        let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_U {
            width: w,
            height: h,
        };
        unsafe {
            self.target
                .CreateBitmap(size, Some(bgra.as_ptr() as *const _), stride, &props)
                .ok()
        }
    }

    pub fn draw_bitmap(&self, bmp: &ID2D1Bitmap, rect: D2D_RECT_F) {
        unsafe {
            self.target.DrawBitmap(
                bmp,
                Some(&rect),
                1.0,
                windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    pub fn push_clip(&self, rect: D2D_RECT_F) {
        unsafe {
            self.target.PushAxisAlignedClip(
                &rect,
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.target.PopAxisAlignedClip();
        }
    }

    pub fn draw_sparkline(
        &self,
        ctx: &D2DContext,
        rect: D2D_RECT_F,
        values: &[u8],
        stroke_color: D2D1_COLOR_F,
        fill_top: D2D1_COLOR_F,
        fill_bottom: D2D1_COLOR_F,
    ) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 4.0 || h <= 4.0 {
            return;
        }
        // Subtle dashed grid lines at 25%, 50%, 75%
        for frac in [0.25f32, 0.50, 0.75] {
            let y = rect.top + h * frac;
            self.draw_line(
                (rect.left, y),
                (rect.right, y),
                theme::rgba(148, 163, 184, 0.14),
                1.0,
                Some(&ctx.dashed_stroke),
            );
        }

        let fallback = [0u8, values.first().copied().unwrap_or(0)];
        let data = if values.len() >= 2 { values } else { &fallback };
        let denom = (data.len() - 1).max(1) as f32;
        let pt = |i: usize, v: u8| {
            let x = rect.left + (i as f32 / denom) * w;
            let clamped = (v as f32).clamp(0.0, 100.0) / 100.0;
            let y = rect.bottom - clamped * (h - 6.0) - 3.0;
            D2D_POINT_2F { x, y }
        };

        unsafe {
            let Ok(line_geo): windows::core::Result<ID2D1PathGeometry> =
                ctx.d2d.CreatePathGeometry()
            else {
                return;
            };
            let Ok(area_geo): windows::core::Result<ID2D1PathGeometry> =
                ctx.d2d.CreatePathGeometry()
            else {
                return;
            };
            let (Ok(line_sink), Ok(area_sink)) = (line_geo.Open(), area_geo.Open()) else {
                return;
            };
            let first = pt(0, data[0]);
            line_sink.BeginFigure(
                first,
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_HOLLOW,
            );
            area_sink.BeginFigure(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.bottom,
                },
                windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_BEGIN_FILLED,
            );
            area_sink.AddLine(first);
            for (i, &v) in data.iter().enumerate().skip(1) {
                let p = pt(i, v);
                line_sink.AddLine(p);
                area_sink.AddLine(p);
            }
            area_sink.AddLine(D2D_POINT_2F {
                x: rect.right,
                y: rect.bottom,
            });
            line_sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_OPEN);
            area_sink.EndFigure(windows::Win32::Graphics::Direct2D::Common::D2D1_FIGURE_END_CLOSED);
            let _ = line_sink.Close();
            let _ = area_sink.Close();

            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: fill_top,
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: fill_bottom,
                },
            ];
            if let Ok(col) = self.target.CreateGradientStopCollection(
                &stops,
                D2D1_GAMMA_2_2,
                D2D1_EXTEND_MODE_CLAMP,
            ) {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F {
                        x: rect.left,
                        y: rect.top,
                    },
                    endPoint: D2D_POINT_2F {
                        x: rect.left,
                        y: rect.bottom,
                    },
                };
                if let Ok(grad) = self.target.CreateLinearGradientBrush(&props, None, &col) {
                    self.target.FillGeometry(&area_geo, &grad, None);
                }
            }
            self.set_color(stroke_color);
            self.target
                .DrawGeometry(&line_geo, &*self.brush, 2.0, &ctx.round_stroke);
            let _ = line_geo.cast::<windows::core::IUnknown>();
        }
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
