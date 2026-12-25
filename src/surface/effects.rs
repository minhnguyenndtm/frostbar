use windows::core::Interface;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED,
    D2D1_FIGURE_END_OPEN, D2D1_GRADIENT_STOP, D2D_POINT_2F, D2D_RECT_F,
};
use windows::Win32::Graphics::Direct2D::{
    ID2D1PathGeometry, D2D1_EXTEND_MODE_CLAMP, D2D1_GAMMA_2_2,
    D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES, D2D1_ROUNDED_RECT,
};

use super::{D2DContext, LayeredSurface};
use crate::core::theme;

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
