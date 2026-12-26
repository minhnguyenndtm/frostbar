use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState};
use crate::wm::hotkeys::{effective_keybindings, KeybindDisplayItem};

const HEADER_H: f32 = 44.0;
const FOOTER_H: f32 = 28.0;
const CAT_H: f32 = 22.0;
const ROW_H: f32 = 24.0;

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

    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, th.popup_bg);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, th.popup_border, 1.0, None);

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
        left: w - 36.0,
        top: 10.0,
        right: w - 12.0,
        bottom: 34.0,
    };
    surf.fill_rounded_rect(
        close_r,
        6.0,
        if is_hover(close_r) {
            th.danger_bg
        } else {
            th.btn_icon_bg
        },
    );
    surf.draw_text(
        ctx,
        theme::icons::CLOSE,
        close_r,
        FontKind::Icon13,
        if is_hover(close_r) {
            th.accent_danger
        } else {
            th.text_muted
        },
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
            top: HEADER_H,
            right: w - 12.0,
            bottom: HEADER_H + 1.0,
        },
        th.divider,
    );

    // Group items preserving category order
    let cfg = state.config_snapshot();
    let items = effective_keybindings(&cfg.wm, lang);
    let mut groups: Vec<(&'static str, Vec<&KeybindDisplayItem>)> = Vec::new();
    for item in &items {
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

    let body_top = HEADER_H + 8.0;
    let body_bottom = (h - FOOTER_H - 4.0).max(body_top);
    let view_h = (body_bottom - body_top).max(1.0);
    let content_h = col_h[0].max(col_h[1]);
    popup.cheatsheet_max_scroll_y = (content_h - view_h).max(0.0);
    popup.cheatsheet_scroll_y = popup
        .cheatsheet_scroll_y
        .clamp(0.0, popup.cheatsheet_max_scroll_y);

    let body_rect = D2D_RECT_F {
        left: 12.0,
        top: body_top,
        right: w - 12.0,
        bottom: body_bottom,
    };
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
                        (th.pill_focused_bg, th.pill_focused_border, th.accent_cyan)
                    } else {
                        (th.card_bg, th.border_subtle, th.text_bright)
                    };
                    surf.fill_rounded_rect(key_r, 4.0, key_bg);
                    surf.stroke_rounded_rect(key_r, 4.0, key_border, 1.0, None);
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
            th.border_subtle,
        );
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
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}
