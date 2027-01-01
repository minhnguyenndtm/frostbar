use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::DockCtx;
use crate::core::i18n::{format_battery_tooltip, format_net_tooltip, Lang, Strings};
use crate::core::state::{AudioDevice, NetworkKind, SysInfoState};
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, TextAlign};
use crate::ui::{BarWindow, HitAction, HitRect, PopupKind};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_battery(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    lang: Lang,
    sys: &SysInfoState,
    bat_txt: &str,
    bat_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
    if !sys.has_battery {
        return rx;
    }
    rx -= bat_w;
    let br = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + bat_w,
        bottom: v24_b,
    };
    let bat_col = if sys.is_charging {
        th.accent_teal
    } else if sys.battery_pct <= 25 {
        th.accent_danger
    } else {
        th.text
    };
    let surf = &bw.surface;
    dock.lift(surf, br, 6.0, false, || {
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
                th.accent_teal,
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
    });
    bw.hits.push(HitRect {
        rect: br,
        action: HitAction::BatteryInfo,
        tooltip: Some(format_battery_tooltip(
            lang,
            sys.battery_pct,
            sys.is_charging,
            sys.battery_secs_left,
        )),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_ram(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    sys: &SysInfoState,
    ram_txt: &str,
    ram_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
    rx -= ram_w;
    let ram_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + ram_w,
        bottom: v24_b,
    };
    let hov = is_hover(ram_r);
    let ram_col = if sys.mem_usage > 85.0 {
        th.accent_danger
    } else {
        th.text
    };
    let surf = &bw.surface;
    dock.lift(surf, ram_r, 6.0, !th.liquid_glass && hov, || {
        if !th.liquid_glass && hov {
            surf.fill_rounded_rect(ram_r, 6.0, th.ws_hover_bg);
        }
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
                th.accent_danger
            } else {
                th.accent_indigo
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
    });
    bw.hits.push(HitRect {
        rect: ram_r,
        action: HitAction::OpenPopup(PopupKind::System),
        tooltip: Some(format!(
            "RAM {:.1}/{:.1} GB",
            sys.mem_used_gb, sys.mem_total_gb
        )),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_gpu(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    s: &Strings,
    sys: &SysInfoState,
    gpu_txt: &str,
    gpu_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
    let Some(g) = sys.gpus.first() else {
        return rx;
    };
    rx -= gpu_w;
    let gpu_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + gpu_w,
        bottom: v24_b,
    };
    let hov = is_hover(gpu_r);
    let hot = g.load_pct > 85 || g.temp_c.is_some_and(|t| t >= 85);
    let gpu_col = if hot { th.accent_danger } else { th.text };
    let surf = &bw.surface;
    dock.lift(surf, gpu_r, 6.0, !th.liquid_glass && hov, || {
        if !th.liquid_glass && hov {
            surf.fill_rounded_rect(gpu_r, 6.0, th.ws_hover_bg);
        }
        surf.draw_text(
            ctx,
            icons::GPU,
            D2D_RECT_F {
                left: gpu_r.left + 2.0,
                top: gpu_r.top,
                right: gpu_r.left + 16.0,
                bottom: gpu_r.bottom,
            },
            FontKind::Icon13,
            if hot {
                th.accent_danger
            } else {
                th.accent_teal
            },
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            gpu_txt,
            D2D_RECT_F {
                left: gpu_r.left + 19.0,
                top: gpu_r.top,
                right: gpu_r.right - 2.0,
                bottom: gpu_r.bottom,
            },
            FontKind::Regular12,
            gpu_col,
            TextAlign::Left,
        );
    });
    let vram = crate::services::gpu::format_vram_pair(g.vram_used_bytes, g.vram_total_bytes);
    let tip = match g.temp_c {
        Some(t) => format!("{} · {}% · {} · {}°C", g.name, g.load_pct, vram, t),
        None => format!("{} · {}% · {} ({})", g.name, g.load_pct, vram, s.gpu_tip),
    };
    bw.hits.push(HitRect {
        rect: gpu_r,
        action: HitAction::OpenPopup(PopupKind::System),
        tooltip: Some(tip),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_bt_battery(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    bt_devices: &[crate::core::state::BluetoothDevice],
    bt_bat_txt: &str,
    bt_bat_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
    let Some(dev) = bt_devices.iter().find(|d| d.battery.is_some()) else {
        return rx;
    };
    rx -= bt_bat_w;
    let br = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + bt_bat_w,
        bottom: v24_b,
    };
    let hov = is_hover(br);
    let col = if dev.is_low_battery() {
        th.accent_danger
    } else {
        th.text
    };
    let surf = &bw.surface;
    dock.lift(surf, br, 6.0, !th.liquid_glass && hov, || {
        if !th.liquid_glass && hov {
            surf.fill_rounded_rect(br, 6.0, th.ws_hover_bg);
        }
        surf.draw_text(
            ctx,
            icons::bt_device_icon(dev.kind),
            D2D_RECT_F {
                left: br.left + 2.0,
                top: br.top,
                right: br.left + 16.0,
                bottom: br.bottom,
            },
            FontKind::Icon13,
            if dev.is_low_battery() {
                th.accent_danger
            } else {
                th.accent_cyan
            },
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            bt_bat_txt,
            D2D_RECT_F {
                left: br.left + 19.0,
                top: br.top,
                right: br.right - 2.0,
                bottom: br.bottom,
            },
            FontKind::Regular12,
            col,
            TextAlign::Left,
        );
    });
    let tip = bt_devices
        .iter()
        .filter_map(|d| d.battery.map(|p| format!("{} · {p}%", d.name)))
        .collect::<Vec<_>>()
        .join(" · ");
    bw.hits.push(HitRect {
        rect: br,
        action: HitAction::OpenPopup(PopupKind::Control),
        tooltip: Some(tip),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_cpu(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    s: &Strings,
    sys: &SysInfoState,
    cpu_txt: &str,
    cpu_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
    rx -= cpu_w;
    let cpu_r = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + cpu_w,
        bottom: v24_b,
    };
    let hov = is_hover(cpu_r);
    let cpu_col = if sys.cpu_usage > 85.0 {
        th.accent_danger
    } else {
        th.text
    };
    let surf = &bw.surface;
    dock.lift(surf, cpu_r, 6.0, !th.liquid_glass && hov, || {
        if !th.liquid_glass && hov {
            surf.fill_rounded_rect(cpu_r, 6.0, th.ws_hover_bg);
        }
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
                th.accent_danger
            } else {
                th.accent_cyan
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
    });
    bw.hits.push(HitRect {
        rect: cpu_r,
        action: HitAction::OpenPopup(PopupKind::System),
        tooltip: Some(s.cpu_tip.into()),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_network(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    lang: Lang,
    sys: &SysInfoState,
    net_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    dock: DockCtx,
) -> f32 {
    let th = theme::active();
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
        NetworkKind::Wifi => match crate::services::sysinfo::wifi_signal_bucket(sys.wifi_signal) {
            4 => icons::WIFI_4,
            3 => icons::WIFI_3,
            2 => icons::WIFI_2,
            1 => icons::WIFI_1,
            _ => icons::WIFI_0,
        },
        NetworkKind::Offline => icons::WIFI_OFF,
    };
    let surf = &bw.surface;
    dock.lift(surf, net_r, 6.0, false, || {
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
                th.text_muted
            } else {
                th.accent_cyan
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
                th.text_muted,
                TextAlign::Left,
            );
        }
    });
    bw.hits.push(HitRect {
        rect: net_r,
        action: HitAction::NetworkInfo,
        tooltip: Some(format_net_tooltip(
            lang,
            sys.net_kind,
            &sys.net_ssid,
            sys.wifi_signal,
            sys.net_rx_bps,
            sys.net_tx_bps,
        )),
    });
    rx
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_volume(
    bw: &mut BarWindow,
    ctx: &D2DContext,
    s: &Strings,
    dev: &AudioDevice,
    vol_text: &str,
    vol_w: f32,
    mut rx: f32,
    v24_t: f32,
    v24_b: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    dock: DockCtx,
) {
    let th = theme::active();
    rx -= vol_w;
    let vr = D2D_RECT_F {
        left: rx,
        top: v24_t,
        right: rx + vol_w,
        bottom: v24_b,
    };
    let hov = is_hover(vr);
    let vicon = if dev.is_muted || dev.volume == 0 {
        icons::VOL_OFF
    } else if dev.volume < 35 {
        icons::VOL_LOW
    } else if dev.volume < 70 {
        icons::VOL_MED
    } else {
        icons::VOL_HIGH
    };
    let vcol = if dev.is_muted { th.text_muted } else { th.text };
    let surf = &bw.surface;
    dock.lift(surf, vr, 6.0, !th.liquid_glass && hov, || {
        if !th.liquid_glass && hov {
            surf.fill_rounded_rect(vr, 6.0, th.ws_hover_bg);
        }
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
                th.text_muted
            } else {
                th.accent_cyan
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
    });
    bw.vol_scroll_rect = Some(vr);
    bw.hits.push(HitRect {
        rect: vr,
        action: HitAction::TogglePlaybackMute,
        tooltip: Some(s.vol_tip.into()),
    });
}
