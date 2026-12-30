use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use super::{blend_angle_deg, pointer_proximity, GlassKind, ScreenRegion, TAHOE_VALUE_W};
use crate::core::theme;
use crate::surface::{
    lens, system_high_contrast, system_reduce_transparency, D2DContext, FontKind, LayeredSurface,
    TextAlign,
};

impl LayeredSurface {
    fn ensure_prepared_apple_source(
        &self,
        kind: GlassKind,
        region: Option<ScreenRegion>,
    ) -> Option<(u64, bool, f32, f32, f32, f32, f32)> {
        let th = theme::active();
        let variant = theme::glass_variant();
        let is_light = th.is_light;

        // Live screen capture path (Popups/OSD). When the captured frame behind the popup
        // is uniform pitch-black/DRM, return `None` instead of falling back to the desktop
        // wallpaper so dark windows never get tinted blue by the wallpaper behind them.
        if kind != GlassKind::Bar {
            if let Some(cap) = self.captured_backdrop.borrow().clone() {
                if cap.suspected_drm_black {
                    return None;
                }
                if cap.width > 0 && cap.height > 0 {
                    let key =
                        mix_cache_key(&[1, cap.rev, variant.as_u8() as u64, is_light as u64, 0]);
                    let ready = self
                        .prepared_glass
                        .borrow()
                        .as_ref()
                        .is_some_and(|(k, _)| *k == key);
                    if !ready {
                        let prep = lens::PreparedGlassSource::prepare_from_bgra(
                            cap.width, cap.height, &cap.bgra, variant, is_light,
                        )?;
                        *self.prepared_glass.borrow_mut() = Some((key, prep));
                        self.lens_cache.borrow_mut().clear();
                    }
                    return Some((key, true, 0.0, 0.0, 1.0, 1.0, cap.luma));
                }
            }
        }

        // Wallpaper fallback / Bar path (uses clean <=480px wallpaper slice).
        let backdrop = theme::glass_backdrop()?;
        let reg = region?;
        let (src_w, src_h, src_bgra) = (backdrop.width, backdrop.height, backdrop.bgra.as_slice());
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
                lens::PreparedGlassSource::prepare_crop_from_bgra(
                    src_w, src_h, src_bgra, band_v0, band_v1, variant, is_light,
                )?
            } else {
                lens::PreparedGlassSource::prepare_from_bgra(
                    src_w, src_h, src_bgra, variant, is_light,
                )?
            };
            *self.prepared_glass.borrow_mut() = Some((key, prep));
            self.lens_cache.borrow_mut().clear();
        }
        let luma = if is_bar {
            if band_v0 > 0.5 {
                backdrop.bottom_luma
            } else {
                backdrop.top_luma
            }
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
            lens::render_refracted_lens_bgra(
                prep, mu0, mv0, mu1, mv1, dst_w, dst_h, radius, variant, kind, is_light, luma,
            )?
        };
        let bmp = self.create_bitmap_bgra(dst_w, dst_h, &bgra)?;
        let mut cache = self.lens_cache.borrow_mut();
        if cache.len() >= 24 {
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
                rim_boost = ((eff * 16.0).round() / 16.0) * 0.14;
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
                (rect.right - TAHOE_VALUE_W).max(rect.left + 24.0)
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
        } else if !icon.is_empty() {
            let min_fill = h.min(tw_total);
            min_fill + (tw_total - min_fill) * frac
        } else {
            let min_fill = (r * 2.0).min(tw_total);
            (tw_total * frac).max(min_fill)
        };
        let fill_rect = D2D_RECT_F {
            left: track_rect.left,
            top: track_rect.top,
            right: (track_rect.left + fill_w).min(track_rect.right),
            bottom: track_rect.bottom,
        };

        let track_bg = if system_high_contrast() {
            if th.is_light {
                theme::rgba(242, 246, 252, 0.96)
            } else {
                theme::rgba(18, 22, 32, 0.96)
            }
        } else if th.is_light {
            theme::rgba(15, 20, 28, 0.13)
        } else {
            theme::rgba(255, 255, 255, 0.14)
        };
        let track_border = if system_high_contrast() {
            th.text_muted
        } else if th.is_light {
            theme::rgba(15, 20, 28, 0.34)
        } else {
            theme::rgba(255, 255, 255, 0.34)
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
                FontKind::Small11,
                icon_col,
                TextAlign::Left,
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
                FontKind::Small10Semi,
                if muted { th.text_muted } else { th.text },
                TextAlign::Right,
            );
        }
    }

    /// Draw either an Apple Liquid Glass panel or a classic flat panel.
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
        if th.liquid_glass {
            let draw_shadow = kind == GlassKind::Bar;
            self.draw_apple_glass_panel(rect, radius, kind, region_override, draw_shadow);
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
