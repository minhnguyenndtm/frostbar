use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::left;
use crate::core::state::{AudioDevice, MediaState, SysInfoState, WmMonitor, WmState, WmWindow};
use crate::core::theme;
use crate::surface::{D2DContext, FontKind};
use crate::ui::BarWindow;

pub(super) struct CenterMeasure {
    pub date_w: f32,
    pub viz_w: f32,
    pub media_label: String,
    pub has_media: bool,
    pub media_full_w: f32,
    pub media_title_w: f32,
    pub media_marquee_overflows: bool,
    pub rect: D2D_RECT_F,
}

pub(super) struct RightMeasure {
    pub vol_text: String,
    pub vol_w: f32,
    pub net_w: f32,
    pub cpu_txt: String,
    pub ram_txt: String,
    pub bat_txt: String,
    pub cpu_w: f32,
    pub ram_w: f32,
    pub bat_w: f32,
    pub tray_strip_w: f32,
    pub rect: D2D_RECT_F,
}

pub(super) const APP_ICON_W: f32 = 26.0;
pub(super) const APP_ICON_GAP: f32 = 4.0;
pub(super) const APP_EXTRA_W: f32 = 26.0;

pub(super) struct LeftMeasure {
    pub ws_widths: Vec<f32>,
    pub displayed_wins: Vec<WmWindow>,
    pub visible_count: usize,
    pub extra_count: usize,
    pub rect: D2D_RECT_F,
}

/// Computes `(visible_count, extra_count)` for uniform app icon slots within `avail_w`,
/// reserving space for the `+N` overflow badge only when not all windows fit.
pub(super) fn fit_app_icon_count(total: usize, avail_w: f32) -> (usize, usize) {
    if total == 0 || avail_w <= 0.0 {
        return (0, 0);
    }
    let full_w = total as f32 * APP_ICON_W + (total - 1) as f32 * APP_ICON_GAP;
    if full_w <= avail_w + 0.5 {
        return (total, 0);
    }
    if avail_w < APP_EXTRA_W {
        return (0, 0);
    }
    let rem = avail_w - (APP_ICON_GAP + APP_EXTRA_W);
    let fit = if rem >= APP_ICON_W {
        1 + ((rem - APP_ICON_W) / (APP_ICON_W + APP_ICON_GAP)).floor() as usize
    } else {
        0
    };
    let visible = fit.min(total.saturating_sub(1));
    (visible, total - visible)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_center(
    ctx: &D2DContext,
    bw: &mut BarWindow,
    media: &MediaState,
    date_str: &str,
    w: f32,
    h: f32,
    pad_x: f32,
    gap: f32,
) -> CenterMeasure {
    let date_w = 14.0 + 5.0 + ctx.measure_text(date_str, FontKind::Regular12) + 8.0;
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
    CenterMeasure {
        date_w,
        viz_w,
        media_label,
        has_media,
        media_full_w,
        media_title_w,
        media_marquee_overflows,
        rect: D2D_RECT_F {
            left: center_x,
            top: 0.0,
            right: center_x + center_w,
            bottom: h,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_right(
    ctx: &D2DContext,
    bw: &mut BarWindow,
    sys: &SysInfoState,
    audio_def: Option<&AudioDevice>,
    tray_count: usize,
    caffeine_on: bool,
    liquid_glass: bool,
    reduce_motion: bool,
    center_right: f32,
    w: f32,
    h: f32,
    pad_x: f32,
    gap: f32,
) -> RightMeasure {
    let max_tray_strip = if w <= 1440.0 { 160.0 } else { 240.0 };
    let vol_text = audio_def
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
    let tray_strip_w = if liquid_glass && !reduce_motion {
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
    let max_right_w = (w - center_right - theme::BAR_PAD_X * 2.0 - 4.0).max(200.0);
    if right_w > max_right_w {
        right_w = max_right_w;
    }
    let right_x = w - theme::BAR_PAD_X - right_w;
    RightMeasure {
        vol_text,
        vol_w,
        net_w,
        cpu_txt,
        ram_txt,
        bat_txt,
        cpu_w,
        ram_w,
        bat_w,
        tray_strip_w,
        rect: D2D_RECT_F {
            left: right_x,
            top: 0.0,
            right: right_x + right_w,
            bottom: h,
        },
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn measure_left(
    ctx: &D2DContext,
    wm: &WmState,
    gl_mon: Option<&WmMonitor>,
    show_ws_count: bool,
    show_app_icons: bool,
    center_left: f32,
    h: f32,
    pad_x: f32,
    gap: f32,
) -> LeftMeasure {
    let max_left_w = (center_left - theme::BAR_PAD_X - 8.0).max(120.0);
    let mut left_content_w = 0.0f32;
    let mut ws_widths: Vec<f32> = Vec::new();
    let mut displayed_wins = Vec::new();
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

    let divider_w = gap + 1.0 + gap;
    let avail_icons_w = (max_left_w - pad_x * 2.0 - left_content_w - divider_w).max(0.0);
    let (visible_count, extra_count) = fit_app_icon_count(displayed_wins.len(), avail_icons_w);
    if visible_count > 0 || extra_count > 0 {
        left_content_w += divider_w;
        if visible_count > 0 {
            left_content_w +=
                visible_count as f32 * APP_ICON_W + (visible_count - 1) as f32 * APP_ICON_GAP;
            if extra_count > 0 {
                left_content_w += APP_ICON_GAP + APP_EXTRA_W;
            }
        } else {
            left_content_w += APP_EXTRA_W;
        }
    }
    let left_w = (pad_x * 2.0 + left_content_w).min(max_left_w);
    LeftMeasure {
        ws_widths,
        displayed_wins,
        visible_count,
        extra_count,
        rect: D2D_RECT_F {
            left: theme::BAR_PAD_X,
            top: 0.0,
            right: theme::BAR_PAD_X + left_w,
            bottom: h,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_app_icon_count_fills_available_space_and_reserves_overflow_badge() {
        assert_eq!(fit_app_icon_count(0, 300.0), (0, 0));
        assert_eq!(fit_app_icon_count(1, 26.0), (1, 0));
        assert_eq!(fit_app_icon_count(1, 25.0), (0, 0));
        // 5 icons = 5*26 + 4*4 = 146px -> all fit in 150px
        assert_eq!(fit_app_icon_count(5, 150.0), (5, 0));
        // 5 icons in 140px -> reserve 4+26=30px -> 110px fits 3 icons (3*26+2*4=86) + badge (+2)
        assert_eq!(fit_app_icon_count(5, 140.0), (3, 2));
        // Very tight space (30px) fits only the +N badge
        assert_eq!(fit_app_icon_count(5, 30.0), (0, 5));
    }
}
