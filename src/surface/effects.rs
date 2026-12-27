use windows::core::Interface;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1Bitmap, ID2D1PathGeometry, D2D1_BITMAP_BRUSH_PROPERTIES,
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BRUSH_PROPERTIES, D2D1_EXTEND_MODE_CLAMP,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES,
    D2D1_ROUNDED_RECT,
};

use super::{system_high_contrast, system_reduce_transparency, D2DContext, LayeredSurface};
use crate::core::theme;

pub const TAHOE_VALUE_W: f32 = 42.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassKind {
    Bar,
    Popup,
    PopupText,
    Osd,
    Tooltip,
}

/// Apple Liquid Glass button/control tiers (`.glass`, `.glassProminent`, `.interactive()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassControlStyle {
    Regular,
    Hover,
    Prominent,
    Danger,
    DangerProminent,
    Warn,
    Accent,
    Container,
}

/// Smoothed pointer position (surface logical DIPs) driving glass specular spotlight & rim angle.
#[derive(Clone, Copy, Debug)]
pub struct GlassPointer {
    pub x: f32,
    pub y: f32,
    pub intensity: f32,
}

fn pointer_proximity(rect: D2D_RECT_F, pt: GlassPointer, falloff_px: f32) -> f32 {
    if pt.intensity <= 0.005 || falloff_px <= 0.0 {
        return 0.0;
    }
    let dx = if pt.x < rect.left {
        rect.left - pt.x
    } else if pt.x > rect.right {
        pt.x - rect.right
    } else {
        0.0
    };
    let dy = if pt.y < rect.top {
        rect.top - pt.y
    } else if pt.y > rect.bottom {
        pt.y - rect.bottom
    } else {
        0.0
    };
    let dist = (dx * dx + dy * dy).sqrt();
    let near = (1.0 - dist / falloff_px).clamp(0.0, 1.0);
    // Smoothstep distance falloff for silky transitions between islands.
    let smooth = near * near * (3.0 - 2.0 * near);
    smooth * pt.intensity.clamp(0.0, 1.0)
}

fn blend_angle_deg(base: f32, target: f32, t: f32) -> f32 {
    let mut diff = (target - base) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    } else if diff < -180.0 {
        diff += 360.0;
    }
    base + diff * t.clamp(0.0, 1.0)
}

fn rect_matches_press(rect: D2D_RECT_F, press: D2D_RECT_F) -> bool {
    let rcx = (rect.left + rect.right) * 0.5;
    let rcy = (rect.top + rect.bottom) * 0.5;
    let pcx = (press.left + press.right) * 0.5;
    let pcy = (press.top + press.bottom) * 0.5;
    let rw = (rect.right - rect.left).max(1.0);
    let rh = (rect.bottom - rect.top).max(1.0);
    let pw = (press.right - press.left).max(1.0);
    let ph = (press.bottom - press.top).max(1.0);
    (rcx - pcx).abs() <= (rw * 0.35).max(8.0)
        && (rcy - pcy).abs() <= (rh * 0.35).max(6.0)
        && (rw - pw).abs() <= rw.max(pw) * 0.45 + 16.0
        && (rh - ph).abs() <= rh.max(ph) * 0.45 + 8.0
}

fn inflate_rect(rect: D2D_RECT_F, delta: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left - delta,
        top: rect.top - delta,
        right: rect.right + delta,
        bottom: rect.bottom + delta,
    }
}

/// Normalized position of a drawn surface rect within its monitor (0.0..=1.0).
#[derive(Clone, Copy, Debug)]
pub struct ScreenRegion {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub mon_aspect: f32,
}

impl ScreenRegion {
    #[allow(clippy::too_many_arguments)]
    pub fn from_phys_rect(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        mon_left: i32,
        mon_top: i32,
        mon_right: i32,
        mon_bottom: i32,
    ) -> Option<Self> {
        let mw = (mon_right - mon_left) as f32;
        let mh = (mon_bottom - mon_top) as f32;
        if mw <= 1.0 || mh <= 1.0 || right <= left || bottom <= top {
            return None;
        }
        Some(Self {
            u0: ((left - mon_left) as f32 / mw).clamp(0.0, 1.0),
            v0: ((top - mon_top) as f32 / mh).clamp(0.0, 1.0),
            u1: ((right - mon_left) as f32 / mw).clamp(0.0, 1.0),
            v1: ((bottom - mon_top) as f32 / mh).clamp(0.0, 1.0),
            mon_aspect: mw / mh,
        })
    }

    /// Computes the exact monitor UV sub-region for a child rect inside a parent surface.
    pub fn sub_region(&self, parent_w: f32, parent_h: f32, child: D2D_RECT_F) -> Option<Self> {
        if parent_w <= 1.0
            || parent_h <= 1.0
            || child.right <= child.left
            || child.bottom <= child.top
        {
            return None;
        }
        let f_l = (child.left / parent_w).clamp(0.0, 1.0);
        let f_r = (child.right / parent_w).clamp(0.0, 1.0);
        let f_t = (child.top / parent_h).clamp(0.0, 1.0);
        let f_b = (child.bottom / parent_h).clamp(0.0, 1.0);
        if f_r <= f_l || f_b <= f_t {
            return None;
        }
        let du = self.u1 - self.u0;
        let dv = self.v1 - self.v0;
        Some(Self {
            u0: self.u0 + du * f_l,
            v0: self.v0 + dv * f_t,
            u1: self.u0 + du * f_r,
            v1: self.v0 + dv * f_b,
            mon_aspect: self.mon_aspect,
        })
    }
}

/// Computes adaptive `(tint_top_alpha, tint_bot_alpha, sheen_scale)` from wallpaper luminance
/// so glass stays airy on dark wallpapers while preserving HIG legibility on bright wallpapers.
pub fn adaptive_glass_scrim(kind: GlassKind, luma: f32) -> (f32, f32, f32) {
    let t = ((luma.clamp(0.0, 1.0) - 0.18) / 0.62).clamp(0.0, 1.0);
    match kind {
        GlassKind::Bar => (0.38 + 0.24 * t, 0.52 + 0.22 * t, 1.0 - 0.32 * t),
        GlassKind::Popup | GlassKind::PopupText => {
            (0.52 + 0.22 * t, 0.68 + 0.18 * t, 1.0 - 0.35 * t)
        }
        GlassKind::Osd => (0.46 + 0.22 * t, 0.62 + 0.20 * t, 1.0 - 0.32 * t),
        GlassKind::Tooltip => (0.64 + 0.18 * t, 0.78 + 0.14 * t, 1.0 - 0.35 * t),
    }
}

/// Compute the 2D affine matrix mapping a blurred wallpaper bitmap (96-DPI pixel coords)
/// onto `dst_rect` with Windows Fill aspect-crop plus subtle glass lensing magnification.
pub fn compute_backdrop_transform(
    bmp_w: f32,
    bmp_h: f32,
    region: ScreenRegion,
    dst_rect: D2D_RECT_F,
    refract_zoom: f32,
) -> Option<Matrix3x2> {
    let dst_w = dst_rect.right - dst_rect.left;
    let dst_h = dst_rect.bottom - dst_rect.top;
    if bmp_w <= 0.0 || bmp_h <= 0.0 || dst_w <= 0.0 || dst_h <= 0.0 || region.mon_aspect <= 0.0 {
        return None;
    }
    let img_aspect = bmp_w / bmp_h;
    let (vis_u, off_u, vis_v, off_v) = if img_aspect > region.mon_aspect {
        let vu = region.mon_aspect / img_aspect;
        (vu, (1.0 - vu) * 0.5, 1.0, 0.0)
    } else {
        let vv = img_aspect / region.mon_aspect;
        (1.0, 0.0, vv, (1.0 - vv) * 0.5)
    };
    let mut sx0 = (off_u + region.u0 * vis_u) * bmp_w;
    let mut sx1 = (off_u + region.u1 * vis_u) * bmp_w;
    let mut sy0 = (off_v + region.v0 * vis_v) * bmp_h;
    let mut sy1 = (off_v + region.v1 * vis_v) * bmp_h;

    let zoom = refract_zoom.clamp(1.0, 1.25);
    if zoom > 1.0 {
        let cx = (sx0 + sx1) * 0.5;
        let cy = (sy0 + sy1) * 0.5;
        let hw = (sx1 - sx0) * 0.5 / zoom;
        let hh = (sy1 - sy0) * 0.5 / zoom;
        sx0 = (cx - hw).clamp(0.0, bmp_w);
        sx1 = (cx + hw).clamp(0.0, bmp_w);
        sy0 = (cy - hh).clamp(0.0, bmp_h);
        sy1 = (cy + hh).clamp(0.0, bmp_h);
    }

    let sw = (sx1 - sx0).max(0.5);
    let sh = (sy1 - sy0).max(0.5);
    let m11 = dst_w / sw;
    let m22 = dst_h / sh;
    Some(Matrix3x2 {
        M11: m11,
        M12: 0.0,
        M21: 0.0,
        M22: m22,
        M31: dst_rect.left - sx0 * m11,
        M32: dst_rect.top - sy0 * m22,
    })
}

impl LayeredSurface {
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
        if let Some(col) = self.cached_gradient_stops(&stops) {
            unsafe {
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
        let Some(collection) = self.cached_gradient_stops(&stops) else {
            self.fill_rounded_rect(rect, radius, color_a);
            return;
        };
        unsafe {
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

    fn fill_vertical_stops_rounded_rect(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        stops: &[D2D1_GRADIENT_STOP],
    ) {
        let Some(collection) = self.cached_gradient_stops(stops) else {
            return;
        };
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
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            if let Ok(grad) = self
                .target
                .CreateLinearGradientBrush(&props, None, &collection)
            {
                self.target.FillRoundedRectangle(&rr, &grad);
            }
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
            line_sink.BeginFigure(first, D2D1_FIGURE_BEGIN_HOLLOW);
            area_sink.BeginFigure(
                D2D_POINT_2F {
                    x: rect.left,
                    y: rect.bottom,
                },
                D2D1_FIGURE_BEGIN_FILLED,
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
            line_sink.EndFigure(D2D1_FIGURE_END_OPEN);
            area_sink.EndFigure(D2D1_FIGURE_END_CLOSED);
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
            if let Some(col) = self.cached_gradient_stops(&stops) {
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

    fn fill_rounded_backdrop(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        bmp: &ID2D1Bitmap,
        region: ScreenRegion,
        opacity: f32,
    ) -> bool {
        let sz = unsafe { bmp.GetPixelSize() };
        let Some(xf) =
            compute_backdrop_transform(sz.width as f32, sz.height as f32, region, rect, 1.04)
        else {
            return false;
        };
        let bmp_props = D2D1_BITMAP_BRUSH_PROPERTIES {
            extendModeX: D2D1_EXTEND_MODE_CLAMP,
            extendModeY: D2D1_EXTEND_MODE_CLAMP,
            interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
        };
        let brush_props = D2D1_BRUSH_PROPERTIES {
            opacity: opacity.clamp(0.0, 1.0),
            transform: xf,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        unsafe {
            let Ok(brush) =
                self.target
                    .CreateBitmapBrush(bmp, Some(&bmp_props), Some(&brush_props))
            else {
                return false;
            };
            self.target.FillRoundedRectangle(&rr, &brush);
            true
        }
    }

    /// Render a Hybrid Tahoe + Cursor Specular Liquid Glass surface (blurred wallpaper
    /// refraction + clear Tahoe smoked tint + top sheen + pointer-tracking radial spotlight
    /// + dynamic refractive rim + inner bevel).
    pub fn draw_glass_panel(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        kind: GlassKind,
        region_override: Option<ScreenRegion>,
    ) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        let th = theme::active();
        if system_high_contrast() {
            self.fill_rounded_rect(rect, radius, theme::rgba(10, 14, 24, 0.98));
            self.stroke_rounded_rect(rect, radius, th.text_bright, 1.5, None);
            return;
        }
        if system_reduce_transparency() {
            let base = match kind {
                GlassKind::Bar => th.bar_bg,
                GlassKind::Popup | GlassKind::PopupText | GlassKind::Osd => th.popup_bg,
                GlassKind::Tooltip => th.tooltip_bg,
            };
            let solid = D2D1_COLOR_F { a: 0.96, ..base };
            self.fill_rounded_rect(rect, radius, solid);
            self.stroke_rounded_rect(rect, radius, th.popup_border, 1.15, None);
            return;
        }

        let region = region_override.or_else(|| self.backdrop_region.get());
        let backdrop_info = match (self.sync_glass_bitmap(), region) {
            (Some((bmp, top_luma, avg_luma)), Some(reg)) => {
                // Opaque blurred wallpaper on Popups/Tooltips eliminates sharp window-text ghosting underneath.
                let op = match kind {
                    GlassKind::Bar | GlassKind::Osd => 0.96,
                    GlassKind::Popup | GlassKind::PopupText | GlassKind::Tooltip => 1.0,
                };
                if self.fill_rounded_backdrop(rect, radius, &bmp, reg, op) {
                    let luma = match kind {
                        GlassKind::Bar => top_luma,
                        _ => avg_luma,
                    };
                    Some(luma)
                } else {
                    None
                }
            }
            _ => None,
        };

        // `.regular` Liquid Glass material with adaptive contrast scrim driven by wallpaper luminance.
        let (tint_top, tint_bot, sheen_scale) = match backdrop_info {
            Some(luma) => {
                let (a_top, a_bot, s_scale) = adaptive_glass_scrim(kind, luma);
                let (r0, g0, b0) = match kind {
                    GlassKind::Bar => (20, 30, 52),
                    GlassKind::Popup | GlassKind::PopupText => (16, 24, 44),
                    GlassKind::Osd => (18, 28, 48),
                    GlassKind::Tooltip => (16, 24, 42),
                };
                (
                    theme::rgba(r0, g0, b0, a_top),
                    theme::rgba(8, 12, 22, a_bot),
                    s_scale,
                )
            }
            None => match kind {
                GlassKind::Bar => (
                    theme::rgba(20, 30, 52, 0.76),
                    theme::rgba(9, 13, 24, 0.88),
                    0.92,
                ),
                GlassKind::Popup | GlassKind::PopupText => (
                    theme::rgba(16, 24, 44, 0.92),
                    theme::rgba(8, 12, 22, 0.96),
                    0.90,
                ),
                GlassKind::Osd => (
                    theme::rgba(18, 28, 48, 0.86),
                    theme::rgba(8, 12, 22, 0.94),
                    0.92,
                ),
                GlassKind::Tooltip => (
                    theme::rgba(16, 22, 38, 0.93),
                    theme::rgba(8, 12, 22, 0.97),
                    0.90,
                ),
            },
        };
        self.fill_gradient_rounded_rect(rect, radius, tint_top, tint_bot, true);

        // Curved upper specular reflection + subtle bottom caustic bounce using exact outer radius
        // so circular/capsule corners never overhang.
        let sheen_stop = match kind {
            GlassKind::Popup | GlassKind::PopupText => (38.0 / h).clamp(0.06, 0.22),
            GlassKind::Tooltip => 0.36,
            GlassKind::Bar | GlassKind::Osd => 0.42,
        };
        let sheen_alpha = match kind {
            GlassKind::Popup | GlassKind::PopupText => 0.10,
            GlassKind::Tooltip => 0.11,
            GlassKind::Bar | GlassKind::Osd => 0.14,
        } * sheen_scale;
        if w > 4.0 && h > 4.0 {
            if matches!(kind, GlassKind::Bar | GlassKind::Osd) && w > 8.0 && h > 12.0 {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: theme::rgba(255, 255, 255, sheen_alpha),
                    },
                    D2D1_GRADIENT_STOP {
                        position: sheen_stop,
                        color: theme::rgba(255, 255, 255, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.72,
                        color: theme::rgba(170, 225, 255, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: theme::rgba(170, 225, 255, 0.075),
                    },
                ];
                self.fill_vertical_stops_rounded_rect(rect, radius, &stops);
            } else {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: theme::rgba(255, 255, 255, sheen_alpha),
                    },
                    D2D1_GRADIENT_STOP {
                        position: sheen_stop,
                        color: theme::rgba(255, 255, 255, 0.0),
                    },
                ];
                self.fill_vertical_stops_rounded_rect(rect, radius, &stops);
            }
        }

        // Pointer-tracking liquid specular spotlight (smoothed by SmoothPointer).
        let mut rim_angle = 135.0f32;
        let mut rim_boost = 0.0f32;
        if let Some(pt) = self.glass_pointer.get() {
            let falloff = match kind {
                GlassKind::Popup | GlassKind::PopupText => 220.0,
                _ => 110.0,
            };
            let eff = pointer_proximity(rect, pt, falloff);
            if eff > 0.008 {
                let spot_r = match kind {
                    GlassKind::Popup | GlassKind::PopupText => 170.0,
                    _ => 115.0,
                };
                self.fill_radial_specular(rect, radius, pt.x, pt.y, spot_r, eff);
                let cx = (rect.left + rect.right) * 0.5;
                let cy = (rect.top + rect.bottom) * 0.5;
                let ptr_angle = (pt.y - cy).atan2(pt.x - cx).to_degrees() + 180.0;
                rim_angle = blend_angle_deg(135.0, ptr_angle, eff * 0.72);
                rim_boost = eff * 0.14;
            }
        }

        // Outer asymmetric specular refraction rim (tilts smoothly toward cursor).
        let rim = [
            theme::rgba(255, 255, 255, (0.58 + rim_boost).min(0.76)),
            theme::rgba(180, 226, 255, 0.18 + rim_boost * 0.4),
            theme::rgba(255, 255, 255, 0.08),
            theme::rgba(210, 235, 255, 0.34 + rim_boost * 0.35),
        ];
        self.stroke_rounded_rect_gradient(rect, radius, &rim, rim_angle, 1.15);

        // Inner top bevel highlight.
        if w > 6.0 && h > 6.0 {
            let inner = D2D_RECT_F {
                left: rect.left + 1.0,
                top: rect.top + 1.0,
                right: rect.right - 1.0,
                bottom: rect.bottom - 1.0,
            };
            let inner_rim = [
                theme::rgba(255, 255, 255, 0.16),
                theme::rgba(255, 255, 255, 0.0),
            ];
            self.stroke_rounded_rect_gradient(
                inner,
                (radius - 1.0).max(1.0),
                &inner_rim,
                90.0,
                1.0,
            );
        }
    }

    fn fill_radial_specular(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        cx: f32,
        cy: f32,
        spot_radius: f32,
        intensity: f32,
    ) {
        let stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: theme::rgba(255, 255, 255, 0.22 * intensity),
            },
            D2D1_GRADIENT_STOP {
                position: 0.45,
                color: theme::rgba(180, 228, 255, 0.07 * intensity),
            },
            D2D1_GRADIENT_STOP {
                position: 1.0,
                color: theme::rgba(180, 228, 255, 0.0),
            },
        ];
        let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
            center: D2D_POINT_2F { x: cx, y: cy },
            gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
            radiusX: spot_radius,
            radiusY: spot_radius,
        };
        let rr = D2D1_ROUNDED_RECT {
            rect,
            radiusX: radius,
            radiusY: radius,
        };
        if let Some(col) = self.cached_gradient_stops(&stops) {
            unsafe {
                if let Ok(brush) = self.target.CreateRadialGradientBrush(&props, None, &col) {
                    self.target.FillRoundedRectangle(&rr, &brush);
                }
            }
        }
    }

    /// Render the sliding liquid droplet capsule used for the active workspace indicator.
    pub fn draw_liquid_droplet(&self, rect: D2D_RECT_F) {
        let press_glow = if let Some(p) = self.glass_press.get() {
            if rect_matches_press(rect, p.rect) {
                Some((p.inflate_px, p.glow))
            } else {
                None
            }
        } else {
            None
        };
        let rect = match press_glow {
            Some((inf, _)) => inflate_rect(rect, inf),
            None => rect,
        };
        let glow = press_glow.map(|(_, g)| g).unwrap_or(0.0);
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 2.0 || h <= 2.0 {
            return;
        }
        let th = theme::active();
        let r = (h * 0.5).min(w * 0.5);
        if system_high_contrast() {
            let bg = if th.is_light {
                theme::rgba(250, 250, 252, 0.98)
            } else {
                theme::rgba(24, 52, 88, 0.98)
            };
            self.fill_rounded_rect(rect, r, bg);
            self.stroke_rounded_rect(rect, r, th.accent_cyan, 1.5, None);
            return;
        }
        let reduce_tp = system_reduce_transparency();
        self.fill_gradient_rounded_rect(rect, r, th.ws_focused_a, th.ws_focused_b, false);
        // Tight upper glass highlight conforming strictly to droplet radius.
        if !reduce_tp && h > 6.0 && w > 6.0 {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: theme::rgba(255, 255, 255, (0.20 + glow * 0.55).min(0.48)),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.38,
                    color: theme::rgba(255, 255, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.78,
                    color: theme::rgba(180, 232, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: theme::rgba(180, 232, 255, 0.07),
                },
            ];
            self.fill_vertical_stops_rounded_rect(rect, r, &stops);
        }
        if !reduce_tp && glow > 0.01 {
            self.fill_rounded_rect(rect, r, theme::rgba(255, 255, 255, glow * 0.45));
        }
        let rim = if th.is_apple_glass() && th.is_light {
            [
                theme::rgba(255, 255, 255, (0.76 + glow * 0.4).min(0.95)),
                theme::rgba(0, 102, 214, (0.28 + glow * 0.35).min(0.55)),
                theme::rgba(0, 80, 180, (0.40 + glow * 0.35).min(0.65)),
            ]
        } else {
            [
                theme::rgba(255, 255, 255, (0.68 + glow * 0.8).min(0.92)),
                theme::rgba(175, 232, 255, (0.28 + glow * 0.5).min(0.60)),
                theme::rgba(220, 238, 255, (0.44 + glow * 0.6).min(0.75)),
            ]
        };
        self.stroke_rounded_rect_gradient(rect, r, &rim, 135.0, 1.0);
    }

    /// Render a Liquid Glass interactive button/pill/tile/container (inspired by Apple's
    /// `.buttonStyle(.glass)` / `.glassProminent` / `.interactive()`).
    pub fn draw_glass_control(&self, rect: D2D_RECT_F, base_radius: f32, style: GlassControlStyle) {
        let press_hit = if style != GlassControlStyle::Container {
            self.glass_press
                .get()
                .filter(|p| rect_matches_press(rect, p.rect))
        } else {
            None
        };
        let rect = match press_hit {
            Some(p) => inflate_rect(rect, p.inflate_px),
            None => rect,
        };
        let glow = press_hit.map(|p| p.glow).unwrap_or(0.0);
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 2.0 || h <= 2.0 {
            return;
        }
        let th = theme::active();
        let max_r = (w * 0.5).min(h * 0.5);
        // Slim controls become smooth capsules; taller cards/tiles use concentric rounded corners.
        let radius = if style == GlassControlStyle::Container {
            base_radius.max(11.0).min(max_r)
        } else if h <= 34.0 {
            max_r
        } else {
            base_radius.max(12.0).min(max_r)
        };

        let high_contrast = system_high_contrast();
        let reduce_tp = system_reduce_transparency();
        if high_contrast {
            let (fill, border) = match style {
                GlassControlStyle::Container => (theme::rgba(14, 19, 32, 0.96), th.border_subtle),
                GlassControlStyle::Prominent | GlassControlStyle::Accent => {
                    (theme::rgba(24, 52, 88, 0.98), th.accent_cyan)
                }
                GlassControlStyle::Hover => (theme::rgba(36, 48, 72, 0.98), th.text_bright),
                GlassControlStyle::Danger | GlassControlStyle::DangerProminent => {
                    (theme::rgba(82, 16, 32, 0.98), th.accent_danger)
                }
                GlassControlStyle::Warn => (theme::rgba(76, 56, 12, 0.98), th.accent_warn),
                GlassControlStyle::Regular => (theme::rgba(20, 28, 46, 0.98), th.text_muted),
            };
            self.fill_rounded_rect(rect, radius, fill);
            self.stroke_rounded_rect(rect, radius, border, 1.25, None);
            return;
        }

        // Per 2dubu/liquid-glass design-and-accessibility.md: keep content group containers
        // understated (no competing glass sheen) and keep control bodies crystal-clear.
        let (top_col, bot_col, sheen_a, mut rim_base) = if th.is_apple_glass() && th.is_light {
            match style {
                GlassControlStyle::Container => (
                    theme::rgba(15, 20, 28, 0.042),
                    theme::rgba(15, 20, 28, 0.065),
                    0.0,
                    [
                        theme::rgba(255, 255, 255, 0.65),
                        theme::rgba(15, 20, 28, 0.08),
                        theme::rgba(15, 20, 28, 0.12),
                    ],
                ),
                GlassControlStyle::Regular => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.72 } else { 0.44 }),
                    theme::rgba(236, 240, 246, if reduce_tp { 0.62 } else { 0.28 }),
                    if reduce_tp { 0.0 } else { 0.18 },
                    [
                        theme::rgba(255, 255, 255, 0.88),
                        theme::rgba(15, 20, 28, 0.12),
                        theme::rgba(15, 20, 28, 0.18),
                    ],
                ),
                GlassControlStyle::Hover => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.88 } else { 0.66 }),
                    theme::rgba(228, 236, 248, if reduce_tp { 0.76 } else { 0.48 }),
                    if reduce_tp { 0.0 } else { 0.24 },
                    [
                        theme::rgba(255, 255, 255, 0.96),
                        theme::rgba(0, 102, 214, 0.22),
                        theme::rgba(15, 20, 28, 0.22),
                    ],
                ),
                GlassControlStyle::Prominent => (
                    th.ws_focused_a,
                    th.ws_focused_b,
                    if reduce_tp { 0.0 } else { 0.20 },
                    [
                        theme::rgba(255, 255, 255, 0.72),
                        theme::rgba(0, 102, 214, 0.30),
                        theme::rgba(0, 80, 180, 0.48),
                    ],
                ),
                GlassControlStyle::Danger => (
                    theme::rgba(215, 0, 21, 0.14),
                    theme::rgba(215, 0, 21, 0.08),
                    if reduce_tp { 0.0 } else { 0.10 },
                    [
                        theme::rgba(255, 255, 255, 0.68),
                        theme::rgba(215, 0, 21, 0.28),
                        theme::rgba(215, 0, 21, 0.40),
                    ],
                ),
                GlassControlStyle::DangerProminent => (
                    theme::rgba(215, 0, 21, 0.92),
                    theme::rgba(185, 0, 18, 0.86),
                    if reduce_tp { 0.0 } else { 0.18 },
                    [
                        theme::rgba(255, 235, 235, 0.76),
                        theme::rgba(215, 0, 21, 0.42),
                        theme::rgba(160, 0, 16, 0.56),
                    ],
                ),
                GlassControlStyle::Warn => (
                    theme::rgba(178, 80, 0, 0.15),
                    theme::rgba(178, 80, 0, 0.09),
                    if reduce_tp { 0.0 } else { 0.12 },
                    [
                        theme::rgba(255, 255, 255, 0.68),
                        theme::rgba(178, 80, 0, 0.28),
                        theme::rgba(178, 80, 0, 0.42),
                    ],
                ),
                GlassControlStyle::Accent => (
                    theme::rgba(88, 86, 214, 0.18),
                    theme::rgba(88, 86, 214, 0.11),
                    if reduce_tp { 0.0 } else { 0.14 },
                    [
                        theme::rgba(255, 255, 255, 0.72),
                        theme::rgba(88, 86, 214, 0.30),
                        theme::rgba(88, 86, 214, 0.44),
                    ],
                ),
            }
        } else if th.is_apple_glass() {
            match style {
                GlassControlStyle::Container => (
                    theme::rgba(255, 255, 255, 0.036),
                    theme::rgba(8, 10, 14, 0.10),
                    0.0,
                    [
                        theme::rgba(255, 255, 255, 0.16),
                        theme::rgba(255, 255, 255, 0.05),
                        theme::rgba(255, 255, 255, 0.11),
                    ],
                ),
                GlassControlStyle::Regular => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.14 } else { 0.09 }),
                    theme::rgba(255, 255, 255, if reduce_tp { 0.09 } else { 0.035 }),
                    if reduce_tp { 0.0 } else { 0.12 },
                    [
                        theme::rgba(255, 255, 255, 0.46),
                        theme::rgba(255, 255, 255, 0.14),
                        theme::rgba(255, 255, 255, 0.28),
                    ],
                ),
                GlassControlStyle::Hover => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.24 } else { 0.17 }),
                    theme::rgba(255, 255, 255, if reduce_tp { 0.16 } else { 0.08 }),
                    if reduce_tp { 0.0 } else { 0.19 },
                    [
                        theme::rgba(255, 255, 255, 0.74),
                        theme::rgba(255, 255, 255, 0.28),
                        theme::rgba(255, 255, 255, 0.46),
                    ],
                ),
                GlassControlStyle::Prominent => (
                    th.ws_focused_a,
                    th.ws_focused_b,
                    if reduce_tp { 0.0 } else { 0.18 },
                    [
                        theme::rgba(255, 255, 255, 0.78),
                        theme::rgba(64, 156, 255, 0.36),
                        theme::rgba(200, 228, 255, 0.52),
                    ],
                ),
                GlassControlStyle::Danger => (
                    theme::rgba(255, 69, 58, 0.22),
                    theme::rgba(215, 0, 21, 0.14),
                    if reduce_tp { 0.0 } else { 0.11 },
                    [
                        theme::rgba(255, 214, 212, 0.58),
                        theme::rgba(255, 69, 58, 0.28),
                        theme::rgba(255, 190, 186, 0.38),
                    ],
                ),
                GlassControlStyle::DangerProminent => (
                    theme::rgba(255, 69, 58, 0.88),
                    theme::rgba(215, 0, 21, 0.78),
                    if reduce_tp { 0.0 } else { 0.17 },
                    [
                        theme::rgba(255, 236, 235, 0.78),
                        theme::rgba(255, 69, 58, 0.42),
                        theme::rgba(255, 198, 194, 0.52),
                    ],
                ),
                GlassControlStyle::Warn => (
                    theme::rgba(255, 214, 10, 0.22),
                    theme::rgba(217, 119, 6, 0.13),
                    if reduce_tp { 0.0 } else { 0.12 },
                    [
                        theme::rgba(255, 248, 205, 0.62),
                        theme::rgba(255, 214, 10, 0.28),
                        theme::rgba(255, 236, 140, 0.40),
                    ],
                ),
                GlassControlStyle::Accent => (
                    theme::rgba(94, 92, 230, 0.32),
                    theme::rgba(88, 86, 214, 0.20),
                    if reduce_tp { 0.0 } else { 0.14 },
                    [
                        theme::rgba(235, 235, 255, 0.64),
                        theme::rgba(145, 143, 255, 0.32),
                        theme::rgba(215, 214, 255, 0.44),
                    ],
                ),
            }
        } else {
            match style {
                GlassControlStyle::Container => (
                    theme::rgba(255, 255, 255, 0.032),
                    theme::rgba(6, 10, 20, 0.11),
                    0.0,
                    [
                        theme::rgba(255, 255, 255, 0.12),
                        theme::rgba(190, 226, 255, 0.05),
                        theme::rgba(215, 236, 255, 0.09),
                    ],
                ),
                GlassControlStyle::Regular => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.13 } else { 0.085 }),
                    theme::rgba(255, 255, 255, if reduce_tp { 0.08 } else { 0.025 }),
                    if reduce_tp { 0.0 } else { 0.11 },
                    [
                        theme::rgba(255, 255, 255, 0.46),
                        theme::rgba(180, 226, 255, 0.12),
                        theme::rgba(215, 238, 255, 0.28),
                    ],
                ),
                GlassControlStyle::Hover => (
                    theme::rgba(255, 255, 255, if reduce_tp { 0.22 } else { 0.16 }),
                    theme::rgba(175, 225, 255, if reduce_tp { 0.14 } else { 0.07 }),
                    if reduce_tp { 0.0 } else { 0.18 },
                    [
                        theme::rgba(255, 255, 255, 0.72),
                        theme::rgba(175, 230, 255, 0.26),
                        theme::rgba(220, 240, 255, 0.46),
                    ],
                ),
                GlassControlStyle::Prominent => (
                    th.ws_focused_a,
                    th.ws_focused_b,
                    if reduce_tp { 0.0 } else { 0.16 },
                    [
                        theme::rgba(255, 255, 255, 0.74),
                        theme::rgba(155, 231, 255, 0.34),
                        theme::rgba(210, 235, 255, 0.50),
                    ],
                ),
                GlassControlStyle::Danger => (
                    theme::rgba(251, 113, 133, 0.22),
                    theme::rgba(190, 18, 60, 0.12),
                    if reduce_tp { 0.0 } else { 0.11 },
                    [
                        theme::rgba(255, 210, 220, 0.56),
                        theme::rgba(251, 113, 133, 0.26),
                        theme::rgba(255, 190, 205, 0.36),
                    ],
                ),
                GlassControlStyle::DangerProminent => (
                    theme::rgba(251, 113, 133, 0.42),
                    theme::rgba(225, 29, 72, 0.28),
                    if reduce_tp { 0.0 } else { 0.16 },
                    [
                        theme::rgba(255, 235, 240, 0.78),
                        theme::rgba(251, 113, 133, 0.42),
                        theme::rgba(255, 200, 212, 0.54),
                    ],
                ),
                GlassControlStyle::Warn => (
                    theme::rgba(253, 224, 71, 0.22),
                    theme::rgba(217, 119, 6, 0.12),
                    if reduce_tp { 0.0 } else { 0.12 },
                    [
                        theme::rgba(255, 248, 205, 0.62),
                        theme::rgba(253, 224, 71, 0.28),
                        theme::rgba(254, 240, 138, 0.40),
                    ],
                ),
                GlassControlStyle::Accent => (
                    theme::rgba(165, 180, 252, 0.26),
                    theme::rgba(99, 102, 241, 0.16),
                    if reduce_tp { 0.0 } else { 0.14 },
                    [
                        theme::rgba(240, 242, 255, 0.64),
                        theme::rgba(165, 180, 252, 0.30),
                        theme::rgba(224, 231, 255, 0.44),
                    ],
                ),
            }
        };

        let vertical = style != GlassControlStyle::Prominent;
        self.fill_gradient_rounded_rect(rect, radius, top_col, bot_col, vertical);

        // Single-pass upper glass lens reflection + delicate bottom caustic bounce matching exact
        // outer corner radius (no square sheen overhang on circular buttons, fewer D2D draw calls).
        if sheen_a > 0.0 && h > 8.0 && w > 8.0 {
            let top_a = (sheen_a + glow * 0.60).min(0.42);
            if h >= 18.0 {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: theme::rgba(255, 255, 255, top_a),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.36,
                        color: theme::rgba(255, 255, 255, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.76,
                        color: theme::rgba(180, 232, 255, 0.0),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: theme::rgba(180, 232, 255, 0.055),
                    },
                ];
                self.fill_vertical_stops_rounded_rect(rect, radius, &stops);
            } else {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: theme::rgba(255, 255, 255, top_a),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.38,
                        color: theme::rgba(255, 255, 255, 0.0),
                    },
                ];
                self.fill_vertical_stops_rounded_rect(rect, radius, &stops);
            }
        }

        // Interactive cursor glint + press specular flash + dynamic rim tilt.
        let mut rim_angle = 135.0f32;
        if style != GlassControlStyle::Container && !reduce_tp {
            if glow > 0.01 {
                self.fill_rounded_rect(rect, radius, theme::rgba(255, 255, 255, glow * 0.45));
                for c in &mut rim_base {
                    c.a = (c.a + glow * 0.85).min(0.95);
                }
            }
            if let Some(pt) = self.glass_pointer.get() {
                let eff = pointer_proximity(rect, pt, 68.0);
                if eff > 0.01 {
                    let spot_r = w.max(h).max(36.0) * 0.90;
                    self.fill_radial_specular(
                        rect,
                        radius,
                        pt.x,
                        pt.y,
                        spot_r,
                        (eff * 0.88 + glow * 0.55).min(1.2),
                    );
                    let cx = (rect.left + rect.right) * 0.5;
                    let cy = (rect.top + rect.bottom) * 0.5;
                    let ptr_angle = (pt.y - cy).atan2(pt.x - cx).to_degrees() + 180.0;
                    rim_angle = blend_angle_deg(135.0, ptr_angle, eff * 0.80);
                }
            }
        }

        self.stroke_rounded_rect_gradient(rect, radius, &rim_base, rim_angle, 1.0);
    }

    /// Render a slider thumb: glossy Apple Liquid Glass capsule lens (expands to clearer lens
    /// while hovered/dragged) in `liquid-glass` mode, or palette-matched circle in classic themes.
    pub fn draw_glass_slider_thumb(&self, cx: f32, cy: f32, accent: D2D1_COLOR_F, active: bool) {
        let th = theme::active();
        if !th.liquid_glass {
            self.fill_circle(cx, cy, 8.5, th.pill_focused_bg);
            self.fill_circle(cx, cy, 6.0, accent);
            self.stroke_circle(cx, cy, 6.0, th.slider_thumb_border, 1.8);
            return;
        }
        let (tw, th_px) = if active { (18.0, 12.0) } else { (15.0, 10.0) };
        let r = th_px * 0.5;
        let rect = D2D_RECT_F {
            left: cx - tw * 0.5,
            top: cy - th_px * 0.5,
            right: cx + tw * 0.5,
            bottom: cy + th_px * 0.5,
        };
        if system_high_contrast() {
            self.fill_rounded_rect(rect, r, th.text_bright);
            self.stroke_rounded_rect(rect, r, th.slider_thumb_border, 1.5, None);
            return;
        }
        let glow_col = D2D1_COLOR_F {
            a: if active { 0.34 } else { 0.18 },
            ..accent
        };
        self.fill_rounded_rect(inflate_rect(rect, 2.0), r + 2.0, glow_col);
        if active && !system_reduce_transparency() {
            // Live glass lens effect during active drag/hover (per HIG Materials).
            self.fill_gradient_rounded_rect(
                rect,
                r,
                theme::rgba(255, 255, 255, 0.52),
                theme::rgba(175, 230, 255, 0.28),
                true,
            );
        } else {
            self.fill_gradient_rounded_rect(
                rect,
                r,
                theme::rgba(255, 255, 255, 0.94),
                theme::rgba(216, 236, 255, 0.84),
                true,
            );
        }
        let sheen_stops = [
            D2D1_GRADIENT_STOP {
                position: 0.0,
                color: theme::rgba(255, 255, 255, if active { 0.55 } else { 0.35 }),
            },
            D2D1_GRADIENT_STOP {
                position: 0.48,
                color: theme::rgba(255, 255, 255, 0.0),
            },
        ];
        self.fill_vertical_stops_rounded_rect(rect, r, &sheen_stops);
        let rim = [
            theme::rgba(255, 255, 255, 0.92),
            theme::rgba(155, 231, 255, 0.52),
            theme::rgba(225, 242, 255, 0.78),
        ];
        self.stroke_rounded_rect_gradient(rect, r, &rim, 135.0, 1.1);
    }

    fn ensure_prepared_apple_source(
        &self,
        kind: GlassKind,
        region: Option<ScreenRegion>,
    ) -> Option<(u64, bool, f32, f32, f32, f32, f32)> {
        let th = theme::active();
        let variant = theme::glass_variant();
        let is_light = th.is_light;

        // Live screen capture path (Popups/OSD) — falls back cleanly to wallpaper on DRM black.
        if kind != GlassKind::Bar {
            if let Some(cap) = self.captured_backdrop.borrow().clone() {
                if !cap.suspected_drm_black && cap.width > 0 && cap.height > 0 {
                    let key =
                        mix_cache_key(&[1, cap.rev, variant.as_u8() as u64, is_light as u64, 0]);
                    let ready = self
                        .prepared_glass
                        .borrow()
                        .as_ref()
                        .is_some_and(|(k, _)| *k == key);
                    if !ready {
                        let prep = super::lens::PreparedGlassSource::prepare_from_bgra(
                            key, cap.width, cap.height, &cap.bgra, variant, is_light,
                        )?;
                        *self.prepared_glass.borrow_mut() = Some((key, prep));
                        self.lens_cache.borrow_mut().clear();
                    }
                    return Some((key, true, 0.0, 0.0, 1.0, 1.0, cap.luma));
                }
            }
        }

        // Wallpaper fallback / Bar path (uses sharp <=480px slice when available).
        let backdrop = theme::glass_backdrop()?;
        let reg = region?;
        let (src_w, src_h, src_bgra): (u32, u32, &[u8]) = if !backdrop.sharp_bgra.is_empty()
            && backdrop.sharp_width > 0
            && backdrop.sharp_height > 0
        {
            (
                backdrop.sharp_width,
                backdrop.sharp_height,
                &backdrop.sharp_bgra,
            )
        } else {
            (backdrop.width, backdrop.height, &backdrop.bgra)
        };
        let (u0, v0, u1, v1) = region_to_fill_uv(src_w as f32, src_h as f32, reg)?;
        let is_bar = kind == GlassKind::Bar;
        let band_v0 = if is_bar { v0 } else { 0.0 };
        let band_v1 = if is_bar { v1 } else { 1.0 };
        let key = mix_cache_key(&[
            2,
            backdrop.rev,
            variant.as_u8() as u64,
            is_light as u64,
            if is_bar {
                ((band_v0 * 200.0) as u64) << 16 | (band_v1 * 200.0) as u64
            } else {
                0
            },
        ]);
        let ready = self
            .prepared_glass
            .borrow()
            .as_ref()
            .is_some_and(|(k, _)| *k == key);
        if !ready {
            let prep = if is_bar {
                super::lens::PreparedGlassSource::prepare_crop_from_bgra(
                    key, src_w, src_h, src_bgra, band_v0, band_v1, variant, is_light,
                )?
            } else {
                super::lens::PreparedGlassSource::prepare_from_bgra(
                    key, src_w, src_h, src_bgra, variant, is_light,
                )?
            };
            *self.prepared_glass.borrow_mut() = Some((key, prep));
            self.lens_cache.borrow_mut().clear();
        }
        let luma = if is_bar {
            backdrop.top_luma
        } else {
            backdrop.avg_luma
        };
        Some((key, false, u0, v0, u1, v1, luma))
    }

    fn get_or_build_lens_bmp(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        kind: GlassKind,
        region_override: Option<ScreenRegion>,
    ) -> Option<ID2D1Bitmap> {
        let th = theme::active();
        let variant = theme::glass_variant();
        let is_light = th.is_light;
        let region = region_override.or_else(|| self.backdrop_region.get());
        let (src_key, is_live, u0, v0, u1, v1, luma) =
            self.ensure_prepared_apple_source(kind, region)?;
        // Map module rect relative to surface bounds when using live captured backdrop.
        let (mu0, mv0, mu1, mv1) = if is_live {
            let sw = (self.width as f32).max(1.0);
            let sh = (self.height as f32).max(1.0);
            (
                (rect.left / sw).clamp(0.0, 1.0),
                (rect.top / sh).clamp(0.0, 1.0),
                (rect.right / sw).clamp(0.0, 1.0),
                (rect.bottom / sh).clamp(0.0, 1.0),
            )
        } else {
            (u0, v0, u1, v1)
        };
        let dst_w = (rect.right - rect.left).round().max(1.0) as u32;
        let dst_h = (rect.bottom - rect.top).round().max(1.0) as u32;
        let r_q = (radius * 10.0).round() as u64;
        let uv_q = |v: f32| (v.clamp(0.0, 1.0) * 1000.0).round() as u64;
        let lens_key = mix_cache_key(&[
            src_key,
            variant.as_u8() as u64,
            is_light as u64,
            kind as u64,
            dst_w as u64,
            dst_h as u64,
            r_q,
            uv_q(mu0),
            uv_q(mv0),
            uv_q(mu1),
            uv_q(mv1),
        ]);
        if let Some(hit) = self.lens_cache.borrow().get(&lens_key) {
            return Some(hit.clone());
        }
        let bgra = {
            let prep_ref = self.prepared_glass.borrow();
            let (_, prep) = prep_ref.as_ref()?;
            super::lens::render_refracted_lens_bgra(
                prep, mu0, mv0, mu1, mv1, dst_w, dst_h, radius, variant, kind, is_light, luma,
            )?
        };
        let bmp = self.create_bitmap_bgra(dst_w, dst_h, &bgra)?;
        let mut cache = self.lens_cache.borrow_mut();
        if cache.len() >= 16 {
            cache.clear();
        }
        cache.insert(lens_key, bmp.clone());
        Some(bmp)
    }

    /// Render an Apple WWDC 2025 / macOS Tahoe Liquid Glass panel using the shared blurred
    /// source, per-module SDF bevel refraction cache, adaptive Light/Dark crystal ink, and
    /// pointer-tracking specular rim.
    pub fn draw_apple_glass_panel(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        kind: GlassKind,
        region_override: Option<ScreenRegion>,
        draw_shadow: bool,
    ) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 1.0 || h <= 1.0 {
            return;
        }
        let th = theme::active();
        if system_high_contrast() {
            let bg = if th.is_light {
                theme::rgba(255, 255, 255, 0.98)
            } else {
                theme::rgba(10, 14, 24, 0.98)
            };
            self.fill_rounded_rect(rect, radius, bg);
            self.stroke_rounded_rect(rect, radius, th.text_bright, 1.5, None);
            return;
        }
        if system_reduce_transparency() {
            let base = match kind {
                GlassKind::Bar => th.bar_bg,
                GlassKind::Popup | GlassKind::PopupText | GlassKind::Osd => th.popup_bg,
                GlassKind::Tooltip => th.tooltip_bg,
            };
            let solid = D2D1_COLOR_F { a: 0.96, ..base };
            self.fill_rounded_rect(rect, radius, solid);
            self.stroke_rounded_rect(rect, radius, th.popup_border, 1.15, None);
            return;
        }

        if draw_shadow {
            let (ambient_a, contact_a) = if th.is_light {
                (0.06, 0.11)
            } else {
                (0.14, 0.22)
            };
            let amb = D2D_RECT_F {
                left: rect.left - 1.5,
                top: rect.top + 2.0,
                right: rect.right + 1.5,
                bottom: rect.bottom + 4.5,
            };
            self.fill_rounded_rect(amb, radius + 2.0, theme::rgba(0, 0, 0, ambient_a));
            let contact = D2D_RECT_F {
                left: rect.left,
                top: rect.top + 1.0,
                right: rect.right,
                bottom: rect.bottom + 2.0,
            };
            self.fill_rounded_rect(contact, radius + 0.5, theme::rgba(0, 0, 0, contact_a));
        }

        if let Some(bmp) = self.get_or_build_lens_bmp(rect, radius, kind, region_override) {
            self.draw_bitmap(&bmp, rect);
        } else {
            let fallback = if th.is_light {
                theme::rgba(246, 248, 252, 0.88)
            } else {
                theme::rgba(18, 20, 24, 0.88)
            };
            self.fill_rounded_rect(rect, radius, fallback);
        }

        // Delicate specular upper sweep + bottom internal caustic bounce matching crystal tone.
        let sheen_stop = match kind {
            GlassKind::Popup | GlassKind::PopupText => (40.0 / h).clamp(0.06, 0.22),
            GlassKind::Tooltip => 0.36,
            GlassKind::Bar | GlassKind::Osd => 0.42,
        };
        let sheen_alpha = if th.is_light { 0.22 } else { 0.11 };
        let bounce_alpha = if th.is_light { 0.12 } else { 0.065 };
        if w > 8.0 && h > 10.0 {
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: theme::rgba(255, 255, 255, sheen_alpha),
                },
                D2D1_GRADIENT_STOP {
                    position: sheen_stop,
                    color: theme::rgba(255, 255, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.76,
                    color: theme::rgba(255, 255, 255, 0.0),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: theme::rgba(255, 255, 255, bounce_alpha),
                },
            ];
            self.fill_vertical_stops_rounded_rect(rect, radius, &stops);
        }

        // Pointer-tracking radial specular spotlight.
        let mut rim_angle = 135.0f32;
        let mut rim_boost = 0.0f32;
        if let Some(pt) = self.glass_pointer.get() {
            let falloff = match kind {
                GlassKind::Popup | GlassKind::PopupText => 220.0,
                _ => 110.0,
            };
            let eff = pointer_proximity(rect, pt, falloff);
            if eff > 0.008 {
                let spot_r = match kind {
                    GlassKind::Popup | GlassKind::PopupText => 170.0,
                    _ => 115.0,
                };
                self.fill_radial_specular(
                    rect,
                    radius,
                    pt.x,
                    pt.y,
                    spot_r,
                    eff * if th.is_light { 0.55 } else { 0.85 },
                );
                let cx = (rect.left + rect.right) * 0.5;
                let cy = (rect.top + rect.bottom) * 0.5;
                let ptr_angle = (pt.y - cy).atan2(pt.x - cx).to_degrees() + 180.0;
                rim_angle = blend_angle_deg(135.0, ptr_angle, eff * 0.72);
                rim_boost = eff * 0.14;
            }
        }

        // Dual Fresnel specular rim (with subtle dark contrast hairline on Light Crystal).
        let rim = if th.is_light {
            [
                theme::rgba(255, 255, 255, (0.86 + rim_boost * 0.5).min(0.98)),
                theme::rgba(255, 255, 255, 0.36),
                theme::rgba(15, 20, 28, 0.14),
                theme::rgba(255, 255, 255, 0.56 + rim_boost * 0.3),
            ]
        } else {
            [
                theme::rgba(255, 255, 255, (0.52 + rim_boost).min(0.74)),
                theme::rgba(220, 232, 248, 0.18 + rim_boost * 0.35),
                theme::rgba(255, 255, 255, 0.08),
                theme::rgba(220, 232, 248, 0.30 + rim_boost * 0.3),
            ]
        };
        self.stroke_rounded_rect_gradient(rect, radius, &rim, rim_angle, 1.15);

        if th.is_light {
            self.stroke_rounded_rect(rect, radius, theme::rgba(15, 20, 28, 0.12), 0.75, None);
        }
        if w > 6.0 && h > 6.0 {
            let inner = D2D_RECT_F {
                left: rect.left + 1.0,
                top: rect.top + 1.0,
                right: rect.right - 1.0,
                bottom: rect.bottom - 1.0,
            };
            let inner_rim = [
                theme::rgba(255, 255, 255, if th.is_light { 0.42 } else { 0.15 }),
                theme::rgba(255, 255, 255, 0.0),
            ];
            self.stroke_rounded_rect_gradient(
                inner,
                (radius - 1.0).max(1.0),
                &inner_rim,
                90.0,
                1.0,
            );
        }
    }

    /// Render a thick macOS Tahoe pill slider (`h = 24px`) with optional embedded left icon,
    /// non-overlapping right value readout, and magnifying glass droplet thumb on hover/drag.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_tahoe_slider(
        &self,
        ctx: &D2DContext,
        rect: D2D_RECT_F,
        fraction: f32,
        icon: &str,
        value_text: &str,
        accent: D2D1_COLOR_F,
        active: bool,
        muted: bool,
    ) {
        let w = rect.right - rect.left;
        let h = rect.bottom - rect.top;
        if w <= 16.0 || h <= 6.0 {
            return;
        }
        let th = theme::active();
        let has_val = !value_text.is_empty();
        // Reserve right column for % / Mute so the capsule & glass droplet never cover the readout.
        let track_rect = D2D_RECT_F {
            left: rect.left,
            top: rect.top,
            right: if has_val {
                (rect.right - super::TAHOE_VALUE_W).max(rect.left + 24.0)
            } else {
                rect.right
            },
            bottom: rect.bottom,
        };
        let tw_total = (track_rect.right - track_rect.left).max(1.0);
        let r = h * 0.5;
        let frac = fraction.clamp(0.0, 1.0);
        let fill_w = if frac <= 0.001 {
            0.0
        } else {
            let min_fill = if !icon.is_empty() {
                h.min(tw_total)
            } else {
                (r * 2.0).min(tw_total)
            };
            (tw_total * frac).max(min_fill)
        };
        let fill_rect = D2D_RECT_F {
            left: track_rect.left,
            top: track_rect.top,
            right: (track_rect.left + fill_w).min(track_rect.right),
            bottom: track_rect.bottom,
        };

        let track_bg = if system_high_contrast() {
            theme::rgba(18, 22, 32, 0.96)
        } else if th.is_light {
            theme::rgba(15, 20, 28, 0.13)
        } else {
            theme::rgba(255, 255, 255, 0.14)
        };
        let track_border = if th.is_light {
            theme::rgba(15, 20, 28, 0.16)
        } else {
            theme::rgba(255, 255, 255, 0.18)
        };
        self.fill_rounded_rect(track_rect, r, track_bg);
        self.stroke_rounded_rect(track_rect, r, track_border, 1.0, None);

        if fill_w > 1.0 {
            let fill_col = if muted {
                if th.is_light {
                    theme::rgba(15, 20, 28, 0.30)
                } else {
                    theme::rgba(255, 255, 255, 0.30)
                }
            } else {
                accent
            };
            self.fill_rounded_rect(fill_rect, r, fill_col);
            if !system_high_contrast() && !system_reduce_transparency() {
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: theme::rgba(255, 255, 255, 0.24),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 0.50,
                        color: theme::rgba(255, 255, 255, 0.0),
                    },
                ];
                self.fill_vertical_stops_rounded_rect(fill_rect, r, &stops);
            }
        }

        // Authentic macOS Tahoe behavior: pure sleek capsule at rest; transparent magnifying glass
        // droplet blooms on hover/drag (or compact white dot on iconless seek bar at rest).
        if active && !system_high_contrast() && !system_reduce_transparency() {
            let (kw, kh) = (24.0, (h - 6.0).clamp(12.0, 18.0));
            let cy = (track_rect.top + track_rect.bottom) * 0.5;
            let thumb_min = track_rect.left + kw * 0.5 + 1.0;
            let thumb_max = (track_rect.right - kw * 0.5 - 1.0).max(thumb_min);
            let cx = (track_rect.left + fill_w).clamp(thumb_min, thumb_max);
            let tr = kh * 0.5;
            let thumb_rect = D2D_RECT_F {
                left: cx - kw * 0.5,
                top: cy - kh * 0.5,
                right: cx + kw * 0.5,
                bottom: cy + kh * 0.5,
            };
            let halo = D2D_RECT_F {
                left: thumb_rect.left - 2.0,
                top: thumb_rect.top - 1.5,
                right: thumb_rect.right + 2.0,
                bottom: thumb_rect.bottom + 2.5,
            };
            self.fill_rounded_rect(halo, tr + 2.0, theme::rgba(0, 0, 0, 0.14));
            self.fill_gradient_rounded_rect(
                thumb_rect,
                tr,
                theme::rgba(255, 255, 255, 0.58),
                theme::rgba(255, 255, 255, 0.26),
                true,
            );
            let rim = [
                theme::rgba(255, 255, 255, 0.96),
                theme::rgba(255, 255, 255, 0.44),
                theme::rgba(255, 255, 255, 0.84),
            ];
            self.stroke_rounded_rect_gradient(thumb_rect, tr, &rim, 135.0, 1.2);
        } else if icon.is_empty() && fill_w > 0.0 {
            let (kw, kh) = (12.0, (h - 4.0).clamp(10.0, 14.0));
            let cy = (track_rect.top + track_rect.bottom) * 0.5;
            let thumb_min = track_rect.left + kw * 0.5 + 1.0;
            let thumb_max = (track_rect.right - kw * 0.5 - 1.0).max(thumb_min);
            let cx = (track_rect.left + fill_w).clamp(thumb_min, thumb_max);
            let tr = kh * 0.5;
            let thumb_rect = D2D_RECT_F {
                left: cx - kw * 0.5,
                top: cy - kh * 0.5,
                right: cx + kw * 0.5,
                bottom: cy + kh * 0.5,
            };
            self.fill_rounded_rect(thumb_rect, tr, theme::rgba(255, 255, 255, 0.94));
            self.stroke_rounded_rect(
                thumb_rect,
                tr,
                theme::rgba(15, 20, 28, if th.is_light { 0.22 } else { 0.28 }),
                0.85,
                None,
            );
        }

        if !icon.is_empty() {
            let icon_col = if fill_w > h * 0.65 && !muted {
                th.prominent_text
            } else {
                th.text
            };
            self.draw_text(
                ctx,
                icon,
                D2D_RECT_F {
                    left: track_rect.left + 7.0,
                    top: track_rect.top,
                    right: track_rect.left + 25.0,
                    bottom: track_rect.bottom,
                },
                super::FontKind::Small11,
                icon_col,
                super::TextAlign::Left,
            );
        }
        if has_val {
            self.draw_text(
                ctx,
                value_text,
                D2D_RECT_F {
                    left: track_rect.right + 4.0,
                    top: rect.top,
                    right: rect.right,
                    bottom: rect.bottom,
                },
                super::FontKind::Small10Semi,
                if muted { th.text_muted } else { th.text },
                super::TextAlign::Right,
            );
        }
    }

    /// Draw either an Apple Liquid Glass panel, legacy FrostGlass panel, or classic flat panel.
    pub fn draw_themed_panel(
        &self,
        rect: D2D_RECT_F,
        radius: f32,
        fallback_bg: D2D1_COLOR_F,
        fallback_border: D2D1_COLOR_F,
        kind: GlassKind,
        region_override: Option<ScreenRegion>,
    ) {
        let th = theme::active();
        if th.is_apple_glass() {
            let draw_shadow = kind == GlassKind::Bar;
            self.draw_apple_glass_panel(rect, radius, kind, region_override, draw_shadow);
        } else if th.liquid_glass {
            self.draw_glass_panel(rect, radius, kind, region_override);
        } else {
            self.fill_rounded_rect(rect, radius, fallback_bg);
            self.stroke_rounded_rect(rect, radius, fallback_border, 1.0, None);
        }
    }
}

fn region_to_fill_uv(bmp_w: f32, bmp_h: f32, region: ScreenRegion) -> Option<(f32, f32, f32, f32)> {
    if bmp_w <= 0.0 || bmp_h <= 0.0 || region.mon_aspect <= 0.0 {
        return None;
    }
    let img_aspect = bmp_w / bmp_h;
    let (vis_u, off_u, vis_v, off_v) = if img_aspect > region.mon_aspect {
        let vu = region.mon_aspect / img_aspect;
        (vu, (1.0 - vu) * 0.5, 1.0, 0.0)
    } else {
        let vv = img_aspect / region.mon_aspect;
        (1.0, 0.0, vv, (1.0 - vv) * 0.5)
    };
    Some((
        (off_u + region.u0 * vis_u).clamp(0.0, 1.0),
        (off_v + region.v0 * vis_v).clamp(0.0, 1.0),
        (off_u + region.u1 * vis_u).clamp(0.0, 1.0),
        (off_v + region.v1 * vis_v).clamp(0.0, 1.0),
    ))
}

fn mix_cache_key(parts: &[u64]) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &p in parts {
        h ^= p;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}
