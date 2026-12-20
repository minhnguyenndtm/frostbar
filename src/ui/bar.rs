use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::i18n::{self, format_tray_tip, strings};
use crate::state::{AppState, NetworkKind};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::theme::{self, icons};
use crate::ui::{local_systemtime, BarWindow, HitAction, HitRect, PopupKind};

/// Centered vertical (top, bottom) coordinates within a bar of logical height `bar_h`.
/// At `bar_h = 32.0`, this matches the original pixel layout exactly.
pub fn vband(bar_h: f32, box_h: f32) -> (f32, f32) {
    let top = ((bar_h - box_h) * 0.5).max(1.0);
    let bottom = (top + box_h).min(bar_h - 1.0);
    (top, bottom)
}

pub fn render(ctx: &D2DContext, state: &AppState, bw: &mut BarWindow) {
    let lang = state.lang;
    let s = strings(lang);
    let w = bw.surface.width as f32;
    let h = state.config.bar_height as f32;
    let bar_x = bw.monitor.left;
    let bar_y =
        bw.monitor.top + ((state.config.bar_offset_y as f32) * bw.monitor.scale()).round() as i32;
    let (v26_t, v26_b) = vband(h, 26.0);
    let (v24_t, v24_b) = vband(h, 24.0);
    let (v22_t, v22_b) = vband(h, 22.0);
    let (v20_t, v20_b) = vband(h, 20.0);
    let (v16_t, v16_b) = vband(h, 16.0);
    let (v14_t, v14_b) = vband(h, 14.0);

    bw.hits.clear();
    bw.tray_scroll_rect = None;
    bw.ws_scroll_rect = None;
    bw.vol_scroll_rect = None;

    let hover = bw.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    // Snapshot state briefly so we never hold locks during Direct2D drawing
    let glaze = state
        .glaze
        .read()
        .ok()
        .map(|g| g.clone())
        .unwrap_or_default();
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

    let gl_mon = glaze
        .find_monitor_idx(&bw.monitor.device_name, bw.monitor.left, bw.monitor.top)
        .map(|idx| &glaze.monitors[idx]);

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
    let has_media = !media.title.is_empty();
    let media_title_max = if w <= 1440.0 { 110.0 } else { 155.0 };
    let media_title_w = if has_media {
        ctx.measure_text(&media.title, FontKind::Small11)
            .min(media_title_max)
    } else {
        0.0
    };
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
    let actions_w = gap + 1.0 + gap + 4.0 * 22.0 + 3.0 * 3.0;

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
    if let Some(m) = gl_mon {
        for ws in &m.workspaces {
            let label = ws.display_name.as_deref().unwrap_or(&ws.name);
            let ww = (ctx.measure_text(label, FontKind::Semi12) + 14.0).max(24.0);
            ws_widths.push(ww);
            left_content_w += ww;
        }
        if !ws_widths.is_empty() {
            left_content_w += (ws_widths.len() - 1) as f32 * 4.0;
        }
        if glaze.paused {
            left_content_w += gap + 56.0;
        }
        for (_, disp) in &glaze.binding_modes {
            left_content_w +=
                gap + ctx.measure_text(disp.as_deref().unwrap_or("mode"), FontKind::Small11) + 16.0;
        }
        left_content_w += gap + 24.0; // tiling dir button

        if let Some(dws) = m.workspaces.iter().find(|ws| ws.is_displayed) {
            displayed_wins = dws.windows.clone();
        }
    } else {
        let label = if state.config.wm_mode == crate::config::WmMode::Builtin {
            "FrostWM..."
        } else {
            "GlazeWM..."
        };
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
        surf.fill_rounded_rect(island, theme::BAR_RADIUS, theme::BAR_BG);
        surf.stroke_rounded_rect(island, theme::BAR_RADIUS, theme::BAR_BORDER, 1.0, None);
    }

    // ---- LEFT ISLAND ----
    surf.push_clip(D2D_RECT_F {
        left: left_rect.left + 4.0,
        top: 0.0,
        right: left_rect.right - 4.0,
        bottom: h,
    });
    let mut lx = left_rect.left + pad_x;
    if let Some(m) = gl_mon {
        let ws_start = lx;
        for (i, ws) in m.workspaces.iter().enumerate() {
            let ww = ws_widths[i];
            let r = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + ww,
                bottom: v22_b,
            };
            let is_prev = !ws.has_focus
                && glaze
                    .prev_workspace
                    .as_deref()
                    .is_some_and(|p| p == ws.name);
            let hovered = is_hover(r);

            if ws.has_focus {
                surf.fill_gradient_rounded_rect(
                    r,
                    6.0,
                    theme::WS_FOCUSED_A,
                    theme::WS_FOCUSED_B,
                    false,
                );
                surf.stroke_rounded_rect(r, 6.0, theme::WS_FOCUSED_BORDER, 1.0, None);
            } else if hovered {
                surf.fill_rounded_rect(r, 6.0, theme::WS_HOVER_BG);
            } else if ws.is_displayed {
                surf.fill_rounded_rect(r, 6.0, theme::WS_DISPLAYED_BG);
            }
            if is_prev {
                surf.stroke_rounded_rect(
                    r,
                    6.0,
                    theme::WS_PREV_BORDER,
                    1.0,
                    Some(&ctx.dashed_stroke),
                );
                surf.fill_circle(r.right - 4.0, r.top + 4.0, 2.0, theme::WS_PREV_DOT);
            }

            let label = ws.display_name.as_deref().unwrap_or(&ws.name);
            let col = if ws.has_focus {
                theme::TEXT_BRIGHT
            } else if ws.is_displayed || is_prev || hovered {
                theme::TEXT
            } else {
                theme::TEXT_MUTED
            };
            surf.draw_text(
                ctx,
                label,
                r,
                if ws.has_focus {
                    FontKind::Semi12
                } else {
                    FontKind::Regular12
                },
                col,
                TextAlign::Center,
            );
            bw.hits.push(HitRect {
                rect: r,
                action: HitAction::FocusWorkspace(ws.name.clone()),
                tooltip: is_prev.then(|| s.ws_prev_tip.into()),
            });
            lx += ww + 4.0;
        }
        if !m.workspaces.is_empty() {
            lx -= 4.0;
            bw.ws_scroll_rect = Some(D2D_RECT_F {
                left: ws_start,
                top: 0.0,
                right: lx,
                bottom: h,
            });
        }

        if glaze.paused {
            lx += gap;
            let pr = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + 56.0,
                bottom: v22_b,
            };
            surf.fill_rounded_rect(pr, 6.0, theme::PAUSED_BG);
            surf.stroke_rounded_rect(pr, 6.0, theme::PAUSED_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                "PAUSED",
                pr,
                FontKind::Small10Semi,
                theme::ACCENT_WARN,
                TextAlign::Center,
            );
            bw.hits.push(HitRect {
                rect: pr,
                action: HitAction::TogglePause,
                tooltip: Some(s.wm_resume_tip.into()),
            });
            lx += 56.0;
        }

        for (name, disp) in &glaze.binding_modes {
            lx += gap;
            let label = disp.as_deref().unwrap_or(name.as_str());
            let bw_w = ctx.measure_text(label, FontKind::Small11) + 14.0;
            let br = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + bw_w,
                bottom: v22_b,
            };
            surf.fill_rounded_rect(br, 6.0, theme::BINDING_BG);
            surf.stroke_rounded_rect(br, 6.0, theme::BINDING_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                label,
                br,
                FontKind::Small11,
                theme::TEXT_BRIGHT,
                TextAlign::Center,
            );
            bw.hits.push(HitRect {
                rect: br,
                action: HitAction::DisableBindingMode(name.clone()),
                tooltip: Some(s.mode_exit_tip.into()),
            });
            lx += bw_w;
        }

        lx += gap;
        let dr = D2D_RECT_F {
            left: lx,
            top: v22_t,
            right: lx + 24.0,
            bottom: v22_b,
        };
        surf.fill_rounded_rect(
            dr,
            6.0,
            if is_hover(dr) {
                theme::rgba(125, 207, 255, 0.22)
            } else {
                theme::BTN_ICON_BG
            },
        );
        surf.stroke_rounded_rect(dr, 6.0, theme::BTN_ICON_BORDER, 1.0, None);
        let dir_icon = if glaze.tiling_direction == "horizontal" {
            icons::SWAP_H
        } else {
            icons::SWAP_V
        };
        surf.draw_text(
            ctx,
            dir_icon,
            dr,
            FontKind::Icon13,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
        bw.hits.push(HitRect {
            rect: dr,
            action: HitAction::ToggleTilingDir,
            tooltip: Some(s.tiling_toggle_tip.into()),
        });
        lx += 24.0;

        if !pill_widths.is_empty() {
            lx += gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: lx,
                    top: v14_t,
                    right: lx + 1.0,
                    bottom: v14_b,
                },
                theme::DIVIDER,
            );
            lx += 1.0 + gap;

            for (idx, win) in displayed_wins.iter().take(visible_count).enumerate() {
                let pw = pill_widths[idx];
                let pr = D2D_RECT_F {
                    left: lx,
                    top: v20_t,
                    right: lx + pw,
                    bottom: v20_b,
                };
                if win.has_focus {
                    surf.fill_rounded_rect(pr, 5.0, theme::PILL_FOCUSED_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::PILL_FOCUSED_BORDER, 1.0, None);
                } else if is_hover(pr) {
                    surf.fill_rounded_rect(pr, 5.0, theme::WS_HOVER_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::WS_HOVER_BORDER, 1.0, None);
                } else {
                    surf.fill_rounded_rect(pr, 5.0, theme::PILL_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::PILL_BORDER, 1.0, None);
                }
                let label = if !win.process_name.is_empty() {
                    &win.process_name
                } else {
                    &win.title
                };
                surf.draw_text(
                    ctx,
                    label,
                    D2D_RECT_F {
                        left: pr.left + 6.0,
                        top: pr.top,
                        right: pr.right - 6.0,
                        bottom: pr.bottom,
                    },
                    FontKind::Small10,
                    if win.has_focus {
                        theme::TEXT_BRIGHT
                    } else {
                        theme::TEXT_MUTED
                    },
                    TextAlign::Center,
                );
                let tip = if !win.title.is_empty() {
                    win.title.clone()
                } else {
                    win.process_name.clone()
                };
                bw.hits.push(HitRect {
                    rect: pr,
                    action: HitAction::FocusWindow(win.id.clone()),
                    tooltip: Some(tip),
                });
                lx += pw + 4.0;
            }
            if extra_count > 0 {
                let er = D2D_RECT_F {
                    left: lx,
                    top: v20_t,
                    right: lx + 26.0,
                    bottom: v20_b,
                };
                surf.fill_rounded_rect(
                    er,
                    5.0,
                    if is_hover(er) {
                        theme::WS_HOVER_BG
                    } else {
                        theme::PILL_BG
                    },
                );
                surf.stroke_rounded_rect(er, 5.0, theme::PILL_BORDER, 1.0, None);
                surf.draw_text(
                    ctx,
                    &format!("+{extra_count}"),
                    er,
                    FontKind::Small10,
                    theme::ACCENT_CYAN,
                    TextAlign::Center,
                );
                bw.hits.push(HitRect {
                    rect: er,
                    action: HitAction::OpenPopup(PopupKind::System),
                    tooltip: Some(s.more_windows_tip.into()),
                });
            }
        }
    } else {
        let label = if state.config.wm_mode == crate::config::WmMode::Builtin {
            "FrostWM..."
        } else {
            "GlazeWM..."
        };
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: lx,
                top: 0.0,
                right: left_rect.right - pad_x,
                bottom: h,
            },
            FontKind::Small11,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
    }
    surf.pop_clip();

    // ---- CENTER ISLAND ----
    let mut cx = center_rect.left + pad_x;
    let date_r = D2D_RECT_F {
        left: cx,
        top: v24_t,
        right: cx + date_w,
        bottom: v24_b,
    };
    if is_hover(date_r) {
        surf.fill_rounded_rect(date_r, 6.0, theme::WS_HOVER_BG);
    }
    surf.draw_text(
        ctx,
        icons::CLOCK,
        D2D_RECT_F {
            left: date_r.left + 3.0,
            top: date_r.top,
            right: date_r.left + 17.0,
            bottom: date_r.bottom,
        },
        FontKind::Icon13,
        theme::ACCENT_CYAN,
        TextAlign::Center,
    );
    surf.draw_text(
        ctx,
        &date_str,
        D2D_RECT_F {
            left: date_r.left + 21.0,
            top: date_r.top,
            right: date_r.right - 3.0,
            bottom: date_r.bottom,
        },
        FontKind::Regular12,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    bw.hits.push(HitRect {
        rect: date_r,
        action: HitAction::OpenPopup(PopupKind::Calendar),
        tooltip: Some(s.open_calendar_tip.into()),
    });
    cx += date_w + gap;

    surf.fill_rect(
        D2D_RECT_F {
            left: cx,
            top: v14_t,
            right: cx + 1.0,
            bottom: v14_b,
        },
        theme::DIVIDER,
    );
    cx += 1.0 + gap;

    // 8 Cava-style visualizer bars
    for (i, &lvl) in viz_bars.iter().enumerate() {
        let bh = ((lvl as f32 / 9.0) * 14.0).max(2.0);
        let bx = cx + (i as f32) * 5.0;
        let by = (h - bh) * 0.5;
        let br = D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + 3.0,
            bottom: by + bh,
        };
        let col = if lvl >= 7 {
            theme::ACCENT_CYAN
        } else if lvl >= 4 {
            theme::ACCENT_SKY
        } else {
            theme::rgba(56, 189, 248, 0.72)
        };
        surf.fill_rounded_rect(br, 1.5, col);
    }
    cx += viz_w;

    if has_media {
        cx += gap;
        surf.fill_rect(
            D2D_RECT_F {
                left: cx,
                top: v14_t,
                right: cx + 1.0,
                bottom: v14_b,
            },
            theme::DIVIDER,
        );
        cx += 1.0 + gap;

        if media.can_prev {
            let pr = D2D_RECT_F {
                left: cx,
                top: v20_t,
                right: cx + 20.0,
                bottom: v20_b,
            };
            if is_hover(pr) {
                surf.fill_rounded_rect(pr, 5.0, theme::WS_HOVER_BG);
            }
            surf.draw_text(
                ctx,
                icons::PREV,
                pr,
                FontKind::Icon13,
                theme::ACCENT_CYAN,
                TextAlign::Center,
            );
            bw.hits.push(HitRect {
                rect: pr,
                action: HitAction::MediaPrev,
                tooltip: Some(s.media_prev_tip.into()),
            });
            cx += 20.0;
        }
        let play_r = D2D_RECT_F {
            left: cx,
            top: v20_t,
            right: cx + 20.0,
            bottom: v20_b,
        };
        if is_hover(play_r) {
            surf.fill_rounded_rect(play_r, 5.0, theme::WS_HOVER_BG);
        }
        surf.draw_text(
            ctx,
            if media.is_playing {
                icons::PAUSE
            } else {
                icons::PLAY
            },
            play_r,
            FontKind::Icon13,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
        bw.hits.push(HitRect {
            rect: play_r,
            action: HitAction::MediaToggle,
            tooltip: Some(
                if media.is_playing {
                    s.media_pause_tip
                } else {
                    s.media_play_tip
                }
                .into(),
            ),
        });
        cx += 20.0;

        let title_r = D2D_RECT_F {
            left: cx + 2.0,
            top: v24_t,
            right: cx + media_title_w + 4.0,
            bottom: v24_b,
        };
        surf.draw_text(
            ctx,
            &media.title,
            title_r,
            FontKind::Small11,
            theme::TEXT,
            TextAlign::Left,
        );
        cx += media_title_w + 6.0;

        if media.can_next {
            let nr = D2D_RECT_F {
                left: cx,
                top: v20_t,
                right: cx + 20.0,
                bottom: v20_b,
            };
            if is_hover(nr) {
                surf.fill_rounded_rect(nr, 5.0, theme::WS_HOVER_BG);
            }
            surf.draw_text(
                ctx,
                icons::NEXT,
                nr,
                FontKind::Icon13,
                theme::ACCENT_CYAN,
                TextAlign::Center,
            );
            bw.hits.push(HitRect {
                rect: nr,
                action: HitAction::MediaNext,
                tooltip: Some(s.media_next_tip.into()),
            });
        }
    }

    // ---- RIGHT ISLAND ----
    surf.push_clip(D2D_RECT_F {
        left: right_rect.left + 4.0,
        top: 0.0,
        right: right_rect.right - 4.0,
        bottom: h,
    });
    // Lay out right-to-left from right edge so action buttons are always visible
    let mut rx = right_rect.right - pad_x;

    // 4 Action buttons: Bell, Control, Wallpapers, Bluetooth
    let action_specs = [
        (
            icons::BELL,
            HitAction::Notifications,
            theme::TEXT,
            s.notif_tip.to_string(),
        ),
        (
            icons::TUNE,
            HitAction::OpenPopup(PopupKind::Control),
            theme::TEXT,
            s.control_tip.to_string(),
        ),
        (
            icons::IMG,
            HitAction::OpenPopup(PopupKind::Wallpapers),
            theme::TEXT,
            s.wallpapers_tip.to_string(),
        ),
        (
            if bt_on == Some(false) {
                icons::BT_OFF
            } else {
                icons::BT
            },
            HitAction::ToggleBluetooth,
            match bt_on {
                Some(true) => theme::ACCENT_CYAN,
                Some(false) => theme::TEXT_MUTED,
                None => theme::TEXT,
            },
            match bt_on {
                Some(true) => s.bt_on_tip.to_string(),
                Some(false) => s.bt_off_tip.to_string(),
                None => s.bt_toggle_tip.to_string(),
            },
        ),
    ];

    for (icon, action, col, tip) in action_specs {
        rx -= 22.0;
        let ar = D2D_RECT_F {
            left: rx,
            top: v22_t,
            right: rx + 22.0,
            bottom: v22_b,
        };
        let hov = is_hover(ar);
        if hov {
            surf.fill_rounded_rect(ar, 6.0, theme::WS_HOVER_BG);
            surf.stroke_rounded_rect(ar, 6.0, theme::WS_HOVER_BORDER, 1.0, None);
        }
        surf.draw_text(
            ctx,
            icon,
            ar,
            FontKind::Icon13,
            if hov { theme::ACCENT_CYAN } else { col },
            TextAlign::Center,
        );
        bw.hits.push(HitRect {
            rect: ar,
            action,
            tooltip: Some(tip),
        });
        rx -= 3.0;
    }
    rx += 3.0 - gap;
    surf.fill_rect(
        D2D_RECT_F {
            left: rx - 1.0,
            top: v14_t,
            right: rx,
            bottom: v14_b,
        },
        theme::DIVIDER,
    );
    rx -= 1.0 + gap;

    // Systray toggle + expanded scrollable strip
    if tray_count > 0 {
        rx -= 22.0;
        let tr = D2D_RECT_F {
            left: rx,
            top: v22_t,
            right: rx + 22.0,
            bottom: v22_b,
        };
        if is_hover(tr) {
            surf.fill_rounded_rect(tr, 6.0, theme::WS_HOVER_BG);
            surf.stroke_rounded_rect(tr, 6.0, theme::WS_HOVER_BORDER, 1.0, None);
        }
        surf.draw_text(
            ctx,
            if bw.tray_expanded {
                icons::CHEV_R
            } else {
                icons::CHEV_L
            },
            tr,
            FontKind::Icon13,
            theme::TEXT,
            TextAlign::Center,
        );
        bw.hits.push(HitRect {
            rect: tr,
            action: HitAction::ToggleTray,
            tooltip: Some(if bw.tray_expanded {
                s.tray_collapse_tip.into()
            } else {
                format_tray_tip(lang, tray_count)
            }),
        });

        if bw.tray_expanded && tray_strip_w > 0.0 {
            let strip_right = rx - 4.0;
            let strip_left = strip_right - tray_strip_w;
            let strip_rect = D2D_RECT_F {
                left: strip_left,
                top: v26_t,
                right: strip_right,
                bottom: v26_b,
            };
            bw.tray_scroll_rect = Some(strip_rect);
            surf.push_clip(strip_rect);
            for (i, it) in tray_items.iter().enumerate() {
                let ix = strip_left + (i as f32) * 24.0 - bw.tray_scroll_x;
                if ix + 24.0 < strip_left || ix > strip_right {
                    continue;
                }
                let ir = D2D_RECT_F {
                    left: ix + 1.0,
                    top: v22_t,
                    right: ix + 23.0,
                    bottom: v22_b,
                };
                if is_hover(ir) {
                    surf.fill_rounded_rect(ir, 5.0, theme::WS_HOVER_BG);
                }
                if let Some(bmp) = &tray_bmps[i] {
                    surf.draw_bitmap(
                        bmp,
                        D2D_RECT_F {
                            left: ix + 4.0,
                            top: v16_t,
                            right: ix + 20.0,
                            bottom: v16_b,
                        },
                    );
                }
                // Clamp hit rect to visible strip
                let hit_r = D2D_RECT_F {
                    left: ir.left.max(strip_left),
                    top: ir.top,
                    right: ir.right.min(strip_right),
                    bottom: ir.bottom,
                };
                if hit_r.right > hit_r.left {
                    bw.hits.push(HitRect {
                        rect: hit_r,
                        action: HitAction::TrayClick(it.id.clone()),
                        tooltip: if !it.tooltip.is_empty() {
                            Some(it.tooltip.clone())
                        } else {
                            Some(s.app_fallback.into())
                        },
                    });
                }
            }
            surf.pop_clip();
            rx = strip_left;
        }

        rx -= gap;
        surf.fill_rect(
            D2D_RECT_F {
                left: rx - 1.0,
                top: v14_t,
                right: rx,
                bottom: v14_b,
            },
            theme::DIVIDER,
        );
        rx -= 1.0 + gap;
    }

    // Battery
    if sys.has_battery {
        rx -= bat_w;
        let br = D2D_RECT_F {
            left: rx,
            top: v24_t,
            right: rx + bat_w,
            bottom: v24_b,
        };
        let bat_col = if sys.is_charging {
            theme::ACCENT_TEAL
        } else if sys.battery_pct <= 25 {
            theme::ACCENT_DANGER
        } else {
            theme::TEXT
        };
        let mut bx = br.left + 2.0;
        if sys.is_charging {
            surf.draw_text(
                ctx,
                icons::BOLT,
                D2D_RECT_F {
                    left: bx,
                    top: br.top,
                    right: bx + 11.0,
                    bottom: br.bottom,
                },
                FontKind::Icon13,
                theme::ACCENT_TEAL,
                TextAlign::Center,
            );
            bx += 12.0;
        }
        let bicon = if sys.battery_pct > 90 {
            icons::BAT_4
        } else if sys.battery_pct > 70 {
            icons::BAT_3
        } else if sys.battery_pct > 40 {
            icons::BAT_2
        } else if sys.battery_pct > 20 {
            icons::BAT_1
        } else {
            icons::BAT_0
        };
        surf.draw_text(
            ctx,
            bicon,
            D2D_RECT_F {
                left: bx,
                top: br.top,
                right: bx + 15.0,
                bottom: br.bottom,
            },
            FontKind::Icon13,
            bat_col,
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            &bat_txt,
            D2D_RECT_F {
                left: bx + 18.0,
                top: br.top,
                right: br.right,
                bottom: br.bottom,
            },
            FontKind::Regular12,
            bat_col,
            TextAlign::Left,
        );
        rx -= 4.0;
    }

    // RAM
    rx -= ram_w;
    let ram_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + ram_w,
        bottom: v24_b,
    };
    if is_hover(ram_r) {
        surf.fill_rounded_rect(ram_r, 6.0, theme::WS_HOVER_BG);
    }
    let ram_col = if sys.mem_usage > 85.0 {
        theme::ACCENT_DANGER
    } else {
        theme::TEXT
    };
    surf.draw_text(
        ctx,
        icons::RAM,
        D2D_RECT_F {
            left: ram_r.left + 2.0,
            top: ram_r.top,
            right: ram_r.left + 16.0,
            bottom: ram_r.bottom,
        },
        FontKind::Icon13,
        if sys.mem_usage > 85.0 {
            theme::ACCENT_DANGER
        } else {
            theme::ACCENT_INDIGO
        },
        TextAlign::Center,
    );
    surf.draw_text(
        ctx,
        &ram_txt,
        D2D_RECT_F {
            left: ram_r.left + 19.0,
            top: ram_r.top,
            right: ram_r.right - 2.0,
            bottom: ram_r.bottom,
        },
        FontKind::Regular12,
        ram_col,
        TextAlign::Left,
    );
    bw.hits.push(HitRect {
        rect: ram_r,
        action: HitAction::OpenPopup(PopupKind::System),
        tooltip: Some(format!(
            "RAM {:.1}/{:.1} GB",
            sys.mem_used_gb, sys.mem_total_gb
        )),
    });
    rx -= 4.0;

    // CPU
    rx -= cpu_w;
    let cpu_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + cpu_w,
        bottom: v24_b,
    };
    if is_hover(cpu_r) {
        surf.fill_rounded_rect(cpu_r, 6.0, theme::WS_HOVER_BG);
    }
    let cpu_col = if sys.cpu_usage > 85.0 {
        theme::ACCENT_DANGER
    } else {
        theme::TEXT
    };
    surf.draw_text(
        ctx,
        icons::CPU,
        D2D_RECT_F {
            left: cpu_r.left + 2.0,
            top: cpu_r.top,
            right: cpu_r.left + 16.0,
            bottom: cpu_r.bottom,
        },
        FontKind::Icon13,
        if sys.cpu_usage > 85.0 {
            theme::ACCENT_DANGER
        } else {
            theme::ACCENT_CYAN
        },
        TextAlign::Center,
    );
    surf.draw_text(
        ctx,
        &cpu_txt,
        D2D_RECT_F {
            left: cpu_r.left + 19.0,
            top: cpu_r.top,
            right: cpu_r.right - 2.0,
            bottom: cpu_r.bottom,
        },
        FontKind::Regular12,
        cpu_col,
        TextAlign::Left,
    );
    bw.hits.push(HitRect {
        rect: cpu_r,
        action: HitAction::OpenPopup(PopupKind::System),
        tooltip: Some(s.cpu_tip.into()),
    });
    rx -= 4.0;

    // Network
    rx -= net_w;
    let net_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + net_w,
        bottom: v24_b,
    };
    let nicon = match sys.net_kind {
        NetworkKind::Ethernet => icons::ETHERNET,
        NetworkKind::Vpn => icons::VPN,
        NetworkKind::Wifi => match sys.wifi_signal {
            80..=100 => icons::WIFI_4,
            65..=79 => icons::WIFI_3,
            40..=64 => icons::WIFI_2,
            25..=39 => icons::WIFI_1,
            _ => icons::WIFI_0,
        },
        NetworkKind::Offline => icons::WIFI_OFF,
    };
    surf.draw_text(
        ctx,
        nicon,
        D2D_RECT_F {
            left: net_r.left + 2.0,
            top: net_r.top,
            right: net_r.left + 17.0,
            bottom: net_r.bottom,
        },
        FontKind::Icon13,
        if sys.net_kind == NetworkKind::Offline {
            theme::TEXT_MUTED
        } else {
            theme::ACCENT_CYAN
        },
        TextAlign::Center,
    );
    if !sys.net_ssid.is_empty() {
        surf.draw_text(
            ctx,
            &sys.net_ssid,
            D2D_RECT_F {
                left: net_r.left + 20.0,
                top: net_r.top,
                right: net_r.right - 2.0,
                bottom: net_r.bottom,
            },
            FontKind::Small11,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
    }
    rx -= 4.0;

    // Volume
    if let Some(dev) = audio_def {
        rx -= vol_w;
        let vr = D2D_RECT_F {
            left: rx,
            top: v24_t,
            right: rx + vol_w,
            bottom: v24_b,
        };
        if is_hover(vr) {
            surf.fill_rounded_rect(vr, 6.0, theme::WS_HOVER_BG);
        }
        let vicon = if dev.is_muted || dev.volume == 0 {
            icons::VOL_OFF
        } else if dev.volume < 35 {
            icons::VOL_LOW
        } else if dev.volume < 70 {
            icons::VOL_MED
        } else {
            icons::VOL_HIGH
        };
        let vcol = if dev.is_muted {
            theme::TEXT_MUTED
        } else {
            theme::TEXT
        };
        surf.draw_text(
            ctx,
            vicon,
            D2D_RECT_F {
                left: vr.left + 2.0,
                top: vr.top,
                right: vr.left + 17.0,
                bottom: vr.bottom,
            },
            FontKind::Icon13,
            if dev.is_muted {
                theme::TEXT_MUTED
            } else {
                theme::ACCENT_CYAN
            },
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            &vol_text,
            D2D_RECT_F {
                left: vr.left + 20.0,
                top: vr.top,
                right: vr.right - 2.0,
                bottom: vr.bottom,
            },
            FontKind::Regular12,
            vcol,
            TextAlign::Left,
        );
        bw.vol_scroll_rect = Some(vr);
        bw.hits.push(HitRect {
            rect: vr,
            action: HitAction::TogglePlaybackMute,
            tooltip: Some(s.vol_tip.into()),
        });
    }

    surf.pop_clip();

    let _ = surf.end_and_present(bw.hwnd, bar_x, bar_y);
}
