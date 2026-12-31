use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use super::{right_widgets, DockCtx};
use crate::core::i18n::{format_tray_tip, Lang, Strings};
use crate::core::state::{AudioDevice, SysInfoState, TrayItem};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{BarWindow, HitAction, HitRect, PopupKind};

pub(super) struct RightParams<'a> {
    pub ctx: &'a D2DContext,
    pub lang: Lang,
    pub s: &'static Strings,
    pub sys: &'a SysInfoState,
    pub audio_def: Option<&'a AudioDevice>,
    pub mic_muted: bool,
    pub bt_on: Option<bool>,
    pub bt_devices: &'a [crate::core::state::BluetoothDevice],
    pub caffeine_on: bool,
    pub tray_items: &'a [TrayItem],
    pub tray_bmps: &'a [Option<ID2D1Bitmap>],
    pub tray_count: usize,
    pub tray_strip_w: f32,
    pub tray_gap_extra: f32,
    pub show_tray: bool,
    pub show_actions: bool,
    pub status_w: f32,
    pub vol_text: &'a str,
    pub vol_w: f32,
    pub net_w: f32,
    pub cpu_txt: &'a str,
    pub ram_txt: &'a str,
    pub gpu_txt: &'a str,
    pub bt_bat_txt: &'a str,
    pub bat_txt: &'a str,
    pub cpu_w: f32,
    pub ram_w: f32,
    pub gpu_w: f32,
    pub bt_bat_w: f32,
    pub bat_w: f32,
    pub right_rect: D2D_RECT_F,
    pub pad_x: f32,
    pub gap: f32,
    pub h: f32,
    pub hover: Option<(f32, f32)>,
    pub dock: DockCtx,
}

pub(super) fn draw_right(bw: &mut BarWindow, p: RightParams<'_>) {
    let RightParams {
        ctx,
        lang,
        s,
        sys,
        audio_def,
        mic_muted,
        bt_on,
        bt_devices,
        caffeine_on,
        tray_items,
        tray_bmps,
        tray_count,
        tray_strip_w,
        tray_gap_extra,
        show_tray,
        show_actions,
        status_w,
        vol_text,
        vol_w,
        net_w,
        cpu_txt,
        ram_txt,
        gpu_txt,
        bt_bat_txt,
        bat_txt,
        cpu_w,
        ram_w,
        gpu_w,
        bt_bat_w,
        bat_w,
        right_rect,
        pad_x,
        gap,
        h,
        hover,
        dock,
    } = p;
    let th = theme::active();
    if right_rect.right <= right_rect.left {
        return;
    }
    let surf = &bw.surface;
    let (v26_t, v26_b) = super::vband(h, 26.0);
    let (v24_t, v24_b) = super::vband(h, 24.0);
    let (v22_t, v22_b) = super::vband(h, 22.0);
    let (v16_t, v16_b) = super::vband(h, 16.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let hits_start = bw.hits.len();
    let clip_l = right_rect.left + 4.0;
    let clip_r = right_rect.right - 4.0;
    surf.push_clip(D2D_RECT_F {
        left: clip_l,
        top: dock.clip_top,
        right: clip_r,
        bottom: dock.clip_bottom,
    });
    // Lay out right-to-left from right edge so action buttons are always visible
    let mut rx = right_rect.right - pad_x;
    let mut has_prev_group = false;

    // Action buttons: Bell, Control, Wallpapers, Bluetooth, and Caffeine when active
    if show_actions {
        let mut action_specs = vec![
            (
                icons::BELL,
                HitAction::Notifications,
                th.text,
                s.notif_tip.to_string(),
            ),
            (
                icons::TUNE,
                HitAction::OpenPopup(PopupKind::Control),
                th.text,
                s.control_tip.to_string(),
            ),
            (
                icons::IMG,
                HitAction::OpenPopup(PopupKind::Wallpapers),
                th.text,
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
                    Some(true) => th.accent_cyan,
                    Some(false) => th.text_muted,
                    None => th.text,
                },
                match bt_on {
                    Some(true) => s.bt_on_tip.to_string(),
                    Some(false) => s.bt_off_tip.to_string(),
                    None => s.bt_toggle_tip.to_string(),
                },
            ),
        ];
        if caffeine_on {
            action_specs.push((
                icons::COFFEE,
                HitAction::ToggleCaffeine,
                th.accent_cyan,
                s.caffeine_tip.to_string(),
            ));
        }
        if sys.mic_in_use || mic_muted {
            action_specs.push((
                if mic_muted {
                    icons::MIC_OFF
                } else {
                    icons::MIC
                },
                HitAction::PrivacyMicInfo,
                if mic_muted {
                    th.accent_danger
                } else {
                    th.accent_warn
                },
                crate::core::i18n::format_mic_bar_tooltip(
                    lang,
                    sys.mic_in_use,
                    mic_muted,
                    &sys.mic_apps,
                ),
            ));
        }
        if sys.cam_in_use {
            action_specs.push((
                icons::APP_VIDEO,
                HitAction::PrivacyCamInfo,
                th.accent_danger,
                crate::core::i18n::format_privacy_tooltip(lang, true, &sys.cam_apps),
            ));
        }

        for (icon, action, col, tip) in action_specs {
            rx -= 22.0;
            let ar = D2D_RECT_F {
                left: rx,
                top: v22_t,
                right: rx + 22.0,
                bottom: v22_b,
            };
            let hov = is_hover(ar);
            let privacy_dot = match action {
                HitAction::PrivacyMicInfo if sys.mic_in_use => Some(if mic_muted {
                    th.accent_danger
                } else {
                    th.accent_warn
                }),
                HitAction::PrivacyCamInfo => Some(th.accent_danger),
                _ => None,
            };
            dock.lift(surf, ar, 6.0, !th.liquid_glass && hov, || {
                if !th.liquid_glass && hov {
                    surf.fill_rounded_rect(ar, 6.0, th.ws_hover_bg);
                    surf.stroke_rounded_rect(ar, 6.0, th.ws_hover_border, 1.0, None);
                }
                surf.draw_text(
                    ctx,
                    icon,
                    ar,
                    FontKind::Icon13,
                    if hov { th.accent_cyan } else { col },
                    TextAlign::Center,
                );
                if let Some(dot_col) = privacy_dot {
                    surf.fill_rounded_rect(
                        D2D_RECT_F {
                            left: ar.right - 5.5,
                            top: ar.top + 2.0,
                            right: ar.right - 1.5,
                            bottom: ar.top + 6.0,
                        },
                        2.0,
                        dot_col,
                    );
                }
            });
            bw.hits.push(HitRect {
                rect: ar,
                action,
                tooltip: Some(tip),
            });
            rx -= 3.0;
        }
        rx += 3.0;
        has_prev_group = true;
    }

    // Systray toggle + expanded scrollable strip
    if show_tray {
        if has_prev_group {
            rx -= gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: rx - 1.0,
                    top: v14_t,
                    right: rx,
                    bottom: v14_b,
                },
                th.divider,
            );
            rx -= 1.0 + gap;
        }
        rx -= 22.0;
        let tr = D2D_RECT_F {
            left: rx,
            top: v22_t,
            right: rx + 22.0,
            bottom: v22_b,
        };
        let tr_hov = is_hover(tr);
        dock.lift(surf, tr, 6.0, !th.liquid_glass && tr_hov, || {
            if !th.liquid_glass && tr_hov {
                surf.fill_rounded_rect(tr, 6.0, th.ws_hover_bg);
                surf.stroke_rounded_rect(tr, 6.0, th.ws_hover_border, 1.0, None);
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
                th.text,
                TextAlign::Center,
            );
        });
        bw.hits.push(HitRect {
            rect: tr,
            action: HitAction::ToggleTray,
            tooltip: Some(if bw.tray_expanded {
                s.tray_collapse_tip.into()
            } else {
                format_tray_tip(lang, tray_count)
            }),
        });

        if tray_strip_w > 1.0 {
            let strip_right = rx - tray_gap_extra;
            let strip_left = strip_right - tray_strip_w;
            let strip_rect = D2D_RECT_F {
                left: strip_left,
                top: v26_t,
                right: strip_right,
                bottom: v26_b,
            };
            bw.tray_scroll_rect = Some(strip_rect);
            surf.push_clip(D2D_RECT_F {
                left: strip_left,
                top: dock.clip_top,
                right: strip_right,
                bottom: dock.clip_bottom,
            });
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
                let ir_hov = is_hover(ir);
                dock.lift(surf, ir, 5.0, !th.liquid_glass && ir_hov, || {
                    if !th.liquid_glass && ir_hov {
                        surf.fill_rounded_rect(ir, 5.0, th.ws_hover_bg);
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
                });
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
        has_prev_group = true;
    }

    if status_w > 0.0 {
        if has_prev_group {
            rx -= gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: rx - 1.0,
                    top: v14_t,
                    right: rx,
                    bottom: v14_b,
                },
                th.divider,
            );
            rx -= 1.0 + gap;
        }

        let mut drew_status = false;
        if bat_w > 0.0 {
            rx = right_widgets::draw_battery(
                bw, ctx, lang, sys, bat_txt, bat_w, rx, v24_t, v24_b, dock,
            );
            drew_status = true;
        }
        if bt_bat_w > 0.0 {
            if drew_status {
                rx -= 4.0;
            }
            rx = right_widgets::draw_bt_battery(
                bw, ctx, bt_devices, bt_bat_txt, bt_bat_w, rx, v24_t, v24_b, &is_hover, dock,
            );
            drew_status = true;
        }
        if gpu_w > 0.0 {
            if drew_status {
                rx -= 4.0;
            }
            rx = right_widgets::draw_gpu(
                bw, ctx, s, sys, gpu_txt, gpu_w, rx, v24_t, v24_b, &is_hover, dock,
            );
            drew_status = true;
        }
        if ram_w > 0.0 {
            if drew_status {
                rx -= 4.0;
            }
            rx = right_widgets::draw_ram(
                bw, ctx, sys, ram_txt, ram_w, rx, v24_t, v24_b, &is_hover, dock,
            );
            drew_status = true;
        }
        if cpu_w > 0.0 {
            if drew_status {
                rx -= 4.0;
            }
            rx = right_widgets::draw_cpu(
                bw, ctx, s, sys, cpu_txt, cpu_w, rx, v24_t, v24_b, &is_hover, dock,
            );
            drew_status = true;
        }
        if net_w > 0.0 {
            if drew_status {
                rx -= 4.0;
            }
            rx = right_widgets::draw_network(bw, ctx, lang, sys, net_w, rx, v24_t, v24_b, dock);
            drew_status = true;
        }
        if vol_w > 0.0 {
            if let Some(dev) = audio_def {
                if drew_status {
                    rx -= 4.0;
                }
                right_widgets::draw_volume(
                    bw, ctx, s, dev, vol_text, vol_w, rx, v24_t, v24_b, &is_hover, dock,
                );
            }
        }
    }

    bw.surface.pop_clip();
    super::clip_hits_x(&mut bw.hits, hits_start, clip_l, clip_r);
    bw.tray_scroll_rect = bw
        .tray_scroll_rect
        .and_then(|r| super::clip_rect_x(r, clip_l, clip_r));
    bw.vol_scroll_rect = bw
        .vol_scroll_rect
        .and_then(|r| super::clip_rect_x(r, clip_l, clip_r));
}
