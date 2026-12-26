mod center;
mod left;
mod right;
mod right_widgets;

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{self, strings};
use crate::core::state::AppState;
use crate::core::theme::{self};
use crate::surface::{D2DContext, FontKind};
use crate::ui::{local_systemtime, BarWindow};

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
    bw.hits.clear();
    bw.tray_scroll_rect = None;
    bw.ws_scroll_rect = None;
    bw.vol_scroll_rect = None;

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

    let tray_count = tray_items.len();
    let tray_content_w = (tray_count as f32) * 24.0;
    let tray_strip_w = if bw.tray_expanded && tray_count > 0 {
        tray_content_w.min(max_tray_strip)
    } else {
        0.0
    };
    bw.tray_max_scroll_x = (tray_content_w - tray_strip_w).max(0.0);
    if bw.tray_scroll_x > bw.tray_max_scroll_x {
        bw.tray_scroll_x = bw.tray_max_scroll_x;
    }
    if bw.tray_scroll_x < 0.0 {
        bw.tray_scroll_x = 0.0;
    }
    let tray_block_w = if tray_count > 0 {
        gap + 1.0
            + gap
            + (if tray_strip_w > 0.0 {
                tray_strip_w + 4.0
            } else {
                0.0
            })
            + 22.0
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

    // ================= DRAW =================
    let surf = &bw.surface;
    surf.begin();

    // Draw 3 floating islands
    for island in [left_rect, center_rect, right_rect] {
        surf.fill_rounded_rect(island, theme::BAR_RADIUS, th.bar_bg);
        surf.stroke_rounded_rect(island, theme::BAR_RADIUS, th.bar_border, 1.0, None);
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
        hits: &mut bw.hits,
        ws_scroll_rect: &mut bw.ws_scroll_rect,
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
        hits: &mut bw.hits,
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
        },
    );

    let _ = bw.surface.end_and_present(bw.hwnd, bar_x, bar_y);
}
