use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{strings, Lang};
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState};

const ROW_H: f32 = 38.0;

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let s = strings(state.lang());
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.begin();
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BG);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BORDER, 1.0, None);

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
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 40.0,
            right: w - 12.0,
            bottom: 41.0,
        },
        theme::DIVIDER,
    );

    let list_top = 47.0;
    let list_bottom = (h - 10.0).max(list_top);
    let view_h = (list_bottom - list_top).max(0.0);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    let len = popup.switcher_entries.len();

    if len == 0 {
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
            theme::TEXT_MUTED,
            TextAlign::Center,
        );
        let _ = surf.end_and_present(hwnd, win_x, win_y);
        return;
    }

    let selected = popup.switcher_selected.min(len - 1);
    let start = if selected >= visible {
        selected + 1 - visible
    } else {
        0
    };
    let end = (start + visible).min(len);

    surf.push_clip(D2D_RECT_F {
        left: 0.0,
        top: list_top,
        right: w,
        bottom: list_bottom,
    });
    for (rel, idx) in (start..end).enumerate() {
        let entry = &popup.switcher_entries[idx];
        let y0 = list_top + rel as f32 * ROW_H;
        let rr = D2D_RECT_F {
            left: 10.0,
            top: y0,
            right: w - 10.0,
            bottom: (y0 + ROW_H - 2.0).min(list_bottom),
        };
        let is_selected = idx == selected;
        if is_selected {
            surf.fill_rounded_rect(rr, 7.0, theme::WS_FOCUSED_A);
            surf.stroke_rounded_rect(rr, 7.0, theme::WS_FOCUSED_BORDER, 1.0, None);
        } else if is_hover(rr) {
            surf.fill_rounded_rect(rr, 7.0, theme::CARD_HOVER);
            surf.stroke_rounded_rect(rr, 7.0, theme::BORDER_SUBTLE, 1.0, None);
        }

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
            if is_selected {
                theme::PILL_FOCUSED_BG
            } else {
                theme::PILL_BG
            },
        );
        surf.stroke_rounded_rect(
            badge_r,
            4.0,
            if is_selected {
                theme::PILL_FOCUSED_BORDER
            } else {
                theme::BORDER_SUBTLE
            },
            1.0,
            None,
        );
        surf.draw_text(
            ctx,
            &entry.workspace_label,
            badge_r,
            FontKind::Small10Semi,
            if is_selected {
                theme::ACCENT_CYAN
            } else {
                theme::TEXT_MUTED
            },
            TextAlign::Center,
        );

        let t_left = rr.left + 10.0;
        let t_right = (badge_r.left - 8.0).max(t_left);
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
            if is_selected {
                theme::ACCENT_CYAN
            } else {
                theme::TEXT_MUTED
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
                theme::TEXT_BRIGHT
            } else {
                theme::TEXT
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

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
