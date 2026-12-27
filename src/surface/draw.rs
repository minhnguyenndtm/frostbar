use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    IDWriteTextLayout, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
    DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use super::{checked_bgra_len, D2DContext, FontKind, LayeredSurface, TextAlign};

impl LayeredSurface {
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

    pub fn fill_circle(&self, cx: f32, cy: f32, r: f32, color: D2D1_COLOR_F) {
        self.set_color(color);
        let el = D2D1_ELLIPSE {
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
        let el = D2D1_ELLIPSE {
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
        let mut stack = [0u16; 128];
        let heap: Vec<u16>;
        let wide: &[u16] = if text.len() <= stack.len() {
            let mut n = 0;
            for u in text.encode_utf16() {
                stack[n] = u;
                n += 1;
            }
            &stack[..n]
        } else {
            heap = text.encode_utf16().collect();
            &heap
        };
        unsafe {
            let fmt = ctx.format(kind);
            let Ok(layout): windows::core::Result<IDWriteTextLayout> =
                ctx.dwrite.CreateTextLayout(wide, fmt, max_w, max_h)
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
            let _ = layout.SetTrimming(&trim, ctx.trimming_sign(kind));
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
        let size = D2D_SIZE_U {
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
        self.draw_bitmap_opacity(bmp, rect, 1.0);
    }

    pub fn draw_bitmap_opacity(&self, bmp: &ID2D1Bitmap, rect: D2D_RECT_F, opacity: f32) {
        unsafe {
            self.target.DrawBitmap(
                bmp,
                Some(&rect),
                opacity.clamp(0.0, 1.0),
                D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                None,
            );
        }
    }

    pub fn push_clip(&self, rect: D2D_RECT_F) {
        unsafe {
            self.target
                .PushAxisAlignedClip(&rect, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.target.PopAxisAlignedClip();
        }
    }

    pub fn get_transform(&self) -> Matrix3x2 {
        self.transform.get()
    }

    pub fn set_transform(&self, m: Matrix3x2) {
        self.transform.set(m);
        unsafe {
            self.target.SetTransform(&m);
        }
    }
}
