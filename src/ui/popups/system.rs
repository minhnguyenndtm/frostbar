use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP,
};

use crate::core::i18n::{format_open_windows, format_storage_header, strings};
use crate::core::state::{AppState, WmState, WmWindow};
use crate::core::theme::{self, icons};
use crate::services::sysinfo::{disk_usage_pct, format_storage_pair};
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::app_icon::draw_app_icon;
use crate::ui::{HitAction, HitRect, PopupState, SystemTab, UiShell};

pub const SYS_FOOTER_H: f32 = 24.0;
const DISK_ROW_H: f32 = 30.0;
const DISK_CARD_PAD: f32 = 8.0;
const WS_HEADER_H: f32 = 22.0;
const WIN_ROW_H: f32 = 39.0;
const WIN_ROW_STRIDE: f32 = 44.0;
const WS_GROUP_GAP: f32 = 4.0;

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

#[derive(Clone, Debug)]
pub struct FilteredSystemGroup<'a> {
    pub ws_label: &'a str,
    pub windows: Vec<&'a WmWindow>,
}

/// Filters open windows grouped by workspace using whitespace-separated case-insensitive tokens
/// matching window title, process name, workspace name, or workspace display label.
pub fn filter_system_windows<'a>(wm: &'a WmState, query: &str) -> Vec<FilteredSystemGroup<'a>> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let mut out = Vec::new();
    for mon in &wm.monitors {
        for ws in &mon.workspaces {
            if ws.windows.is_empty() {
                continue;
            }
            let ws_name = ws.name.as_str();
            let ws_label = ws.display_name.as_deref().unwrap_or(ws_name);
            if terms.is_empty() {
                out.push(FilteredSystemGroup {
                    ws_label,
                    windows: ws.windows.iter().collect(),
                });
                continue;
            }
            let ws_name_l = ws_name.to_lowercase();
            let ws_label_l = ws_label.to_lowercase();
            let matched: Vec<&'a WmWindow> = ws
                .windows
                .iter()
                .filter(|win| {
                    let title_l = win.title.to_lowercase();
                    let proc_l = win.process_name.to_lowercase();
                    terms.iter().all(|t| {
                        let ts = t.as_str();
                        title_l.contains(ts)
                            || proc_l.contains(ts)
                            || ws_name_l.contains(ts)
                            || ws_label_l.contains(ts)
                    })
                })
                .collect();
            if !matched.is_empty() {
                out.push(FilteredSystemGroup {
                    ws_label,
                    windows: matched,
                });
            }
        }
    }
    out
}

pub fn filtered_window_count(groups: &[FilteredSystemGroup<'_>]) -> usize {
    groups.iter().map(|g| g.windows.len()).sum()
}

pub fn step_system_selection(cur: Option<usize>, count: usize, delta: isize) -> Option<usize> {
    if count == 0 {
        return None;
    }
    if delta == 0 {
        return Some(cur.map_or(0, |i| i.min(count - 1)));
    }
    if delta > 0 {
        Some(match cur {
            None => 0,
            Some(i) => (i.min(count - 1) + 1) % count,
        })
    } else {
        Some(match cur {
            None => count - 1,
            Some(i) => {
                let i = i.min(count - 1);
                if i == 0 {
                    count - 1
                } else {
                    i - 1
                }
            }
        })
    }
}

pub fn compute_sys_auto_scroll(
    row_top: f32,
    row_bottom: f32,
    view_h: f32,
    cur_scroll: f32,
    max_scroll: f32,
) -> f32 {
    if max_scroll <= 0.0 || view_h <= 0.0 {
        return 0.0;
    }
    let cur = cur_scroll.clamp(0.0, max_scroll);
    if row_top < cur {
        row_top.clamp(0.0, max_scroll)
    } else if row_bottom > cur + view_h {
        (row_bottom - view_h).clamp(0.0, max_scroll)
    } else {
        cur
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SystemKeyAction {
    ClosePopup,
    ClearFilter,
    ToggleTab,
    MoveSelection(isize),
    ActivateSelected,
    Backspace,
    ClearQuery,
    PasteQuery,
}

pub fn resolve_system_key(
    vk: u16,
    ctrl: bool,
    alt: bool,
    has_filter: bool,
) -> Option<SystemKeyAction> {
    if alt {
        return None;
    }
    if vk == VK_TAB.0 && !ctrl {
        return Some(SystemKeyAction::ToggleTab);
    }
    if vk == VK_ESCAPE.0 {
        return Some(if has_filter {
            SystemKeyAction::ClearFilter
        } else {
            SystemKeyAction::ClosePopup
        });
    }
    if (vk == VK_UP.0 && !ctrl) || (vk == b'P' as u16 && ctrl) {
        return Some(SystemKeyAction::MoveSelection(-1));
    }
    if (vk == VK_DOWN.0 && !ctrl) || (vk == b'N' as u16 && ctrl) {
        return Some(SystemKeyAction::MoveSelection(1));
    }
    if vk == VK_RETURN.0 && !ctrl {
        return Some(SystemKeyAction::ActivateSelected);
    }
    if vk == VK_BACK.0 {
        return Some(if ctrl {
            SystemKeyAction::ClearQuery
        } else {
            SystemKeyAction::Backspace
        });
    }
    if vk == b'V' as u16 && ctrl {
        return Some(SystemKeyAction::PasteQuery);
    }
    None
}

pub fn system_selection_for_hit(
    groups: &[FilteredSystemGroup<'_>],
    action: &HitAction,
) -> Option<usize> {
    let HitAction::FocusWindow(target_id) = action else {
        return None;
    };
    let mut flat_idx = 0usize;
    for g in groups {
        for win in &g.windows {
            if win.id == *target_id {
                return Some(flat_idx);
            }
            flat_idx += 1;
        }
    }
    None
}

fn selected_row_bounds(
    groups: &[FilteredSystemGroup<'_>],
    start_y: f32,
    target_idx: usize,
) -> Option<(f32, f32)> {
    let mut y = start_y;
    let mut flat_idx = 0usize;
    for g in groups {
        y += WS_HEADER_H;
        for _ in &g.windows {
            if flat_idx == target_idx {
                return Some((y, y + WIN_ROW_H));
            }
            y += WIN_ROW_STRIDE;
            flat_idx += 1;
        }
        y += WS_GROUP_GAP;
    }
    None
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
    let Some(surf) = popup.surface.take() else {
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
    let gpu_hist: Vec<u8> = sys.gpu_history.iter().copied().collect();

    let total_wins = wm.total_windows();
    let full_query = crate::ui::ime::effective_query(&popup.sys_query, &popup.sys_ime_comp);
    let is_empty_q = full_query.is_empty();
    let groups = filter_system_windows(&wm, &full_query);
    let matched_wins = filtered_window_count(&groups);

    if matched_wins == 0 {
        popup.sys_selected_win = None;
    } else if let Some(sel) = popup.sys_selected_win {
        popup.sys_selected_win = Some(sel.min(matched_wins - 1));
    }

    surf.begin();
    crate::ui::popups::common::draw_panel_kind(&surf, w, h, crate::surface::GlassKind::PopupText);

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
    crate::ui::popups::common::draw_close_btn(ctx, &surf, &mut popup.hits, w, is_hover(close_r));
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 43.0,
            right: w - 12.0,
            bottom: 44.0,
        },
        th.border_subtle,
    );

    // Tabs: CPU & RAM | GPU | Storage
    let tab_top = 50.0;
    let tab_h = 28.0;
    let tab_gap = 6.0;
    let tab_w = (w - 24.0 - tab_gap * 2.0) / 3.0;
    let tab_rad = if th.liquid_glass { 10.0 } else { 7.0 };
    for (i, (tab, lbl)) in [
        (SystemTab::Performance, s.sys_tab_perf),
        (SystemTab::Gpu, s.sys_tab_gpu),
        (SystemTab::Storage, s.sys_tab_storage),
    ]
    .iter()
    .enumerate()
    {
        let tr_rect = D2D_RECT_F {
            left: 12.0 + (i as f32) * (tab_w + tab_gap),
            top: tab_top,
            right: 12.0 + (i as f32) * (tab_w + tab_gap) + tab_w,
            bottom: tab_top + tab_h,
        };
        let active = popup.sys_tab == *tab;
        let hov = is_hover(tr_rect);
        if th.liquid_glass {
            surf.draw_glass_control(
                tr_rect,
                tab_rad,
                if active {
                    GlassControlStyle::Prominent
                } else if hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            let (bg, border) = if active {
                (th.pill_focused_bg, th.pill_focused_border)
            } else if hov {
                (th.card_hover, th.card_bg)
            } else {
                (th.pill_bg, th.border_subtle)
            };
            surf.fill_rounded_rect(tr_rect, tab_rad, bg);
            surf.stroke_rounded_rect(tr_rect, tab_rad, border, 1.0, None);
        }
        surf.draw_text(
            ctx,
            lbl,
            tr_rect,
            FontKind::Small11,
            if active {
                if th.liquid_glass {
                    th.prominent_text
                } else {
                    th.text_bright
                }
            } else {
                th.text_muted
            },
            TextAlign::Center,
        );
        crate::ui::popups::common::push_hit(
            &mut popup.hits,
            tr_rect,
            HitAction::SetSystemTab(*tab),
        );
    }

    // Fixed-height tab content panel (keeps search & open windows at identical Y across tabs)
    let card_gap = 8.0;
    let card_w = (w - 24.0 - card_gap) * 0.5;
    let card_y = tab_top + tab_h + 8.0;
    let card_h = 108.0;

    if popup.sys_tab == SystemTab::Performance {
        popup.sys_disk_rect = None;
        popup.sys_disk_max_scroll_y = 0.0;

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
    } else if popup.sys_tab == SystemTab::Gpu {
        popup.sys_disk_rect = None;
        popup.sys_disk_max_scroll_y = 0.0;

        let gpu_card = D2D_RECT_F {
            left: 12.0,
            top: card_y,
            right: w - 12.0,
            bottom: card_y + card_h,
        };
        if th.liquid_glass {
            surf.draw_glass_control(gpu_card, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(gpu_card, 9.0, th.card_bg);
            surf.stroke_rounded_rect(gpu_card, 9.0, th.border_subtle, 1.0, None);
        }
        if let Some(g) = sys.gpus.first() {
            let extra = if sys.gpus.len() > 1 {
                format!(" (+{})", sys.gpus.len() - 1)
            } else {
                String::new()
            };
            let right_stat = match g.temp_c {
                Some(t) => format!("{}% · {}°C", g.load_pct, t),
                None => format!("{}%", g.load_pct),
            };
            let stat_w = (ctx.measure_text(&right_stat, FontKind::Val16) + 10.0).max(58.0);
            let name_right = (gpu_card.right - 10.0 - stat_w).max(gpu_card.left + 60.0);
            surf.draw_text(
                ctx,
                &format!("{}{}", g.name, extra),
                D2D_RECT_F {
                    left: gpu_card.left + 10.0,
                    top: gpu_card.top + 8.0,
                    right: name_right,
                    bottom: gpu_card.top + 26.0,
                },
                FontKind::Small10Semi,
                th.text_muted,
                TextAlign::Left,
            );
            surf.draw_text(
                ctx,
                &right_stat,
                D2D_RECT_F {
                    left: name_right,
                    top: gpu_card.top + 6.0,
                    right: gpu_card.right - 10.0,
                    bottom: gpu_card.top + 28.0,
                },
                FontKind::Val16,
                if g.load_pct > 85 || g.temp_c.is_some_and(|t| t >= 85) {
                    th.accent_danger
                } else {
                    th.text_bright
                },
                TextAlign::Right,
            );
            surf.draw_sparkline(
                ctx,
                D2D_RECT_F {
                    left: gpu_card.left + 8.0,
                    top: gpu_card.top + 32.0,
                    right: gpu_card.right - 8.0,
                    bottom: gpu_card.bottom - 26.0,
                },
                &gpu_hist,
                th.accent_teal,
                with_alpha(th.accent_teal, 0.42),
                with_alpha(th.accent_teal, 0.02),
            );
            let vram_pct = if g.vram_total_bytes > 0 {
                ((g.vram_used_bytes as f64 / g.vram_total_bytes as f64) * 100.0)
                    .round()
                    .clamp(0.0, 100.0) as u8
            } else {
                0
            };
            let vram_txt = format!(
                "VRAM {}",
                crate::services::gpu::format_vram_pair(g.vram_used_bytes, g.vram_total_bytes)
            );
            surf.draw_text(
                ctx,
                &vram_txt,
                D2D_RECT_F {
                    left: gpu_card.left + 10.0,
                    top: gpu_card.bottom - 21.0,
                    right: gpu_card.right - 10.0,
                    bottom: gpu_card.bottom - 6.0,
                },
                FontKind::Small10,
                th.text_muted,
                TextAlign::Left,
            );
            let bar_r = D2D_RECT_F {
                left: gpu_card.left + 145.0,
                top: gpu_card.bottom - 16.0,
                right: gpu_card.right - 10.0,
                bottom: gpu_card.bottom - 11.0,
            };
            if bar_r.right > bar_r.left + 20.0 {
                surf.fill_rounded_rect(bar_r, 2.5, th.slider_track);
                let bw = bar_r.right - bar_r.left;
                if vram_pct > 0 {
                    let fw = (bw * (vram_pct as f32 / 100.0)).max(5.0).min(bw);
                    surf.fill_rounded_rect(
                        D2D_RECT_F {
                            left: bar_r.left,
                            top: bar_r.top,
                            right: bar_r.left + fw,
                            bottom: bar_r.bottom,
                        },
                        2.5,
                        th.accent_teal,
                    );
                }
            }
        } else {
            surf.draw_text(
                ctx,
                s.gpu_unavailable,
                gpu_card,
                FontKind::Small11,
                th.text_muted,
                TextAlign::Center,
            );
        }
    } else {
        let storage_card = D2D_RECT_F {
            left: 12.0,
            top: card_y,
            right: w - 12.0,
            bottom: card_y + card_h,
        };
        popup.sys_disk_rect = Some(storage_card);
        if th.liquid_glass {
            surf.draw_glass_control(storage_card, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(storage_card, 9.0, th.card_bg);
            surf.stroke_rounded_rect(storage_card, 9.0, th.border_subtle, 1.0, None);
        }
        if sys.disks.is_empty() {
            popup.sys_disk_scroll_y = 0.0;
            popup.sys_disk_max_scroll_y = 0.0;
            surf.draw_text(
                ctx,
                &format_storage_header(state.lang(), 0),
                storage_card,
                FontKind::Small11,
                th.text_muted,
                TextAlign::Center,
            );
        } else {
            let inner_top = storage_card.top + DISK_CARD_PAD;
            let inner_bottom = storage_card.bottom - DISK_CARD_PAD;
            let disk_view_h = (inner_bottom - inner_top).max(1.0);
            let disk_content_h = (sys.disks.len() as f32) * DISK_ROW_H;
            popup.sys_disk_max_scroll_y = (disk_content_h - disk_view_h).max(0.0);
            popup.sys_disk_scroll_y = popup
                .sys_disk_scroll_y
                .clamp(0.0, popup.sys_disk_max_scroll_y);

            let clip_r = D2D_RECT_F {
                left: storage_card.left,
                top: inner_top,
                right: storage_card.right,
                bottom: inner_bottom,
            };
            surf.push_clip(clip_r);
            for (idx, disk) in sys.disks.iter().enumerate() {
                let row_y = inner_top + (idx as f32) * DISK_ROW_H - popup.sys_disk_scroll_y;
                if row_y + DISK_ROW_H < inner_top || row_y > inner_bottom {
                    continue;
                }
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
                        right: storage_card.right - 14.0,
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
                    right: storage_card.right - 14.0,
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
            surf.pop_clip();

            if popup.sys_disk_max_scroll_y > 0.0 {
                let thumb_h = (disk_view_h * (disk_view_h / disk_content_h)).max(20.0);
                let frac = popup.sys_disk_scroll_y / popup.sys_disk_max_scroll_y;
                let thumb_y = inner_top + frac * (disk_view_h - thumb_h);
                surf.fill_rounded_rect(
                    D2D_RECT_F {
                        left: storage_card.right - 8.0,
                        top: thumb_y,
                        right: storage_card.right - 4.0,
                        bottom: thumb_y + thumb_h,
                    },
                    2.0,
                    crate::ui::popups::common::scrollbar_color(&th),
                );
            }
        }
    }

    // Compact live filter bar for open windows
    let search_r = D2D_RECT_F {
        left: 12.0,
        top: card_y + card_h + 8.0,
        right: w - 12.0,
        bottom: card_y + card_h + 36.0,
    };
    if th.liquid_glass {
        surf.draw_glass_control(search_r, 9.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(search_r, 7.0, th.input_bg);
        surf.stroke_rounded_rect(
            search_r,
            7.0,
            if is_empty_q {
                th.border_subtle
            } else {
                th.pill_focused_border
            },
            1.0,
            None,
        );
    }

    let count_lbl = format!("{matched_wins}/{total_wins}");
    let count_w = (ctx.measure_text(&count_lbl, FontKind::Small10Semi) + 12.0).max(34.0);
    let count_r = D2D_RECT_F {
        left: (search_r.right - 5.0 - count_w).max(search_r.left + 40.0),
        top: search_r.top + 4.5,
        right: search_r.right - 5.0,
        bottom: search_r.bottom - 4.5,
    };
    let count_rad = if th.liquid_glass { 6.0 } else { 4.5 };
    surf.fill_rounded_rect(count_r, count_rad, th.pill_bg);
    surf.stroke_rounded_rect(count_r, count_rad, th.border_subtle, 1.0, None);
    let count_col = if is_empty_q {
        th.text_muted
    } else if matched_wins == 0 {
        th.accent_warn
    } else {
        th.accent_cyan
    };
    surf.draw_text(
        ctx,
        &count_lbl,
        count_r,
        FontKind::Small10Semi,
        count_col,
        TextAlign::Center,
    );

    let text_r = D2D_RECT_F {
        left: search_r.left + 10.0,
        top: search_r.top,
        right: (count_r.left - 8.0).max(search_r.left + 20.0),
        bottom: search_r.bottom,
    };
    let shown_q = if is_empty_q {
        s.sys_search_placeholder
    } else {
        full_query.as_str()
    };
    let (draw_r, full_w) = if is_empty_q {
        (text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_query, FontKind::Small11);
        let (dr, _) = crate::ui::popups::common::single_line_input_layout(text_r, fw);
        (dr, fw)
    };
    surf.push_clip(text_r);
    surf.draw_text(
        ctx,
        shown_q,
        draw_r,
        FontKind::Small11,
        if is_empty_q {
            th.text_muted
        } else {
            th.text_bright
        },
        TextAlign::Left,
    );
    if !popup.sys_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.sys_query, FontKind::Small11);
        let u0 = (draw_r.left + base_w)
            .max(text_r.left)
            .min(text_r.right - 2.0);
        let u1 = (draw_r.left + full_w).min(text_r.right - 2.0);
        if u1 > u0 {
            surf.draw_line(
                (u0, search_r.bottom - 5.5),
                (u1, search_r.bottom - 5.5),
                th.accent_cyan,
                1.2,
                None,
            );
        }
    }
    surf.pop_clip();

    let caret_x = if is_empty_q {
        text_r.left
    } else {
        (draw_r.left + full_w + 1.5).clamp(text_r.left, text_r.right - 2.0)
    };
    let caret_r = D2D_RECT_F {
        left: caret_x,
        top: search_r.top + 6.5,
        right: caret_x + 1.5,
        bottom: search_r.bottom - 6.5,
    };
    surf.fill_rect(caret_r, th.accent_cyan);
    popup.ime_caret_rect = Some(caret_r);

    // Scrollable region: Filtered open windows grouped by workspace
    let list_bottom = (h - SYS_FOOTER_H - 4.0).max(search_r.bottom + 8.0);
    let list_rect = D2D_RECT_F {
        left: 12.0,
        top: search_r.bottom + 8.0,
        right: w - 12.0,
        bottom: list_bottom,
    };

    let wins_start_y = 18.0;
    let mut content_h = wins_start_y;
    if groups.is_empty() {
        content_h += 38.0;
    } else {
        for g in &groups {
            content_h += WS_HEADER_H + (g.windows.len() as f32) * WIN_ROW_STRIDE + WS_GROUP_GAP;
        }
    }
    let view_h = (list_rect.bottom - list_rect.top).max(1.0);
    popup.sys_max_scroll_y = (content_h - view_h).max(0.0);
    popup.sys_scroll_y = popup.sys_scroll_y.clamp(0.0, popup.sys_max_scroll_y);

    if popup.sys_follow_selected {
        if let Some(sel) = popup.sys_selected_win {
            if let Some((row_top, row_bottom)) = selected_row_bounds(&groups, wins_start_y, sel) {
                popup.sys_scroll_y = compute_sys_auto_scroll(
                    row_top,
                    row_bottom,
                    view_h,
                    popup.sys_scroll_y,
                    popup.sys_max_scroll_y,
                );
            }
        } else if !is_empty_q {
            popup.sys_scroll_y = 0.0;
        }
        popup.sys_follow_selected = false;
    }

    surf.push_clip(list_rect);
    let mut cy = list_rect.top - popup.sys_scroll_y;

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
        let empty_msg = if total_wins == 0 || is_empty_q {
            s.no_windows
        } else {
            s.sys_no_matches
        };
        surf.draw_text(
            ctx,
            empty_msg,
            empty_r,
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        let mut flat_idx = 0usize;
        let has_kbd_sel = popup.sys_selected_win.is_some();
        for g in groups {
            surf.draw_text(
                ctx,
                &format!("Workspace {} ({})", g.ws_label, g.windows.len()),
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
            cy += WS_HEADER_H;

            for win in &g.windows {
                let is_selected = popup.sys_selected_win == Some(flat_idx);
                let is_highlighted = is_selected || (!has_kbd_sel && win.has_focus);
                let row_r = D2D_RECT_F {
                    left: list_rect.left,
                    top: cy,
                    right: list_rect.right,
                    bottom: cy + WIN_ROW_H,
                };
                if row_r.bottom >= list_rect.top && row_r.top <= list_rect.bottom {
                    let row_hov = {
                        let top = row_r.top.max(list_rect.top);
                        let bottom = row_r.bottom.min(list_rect.bottom);
                        bottom > top
                            && is_hover(D2D_RECT_F {
                                top,
                                bottom,
                                ..row_r
                            })
                    };
                    if th.liquid_glass {
                        let st = if is_highlighted {
                            GlassControlStyle::Prominent
                        } else if win.has_focus || row_hov {
                            GlassControlStyle::Hover
                        } else {
                            GlassControlStyle::Regular
                        };
                        surf.draw_glass_control(row_r, 12.0, st);
                    } else if is_selected {
                        surf.fill_rounded_rect(row_r, 7.0, th.pill_focused_bg);
                        surf.stroke_rounded_rect(row_r, 7.0, th.accent_cyan, 1.5, None);
                    } else if win.has_focus {
                        surf.fill_rounded_rect(row_r, 7.0, th.pill_focused_bg);
                        surf.stroke_rounded_rect(row_r, 7.0, th.ws_focused_border, 1.0, None);
                    } else if row_hov {
                        surf.fill_rounded_rect(row_r, 7.0, th.card_hover);
                        surf.stroke_rounded_rect(row_r, 7.0, th.ws_hover_border, 1.0, None);
                    } else {
                        surf.fill_rounded_rect(row_r, 7.0, th.card_bg);
                        surf.stroke_rounded_rect(row_r, 7.0, th.border_subtle, 1.0, None);
                    }

                    if win.has_focus && has_kbd_sel && !is_selected {
                        surf.fill_rounded_rect(
                            D2D_RECT_F {
                                left: row_r.left + 2.5,
                                top: row_r.top + 8.0,
                                right: row_r.left + 5.0,
                                bottom: row_r.bottom - 8.0,
                            },
                            1.25,
                            th.accent_cyan,
                        );
                    }

                    let icon_r = D2D_RECT_F {
                        left: row_r.left + 8.0,
                        top: row_r.top + 8.5,
                        right: row_r.left + 30.0,
                        bottom: row_r.top + 30.5,
                    };
                    let on_apple_sel = is_highlighted && th.liquid_glass;
                    draw_app_icon(
                        ctx,
                        &surf,
                        &mut popup.app_icon_bmps,
                        win.handle,
                        &win.process_name,
                        icon_r,
                        if on_apple_sel {
                            th.prominent_text
                        } else if is_highlighted || win.has_focus {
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
                        surf.fill_rounded_rect(
                            min_r,
                            4.0,
                            if on_apple_sel {
                                theme::rgba(0, 0, 0, 0.22)
                            } else {
                                th.paused_bg
                            },
                        );
                        surf.stroke_rounded_rect(
                            min_r,
                            4.0,
                            if on_apple_sel {
                                theme::rgba(255, 255, 255, 0.36)
                            } else {
                                th.paused_border
                            },
                            1.0,
                            None,
                        );
                        surf.draw_text(
                            ctx,
                            "MIN",
                            min_r,
                            FontKind::Small10Semi,
                            if on_apple_sel {
                                th.prominent_text
                            } else {
                                th.accent_warn
                            },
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
                            th.prominent_text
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

                    let xr_hov = {
                        let top = xr.top.max(list_rect.top);
                        let bottom = xr.bottom.min(list_rect.bottom);
                        bottom > top && is_hover(D2D_RECT_F { top, bottom, ..xr })
                    };
                    if th.liquid_glass {
                        surf.draw_glass_control(
                            xr,
                            11.5,
                            if xr_hov {
                                GlassControlStyle::DangerProminent
                            } else {
                                GlassControlStyle::Danger
                            },
                        );
                    } else {
                        surf.fill_rounded_rect(
                            xr,
                            6.0,
                            if xr_hov {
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
                        if (th.liquid_glass && xr_hov) || on_apple_sel {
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
                cy += WIN_ROW_STRIDE;
                flat_idx += 1;
            }
            cy += WS_GROUP_GAP;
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
            crate::ui::popups::common::scrollbar_color(&th),
        );
    }

    // Footer hint
    let footer_top = (h - SYS_FOOTER_H).max(list_rect.bottom);
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: footer_top + 1.0,
        },
        th.divider,
    );
    surf.draw_text(
        ctx,
        s.sys_hint,
        D2D_RECT_F {
            left: 12.0,
            top: footer_top + 1.0,
            right: w - 12.0,
            bottom: h,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );

    crate::ui::popups::common::draw_active_toast(ctx, &surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}

impl UiShell {
    fn sys_filtered_window_ids(&self) -> Vec<String> {
        let full_query =
            crate::ui::ime::effective_query(&self.popup.sys_query, &self.popup.sys_ime_comp);
        self.svc
            .state
            .wm
            .read()
            .map(|wm| {
                filter_system_windows(&wm, &full_query)
                    .into_iter()
                    .flat_map(|g| g.windows.into_iter().map(|w| w.id.clone()))
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn on_sys_filter_changed(&mut self) {
        let full_query =
            crate::ui::ime::effective_query(&self.popup.sys_query, &self.popup.sys_ime_comp);
        if full_query.is_empty() {
            self.popup.sys_selected_win = None;
            self.popup.sys_scroll_y = 0.0;
            self.popup.sys_follow_selected = false;
        } else {
            let count = self.sys_filtered_window_ids().len();
            self.popup.sys_selected_win = (count > 0).then_some(0);
            self.popup.sys_follow_selected = true;
        }
        self.render_popup();
    }

    pub fn sys_clear_filter(&mut self) {
        self.popup.sys_query.clear();
        self.popup.sys_ime_comp.clear();
        self.popup.sys_high_surrogate = None;
        self.popup.sys_selected_win = None;
        self.popup.sys_scroll_y = 0.0;
        self.popup.sys_follow_selected = false;
        self.render_popup();
    }

    pub fn sys_move_selection(&mut self, delta: isize) {
        let count = self.sys_filtered_window_ids().len();
        let next = step_system_selection(self.popup.sys_selected_win, count, delta);
        if next != self.popup.sys_selected_win || next.is_some() {
            self.popup.sys_selected_win = next;
            self.popup.sys_follow_selected = next.is_some();
            self.render_popup();
        }
    }

    pub fn sys_activate_selected(&mut self) {
        let ids = self.sys_filtered_window_ids();
        if ids.is_empty() {
            return;
        }
        let idx = self.popup.sys_selected_win.unwrap_or(0).min(ids.len() - 1);
        let cid = ids[idx].clone();
        self.svc.wm.send(format!("focus --container-id {cid}"));
        self.close_popup();
    }

    pub fn sys_sync_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(action) = UiShell::hit_test(&self.popup.hits, x, y).map(|h| h.action.clone())
        else {
            return false;
        };
        let full_query =
            crate::ui::ime::effective_query(&self.popup.sys_query, &self.popup.sys_ime_comp);
        let next = self.svc.state.wm.read().ok().and_then(|wm| {
            let groups = filter_system_windows(&wm, &full_query);
            system_selection_for_hit(&groups, &action)
        });
        if let Some(idx) = next {
            if self.popup.sys_selected_win != Some(idx) {
                self.popup.sys_selected_win = Some(idx);
                self.popup.sys_follow_selected = false;
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod gpu_tab_tests {
    use super::*;
    use crate::core::config::Config;
    use crate::core::state::GpuInfo;
    use crate::surface::LayeredSurface;

    #[test]
    fn system_tab_cycles_through_three_tabs_and_renders_gpu_offscreen() {
        assert_eq!(SystemTab::Performance.toggle(), SystemTab::Gpu);
        assert_eq!(SystemTab::Gpu.toggle(), SystemTab::Storage);
        assert_eq!(SystemTab::Storage.toggle(), SystemTab::Performance);

        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        let state = AppState::new(Config::default());
        let mut popup = PopupState {
            surface: LayeredSurface::new(&ctx, 360, 460, 96.0).ok(),
            sys_tab: SystemTab::Gpu,
            ..Default::default()
        };
        // Empty GPU state renders cleanly.
        render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(popup
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::SetSystemTab(SystemTab::Gpu))));

        // Populated GPU with and without temperature renders cleanly.
        if let Ok(mut sys) = state.sysinfo.write() {
            sys.gpus = vec![GpuInfo {
                name: "Intel HD Graphics 4400".into(),
                load_pct: 37,
                vram_used_bytes: 512 * 1024 * 1024,
                vram_total_bytes: 2 * 1024 * 1024 * 1024,
                temp_c: None,
            }];
            sys.gpu_history.push_back(20);
            sys.gpu_history.push_back(37);
        }
        popup.hits.clear();
        render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        if let Ok(mut sys) = state.sysinfo.write() {
            sys.gpus[0].temp_c = Some(62);
        }
        popup.hits.clear();
        render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(popup
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::SetSystemTab(SystemTab::Storage))));
    }
}
