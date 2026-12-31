use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LEFT, VK_RIGHT, VK_SPACE};

use crate::core::i18n::Strings;
use crate::core::state::{MediaRepeatMode, MediaState};
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, SliderKind};

pub const MEDIA_SEEK_STEP_MS: i64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MediaKeyAction {
    Toggle,
    Prev,
    Next,
    SeekDelta(i64),
    ToggleShuffle,
    CycleRepeat,
}

/// Resolves keyboard shortcuts for `PopupKind::Media`.
/// Ignores chords holding `Ctrl` or `Alt`.
pub fn resolve_media_key(vk: u16, ctrl: bool, alt: bool, shift: bool) -> Option<MediaKeyAction> {
    if ctrl || alt {
        return None;
    }
    if shift {
        return match vk {
            v if v == VK_LEFT.0 => Some(MediaKeyAction::SeekDelta(-MEDIA_SEEK_STEP_MS)),
            v if v == VK_RIGHT.0 => Some(MediaKeyAction::SeekDelta(MEDIA_SEEK_STEP_MS)),
            _ => None,
        };
    }
    match vk {
        v if v == VK_SPACE.0 || v == b'K' as u16 => Some(MediaKeyAction::Toggle),
        v if v == VK_LEFT.0 || v == b'J' as u16 => Some(MediaKeyAction::Prev),
        v if v == VK_RIGHT.0 || v == b'L' as u16 => Some(MediaKeyAction::Next),
        v if v == b'S' as u16 => Some(MediaKeyAction::ToggleShuffle),
        v if v == b'R' as u16 => Some(MediaKeyAction::CycleRepeat),
        _ => None,
    }
}

/// Computes a clamped playback seek target in milliseconds, or `None` when duration is unknown.
pub fn step_media_position_ms(pos_ms: u64, duration_ms: u64, delta_ms: i64) -> Option<u64> {
    if duration_ms == 0 {
        return None;
    }
    let next = (pos_ms as i128 + delta_ms as i128).clamp(0, duration_ms as i128);
    Some(next as u64)
}

/// Returns true when the pointer `(x, y)` is directly over the media seek progress bar.
pub fn hit_media_seek_slider(hits: &[HitRect], x: f32, y: f32) -> bool {
    matches!(
        crate::ui::hit_test(hits, x, y).map(|h| &h.action),
        Some(HitAction::Slider(SliderKind::MediaSeek, _))
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_seek_bar(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    media: &MediaState,
    w: f32,
    dragging_seek: bool,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let th = theme::active();
    let seek_top = 114.0;
    let track_r = D2D_RECT_F {
        left: 14.0,
        top: seek_top + 8.0,
        right: w - 14.0,
        bottom: seek_top + 13.0,
    };
    let seek_hit_r = D2D_RECT_F {
        left: track_r.left - 4.0,
        top: seek_top,
        right: track_r.right + 4.0,
        bottom: seek_top + 24.0,
    };
    let frac = if media.duration_ms > 0 {
        (media.position_ms as f32 / media.duration_ms as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if th.liquid_glass {
        let pill_r = D2D_RECT_F {
            left: 14.0,
            top: seek_top + 1.0,
            right: w - 14.0,
            bottom: seek_top + 17.0,
        };
        surf.draw_tahoe_slider(
            ctx,
            pill_r,
            frac,
            "",
            "",
            th.accent_sky,
            dragging_seek || is_hover(seek_hit_r),
            !media.can_seek,
        );
    } else {
        surf.fill_rounded_rect(track_r, 2.5, th.slider_track);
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
                if media.can_seek {
                    th.accent_sky
                } else {
                    th.text_dim
                },
            );
        }
        if media.duration_ms > 0 && media.can_seek {
            let cy = (track_r.top + track_r.bottom) * 0.5;
            surf.draw_glass_slider_thumb(
                thumb_x,
                cy,
                th.accent_cyan,
                dragging_seek || is_hover(seek_hit_r),
            );
        }
    }
    if media.can_seek && media.duration_ms > 0 {
        hits.push(HitRect {
            rect: seek_hit_r,
            action: HitAction::Slider(SliderKind::MediaSeek, track_r),
            tooltip: Some(s.media_seek_tip.into()),
        });
    }
    surf.draw_text(
        ctx,
        &MediaState::format_time_ms(media.position_ms),
        D2D_RECT_F {
            left: 14.0,
            top: seek_top + 18.0,
            right: 120.0,
            bottom: seek_top + 32.0,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &MediaState::format_time_ms(media.duration_ms),
        D2D_RECT_F {
            left: w - 120.0,
            top: seek_top + 18.0,
            right: w - 14.0,
            bottom: seek_top + 32.0,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Right,
    );
}

pub(super) fn draw_transport(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    s: &Strings,
    media: &MediaState,
    w: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let th = theme::active();
    let shuffle_active = media.shuffle == Some(true);
    let repeat_mode = media.repeat.unwrap_or(MediaRepeatMode::Off);
    let repeat_active = repeat_mode != MediaRepeatMode::Off;

    let cx = w * 0.5;
    let play_l = cx - 22.0;
    let play_r = cx + 22.0;
    let inner_gap = if w < 244.0 {
        ((w - 176.0) / 4.0).clamp(3.0, 14.0)
    } else {
        14.0
    };
    let outer_gap = if w < 244.0 {
        ((w - 176.0) / 4.0).clamp(3.0, 18.0)
    } else {
        18.0
    };
    let prev_r = play_l - inner_gap;
    let prev_l = prev_r - 32.0;
    let shuf_r = prev_l - outer_gap;
    let shuf_l = shuf_r - 30.0;
    let next_l = play_r + inner_gap;
    let next_r = next_l + 32.0;
    let rep_l = next_r + outer_gap;
    let rep_r = rep_l + 30.0;

    let icon_buttons: [(D2D_RECT_F, &str, bool, bool, HitAction, &str); 4] = [
        (
            D2D_RECT_F {
                left: shuf_l,
                top: 158.0,
                right: shuf_r,
                bottom: 190.0,
            },
            icons::SWAP_H,
            shuffle_active,
            true,
            HitAction::MediaToggleShuffle,
            s.media_shuffle_tip,
        ),
        (
            D2D_RECT_F {
                left: prev_l,
                top: 158.0,
                right: prev_r,
                bottom: 190.0,
            },
            icons::PREV,
            false,
            media.can_prev,
            HitAction::MediaPrev,
            s.media_prev_tip,
        ),
        (
            D2D_RECT_F {
                left: next_l,
                top: 158.0,
                right: next_r,
                bottom: 190.0,
            },
            icons::NEXT,
            false,
            media.can_next,
            HitAction::MediaNext,
            s.media_next_tip,
        ),
        (
            D2D_RECT_F {
                left: rep_l,
                top: 158.0,
                right: rep_r,
                bottom: 190.0,
            },
            icons::REFRESH,
            repeat_active,
            true,
            HitAction::MediaCycleRepeat,
            s.media_repeat_tip,
        ),
    ];

    for (r, icon, active, enabled, action, tip) in icon_buttons {
        if th.liquid_glass {
            let st = if active {
                GlassControlStyle::Prominent
            } else if enabled && is_hover(r) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            };
            surf.draw_glass_control(r, 16.0, st);
        } else if active {
            surf.fill_gradient_rounded_rect(r, 8.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(r, 8.0, th.ws_focused_border, 1.0, None);
        } else {
            surf.fill_rounded_rect(
                r,
                8.0,
                if enabled && is_hover(r) {
                    th.card_hover
                } else {
                    th.card_bg
                },
            );
            surf.stroke_rounded_rect(
                r,
                8.0,
                if enabled && is_hover(r) {
                    th.ws_hover_border
                } else {
                    th.border_subtle
                },
                1.0,
                None,
            );
        }
        let icon_color = if !enabled {
            th.text_dim
        } else if active {
            th.prominent_text
        } else {
            th.text
        };
        surf.draw_text(
            ctx,
            icon,
            r,
            FontKind::Icon13,
            icon_color,
            TextAlign::Center,
        );
        if matches!(action, HitAction::MediaCycleRepeat) && repeat_mode == MediaRepeatMode::Track {
            let badge_cx = r.right - 6.0;
            let badge_cy = r.top + 7.0;
            surf.fill_circle(badge_cx, badge_cy, 7.0, th.accent_cyan);
            surf.draw_text(
                ctx,
                "1",
                D2D_RECT_F {
                    left: badge_cx - 7.0,
                    top: badge_cy - 8.0,
                    right: badge_cx + 7.0,
                    bottom: badge_cy + 7.0,
                },
                FontKind::Small10Semi,
                if th.is_light {
                    th.prominent_text
                } else {
                    th.dark_text
                },
                TextAlign::Center,
            );
        }
        if enabled {
            hits.push(HitRect {
                rect: r,
                action,
                tooltip: Some(tip.into()),
            });
        }
    }

    let play_r = D2D_RECT_F {
        left: play_l,
        top: 152.0,
        right: play_r,
        bottom: 196.0,
    };
    let play_hover = is_hover(play_r);
    if th.liquid_glass {
        surf.draw_glass_control(
            play_r,
            22.0,
            if play_hover {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Prominent
            },
        );
        surf.draw_text(
            ctx,
            if media.is_playing {
                icons::PAUSE
            } else {
                icons::PLAY
            },
            play_r,
            FontKind::Icon15,
            if play_hover {
                th.text_bright
            } else {
                th.prominent_text
            },
            TextAlign::Center,
        );
    } else {
        let pcx = (play_r.left + play_r.right) * 0.5;
        let pcy = (play_r.top + play_r.bottom) * 0.5;
        surf.fill_circle(
            pcx,
            pcy,
            22.0,
            theme::rgba(125, 207, 255, if play_hover { 0.30 } else { 0.18 }),
        );
        surf.fill_circle(
            pcx,
            pcy,
            18.0,
            if play_hover {
                th.accent_cyan
            } else {
                th.accent_sky
            },
        );
        surf.stroke_circle(pcx, pcy, 18.0, th.slider_thumb_border, 1.5);
        surf.draw_text(
            ctx,
            if media.is_playing {
                icons::PAUSE
            } else {
                icons::PLAY
            },
            play_r,
            FontKind::Icon15,
            th.dark_text,
            TextAlign::Center,
        );
    }
    hits.push(HitRect {
        rect: play_r,
        action: HitAction::MediaToggle,
        tooltip: Some(
            if media.is_playing {
                s.media_pause_tip
            } else {
                s.media_play_tip
            }
            .into(),
        ),
    });
}

pub(super) fn draw_sessions(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    media: &MediaState,
    preferred_app: &str,
    auto_tip: &str,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let w = surf.width as f32;
    let th = theme::active();
    let pref = preferred_app.trim();
    let show_strip = media.sessions.len() > 1 || (!pref.is_empty() && !media.sessions.is_empty());
    if !show_strip {
        return;
    }
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 206.0,
            right: w - 12.0,
            bottom: 207.0,
        },
        th.border_subtle,
    );
    let max_x = w - 14.0;
    let mut sx = 14.0;
    if !pref.is_empty() {
        let auto_lbl = "Auto";
        let chip_w = (ctx.measure_text(auto_lbl, FontKind::Small10) + 16.0).max(44.0);
        let chip_r = D2D_RECT_F {
            left: sx,
            top: 214.0,
            right: sx + chip_w,
            bottom: 242.0,
        };
        if th.liquid_glass {
            surf.draw_glass_control(
                chip_r,
                14.0,
                if is_hover(chip_r) {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            surf.fill_rounded_rect(
                chip_r,
                7.0,
                if is_hover(chip_r) {
                    th.card_hover
                } else {
                    th.card_bg
                },
            );
            surf.stroke_rounded_rect(
                chip_r,
                7.0,
                if is_hover(chip_r) {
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
            auto_lbl,
            chip_r,
            FontKind::Small10,
            th.text_muted,
            TextAlign::Center,
        );
        hits.push(HitRect {
            rect: chip_r,
            action: HitAction::MediaSelectSession(String::new()),
            tooltip: Some(auto_tip.to_string()),
        });
        sx += chip_w + 6.0;
    }
    let total_sessions = media.sessions.len();
    for (sess_idx, sess) in media.sessions.iter().enumerate() {
        let base_label = if sess.label.is_empty() {
            sess.id.as_str()
        } else {
            sess.label.as_str()
        };
        if base_label.is_empty() {
            continue;
        }
        let is_preferred = !pref.is_empty()
            && (sess.id.eq_ignore_ascii_case(pref) || sess.label.eq_ignore_ascii_case(pref));
        let label = if is_preferred {
            format!("• {base_label}")
        } else {
            base_label.to_string()
        };
        let chip_w = (ctx.measure_text(&label, FontKind::Small10) + 18.0).clamp(46.0, 136.0);
        if sx + chip_w > max_x + 0.5 {
            let rem = total_sessions.saturating_sub(sess_idx);
            if rem > 0 {
                let badge = format!("+{rem}");
                let bw = (ctx.measure_text(&badge, FontKind::Small10Semi) + 12.0).max(28.0);
                let br = D2D_RECT_F {
                    left: (max_x - bw).max(sx),
                    top: 214.0,
                    right: max_x,
                    bottom: 242.0,
                };
                if br.right > br.left + 12.0 {
                    surf.fill_rounded_rect(br, 7.0, th.pill_bg);
                    surf.stroke_rounded_rect(br, 7.0, th.border_subtle, 1.0, None);
                    surf.draw_text(
                        ctx,
                        &badge,
                        br,
                        FontKind::Small10Semi,
                        th.text_muted,
                        TextAlign::Center,
                    );
                }
            }
            break;
        }
        let chip_r = D2D_RECT_F {
            left: sx,
            top: 214.0,
            right: sx + chip_w,
            bottom: 242.0,
        };
        let active = sess.id == media.active_session_id
            || (media.active_session_id.is_empty() && sess.id == media.source_app);
        if th.liquid_glass {
            let st = if active {
                GlassControlStyle::Prominent
            } else if is_hover(chip_r) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            };
            surf.draw_glass_control(chip_r, 14.0, st);
        } else if active {
            surf.fill_gradient_rounded_rect(chip_r, 7.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(chip_r, 7.0, th.ws_focused_border, 1.0, None);
        } else {
            surf.fill_rounded_rect(
                chip_r,
                7.0,
                if is_hover(chip_r) {
                    th.card_hover
                } else {
                    th.card_bg
                },
            );
            surf.stroke_rounded_rect(
                chip_r,
                7.0,
                if is_hover(chip_r) {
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
            &label,
            D2D_RECT_F {
                left: chip_r.left + 6.0,
                top: chip_r.top,
                right: chip_r.right - 6.0,
                bottom: chip_r.bottom,
            },
            FontKind::Small10,
            if active { th.prominent_text } else { th.text },
            TextAlign::Center,
        );
        push_hit(hits, chip_r, HitAction::MediaSelectSession(sess.id.clone()));
        sx += chip_w + 6.0;
    }
}
