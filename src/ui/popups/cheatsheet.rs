use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign,
};
use crate::ui::PopupState;
use crate::wm::hotkeys::{effective_keybindings, KeybindDisplayItem};

const HEADER_H: f32 = 44.0;
const SEARCH_TOP: f32 = 46.0;
const SEARCH_BOTTOM: f32 = 78.0;
const DIVIDER_Y: f32 = 86.0;
const FOOTER_H: f32 = 28.0;
const CAT_H: f32 = 22.0;
const ROW_H: f32 = 24.0;

/// Filters keybind items using whitespace-separated case-insensitive tokens
/// matching combo, label (description or custom command), or category.
pub fn filter_cheatsheet_items<'a>(
    items: &'a [KeybindDisplayItem],
    query: &str,
) -> Vec<&'a KeybindDisplayItem> {
    let terms: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    if terms.is_empty() {
        return items.iter().collect();
    }
    items
        .iter()
        .filter(|item| {
            let combo = item.combo.to_lowercase();
            let label = item.label.to_lowercase();
            let category = item.category.to_lowercase();
            terms.iter().all(|term| {
                combo.contains(term.as_str())
                    || label.contains(term.as_str())
                    || category.contains(term.as_str())
            })
        })
        .collect()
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
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    // Header
    surf.draw_text(
        ctx,
        s.cheatsheet_title,
        D2D_RECT_F {
            left: 16.0,
            top: 8.0,
            right: w - 48.0,
            bottom: HEADER_H,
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

    // Resolve items + live filter query (including active IMM32 Telex composition)
    let cfg = state.config_snapshot();
    let items = effective_keybindings(&cfg.wm, lang);
    let total = items.len();
    let full_query =
        crate::ui::ime::effective_query(&popup.cheatsheet_query, &popup.cheatsheet_ime_comp);
    let filtered = filter_cheatsheet_items(&items, &full_query);
    let is_empty_q = full_query.is_empty();

    // Live search bar
    let search_r = D2D_RECT_F {
        left: 12.0,
        top: SEARCH_TOP,
        right: w - 12.0,
        bottom: SEARCH_BOTTOM,
    };
    if th.liquid_glass {
        surf.draw_glass_control(search_r, 10.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(search_r, 8.0, th.input_bg);
        surf.stroke_rounded_rect(search_r, 8.0, th.pill_focused_border, 1.0, None);
    }

    let count_lbl = format!("{}/{}", filtered.len(), total);
    let count_w = (ctx.measure_text(&count_lbl, FontKind::Small10Semi) + 12.0).max(34.0);
    let count_r = D2D_RECT_F {
        left: (search_r.right - 6.0 - count_w).max(search_r.left + 40.0),
        top: search_r.top + 6.0,
        right: search_r.right - 6.0,
        bottom: search_r.bottom - 6.0,
    };
    let count_rad = if th.liquid_glass { 7.0 } else { 5.0 };
    surf.fill_rounded_rect(count_r, count_rad, th.pill_bg);
    surf.stroke_rounded_rect(count_r, count_rad, th.border_subtle, 1.0, None);
    let count_col = if is_empty_q {
        th.text_muted
    } else if filtered.is_empty() {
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
        left: search_r.left + 11.0,
        top: search_r.top,
        right: (count_r.left - 8.0).max(search_r.left + 20.0),
        bottom: search_r.bottom,
    };
    let shown_q = if is_empty_q {
        s.cheatsheet_search_placeholder
    } else {
        full_query.as_str()
    };
    let (draw_r, full_w) = if is_empty_q {
        (text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_query, FontKind::Regular12);
        let (dr, _) = crate::ui::popups::common::single_line_input_layout(text_r, fw);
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
    if !popup.cheatsheet_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.cheatsheet_query, FontKind::Regular12);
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

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: DIVIDER_Y,
            right: w - 12.0,
            bottom: DIVIDER_Y + 1.0,
        },
        th.divider,
    );

    let body_top = DIVIDER_Y + 7.0;
    let body_bottom = (h - FOOTER_H - 4.0).max(body_top);
    let view_h = (body_bottom - body_top).max(1.0);
    let body_rect = D2D_RECT_F {
        left: 12.0,
        top: body_top,
        right: w - 12.0,
        bottom: body_bottom,
    };

    if filtered.is_empty() {
        popup.cheatsheet_max_scroll_y = 0.0;
        popup.cheatsheet_scroll_y = 0.0;
        surf.draw_text(
            ctx,
            s.cheatsheet_empty,
            body_rect,
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        // Group filtered items preserving category order
        let mut groups: Vec<(&'static str, Vec<&KeybindDisplayItem>)> = Vec::new();
        for item in filtered {
            if let Some((_, list)) = groups.iter_mut().find(|(c, _)| *c == item.category) {
                list.push(item);
            } else {
                groups.push((item.category, vec![item]));
            }
        }

        // Balance groups across 2 columns by estimated height
        let mut col_groups: [Vec<(&'static str, Vec<&KeybindDisplayItem>)>; 2] =
            [Vec::new(), Vec::new()];
        let mut col_h = [0.0f32; 2];
        for g in groups {
            let gh = CAT_H + (g.1.len() as f32) * ROW_H + 10.0;
            let idx = if col_h[0] <= col_h[1] { 0 } else { 1 };
            col_h[idx] += gh;
            col_groups[idx].push(g);
        }

        let content_h = col_h[0].max(col_h[1]);
        popup.cheatsheet_max_scroll_y = (content_h - view_h).max(0.0);
        popup.cheatsheet_scroll_y = popup
            .cheatsheet_scroll_y
            .clamp(0.0, popup.cheatsheet_max_scroll_y);

        let col_gap = 14.0;
        let scroll_pad = if popup.cheatsheet_max_scroll_y > 0.0 {
            8.0
        } else {
            0.0
        };
        let col_w = ((w - 24.0 - col_gap - scroll_pad) * 0.5).max(120.0);

        surf.push_clip(body_rect);
        for (ci, list) in col_groups.iter().enumerate() {
            let x0 = 12.0 + (ci as f32) * (col_w + col_gap);
            let x1 = x0 + col_w;
            let mut y = body_top - popup.cheatsheet_scroll_y;
            for (cat, rows) in list {
                let cat_r = D2D_RECT_F {
                    left: x0,
                    top: y,
                    right: x1,
                    bottom: y + CAT_H,
                };
                if cat_r.bottom >= body_top && cat_r.top <= body_bottom {
                    surf.draw_text(
                        ctx,
                        cat,
                        cat_r,
                        FontKind::Small10Semi,
                        th.accent_cyan,
                        TextAlign::Left,
                    );
                }
                y += CAT_H;

                for item in rows {
                    let rr = D2D_RECT_F {
                        left: x0,
                        top: y,
                        right: x1,
                        bottom: y + ROW_H - 2.0,
                    };
                    if rr.bottom >= body_top && rr.top <= body_bottom {
                        let key_w = (ctx.measure_text(&item.combo, FontKind::Small10Semi) + 12.0)
                            .clamp(46.0, col_w * 0.48);
                        let key_r = D2D_RECT_F {
                            left: x0,
                            top: rr.top + 1.0,
                            right: x0 + key_w,
                            bottom: rr.bottom - 1.0,
                        };
                        let (key_bg, key_border, key_col) = if item.unbound {
                            (th.pill_bg, th.border_subtle, th.text_dim)
                        } else if item.custom {
                            (
                                th.pill_focused_bg,
                                th.pill_focused_border,
                                if th.liquid_glass {
                                    th.prominent_text
                                } else {
                                    th.accent_cyan
                                },
                            )
                        } else {
                            (th.card_bg, th.border_subtle, th.text_bright)
                        };
                        let key_r_rad = if th.liquid_glass { 6.0 } else { 4.0 };
                        surf.fill_rounded_rect(key_r, key_r_rad, key_bg);
                        surf.stroke_rounded_rect(key_r, key_r_rad, key_border, 1.0, None);
                        surf.draw_text(
                            ctx,
                            &item.combo,
                            key_r,
                            FontKind::Small10Semi,
                            key_col,
                            TextAlign::Center,
                        );

                        let label_text = if item.unbound {
                            format!("{} ({})", item.label, s.cheatsheet_unbound)
                        } else {
                            item.label.clone()
                        };
                        let label_r = D2D_RECT_F {
                            left: key_r.right + 8.0,
                            top: rr.top,
                            right: x1,
                            bottom: rr.bottom,
                        };
                        surf.draw_text(
                            ctx,
                            &label_text,
                            label_r,
                            FontKind::Small11,
                            if item.unbound {
                                th.text_dim
                            } else if item.custom {
                                th.accent_sky
                            } else {
                                th.text
                            },
                            TextAlign::Left,
                        );
                    }
                    y += ROW_H;
                }
                y += 10.0;
            }
        }
        surf.pop_clip();

        if popup.cheatsheet_max_scroll_y > 0.0 {
            let thumb_h = (view_h * (view_h / content_h)).max(24.0);
            let ty = body_top
                + (popup.cheatsheet_scroll_y / popup.cheatsheet_max_scroll_y) * (view_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: w - 9.0,
                    top: ty,
                    right: w - 5.0,
                    bottom: ty + thumb_h,
                },
                2.0,
                crate::ui::popups::common::scrollbar_color(&th),
            );
        }
    }

    // Footer hint
    let footer_top = (h - FOOTER_H).max(body_bottom);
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
        s.cheatsheet_hint,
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
