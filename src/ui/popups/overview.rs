use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NUMPAD1, VK_NUMPAD9, VK_RETURN, VK_RIGHT,
    VK_SPACE, VK_TAB, VK_UP,
};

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
const SEARCH_TOP: f32 = 46.0;
const SEARCH_BOTTOM: f32 = 78.0;
const DIVIDER_Y: f32 = 86.0;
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewNavDir {
    Next,
    Prev,
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OverviewTarget {
    Window { ws_name: String, hwnd: isize },
    Workspace(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OverviewNavItem {
    pub ws_idx: usize,
    pub win_idx: Option<usize>,
    pub target: OverviewTarget,
}

/// Flattens overview workspaces into keyboard-navigable items: each window row,
/// or a single workspace target for empty workspace cards.
pub fn build_overview_nav_items(workspaces: &[OverviewWorkspaceItem]) -> Vec<OverviewNavItem> {
    let mut items = Vec::new();
    for (ws_idx, ws) in workspaces.iter().enumerate() {
        if ws.windows.is_empty() {
            items.push(OverviewNavItem {
                ws_idx,
                win_idx: None,
                target: OverviewTarget::Workspace(ws.name.clone()),
            });
        } else {
            for (win_idx, win) in ws.windows.iter().enumerate() {
                items.push(OverviewNavItem {
                    ws_idx,
                    win_idx: Some(win_idx),
                    target: OverviewTarget::Window {
                        ws_name: ws.name.clone(),
                        hwnd: win.hwnd,
                    },
                });
            }
        }
    }
    items
}

/// Picks the default selected item when opening Overview (focused window -> focused workspace -> first item).
pub fn initial_overview_selection(workspaces: &[OverviewWorkspaceItem]) -> Option<usize> {
    let items = build_overview_nav_items(workspaces);
    if items.is_empty() {
        return None;
    }
    if let Some(idx) = items.iter().position(|it| {
        let ws = &workspaces[it.ws_idx];
        ws.has_focus && it.win_idx.is_some_and(|wi| ws.windows[wi].has_focus)
    }) {
        return Some(idx);
    }
    if let Some(idx) = items.iter().position(|it| {
        it.win_idx
            .is_some_and(|wi| workspaces[it.ws_idx].windows[wi].has_focus)
    }) {
        return Some(idx);
    }
    if let Some(idx) = items.iter().position(|it| workspaces[it.ws_idx].has_focus) {
        return Some(idx);
    }
    Some(0)
}

/// Clamps an existing selection index to the current selectable item count.
pub fn clamp_overview_selection(selected: Option<usize>, item_count: usize) -> Option<usize> {
    if item_count == 0 {
        None
    } else {
        selected.map(|idx| idx.min(item_count - 1))
    }
}

/// Moves keyboard selection in the Overview grid with safe wrap-around.
pub fn step_overview_selection(
    workspaces: &[OverviewWorkspaceItem],
    cols: usize,
    current: Option<usize>,
    dir: OverviewNavDir,
) -> Option<usize> {
    let items = build_overview_nav_items(workspaces);
    let len = items.len();
    if len == 0 {
        return None;
    }
    let Some(cur_idx) = current.map(|i| i.min(len - 1)) else {
        return Some(match dir {
            OverviewNavDir::Prev | OverviewNavDir::Up | OverviewNavDir::Left => len - 1,
            OverviewNavDir::Next | OverviewNavDir::Down | OverviewNavDir::Right => 0,
        });
    };

    let ws_count = workspaces.len();
    let eff_cols = cols.max(1).min(ws_count);
    let cur = &items[cur_idx];

    let first_in_ws =
        |ws_idx: usize| -> usize { items.iter().position(|it| it.ws_idx == ws_idx).unwrap_or(0) };
    let last_in_ws = |ws_idx: usize| -> usize {
        items
            .iter()
            .rposition(|it| it.ws_idx == ws_idx)
            .unwrap_or(len - 1)
    };
    let nth_in_ws = |ws_idx: usize, row: usize| -> usize {
        let first = first_in_ws(ws_idx);
        let last = last_in_ws(ws_idx);
        (first + row).min(last)
    };

    let next = match dir {
        OverviewNavDir::Next => (cur_idx + 1) % len,
        OverviewNavDir::Prev => (cur_idx + len - 1) % len,
        OverviewNavDir::Right => {
            if ws_count <= 1 {
                (cur_idx + 1) % len
            } else {
                let target_ws = (cur.ws_idx + 1) % ws_count;
                nth_in_ws(target_ws, cur.win_idx.unwrap_or(0))
            }
        }
        OverviewNavDir::Left => {
            if ws_count <= 1 {
                (cur_idx + len - 1) % len
            } else {
                let target_ws = (cur.ws_idx + ws_count - 1) % ws_count;
                nth_in_ws(target_ws, cur.win_idx.unwrap_or(0))
            }
        }
        OverviewNavDir::Down => {
            if cur_idx + 1 < len && items[cur_idx + 1].ws_idx == cur.ws_idx {
                cur_idx + 1
            } else if cur.ws_idx + eff_cols < ws_count {
                first_in_ws(cur.ws_idx + eff_cols)
            } else {
                let next_col = (cur.ws_idx % eff_cols + 1) % eff_cols;
                first_in_ws(next_col)
            }
        }
        OverviewNavDir::Up => {
            if cur_idx > 0 && items[cur_idx - 1].ws_idx == cur.ws_idx {
                cur_idx - 1
            } else if cur.ws_idx >= eff_cols {
                last_in_ws(cur.ws_idx - eff_cols)
            } else {
                let prev_col = (cur.ws_idx % eff_cols + eff_cols - 1) % eff_cols;
                let mut target_ws = prev_col;
                while target_ws + eff_cols < ws_count {
                    target_ws += eff_cols;
                }
                last_in_ws(target_ws)
            }
        }
    };
    Some(next)
}

/// Maps a hovered overview `HitAction` to its navigable item index (syncing mouse & keyboard highlight).
pub fn overview_selection_for_hit(
    workspaces: &[OverviewWorkspaceItem],
    action: &HitAction,
) -> Option<usize> {
    let items = build_overview_nav_items(workspaces);
    match action {
        HitAction::OverviewWindow { hwnd } => items.iter().position(
            |it| matches!(it.target, OverviewTarget::Window { hwnd: h, .. } if h == *hwnd),
        ),
        HitAction::FocusWorkspace(name) => items
            .iter()
            .position(|it| matches!(&it.target, OverviewTarget::Workspace(n) if n == name)),
        _ => None,
    }
}

/// Resolves quick-jump digit keys `1`..=`9` to workspace names `"1"`..=`"9"` (protecting `0` desk).
pub fn overview_digit_workspace(digit: u8) -> Option<String> {
    (1..=9).contains(&digit).then(|| digit.to_string())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverviewKeyAction {
    ClosePopup,
    ExitAndClearFilter,
    EnterSearch,
    Navigate(OverviewNavDir),
    ActivateSelected,
    CloseSelected,
    JumpDigit(u8),
    Backspace,
    ClearQuery,
    PasteQuery,
}

/// Resolves `WM_KEYDOWN` for `PopupKind::Overview`, preserving F39 navigation when not filtering
/// and enabling live search editing (`/` or `Ctrl+F`, `Esc` clears filter before closing).
pub fn resolve_overview_key(
    vk: u16,
    ctrl_down: bool,
    alt_down: bool,
    shift_down: bool,
    search_active: bool,
    has_query_or_ime: bool,
) -> Option<OverviewKeyAction> {
    if vk == VK_ESCAPE.0 {
        return Some(if search_active || has_query_or_ime {
            OverviewKeyAction::ExitAndClearFilter
        } else {
            OverviewKeyAction::ClosePopup
        });
    }
    if alt_down {
        return None;
    }
    if ctrl_down && !shift_down && vk == b'F' as u16 {
        return Some(OverviewKeyAction::EnterSearch);
    }
    if search_active {
        if ctrl_down {
            return match vk {
                v if v == VK_BACK.0 => Some(OverviewKeyAction::ClearQuery),
                v if v == b'V' as u16 => Some(OverviewKeyAction::PasteQuery),
                _ => None,
            };
        }
        return match vk {
            v if v == VK_TAB.0 => Some(OverviewKeyAction::Navigate(if shift_down {
                OverviewNavDir::Prev
            } else {
                OverviewNavDir::Next
            })),
            v if v == VK_LEFT.0 => Some(OverviewKeyAction::Navigate(OverviewNavDir::Left)),
            v if v == VK_RIGHT.0 => Some(OverviewKeyAction::Navigate(OverviewNavDir::Right)),
            v if v == VK_UP.0 => Some(OverviewKeyAction::Navigate(OverviewNavDir::Up)),
            v if v == VK_DOWN.0 => Some(OverviewKeyAction::Navigate(OverviewNavDir::Down)),
            v if v == VK_RETURN.0 => Some(OverviewKeyAction::ActivateSelected),
            v if v == VK_BACK.0 => Some(OverviewKeyAction::Backspace),
            _ => None,
        };
    }
    if ctrl_down {
        return None;
    }
    match vk {
        v if v == VK_TAB.0 => Some(OverviewKeyAction::Navigate(if shift_down {
            OverviewNavDir::Prev
        } else {
            OverviewNavDir::Next
        })),
        v if v == VK_LEFT.0 || v == b'H' as u16 => {
            Some(OverviewKeyAction::Navigate(OverviewNavDir::Left))
        }
        v if v == VK_RIGHT.0 || v == b'L' as u16 => {
            Some(OverviewKeyAction::Navigate(OverviewNavDir::Right))
        }
        v if v == VK_UP.0 || v == b'K' as u16 => {
            Some(OverviewKeyAction::Navigate(OverviewNavDir::Up))
        }
        v if v == VK_DOWN.0 || v == b'J' as u16 => {
            Some(OverviewKeyAction::Navigate(OverviewNavDir::Down))
        }
        v if v == VK_RETURN.0 || v == VK_SPACE.0 => Some(OverviewKeyAction::ActivateSelected),
        v if v == VK_DELETE.0 || v == VK_BACK.0 => Some(OverviewKeyAction::CloseSelected),
        v if (b'1' as u16..=b'9' as u16).contains(&v) => {
            Some(OverviewKeyAction::JumpDigit((v - b'0' as u16) as u8))
        }
        v if (VK_NUMPAD1.0..=VK_NUMPAD9.0).contains(&v) => {
            Some(OverviewKeyAction::JumpDigit((v - VK_NUMPAD1.0 + 1) as u8))
        }
        _ => None,
    }
}

/// Filters overview workspaces using whitespace-separated case-insensitive tokens across
/// window title, process name, workspace name/label, and monitor tag.
/// Keeps all windows of a workspace when workspace metadata matches every token; otherwise
/// keeps only matching windows. Preserves the `0` desk guard.
pub fn filter_overview_workspaces(
    workspaces: &[OverviewWorkspaceItem],
    query: &str,
) -> Vec<OverviewWorkspaceItem> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return workspaces
            .iter()
            .filter(|ws| !(is_desk_name(&ws.name) && ws.windows.is_empty()))
            .cloned()
            .collect();
    }
    let mut out = Vec::new();
    for ws in workspaces {
        if is_desk_name(&ws.name) && ws.windows.is_empty() {
            continue;
        }
        let ws_name = ws.name.to_lowercase();
        let ws_label = ws.label.to_lowercase();
        let ws_mon = ws
            .monitor_tag
            .as_deref()
            .map(str::to_lowercase)
            .unwrap_or_default();
        let ws_has = |t: &str| ws_name.contains(t) || ws_label.contains(t) || ws_mon.contains(t);
        if terms.iter().all(|t| ws_has(t)) {
            out.push(ws.clone());
            continue;
        }
        let matched_windows: Vec<OverviewWindowItem> = ws
            .windows
            .iter()
            .filter(|win| {
                let title = win.title.to_lowercase();
                let proc_name = win.process_name.to_lowercase();
                terms.iter().all(|t| {
                    title.contains(t.as_str()) || proc_name.contains(t.as_str()) || ws_has(t)
                })
            })
            .cloned()
            .collect();
        if !matched_windows.is_empty() {
            let mut copy = ws.clone();
            copy.windows = matched_windows;
            out.push(copy);
        }
    }
    out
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

    common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    let all_workspaces = state
        .wm
        .read()
        .map(|wm| collect_overview_workspaces(&wm))
        .unwrap_or_default();
    let total_ws = all_workspaces.len();
    let total_wins: usize = all_workspaces.iter().map(|ws| ws.windows.len()).sum();
    let full_query =
        crate::ui::ime::effective_query(&popup.overview_query, &popup.overview_ime_comp);
    let is_empty_q = full_query.is_empty();
    let workspaces = filter_overview_workspaces(&all_workspaces, &full_query);
    let filtered_wins: usize = workspaces.iter().map(|ws| ws.windows.len()).sum();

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

    let summary = format!("{total_ws} WS · {total_wins} WIN");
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

    // Live filter bar
    let search_r = D2D_RECT_F {
        left: 12.0,
        top: SEARCH_TOP,
        right: w - 12.0,
        bottom: SEARCH_BOTTOM,
    };
    let search_hover = is_hover(search_r);
    if th.liquid_glass {
        surf.draw_glass_control(
            search_r,
            11.0,
            if popup.overview_search_active {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Container
            },
        );
        if popup.overview_search_active {
            surf.stroke_rounded_rect(search_r, 11.0, th.accent_cyan, 1.25, None);
        } else if !is_empty_q || search_hover {
            surf.stroke_rounded_rect(search_r, 11.0, th.pill_focused_border, 1.0, None);
        }
    } else {
        let border = if popup.overview_search_active {
            th.accent_cyan
        } else if !is_empty_q || search_hover {
            th.pill_focused_border
        } else {
            th.border_subtle
        };
        surf.fill_rounded_rect(search_r, 8.0, th.input_bg);
        surf.stroke_rounded_rect(search_r, 8.0, border, 1.0, None);
    }
    popup.hits.push(HitRect {
        rect: search_r,
        action: HitAction::OverviewFocusSearch,
        tooltip: None,
    });

    let badge_lbl = if !is_empty_q {
        format!(
            "{}/{total_ws} WS · {filtered_wins}/{total_wins}",
            workspaces.len()
        )
    } else if popup.overview_search_active {
        if is_vi {
            "Esc: Xóa".to_string()
        } else {
            "Esc: Exit".to_string()
        }
    } else {
        "/ · Ctrl+F".to_string()
    };
    let badge_w = (ctx.measure_text(&badge_lbl, FontKind::Small10Semi) + 12.0).max(52.0);
    let badge_r = D2D_RECT_F {
        left: (search_r.right - 6.0 - badge_w).max(search_r.left + 40.0),
        top: search_r.top + 6.0,
        right: search_r.right - 6.0,
        bottom: search_r.bottom - 6.0,
    };
    let badge_rad = if th.liquid_glass { 7.0 } else { 5.0 };
    surf.fill_rounded_rect(badge_r, badge_rad, th.pill_bg);
    surf.stroke_rounded_rect(badge_r, badge_rad, th.border_subtle, 1.0, None);
    let badge_col = if is_empty_q {
        th.text_muted
    } else if workspaces.is_empty() {
        th.accent_warn
    } else {
        th.accent_cyan
    };
    surf.draw_text(
        ctx,
        &badge_lbl,
        badge_r,
        FontKind::Small10Semi,
        badge_col,
        TextAlign::Center,
    );

    let text_r = D2D_RECT_F {
        left: search_r.left + 11.0,
        top: search_r.top,
        right: (badge_r.left - 8.0).max(search_r.left + 20.0),
        bottom: search_r.bottom,
    };
    let shown_q = if is_empty_q {
        if popup.overview_search_active {
            s.overview_search_active_placeholder
        } else {
            s.overview_search_placeholder
        }
    } else {
        full_query.as_str()
    };
    let (draw_r, full_w) = if is_empty_q {
        (text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_query, FontKind::Regular12);
        let (dr, _) = common::single_line_input_layout(text_r, fw);
        (dr, fw)
    };
    surf.push_clip(text_r);
    surf.draw_text(
        ctx,
        shown_q,
        draw_r,
        FontKind::Regular12,
        if is_empty_q {
            th.text_muted
        } else {
            th.text_bright
        },
        TextAlign::Left,
    );
    if !popup.overview_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.overview_query, FontKind::Regular12);
        let u0 = (draw_r.left + base_w)
            .max(text_r.left)
            .min(text_r.right - 2.0);
        let u1 = (draw_r.left + full_w).min(text_r.right - 2.0);
        if u1 > u0 {
            surf.draw_line(
                (u0, search_r.bottom - 7.0),
                (u1, search_r.bottom - 7.0),
                th.accent_cyan,
                1.2,
                None,
            );
        }
    }
    surf.pop_clip();

    if popup.overview_search_active {
        let caret_x = if is_empty_q {
            text_r.left
        } else {
            (draw_r.left + full_w + 1.5).clamp(text_r.left, text_r.right - 2.0)
        };
        let caret_r = D2D_RECT_F {
            left: caret_x,
            top: search_r.top + 8.0,
            right: caret_x + 1.5,
            bottom: search_r.bottom - 8.0,
        };
        surf.fill_rect(caret_r, th.accent_cyan);
        popup.ime_caret_rect = Some(caret_r);
    } else {
        popup.ime_caret_rect = None;
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: DIVIDER_Y,
            right: w - 12.0,
            bottom: DIVIDER_Y + 1.0,
        },
        th.divider,
    );

    let body_top = DIVIDER_Y + 8.0;
    let body_bottom = (h - FOOTER_H - 4.0).max(body_top);
    let view_h = (body_bottom - body_top).max(1.0);

    if workspaces.is_empty() {
        popup.overview_max_scroll_y = 0.0;
        popup.overview_scroll_y = 0.0;
        popup.overview_selected = None;
        popup.overview_cols = 1;
        popup.overview_follow_selected = false;
        let empty_msg = if all_workspaces.is_empty() {
            s.no_windows
        } else {
            s.overview_no_matches
        };
        surf.draw_text(
            ctx,
            empty_msg,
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
        popup.overview_cols = cols;
        popup.overview_max_scroll_y = (content_h - view_h).max(0.0);
        popup.overview_scroll_y = popup
            .overview_scroll_y
            .clamp(0.0, popup.overview_max_scroll_y);

        let nav_items = build_overview_nav_items(&workspaces);
        popup.overview_selected =
            clamp_overview_selection(popup.overview_selected, nav_items.len());
        let selected_item = popup
            .overview_selected
            .and_then(|idx| nav_items.get(idx))
            .map(|it| (it.ws_idx, it.win_idx));

        if popup.overview_follow_selected {
            if let Some((sel_ws, sel_win)) = selected_item {
                let row = sel_ws / cols;
                let card_y: f32 =
                    row_heights.iter().take(row).sum::<f32>() + GRID_GAP * (row as f32);
                let row_idx = sel_win.unwrap_or(0) as f32;
                let item_top = card_y + CARD_HEADER_H + 5.0 + row_idx * WIN_ROW_H;
                let item_bottom = item_top + WIN_ROW_H;
                let vis_top = if sel_win.is_none_or(|w| w == 0) {
                    card_y
                } else {
                    item_top
                };
                if vis_top < popup.overview_scroll_y {
                    popup.overview_scroll_y = vis_top;
                } else if item_bottom > popup.overview_scroll_y + view_h {
                    popup.overview_scroll_y = item_bottom - view_h;
                }
                popup.overview_scroll_y = popup
                    .overview_scroll_y
                    .clamp(0.0, popup.overview_max_scroll_y);
            }
            popup.overview_follow_selected = false;
        }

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
                    let ws_idx = row_idx * cols + col_idx;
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
                    let hdr_hover = {
                        let top = header_r.top.max(body_top);
                        let bottom = header_r.bottom.min(body_bottom);
                        bottom > top
                            && is_hover(D2D_RECT_F {
                                top,
                                bottom,
                                ..header_r
                            })
                    };

                    // Card surface
                    if th.liquid_glass {
                        surf.draw_glass_control(
                            card_r,
                            12.0,
                            if ws.has_focus {
                                GlassControlStyle::Hover
                            } else {
                                GlassControlStyle::Regular
                            },
                        );
                        if ws.has_focus {
                            surf.stroke_rounded_rect(
                                card_r,
                                12.0,
                                th.ws_focused_border,
                                1.25,
                                None,
                            );
                        } else if ws.is_displayed {
                            surf.stroke_rounded_rect(
                                card_r,
                                12.0,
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

                    // Meta on right: monitor tag + layout mode + window count
                    let meta = match ws.monitor_tag.as_deref() {
                        Some(mtag) => format!("{mtag} · {} · {}", ws.layout_tag, ws.windows.len()),
                        None => format!("{} · {}", ws.layout_tag, ws.windows.len()),
                    };
                    let meta_w = ctx.measure_text(&meta, FontKind::Small10Semi) + 6.0;
                    let meta_reserve = (meta_w + 18.0).min(card_w * 0.52);

                    // Workspace label pill
                    let badge_w =
                        (ctx.measure_text(&ws.label, FontKind::Small10Semi) + 14.0).max(28.0);
                    let badge_r = D2D_RECT_F {
                        left: card_r.left + 8.0,
                        top: card_r.top + 6.0,
                        right: (card_r.left + 8.0 + badge_w)
                            .min((card_r.right - meta_reserve).max(card_r.left + 36.0)),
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
                            if th.liquid_glass {
                                th.prominent_text
                            } else {
                                th.accent_cyan
                            }
                        } else {
                            th.text_bright
                        },
                        TextAlign::Center,
                    );

                    // Notification dot beside workspace badge
                    if ws.has_notification {
                        let dot_x = badge_r.right + 7.0;
                        let dot_y = (badge_r.top + badge_r.bottom) * 0.5;
                        if dot_x + 4.0 < card_r.right - meta_reserve + 6.0 {
                            surf.fill_circle(dot_x, dot_y, 3.2, th.accent_warn);
                        }
                    }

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
                        let empty_r = D2D_RECT_F {
                            left: card_r.left + 6.0,
                            top: wy,
                            right: card_r.right - 6.0,
                            bottom: wy + WIN_ROW_H - 2.0,
                        };
                        let is_selected = selected_item == Some((ws_idx, None));
                        let eh = {
                            let top = empty_r.top.max(body_top);
                            let bottom = empty_r.bottom.min(body_bottom);
                            bottom > top
                                && is_hover(D2D_RECT_F {
                                    top,
                                    bottom,
                                    ..empty_r
                                })
                        };
                        if is_selected {
                            if th.liquid_glass {
                                surf.draw_glass_control(empty_r, 7.0, GlassControlStyle::Prominent);
                            } else {
                                surf.fill_rounded_rect(empty_r, 6.0, th.pill_focused_bg);
                                surf.stroke_rounded_rect(empty_r, 6.0, th.accent_cyan, 1.5, None);
                            }
                        } else if eh {
                            surf.fill_rounded_rect(empty_r, 6.0, th.card_hover);
                        }
                        surf.draw_text(
                            ctx,
                            if is_vi { "Trống" } else { "Empty" },
                            empty_r,
                            FontKind::Small10,
                            if is_selected {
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
                        if empty_r.bottom > body_top && empty_r.top < body_bottom {
                            let clipped = D2D_RECT_F {
                                left: empty_r.left,
                                top: empty_r.top.max(body_top),
                                right: empty_r.right,
                                bottom: empty_r.bottom.min(body_bottom),
                            };
                            popup.hits.push(HitRect {
                                rect: clipped,
                                action: HitAction::FocusWorkspace(ws.name.clone()),
                                tooltip: None,
                            });
                        }
                    } else {
                        for (win_idx, win) in ws.windows.iter().enumerate() {
                            let wr = D2D_RECT_F {
                                left: card_r.left + 6.0,
                                top: wy,
                                right: card_r.right - 6.0,
                                bottom: wy + WIN_ROW_H - 2.0,
                            };
                            let is_selected = selected_item == Some((ws_idx, Some(win_idx)));
                            let wh = {
                                let top = wr.top.max(body_top);
                                let bottom = wr.bottom.min(body_bottom);
                                bottom > top && is_hover(D2D_RECT_F { top, bottom, ..wr })
                            };
                            let on_apple_sel = is_selected && th.liquid_glass;
                            if is_selected {
                                if th.liquid_glass {
                                    surf.draw_glass_control(wr, 7.0, GlassControlStyle::Prominent);
                                } else {
                                    surf.fill_rounded_rect(wr, 6.0, th.pill_focused_bg);
                                    surf.stroke_rounded_rect(wr, 6.0, th.accent_cyan, 1.5, None);
                                }
                                surf.fill_rounded_rect(
                                    D2D_RECT_F {
                                        left: wr.left + 2.0,
                                        top: wr.top + 6.0,
                                        right: wr.left + 4.5,
                                        bottom: wr.bottom - 6.0,
                                    },
                                    1.2,
                                    if on_apple_sel {
                                        th.prominent_text
                                    } else {
                                        th.accent_cyan
                                    },
                                );
                            } else if win.has_focus || wh {
                                let row_bg = if win.has_focus {
                                    th.pill_bg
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
                                if on_apple_sel {
                                    th.prominent_text
                                } else if win.has_focus {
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
                            if win.has_notification {
                                surf.fill_circle(
                                    text_right - 4.0,
                                    (wr.top + wr.bottom) * 0.5,
                                    3.2,
                                    if on_apple_sel {
                                        th.prominent_text
                                    } else {
                                        th.accent_warn
                                    },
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
                            let text_col = if on_apple_sel {
                                th.prominent_text
                            } else if win.is_minimized {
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
                common::scrollbar_color(&th),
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
    let hint = if popup.overview_search_active {
        s.overview_search_hint
    } else {
        s.overview_hint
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
    crate::ui::popups::common::draw_active_toast(ctx, &surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}

impl UiShell {
    pub fn open_overview_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Overview, m);
        }
    }

    fn overview_workspaces(&self) -> Vec<OverviewWorkspaceItem> {
        let all = self
            .svc
            .state
            .wm
            .read()
            .map(|wm| collect_overview_workspaces(&wm))
            .unwrap_or_default();
        let full_query = crate::ui::ime::effective_query(
            &self.popup.overview_query,
            &self.popup.overview_ime_comp,
        );
        filter_overview_workspaces(&all, &full_query)
    }

    pub fn overview_enter_search(&mut self) {
        self.popup.overview_search_active = true;
        self.render_popup();
    }

    pub fn overview_exit_and_clear_filter(&mut self) {
        self.popup.clear_overview_filter();
        let all = self.overview_workspaces();
        self.popup.overview_selected = initial_overview_selection(&all);
        self.popup.overview_follow_selected = true;
        self.render_popup();
    }

    pub fn on_overview_filter_changed(&mut self) {
        let filtered = self.overview_workspaces();
        self.popup.overview_scroll_y = 0.0;
        self.popup.overview_selected = initial_overview_selection(&filtered);
        self.popup.overview_follow_selected = true;
        self.render_popup();
    }

    pub fn overview_navigate(&mut self, dir: OverviewNavDir) {
        let workspaces = self.overview_workspaces();
        let next = step_overview_selection(
            &workspaces,
            self.popup.overview_cols,
            self.popup.overview_selected,
            dir,
        );
        self.popup.hover_pt = None;
        self.popup.overview_selected = next;
        self.popup.overview_follow_selected = true;
        self.render_popup();
    }

    pub fn overview_activate_selected(&mut self) {
        let workspaces = self.overview_workspaces();
        let items = build_overview_nav_items(&workspaces);
        let Some(item) = self.popup.overview_selected.and_then(|idx| items.get(idx)) else {
            return;
        };
        match &item.target {
            OverviewTarget::Window { hwnd, .. } => {
                self.handle_action(
                    HitAction::OverviewWindow { hwnd: *hwnd },
                    None,
                    false,
                    false,
                );
            }
            OverviewTarget::Workspace(name) => {
                self.handle_action(HitAction::FocusWorkspace(name.clone()), None, false, false);
            }
        }
    }

    pub fn overview_close_selected(&mut self) {
        let workspaces = self.overview_workspaces();
        let items = build_overview_nav_items(&workspaces);
        let Some(item) = self.popup.overview_selected.and_then(|idx| items.get(idx)) else {
            return;
        };
        if let OverviewTarget::Window { hwnd, .. } = item.target {
            self.handle_action(HitAction::OverviewWindow { hwnd }, None, false, true);
        }
    }

    pub fn overview_jump_digit(&mut self, digit: u8) {
        if let Some(name) = overview_digit_workspace(digit) {
            self.handle_action(HitAction::FocusWorkspace(name), None, false, false);
        }
    }

    pub fn overview_sync_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(action) = UiShell::hit_test(&self.popup.hits, x, y).map(|h| h.action.clone())
        else {
            return false;
        };
        let workspaces = self.overview_workspaces();
        let Some(idx) = overview_selection_for_hit(&workspaces, &action) else {
            return false;
        };
        if self.popup.overview_selected == Some(idx) {
            return false;
        }
        self.popup.overview_selected = Some(idx);
        self.popup.overview_follow_selected = false;
        true
    }
}
