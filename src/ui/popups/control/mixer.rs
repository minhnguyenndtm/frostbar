use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::AudioState;
use crate::core::theme::{self, icons};
use crate::surface::{
    D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::{HitAction, HitRect, SliderKind};

pub const SESSION_VOL_WHEEL_STEP: i32 = 5;

pub fn step_session_volume(cur: u8, wheel_delta: i16) -> u8 {
    let cur = cur.min(100) as i32;
    if wheel_delta > 0 {
        (cur + SESSION_VOL_WHEEL_STEP).min(100) as u8
    } else if wheel_delta < 0 {
        (cur - SESSION_VOL_WHEEL_STEP).max(0) as u8
    } else {
        cur as u8
    }
}

/// Applies a mouse-wheel step to a mixer app session.
/// Returns `(next_volume, vol_changed, unmuted)` when the session exists and `wheel_delta != 0`.
pub fn apply_session_wheel(
    audio: &mut AudioState,
    id: &str,
    wheel_delta: i16,
) -> Option<(u8, bool, bool)> {
    if wheel_delta == 0 {
        return None;
    }
    let sess = audio.sessions.iter_mut().find(|s| s.id == id)?;
    let next = step_session_volume(sess.volume, wheel_delta);
    let vol_changed = next != sess.volume;
    let unmute = wheel_delta > 0 && next > 0 && sess.is_muted;
    if vol_changed {
        sess.volume = next;
    }
    if unmute {
        sess.is_muted = false;
    }
    Some((next, vol_changed, unmute))
}

/// Resolves the app session ID when the pointer is directly over a mixer volume slider.
pub fn hit_app_session_slider(hits: &[HitRect], x: f32, y: f32) -> Option<&str> {
    match crate::ui::hit_test(hits, x, y)?.action {
        HitAction::Slider(SliderKind::AppSession(ref id), _) => Some(id.as_str()),
        _ => None,
    }
}

/// Resolves the app session ID for middle-click quick mute on any part of a mixer app row.
pub fn hit_app_session_for_middle_click(hits: &[HitRect], x: f32, y: f32) -> Option<&str> {
    match crate::ui::hit_test(hits, x, y)?.action {
        HitAction::ToggleAppSessionMute(ref id)
        | HitAction::Slider(SliderKind::AppSession(ref id), _)
        | HitAction::MixerAppRow(ref id) => Some(id.as_str()),
        _ => None,
    }
}

fn push_mixer_hit(hits: &mut Vec<HitRect>, rect: D2D_RECT_F, action: HitAction, tip: &str) {
    hits.push(HitRect {
        rect,
        action,
        tooltip: Some(tip.into()),
    });
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_mixer(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    audio: &AudioState,
    dragging_kind: Option<&SliderKind>,
    scroll_y: &mut f32,
    max_scroll_y: &mut f32,
    w: f32,
    h: f32,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let th = theme::active();
    let is_apple = th.liquid_glass;
    let mod_x = if is_apple { 6.0 } else { 12.0 };
    let inner_x = mod_x + 10.0;
    let inner_w = cw - 20.0;
    let card = D2D_RECT_F {
        left: mod_x,
        top: y,
        right: mod_x + cw,
        bottom: h - (if is_apple { 6.0 } else { 14.0 }),
    };
    if is_apple {
        surf.draw_apple_glass_panel(card, 20.0, GlassKind::Popup, None, true);
    } else {
        surf.fill_rounded_rect(card, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card, 9.0, th.border_subtle, 1.0, None);
    }

    let footer_h = 22.0;
    let list_bottom = (card.bottom - footer_h).max(card.top);

    if audio.sessions.is_empty() {
        *scroll_y = 0.0;
        *max_scroll_y = 0.0;
        surf.draw_text(
            ctx,
            s.mixer_empty,
            D2D_RECT_F {
                left: card.left + 12.0,
                top: card.top,
                right: card.right - 12.0,
                bottom: card.bottom,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
        return;
    }

    let list_rect = D2D_RECT_F {
        left: card.left,
        top: card.top,
        right: card.right,
        bottom: list_bottom,
    };

    let row_h = 56.0;
    let content_h = 6.0 + audio.sessions.len() as f32 * row_h + 6.0;
    let visible_h = (list_rect.bottom - list_rect.top).max(0.0);
    let max_scroll = (content_h - visible_h).max(0.0);
    *max_scroll_y = max_scroll;
    let scroll = (*scroll_y).clamp(0.0, max_scroll);
    *scroll_y = scroll;

    surf.push_clip(list_rect);
    let content_top = list_rect.top + 6.0;
    let sb_pad = if max_scroll > 0.0 { 6.0 } else { 0.0 };
    let row_right = (if is_apple {
        inner_x + inner_w
    } else {
        w - 20.0
    }) - sb_pad;
    let is_hover_in_list = |r: D2D_RECT_F| {
        let top = r.top.max(list_rect.top);
        let bottom = r.bottom.min(list_rect.bottom);
        bottom > top && is_hover(D2D_RECT_F { top, bottom, ..r })
    };
    for (i, sess) in audio.sessions.iter().enumerate() {
        let row_top = content_top + i as f32 * row_h - scroll;
        let row_bottom = row_top + row_h;
        if row_bottom <= list_rect.top || row_top >= list_rect.bottom {
            continue;
        }

        let clipped_row = D2D_RECT_F {
            left: inner_x,
            top: row_top.max(list_rect.top),
            right: row_right,
            bottom: row_bottom.min(list_rect.bottom),
        };
        if clipped_row.bottom > clipped_row.top {
            push_mixer_hit(
                hits,
                clipped_row,
                HitAction::MixerAppRow(sess.id.clone()),
                s.mixer_hint,
            );
        }

        surf.draw_text(
            ctx,
            &sess.name,
            D2D_RECT_F {
                left: inner_x,
                top: row_top + 2.0,
                right: inner_x + inner_w,
                bottom: row_top + 18.0,
            },
            FontKind::Small10Semi,
            th.text,
            TextAlign::Left,
        );

        let is_dragging = matches!(
            dragging_kind,
            Some(SliderKind::AppSession(id)) if id == &sess.id
        );
        if is_apple {
            let pill_r = D2D_RECT_F {
                left: inner_x,
                top: row_top + 20.0,
                right: inner_x + inner_w,
                bottom: row_top + 44.0,
            };
            let icon = if sess.is_muted {
                icons::VOL_OFF
            } else {
                icons::VOL_HIGH
            };
            let val_txt = if sess.is_muted {
                "Mute".to_string()
            } else {
                format!("{}%", sess.volume)
            };
            let frac = (sess.volume as f32 / 100.0).clamp(0.0, 1.0);
            surf.draw_tahoe_slider(
                ctx,
                pill_r,
                frac,
                icon,
                &val_txt,
                th.accent_sky,
                is_dragging || is_hover_in_list(pill_r),
                sess.is_muted,
            );
            let track_r = D2D_RECT_F {
                left: pill_r.left,
                top: pill_r.top,
                right: (pill_r.right - crate::surface::TAHOE_VALUE_W).max(pill_r.left + 24.0),
                bottom: pill_r.bottom,
            };
            let clipped_icon = D2D_RECT_F {
                left: track_r.left,
                top: track_r.top.max(list_rect.top),
                right: track_r.left + 26.0,
                bottom: track_r.bottom.min(list_rect.bottom),
            };
            let clipped_drag = D2D_RECT_F {
                left: track_r.left + 26.0,
                top: track_r.top.max(list_rect.top),
                right: track_r.right,
                bottom: track_r.bottom.min(list_rect.bottom),
            };
            if clipped_drag.bottom > clipped_drag.top {
                push_mixer_hit(
                    hits,
                    clipped_drag,
                    HitAction::Slider(SliderKind::AppSession(sess.id.clone()), track_r),
                    s.mixer_hint,
                );
            }
            if clipped_icon.bottom > clipped_icon.top {
                push_mixer_hit(
                    hits,
                    clipped_icon,
                    HitAction::ToggleAppSessionMute(sess.id.clone()),
                    s.mixer_hint,
                );
            }
            continue;
        }

        let icon_r = D2D_RECT_F {
            left: 22.0,
            top: row_top + 20.0,
            right: 46.0,
            bottom: row_top + 44.0,
        };
        let clipped_icon = D2D_RECT_F {
            left: icon_r.left,
            top: icon_r.top.max(list_rect.top),
            right: icon_r.right,
            bottom: icon_r.bottom.min(list_rect.bottom),
        };
        let hov = clipped_icon.bottom > clipped_icon.top && is_hover(clipped_icon);
        if th.liquid_glass {
            surf.draw_glass_control(
                icon_r,
                12.0,
                if hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            surf.fill_rounded_rect(icon_r, 6.0, if hov { th.card_hover } else { th.card_bg });
            surf.stroke_rounded_rect(icon_r, 6.0, th.border_subtle, 1.0, None);
        }
        if clipped_icon.bottom > clipped_icon.top {
            push_mixer_hit(
                hits,
                clipped_icon,
                HitAction::ToggleAppSessionMute(sess.id.clone()),
                s.mixer_hint,
            );
        }
        surf.draw_text(
            ctx,
            if sess.is_muted {
                icons::VOL_OFF
            } else {
                icons::VOL_HIGH
            },
            icon_r,
            FontKind::Icon13,
            if sess.is_muted {
                th.text_muted
            } else {
                th.accent_cyan
            },
            TextAlign::Center,
        );

        let track_r = D2D_RECT_F {
            left: 54.0,
            top: row_top + 29.5,
            right: w - 62.0 - sb_pad,
            bottom: row_top + 34.5,
        };
        let hit_track = D2D_RECT_F {
            left: track_r.left - 4.0,
            top: row_top + 20.0,
            right: track_r.right + 4.0,
            bottom: row_top + 44.0,
        };
        surf.fill_rounded_rect(track_r, 2.5, th.slider_track);
        let frac = (sess.volume as f32 / 100.0).clamp(0.0, 1.0);
        let thumb_x = track_r.left + frac * (track_r.right - track_r.left);
        if thumb_x > track_r.left {
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: track_r.left,
                    top: track_r.top,
                    right: thumb_x,
                    bottom: track_r.bottom,
                },
                2.5,
                if sess.is_muted {
                    th.text_dim
                } else {
                    th.accent_sky
                },
            );
        }
        let cy = (track_r.top + track_r.bottom) * 0.5;
        surf.draw_glass_slider_thumb(
            thumb_x,
            cy,
            if sess.is_muted {
                th.text_muted
            } else {
                th.accent_cyan
            },
            is_dragging || is_hover_in_list(hit_track),
        );

        let vol_lbl = if sess.is_muted {
            "Mute".to_string()
        } else {
            format!("{}%", sess.volume)
        };
        surf.draw_text(
            ctx,
            &vol_lbl,
            D2D_RECT_F {
                left: w - 58.0 - sb_pad,
                top: row_top + 20.0,
                right: w - 20.0 - sb_pad,
                bottom: row_top + 44.0,
            },
            FontKind::Small11,
            if sess.is_muted {
                th.text_muted
            } else {
                th.text_bright
            },
            TextAlign::Right,
        );
        let clipped_track = D2D_RECT_F {
            left: hit_track.left,
            top: hit_track.top.max(list_rect.top),
            right: hit_track.right,
            bottom: hit_track.bottom.min(list_rect.bottom),
        };
        if clipped_track.bottom > clipped_track.top {
            push_mixer_hit(
                hits,
                clipped_track,
                HitAction::Slider(SliderKind::AppSession(sess.id.clone()), track_r),
                s.mixer_hint,
            );
        }
    }
    surf.pop_clip();

    if max_scroll > 0.0 {
        let track_h = (visible_h - 4.0).max(16.0);
        let thumb_h = (track_h * (visible_h / content_h)).max(20.0);
        let ty = list_rect.top + 2.0 + (scroll / max_scroll) * (track_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: card.right - 5.0,
                top: ty,
                right: card.right - 2.0,
                bottom: ty + thumb_h,
            },
            1.5,
            th.border_subtle,
        );
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: card.left + 10.0,
            top: list_bottom,
            right: card.right - 10.0,
            bottom: list_bottom + 1.0,
        },
        th.divider,
    );
    surf.draw_text(
        ctx,
        s.mixer_hint,
        D2D_RECT_F {
            left: card.left + 8.0,
            top: list_bottom + 1.0,
            right: card.right - 8.0,
            bottom: card.bottom - 1.0,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );
}
