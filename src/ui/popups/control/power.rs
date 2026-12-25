use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::{AudioDevice, AudioState, ControlState};
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, PowerOp};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_power_plans(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    ctrl: &ControlState,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) -> f32 {
    if ctrl.power_plans.is_empty() {
        return 0.0;
    }
    let shown_plans: Vec<_> = ctrl.power_plans.iter().take(4).collect();
    let card3_h = 26.0 + (shown_plans.len() as f32) * 30.0;
    let card3 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card3_h,
    };
    surf.fill_rounded_rect(card3, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card3, 9.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        s.power_plan_label,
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
    for (i, plan) in shown_plans.iter().enumerate() {
        let pr = D2D_RECT_F {
            left: 22.0,
            top: y + 24.0 + (i as f32) * 30.0,
            right: 22.0 + cw - 20.0,
            bottom: y + 24.0 + (i as f32) * 30.0 + 26.0,
        };
        if plan.active {
            surf.fill_gradient_rounded_rect(
                pr,
                7.0,
                theme::rgba(56, 189, 248, 0.28),
                theme::rgba(129, 140, 248, 0.28),
                false,
            );
            surf.stroke_rounded_rect(pr, 7.0, theme::rgba(125, 207, 255, 0.55), 1.0, None);
        } else {
            surf.fill_rounded_rect(
                pr,
                7.0,
                if is_hover(pr) {
                    theme::CARD_HOVER
                } else {
                    theme::rgba(15, 23, 42, 0.55)
                },
            );
            surf.stroke_rounded_rect(pr, 7.0, theme::BORDER_SUBTLE, 1.0, None);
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
                theme::TEXT_BRIGHT
            } else {
                theme::TEXT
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
    let card4_h = 60.0;
    let card4 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card4_h,
    };
    surf.fill_rounded_rect(card4, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card4, 9.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        s.power_section,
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

    let pgap = 6.0;
    let pw = (cw - 20.0 - pgap * 3.0) / 4.0;
    let pspecs = [
        (PowerOp::Lock, icons::LOCK, s.lock, false),
        (PowerOp::Sleep, icons::SLEEP, s.sleep, false),
        (PowerOp::Restart, icons::RESTART, s.restart, true),
        (PowerOp::Shutdown, icons::POWER, s.shutdown, true),
    ];
    for (i, (op, icon, label, base_danger)) in pspecs.into_iter().enumerate() {
        let px = 22.0 + (i as f32) * (pw + pgap);
        let pr = D2D_RECT_F {
            left: px,
            top: y + 24.0,
            right: px + pw,
            bottom: y + 51.0,
        };
        let is_conf = confirm_op == Some(op);
        let bg = if is_conf {
            theme::DANGER_CONFIRM_BG
        } else if base_danger {
            theme::DANGER_BG
        } else if is_hover(pr) {
            theme::CARD_HOVER
        } else {
            theme::rgba(15, 23, 42, 0.65)
        };
        let bdr = if is_conf || base_danger {
            theme::DANGER_BORDER
        } else {
            theme::BORDER_SUBTLE
        };
        let col = if is_conf {
            theme::WHITE
        } else if base_danger {
            theme::ACCENT_DANGER
        } else {
            theme::TEXT
        };
        surf.fill_rounded_rect(pr, 7.0, bg);
        surf.stroke_rounded_rect(pr, 7.0, bdr, 1.0, None);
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
    h: f32,
    is_hover: &impl Fn(D2D_RECT_F) -> bool,
    make_action: impl Fn(String) -> HitAction,
) {
    let list_h = (devices.len() as f32) * 24.0 + 4.0;
    let mr = D2D_RECT_F {
        left: anchor.left,
        top: anchor.bottom + 2.0,
        right: anchor.right,
        bottom: (anchor.bottom + 2.0 + list_h).min(h - 12.0),
    };
    surf.fill_rounded_rect(mr, 7.0, theme::rgba(9, 13, 22, 0.98));
    surf.stroke_rounded_rect(mr, 7.0, theme::POPUP_BORDER, 1.0, None);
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
            surf.fill_rounded_rect(ir, 5.0, theme::CARD_HOVER);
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
            theme::TEXT_BRIGHT,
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
            h,
            &is_hover,
            HitAction::SelectRecordingDevice,
        );
    }
}
