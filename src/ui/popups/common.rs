use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::state::ToastMessage;
use crate::core::theme::{self, icons};
use crate::surface::{
    D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::{HitAction, HitRect};

pub(crate) fn scrollbar_color(
    th: &theme::ThemePalette,
) -> windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F {
    if th.is_light {
        theme::rgba(15, 20, 28, 0.48)
    } else {
        theme::rgba(220, 230, 245, 0.52)
    }
}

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

pub(crate) fn toast_rect(w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left: 12.0,
        top: h - 38.0,
        right: w - 12.0,
        bottom: h - 12.0,
    }
}

pub(crate) fn active_toast(state: &crate::core::state::AppState) -> Option<ToastMessage> {
    state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| std::time::Instant::now() < m.expires_at)
            .cloned()
    })
}

pub(crate) fn draw_active_toast(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    state: &crate::core::state::AppState,
    hits: &mut Vec<HitRect>,
) {
    if let Some(t) = active_toast(state) {
        let w = surf.width as f32;
        let h = surf.height as f32;
        draw_toast(ctx, surf, w, h, &t);
        push_hit(hits, toast_rect(w, h), HitAction::ConsumeClick);
    }
}

pub(crate) fn draw_toast(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    w: f32,
    h: f32,
    toast: &ToastMessage,
) {
    let th = theme::active();
    let tr = toast_rect(w, h);
    if th.liquid_glass {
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
    } else {
        surf.fill_rounded_rect(tr, 7.0, th.popup_bg);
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
    surf.fill_rounded_rect(
        D2D_RECT_F {
            left: tr.left + 4.0,
            top: tr.top + 5.0,
            right: tr.left + 7.0,
            bottom: tr.bottom - 5.0,
        },
        1.5,
        if toast.is_error {
            th.accent_danger
        } else {
            th.accent_teal
        },
    );
    surf.draw_text(
        ctx,
        &toast.text,
        D2D_RECT_F {
            left: tr.left + 13.0,
            top: tr.top,
            right: tr.right - 10.0,
            bottom: tr.bottom,
        },
        FontKind::Small11,
        th.text_bright,
        TextAlign::Left,
    );
}

/// Computes horizontal scroll shift and expanded draw rect for single-line text inputs so
/// the typing caret remains visible and DirectWrite does not ellipsize before clipping.
pub fn single_line_input_layout(inner_r: D2D_RECT_F, full_w: f32) -> (D2D_RECT_F, f32) {
    let view_w = (inner_r.right - inner_r.left).max(16.0);
    let shift_x = (full_w + 4.0 - view_w).max(0.0);
    let left = inner_r.left - shift_x;
    let draw_r = D2D_RECT_F {
        left,
        top: inner_r.top,
        right: inner_r.right.max(left + full_w + 8.0),
        bottom: inner_r.bottom,
    };
    (draw_r, shift_x)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn single_line_input_layout_shifts_only_on_overflow_and_prevents_ellipsis() {
        let inner = D2D_RECT_F {
            left: 20.0,
            top: 10.0,
            right: 120.0,
            bottom: 34.0,
        };
        let (draw_short, shift_short) = single_line_input_layout(inner, 40.0);
        assert_eq!(shift_short, 0.0);
        assert_eq!(draw_short.left, 20.0);
        assert!(draw_short.right >= inner.right);

        let (draw_long, shift_long) = single_line_input_layout(inner, 180.0);
        assert!((shift_long - 84.0).abs() < 1e-4);
        assert!((draw_long.left - (inner.left - shift_long)).abs() < 1e-4);
        assert!(draw_long.right >= draw_long.left + 180.0);
    }
}
