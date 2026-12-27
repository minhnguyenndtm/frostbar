use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::state::ToastMessage;
use crate::core::theme::{self, icons};
use crate::surface::{
    D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::{HitAction, HitRect};

pub(crate) fn push_hit(hits: &mut Vec<HitRect>, rect: D2D_RECT_F, action: HitAction) {
    hits.push(HitRect {
        rect,
        action,
        tooltip: None,
    });
}

pub(crate) fn draw_panel_kind(surf: &LayeredSurface, w: f32, h: f32, kind: GlassKind) {
    let th = theme::active();
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.draw_themed_panel(
        panel,
        theme::popup_radius(),
        th.popup_bg,
        th.popup_border,
        kind,
        None,
    );
}

pub(crate) fn draw_panel(surf: &LayeredSurface, w: f32, h: f32) {
    draw_panel_kind(surf, w, h, GlassKind::Popup);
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
    let th = theme::active();
    if th.liquid_glass {
        surf.draw_glass_control(
            rect,
            13.0,
            if hovered {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(rect, 7.0, if hovered { th.card_hover } else { th.card_bg });
        surf.stroke_rounded_rect(rect, 7.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        icon,
        rect,
        FontKind::Icon13,
        th.text,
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
    let th = theme::active();
    let tr = D2D_RECT_F {
        left: 12.0,
        top: h - 38.0,
        right: w - 12.0,
        bottom: h - 12.0,
    };
    if th.is_apple_glass() {
        let base = if th.is_light {
            theme::rgba(248, 250, 252, 0.90)
        } else {
            theme::rgba(22, 24, 30, 0.88)
        };
        let border = if toast.is_error {
            th.danger_border
        } else {
            th.toast_ok_border
        };
        surf.fill_rounded_rect(tr, 13.0, base);
        surf.fill_rounded_rect(
            tr,
            13.0,
            if toast.is_error {
                th.toast_err_bg
            } else {
                th.toast_ok_bg
            },
        );
        surf.stroke_rounded_rect(tr, 13.0, border, 1.0, None);
    } else if th.liquid_glass {
        surf.fill_rounded_rect(tr, 13.0, theme::rgba(8, 12, 22, 0.78));
        surf.draw_glass_control(
            tr,
            13.0,
            if toast.is_error {
                GlassControlStyle::DangerProminent
            } else {
                GlassControlStyle::Prominent
            },
        );
    } else {
        surf.fill_rounded_rect(tr, 7.0, theme::rgba(9, 14, 26, 0.96));
        surf.fill_rounded_rect(
            tr,
            7.0,
            if toast.is_error {
                th.toast_err_bg
            } else {
                th.toast_ok_bg
            },
        );
        surf.stroke_rounded_rect(
            tr,
            7.0,
            if toast.is_error {
                th.danger_border
            } else {
                th.toast_ok_border
            },
            1.0,
            None,
        );
    }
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
            th.accent_danger
        } else {
            th.accent_teal
        },
        TextAlign::Left,
    );
}
