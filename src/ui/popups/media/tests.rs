use std::sync::Arc;

use windows::Win32::Foundation::HWND;

use super::render;
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::state::{AppState, MediaRepeatMode, MediaSessionSummary, MediaState};
use crate::surface::{D2DContext, LayeredSurface};
use crate::ui::{HitAction, PopupState, SliderKind};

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
