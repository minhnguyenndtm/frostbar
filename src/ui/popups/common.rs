use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::state::ToastMessage;
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::{HitAction, HitRect};

pub(crate) fn push_hit(hits: &mut Vec<HitRect>, rect: D2D_RECT_F, action: HitAction) {
    hits.push(HitRect {
        rect,
        action,
        tooltip: None,
    });
}

pub(crate) fn draw_panel(surf: &LayeredSurface, w: f32, h: f32) {
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BG);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BORDER, 1.0, None);
}

pub(crate) fn draw_icon_btn(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    rect: D2D_RECT_F,
    icon: &str,
    hovered: bool,
    action: HitAction,
) {
    surf.fill_rounded_rect(
        rect,
        7.0,
        if hovered {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(rect, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icon,
        rect,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    push_hit(hits, rect, action);
}

pub(crate) fn draw_close_btn(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    w: f32,
    hovered: bool,
) -> D2D_RECT_F {
    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    draw_icon_btn(
        ctx,
        surf,
        hits,
        close_r,
        icons::CLOSE,
        hovered,
        HitAction::ClosePopup,
    );
    close_r
}

pub(crate) fn draw_toast(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    w: f32,
    h: f32,
    toast: &ToastMessage,
) {
    let tr = D2D_RECT_F {
        left: 12.0,
        top: h - 38.0,
        right: w - 12.0,
        bottom: h - 12.0,
    };
    surf.fill_rounded_rect(tr, 7.0, theme::rgba(9, 14, 26, 0.96));
    surf.fill_rounded_rect(
        tr,
        7.0,
        if toast.is_error {
            theme::TOAST_ERR_BG
        } else {
            theme::TOAST_OK_BG
        },
    );
    surf.stroke_rounded_rect(
        tr,
        7.0,
        if toast.is_error {
            theme::DANGER_BORDER
        } else {
            theme::TOAST_OK_BORDER
        },
        1.0,
        None,
    );
    surf.draw_text(
        ctx,
        &toast.text,
        D2D_RECT_F {
            left: tr.left + 10.0,
            top: tr.top,
            right: tr.right - 10.0,
            bottom: tr.bottom,
        },
        FontKind::Small11,
        if toast.is_error {
            theme::ACCENT_DANGER
        } else {
            theme::ACCENT_TEAL
        },
        TextAlign::Left,
    );
}
