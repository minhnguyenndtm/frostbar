mod power;
mod sliders;
mod tiles;

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::popups::common::{draw_close_btn, draw_panel, draw_toast};
use crate::ui::PopupState;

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

    let ctrl = state
        .control
        .read()
        .ok()
        .map(|c| c.clone())
        .unwrap_or_default();
    let audio = state
        .audio
        .read()
        .ok()
        .map(|a| a.clone())
        .unwrap_or_default();
    let toast = state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| Instant::now() < m.expires_at)
            .cloned()
    });

    if let Some((_, at)) = popup.confirm_power {
        if at.elapsed() >= Duration::from_secs(4) {
            popup.confirm_power = None;
        }
    }
    let confirm_op = popup.confirm_power.map(|(op, _)| op);

    surf.begin();
    draw_panel(surf, w, h);

    // Header
    surf.draw_text(
        ctx,
        icons::TUNE,
        D2D_RECT_F {
            left: 12.0,
            top: 12.0,
            right: 28.0,
            bottom: 36.0,
        },
        FontKind::Icon15,
        theme::ACCENT_CYAN,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        s.control_title,
        D2D_RECT_F {
            left: 32.0,
            top: 12.0,
            right: w - 46.0,
            bottom: 36.0,
        },
        FontKind::Title13,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 43.0,
            right: w - 12.0,
            bottom: 44.0,
        },
        theme::BORDER_SUBTLE,
    );

    let mut y = 52.0f32;
    let cw = w - 24.0;

    y += tiles::draw_quick_tiles(ctx, surf, &mut popup.hits, s, &ctrl, y, cw, is_hover) + 8.0;

    let (card2_h, out_menu_rect, in_menu_rect) = sliders::draw_sliders(
        ctx,
        surf,
        &mut popup.hits,
        &popup.selected_out_id,
        &popup.selected_in_id,
        popup.show_out_menu,
        popup.show_in_menu,
        s,
        &ctrl,
        &audio,
        w,
        y,
        cw,
        is_hover,
    );
    y += card2_h + 8.0;

    y += power::draw_power_plans(ctx, surf, &mut popup.hits, s, &ctrl, y, cw, is_hover);
    power::draw_power_buttons(ctx, surf, &mut popup.hits, s, confirm_op, y, cw, is_hover);
    power::draw_device_menus(
        ctx,
        surf,
        &mut popup.hits,
        &audio,
        out_menu_rect,
        in_menu_rect,
        h,
        is_hover,
    );

    if let Some(t) = toast.as_ref() {
        draw_toast(ctx, surf, w, h, t);
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
