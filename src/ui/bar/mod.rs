mod center;
mod left;
mod right;
mod right_widgets;

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use crate::core::i18n::{self, strings};
use crate::core::state::AppState;
use crate::core::theme::{self};
use crate::surface::{
    D2DContext, DockHover, FontKind, GlassControlStyle, GlassKind, LayeredSurface, ScreenRegion,
};
use crate::ui::{local_systemtime, BarWindow};

/// Transparent vertical bleed around the bar surface so lifted items & shadows never clip.
pub const BAR_BLEED_TOP: i32 = 6;
pub const BAR_BLEED_BOTTOM: i32 = 6;

pub fn bleed_top(bar_offset_y: i32) -> i32 {
    bar_offset_y.clamp(0, BAR_BLEED_TOP)
}

#[derive(Clone, Copy)]
pub(super) struct DockCtx {
    pub dock: DockHover,
    pub island_idx: usize,
    pub max_lift: f32,
    pub clip_top: f32,
    pub clip_bottom: f32,
}

impl DockCtx {
    pub(super) fn weight(self, rect: D2D_RECT_F) -> f32 {
        self.dock.weight_for(self.island_idx, rect)
    }

    pub(super) fn lift(
        self,
        surf: &LayeredSurface,
        rect: D2D_RECT_F,
        radius: f32,
        draw_shadow: bool,
        f: impl FnOnce(),
    ) {
        let w = self.weight(rect);
        with_dock_lift(surf, rect, w, radius, self.max_lift, draw_shadow, f);
    }
}

/// Draws `f` with a macOS Dock-style isotropic magnification + subtle upward lift around `rect`.
/// When `draw_shadow` is true, renders a soft two-layer elevation shadow beneath the lifted control.
pub(super) fn with_dock_lift(
    surf: &LayeredSurface,
    rect: D2D_RECT_F,
    weight: f32,
    radius: f32,
    max_lift: f32,
    draw_shadow: bool,
    f: impl FnOnce(),
) {
    if weight <= 0.005 {
        f();
        return;
    }
    let rw = (rect.right - rect.left).max(1.0);
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5;
    // Cap horizontal growth to <= 2.5px/side so wide capsules never collide with neighbors.
    let scale = 1.0 + (0.11_f32.min(5.0 / rw.max(20.0))) * weight;
    let dy = -max_lift * weight;

    if draw_shadow && weight > 0.06 {
        let is_light = theme::active().is_light;
        let spread = 1.3 * weight;
        let outer = D2D_RECT_F {
            left: rect.left - spread,
            top: rect.top + 1.1 * weight,
            right: rect.right + spread,
            bottom: rect.bottom + 2.4 * weight,
        };
        let inner = D2D_RECT_F {
            left: rect.left - 0.3 * weight,
            top: rect.top + 0.5 * weight,
            right: rect.right + 0.3 * weight,
            bottom: rect.bottom + 1.3 * weight,
        };
        surf.fill_rounded_rect(
            outer,
            radius + 1.5,
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (if is_light { 0.08 } else { 0.14 }) * weight,
            },
        );
        surf.fill_rounded_rect(
            inner,
            radius + 0.5,
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (if is_light { 0.11 } else { 0.18 }) * weight,
            },
        );
    }

    let prev = surf.get_transform();
    let item_m = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: cx * (1.0 - scale),
        M32: cy * (1.0 - scale) + dy,
    };
    let composed = Matrix3x2 {
        M11: item_m.M11 * prev.M11 + item_m.M12 * prev.M21,
        M12: item_m.M11 * prev.M12 + item_m.M12 * prev.M22,
        M21: item_m.M21 * prev.M11 + item_m.M22 * prev.M21,
        M22: item_m.M21 * prev.M12 + item_m.M22 * prev.M22,
        M31: item_m.M31 * prev.M11 + item_m.M32 * prev.M21 + prev.M31,
        M32: item_m.M31 * prev.M12 + item_m.M32 * prev.M22 + prev.M32,
    };
    surf.set_transform(composed);
    f();
    if draw_shadow && weight > 0.12 && !theme::active().liquid_glass {
        surf.stroke_rounded_rect(
            rect,
            radius,
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14 * weight,
            },
            1.0,
            None,
        );
    }
    surf.set_transform(prev);
}

/// Centered vertical (top, bottom) coordinates within a bar of logical height `bar_h`.
/// At `bar_h = 32.0`, this matches the original pixel layout exactly.
pub fn vband(bar_h: f32, box_h: f32) -> (f32, f32) {
    let top = ((bar_h - box_h) * 0.5).max(1.0);
    let bottom = (top + box_h).min(bar_h - 1.0);
    (top, bottom)
}

pub fn render(ctx: &D2DContext, state: &AppState, bw: &mut BarWindow) {
    let th = theme::active();
    let lang = state.lang();
    let s = strings(lang);
    let w = bw.surface.width as f32;
    let (bar_height, bar_offset_y) = state.bar_metrics();
    let h = bar_height as f32;
    let bar_x = bw.monitor.left;
    let bar_y = bw.monitor.top + ((bar_offset_y as f32) * bw.monitor.scale()).round() as i32;
    let prev_hits = std::mem::take(&mut bw.hits);
    bw.tray_scroll_rect = None;
    bw.ws_scroll_rect = None;
    bw.vol_scroll_rect = None;
    bw.viz_rect = None;

    let hover = bw.hover_pt;

    // Snapshot state briefly so we never hold locks during Direct2D drawing
    let wm = state.wm.read().ok().map(|g| g.clone()).unwrap_or_default();
    let sys = state
        .sysinfo
        .read()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();
    let audio_def = state
        .audio
        .read()
        .ok()
        .and_then(|a| a.default_playback().cloned());
    let media = state
        .media
        .read()
        .ok()
        .map(|m| m.clone())
        .unwrap_or_default();
    let bt_on = state.control.read().ok().and_then(|c| c.bluetooth);
    let caffeine_on = state.control.read().ok().is_some_and(|c| c.caffeine);
    let tray_items = state
        .tray
        .read()
        .ok()
        .map(|t| t.clone())
        .unwrap_or_default();
    let viz_bars = state.get_viz_bars();

    // Prune unused tray bitmaps
    let valid_keys: Vec<&str> = tray_items.iter().map(|t| t.id_key.as_str()).collect();
    bw.prune_tray_bmps(&valid_keys);

    // Pre-upload tray bitmaps
    let tray_bmps: Vec<_> = tray_items
        .iter()
        .map(|it| {
            bw.get_or_upload_tray_bmp(&it.id_key, it.image_hash, it.width, it.height, &it.bgra)
        })
        .collect();

    let gl_mon = wm
        .find_monitor_idx(&bw.monitor.device_name, bw.monitor.left, bw.monitor.top)
        .map(|idx| &wm.monitors[idx]);

    let st = local_systemtime();
    let date_str = format!(
        "{:02}:{:02} · {} {:02}/{:02}",
        st.wHour,
        st.wMinute,
        i18n::dow_short(lang, st.wDayOfWeek),
        st.wDay,
        st.wMonth
    );

    // ---- Measure CENTER island width ----
    let pad_x = 10.0f32;
    let gap = 6.0f32;
    let date_w = 14.0 + 5.0 + ctx.measure_text(&date_str, FontKind::Regular12) + 8.0;
    let viz_w = 8.0 * 3.0 + 7.0 * 2.0;
    let media_label = media.display_label();
    let has_media = !media_label.is_empty();
    let media_title_max = if w <= 1440.0 { 140.0 } else { 190.0 };
    let media_full_w = if has_media {
        ctx.measure_text(&media_label, FontKind::Small11)
    } else {
        0.0
    };
    let media_title_w = media_full_w.min(media_title_max);
    let media_marquee_overflows = has_media && media_full_w > media_title_w + 0.5;
    if bw.media_marquee_title != media_label {
        bw.media_marquee_title = media_label.clone();
        bw.media_marquee_px = 0.0;
    }
    bw.media_full_w = media_full_w;
    bw.media_marquee_overflows = media_marquee_overflows;
    if !media_marquee_overflows || bw.media_marquee_px >= media_full_w + 32.0 {
        bw.media_marquee_px = 0.0;
    }
    let media_w = if has_media {
        (if media.can_prev { 20.0 } else { 0.0 })
            + 20.0
            + media_title_w
            + 6.0
            + (if media.can_next { 20.0 } else { 0.0 })
    } else {
        0.0
    };
    let center_w = pad_x * 2.0
        + date_w
        + gap
        + 1.0
        + gap
        + viz_w
        + if has_media {
            gap + 1.0 + gap + media_w
        } else {
            0.0
        };
    let center_x = ((w - center_w) * 0.5).round();
    let center_rect = D2D_RECT_F {
        left: center_x,
        top: 0.0,
        right: center_x + center_w,
        bottom: h,
    };

    // ---- Measure RIGHT island width ----
    let max_tray_strip = if w <= 1440.0 { 160.0 } else { 240.0 };
    let vol_text = audio_def
        .as_ref()
        .map(|d| {
            if d.is_muted {
                "Mute".to_string()
            } else {
                format!("{}%", d.volume)
            }
        })
        .unwrap_or_default();
    let vol_w = if audio_def.is_some() {
        16.0 + 4.0 + ctx.measure_text(&vol_text, FontKind::Regular12) + 6.0
    } else {
        0.0
    };
    let ssid_max = if w <= 1440.0 { 72.0 } else { 105.0 };
    let ssid_w = if !sys.net_ssid.is_empty() {
        4.0 + ctx
            .measure_text(&sys.net_ssid, FontKind::Small11)
            .min(ssid_max)
    } else {
        0.0
    };
    let net_w = 16.0 + ssid_w + 4.0;
    let cpu_txt = format!("{}%", sys.cpu_usage.round() as u32);
    let ram_txt = format!("{}%", sys.mem_usage.round() as u32);
    let cpu_w = 14.0 + 4.0 + ctx.measure_text(&cpu_txt, FontKind::Regular12) + 6.0;
    let ram_w = 14.0 + 4.0 + ctx.measure_text(&ram_txt, FontKind::Regular12) + 6.0;
    let bat_txt = format!("{}%", sys.battery_pct);
    let bat_w = if sys.has_battery {
        (if sys.is_charging { 12.0 } else { 0.0 })
            + 16.0
            + 4.0
            + ctx.measure_text(&bat_txt, FontKind::Regular12)
            + 4.0
    } else {
        0.0
    };

    let reduce_motion = crate::surface::system_reduce_motion();
    let tray_count = tray_items.len();
    let tray_content_w = (tray_count as f32) * 24.0;
    let full_tray_strip_w = if tray_count > 0 {
        tray_content_w.min(max_tray_strip)
    } else {
        0.0
    };
    let tray_target_w = if bw.tray_expanded {
        full_tray_strip_w
    } else {
        0.0
    };
    let tray_strip_w = if th.liquid_glass && !reduce_motion {
        bw.tray_anim.set_target(0.0, tray_target_w);
        bw.tray_anim.w.clamp(0.0, full_tray_strip_w)
    } else {
        bw.tray_anim.snap_to(0.0, tray_target_w);
        tray_target_w
    };
    bw.tray_max_scroll_x = (tray_content_w - full_tray_strip_w).max(0.0);
    if bw.tray_scroll_x > bw.tray_max_scroll_x {
        bw.tray_scroll_x = bw.tray_max_scroll_x;
    }
    if bw.tray_scroll_x < 0.0 {
        bw.tray_scroll_x = 0.0;
    }
    let tray_gap_extra = if full_tray_strip_w > 0.0 {
        4.0 * (tray_strip_w / full_tray_strip_w)
    } else {
        0.0
    };
    let tray_block_w = if tray_count > 0 {
        gap + 1.0 + gap + tray_strip_w + tray_gap_extra + 22.0
    } else {
        0.0
    };
    let action_count = if caffeine_on { 5.0 } else { 4.0 };
    let actions_w = gap + 1.0 + gap + action_count * 22.0 + (action_count - 1.0) * 3.0;

    let mut right_w =
        pad_x * 2.0 + vol_w + net_w + cpu_w + ram_w + bat_w + tray_block_w + actions_w + 20.0;
    let max_right_w = (w - center_rect.right - theme::BAR_PAD_X * 2.0 - 4.0).max(200.0);
    if right_w > max_right_w {
        right_w = max_right_w;
    }
    let right_x = w - theme::BAR_PAD_X - right_w;
    let right_rect = D2D_RECT_F {
        left: right_x,
        top: 0.0,
        right: right_x + right_w,
        bottom: h,
    };

    // ---- Measure LEFT island width ----
    let max_left_w = (center_rect.left - theme::BAR_PAD_X - 8.0).max(120.0);
    let max_pills = if w <= 1440.0 { 2usize } else { 3usize };
    let mut left_content_w = 0.0f32;
    let mut ws_widths: Vec<f32> = Vec::new();
    let mut displayed_wins = Vec::new();
    let cfg = state.config_snapshot();
    let show_ws_count = cfg.show_workspace_window_count;
    let show_app_icons = cfg.workspace_app_icons;
    if let Some(m) = gl_mon {
        for ws in &m.workspaces {
            let label = ws.display_name.as_deref().unwrap_or(&ws.name);
            let ww = if ws.monocle_indicator.is_some() {
                (ctx.measure_text(label, FontKind::Semi12)
                    + ws.monocle_indicator
                        .as_deref()
                        .map_or(0.0, |ind| ctx.measure_text(ind, FontKind::Small10) + 4.0)
                    + 14.0)
                    .max(24.0)
            } else {
                (ctx.measure_text(
                    &left::workspace_label(ws, show_ws_count, show_app_icons),
                    FontKind::Semi12,
                ) + 14.0)
                    .max(24.0)
            };
            ws_widths.push(ww);
            left_content_w += ww;
        }
        if !ws_widths.is_empty() {
            left_content_w += (ws_widths.len() - 1) as f32 * 4.0;
        }
        if wm.paused {
            left_content_w += gap + 56.0;
        }
        for (_, disp) in &wm.binding_modes {
            left_content_w +=
                gap + ctx.measure_text(disp.as_deref().unwrap_or("mode"), FontKind::Small11) + 16.0;
        }
        left_content_w += gap + 24.0; // tiling dir button

        if let Some(dws) = m.workspaces.iter().find(|ws| ws.is_displayed) {
            displayed_wins = dws.windows.clone();
        }
    } else {
        let label = "FrostWM...";
        left_content_w = ctx.measure_text(label, FontKind::Small11) + 8.0;
    }

    let visible_count = displayed_wins.len().min(max_pills);
    let extra_count = displayed_wins.len().saturating_sub(max_pills);
    let pill_widths: Vec<f32> = displayed_wins
        .iter()
        .take(visible_count)
        .map(|win| {
            let label = if !win.process_name.is_empty() {
                &win.process_name
            } else {
                &win.title
            };
            (ctx.measure_text(label, FontKind::Small10) + 12.0).clamp(40.0, 112.0)
        })
        .collect();
    if !pill_widths.is_empty() {
        left_content_w += gap + 1.0 + gap;
        left_content_w += pill_widths.iter().sum::<f32>() + (pill_widths.len() - 1) as f32 * 4.0;
        if extra_count > 0 {
            left_content_w += 4.0 + 26.0;
        }
    }
    let left_w = (pad_x * 2.0 + left_content_w).min(max_left_w);
    let left_rect = D2D_RECT_F {
        left: theme::BAR_PAD_X,
        top: 0.0,
        right: theme::BAR_PAD_X + left_w,
        bottom: h,
    };
    bw.island_rects = [left_rect, center_rect, right_rect];
    let dock = if reduce_motion {
        bw.dock_hover.reset();
        DockHover::default()
    } else {
        bw.dock_hover
    };
    let extra_h = (bw.surface.height - bar_height).max(0) as f32;
    let pad_top = bw.bleed_top.clamp(0.0, extra_h);
    let pad_bottom = (extra_h - pad_top).max(0.0);
    let clip_top = -pad_top;
    let clip_bottom = h + pad_bottom;
    let max_lift = 2.2_f32.min(pad_top + 1.5);
    let make_dock = |island_idx: usize| DockCtx {
        dock,
        island_idx,
        max_lift,
        clip_top,
        clip_bottom,
    };

    // ================= DRAW =================
    let bar_is_light = if th.liquid_glass {
        let top_luma = theme::glass_backdrop().map_or(0.25, |b| b.top_luma);
        let next = theme::resolve_surface_is_light(top_luma, bw.last_glass_light);
        bw.last_glass_light = Some(next);
        next
    } else {
        bw.last_glass_light = None;
        false
    };
    theme::with_surface_tone(bar_is_light, || {
        let th = theme::active();
        let surf = &bw.surface;
        surf.set_glass_pointer(if th.liquid_glass {
            bw.glass_pointer.glass_pointer()
        } else {
            None
        });
        surf.set_glass_press(if th.liquid_glass && !reduce_motion {
            bw.press_pulse.sample(std::time::Instant::now())
        } else {
            bw.press_pulse.clear();
            None
        });
        surf.begin();
        if pad_top > 0.0 {
            surf.set_transform(Matrix3x2::translation(0.0, pad_top));
        }

        // Draw 3 floating islands (with subtle ambient under-shadow when hovered)
        let bar_r = theme::bar_radius(h);
        let scale = bw.monitor.scale();
        for (isl_idx, island) in [left_rect, center_rect, right_rect].into_iter().enumerate() {
            let isl_int = dock.island_intensity(isl_idx);
            if isl_int > 0.01 && pad_bottom >= 2.0 {
                let sh_outer = D2D_RECT_F {
                    left: island.left + 1.5,
                    top: island.top + 1.4 * isl_int,
                    right: island.right - 1.5,
                    bottom: island.bottom + 3.4 * isl_int,
                };
                let sh_inner = D2D_RECT_F {
                    left: island.left + 3.0,
                    top: island.top + 0.7 * isl_int,
                    right: island.right - 3.0,
                    bottom: island.bottom + 1.7 * isl_int,
                };
                surf.fill_rounded_rect(
                    sh_outer,
                    bar_r + 1.5,
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if th.is_light { 0.07 } else { 0.13 }) * isl_int,
                    },
                );
                surf.fill_rounded_rect(
                    sh_inner,
                    bar_r + 0.5,
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if th.is_light { 0.09 } else { 0.16 }) * isl_int,
                    },
                );
            }
            let region = if th.liquid_glass {
                ScreenRegion::from_phys_rect(
                    bar_x + (island.left * scale).round() as i32,
                    bar_y + (island.top * scale).round() as i32,
                    bar_x + (island.right * scale).round() as i32,
                    bar_y + (island.bottom * scale).round() as i32,
                    bw.monitor.left,
                    bw.monitor.top,
                    bw.monitor.right,
                    bw.monitor.bottom,
                )
            } else {
                None
            };
            surf.draw_themed_panel(
                island,
                bar_r,
                th.bar_bg,
                th.bar_border,
                GlassKind::Bar,
                region,
            );
        }

        // Smooth liquid hover droplet gliding between controls inside the same island.
        if th.liquid_glass {
            let hovered_hit = hover
                .and_then(|(hx, hy)| crate::ui::hit_test(&prev_hits, hx, hy))
                .filter(|hit| {
                    // Skip controls that already draw dedicated prominent/status glass capsules.
                    match hit.action {
                        crate::ui::HitAction::FocusWorkspace(ref name) => {
                            !gl_mon.is_some_and(|m| {
                                m.workspaces
                                    .iter()
                                    .any(|ws| ws.has_focus && ws.name == *name)
                            })
                        }
                        crate::ui::HitAction::TogglePause
                        | crate::ui::HitAction::DisableBindingMode(_) => false,
                        _ => true,
                    }
                });
            if let Some(hit) = hovered_hit {
                let hr = hit.rect;
                let cx = (hr.left + hr.right) * 0.5;
                let island_id = if cx <= left_rect.right + 2.0 {
                    1
                } else if cx >= right_rect.left - 2.0 {
                    3
                } else {
                    2
                };
                if bw.hover_island != island_id {
                    bw.hover_droplet.clear();
                    bw.hover_island = island_id;
                }
                bw.hover_vband = (hr.top, hr.bottom);
                if reduce_motion {
                    bw.hover_droplet.snap_to(hr.left, hr.right - hr.left);
                } else {
                    bw.hover_droplet.set_target(hr.left, hr.right - hr.left);
                }
            } else {
                bw.hover_droplet.clear();
                bw.hover_island = 0;
            }
            if let Some(dr) = bw
                .hover_droplet
                .render_rect(bw.hover_vband.0, bw.hover_vband.1)
            {
                let isl_idx = (bw.hover_island as usize).saturating_sub(1).min(2);
                let clip_island = match bw.hover_island {
                    1 => left_rect,
                    2 => center_rect,
                    _ => right_rect,
                };
                surf.push_clip(D2D_RECT_F {
                    left: clip_island.left + 3.0,
                    top: clip_top,
                    right: clip_island.right - 3.0,
                    bottom: clip_bottom,
                });
                make_dock(isl_idx).lift(surf, dr, 12.0, true, || {
                    surf.draw_glass_control(dr, 12.0, GlassControlStyle::Hover);
                });
                surf.pop_clip();
            }
        } else {
            bw.hover_droplet.clear();
            bw.hover_island = 0;
        }

        // ---- LEFT ISLAND ----
        left::draw_left(left::LeftParams {
            ctx,
            surf,
            s,
            wm: &wm,
            gl_mon,
            show_ws_count,
            show_app_icons,
            left_rect,
            ws_widths: &ws_widths,
            displayed_wins: &displayed_wins,
            visible_count,
            pill_widths: &pill_widths,
            extra_count,
            pad_x,
            gap,
            h,
            hover,
            dock: make_dock(0),
            hits: &mut bw.hits,
            ws_scroll_rect: &mut bw.ws_scroll_rect,
            ws_droplet: &mut bw.ws_droplet,
        });

        // ---- CENTER ISLAND ----
        center::draw_center(center::CenterParams {
            ctx,
            surf,
            s,
            media: &media,
            center_rect,
            date_str: &date_str,
            date_w,
            viz_bars: &viz_bars,
            viz_w,
            has_media,
            media_label: &media_label,
            media_title_w,
            media_full_w,
            media_marquee_overflows,
            media_marquee_px: bw.media_marquee_px,
            pad_x,
            gap,
            h,
            hover,
            dock: make_dock(1),
            hits: &mut bw.hits,
            viz_rect_out: &mut bw.viz_rect,
        });

        // ---- RIGHT ISLAND ----
        right::draw_right(
            bw,
            right::RightParams {
                ctx,
                lang,
                s,
                sys: &sys,
                audio_def: audio_def.as_ref(),
                bt_on,
                caffeine_on,
                tray_items: &tray_items,
                tray_bmps: &tray_bmps,
                tray_count,
                tray_strip_w,
                vol_text: &vol_text,
                vol_w,
                net_w,
                cpu_txt: &cpu_txt,
                ram_txt: &ram_txt,
                bat_txt: &bat_txt,
                cpu_w,
                ram_w,
                bat_w,
                right_rect,
                pad_x,
                gap,
                h,
                hover,
                dock: make_dock(2),
            },
        );

        bw.surface.set_transform(Matrix3x2::identity());
        let win_y = bw.monitor.top + (((bar_offset_y as f32) - pad_top) * scale).round() as i32;
        let _ = bw.surface.end_and_present(bw.hwnd, bar_x, win_y);
    });
}

/// Fast-path partial repaint for `DIRTY_VIZ`-only ticks: redraws only the 8 equalizer bars
/// inside their cached flat-background rect, skipping all text shaping, RwLock clones, and
/// left/right islands. Returns `false` when a full `render` is required.
pub fn render_viz_only(state: &AppState, bw: &mut BarWindow) -> bool {
    let th = theme::active();
    if th.liquid_glass || bw.dock_hover.is_active() || bw.hover_pt.is_some() {
        return false;
    }
    let Some(vr) = bw.viz_rect else {
        return false;
    };
    let (bar_height, bar_offset_y) = state.bar_metrics();
    let h = bar_height as f32;
    let extra_h = (bw.surface.height - bar_height).max(0) as f32;
    let pad_top = bw.bleed_top.clamp(0.0, extra_h);
    let scale = bw.monitor.scale();
    let bar_x = bw.monitor.left;
    let win_y = bw.monitor.top + (((bar_offset_y as f32) - pad_top) * scale).round() as i32;
    let viz_bars = state.get_viz_bars();

    let surf = &bw.surface;
    surf.begin_partial();
    if pad_top > 0.0 {
        surf.set_transform(Matrix3x2::translation(0.0, pad_top));
    }
    let clip = D2D_RECT_F {
        left: (vr.left - 1.0).max(0.0),
        top: vr.top,
        right: vr.right + 1.0,
        bottom: vr.bottom,
    };
    surf.push_clip(clip);
    surf.clear_clipped_transparent();
    surf.fill_rect(clip, th.bar_bg);
    center::draw_viz_bars(surf, &viz_bars, vr.left, h);
    surf.pop_clip();
    surf.set_transform(Matrix3x2::identity());
    let _ = surf.end_and_present(bw.hwnd, bar_x, win_y);
    true
}
