use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState, PowerOp, SliderKind};

fn popup_hits_push(hits: &mut Vec<HitRect>, rect: D2D_RECT_F, action: HitAction) {
    hits.push(HitRect {
        rect,
        action,
        tooltip: None,
    });
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let s = strings(state.lang());
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let ctrl = state
        .control
        .read()
        .ok()
        .map(|c| c.clone())
        .unwrap_or_default();
    let audio = state
        .audio
        .read()
        .ok()
        .map(|a| a.clone())
        .unwrap_or_default();
    let toast = state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| Instant::now() < m.expires_at)
            .cloned()
    });

    if let Some((_, at)) = popup.confirm_power {
        if at.elapsed() >= Duration::from_secs(4) {
            popup.confirm_power = None;
        }
    }
    let confirm_op = popup.confirm_power.map(|(op, _)| op);

    surf.begin();
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BG);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BORDER, 1.0, None);

    // Header
    surf.draw_text(
        ctx,
        icons::TUNE,
        D2D_RECT_F {
            left: 12.0,
            top: 12.0,
            right: 28.0,
            bottom: 36.0,
        },
        FontKind::Icon15,
        theme::ACCENT_CYAN,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        s.control_title,
        D2D_RECT_F {
            left: 32.0,
            top: 12.0,
            right: w - 46.0,
            bottom: 36.0,
        },
        FontKind::Title13,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    surf.fill_rounded_rect(
        close_r,
        7.0,
        if is_hover(close_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(close_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icons::CLOSE,
        close_r,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: close_r,
        action: HitAction::ClosePopup,
        tooltip: None,
    });
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 43.0,
            right: w - 12.0,
            bottom: 44.0,
        },
        theme::BORDER_SUBTLE,
    );

    let mut y = 52.0f32;
    let cw = w - 24.0;

    // ---- Card 1: Quick Tiles (3x2 + Bluetooth row) ----
    let card1_h = 158.0;
    let card1 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card1_h,
    };
    surf.fill_rounded_rect(card1, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card1, 9.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        s.quick_controls,
        D2D_RECT_F {
            left: 22.0,
            top: y + 7.0,
            right: 22.0 + cw - 20.0,
            bottom: y + 21.0,
        },
        FontKind::Small10Semi,
        theme::TEXT_MUTED,
        TextAlign::Left,
    );

    let tile_gap = 6.0;
    let tile_w = (cw - 20.0 - tile_gap * 2.0) / 3.0;
    let tile_h = 44.0;
    let tiles = [
        (
            if ctrl.dnd {
                icons::BELL_OFF
            } else {
                icons::BELL
            },
            s.dnd,
            ctrl.dnd,
            HitAction::ToggleDnd,
        ),
        (
            if ctrl.dark_mode {
                icons::MOON
            } else {
                icons::SUN
            },
            if ctrl.dark_mode { s.dark } else { s.light },
            ctrl.dark_mode,
            HitAction::ToggleTheme,
        ),
        (icons::CROP, s.screenshot, false, HitAction::Screenshot),
        (
            icons::BELL,
            s.notifications,
            false,
            HitAction::Notifications,
        ),
        (icons::COG, s.settings, false, HitAction::Settings),
        (icons::WIN, s.windows_mode, false, HitAction::SwitchWindows),
    ];

    for (idx, (icon, label, active, action)) in tiles.into_iter().enumerate() {
        let row = idx / 3;
        let col = idx % 3;
        let tx = 22.0 + (col as f32) * (tile_w + tile_gap);
        let ty = y + 24.0 + (row as f32) * (tile_h + tile_gap);
        let tr = D2D_RECT_F {
            left: tx,
            top: ty,
            right: tx + tile_w,
            bottom: ty + tile_h,
        };
        if active {
            surf.fill_gradient_rounded_rect(
                tr,
                8.0,
                theme::rgba(56, 189, 248, 0.30),
                theme::rgba(129, 140, 248, 0.30),
                false,
            );
            surf.stroke_rounded_rect(tr, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
        } else {
            surf.fill_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    theme::CARD_HOVER
                } else {
                    theme::rgba(15, 23, 42, 0.65)
                },
            );
            surf.stroke_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    theme::rgba(125, 207, 255, 0.40)
                } else {
                    theme::BORDER_SUBTLE
                },
                1.0,
                None,
            );
        }
        surf.draw_text(
            ctx,
            icon,
            D2D_RECT_F {
                left: tr.left,
                top: tr.top + 5.0,
                right: tr.right,
                bottom: tr.top + 25.0,
            },
            FontKind::Icon15,
            if active {
                theme::TEXT_BRIGHT
            } else {
                theme::ACCENT_CYAN
            },
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: tr.left,
                top: tr.top + 24.0,
                right: tr.right,
                bottom: tr.bottom - 4.0,
            },
            FontKind::Small10,
            if active {
                theme::TEXT_BRIGHT
            } else {
                theme::TEXT
            },
            TextAlign::Center,
        );
        popup.hits.push(HitRect {
            rect: tr,
            action,
            tooltip: None,
        });
    }

    // Full-width Bluetooth row
    let bt_r = D2D_RECT_F {
        left: 22.0,
        top: y + 24.0 + 2.0 * (tile_h + tile_gap),
        right: 22.0 + cw - 20.0,
        bottom: y + 24.0 + 2.0 * (tile_h + tile_gap) + 28.0,
    };
    let bt_active = ctrl.bluetooth == Some(true);
    if bt_active {
        surf.fill_gradient_rounded_rect(
            bt_r,
            8.0,
            theme::rgba(56, 189, 248, 0.30),
            theme::rgba(129, 140, 248, 0.30),
            false,
        );
        surf.stroke_rounded_rect(bt_r, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
    } else {
        surf.fill_rounded_rect(
            bt_r,
            8.0,
            if is_hover(bt_r) {
                theme::CARD_HOVER
            } else {
                theme::rgba(15, 23, 42, 0.65)
            },
        );
        surf.stroke_rounded_rect(bt_r, 8.0, theme::BORDER_SUBTLE, 1.0, None);
    }
    let bt_label = match ctrl.bluetooth {
        Some(true) => s.bt_status_on,
        Some(false) => s.bt_status_off,
        None => s.bt_label,
    };
    let bt_icon = if ctrl.bluetooth == Some(false) {
        icons::BT_OFF
    } else {
        icons::BT
    };
    surf.draw_text(
        ctx,
        &format!("{bt_icon}  {bt_label}"),
        bt_r,
        FontKind::Small11,
        if bt_active {
            theme::TEXT_BRIGHT
        } else {
            theme::TEXT
        },
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: bt_r,
        action: HitAction::ToggleBluetooth,
        tooltip: None,
    });

    y += card1_h + 8.0;

    // ---- Card 2: Sliders (Brightness, Output Volume, Mic Volume) ----
    let out_dev = audio
        .playback
        .iter()
        .find(|d| d.id == popup.selected_out_id)
        .or_else(|| audio.default_playback());
    let in_dev = audio
        .recording
        .iter()
        .find(|d| d.id == popup.selected_in_id)
        .or_else(|| audio.default_recording());

    let has_bright = ctrl.brightness.is_some();
    let has_out = out_dev.is_some();
    let has_in = in_dev.is_some();
    let mut card2_h = 16.0;
    if has_bright {
        card2_h += 44.0;
    }
    if has_out {
        card2_h += 44.0 + if audio.playback.len() > 1 { 26.0 } else { 0.0 };
    }
    if has_in {
        card2_h += 44.0 + if audio.recording.len() > 1 { 26.0 } else { 0.0 };
    }
    let card2 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card2_h,
    };
    surf.fill_rounded_rect(card2, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card2, 9.0, theme::BORDER_SUBTLE, 1.0, None);

    let mut sy = y + 8.0;
    let draw_slider = |surf: &crate::surface::LayeredSurface,
                       hits: &mut Vec<HitRect>,
                       y_top: f32,
                       label: &str,
                       icon: &str,
                       val: u8,
                       val_text: &str,
                       mute_action: Option<HitAction>,
                       kind: SliderKind| {
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: 22.0,
                top: y_top,
                right: 22.0 + cw - 20.0,
                bottom: y_top + 14.0,
            },
            FontKind::Small10Semi,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
        let row_y = y_top + 16.0;
        let icon_r = D2D_RECT_F {
            left: 22.0,
            top: row_y,
            right: 46.0,
            bottom: row_y + 24.0,
        };
        if let Some(mact) = mute_action {
            surf.fill_rounded_rect(
                icon_r,
                6.0,
                if is_hover(icon_r) {
                    theme::CARD_HOVER
                } else {
                    theme::rgba(15, 23, 42, 0.7)
                },
            );
            surf.stroke_rounded_rect(icon_r, 6.0, theme::BORDER_SUBTLE, 1.0, None);
            popup_hits_push(hits, icon_r, mact);
        }
        surf.draw_text(
            ctx,
            icon,
            icon_r,
            FontKind::Icon13,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );

        let track_r = D2D_RECT_F {
            left: 54.0,
            top: row_y + 9.5,
            right: w - 62.0,
            bottom: row_y + 14.5,
        };
        let hit_track = D2D_RECT_F {
            left: track_r.left - 4.0,
            top: row_y,
            right: track_r.right + 4.0,
            bottom: row_y + 24.0,
        };
        surf.fill_rounded_rect(track_r, 2.5, theme::SLIDER_TRACK);
        let frac = (val as f32 / 100.0).clamp(0.0, 1.0);
        let thumb_x = track_r.left + frac * (track_r.right - track_r.left);
        if thumb_x > track_r.left {
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: track_r.left,
                    top: track_r.top,
                    right: thumb_x,
                    bottom: track_r.bottom,
                },
                2.5,
                theme::ACCENT_SKY,
            );
        }
        let cy = (track_r.top + track_r.bottom) * 0.5;
        surf.fill_circle(thumb_x, cy, 8.5, theme::rgba(125, 207, 255, 0.25));
        surf.fill_circle(thumb_x, cy, 6.0, theme::ACCENT_CYAN);
        surf.stroke_circle(thumb_x, cy, 6.0, theme::SLIDER_THUMB_BORDER, 1.8);

        surf.draw_text(
            ctx,
            val_text,
            D2D_RECT_F {
                left: w - 58.0,
                top: row_y,
                right: w - 20.0,
                bottom: row_y + 24.0,
            },
            FontKind::Small11,
            theme::TEXT_BRIGHT,
            TextAlign::Right,
        );
        popup_hits_push(hits, hit_track, HitAction::Slider(kind, track_r));
    };

    if let Some(b) = ctrl.brightness {
        draw_slider(
            surf,
            &mut popup.hits,
            sy,
            s.brightness_label,
            icons::BRIGHT,
            b,
            &format!("{b}%"),
            None,
            SliderKind::Brightness,
        );
        sy += 44.0;
    }

    let mut out_menu_rect = None;
    if let Some(d) = out_dev {
        let icon = if d.is_muted {
            icons::VOL_OFF
        } else {
            icons::VOL_HIGH
        };
        let vt = if d.is_muted {
            "Mute".to_string()
        } else {
            format!("{}%", d.volume)
        };
        draw_slider(
            surf,
            &mut popup.hits,
            sy,
            s.playback_label,
            icon,
            d.volume,
            &vt,
            Some(HitAction::TogglePlaybackMute),
            SliderKind::PlaybackVol,
        );
        sy += 44.0;
        if audio.playback.len() > 1 {
            let sr = D2D_RECT_F {
                left: 22.0,
                top: sy,
                right: 22.0 + cw - 20.0,
                bottom: sy + 22.0,
            };
            surf.fill_rounded_rect(sr, 6.0, theme::INPUT_BG);
            surf.stroke_rounded_rect(sr, 6.0, theme::BORDER_SUBTLE, 1.0, None);
            let label = format!("{}{}", if d.is_default { "★ " } else { "" }, d.name);
            surf.draw_text(
                ctx,
                &label,
                D2D_RECT_F {
                    left: sr.left + 7.0,
                    top: sr.top,
                    right: sr.right - 22.0,
                    bottom: sr.bottom,
                },
                FontKind::Small10,
                theme::TEXT,
                TextAlign::Left,
            );
            surf.draw_text(
                ctx,
                icons::CHEV_DOWN,
                D2D_RECT_F {
                    left: sr.right - 20.0,
                    top: sr.top,
                    right: sr.right - 4.0,
                    bottom: sr.bottom,
                },
                FontKind::Icon13,
                theme::TEXT_MUTED,
                TextAlign::Center,
            );
            popup.hits.push(HitRect {
                rect: sr,
                action: HitAction::ToggleOutDeviceMenu,
                tooltip: None,
            });
            if popup.show_out_menu {
                out_menu_rect = Some(sr);
            }
            sy += 26.0;
        }
    }

    let mut in_menu_rect = None;
    if let Some(d) = in_dev {
        let icon = if d.is_muted {
            icons::MIC_OFF
        } else {
            icons::MIC
        };
        let vt = if d.is_muted {
            "Mute".to_string()
        } else {
            format!("{}%", d.volume)
        };
        draw_slider(
            surf,
            &mut popup.hits,
            sy,
            s.mic_label,
            icon,
            d.volume,
            &vt,
            Some(HitAction::ToggleRecordingMute),
            SliderKind::RecordingVol,
        );
        sy += 44.0;
        if audio.recording.len() > 1 {
            let sr = D2D_RECT_F {
                left: 22.0,
                top: sy,
                right: 22.0 + cw - 20.0,
                bottom: sy + 22.0,
            };
            surf.fill_rounded_rect(sr, 6.0, theme::INPUT_BG);
            surf.stroke_rounded_rect(sr, 6.0, theme::BORDER_SUBTLE, 1.0, None);
            let label = format!("{}{}", if d.is_default { "★ " } else { "" }, d.name);
            surf.draw_text(
                ctx,
                &label,
                D2D_RECT_F {
                    left: sr.left + 7.0,
                    top: sr.top,
                    right: sr.right - 22.0,
                    bottom: sr.bottom,
                },
                FontKind::Small10,
                theme::TEXT,
                TextAlign::Left,
            );
            surf.draw_text(
                ctx,
                icons::CHEV_DOWN,
                D2D_RECT_F {
                    left: sr.right - 20.0,
                    top: sr.top,
                    right: sr.right - 4.0,
                    bottom: sr.bottom,
                },
                FontKind::Icon13,
                theme::TEXT_MUTED,
                TextAlign::Center,
            );
            popup.hits.push(HitRect {
                rect: sr,
                action: HitAction::ToggleInDeviceMenu,
                tooltip: None,
            });
            if popup.show_in_menu {
                in_menu_rect = Some(sr);
            }
        }
    }

    y += card2_h + 8.0;

    // ---- Card 3: Power Plans ----
    if !ctrl.power_plans.is_empty() {
        let shown_plans: Vec<_> = ctrl.power_plans.iter().take(4).collect();
        let card3_h = 26.0 + (shown_plans.len() as f32) * 30.0;
        let card3 = D2D_RECT_F {
            left: 12.0,
            top: y,
            right: 12.0 + cw,
            bottom: y + card3_h,
        };
        surf.fill_rounded_rect(card3, 9.0, theme::CARD_BG);
        surf.stroke_rounded_rect(card3, 9.0, theme::BORDER_SUBTLE, 1.0, None);
        surf.draw_text(
            ctx,
            s.power_plan_label,
            D2D_RECT_F {
                left: 22.0,
                top: y + 7.0,
                right: 22.0 + cw - 20.0,
                bottom: y + 21.0,
            },
            FontKind::Small10Semi,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
        for (i, plan) in shown_plans.iter().enumerate() {
            let pr = D2D_RECT_F {
                left: 22.0,
                top: y + 24.0 + (i as f32) * 30.0,
                right: 22.0 + cw - 20.0,
                bottom: y + 24.0 + (i as f32) * 30.0 + 26.0,
            };
            if plan.active {
                surf.fill_gradient_rounded_rect(
                    pr,
                    7.0,
                    theme::rgba(56, 189, 248, 0.28),
                    theme::rgba(129, 140, 248, 0.28),
                    false,
                );
                surf.stroke_rounded_rect(pr, 7.0, theme::rgba(125, 207, 255, 0.55), 1.0, None);
            } else {
                surf.fill_rounded_rect(
                    pr,
                    7.0,
                    if is_hover(pr) {
                        theme::CARD_HOVER
                    } else {
                        theme::rgba(15, 23, 42, 0.55)
                    },
                );
                surf.stroke_rounded_rect(pr, 7.0, theme::BORDER_SUBTLE, 1.0, None);
            }
            let icon = if plan.active {
                icons::CHECK_CIRCLE
            } else {
                icons::CIRCLE_O
            };
            surf.draw_text(
                ctx,
                &format!("{icon}  {}", plan.name),
                D2D_RECT_F {
                    left: pr.left + 8.0,
                    top: pr.top,
                    right: pr.right - 8.0,
                    bottom: pr.bottom,
                },
                FontKind::Small11,
                if plan.active {
                    theme::TEXT_BRIGHT
                } else {
                    theme::TEXT
                },
                TextAlign::Left,
            );
            popup.hits.push(HitRect {
                rect: pr,
                action: HitAction::SetPowerPlan(plan.guid.clone()),
                tooltip: None,
            });
        }
        y += card3_h + 8.0;
    }

    // ---- Card 4: Power Buttons (2-click confirm) ----
    let card4_h = 60.0;
    let card4 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card4_h,
    };
    surf.fill_rounded_rect(card4, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card4, 9.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        s.power_section,
        D2D_RECT_F {
            left: 22.0,
            top: y + 7.0,
            right: 22.0 + cw - 20.0,
            bottom: y + 21.0,
        },
        FontKind::Small10Semi,
        theme::TEXT_MUTED,
        TextAlign::Left,
    );

    let pgap = 6.0;
    let pw = (cw - 20.0 - pgap * 3.0) / 4.0;
    let pspecs = [
        (PowerOp::Lock, icons::LOCK, s.lock, false),
        (PowerOp::Sleep, icons::SLEEP, s.sleep, false),
        (PowerOp::Restart, icons::RESTART, s.restart, true),
        (PowerOp::Shutdown, icons::POWER, s.shutdown, true),
    ];
    for (i, (op, icon, label, base_danger)) in pspecs.into_iter().enumerate() {
        let px = 22.0 + (i as f32) * (pw + pgap);
        let pr = D2D_RECT_F {
            left: px,
            top: y + 24.0,
            right: px + pw,
            bottom: y + 51.0,
        };
        let is_conf = confirm_op == Some(op);
        let bg = if is_conf {
            theme::DANGER_CONFIRM_BG
        } else if base_danger {
            theme::DANGER_BG
        } else if is_hover(pr) {
            theme::CARD_HOVER
        } else {
            theme::rgba(15, 23, 42, 0.65)
        };
        let bdr = if is_conf || base_danger {
            theme::DANGER_BORDER
        } else {
            theme::BORDER_SUBTLE
        };
        let col = if is_conf {
            theme::WHITE
        } else if base_danger {
            theme::ACCENT_DANGER
        } else {
            theme::TEXT
        };
        surf.fill_rounded_rect(pr, 7.0, bg);
        surf.stroke_rounded_rect(pr, 7.0, bdr, 1.0, None);
        surf.draw_text(
            ctx,
            &format!("{icon} {}", if is_conf { s.confirm } else { label }),
            pr,
            FontKind::Small10,
            col,
            TextAlign::Center,
        );
        popup.hits.push(HitRect {
            rect: pr,
            action: HitAction::PowerConfirm(op),
            tooltip: None,
        });
    }

    // ---- Dropdown overlays for Audio Device selection ----
    if let Some(anchor) = out_menu_rect {
        let list_h = (audio.playback.len() as f32) * 24.0 + 4.0;
        let mr = D2D_RECT_F {
            left: anchor.left,
            top: anchor.bottom + 2.0,
            right: anchor.right,
            bottom: (anchor.bottom + 2.0 + list_h).min(h - 12.0),
        };
        surf.fill_rounded_rect(mr, 7.0, theme::rgba(9, 13, 22, 0.98));
        surf.stroke_rounded_rect(mr, 7.0, theme::POPUP_BORDER, 1.0, None);
        for (i, d) in audio.playback.iter().enumerate() {
            let ir = D2D_RECT_F {
                left: mr.left + 2.0,
                top: mr.top + 2.0 + (i as f32) * 24.0,
                right: mr.right - 2.0,
                bottom: mr.top + 2.0 + (i as f32) * 24.0 + 22.0,
            };
            if ir.bottom > mr.bottom {
                break;
            }
            if is_hover(ir) {
                surf.fill_rounded_rect(ir, 5.0, theme::CARD_HOVER);
            }
            surf.draw_text(
                ctx,
                &format!("{}{}", if d.is_default { "★ " } else { "" }, d.name),
                D2D_RECT_F {
                    left: ir.left + 6.0,
                    top: ir.top,
                    right: ir.right - 6.0,
                    bottom: ir.bottom,
                },
                FontKind::Small10,
                theme::TEXT_BRIGHT,
                TextAlign::Left,
            );
            popup.hits.push(HitRect {
                rect: ir,
                action: HitAction::SelectPlaybackDevice(d.id.clone()),
                tooltip: None,
            });
        }
    }
    if let Some(anchor) = in_menu_rect {
        let list_h = (audio.recording.len() as f32) * 24.0 + 4.0;
        let mr = D2D_RECT_F {
            left: anchor.left,
            top: anchor.bottom + 2.0,
            right: anchor.right,
            bottom: (anchor.bottom + 2.0 + list_h).min(h - 12.0),
        };
        surf.fill_rounded_rect(mr, 7.0, theme::rgba(9, 13, 22, 0.98));
        surf.stroke_rounded_rect(mr, 7.0, theme::POPUP_BORDER, 1.0, None);
        for (i, d) in audio.recording.iter().enumerate() {
            let ir = D2D_RECT_F {
                left: mr.left + 2.0,
                top: mr.top + 2.0 + (i as f32) * 24.0,
                right: mr.right - 2.0,
                bottom: mr.top + 2.0 + (i as f32) * 24.0 + 22.0,
            };
            if ir.bottom > mr.bottom {
                break;
            }
            if is_hover(ir) {
                surf.fill_rounded_rect(ir, 5.0, theme::CARD_HOVER);
            }
            surf.draw_text(
                ctx,
                &format!("{}{}", if d.is_default { "★ " } else { "" }, d.name),
                D2D_RECT_F {
                    left: ir.left + 6.0,
                    top: ir.top,
                    right: ir.right - 6.0,
                    bottom: ir.bottom,
                },
                FontKind::Small10,
                theme::TEXT_BRIGHT,
                TextAlign::Left,
            );
            popup.hits.push(HitRect {
                rect: ir,
                action: HitAction::SelectRecordingDevice(d.id.clone()),
                tooltip: None,
            });
        }
    }

    // ---- Toast ----
    if let Some(t) = toast {
        let tr = D2D_RECT_F {
            left: 12.0,
            top: h - 38.0,
            right: w - 12.0,
            bottom: h - 12.0,
        };
        surf.fill_rounded_rect(tr, 7.0, theme::rgba(9, 14, 26, 0.96));
        surf.fill_rounded_rect(
            tr,
            7.0,
            if t.is_error {
                theme::TOAST_ERR_BG
            } else {
                theme::TOAST_OK_BG
            },
        );
        surf.stroke_rounded_rect(
            tr,
            7.0,
            if t.is_error {
                theme::DANGER_BORDER
            } else {
                theme::TOAST_OK_BORDER
            },
            1.0,
            None,
        );
        surf.draw_text(
            ctx,
            &t.text,
            D2D_RECT_F {
                left: tr.left + 10.0,
                top: tr.top,
                right: tr.right - 10.0,
                bottom: tr.bottom,
            },
            FontKind::Small11,
            if t.is_error {
                theme::ACCENT_DANGER
            } else {
                theme::ACCENT_TEAL
            },
            TextAlign::Left,
        );
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
