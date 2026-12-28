use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use crate::core::i18n::{format_open_windows, format_storage_header, strings};
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::services::sysinfo::{disk_usage_pct, format_storage_pair};
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::app_icon::draw_app_icon;
use crate::ui::{HitAction, HitRect, PopupState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DiskSeverity {
    Normal,
    Warn,
    Danger,
}

pub const fn disk_severity(pct: u8) -> DiskSeverity {
    if pct >= 92 {
        DiskSeverity::Danger
    } else if pct >= 80 {
        DiskSeverity::Warn
    } else {
        DiskSeverity::Normal
    }
}

fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a;
    c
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
    let th = theme::active();
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let sys = state
        .sysinfo
        .read()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();
    let wm = state.wm.read().ok().map(|g| g.clone()).unwrap_or_default();
    let cpu_hist: Vec<u8> = sys.history.iter().map(|&(c, _)| c).collect();
    let mem_hist: Vec<u8> = sys.history.iter().map(|&(_, m)| m).collect();

    surf.begin();
    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    // Header
    surf.draw_text(
        ctx,
        icons::CPU,
        D2D_RECT_F {
            left: 12.0,
            top: 12.0,
            right: 28.0,
            bottom: 36.0,
        },
        FontKind::Icon15,
        th.accent_cyan,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        s.sys_title,
        D2D_RECT_F {
            left: 32.0,
            top: 12.0,
            right: w - 46.0,
            bottom: 36.0,
        },
        FontKind::Title13,
        th.text_bright,
        TextAlign::Left,
    );
    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    crate::ui::popups::common::draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 43.0,
            right: w - 12.0,
            bottom: 44.0,
        },
        th.border_subtle,
    );

    // Sparkline cards
    let card_gap = 8.0;
    let card_w = (w - 24.0 - card_gap) * 0.5;
    let card_y = 54.0;
    let card_h = 108.0;

    let cpu_card = D2D_RECT_F {
        left: 12.0,
        top: card_y,
        right: 12.0 + card_w,
        bottom: card_y + card_h,
    };
    let mem_card = D2D_RECT_F {
        left: cpu_card.right + card_gap,
        top: card_y,
        right: cpu_card.right + card_gap + card_w,
        bottom: card_y + card_h,
    };

    for card in [cpu_card, mem_card] {
        if th.liquid_glass {
            surf.draw_glass_control(card, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(card, 9.0, th.card_bg);
            surf.stroke_rounded_rect(card, 9.0, th.border_subtle, 1.0, None);
        }
    }

    // CPU card
    surf.draw_text(
        ctx,
        "CPU",
        D2D_RECT_F {
            left: cpu_card.left + 10.0,
            top: cpu_card.top + 8.0,
            right: cpu_card.left + 60.0,
            bottom: cpu_card.top + 26.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &format!("{}%", sys.cpu_usage.round() as u32),
        D2D_RECT_F {
            left: cpu_card.left + 60.0,
            top: cpu_card.top + 6.0,
            right: cpu_card.right - 10.0,
            bottom: cpu_card.top + 28.0,
        },
        FontKind::Val16,
        th.text_bright,
        TextAlign::Right,
    );
    surf.draw_sparkline(
        ctx,
        D2D_RECT_F {
            left: cpu_card.left + 8.0,
            top: cpu_card.top + 32.0,
            right: cpu_card.right - 8.0,
            bottom: cpu_card.bottom - 18.0,
        },
        &cpu_hist,
        th.accent_cyan,
        with_alpha(th.accent_cyan, 0.42),
        with_alpha(th.accent_cyan, 0.02),
    );

    // RAM card
    surf.draw_text(
        ctx,
        "RAM",
        D2D_RECT_F {
            left: mem_card.left + 10.0,
            top: mem_card.top + 8.0,
            right: mem_card.left + 60.0,
            bottom: mem_card.top + 26.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &format!("{}%", sys.mem_usage.round() as u32),
        D2D_RECT_F {
            left: mem_card.left + 60.0,
            top: mem_card.top + 6.0,
            right: mem_card.right - 10.0,
            bottom: mem_card.top + 28.0,
        },
        FontKind::Val16,
        th.text_bright,
        TextAlign::Right,
    );
    surf.draw_sparkline(
        ctx,
        D2D_RECT_F {
            left: mem_card.left + 8.0,
            top: mem_card.top + 32.0,
            right: mem_card.right - 8.0,
            bottom: mem_card.bottom - 18.0,
        },
        &mem_hist,
        th.accent_indigo,
        with_alpha(th.accent_indigo, 0.42),
        with_alpha(th.accent_indigo, 0.02),
    );
    surf.draw_text(
        ctx,
        &format!("{:.1} / {:.1} GB", sys.mem_used_gb, sys.mem_total_gb),
        D2D_RECT_F {
            left: mem_card.left + 10.0,
            top: mem_card.bottom - 18.0,
            right: mem_card.right - 10.0,
            bottom: mem_card.bottom - 3.0,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Right,
    );

    // Scrollable region: Storage overview (when available) + Open windows grouped by workspace
    let total_wins = wm.total_windows();
    let list_rect = D2D_RECT_F {
        left: 12.0,
        top: card_y + card_h + 10.0,
        right: w - 12.0,
        bottom: h - 12.0,
    };
    let groups: Vec<_> = wm
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .filter(|ws| !ws.windows.is_empty())
        .collect();

    const DISK_ROW_H: f32 = 30.0;
    const DISK_CARD_PAD: f32 = 8.0;
    let disks_section_h = if sys.disks.is_empty() {
        0.0
    } else {
        18.0 + (DISK_CARD_PAD * 2.0 + (sys.disks.len() as f32) * DISK_ROW_H) + 10.0
    };
    let mut content_h = disks_section_h + 18.0;
    if groups.is_empty() {
        content_h += 38.0;
    } else {
        for ws in &groups {
            content_h += 22.0 + (ws.windows.len() as f32) * 44.0 + 4.0;
        }
    }
    let view_h = list_rect.bottom - list_rect.top;
    popup.sys_max_scroll_y = (content_h - view_h).max(0.0);
    popup.sys_scroll_y = popup.sys_scroll_y.clamp(0.0, popup.sys_max_scroll_y);

    surf.push_clip(list_rect);
    let mut cy = list_rect.top - popup.sys_scroll_y;

    if !sys.disks.is_empty() {
        surf.draw_text(
            ctx,
            &format_storage_header(state.lang(), sys.disks.len()),
            D2D_RECT_F {
                left: list_rect.left,
                top: cy,
                right: list_rect.right,
                bottom: cy + 16.0,
            },
            FontKind::Small10Semi,
            th.text_muted,
            TextAlign::Left,
        );
        cy += 18.0;

        let card_h_disks = DISK_CARD_PAD * 2.0 + (sys.disks.len() as f32) * DISK_ROW_H;
        let storage_card = D2D_RECT_F {
            left: list_rect.left,
            top: cy,
            right: list_rect.right,
            bottom: cy + card_h_disks,
        };
        if storage_card.bottom >= list_rect.top && storage_card.top <= list_rect.bottom {
            if th.liquid_glass {
                surf.draw_glass_control(storage_card, 12.0, GlassControlStyle::Container);
            } else {
                surf.fill_rounded_rect(storage_card, 9.0, th.card_bg);
                surf.stroke_rounded_rect(storage_card, 9.0, th.border_subtle, 1.0, None);
            }
            for (idx, disk) in sys.disks.iter().enumerate() {
                let row_y = storage_card.top + DISK_CARD_PAD + (idx as f32) * DISK_ROW_H;
                let pct = disk_usage_pct(disk.used_bytes, disk.total_bytes);
                let fill_color = match disk_severity(pct) {
                    DiskSeverity::Danger => th.accent_danger,
                    DiskSeverity::Warn => th.accent_warn,
                    DiskSeverity::Normal => th.accent_cyan,
                };
                let label = disk.mount.trim_end_matches('\\');
                let mount_text = if label.is_empty() {
                    disk.mount.as_str()
                } else {
                    label
                };
                surf.draw_text(
                    ctx,
                    mount_text,
                    D2D_RECT_F {
                        left: storage_card.left + 10.0,
                        top: row_y,
                        right: storage_card.left + 76.0,
                        bottom: row_y + 16.0,
                    },
                    FontKind::Small11,
                    th.text_bright,
                    TextAlign::Left,
                );
                let stats_text = format!(
                    "{} · {}%",
                    format_storage_pair(disk.used_bytes, disk.total_bytes),
                    pct
                );
                surf.draw_text(
                    ctx,
                    &stats_text,
                    D2D_RECT_F {
                        left: storage_card.left + 78.0,
                        top: row_y,
                        right: storage_card.right - 10.0,
                        bottom: row_y + 16.0,
                    },
                    FontKind::Small10,
                    if disk_severity(pct) == DiskSeverity::Normal {
                        th.text_muted
                    } else {
                        fill_color
                    },
                    TextAlign::Right,
                );
                let bar_r = D2D_RECT_F {
                    left: storage_card.left + 10.0,
                    top: row_y + 19.0,
                    right: storage_card.right - 10.0,
                    bottom: row_y + 24.0,
                };
                surf.fill_rounded_rect(bar_r, 2.5, th.slider_track);
                let bar_w = (bar_r.right - bar_r.left).max(0.0);
                if pct > 0 && bar_w > 0.0 {
                    let fill_w = (bar_w * (pct as f32 / 100.0)).max(5.0).min(bar_w);
                    surf.fill_rounded_rect(
                        D2D_RECT_F {
                            left: bar_r.left,
                            top: bar_r.top,
                            right: bar_r.left + fill_w,
                            bottom: bar_r.bottom,
                        },
                        2.5,
                        fill_color,
                    );
                }
            }
        }
        cy += card_h_disks + 10.0;
    }

    surf.draw_text(
        ctx,
        &format_open_windows(state.lang(), total_wins),
        D2D_RECT_F {
            left: list_rect.left,
            top: cy,
            right: list_rect.right,
            bottom: cy + 16.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );
    cy += 18.0;

    if groups.is_empty() {
        let empty_r = D2D_RECT_F {
            left: list_rect.left,
            top: cy,
            right: list_rect.right,
            bottom: cy + 38.0,
        };
        if th.liquid_glass {
            surf.draw_glass_control(empty_r, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(empty_r, 8.0, th.card_bg);
        }
        surf.draw_text(
            ctx,
            s.no_windows,
            empty_r,
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        for ws in groups {
            let label = ws.display_name.as_deref().unwrap_or(&ws.name);
            surf.draw_text(
                ctx,
                &format!("Workspace {label} ({})", ws.windows.len()),
                D2D_RECT_F {
                    left: list_rect.left + 2.0,
                    top: cy,
                    right: list_rect.right - 2.0,
                    bottom: cy + 18.0,
                },
                FontKind::Small10Semi,
                th.accent_cyan,
                TextAlign::Left,
            );
            cy += 22.0;

            for win in &ws.windows {
                let row_r = D2D_RECT_F {
                    left: list_rect.left,
                    top: cy,
                    right: list_rect.right,
                    bottom: cy + 39.0,
                };
                if row_r.bottom >= list_rect.top && row_r.top <= list_rect.bottom {
                    if th.liquid_glass {
                        let st = if win.has_focus {
                            GlassControlStyle::Prominent
                        } else if is_hover(row_r) {
                            GlassControlStyle::Hover
                        } else {
                            GlassControlStyle::Regular
                        };
                        surf.draw_glass_control(row_r, 12.0, st);
                    } else if win.has_focus {
                        surf.fill_rounded_rect(row_r, 7.0, th.pill_focused_bg);
                        surf.stroke_rounded_rect(row_r, 7.0, th.ws_focused_border, 1.0, None);
                    } else if is_hover(row_r) {
                        surf.fill_rounded_rect(row_r, 7.0, th.card_hover);
                        surf.stroke_rounded_rect(row_r, 7.0, th.ws_hover_border, 1.0, None);
                    } else {
                        surf.fill_rounded_rect(row_r, 7.0, th.card_bg);
                        surf.stroke_rounded_rect(row_r, 7.0, th.border_subtle, 1.0, None);
                    }

                    let icon_r = D2D_RECT_F {
                        left: row_r.left + 8.0,
                        top: row_r.top + 8.5,
                        right: row_r.left + 30.0,
                        bottom: row_r.top + 30.5,
                    };
                    let on_apple_sel = win.has_focus && th.liquid_glass;
                    draw_app_icon(
                        ctx,
                        surf,
                        &mut popup.app_icon_bmps,
                        win.handle,
                        &win.process_name,
                        icon_r,
                        if on_apple_sel {
                            th.prominent_text
                        } else if win.has_focus {
                            th.accent_cyan
                        } else {
                            th.text_muted
                        },
                    );

                    let xr = D2D_RECT_F {
                        left: row_r.right - 30.0,
                        top: row_r.top + 8.0,
                        right: row_r.right - 7.0,
                        bottom: row_r.top + 31.0,
                    };
                    let mut text_right = row_r.right - 36.0;
                    if win.is_minimized {
                        let min_r = D2D_RECT_F {
                            left: xr.left - 34.0,
                            top: row_r.top + 10.0,
                            right: xr.left - 4.0,
                            bottom: row_r.top + 29.0,
                        };
                        surf.fill_rounded_rect(min_r, 4.0, th.paused_bg);
                        surf.stroke_rounded_rect(min_r, 4.0, th.paused_border, 1.0, None);
                        surf.draw_text(
                            ctx,
                            "MIN",
                            min_r,
                            FontKind::Small10Semi,
                            th.accent_warn,
                            TextAlign::Center,
                        );
                        text_right = min_r.left - 6.0;
                    }

                    let text_left = row_r.left + 37.0;
                    let text_right = text_right.max(text_left);
                    let title = if !win.title.is_empty() {
                        &win.title
                    } else {
                        &win.process_name
                    };
                    surf.draw_text(
                        ctx,
                        title,
                        D2D_RECT_F {
                            left: text_left,
                            top: row_r.top + 4.0,
                            right: text_right,
                            bottom: row_r.top + 22.0,
                        },
                        FontKind::Small11,
                        if on_apple_sel {
                            th.prominent_text
                        } else {
                            th.text_bright
                        },
                        TextAlign::Left,
                    );
                    surf.draw_text(
                        ctx,
                        &win.process_name,
                        D2D_RECT_F {
                            left: text_left,
                            top: row_r.top + 21.0,
                            right: text_right,
                            bottom: row_r.bottom - 3.0,
                        },
                        FontKind::Small10,
                        if on_apple_sel {
                            theme::rgba(255, 255, 255, 0.84)
                        } else {
                            th.text_muted
                        },
                        TextAlign::Left,
                    );

                    // Clipped row click rect
                    let clipped_row = D2D_RECT_F {
                        left: row_r.left,
                        top: row_r.top.max(list_rect.top),
                        right: row_r.right - 34.0,
                        bottom: row_r.bottom.min(list_rect.bottom),
                    };
                    if clipped_row.bottom > clipped_row.top {
                        popup.hits.push(HitRect {
                            rect: clipped_row,
                            action: HitAction::FocusWindow(win.id.clone()),
                            tooltip: None,
                        });
                    }

                    if th.liquid_glass {
                        surf.draw_glass_control(
                            xr,
                            11.5,
                            if is_hover(xr) {
                                GlassControlStyle::DangerProminent
                            } else {
                                GlassControlStyle::Danger
                            },
                        );
                    } else {
                        surf.fill_rounded_rect(
                            xr,
                            6.0,
                            if is_hover(xr) {
                                th.danger_confirm_bg
                            } else {
                                th.danger_bg
                            },
                        );
                        surf.stroke_rounded_rect(xr, 6.0, th.danger_border, 1.0, None);
                    }
                    surf.draw_text(
                        ctx,
                        icons::CLOSE,
                        xr,
                        FontKind::Small10,
                        if (th.liquid_glass && is_hover(xr)) || on_apple_sel {
                            th.prominent_text
                        } else {
                            th.accent_danger
                        },
                        TextAlign::Center,
                    );
                    let clipped_x = D2D_RECT_F {
                        left: xr.left,
                        top: xr.top.max(list_rect.top),
                        right: xr.right,
                        bottom: xr.bottom.min(list_rect.bottom),
                    };
                    if clipped_x.bottom > clipped_x.top {
                        popup.hits.push(HitRect {
                            rect: clipped_x,
                            action: HitAction::CloseWindow(win.handle),
                            tooltip: None,
                        });
                    }
                }
                cy += 44.0;
            }
            cy += 4.0;
        }
    }
    surf.pop_clip();

    // Subtle scrollbar
    if popup.sys_max_scroll_y > 0.0 {
        let track_h = view_h;
        let thumb_h = (track_h * (view_h / content_h)).max(24.0);
        let frac = popup.sys_scroll_y / popup.sys_max_scroll_y;
        let thumb_y = list_rect.top + frac * (track_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: w - 8.0,
                top: thumb_y,
                right: w - 4.0,
                bottom: thumb_y + thumb_h,
            },
            2.0,
            with_alpha(th.accent_cyan, 0.35),
        );
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
