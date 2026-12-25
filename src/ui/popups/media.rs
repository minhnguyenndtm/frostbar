use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::{AppState, MediaRepeatMode, MediaState};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState, SliderKind};

fn source_badge(media: &MediaState) -> String {
    if let Some(sess) = media.sessions.iter().find(|sess| {
        (!media.active_session_id.is_empty() && sess.id == media.active_session_id)
            || (!media.source_app.is_empty() && sess.id == media.source_app)
    }) {
        if !sess.label.is_empty() {
            return sess.label.clone();
        }
    }
    let raw = media.source_app.trim();
    if raw.is_empty() {
        return String::new();
    }
    let base = raw.rsplit(['\\', '/']).next().unwrap_or(raw);
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".exe") {
        base[..base.len() - 4].to_string()
    } else {
        base.to_string()
    }
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let s = strings(state.lang());
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let media = state
        .media
        .read()
        .ok()
        .map(|m| m.clone())
        .unwrap_or_default();

    surf.begin();
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BG);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BORDER, 1.0, None);

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    surf.fill_rounded_rect(
        close_r,
        7.0,
        if is_hover(close_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(close_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icons::CLOSE,
        close_r,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: close_r,
        action: HitAction::ClosePopup,
        tooltip: None,
    });

    if media.title.is_empty() {
        surf.draw_text(
            ctx,
            icons::PLAY,
            D2D_RECT_F {
                left: 0.0,
                top: h * 0.5 - 40.0,
                right: w,
                bottom: h * 0.5 - 10.0,
            },
            FontKind::Icon15,
            theme::TEXT_DIM,
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            s.media_no_media,
            D2D_RECT_F {
                left: 14.0,
                top: h * 0.5 - 4.0,
                right: w - 14.0,
                bottom: h * 0.5 + 24.0,
            },
            FontKind::Small11,
            theme::TEXT_MUTED,
            TextAlign::Center,
        );
        let _ = surf.end_and_present(hwnd, win_x, win_y);
        return;
    }

    // Keep the uploaded album art bitmap in sync with the current track hash.
    if media.art_hash == 0 || media.art_w == 0 || media.art_h == 0 || media.art_bgra.is_empty() {
        popup.media_art_bmp = None;
    } else {
        let needs_upload = popup
            .media_art_bmp
            .as_ref()
            .is_none_or(|(hash, _)| *hash != media.art_hash);
        if needs_upload {
            popup.media_art_bmp = surf
                .create_bitmap_bgra(media.art_w, media.art_h, &media.art_bgra)
                .map(|bmp| (media.art_hash, bmp));
        }
    }

    // ---- Top row: album art + track info + source badge ----
    let art_r = D2D_RECT_F {
        left: 14.0,
        top: 14.0,
        right: 98.0,
        bottom: 98.0,
    };
    if let Some((_, bmp)) = popup.media_art_bmp.as_ref() {
        surf.fill_rounded_rect(art_r, 10.0, theme::CARD_BG);
        surf.draw_bitmap(bmp, art_r);
        surf.stroke_rounded_rect(art_r, 10.0, theme::rgba(125, 207, 255, 0.45), 1.0, None);
    } else {
        surf.fill_gradient_rounded_rect(
            art_r,
            10.0,
            theme::rgba(30, 41, 66, 0.95),
            theme::rgba(17, 24, 39, 0.95),
            false,
        );
        surf.stroke_rounded_rect(art_r, 10.0, theme::BORDER_SUBTLE, 1.0, None);
        surf.draw_text(
            ctx,
            icons::PLAY,
            art_r,
            FontKind::Icon15,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
    }

    let text_left = 110.0;
    let text_right = w - 46.0;
    let mut ty = 15.0;
    surf.draw_text(
        ctx,
        &media.title,
        D2D_RECT_F {
            left: text_left,
            top: ty,
            right: text_right,
            bottom: ty + 22.0,
        },
        FontKind::Semi12,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    ty += 22.0;
    if !media.artist.is_empty() {
        surf.draw_text(
            ctx,
            &media.artist,
            D2D_RECT_F {
                left: text_left,
                top: ty,
                right: text_right,
                bottom: ty + 16.0,
            },
            FontKind::Small11,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
        ty += 16.0;
    }
    if !media.album.is_empty() {
        surf.draw_text(
            ctx,
            &media.album,
            D2D_RECT_F {
                left: text_left,
                top: ty,
                right: text_right,
                bottom: ty + 14.0,
            },
            FontKind::Small10,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
        ty += 15.0;
    }
    let badge = source_badge(&media);
    if !badge.is_empty() {
        let badge_top = ty.max(70.0);
        let badge_w = (ctx.measure_text(&badge, FontKind::Small10Semi) + 16.0)
            .clamp(36.0, (w - 14.0 - text_left).max(36.0));
        let badge_r = D2D_RECT_F {
            left: text_left,
            top: badge_top,
            right: text_left + badge_w,
            bottom: badge_top + 20.0,
        };
        if badge_r.bottom <= 98.0 {
            surf.fill_rounded_rect(badge_r, 7.0, theme::rgba(56, 189, 248, 0.18));
            surf.stroke_rounded_rect(badge_r, 7.0, theme::PILL_FOCUSED_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                &badge,
                D2D_RECT_F {
                    left: badge_r.left + 6.0,
                    top: badge_r.top,
                    right: badge_r.right - 6.0,
                    bottom: badge_r.bottom,
                },
                FontKind::Small10Semi,
                theme::ACCENT_CYAN,
                TextAlign::Center,
            );
        }
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 106.0,
            right: w - 12.0,
            bottom: 107.0,
        },
        theme::BORDER_SUBTLE,
    );

    // ---- Middle row: seek bar + elapsed / duration ----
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
    surf.fill_rounded_rect(track_r, 2.5, theme::SLIDER_TRACK);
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
                theme::ACCENT_SKY
            } else {
                theme::TEXT_DIM
            },
        );
    }
    if media.duration_ms > 0 {
        let cy = (track_r.top + track_r.bottom) * 0.5;
        if media.can_seek {
            surf.fill_circle(thumb_x, cy, 7.5, theme::rgba(125, 207, 255, 0.25));
            surf.fill_circle(thumb_x, cy, 5.0, theme::ACCENT_CYAN);
            surf.stroke_circle(thumb_x, cy, 5.0, theme::SLIDER_THUMB_BORDER, 1.6);
        }
    }
    if media.can_seek && media.duration_ms > 0 {
        popup.hits.push(HitRect {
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
        theme::TEXT_MUTED,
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
        theme::TEXT_MUTED,
        TextAlign::Right,
    );

    // ---- Controls row: shuffle, prev, play/pause, next, repeat ----
    let shuffle_active = media.shuffle == Some(true);
    let repeat_mode = media.repeat.unwrap_or(MediaRepeatMode::Off);
    let repeat_active = repeat_mode != MediaRepeatMode::Off;

    let icon_buttons: [(D2D_RECT_F, &str, bool, bool, HitAction, &str); 4] = [
        (
            D2D_RECT_F {
                left: 60.0,
                top: 158.0,
                right: 90.0,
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
                left: 108.0,
                top: 158.0,
                right: 140.0,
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
                left: 208.0,
                top: 158.0,
                right: 240.0,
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
                left: 258.0,
                top: 158.0,
                right: 288.0,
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
        if active {
            surf.fill_gradient_rounded_rect(
                r,
                8.0,
                theme::rgba(56, 189, 248, 0.30),
                theme::rgba(129, 140, 248, 0.30),
                false,
            );
            surf.stroke_rounded_rect(r, 8.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
        } else {
            surf.fill_rounded_rect(
                r,
                8.0,
                if enabled && is_hover(r) {
                    theme::CARD_HOVER
                } else {
                    theme::CARD_BG
                },
            );
            surf.stroke_rounded_rect(
                r,
                8.0,
                if enabled && is_hover(r) {
                    theme::rgba(125, 207, 255, 0.40)
                } else {
                    theme::BORDER_SUBTLE
                },
                1.0,
                None,
            );
        }
        let icon_color = if !enabled {
            theme::TEXT_DIM
        } else if active {
            theme::TEXT_BRIGHT
        } else {
            theme::TEXT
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
            surf.fill_circle(badge_cx, badge_cy, 7.0, theme::ACCENT_SKY);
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
                theme::DARK_TEXT,
                TextAlign::Center,
            );
        }
        if enabled {
            popup.hits.push(HitRect {
                rect: r,
                action,
                tooltip: Some(tip.into()),
            });
        }
    }

    let play_r = D2D_RECT_F {
        left: 152.0,
        top: 152.0,
        right: 196.0,
        bottom: 196.0,
    };
    let play_hover = is_hover(play_r);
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
            theme::ACCENT_CYAN
        } else {
            theme::ACCENT_SKY
        },
    );
    surf.stroke_circle(pcx, pcy, 18.0, theme::SLIDER_THUMB_BORDER, 1.5);
    surf.draw_text(
        ctx,
        if media.is_playing {
            icons::PAUSE
        } else {
            icons::PLAY
        },
        play_r,
        FontKind::Icon15,
        theme::DARK_TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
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

    // ---- Optional bottom row: session picker ----
    if media.sessions.len() > 1 {
        surf.fill_rect(
            D2D_RECT_F {
                left: 12.0,
                top: 206.0,
                right: w - 12.0,
                bottom: 207.0,
            },
            theme::BORDER_SUBTLE,
        );
        let max_x = w - 14.0;
        let mut sx = 14.0;
        for sess in &media.sessions {
            let label = if sess.label.is_empty() {
                sess.id.as_str()
            } else {
                sess.label.as_str()
            };
            if label.is_empty() {
                continue;
            }
            let chip_w = (ctx.measure_text(label, FontKind::Small10) + 18.0).clamp(46.0, 130.0);
            if sx + chip_w > max_x + 0.5 {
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
            if active {
                surf.fill_gradient_rounded_rect(
                    chip_r,
                    7.0,
                    theme::rgba(56, 189, 248, 0.30),
                    theme::rgba(129, 140, 248, 0.30),
                    false,
                );
                surf.stroke_rounded_rect(chip_r, 7.0, theme::rgba(125, 207, 255, 0.60), 1.0, None);
            } else {
                surf.fill_rounded_rect(
                    chip_r,
                    7.0,
                    if is_hover(chip_r) {
                        theme::CARD_HOVER
                    } else {
                        theme::CARD_BG
                    },
                );
                surf.stroke_rounded_rect(
                    chip_r,
                    7.0,
                    if is_hover(chip_r) {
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
                label,
                D2D_RECT_F {
                    left: chip_r.left + 6.0,
                    top: chip_r.top,
                    right: chip_r.right - 6.0,
                    bottom: chip_r.bottom,
                },
                FontKind::Small10,
                if active {
                    theme::TEXT_BRIGHT
                } else {
                    theme::TEXT
                },
                TextAlign::Center,
            );
            popup.hits.push(HitRect {
                rect: chip_r,
                action: HitAction::MediaSelectSession(sess.id.clone()),
                tooltip: None,
            });
            sx += chip_w + 6.0;
        }
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::core::config::Config;
    use crate::core::i18n::Lang;
    use crate::core::state::MediaSessionSummary;
    use crate::surface::LayeredSurface;

    fn test_state(lang: Lang) -> Arc<AppState> {
        let state = Arc::new(AppState::new(Config::default()));
        state.set_lang(lang);
        state
    }

    #[test]
    fn render_offscreen_en_vi_with_art_and_sessions() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        for lang in [Lang::En, Lang::Vi] {
            let state = test_state(lang);
            if let Ok(mut media) = state.media.write() {
                *media = MediaState {
                    title: "Midnight City".into(),
                    artist: "M83".into(),
                    album: "Hurry Up, We're Dreaming".into(),
                    source_app: "Spotify.exe".into(),
                    is_playing: true,
                    can_prev: true,
                    can_next: true,
                    can_seek: true,
                    shuffle: Some(true),
                    repeat: Some(MediaRepeatMode::Track),
                    position_ms: 65_000,
                    duration_ms: 244_000,
                    art_hash: 0xDEAD_BEEF,
                    art_w: 4,
                    art_h: 4,
                    art_bgra: vec![128u8; 4 * 4 * 4],
                    active_session_id: "Spotify.exe".into(),
                    sessions: vec![
                        MediaSessionSummary {
                            id: "Spotify.exe".into(),
                            label: "Spotify".into(),
                            title: "Midnight City".into(),
                            is_playing: true,
                        },
                        MediaSessionSummary {
                            id: "Chrome.exe".into(),
                            label: "Chrome".into(),
                            title: String::new(),
                            is_playing: false,
                        },
                    ],
                };
            }
            let mut popup = PopupState {
                surface: LayeredSurface::new(&ctx, 348, 256, 96.0).ok(),
                ..Default::default()
            };
            render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

            assert!(popup.media_art_bmp.is_some(), "album art should upload");
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::Slider(SliderKind::MediaSeek, _))));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaToggleShuffle)));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaCycleRepeat)));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaToggle)));
            assert!(popup.hits.iter().any(
                |h| matches!(h.action, HitAction::MediaSelectSession(ref id) if id == "Chrome.exe")
            ));

            // Rendering again with the same hash keeps the cached bitmap.
            render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(
                popup.media_art_bmp.as_ref().map(|(hash, _)| *hash),
                Some(0xDEAD_BEEF)
            );
        }
    }

    #[test]
    fn render_offscreen_without_art_sessions_or_media() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        for lang in [Lang::En, Lang::Vi] {
            let state = test_state(lang);
            if let Ok(mut media) = state.media.write() {
                *media = MediaState {
                    title: "Solo Track".into(),
                    artist: "Artist".into(),
                    is_playing: false,
                    can_seek: false,
                    duration_ms: 0,
                    sessions: vec![MediaSessionSummary {
                        id: "Spotify.exe".into(),
                        label: "Spotify".into(),
                        title: "Solo Track".into(),
                        is_playing: false,
                    }],
                    ..Default::default()
                };
            }
            let mut popup = PopupState {
                surface: LayeredSurface::new(&ctx, 348, 224, 96.0).ok(),
                ..Default::default()
            };
            render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup.media_art_bmp.is_none());
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::Slider(SliderKind::MediaSeek, _))));
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaSelectSession(_))));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaToggle)));

            if let Ok(mut media) = state.media.write() {
                media.title.clear();
            }
            popup.hits.clear();
            render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MediaToggle)));
        }
    }
}
