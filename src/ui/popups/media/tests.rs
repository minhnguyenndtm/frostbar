use std::sync::Arc;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_SPACE};

use super::{
    hit_media_seek_slider, render, resolve_media_key, step_media_position_ms, MediaKeyAction,
    MEDIA_SEEK_STEP_MS,
};
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::state::{AppState, MediaRepeatMode, MediaSessionSummary, MediaState};
use crate::core::theme;
use crate::surface::{D2DContext, LayeredSurface};
use crate::ui::{HitAction, PopupState, SliderKind};

fn test_state(lang: Lang) -> Arc<AppState> {
    let state = Arc::new(AppState::new(Config::default()));
    state.set_lang(lang);
    state
}

#[test]
fn resolve_media_key_maps_controls_and_guards_modifiers() {
    assert_eq!(
        resolve_media_key(VK_SPACE.0, false, false, false),
        Some(MediaKeyAction::Toggle)
    );
    assert_eq!(
        resolve_media_key(b'K' as u16, false, false, false),
        Some(MediaKeyAction::Toggle)
    );
    assert_eq!(
        resolve_media_key(VK_LEFT.0, false, false, false),
        Some(MediaKeyAction::Prev)
    );
    assert_eq!(
        resolve_media_key(b'J' as u16, false, false, false),
        Some(MediaKeyAction::Prev)
    );
    assert_eq!(
        resolve_media_key(VK_RIGHT.0, false, false, false),
        Some(MediaKeyAction::Next)
    );
    assert_eq!(
        resolve_media_key(b'L' as u16, false, false, false),
        Some(MediaKeyAction::Next)
    );
    assert_eq!(
        resolve_media_key(VK_LEFT.0, false, false, true),
        Some(MediaKeyAction::SeekDelta(-MEDIA_SEEK_STEP_MS))
    );
    assert_eq!(
        resolve_media_key(VK_RIGHT.0, false, false, true),
        Some(MediaKeyAction::SeekDelta(MEDIA_SEEK_STEP_MS))
    );
    assert_eq!(
        resolve_media_key(b'S' as u16, false, false, false),
        Some(MediaKeyAction::ToggleShuffle)
    );
    assert_eq!(
        resolve_media_key(b'R' as u16, false, false, false),
        Some(MediaKeyAction::CycleRepeat)
    );

    // Modifier guards and unrelated keys must be ignored.
    assert_eq!(resolve_media_key(VK_SPACE.0, true, false, false), None);
    assert_eq!(resolve_media_key(VK_SPACE.0, false, true, false), None);
    assert_eq!(resolve_media_key(VK_LEFT.0, true, false, true), None);
    assert_eq!(resolve_media_key(VK_RIGHT.0, false, true, true), None);
    assert_eq!(resolve_media_key(b'S' as u16, false, false, true), None);
    assert_eq!(resolve_media_key(b'R' as u16, true, false, false), None);
    assert_eq!(resolve_media_key(VK_ESCAPE.0, false, false, false), None);
    assert_eq!(resolve_media_key(b'X' as u16, false, false, false), None);
}

#[test]
fn step_media_position_ms_handles_bounds_and_unknown_duration() {
    assert_eq!(step_media_position_ms(10_000, 0, 5_000), None);
    assert_eq!(step_media_position_ms(0, 0, -5_000), None);
    assert_eq!(step_media_position_ms(10_000, 60_000, 5_000), Some(15_000));
    assert_eq!(step_media_position_ms(10_000, 60_000, -5_000), Some(5_000));
    assert_eq!(step_media_position_ms(2_000, 60_000, -5_000), Some(0));
    assert_eq!(step_media_position_ms(58_000, 60_000, 5_000), Some(60_000));
    assert_eq!(
        step_media_position_ms(u64::MAX, u64::MAX, i64::MAX),
        Some(u64::MAX)
    );
    assert_eq!(step_media_position_ms(0, 1_000, i64::MIN), Some(0));
}

#[test]
fn render_offscreen_en_vi_with_art_and_sessions() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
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
                    art_bgra: vec![128u8; 4 * 4 * 4].into(),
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
                surface: LayeredSurface::new(&ctx, 348, 270, 96.0).ok(),
                ..Default::default()
            };
            render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

            assert!(popup.media_art_bmp.is_some(), "album art should upload");
            let seek_rect = popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::Slider(SliderKind::MediaSeek, _)))
                .expect("seek slider hit rect")
                .rect;
            assert!(hit_media_seek_slider(
                &popup.hits,
                (seek_rect.left + seek_rect.right) * 0.5,
                (seek_rect.top + seek_rect.bottom) * 0.5,
            ));
            // Outside the seek slider (e.g. over play button) must not match seek slider.
            assert!(!hit_media_seek_slider(&popup.hits, 174.0, 174.0));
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
    theme::apply_preset("frost");
}

#[test]
fn render_offscreen_without_art_sessions_or_media() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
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
            assert!(!hit_media_seek_slider(&popup.hits, 174.0, 124.0));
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
            assert!(!hit_media_seek_slider(&popup.hits, 174.0, 124.0));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn render_offscreen_preferred_app_shows_auto_chip_with_single_session() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    theme::apply_preset("frost");
    let state = test_state(Lang::Vi);
    let mut cfg = state.config_snapshot();
    cfg.media_preferred_app = "Spotify.exe".into();
    state.update_config(cfg);
    if let Ok(mut media) = state.media.write() {
        *media = MediaState {
            title: "Pinned Track".into(),
            artist: "Artist".into(),
            source_app: "Spotify.exe".into(),
            active_session_id: "Spotify.exe".into(),
            sessions: vec![MediaSessionSummary {
                id: "Spotify.exe".into(),
                label: "Spotify".into(),
                title: "Pinned Track".into(),
                is_playing: true,
            }],
            ..Default::default()
        };
    }
    let mut popup = PopupState {
        surface: LayeredSurface::new(&ctx, 348, 270, 96.0).ok(),
        ..Default::default()
    };
    render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(&h.action, HitAction::MediaSelectSession(id) if id.is_empty())));
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(&h.action, HitAction::MediaSelectSession(id) if id == "Spotify.exe")));
}
