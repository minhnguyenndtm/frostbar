use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::ControlState;
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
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
    let card1_h = 158.0;
    let card1 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card1_h,
    };
    surf.fill_rounded_rect(card1, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card1, 9.0, theme::BORDER_SUBTLE, 1.0, None);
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
        theme::TEXT_MUTED,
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
        if active {
            surf.fill_gradient_rounded_rect(
                tr,
                8.0,
                theme::rgba(56, 189, 248, 0.30),
                theme::rgba(129, 140, 248, 0.30),
                false,
            );
            surf.stroke_rounded_rect(tr, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
        } else {
            surf.fill_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    theme::CARD_HOVER
                } else {
                    theme::rgba(15, 23, 42, 0.65)
                },
            );
            surf.stroke_rounded_rect(
                tr,
                8.0,
                if is_hover(tr) {
                    theme::rgba(125, 207, 255, 0.40)
                } else {
                    theme::BORDER_SUBTLE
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
                theme::TEXT_BRIGHT
            } else {
                theme::ACCENT_CYAN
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
            if active {
                theme::TEXT_BRIGHT
            } else {
                theme::TEXT
            },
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
    if bt_active {
        surf.fill_gradient_rounded_rect(
            bt_r,
            8.0,
            theme::rgba(56, 189, 248, 0.30),
            theme::rgba(129, 140, 248, 0.30),
            false,
        );
        surf.stroke_rounded_rect(bt_r, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
    } else {
        surf.fill_rounded_rect(
            bt_r,
            8.0,
            if is_hover(bt_r) {
                theme::CARD_HOVER
            } else {
                theme::rgba(15, 23, 42, 0.65)
            },
        );
        surf.stroke_rounded_rect(bt_r, 8.0, theme::BORDER_SUBTLE, 1.0, None);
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
        bt_r,
        FontKind::Small11,
        if bt_active {
            theme::TEXT_BRIGHT
        } else {
            theme::TEXT
        },
        TextAlign::Center,
    );
    push_hit(hits, bt_r, HitAction::ToggleBluetooth);

    let cf_active = ctrl.caffeine;
    if cf_active {
        surf.fill_gradient_rounded_rect(
            cf_r,
            8.0,
            theme::rgba(56, 189, 248, 0.30),
            theme::rgba(129, 140, 248, 0.30),
            false,
        );
        surf.stroke_rounded_rect(cf_r, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
    } else {
        surf.fill_rounded_rect(
            cf_r,
            8.0,
            if is_hover(cf_r) {
                theme::CARD_HOVER
            } else {
                theme::rgba(15, 23, 42, 0.65)
            },
        );
        surf.stroke_rounded_rect(cf_r, 8.0, theme::BORDER_SUBTLE, 1.0, None);
    }
    surf.draw_text(
        ctx,
        &format!("{}  {}", icons::COFFEE, s.caffeine),
        cf_r,
        FontKind::Small11,
        if cf_active {
            theme::TEXT_BRIGHT
        } else {
            theme::TEXT
        },
        TextAlign::Center,
    );
    push_hit(hits, cf_r, HitAction::ToggleCaffeine);
    card1_h
}
