use std::sync::Arc;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;

use super::art::{ArtCache, ArtKey};
use super::{
    choose_active_session, friendly_app_label, list_sessions, session_id, session_is_playing,
    ticks_to_ms,
};
use crate::core::state::{MediaRepeatMode, MediaSessionSummary, MediaState};

pub(super) fn map_repeat_mode(mode: MediaPlaybackAutoRepeatMode) -> MediaRepeatMode {
    if mode == MediaPlaybackAutoRepeatMode::Track {
        MediaRepeatMode::Track
    } else if mode == MediaPlaybackAutoRepeatMode::List {
        MediaRepeatMode::List
    } else {
        MediaRepeatMode::Off
    }
}

pub(super) fn windows_repeat_mode(mode: MediaRepeatMode) -> MediaPlaybackAutoRepeatMode {
    match mode {
        MediaRepeatMode::Off => MediaPlaybackAutoRepeatMode::None,
        MediaRepeatMode::Track => MediaPlaybackAutoRepeatMode::Track,
        MediaRepeatMode::List => MediaPlaybackAutoRepeatMode::List,
    }
}

pub(super) fn read_media_state(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    preferred_session_id: Option<&str>,
    art_cache: &mut ArtCache,
    include_all_titles: bool,
) -> MediaState {
    let raw_sessions = list_sessions(manager_opt);
    let mut sessions = Vec::with_capacity(raw_sessions.len());
    for sess in &raw_sessions {
        let source_app = sess
            .SourceAppUserModelId()
            .map(|v| v.to_string())
            .unwrap_or_default();
        let title = if include_all_titles {
            sess.TryGetMediaPropertiesAsync()
                .and_then(|op| op.get())
                .ok()
                .and_then(|props| props.Title().ok())
                .map(|v| v.to_string())
                .unwrap_or_default()
        } else {
            String::new()
        };
        sessions.push(MediaSessionSummary {
            id: source_app.clone(),
            label: friendly_app_label(&source_app),
            title,
            is_playing: session_is_playing(sess),
        });
    }

    let Some(sess) = choose_active_session(manager_opt, preferred_session_id, &raw_sessions) else {
        return MediaState {
            sessions,
            ..Default::default()
        };
    };

    let active_session_id = session_id(&sess);
    let source_app = active_session_id.clone();
    let props = sess
        .TryGetMediaPropertiesAsync()
        .and_then(|op| op.get())
        .ok();
    let (title, artist, album) = match &props {
        Some(p) => (
            p.Title().map(|v| v.to_string()).unwrap_or_default(),
            p.Artist().map(|v| v.to_string()).unwrap_or_default(),
            p.AlbumTitle().map(|v| v.to_string()).unwrap_or_default(),
        ),
        None => (String::new(), String::new(), String::new()),
    };

    let (is_playing, can_prev, can_next, can_seek, shuffle, repeat) = match sess.GetPlaybackInfo() {
        Ok(info) => {
            let playing = info.PlaybackStatus().is_ok_and(|s| {
                s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
            });
            let (prev, next, seek) = match info.Controls() {
                Ok(controls) => (
                    controls.IsPreviousEnabled().unwrap_or(false),
                    controls.IsNextEnabled().unwrap_or(false),
                    controls.IsPlaybackPositionEnabled().unwrap_or(false),
                ),
                Err(_) => (false, false, false),
            };
            let shuffle = info
                .IsShuffleActive()
                .ok()
                .and_then(|value| value.Value().ok());
            let repeat = info
                .AutoRepeatMode()
                .ok()
                .and_then(|value| value.Value().ok())
                .map(map_repeat_mode);
            (playing, prev, next, seek, shuffle, repeat)
        }
        Err(_) => (false, false, false, false, None, None),
    };

    let (position_ms, duration_ms) = match sess.GetTimelineProperties() {
        Ok(timeline) => (
            timeline
                .Position()
                .ok()
                .map(|ts| ticks_to_ms(ts.Duration))
                .unwrap_or(0),
            timeline
                .EndTime()
                .ok()
                .map(|ts| ticks_to_ms(ts.Duration))
                .unwrap_or(0),
        ),
        Err(_) => (0, 0),
    };

    let (art_hash, art_w, art_h, art_bgra) = match &props {
        Some(p) => art_cache.resolve(
            ArtKey {
                source_app: source_app.clone(),
                title: title.clone(),
                artist: artist.clone(),
                album: album.clone(),
            },
            p,
        ),
        None => (0, 0, 0, Arc::default()),
    };

    MediaState {
        title,
        artist,
        is_playing,
        can_prev,
        can_next,
        album,
        source_app,
        position_ms,
        duration_ms,
        can_seek,
        shuffle,
        repeat,
        art_hash,
        art_w,
        art_h,
        art_bgra,
        active_session_id,
        sessions,
    }
}
