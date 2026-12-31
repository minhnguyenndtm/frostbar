use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::ControlState;
use crate::core::theme::{self, icons};
use crate::surface::{
    D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect};

pub(super) fn bt_strip_height(ctrl: &ControlState) -> f32 {
    if ctrl.bluetooth == Some(true) && ctrl.bt_devices.iter().any(|d| d.battery.is_some()) {
        30.0
    } else {
        0.0
    }
}

pub(super) fn quick_tiles_height(is_apple: bool) -> f32 {
    if is_apple {
        122.0 + 8.0 + 34.0
    } else {
        158.0
    }
}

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
    let is_apple = th.liquid_glass;
    let mod_x = if is_apple { 6.0 } else { 12.0 };
    let inner_x = mod_x + 10.0;
    let inner_w = cw - 20.0;
    let card1_h = if is_apple { 122.0 } else { 158.0 };
    let card1 = D2D_RECT_F {
        left: mod_x,
        top: y,
        right: mod_x + cw,
        bottom: y + card1_h,
    };
    if is_apple {
        surf.draw_apple_glass_panel(card1, 20.0, GlassKind::Popup, None, true);
    } else {
        surf.fill_rounded_rect(card1, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card1, 9.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        s.quick_controls,
        D2D_RECT_F {
            left: inner_x,
            top: y + 7.0,
            right: inner_x + inner_w,
            bottom: y + 21.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );

    let tile_gap = 6.0;
    let tile_w = (inner_w - tile_gap * 2.0) / 3.0;
    let tile_h = if is_apple { 41.0 } else { 44.0 };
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
        let tx = inner_x + (col as f32) * (tile_w + tile_gap);
        let ty = y + (if is_apple { 22.0 } else { 24.0 }) + (row as f32) * (tile_h + tile_gap);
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
                    th.ws_hover_border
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
                top: tr.top + (if is_apple { 4.0 } else { 5.0 }),
                right: tr.right,
                bottom: tr.top + (if is_apple { 22.0 } else { 25.0 }),
            },
            FontKind::Icon15,
            if active {
                th.prominent_text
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
                top: tr.top + (if is_apple { 22.0 } else { 24.0 }),
                right: tr.right,
                bottom: tr.bottom - 3.0,
            },
            FontKind::Small10,
            if active { th.prominent_text } else { th.text },
            TextAlign::Center,
        );
        push_hit(hits, tr, action);
    }

    // Bluetooth and Caffeine split row: detached floating glass pills in macOS Tahoe Bento mode.
    let (bt_r, cf_r, total_h) = if is_apple {
        let row_top = card1.bottom + 8.0;
        let half_w = (cw - 8.0) * 0.5;
        (
            D2D_RECT_F {
                left: mod_x,
                top: row_top,
                right: mod_x + half_w,
                bottom: row_top + 34.0,
            },
            D2D_RECT_F {
                left: mod_x + half_w + 8.0,
                top: row_top,
                right: mod_x + cw,
                bottom: row_top + 34.0,
            },
            card1_h + 8.0 + 34.0,
        )
    } else {
        let row_top = y + 24.0 + 2.0 * (tile_h + tile_gap);
        let row_half_w = (inner_w - 6.0) * 0.5;
        (
            D2D_RECT_F {
                left: inner_x,
                top: row_top,
                right: inner_x + row_half_w,
                bottom: row_top + 28.0,
            },
            D2D_RECT_F {
                left: inner_x + row_half_w + 6.0,
                top: row_top,
                right: inner_x + inner_w,
                bottom: row_top + 28.0,
            },
            card1_h,
        )
    };

    let bt_active = ctrl.bluetooth == Some(true);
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
    draw_split_pill(
        ctx,
        surf,
        hits,
        bt_r,
        &format!("{bt_icon} {bt_label}"),
        bt_active,
        is_hover(bt_r),
        is_apple,
        HitAction::ToggleBluetooth,
    );

    draw_split_pill(
        ctx,
        surf,
        hits,
        cf_r,
        &format!("{}  {}", icons::COFFEE, s.caffeine),
        ctrl.caffeine,
        is_hover(cf_r),
        is_apple,
        HitAction::ToggleCaffeine,
    );

    let extra_h = bt_strip_height(ctrl);
    if extra_h > 0.0 {
        let strip_top = y + total_h + 6.0;
        let strip_bot = strip_top + 24.0;
        let with_bat: Vec<_> = ctrl
            .bt_devices
            .iter()
            .filter(|d| d.battery.is_some())
            .collect();
        let max_chips = with_bat.len().min(3);
        let gap = 6.0;
        let chip_w = (cw - gap * (max_chips.saturating_sub(1) as f32)) / max_chips.max(1) as f32;
        for (i, dev) in with_bat.iter().take(3).enumerate() {
            let Some(pct) = dev.battery else { continue };
            let cr = D2D_RECT_F {
                left: mod_x + i as f32 * (chip_w + gap),
                top: strip_top,
                right: mod_x + i as f32 * (chip_w + gap) + chip_w,
                bottom: strip_bot,
            };
            let fg = if dev.is_low_battery() {
                th.accent_danger
            } else {
                th.text
            };
            if is_apple {
                surf.draw_glass_control(cr, 12.0, GlassControlStyle::Regular);
            } else {
                surf.fill_rounded_rect(cr, 7.0, th.card_bg);
                surf.stroke_rounded_rect(cr, 7.0, th.border_subtle, 1.0, None);
            }
            let icon = icons::bt_device_icon(dev.kind);
            let txt = format!("{icon} {pct}%");
            surf.draw_text(ctx, &txt, cr, FontKind::Small10Semi, fg, TextAlign::Center);
            hits.push(HitRect {
                rect: cr,
                action: HitAction::ConsumeClick,
                tooltip: Some(format!("{} · {pct}%", dev.name)),
            });
        }
        return total_h + extra_h;
    }
    total_h
}

#[allow(clippy::too_many_arguments)]
fn draw_split_pill(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    rect: D2D_RECT_F,
    label: &str,
    active: bool,
    hovered: bool,
    is_apple: bool,
    action: HitAction,
) {
    let th = theme::active();
    let r = if is_apple { 17.0 } else { 14.0 };
    if is_apple {
        surf.draw_apple_glass_panel(rect, r, GlassKind::Popup, None, true);
        if active {
            surf.draw_glass_control(rect, r, GlassControlStyle::Prominent);
        } else if hovered {
            surf.draw_glass_control(rect, r, GlassControlStyle::Hover);
        }
    } else if active {
        surf.fill_gradient_rounded_rect(rect, 8.0, th.ws_focused_a, th.ws_focused_b, false);
        surf.stroke_rounded_rect(rect, 8.0, th.ws_focused_border, 1.0, None);
    } else {
        surf.fill_rounded_rect(rect, 8.0, if hovered { th.card_hover } else { th.card_bg });
        surf.stroke_rounded_rect(rect, 8.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        label,
        D2D_RECT_F {
            left: rect.left + 8.0,
            top: rect.top,
            right: rect.right - 8.0,
            bottom: rect.bottom,
        },
        FontKind::Small11,
        if active { th.prominent_text } else { th.text },
        TextAlign::Center,
    );
    push_hit(hits, rect, action);
}
