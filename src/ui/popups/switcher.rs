use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_TAB, VK_UP,
};

use crate::core::i18n::{strings, Lang};
use crate::core::state::{AppState, SwitcherEntry};
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::app_icon::draw_app_icon;
use crate::ui::{HitAction, HitRect, PopupState};

const ROW_H: f32 = 38.0;
const FOOTER_H: f32 = 28.0;
const SEARCH_TOP: f32 = 44.0;
const SEARCH_BOTTOM: f32 = 72.0;
const LIST_TOP: f32 = 78.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwitcherKeyAction {
    ClosePopup,
    ClearFilter,
    MoveSelection(isize),
    ToggleScope,
    CommitSelected,
    CloseSelected,
    Backspace,
    ClearQuery,
    PasteQuery,
}

pub fn resolve_switcher_key(
    vk: u16,
    ctrl_down: bool,
    alt_down: bool,
    shift_down: bool,
    has_filter: bool,
) -> Option<SwitcherKeyAction> {
    if vk == VK_ESCAPE.0 {
        return Some(if has_filter {
            SwitcherKeyAction::ClearFilter
        } else {
            SwitcherKeyAction::ClosePopup
        });
    }
    if alt_down {
        return None;
    }
    if ctrl_down {
        return match vk {
            x if x == VK_TAB.0 => Some(SwitcherKeyAction::ToggleScope),
            x if x == b'P' as u16 => Some(SwitcherKeyAction::MoveSelection(-1)),
            x if x == b'N' as u16 => Some(SwitcherKeyAction::MoveSelection(1)),
            x if x == VK_BACK.0 => Some(SwitcherKeyAction::ClearQuery),
            x if x == b'V' as u16 => Some(SwitcherKeyAction::PasteQuery),
            _ => None,
        };
    }
    match vk {
        x if x == VK_UP.0 => Some(SwitcherKeyAction::MoveSelection(-1)),
        x if x == VK_DOWN.0 => Some(SwitcherKeyAction::MoveSelection(1)),
        x if x == VK_TAB.0 => Some(SwitcherKeyAction::MoveSelection(if shift_down {
            -1
        } else {
            1
        })),
        x if x == VK_RETURN.0 => Some(SwitcherKeyAction::CommitSelected),
        x if x == VK_DELETE.0 => Some(SwitcherKeyAction::CloseSelected),
        x if x == VK_BACK.0 => Some(SwitcherKeyAction::Backspace),
        _ => None,
    }
}

/// Filters switcher entries by multi-token case-insensitive query and optional workspace scope.
/// Returns indices into `entries`.
pub fn filter_switcher_entries(
    entries: &[SwitcherEntry],
    query: &str,
    ws_only: Option<&str>,
) -> Vec<usize> {
    let tokens: Vec<String> = query.split_whitespace().map(|t| t.to_lowercase()).collect();
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            if let Some(ws) = ws_only {
                let in_ws = e.workspace_name.eq_ignore_ascii_case(ws)
                    || e.workspace_label.eq_ignore_ascii_case(ws);
                let sticky_here = e.is_sticky && e.on_focused_monitor;
                if !in_ws && !sticky_here {
                    return false;
                }
            }
            if tokens.is_empty() {
                return true;
            }
            let title_l = e.title.to_lowercase();
            let proc_l = e.process_name.to_lowercase();
            let wsl_l = e.workspace_label.to_lowercase();
            let wsn_l = e.workspace_name.to_lowercase();
            tokens.iter().all(|tok| {
                title_l.contains(tok)
                    || proc_l.contains(tok)
                    || wsl_l.contains(tok)
                    || wsn_l.contains(tok)
            })
        })
        .map(|(i, _)| i)
        .collect()
}

pub fn filtered_indices(popup: &PopupState) -> Vec<usize> {
    let eff = crate::ui::ime::effective_query(&popup.switcher_query, &popup.switcher_ime_comp);
    let ws_scope = if popup.switcher_workspace_only {
        popup.switcher_focused_ws.as_deref()
    } else {
        None
    };
    filter_switcher_entries(&popup.switcher_entries, &eff, ws_scope)
}

pub fn selected_filtered_entry(popup: &PopupState) -> Option<&SwitcherEntry> {
    let indices = filtered_indices(popup);
    if indices.is_empty() {
        return None;
    }
    let pos = popup.switcher_selected.min(indices.len() - 1);
    popup.switcher_entries.get(indices[pos])
}

pub fn switcher_split_x(w: f32) -> f32 {
    (w * 0.45).clamp(240.0, 356.0)
}

/// Logical rect for the right-column live DWM thumbnail preview frame.
pub fn switcher_preview_box(w: f32, h: f32) -> D2D_RECT_F {
    let split_x = switcher_split_x(w);
    let left = split_x + 12.0;
    let right = (w - 16.0).max(left + 40.0);
    let top = 48.0;
    let bottom = (h - FOOTER_H - 78.0).max(top + 80.0);
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let th = theme::active();
    let lang = state.lang();
    let s = strings(lang);
    let indices = filtered_indices(popup);
    let total_len = popup.switcher_entries.len();
    let eff_query =
        crate::ui::ime::effective_query(&popup.switcher_query, &popup.switcher_ime_comp);
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let split_x = switcher_split_x(w);
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.begin();
    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    let title = if lang == Lang::Vi {
        "Chuyển cửa sổ"
    } else {
        "Switch Window"
    };

    // Scope pill only when a real focused workspace is present (keeps empty-state hits clean).
    let mut header_right = split_x - 10.0;
    if let Some(ws_name) = popup.switcher_focused_ws.clone() {
        let scope_label = if popup.switcher_workspace_only {
            format!("WS {ws_name}")
        } else if lang == Lang::Vi {
            "Tất cả".to_string()
        } else {
            "All".to_string()
        };
        let scope_w =
            (ctx.measure_text(&scope_label, FontKind::Small10Semi) + 18.0).clamp(48.0, 96.0);
        let scope_r = D2D_RECT_F {
            left: (header_right - scope_w).max(140.0),
            top: 9.0,
            right: header_right,
            bottom: 31.0,
        };
        let active = popup.switcher_workspace_only;
        let hov = is_hover(scope_r);
        let rad = if th.liquid_glass { 10.0 } else { 6.0 };
        if th.liquid_glass {
            surf.draw_glass_control(
                scope_r,
                rad,
                if active {
                    GlassControlStyle::Prominent
                } else if hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            surf.fill_rounded_rect(
                scope_r,
                rad,
                if active {
                    th.pill_focused_bg
                } else if hov {
                    th.card_hover
                } else {
                    th.pill_bg
                },
            );
            surf.stroke_rounded_rect(
                scope_r,
                rad,
                if active {
                    th.pill_focused_border
                } else {
                    th.border_subtle
                },
                1.0,
                None,
            );
        }
        surf.draw_text(
            ctx,
            &scope_label,
            scope_r,
            FontKind::Small10Semi,
            if active && th.liquid_glass {
                th.prominent_text
            } else if active {
                th.accent_cyan
            } else {
                th.text_muted
            },
            TextAlign::Center,
        );
        popup.hits.push(HitRect {
            rect: scope_r,
            action: HitAction::SwitcherToggleScope,
            tooltip: None,
        });
        header_right = scope_r.left - 8.0;
    }

    let is_filtered = !eff_query.trim().is_empty() || popup.switcher_workspace_only;
    let header_title = if is_filtered && total_len > 0 {
        format!("{title} ({}/{total_len})", indices.len())
    } else {
        title.to_string()
    };
    surf.draw_text(
        ctx,
        &header_title,
        D2D_RECT_F {
            left: 14.0,
            top: 0.0,
            right: header_right.max(24.0),
            bottom: 40.0,
        },
        FontKind::Semi12,
        th.text_bright,
        TextAlign::Left,
    );

    // Search input box (hidden in Alt+Tab mode where holding Alt prevents typing)
    let list_top = if popup.switcher_alt_mode {
        SEARCH_TOP
    } else {
        let search_r = D2D_RECT_F {
            left: 10.0,
            top: SEARCH_TOP,
            right: split_x - 10.0,
            bottom: SEARCH_BOTTOM,
        };
        surf.fill_rounded_rect(
            search_r,
            if th.liquid_glass { 10.0 } else { 7.0 },
            th.card_bg,
        );
        surf.stroke_rounded_rect(
            search_r,
            if th.liquid_glass { 10.0 } else { 7.0 },
            if !eff_query.is_empty() {
                th.accent_cyan
            } else {
                th.border_subtle
            },
            1.0,
            None,
        );
        let placeholder = if lang == Lang::Vi {
            "Gõ để lọc..."
        } else {
            "Type to filter..."
        };
        let search_text_r = D2D_RECT_F {
            left: search_r.left + 10.0,
            top: search_r.top,
            right: search_r.right - 10.0,
            bottom: search_r.bottom,
        };
        if eff_query.is_empty() {
            surf.draw_text(
                ctx,
                placeholder,
                search_text_r,
                FontKind::Small11,
                th.text_muted,
                TextAlign::Left,
            );
            popup.ime_caret_rect = Some(D2D_RECT_F {
                left: search_text_r.left,
                top: search_r.top + 6.0,
                right: search_text_r.left + 1.5,
                bottom: search_r.bottom - 6.0,
            });
        } else {
            let full_w = ctx.measure_text(&eff_query, FontKind::Small11);
            let (draw_r, _) =
                crate::ui::popups::common::single_line_input_layout(search_text_r, full_w);
            surf.push_clip(search_text_r);
            surf.draw_text(
                ctx,
                &eff_query,
                draw_r,
                FontKind::Small11,
                th.text_bright,
                TextAlign::Left,
            );
            if !popup.switcher_ime_comp.is_empty() {
                let prefix_w = ctx.measure_text(&popup.switcher_query, FontKind::Small11);
                let comp_w = ctx.measure_text(&popup.switcher_ime_comp, FontKind::Small11);
                let ux = (draw_r.left + prefix_w)
                    .max(search_text_r.left)
                    .min(search_text_r.right);
                let ux_end = (ux + comp_w).min(search_text_r.right);
                if ux_end > ux {
                    surf.fill_rect(
                        D2D_RECT_F {
                            left: ux,
                            top: search_r.bottom - 5.0,
                            right: ux_end,
                            bottom: search_r.bottom - 3.5,
                        },
                        th.accent_cyan,
                    );
                }
            }
            surf.pop_clip();
            let caret_x =
                (draw_r.left + full_w + 1.5).clamp(search_text_r.left, search_text_r.right - 2.0);
            let caret_r = D2D_RECT_F {
                left: caret_x,
                top: search_r.top + 6.0,
                right: caret_x + 1.5,
                bottom: search_r.bottom - 6.0,
            };
            surf.fill_rect(caret_r, th.accent_cyan);
            popup.ime_caret_rect = Some(caret_r);
        }
        LIST_TOP
    };

    // Vertical divider between list and preview columns
    surf.fill_rect(
        D2D_RECT_F {
            left: split_x,
            top: 12.0,
            right: split_x + 1.0,
            bottom: (h - FOOTER_H - 8.0).max(12.0),
        },
        th.divider,
    );

    let footer_top = (h - FOOTER_H).max(list_top);
    let list_bottom = (footer_top - 4.0).max(list_top);
    let view_h = (list_bottom - list_top).max(0.0);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    let len = indices.len();
    let selected_pos = if len == 0 {
        0
    } else {
        popup.switcher_selected.min(len - 1)
    };
    let selected_entry_idx = indices.get(selected_pos).copied();

    if len == 0 {
        popup.list_droplet.clear();
        let empty_msg = if total_len == 0 {
            s.no_windows
        } else if lang == Lang::Vi {
            "Không tìm thấy cửa sổ"
        } else {
            "No matching windows"
        };
        surf.draw_text(
            ctx,
            empty_msg,
            D2D_RECT_F {
                left: 12.0,
                top: list_top,
                right: split_x - 10.0,
                bottom: list_bottom,
            },
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        if popup.switcher_follow_selected {
            popup.switcher_scroll = crate::ui::popups::palette::clamp_palette_scroll(
                selected_pos,
                popup.switcher_scroll,
                len,
                visible,
            );
        } else {
            popup.switcher_scroll = popup.switcher_scroll.min(len.saturating_sub(visible));
        }
        let start = popup.switcher_scroll;
        let end = (start + visible).min(len);
        let row_right = if len > visible {
            split_x - 14.0
        } else {
            split_x - 10.0
        };

        surf.push_clip(D2D_RECT_F {
            left: 0.0,
            top: list_top,
            right: split_x,
            bottom: list_bottom,
        });
        if th.liquid_glass {
            if selected_pos >= start && selected_pos < end {
                let rel_sel = selected_pos - start;
                let y0 = list_top + rel_sel as f32 * ROW_H;
                let rh = ((y0 + ROW_H - 2.0).min(list_bottom) - y0).max(1.0);
                if crate::surface::system_reduce_motion() {
                    popup.list_droplet.snap_to(y0, rh);
                } else {
                    popup.list_droplet.set_target(y0, rh);
                }
                if let Some(dr) = popup.list_droplet.render_rect_vertical(10.0, row_right) {
                    surf.draw_glass_control(dr, 12.0, GlassControlStyle::Prominent);
                }
            } else {
                popup.list_droplet.clear();
            }
        } else {
            popup.list_droplet.clear();
        }

        for (rel, pos) in (start..end).enumerate() {
            let entry = &popup.switcher_entries[indices[pos]];
            let y0 = list_top + rel as f32 * ROW_H;
            let rr = D2D_RECT_F {
                left: 10.0,
                top: y0,
                right: row_right,
                bottom: (y0 + ROW_H - 2.0).min(list_bottom),
            };
            let is_selected = pos == selected_pos;
            if th.liquid_glass {
                if !is_selected && is_hover(rr) {
                    surf.draw_glass_control(rr, 12.0, GlassControlStyle::Hover);
                }
            } else if is_selected {
                surf.fill_rounded_rect(rr, 7.0, th.ws_focused_a);
                surf.stroke_rounded_rect(rr, 7.0, th.ws_focused_border, 1.0, None);
            } else if is_hover(rr) {
                surf.fill_rounded_rect(rr, 7.0, th.card_hover);
                surf.stroke_rounded_rect(rr, 7.0, th.border_subtle, 1.0, None);
            }

            let icon_r = D2D_RECT_F {
                left: rr.left + 8.0,
                top: rr.top + 7.0,
                right: rr.left + 30.0,
                bottom: rr.top + 29.0,
            };
            let on_apple_sel = is_selected && th.liquid_glass;
            draw_app_icon(
                ctx,
                surf,
                &mut popup.app_icon_bmps,
                entry.hwnd,
                &entry.process_name,
                icon_r,
                if on_apple_sel {
                    th.prominent_text
                } else if is_selected {
                    th.accent_cyan
                } else {
                    th.text_muted
                },
            );

            let badge_w =
                (ctx.measure_text(&entry.workspace_label, FontKind::Small10Semi) + 10.0).max(26.0);
            let badge_r = D2D_RECT_F {
                left: rr.right - 6.0 - badge_w,
                top: rr.top + 9.0,
                right: rr.right - 6.0,
                bottom: rr.bottom - 9.0,
            };
            surf.fill_rounded_rect(
                badge_r,
                4.0,
                if on_apple_sel {
                    theme::rgba(0, 0, 0, 0.22)
                } else if is_selected {
                    th.pill_focused_bg
                } else {
                    th.pill_bg
                },
            );
            surf.stroke_rounded_rect(
                badge_r,
                4.0,
                if on_apple_sel {
                    theme::rgba(255, 255, 255, 0.36)
                } else if is_selected {
                    th.pill_focused_border
                } else {
                    th.border_subtle
                },
                1.0,
                None,
            );
            surf.draw_text(
                ctx,
                &entry.workspace_label,
                badge_r,
                FontKind::Small10Semi,
                if on_apple_sel {
                    th.prominent_text
                } else if is_selected {
                    th.accent_cyan
                } else {
                    th.text_muted
                },
                TextAlign::Center,
            );

            let row_hovered = is_hover(rr);
            let close_r = D2D_RECT_F {
                left: badge_r.left - 24.0,
                top: (rr.top + rr.bottom - 20.0) * 0.5,
                right: badge_r.left - 4.0,
                bottom: (rr.top + rr.bottom + 20.0) * 0.5,
            };
            let t_left = rr.left + 36.0;
            let t_right = if row_hovered {
                (close_r.left - 6.0).max(t_left)
            } else {
                (badge_r.left - 6.0).max(t_left)
            };
            let app = if entry.process_name.is_empty() {
                s.app_fallback
            } else {
                entry.process_name.as_str()
            };
            surf.draw_text(
                ctx,
                app,
                D2D_RECT_F {
                    left: t_left,
                    top: rr.top + 3.0,
                    right: t_right,
                    bottom: rr.top + 18.0,
                },
                FontKind::Small10Semi,
                if on_apple_sel {
                    theme::rgba(255, 255, 255, 0.84)
                } else if is_selected {
                    th.accent_cyan
                } else {
                    th.text_muted
                },
                TextAlign::Left,
            );
            surf.draw_text(
                ctx,
                &entry.title,
                D2D_RECT_F {
                    left: t_left,
                    top: rr.top + 17.0,
                    right: t_right,
                    bottom: rr.bottom - 2.0,
                },
                FontKind::Regular12,
                if is_selected {
                    th.prominent_text
                } else {
                    th.text
                },
                TextAlign::Left,
            );

            popup.hits.push(HitRect {
                rect: rr,
                action: HitAction::FocusWindow(entry.win_id.clone()),
                tooltip: None,
            });
            if row_hovered && close_r.left > t_left {
                let close_hovered = is_hover(close_r);
                let (close_bg, close_fg) = if close_hovered {
                    (
                        theme::rgba(200, 48, 48, 0.92),
                        theme::rgba(255, 255, 255, 1.0),
                    )
                } else if on_apple_sel {
                    (theme::rgba(0, 0, 0, 0.22), th.prominent_text)
                } else if th.is_light {
                    (theme::rgba(15, 23, 42, 0.08), th.text_muted)
                } else {
                    (theme::rgba(255, 255, 255, 0.10), th.text_muted)
                };
                surf.fill_rounded_rect(close_r, 5.0, close_bg);
                surf.draw_text(
                    ctx,
                    "×",
                    close_r,
                    FontKind::Semi12,
                    close_fg,
                    TextAlign::Center,
                );
                popup.hits.push(HitRect {
                    rect: close_r,
                    action: HitAction::SwitcherCloseWindow(entry.hwnd),
                    tooltip: Some(
                        if lang == Lang::Vi {
                            "Đóng cửa sổ"
                        } else {
                            "Close window"
                        }
                        .to_string(),
                    ),
                });
            }
        }
        surf.pop_clip();

        if len > visible && view_h > 0.0 {
            let thumb_h = (view_h * (visible as f32 / len as f32)).max(22.0);
            let max_start = (len - visible) as f32;
            let ty = list_top + (start as f32 / max_start) * (view_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: split_x - 8.0,
                    top: ty,
                    right: split_x - 4.0,
                    bottom: ty + thumb_h,
                },
                2.0,
                crate::ui::popups::common::scrollbar_color(&th),
            );
        }
    }

    // Right column: Preview header + card + metadata
    let right_left = split_x + 12.0;
    let right_right = (w - 16.0).max(right_left + 40.0);
    let preview_title = if lang == Lang::Vi {
        "Xem trước trực tiếp"
    } else {
        "Live Preview"
    };
    surf.draw_text(
        ctx,
        preview_title,
        D2D_RECT_F {
            left: right_left,
            top: 0.0,
            right: right_right,
            bottom: 40.0,
        },
        FontKind::Small11,
        th.text_muted,
        TextAlign::Left,
    );

    let preview_r = switcher_preview_box(w, h);
    surf.fill_rounded_rect(
        preview_r,
        8.0,
        if th.is_light {
            theme::rgba(15, 20, 28, 0.08)
        } else {
            theme::rgba(10, 14, 22, 0.45)
        },
    );
    surf.stroke_rounded_rect(preview_r, 8.0, th.border_subtle, 1.0, None);

    if let Some(idx) = selected_entry_idx {
        let entry = &popup.switcher_entries[idx];
        let app = if entry.process_name.is_empty() {
            s.app_fallback
        } else {
            entry.process_name.as_str()
        };

        if !popup.switcher_live_preview_ok {
            let cx = (preview_r.left + preview_r.right) * 0.5;
            let cy = (preview_r.top + preview_r.bottom) * 0.5;
            let big_icon = D2D_RECT_F {
                left: cx - 22.0,
                top: cy - 38.0,
                right: cx + 22.0,
                bottom: cy + 6.0,
            };
            draw_app_icon(
                ctx,
                surf,
                &mut popup.app_icon_bmps,
                entry.hwnd,
                &entry.process_name,
                big_icon,
                th.accent_cyan,
            );
            surf.draw_text(
                ctx,
                app,
                D2D_RECT_F {
                    left: preview_r.left + 16.0,
                    top: cy + 12.0,
                    right: preview_r.right - 16.0,
                    bottom: cy + 32.0,
                },
                FontKind::Semi12,
                th.text_bright,
                TextAlign::Center,
            );
            let status_hint = if !entry.is_displayed && !entry.is_minimized {
                if lang == Lang::Vi {
                    format!(
                        "Đang ẩn trên workspace {} — chọn để chuyển",
                        entry.workspace_label
                    )
                } else {
                    format!(
                        "Hidden on workspace {} — select to switch",
                        entry.workspace_label
                    )
                }
            } else if lang == Lang::Vi {
                "Không có bản xem trước".to_string()
            } else {
                "Preview unavailable".to_string()
            };
            surf.draw_text(
                ctx,
                &status_hint,
                D2D_RECT_F {
                    left: preview_r.left + 16.0,
                    top: cy + 34.0,
                    right: preview_r.right - 16.0,
                    bottom: cy + 54.0,
                },
                FontKind::Small10,
                th.text_muted,
                TextAlign::Center,
            );
        }

        // Metadata section below preview frame
        let meta_top = preview_r.bottom + 12.0;
        let meta_icon = D2D_RECT_F {
            left: right_left,
            top: meta_top,
            right: right_left + 22.0,
            bottom: meta_top + 22.0,
        };
        draw_app_icon(
            ctx,
            surf,
            &mut popup.app_icon_bmps,
            entry.hwnd,
            &entry.process_name,
            meta_icon,
            th.accent_cyan,
        );

        let (state_lbl, state_bg, state_fg) = if entry.is_minimized {
            ("MIN", th.paused_bg, th.accent_warn)
        } else if popup.switcher_live_preview_ok {
            (
                "LIVE",
                th.pill_focused_bg,
                if th.liquid_glass {
                    th.prominent_text
                } else {
                    th.accent_cyan
                },
            )
        } else if !entry.is_displayed {
            (
                if lang == Lang::Vi { "ẨN" } else { "HIDDEN" },
                th.pill_bg,
                th.text_muted,
            )
        } else {
            ("", th.pill_bg, th.text_muted)
        };
        let mut meta_r_edge = right_right;
        if !state_lbl.is_empty() {
            let sw = (ctx.measure_text(state_lbl, FontKind::Small10Semi) + 12.0).max(34.0);
            let sr = D2D_RECT_F {
                left: meta_r_edge - sw,
                top: meta_top + 2.0,
                right: meta_r_edge,
                bottom: meta_top + 20.0,
            };
            surf.fill_rounded_rect(sr, 4.0, state_bg);
            surf.stroke_rounded_rect(sr, 4.0, th.border_subtle, 1.0, None);
            surf.draw_text(
                ctx,
                state_lbl,
                sr,
                FontKind::Small10Semi,
                state_fg,
                TextAlign::Center,
            );
            meta_r_edge = sr.left - 6.0;
        }
        let ws_txt = format!("WS {}", entry.workspace_label);
        let ww = (ctx.measure_text(&ws_txt, FontKind::Small10Semi) + 12.0).max(40.0);
        let wr = D2D_RECT_F {
            left: meta_r_edge - ww,
            top: meta_top + 2.0,
            right: meta_r_edge,
            bottom: meta_top + 20.0,
        };
        surf.fill_rounded_rect(wr, 4.0, th.pill_bg);
        surf.stroke_rounded_rect(wr, 4.0, th.border_subtle, 1.0, None);
        surf.draw_text(
            ctx,
            &ws_txt,
            wr,
            FontKind::Small10Semi,
            th.text_muted,
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            app,
            D2D_RECT_F {
                left: meta_icon.right + 8.0,
                top: meta_top,
                right: (wr.left - 8.0).max(meta_icon.right + 8.0),
                bottom: meta_top + 22.0,
            },
            FontKind::Semi12,
            th.text_bright,
            TextAlign::Left,
        );
        surf.draw_text(
            ctx,
            &entry.title,
            D2D_RECT_F {
                left: right_left,
                top: meta_top + 26.0,
                right: right_right,
                bottom: (footer_top - 6.0).max(meta_top + 46.0),
            },
            FontKind::Regular12,
            th.text,
            TextAlign::Left,
        );
    } else {
        surf.draw_text(
            ctx,
            s.no_windows,
            preview_r,
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Center,
        );
    }

    // Footer hint
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: footer_top + 1.0,
        },
        th.divider,
    );
    let footer_hint = if popup.switcher_alt_mode {
        if lang == Lang::Vi {
            "Tab/Shift+Tab Chọn · Thả Alt Chuyển · Esc Hủy"
        } else {
            "Tab/Shift+Tab Next · Release Alt Switch · Esc Cancel"
        }
    } else {
        s.switcher_hint
    };
    surf.draw_text(
        ctx,
        footer_hint,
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

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::Config;
    use crate::core::state::SwitcherEntry;
    use crate::surface::LayeredSurface;
    use crate::ui::types::hit_test;

    #[test]
    fn hover_row_exposes_close_button_with_hit_priority() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        let state = AppState::new(Config::default());
        let mut popup = PopupState {
            surface: LayeredSurface::new(&ctx, 760, 440, 96.0).ok(),
            switcher_entries: vec![SwitcherEntry {
                hwnd: 4242,
                win_id: "4242".into(),
                process_name: "notepad.exe".into(),
                title: "Untitled - Notepad".into(),
                workspace_label: "1".into(),
                workspace_name: "1".into(),
                is_displayed: true,
                is_minimized: false,
                ..Default::default()
            }],
            hover_pt: Some((120.0, LIST_TOP + 12.0)),
            ..Default::default()
        };
        render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        let close_hit = popup
            .hits
            .iter()
            .find(|h| matches!(h.action, HitAction::SwitcherCloseWindow(4242)))
            .expect("expected hover close hit rect");
        let cx = (close_hit.rect.left + close_hit.rect.right) * 0.5;
        let cy = (close_hit.rect.top + close_hit.rect.bottom) * 0.5;
        let top = hit_test(&popup.hits, cx, cy).expect("hit at close button center");
        assert!(matches!(top.action, HitAction::SwitcherCloseWindow(4242)));
    }

    #[test]
    fn alt_tab_workspace_scope_renders_min_and_sticky_in_en_vi_and_themes() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        let state = AppState::new(Config::default());
        let entries = vec![
            SwitcherEntry {
                hwnd: 1,
                win_id: "1".into(),
                process_name: "code.exe".into(),
                title: "Main editor".into(),
                workspace_label: "1".into(),
                workspace_name: "1".into(),
                is_displayed: true,
                on_focused_monitor: true,
                ..Default::default()
            },
            SwitcherEntry {
                hwnd: 2,
                win_id: "2".into(),
                process_name: "notepad.exe".into(),
                title: "Minimized doc".into(),
                workspace_label: "1".into(),
                workspace_name: "1".into(),
                is_displayed: true,
                is_minimized: true,
                on_focused_monitor: true,
                ..Default::default()
            },
            SwitcherEntry {
                hwnd: 3,
                win_id: "3".into(),
                process_name: "calc.exe".into(),
                title: "Sticky calculator".into(),
                workspace_label: "2".into(),
                workspace_name: "2".into(),
                is_sticky: true,
                on_focused_monitor: true,
                ..Default::default()
            },
            SwitcherEntry {
                hwnd: 4,
                win_id: "4".into(),
                process_name: "chrome.exe".into(),
                title: "Hidden WS2 browser".into(),
                workspace_label: "2".into(),
                workspace_name: "2".into(),
                on_focused_monitor: true,
                ..Default::default()
            },
            SwitcherEntry {
                hwnd: 5,
                win_id: "5".into(),
                process_name: "slack.exe".into(),
                title: "Other monitor sticky".into(),
                workspace_label: "3".into(),
                workspace_name: "3".into(),
                is_sticky: true,
                on_focused_monitor: false,
                ..Default::default()
            },
        ];

        assert_eq!(filter_switcher_entries(&entries, "", Some("1")), [0, 1, 2]);
        assert_eq!(filter_switcher_entries(&entries, "", None), [0, 1, 2, 3, 4]);

        for preset in ["frost", "liquid-glass"] {
            theme::apply_preset(preset);
            for lang in [Lang::En, Lang::Vi] {
                state.set_lang(lang);
                let mut popup = PopupState {
                    surface: LayeredSurface::new(&ctx, 760, 440, 96.0).ok(),
                    switcher_entries: entries.clone(),
                    switcher_focused_ws: Some("1".into()),
                    switcher_workspace_only: true,
                    switcher_alt_mode: true,
                    switcher_selected: 1,
                    ..Default::default()
                };
                render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
                let win_hits: Vec<_> = popup
                    .hits
                    .iter()
                    .filter(|h| matches!(h.action, HitAction::FocusWindow(_)))
                    .collect();
                assert_eq!(win_hits.len(), 3, "preset={preset} lang={lang:?}");
                assert!(
                    popup.ime_caret_rect.is_none(),
                    "Alt+Tab mode must hide filter input box"
                );
            }
        }
        theme::apply_preset("frost");
    }
}
