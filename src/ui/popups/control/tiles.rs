use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::ControlState;
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_quick_tiles(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    ctrl: &ControlState,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) -> f32 {
    let th = theme::active();
    let card1_h = 158.0;
    let card1 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card1_h,
    };
    if th.liquid_glass {
        surf.draw_glass_control(card1, 12.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(card1, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card1, 9.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        s.quick_controls,
        D2D_RECT_F {
            left: 22.0,
            top: y + 7.0,
            right: 22.0 + cw - 20.0,
            bottom: y + 21.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );

    let tile_gap = 6.0;
    let tile_w = (cw - 20.0 - tile_gap * 2.0) / 3.0;
    let tile_h = 44.0;
    let tiles = [
        (
            if ctrl.dnd {
                icons::BELL_OFF
            } else {
                icons::BELL
            },
            s.dnd,
            ctrl.dnd,
            HitAction::ToggleDnd,
        ),
        (
            if ctrl.dark_mode {
                icons::MOON
            } else {
                icons::SUN
            },
            if ctrl.dark_mode { s.dark } else { s.light },
            ctrl.dark_mode,
            HitAction::ToggleTheme,
        ),
        (icons::CROP, s.screenshot, false, HitAction::Screenshot),
        (
            icons::BELL,
            s.notifications,
            false,
            HitAction::Notifications,
        ),
        (icons::COG, s.settings, false, HitAction::Settings),
        (icons::WIN, s.windows_mode, false, HitAction::SwitchWindows),
    ];

    for (idx, (icon, label, active, action)) in tiles.into_iter().enumerate() {
        let row = idx / 3;
        let col = idx % 3;
        let tx = 22.0 + (col as f32) * (tile_w + tile_gap);
        let ty = y + 24.0 + (row as f32) * (tile_h + tile_gap);
        let tr = D2D_RECT_F {
            left: tx,
            top: ty,
            right: tx + tile_w,
            bottom: ty + tile_h,
        };
        if th.liquid_glass {
            let st = if active {
                GlassControlStyle::Prominent
            } else if is_hover(tr) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            };
            surf.draw_glass_control(tr, 12.0, st);
        } else if active {
            surf.fill_gradient_rounded_rect(tr, 8.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(tr, 8.0, th.ws_focused_border, 1.0, None);
        } else {
            surf.fill_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    th.card_hover
                } else {
                    th.card_bg
                },
            );
            surf.stroke_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    theme::rgba(125, 207, 255, 0.40)
                } else {
                    th.border_subtle
                },
                1.0,
                None,
            );
        }
        surf.draw_text(
            ctx,
            icon,
            D2D_RECT_F {
                left: tr.left,
                top: tr.top + 5.0,
                right: tr.right,
                bottom: tr.top + 25.0,
            },
            FontKind::Icon15,
            if active {
                th.text_bright
            } else {
                th.accent_cyan
            },
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: tr.left,
                top: tr.top + 24.0,
                right: tr.right,
                bottom: tr.bottom - 4.0,
            },
            FontKind::Small10,
            if active { th.text_bright } else { th.text },
            TextAlign::Center,
        );
        push_hit(hits, tr, action);
    }

    // Bluetooth and Caffeine split row
    let row_top = y + 24.0 + 2.0 * (tile_h + tile_gap);
    let row_w = cw - 20.0;
    let row_half_w = (row_w - 6.0) / 2.0;
    let bt_r = D2D_RECT_F {
        left: 22.0,
        top: row_top,
        right: 22.0 + row_half_w,
        bottom: row_top + 28.0,
    };
    let cf_r = D2D_RECT_F {
        left: 22.0 + row_half_w + 6.0,
        top: row_top,
        right: 22.0 + row_w,
        bottom: row_top + 28.0,
    };
    let bt_active = ctrl.bluetooth == Some(true);
    if th.liquid_glass {
        let st = if bt_active {
            GlassControlStyle::Prominent
        } else if is_hover(bt_r) {
            GlassControlStyle::Hover
        } else {
            GlassControlStyle::Regular
        };
        surf.draw_glass_control(bt_r, 14.0, st);
    } else if bt_active {
        surf.fill_gradient_rounded_rect(bt_r, 8.0, th.ws_focused_a, th.ws_focused_b, false);
        surf.stroke_rounded_rect(bt_r, 8.0, th.ws_focused_border, 1.0, None);
    } else {
        surf.fill_rounded_rect(
            bt_r,
            8.0,
            if is_hover(bt_r) {
                th.card_hover
            } else {
                th.card_bg
            },
        );
        surf.stroke_rounded_rect(bt_r, 8.0, th.border_subtle, 1.0, None);
    }
    let bt_label = match ctrl.bluetooth {
        Some(true) => s.bt_status_on,
        Some(false) => s.bt_status_off,
        None => s.bt_label,
    };
    let bt_icon = if ctrl.bluetooth == Some(false) {
        icons::BT_OFF
    } else {
        icons::BT
    };
    surf.draw_text(
        ctx,
        &format!("{bt_icon}  {bt_label}"),
        D2D_RECT_F {
            left: bt_r.left + 8.0,
            top: bt_r.top,
            right: bt_r.right - 8.0,
            bottom: bt_r.bottom,
        },
        FontKind::Small11,
        if bt_active { th.text_bright } else { th.text },
        TextAlign::Center,
    );
    push_hit(hits, bt_r, HitAction::ToggleBluetooth);

    let cf_active = ctrl.caffeine;
    if th.liquid_glass {
        let st = if cf_active {
            GlassControlStyle::Prominent
        } else if is_hover(cf_r) {
            GlassControlStyle::Hover
        } else {
            GlassControlStyle::Regular
        };
        surf.draw_glass_control(cf_r, 14.0, st);
    } else if cf_active {
        surf.fill_gradient_rounded_rect(cf_r, 8.0, th.ws_focused_a, th.ws_focused_b, false);
        surf.stroke_rounded_rect(cf_r, 8.0, th.ws_focused_border, 1.0, None);
    } else {
        surf.fill_rounded_rect(
            cf_r,
            8.0,
            if is_hover(cf_r) {
                th.card_hover
            } else {
                th.card_bg
            },
        );
        surf.stroke_rounded_rect(cf_r, 8.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        &format!("{}  {}", icons::COFFEE, s.caffeine),
        D2D_RECT_F {
            left: cf_r.left + 8.0,
            top: cf_r.top,
            right: cf_r.right - 8.0,
            bottom: cf_r.bottom,
        },
        FontKind::Small11,
        if cf_active { th.text_bright } else { th.text },
        TextAlign::Center,
    );
    push_hit(hits, cf_r, HitAction::ToggleCaffeine);
    card1_h
}
