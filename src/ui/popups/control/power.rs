use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::{AudioDevice, AudioState, ControlState};
use crate::core::theme::{self, icons};
use crate::surface::{
    D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, PowerOp};

pub(super) fn power_buttons_height(is_apple: bool) -> f32 {
    if is_apple {
        54.0
    } else {
        60.0
    }
}

pub(super) fn power_plans_height(plan_count: usize, is_apple: bool) -> f32 {
    let shown = plan_count.min(4);
    if shown == 0 {
        0.0
    } else {
        let row_step = if is_apple { 26.0 } else { 30.0 };
        24.0 + (shown as f32) * row_step + 8.0
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_power_plans(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    ctrl: &ControlState,
    y: f32,
    h: f32,
    cw: f32,
    allow_overflow: bool,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) -> f32 {
    let th = theme::active();
    if ctrl.power_plans.is_empty() {
        return 0.0;
    }
    let is_apple = th.liquid_glass;
    let mod_x = if is_apple { 6.0 } else { 12.0 };
    let inner_x = mod_x + 10.0;
    let inner_w = cw - 20.0;
    let row_step = if is_apple { 26.0 } else { 30.0 };
    let row_h = if is_apple { 23.0 } else { 26.0 };
    let max_plans = if allow_overflow {
        4
    } else {
        let bot_pad = if is_apple { 6.0 } else { 12.0 };
        let btns_h = power_buttons_height(is_apple) + 8.0;
        ((h - bot_pad - btns_h - y - 24.0) / row_step)
            .floor()
            .clamp(0.0, 4.0) as usize
    };
    if max_plans == 0 {
        return 0.0;
    }
    let shown_plans: Vec<_> = ctrl.power_plans.iter().take(max_plans).collect();
    let card3_h = 24.0 + (shown_plans.len() as f32) * row_step;
    let card3 = D2D_RECT_F {
        left: mod_x,
        top: y,
        right: mod_x + cw,
        bottom: y + card3_h,
    };
    if is_apple {
        surf.draw_apple_glass_panel(card3, 20.0, GlassKind::Popup, None, true);
    } else {
        surf.fill_rounded_rect(card3, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card3, 9.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        s.power_plan_label,
        D2D_RECT_F {
            left: inner_x,
            top: y + 6.0,
            right: inner_x + inner_w,
            bottom: y + 20.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );
    for (i, plan) in shown_plans.iter().enumerate() {
        let pr = D2D_RECT_F {
            left: inner_x,
            top: y + 22.0 + (i as f32) * row_step,
            right: inner_x + inner_w,
            bottom: y + 22.0 + (i as f32) * row_step + row_h,
        };
        if th.liquid_glass {
            let st = if plan.active {
                GlassControlStyle::Prominent
            } else if is_hover(pr) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            };
            surf.draw_glass_control(pr, 13.0, st);
        } else if plan.active {
            surf.fill_gradient_rounded_rect(pr, 7.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(pr, 7.0, th.ws_focused_border, 1.0, None);
        } else {
            surf.fill_rounded_rect(
                pr,
                7.0,
                if is_hover(pr) {
                    th.card_hover
                } else {
                    th.card_bg
                },
            );
            surf.stroke_rounded_rect(pr, 7.0, th.border_subtle, 1.0, None);
        }
        let icon = if plan.active {
            icons::CHECK_CIRCLE
        } else {
            icons::CIRCLE_O
        };
        surf.draw_text(
            ctx,
            &format!("{icon}  {}", plan.name),
            D2D_RECT_F {
                left: pr.left + 8.0,
                top: pr.top,
                right: pr.right - 8.0,
                bottom: pr.bottom,
            },
            FontKind::Small11,
            if plan.active {
                th.prominent_text
            } else {
                th.text
            },
            TextAlign::Left,
        );
        push_hit(hits, pr, HitAction::SetPowerPlan(plan.guid.clone()));
    }
    card3_h + 8.0
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_power_buttons(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    confirm_op: Option<PowerOp>,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let th = theme::active();
    let is_apple = th.liquid_glass;
    let mod_x = if is_apple { 6.0 } else { 12.0 };
    let inner_x = mod_x + 10.0;
    let inner_w = cw - 20.0;
    let card4_h = if is_apple { 54.0 } else { 60.0 };
    let card4 = D2D_RECT_F {
        left: mod_x,
        top: y,
        right: mod_x + cw,
        bottom: y + card4_h,
    };
    if is_apple {
        surf.draw_apple_glass_panel(card4, 20.0, GlassKind::Popup, None, true);
    } else {
        surf.fill_rounded_rect(card4, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card4, 9.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        s.power_section,
        D2D_RECT_F {
            left: inner_x,
            top: y + 6.0,
            right: inner_x + inner_w,
            bottom: y + 19.0,
        },
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Left,
    );

    let pgap = 6.0;
    let pw = (inner_w - pgap * 3.0) / 4.0;
    let pspecs = [
        (PowerOp::Lock, icons::LOCK, s.lock, false),
        (PowerOp::Sleep, icons::SLEEP, s.sleep, false),
        (PowerOp::Restart, icons::RESTART, s.restart, true),
        (PowerOp::Shutdown, icons::POWER, s.shutdown, true),
    ];
    for (i, (op, icon, label, base_danger)) in pspecs.into_iter().enumerate() {
        let px = inner_x + (i as f32) * (pw + pgap);
        let pr = D2D_RECT_F {
            left: px,
            top: y + (if is_apple { 21.0 } else { 24.0 }),
            right: px + pw,
            bottom: y + (if is_apple { 47.0 } else { 51.0 }),
        };
        let is_conf = confirm_op == Some(op);
        let bg = if is_conf {
            th.danger_confirm_bg
        } else if base_danger {
            th.danger_bg
        } else if is_hover(pr) {
            th.card_hover
        } else {
            th.card_bg
        };
        let bdr = if is_conf || base_danger {
            th.danger_border
        } else {
            th.border_subtle
        };
        let danger_hov = is_apple && base_danger && is_hover(pr);
        let col = if is_conf || danger_hov {
            th.prominent_text
        } else if base_danger {
            th.accent_danger
        } else {
            th.text
        };
        if th.liquid_glass {
            let st = if is_conf {
                GlassControlStyle::DangerProminent
            } else if base_danger {
                if is_hover(pr) {
                    GlassControlStyle::DangerProminent
                } else {
                    GlassControlStyle::Danger
                }
            } else if is_hover(pr) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            };
            surf.draw_glass_control(pr, 13.0, st);
        } else {
            surf.fill_rounded_rect(pr, 7.0, bg);
            surf.stroke_rounded_rect(pr, 7.0, bdr, 1.0, None);
        }
        surf.draw_text(
            ctx,
            &format!("{icon} {}", if is_conf { s.confirm } else { label }),
            pr,
            FontKind::Small10,
            col,
            TextAlign::Center,
        );
        push_hit(hits, pr, HitAction::PowerConfirm(op));
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_device_dropdown(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    devices: &[AudioDevice],
    anchor: D2D_RECT_F,
    w: f32,
    h: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    make_action: impl Fn(String) -> HitAction,
) {
    let th = theme::active();
    let list_h = (devices.len() as f32) * 24.0 + 4.0;
    let space_below = (h - 12.0) - (anchor.bottom + 2.0);
    let space_above = (anchor.top - 2.0) - 52.0;
    let flip_up = space_below < list_h.min(52.0) && space_above > space_below;
    let mr = if flip_up {
        let bottom = anchor.top - 2.0;
        let top = (bottom - list_h).max(52.0);
        D2D_RECT_F {
            left: anchor.left,
            top,
            right: anchor.right,
            bottom,
        }
    } else {
        D2D_RECT_F {
            left: anchor.left,
            top: anchor.bottom + 2.0,
            right: anchor.right,
            bottom: (anchor.bottom + 2.0 + list_h).min(h - 12.0),
        }
    };
    push_hit(
        hits,
        D2D_RECT_F {
            left: 0.0,
            top: 0.0,
            right: w,
            bottom: h,
        },
        HitAction::DismissControlMenus,
    );
    if th.liquid_glass {
        surf.draw_apple_glass_panel(
            mr,
            14.0,
            GlassKind::Popup,
            surf.sub_backdrop_region(mr),
            true,
        );
    } else {
        surf.draw_themed_panel(
            mr,
            7.0,
            th.popup_bg,
            th.popup_border,
            GlassKind::Tooltip,
            surf.sub_backdrop_region(mr),
        );
    }
    push_hit(hits, mr, HitAction::ConsumeClick);
    for (i, d) in devices.iter().enumerate() {
        let ir = D2D_RECT_F {
            left: mr.left + 2.0,
            top: mr.top + 2.0 + (i as f32) * 24.0,
            right: mr.right - 2.0,
            bottom: mr.top + 2.0 + (i as f32) * 24.0 + 22.0,
        };
        if ir.bottom > mr.bottom {
            break;
        }
        if is_hover(ir) {
            if th.liquid_glass {
                surf.draw_glass_control(ir, 11.0, GlassControlStyle::Hover);
            } else {
                surf.fill_rounded_rect(ir, 5.0, th.card_hover);
            }
        }
        surf.draw_text(
            ctx,
            &format!("{}{}", if d.is_default { "★ " } else { "" }, d.name),
            D2D_RECT_F {
                left: ir.left + 6.0,
                top: ir.top,
                right: ir.right - 6.0,
                bottom: ir.bottom,
            },
            FontKind::Small10,
            th.text_bright,
            TextAlign::Left,
        );
        push_hit(hits, ir, make_action(d.id.clone()));
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_device_menus(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    audio: &AudioState,
    out_menu_rect: Option<D2D_RECT_F>,
    in_menu_rect: Option<D2D_RECT_F>,
    w: f32,
    h: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    if let Some(anchor) = out_menu_rect {
        draw_device_dropdown(
            ctx,
            surf,
            hits,
            &audio.playback,
            anchor,
            w,
            h,
            &is_hover,
            HitAction::SelectPlaybackDevice,
        );
    }
    if let Some(anchor) = in_menu_rect {
        draw_device_dropdown(
            ctx,
            surf,
            hits,
            &audio.recording,
            anchor,
            w,
            h,
            &is_hover,
            HitAction::SelectRecordingDevice,
        );
    }
}
