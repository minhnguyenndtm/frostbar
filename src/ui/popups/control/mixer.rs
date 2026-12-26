use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::AudioState;
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, SliderKind};

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_mixer(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    audio: &AudioState,
    scroll_y: &mut f32,
    max_scroll_y: &mut f32,
    w: f32,
    h: f32,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let card = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: h - 14.0,
    };
    surf.fill_rounded_rect(card, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card, 9.0, theme::BORDER_SUBTLE, 1.0, None);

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
            theme::TEXT_MUTED,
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
            theme::TEXT,
            TextAlign::Left,
        );

        let icon_r = D2D_RECT_F {
            left: 22.0,
            top: row_top + 20.0,
            right: 46.0,
            bottom: row_top + 44.0,
        };
        surf.fill_rounded_rect(
            icon_r,
            6.0,
            if is_hover(icon_r) {
                theme::CARD_HOVER
            } else {
                theme::rgba(15, 23, 42, 0.7)
            },
        );
        surf.stroke_rounded_rect(icon_r, 6.0, theme::BORDER_SUBTLE, 1.0, None);
        push_hit(
            hits,
            icon_r,
            HitAction::ToggleAppSessionMute(sess.id.clone()),
        );
        surf.draw_text(
            ctx,
            if sess.is_muted {
                icons::VOL_OFF
            } else {
                icons::VOL_HIGH
            },
            icon_r,
            FontKind::Icon13,
            theme::ACCENT_CYAN,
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
        surf.fill_rounded_rect(track_r, 2.5, theme::SLIDER_TRACK);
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
                theme::ACCENT_SKY,
            );
        }
        let cy = (track_r.top + track_r.bottom) * 0.5;
        surf.fill_circle(thumb_x, cy, 8.5, theme::rgba(125, 207, 255, 0.25));
        surf.fill_circle(thumb_x, cy, 6.0, theme::ACCENT_CYAN);
        surf.stroke_circle(thumb_x, cy, 6.0, theme::SLIDER_THUMB_BORDER, 1.8);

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
            theme::TEXT_BRIGHT,
            TextAlign::Right,
        );
        push_hit(
            hits,
            hit_track,
            HitAction::Slider(SliderKind::AppSession(sess.id.clone()), track_r),
        );
    }
    surf.pop_clip();
}
