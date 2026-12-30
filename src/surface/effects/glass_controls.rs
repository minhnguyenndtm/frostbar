use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};

use super::{blend_angle_deg, pointer_proximity, GlassControlStyle};
use crate::core::theme;
use crate::surface::{system_high_contrast, system_reduce_transparency, LayeredSurface};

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

impl LayeredSurface {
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
                theme::rgba(0, 82, 174, 0.98)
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
        let rim = if th.is_light {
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
        let glow = (press_hit.map(|p| p.glow).unwrap_or(0.0) * 16.0).round() / 16.0;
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
            let (fill, border) = if th.is_light {
                match style {
                    GlassControlStyle::Container => {
                        (theme::rgba(246, 248, 252, 0.96), th.border_subtle)
                    }
                    GlassControlStyle::Prominent | GlassControlStyle::Accent => {
                        (theme::rgba(0, 82, 174, 0.98), th.accent_cyan)
                    }
                    GlassControlStyle::Hover => (theme::rgba(220, 232, 248, 0.98), th.text_bright),
                    GlassControlStyle::Danger | GlassControlStyle::DangerProminent => {
                        (theme::rgba(252, 224, 226, 0.98), th.accent_danger)
                    }
                    GlassControlStyle::Warn => (theme::rgba(254, 238, 206, 0.98), th.accent_warn),
                    GlassControlStyle::Regular => (theme::rgba(238, 242, 248, 0.98), th.text_muted),
                }
            } else {
                match style {
                    GlassControlStyle::Container => {
                        (theme::rgba(14, 19, 32, 0.96), th.border_subtle)
                    }
                    GlassControlStyle::Prominent | GlassControlStyle::Accent => {
                        (theme::rgba(24, 52, 88, 0.98), th.accent_cyan)
                    }
                    GlassControlStyle::Hover => (theme::rgba(36, 48, 72, 0.98), th.text_bright),
                    GlassControlStyle::Danger | GlassControlStyle::DangerProminent => {
                        (theme::rgba(82, 16, 32, 0.98), th.accent_danger)
                    }
                    GlassControlStyle::Warn => (theme::rgba(76, 56, 12, 0.98), th.accent_warn),
                    GlassControlStyle::Regular => (theme::rgba(20, 28, 46, 0.98), th.text_muted),
                }
            };
            self.fill_rounded_rect(rect, radius, fill);
            self.stroke_rounded_rect(rect, radius, border, 1.25, None);
            return;
        }

        // Per 2dubu/liquid-glass design-and-accessibility.md: keep content group containers
        // understated (no competing glass sheen) and keep control bodies crystal-clear.
        let (top_col, bot_col, sheen_a, mut rim_base) = if th.is_light {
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
        } else {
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

    /// Render a palette-matched circular slider thumb for classic flat themes
    /// (`liquid-glass` uses `draw_tahoe_slider()` instead).
    pub fn draw_glass_slider_thumb(&self, cx: f32, cy: f32, accent: D2D1_COLOR_F, _active: bool) {
        let th = theme::active();
        self.fill_circle(cx, cy, 8.5, th.pill_focused_bg);
        self.fill_circle(cx, cy, 6.0, accent);
        self.stroke_circle(cx, cy, 6.0, th.slider_thumb_border, 1.8);
    }
}
