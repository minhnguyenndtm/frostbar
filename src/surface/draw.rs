use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F,
    D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1StrokeStyle, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_BRUSH_PROPERTIES,
    D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_RANGE};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;

use super::{checked_bgra_len, D2DContext, FontKind, LayeredSurface, TextAlign};

/// Converts sorted or unsorted Unicode scalar `char` indices into merged `(utf16_start, utf16_len)` ranges.
pub fn char_indices_to_utf16_ranges(text: &str, match_indices: &[usize]) -> Vec<(u32, u32)> {
    if text.is_empty() || match_indices.is_empty() {
        return Vec::new();
    }
    let mut offsets: Vec<(u32, u32)> = Vec::new();
    let mut u16_pos = 0u32;
    for ch in text.chars() {
        let len = ch.len_utf16() as u32;
        offsets.push((u16_pos, len));
        u16_pos = u16_pos.saturating_add(len);
    }
    let mut sorted: Vec<usize> = match_indices
        .iter()
        .copied()
        .filter(|&i| i < offsets.len())
        .collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    sorted.sort_unstable();
    sorted.dedup();
    let mut ranges: Vec<(u32, u32)> = Vec::new();
    for idx in sorted {
        let (start, len) = offsets[idx];
        if let Some(last) = ranges.last_mut() {
            if last.0 + last.1 == start {
                last.1 += len;
                continue;
            }
        }
        ranges.push((start, len));
    }
    ranges
}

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
        let half = (width * 0.5).max(0.5);
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F {
                left: rect.left + half,
                top: rect.top + half,
                right: (rect.right - half).max(rect.left + half),
                bottom: (rect.bottom - half).max(rect.top + half),
            },
            radiusX: (radius - half).max(0.0),
            radiusY: (radius - half).max(0.0),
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
        let Some(layout) = ctx.get_or_create_text_layout(text, kind, align, max_w, max_h) else {
            return;
        };
        unsafe {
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
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_text_highlighted(
        &self,
        ctx: &D2DContext,
        text: &str,
        match_indices: &[usize],
        rect: D2D_RECT_F,
        kind: FontKind,
        color: D2D1_COLOR_F,
        highlight_color: D2D1_COLOR_F,
        align: TextAlign,
    ) {
        if text.is_empty() {
            return;
        }
        let ranges = char_indices_to_utf16_ranges(text, match_indices);
        if ranges.is_empty() {
            self.draw_text(ctx, text, rect, kind, color, align);
            return;
        }
        let max_w = (rect.right - rect.left).max(1.0);
        let max_h = (rect.bottom - rect.top).max(1.0);
        let Some(layout) = ctx.create_text_layout_uncached(text, kind, align, max_w, max_h) else {
            return;
        };
        unsafe {
            let hl_brush = self
                .target
                .CreateSolidColorBrush(&highlight_color, None)
                .ok();
            let effect = hl_brush
                .as_ref()
                .and_then(|b| b.cast::<windows::core::IUnknown>().ok());
            for (start, len) in ranges {
                let range = DWRITE_TEXT_RANGE {
                    startPosition: start,
                    length: len,
                };
                let _ = layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                if let Some(ref eff) = effect {
                    let _ = layout.SetDrawingEffect(eff, range);
                }
            }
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

    pub fn draw_bitmap_rounded(&self, bmp: &ID2D1Bitmap, rect: D2D_RECT_F, radius: f32) {
        let dst_w = rect.right - rect.left;
        let dst_h = rect.bottom - rect.top;
        if dst_w <= 0.0 || dst_h <= 0.0 {
            return;
        }
        let sz = unsafe { bmp.GetSize() };
        if sz.width <= 0.0 || sz.height <= 0.0 {
            self.draw_bitmap(bmp, rect);
            return;
        }
        let bmp_props = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let brush_props = D2D1_BRUSH_PROPERTIES {
            opacity: 1.0,
            transform: Matrix3x2 {
                M11: dst_w / sz.width,
                M12: 0.0,
                M21: 0.0,
                M22: dst_h / sz.height,
                M31: rect.left,
                M32: rect.top,
            },
        };
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        let brush = unsafe {
            self.target
                .CreateBitmapBrush(bmp, Some(&bmp_props), Some(&brush_props))
        };
        if let Ok(brush) = brush {
            unsafe {
                self.target.FillRoundedRectangle(&rr, &brush);
            }
        } else {
            self.draw_bitmap(bmp, rect);
        }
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

#[cfg(test)]
mod tests {
    use super::char_indices_to_utf16_ranges;

    #[test]
    fn maps_char_indices_to_merged_utf16_ranges() {
        assert_eq!(
            char_indices_to_utf16_ranges("notepad", &[0, 1, 4, 99]),
            vec![(0, 2), (4, 1)]
        );
        // Vietnamese accented chars stay 1 UTF-16 unit each.
        assert_eq!(
            char_indices_to_utf16_ranges("Cài đặt", &[0, 1, 4]),
            vec![(0, 2), (4, 1)]
        );
        // Emoji occupies 2 UTF-16 code units (surrogate pair).
        assert_eq!(
            char_indices_to_utf16_ranges("a🚀b", &[0, 1, 2]),
            vec![(0, 4)]
        );
        assert_eq!(char_indices_to_utf16_ranges("a🚀b", &[2]), vec![(3, 1)]);
    }
}
