use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::AudioState;
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, SliderKind};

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
    let card = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: h - 14.0,
    };
    if th.liquid_glass {
        surf.draw_glass_control(card, 12.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(card, 9.0, th.card_bg);
        surf.stroke_rounded_rect(card, 9.0, th.border_subtle, 1.0, None);
    }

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

    let row_h = 56.0;
    let content_h = 6.0 + audio.sessions.len() as f32 * row_h + 6.0;
    let visible_h = (card.bottom - card.top).max(0.0);
    let max_scroll = (content_h - visible_h).max(0.0);
    *max_scroll_y = max_scroll;
    let scroll = (*scroll_y).clamp(0.0, max_scroll);
    *scroll_y = scroll;

    surf.push_clip(card);
    let content_top = card.top + 6.0;
    for (i, sess) in audio.sessions.iter().enumerate() {
        let row_top = content_top + i as f32 * row_h - scroll;
        let row_bottom = row_top + row_h;
        if row_bottom <= card.top || row_top >= card.bottom {
            continue;
        }

        surf.draw_text(
            ctx,
            &sess.name,
            D2D_RECT_F {
                left: 22.0,
                top: row_top + 2.0,
                right: w - 20.0,
                bottom: row_top + 18.0,
            },
            FontKind::Small10Semi,
            th.text,
            TextAlign::Left,
        );

        let icon_r = D2D_RECT_F {
            left: 22.0,
            top: row_top + 20.0,
            right: 46.0,
            bottom: row_top + 44.0,
        };
        let clipped_icon = D2D_RECT_F {
            left: icon_r.left,
            top: icon_r.top.max(card.top),
            right: icon_r.right,
            bottom: icon_r.bottom.min(card.bottom),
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
            push_hit(
                hits,
                clipped_icon,
                HitAction::ToggleAppSessionMute(sess.id.clone()),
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
            th.accent_cyan,
            TextAlign::Center,
        );

        let track_r = D2D_RECT_F {
            left: 54.0,
            top: row_top + 29.5,
            right: w - 62.0,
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
                th.accent_sky,
            );
        }
        let cy = (track_r.top + track_r.bottom) * 0.5;
        let is_dragging = matches!(
            dragging_kind,
            Some(SliderKind::AppSession(id)) if id == &sess.id
        );
        surf.draw_glass_slider_thumb(
            thumb_x,
            cy,
            th.accent_cyan,
            is_dragging || is_hover(hit_track),
        );

        surf.draw_text(
            ctx,
            &format!("{}%", sess.volume),
            D2D_RECT_F {
                left: w - 58.0,
                top: row_top + 20.0,
                right: w - 20.0,
                bottom: row_top + 44.0,
            },
            FontKind::Small11,
            th.text_bright,
            TextAlign::Right,
        );
        let clipped_track = D2D_RECT_F {
            left: hit_track.left,
            top: hit_track.top.max(card.top),
            right: hit_track.right,
            bottom: hit_track.bottom.min(card.bottom),
        };
        if clipped_track.bottom > clipped_track.top {
            push_hit(
                hits,
                clipped_track,
                HitAction::Slider(SliderKind::AppSession(sess.id.clone()), track_r),
            );
        }
    }
    surf.pop_clip();
}
