use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{strings, Lang};
use crate::core::state::{AppState, WmState};
use crate::core::theme;
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign,
};
use crate::ui::popups::app_icon::draw_app_icon;
use crate::ui::popups::common;
use crate::ui::{HitAction, HitRect, PopupKind, PopupState, UiShell};
use crate::wm::tree::is_desk_name;

const HEADER_H: f32 = 44.0;
const FOOTER_H: f32 = 26.0;
const BODY_PAD: f32 = 12.0;
const GRID_GAP: f32 = 10.0;
const CARD_HEADER_H: f32 = 30.0;
const CARD_PAD_BOTTOM: f32 = 6.0;
const WIN_ROW_H: f32 = 30.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverviewWindowItem {
    pub hwnd: isize,
    pub process_name: String,
    pub title: String,
    pub has_focus: bool,
    pub is_minimized: bool,
    pub has_notification: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverviewWorkspaceItem {
    pub name: String,
    pub label: String,
    pub monitor_tag: Option<String>,
    pub layout_tag: &'static str,
    pub has_focus: bool,
    pub is_displayed: bool,
    pub has_notification: bool,
    pub windows: Vec<OverviewWindowItem>,
}

fn short_layout_tag(mode: &str) -> &'static str {
    match mode.trim().to_ascii_lowercase().as_str() {
        "master-stack" | "master_stack" | "master" => "MST",
        "grid" => "GRD",
        "monocle" => "MON",
        _ => "BSP",
    }
}

/// Collects workspaces for the overview grid, omitting empty `0` / `0-*` desk workspaces.
pub fn collect_overview_workspaces(wm: &WmState) -> Vec<OverviewWorkspaceItem> {
    let multi_mon = wm.monitors.len() > 1;
    let mut out = Vec::new();
    for (mon_idx, mon) in wm.monitors.iter().enumerate() {
        let monitor_tag = multi_mon.then(|| format!("M{}", mon_idx + 1));
        for ws in &mon.workspaces {
            if is_desk_name(&ws.name) && ws.windows.is_empty() {
                continue;
            }
            let label = ws
                .display_name
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&ws.name)
                .to_string();
            let windows = ws
                .windows
                .iter()
                .map(|w| OverviewWindowItem {
                    hwnd: w.handle,
                    process_name: w.process_name.clone(),
                    title: w.title.clone(),
                    has_focus: w.has_focus,
                    is_minimized: w.is_minimized,
                    has_notification: w.has_notification,
                })
                .collect();
            out.push(OverviewWorkspaceItem {
                name: ws.name.clone(),
                label,
                monitor_tag: monitor_tag.clone(),
                layout_tag: short_layout_tag(&ws.layout_mode),
                has_focus: ws.has_focus,
                is_displayed: ws.is_displayed,
                has_notification: ws.has_notification,
                windows,
            });
        }
    }
    out
}

/// Computes `(columns, card_width)` for a given content width and workspace count.
pub fn compute_grid_layout(area_w: f32, count: usize) -> (usize, f32) {
    let cols: usize = if count <= 1 {
        1
    } else if count >= 5 && area_w >= 620.0 {
        3
    } else {
        2
    };
    let total_gap = GRID_GAP * (cols.saturating_sub(1) as f32);
    let card_w = ((area_w - total_gap) / cols as f32).max(120.0);
    (cols, card_w)
}

fn card_height_for(win_count: usize) -> f32 {
    let rows = win_count.max(1) as f32;
    CARD_HEADER_H + 1.0 + 4.0 + rows * WIN_ROW_H + CARD_PAD_BOTTOM
}

/// Returns `(row_heights, total_content_height)` for the overview grid with `cols` columns.
pub(crate) fn compute_overview_rows(
    workspaces: &[OverviewWorkspaceItem],
    cols: usize,
) -> (Vec<f32>, f32) {
    let cols = cols.max(1);
    let mut row_heights = Vec::new();
    for chunk in workspaces.chunks(cols) {
        let max_h = chunk
            .iter()
            .map(|ws| card_height_for(ws.windows.len()))
            .fold(0.0f32, f32::max);
        row_heights.push(max_h);
    }
    let content_h =
        row_heights.iter().sum::<f32>() + GRID_GAP * (row_heights.len().saturating_sub(1) as f32);
    (row_heights, content_h)
}

pub fn draw_content(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    state: &AppState,
    popup: &mut PopupState,
) {
    let th = theme::active();
    let lang = state.lang();
    let s = strings(lang);
    let is_vi = lang == Lang::Vi;
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::Popup);

    let workspaces = state
        .wm
        .read()
        .map(|wm| collect_overview_workspaces(&wm))
        .unwrap_or_default();
    let total_wins: usize = workspaces.iter().map(|ws| ws.windows.len()).sum();

    // Header
    let title = if is_vi {
        "Tổng quan workspace"
    } else {
        "Workspace Overview"
    };
    let title_w = (ctx.measure_text(title, FontKind::Title13) + 12.0).max(120.0);
    surf.draw_text(
        ctx,
        title,
        D2D_RECT_F {
            left: 16.0,
            top: 8.0,
            right: (16.0 + title_w).min(w - 140.0),
            bottom: HEADER_H,
        },
        FontKind::Title13,
        th.text_bright,
        TextAlign::Left,
    );

    let summary = format!("{} WS · {} WIN", workspaces.len(), total_wins);
    let sum_w = (ctx.measure_text(&summary, FontKind::Small10Semi) + 14.0).max(74.0);
    let sum_left = (16.0 + title_w + 6.0).min((w - 48.0 - sum_w).max(16.0));
    let sum_r = D2D_RECT_F {
        left: sum_left,
        top: 13.0,
        right: sum_left + sum_w,
        bottom: 35.0,
    };
    if sum_r.right < w - 42.0 {
        surf.fill_rounded_rect(sum_r, 6.0, th.pill_bg);
        surf.stroke_rounded_rect(sum_r, 6.0, th.border_subtle, 1.0, None);
        surf.draw_text(
            ctx,
            &summary,
            sum_r,
            FontKind::Small10Semi,
            th.text_muted,
            TextAlign::Center,
        );
    }

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    common::draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: HEADER_H,
            right: w - 12.0,
            bottom: HEADER_H + 1.0,
        },
        th.divider,
    );

    let body_top = HEADER_H + 10.0;
    let body_bottom = (h - FOOTER_H - 4.0).max(body_top);
    let view_h = (body_bottom - body_top).max(1.0);

    if workspaces.is_empty() {
        popup.overview_max_scroll_y = 0.0;
        popup.overview_scroll_y = 0.0;
        surf.draw_text(
            ctx,
            s.no_windows,
            D2D_RECT_F {
                left: 16.0,
                top: body_top,
                right: w - 16.0,
                bottom: body_bottom,
            },
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        let base_area_w = (w - BODY_PAD * 2.0).max(120.0);
        let (base_cols, _) = compute_grid_layout(base_area_w, workspaces.len());
        let (mut row_heights, mut content_h) = compute_overview_rows(&workspaces, base_cols);
        let needs_scroll = (content_h - view_h) > 0.5;
        let area_w = (base_area_w - if needs_scroll { 8.0 } else { 0.0 }).max(120.0);
        let (cols, card_w) = compute_grid_layout(area_w, workspaces.len());
        if cols != base_cols {
            let (rh, ch) = compute_overview_rows(&workspaces, cols);
            row_heights = rh;
            content_h = ch;
        }
        popup.overview_max_scroll_y = (content_h - view_h).max(0.0);
        popup.overview_scroll_y = popup
            .overview_scroll_y
            .clamp(0.0, popup.overview_max_scroll_y);

        surf.push_clip(D2D_RECT_F {
            left: 0.0,
            top: body_top,
            right: w,
            bottom: body_bottom,
        });

        let mut y = body_top - popup.overview_scroll_y;
        for (row_idx, chunk) in workspaces.chunks(cols).enumerate() {
            let card_h = row_heights.get(row_idx).copied().unwrap_or(80.0);
            if y + card_h >= body_top - 4.0 && y <= body_bottom + 4.0 {
                for (col_idx, ws) in chunk.iter().enumerate() {
                    let x = BODY_PAD + col_idx as f32 * (card_w + GRID_GAP);
                    let card_r = D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + card_w,
                        bottom: y + card_h,
                    };
                    let header_r = D2D_RECT_F {
                        left: card_r.left,
                        top: card_r.top,
                        right: card_r.right,
                        bottom: card_r.top + CARD_HEADER_H,
                    };
                    let hdr_hover = is_hover(header_r);

                    // Card surface
                    if th.liquid_glass {
                        surf.draw_glass_control(
                            card_r,
                            11.0,
                            if ws.has_focus {
                                GlassControlStyle::Hover
                            } else {
                                GlassControlStyle::Regular
                            },
                        );
                        if ws.has_focus {
                            surf.stroke_rounded_rect(
                                card_r,
                                11.0,
                                th.ws_focused_border,
                                1.25,
                                None,
                            );
                        } else if ws.is_displayed {
                            surf.stroke_rounded_rect(
                                card_r,
                                11.0,
                                th.pill_focused_border,
                                1.0,
                                None,
                            );
                        }
                    } else {
                        let bg = if ws.has_focus {
                            th.ws_focused_a
                        } else {
                            th.card_bg
                        };
                        let border = if ws.has_focus {
                            th.ws_focused_border
                        } else if ws.is_displayed {
                            th.pill_focused_border
                        } else {
                            th.border_subtle
                        };
                        surf.fill_rounded_rect(card_r, 9.0, bg);
                        surf.stroke_rounded_rect(card_r, 9.0, border, 1.0, None);
                    }

                    // Card header hover tint
                    if hdr_hover {
                        surf.fill_rounded_rect(
                            D2D_RECT_F {
                                left: header_r.left + 3.0,
                                top: header_r.top + 3.0,
                                right: header_r.right - 3.0,
                                bottom: header_r.bottom - 1.0,
                            },
                            6.0,
                            th.card_hover,
                        );
                    }

                    // Workspace label pill
                    let badge_w =
                        (ctx.measure_text(&ws.label, FontKind::Small10Semi) + 14.0).max(28.0);
                    let badge_r = D2D_RECT_F {
                        left: card_r.left + 8.0,
                        top: card_r.top + 6.0,
                        right: (card_r.left + 8.0 + badge_w).min(card_r.right - 72.0),
                        bottom: card_r.top + CARD_HEADER_H - 6.0,
                    };
                    surf.fill_rounded_rect(
                        badge_r,
                        5.0,
                        if ws.has_focus {
                            th.pill_focused_bg
                        } else {
                            th.pill_bg
                        },
                    );
                    surf.stroke_rounded_rect(
                        badge_r,
                        5.0,
                        if ws.has_focus {
                            th.pill_focused_border
                        } else {
                            th.border_subtle
                        },
                        1.0,
                        None,
                    );
                    surf.draw_text(
                        ctx,
                        &ws.label,
                        badge_r,
                        FontKind::Small10Semi,
                        if ws.has_focus {
                            th.accent_cyan
                        } else {
                            th.text_bright
                        },
                        TextAlign::Center,
                    );

                    // Notification dot beside workspace badge
                    if ws.has_notification {
                        let dot_x = badge_r.right + 7.0;
                        let dot_y = (badge_r.top + badge_r.bottom) * 0.5;
                        if dot_x + 4.0 < card_r.right - 64.0 {
                            surf.fill_circle(dot_x, dot_y, 3.2, th.accent_warn);
                        }
                    }

                    // Meta on right: monitor tag + layout mode + window count
                    let meta = match ws.monitor_tag.as_deref() {
                        Some(mtag) => format!("{mtag} · {} · {}", ws.layout_tag, ws.windows.len()),
                        None => format!("{} · {}", ws.layout_tag, ws.windows.len()),
                    };
                    let meta_left = (badge_r.right + 14.0).min(card_r.right - 8.0);
                    surf.draw_text(
                        ctx,
                        &meta,
                        D2D_RECT_F {
                            left: meta_left,
                            top: card_r.top,
                            right: card_r.right - 10.0,
                            bottom: card_r.top + CARD_HEADER_H,
                        },
                        FontKind::Small10Semi,
                        th.text_muted,
                        TextAlign::Right,
                    );

                    if header_r.bottom > body_top && header_r.top < body_bottom {
                        let clipped = D2D_RECT_F {
                            left: header_r.left,
                            top: header_r.top.max(body_top),
                            right: header_r.right,
                            bottom: header_r.bottom.min(body_bottom),
                        };
                        popup.hits.push(HitRect {
                            rect: clipped,
                            action: HitAction::FocusWorkspace(ws.name.clone()),
                            tooltip: None,
                        });
                    }

                    surf.fill_rect(
                        D2D_RECT_F {
                            left: card_r.left + 8.0,
                            top: card_r.top + CARD_HEADER_H,
                            right: card_r.right - 8.0,
                            bottom: card_r.top + CARD_HEADER_H + 1.0,
                        },
                        th.divider,
                    );

                    // Window list inside card
                    let mut wy = card_r.top + CARD_HEADER_H + 5.0;
                    if ws.windows.is_empty() {
                        surf.draw_text(
                            ctx,
                            if is_vi { "Trống" } else { "Empty" },
                            D2D_RECT_F {
                                left: card_r.left + 10.0,
                                top: wy,
                                right: card_r.right - 10.0,
                                bottom: wy + WIN_ROW_H - 2.0,
                            },
                            FontKind::Small10,
                            th.text_muted,
                            TextAlign::Center,
                        );
                    } else {
                        for win in &ws.windows {
                            let wr = D2D_RECT_F {
                                left: card_r.left + 6.0,
                                top: wy,
                                right: card_r.right - 6.0,
                                bottom: wy + WIN_ROW_H - 2.0,
                            };
                            let wh = is_hover(wr);
                            if win.has_focus || wh {
                                let row_bg = if win.has_focus {
                                    th.pill_focused_bg
                                } else {
                                    th.card_hover
                                };
                                surf.fill_rounded_rect(wr, 6.0, row_bg);
                                if win.has_focus {
                                    surf.fill_rounded_rect(
                                        D2D_RECT_F {
                                            left: wr.left + 2.0,
                                            top: wr.top + 6.0,
                                            right: wr.left + 4.5,
                                            bottom: wr.bottom - 6.0,
                                        },
                                        1.2,
                                        th.accent_cyan,
                                    );
                                }
                            }

                            let icon_r = D2D_RECT_F {
                                left: wr.left + 8.0,
                                top: wr.top + 4.0,
                                right: wr.left + 28.0,
                                bottom: wr.top + 24.0,
                            };
                            draw_app_icon(
                                ctx,
                                surf,
                                &mut popup.app_icon_bmps,
                                win.hwnd,
                                &win.process_name,
                                icon_r,
                                if win.has_focus {
                                    th.accent_cyan
                                } else {
                                    th.text_muted
                                },
                            );

                            let mut text_right = wr.right - 8.0;
                            if win.is_minimized {
                                let min_r = D2D_RECT_F {
                                    left: text_right - 30.0,
                                    top: wr.top + 6.0,
                                    right: text_right,
                                    bottom: wr.bottom - 6.0,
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
                            if win.has_notification {
                                surf.fill_circle(
                                    text_right - 4.0,
                                    (wr.top + wr.bottom) * 0.5,
                                    3.2,
                                    th.accent_warn,
                                );
                                text_right -= 12.0;
                            }

                            let label = if !win.title.trim().is_empty() {
                                win.title.as_str()
                            } else if !win.process_name.trim().is_empty() {
                                win.process_name.as_str()
                            } else {
                                s.app_fallback
                            };
                            let text_left = wr.left + 34.0;
                            let text_col = if win.is_minimized {
                                th.text_muted
                            } else if win.has_focus {
                                th.text_bright
                            } else {
                                th.text
                            };
                            surf.draw_text(
                                ctx,
                                label,
                                D2D_RECT_F {
                                    left: text_left,
                                    top: wr.top,
                                    right: text_right.max(text_left),
                                    bottom: wr.bottom,
                                },
                                FontKind::Regular12,
                                text_col,
                                TextAlign::Left,
                            );

                            if wr.bottom > body_top && wr.top < body_bottom {
                                let clipped = D2D_RECT_F {
                                    left: wr.left,
                                    top: wr.top.max(body_top),
                                    right: wr.right,
                                    bottom: wr.bottom.min(body_bottom),
                                };
                                popup.hits.push(HitRect {
                                    rect: clipped,
                                    action: HitAction::OverviewWindow { hwnd: win.hwnd },
                                    tooltip: None,
                                });
                            }

                            wy += WIN_ROW_H;
                        }
                    }
                }
            }
            y += card_h + GRID_GAP;
        }

        surf.pop_clip();

        if needs_scroll {
            let thumb_h = (view_h * (view_h / content_h)).max(24.0);
            let frac = popup.overview_scroll_y / popup.overview_max_scroll_y;
            let ty = body_top + frac * (view_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: w - 8.0,
                    top: ty,
                    right: w - 4.0,
                    bottom: ty + thumb_h,
                },
                2.0,
                th.border_subtle,
            );
        }
    }

    // Footer
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: h - FOOTER_H,
            right: w - 12.0,
            bottom: h - FOOTER_H + 1.0,
        },
        th.divider,
    );
    let hint = if is_vi {
        "Click trái: Chuyển / Khôi phục · Click giữa: Đóng · Esc: Đóng"
    } else {
        "Left-click: Focus / Restore · Middle-click: Close · Esc: Close"
    };
    surf.draw_text(
        ctx,
        hint,
        D2D_RECT_F {
            left: 14.0,
            top: h - FOOTER_H + 1.0,
            right: w - 14.0,
            bottom: h,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let Some(surf) = popup.surface.take() else {
        return;
    };
    surf.begin();
    draw_content(ctx, &surf, state, popup);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}

impl UiShell {
    pub fn open_overview_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Overview, m);
        }
    }
}
