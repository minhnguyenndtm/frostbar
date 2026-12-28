use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{strings, Lang};
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::app_icon::draw_app_icon;
use crate::ui::{HitAction, HitRect, PopupState};

const ROW_H: f32 = 38.0;
const FOOTER_H: f32 = 28.0;

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let th = theme::active();
    let s = strings(state.lang());
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.begin();
    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    let title = if state.lang() == Lang::Vi {
        "Chuyển cửa sổ"
    } else {
        "Switch Window"
    };
    let header_r = D2D_RECT_F {
        left: 14.0,
        top: 0.0,
        right: w - 14.0,
        bottom: 40.0,
    };
    surf.draw_text(
        ctx,
        title,
        header_r,
        FontKind::Semi12,
        th.text_bright,
        TextAlign::Left,
    );
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 40.0,
            right: w - 12.0,
            bottom: 41.0,
        },
        th.divider,
    );

    let list_top = 47.0;
    let footer_top = (h - FOOTER_H).max(list_top);
    let list_bottom = (footer_top - 1.0).max(list_top);
    let view_h = (list_bottom - list_top).max(0.0);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    let len = popup.switcher_entries.len();

    if len == 0 {
        popup.list_droplet.clear();
        surf.draw_text(
            ctx,
            s.no_windows,
            D2D_RECT_F {
                left: 12.0,
                top: list_top,
                right: w - 12.0,
                bottom: list_bottom,
            },
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        let selected = popup.switcher_selected.min(len - 1);
        let start = if selected >= visible {
            selected + 1 - visible
        } else {
            0
        };
        let end = (start + visible).min(len);

        let row_right = if len > visible { w - 14.0 } else { w - 10.0 };
        surf.push_clip(D2D_RECT_F {
            left: 0.0,
            top: list_top,
            right: w,
            bottom: list_bottom,
        });
        if th.liquid_glass {
            let rel_sel = selected - start;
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
        for (rel, idx) in (start..end).enumerate() {
            let entry = &popup.switcher_entries[idx];
            let y0 = list_top + rel as f32 * ROW_H;
            let rr = D2D_RECT_F {
                left: 10.0,
                top: y0,
                right: row_right,
                bottom: (y0 + ROW_H - 2.0).min(list_bottom),
            };
            let is_selected = idx == selected;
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
                left: rr.left + 9.0,
                top: rr.top + 7.0,
                right: rr.left + 31.0,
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
                (ctx.measure_text(&entry.workspace_label, FontKind::Small10Semi) + 12.0).max(34.0);
            let badge_r = D2D_RECT_F {
                left: rr.right - 8.0 - badge_w,
                top: rr.top + 8.0,
                right: rr.right - 8.0,
                bottom: rr.bottom - 8.0,
            };
            surf.fill_rounded_rect(
                badge_r,
                4.0,
                if on_apple_sel {
                    theme::rgba(255, 255, 255, 0.22)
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
                    theme::rgba(255, 255, 255, 0.42)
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

            let mut t_right = badge_r.left - 8.0;
            if entry.is_minimized {
                let min_r = D2D_RECT_F {
                    left: badge_r.left - 36.0,
                    top: rr.top + 8.0,
                    right: badge_r.left - 6.0,
                    bottom: rr.bottom - 8.0,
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
                t_right = min_r.left - 6.0;
            }

            let t_left = rr.left + 38.0;
            let t_right = t_right.max(t_left);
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
                    bottom: rr.top + 19.0,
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
        }
        surf.pop_clip();

        if len > visible && view_h > 0.0 {
            let thumb_h = (view_h * (visible as f32 / len as f32)).max(22.0);
            let max_start = (len - visible) as f32;
            let ty = list_top + (start as f32 / max_start) * (view_h - thumb_h);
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

    // Footer hint
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: list_bottom,
            right: w - 12.0,
            bottom: footer_top,
        },
        th.divider,
    );
    surf.draw_text(
        ctx,
        s.switcher_hint,
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: h,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
