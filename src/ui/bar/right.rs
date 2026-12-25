use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use crate::core::i18n::{format_tray_tip, Lang, Strings};
use crate::core::state::{AudioDevice, NetworkKind, SysInfoState, TrayItem};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{BarWindow, HitAction, HitRect, PopupKind};

pub(super) struct RightParams<'a> {
    pub ctx: &'a D2DContext,
    pub lang: Lang,
    pub s: &'static Strings,
    pub sys: &'a SysInfoState,
    pub audio_def: Option<&'a AudioDevice>,
    pub bt_on: Option<bool>,
    pub tray_items: &'a [TrayItem],
    pub tray_bmps: &'a [Option<ID2D1Bitmap>],
    pub tray_count: usize,
    pub tray_strip_w: f32,
    pub vol_text: &'a str,
    pub vol_w: f32,
    pub net_w: f32,
    pub cpu_txt: &'a str,
    pub ram_txt: &'a str,
    pub bat_txt: &'a str,
    pub cpu_w: f32,
    pub ram_w: f32,
    pub bat_w: f32,
    pub right_rect: D2D_RECT_F,
    pub pad_x: f32,
    pub gap: f32,
    pub h: f32,
    pub hover: Option<(f32, f32)>,
}

pub(super) fn draw_right(bw: &mut BarWindow, p: RightParams<'_>) {
    let RightParams {
        ctx,
        lang,
        s,
        sys,
        audio_def,
        bt_on,
        tray_items,
        tray_bmps,
        tray_count,
        tray_strip_w,
        vol_text,
        vol_w,
        net_w,
        cpu_txt,
        ram_txt,
        bat_txt,
        cpu_w,
        ram_w,
        bat_w,
        right_rect,
        pad_x,
        gap,
        h,
        hover,
    } = p;
    let surf = &bw.surface;
    let (v26_t, v26_b) = super::vband(h, 26.0);
    let (v24_t, v24_b) = super::vband(h, 24.0);
    let (v22_t, v22_b) = super::vband(h, 22.0);
    let (v16_t, v16_b) = super::vband(h, 16.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));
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
            bat_txt,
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
        ram_txt,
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
        cpu_txt,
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
            vol_text,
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
}
