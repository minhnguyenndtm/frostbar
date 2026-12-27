mod art;
mod smtc;

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as MediaSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

use self::art::ArtCache;
use self::smtc::{map_repeat_mode, read_media_state, windows_repeat_mode};
use crate::core::state::{AppState, MediaRepeatMode, DIRTY_MEDIA};

const PLAYING_POLL_MS: u64 = 400;
const IDLE_POLL_MS: u64 = 1500;
const NO_MANAGER_RETRY_MS: u64 = 4000;

pub enum MediaCmd {
    Prev,
    TogglePlayPause,
    Next,
    SeekMs(u64),
    ToggleShuffle,
    CycleRepeat,
    SelectSession(String),
    Refresh,
}

#[derive(Clone)]
pub struct MediaSender {
    tx: mpsc::Sender<MediaCmd>,
}

impl MediaSender {
    pub fn prev(&self) {
        let _ = self.tx.send(MediaCmd::Prev);
    }
    pub fn toggle(&self) {
        let _ = self.tx.send(MediaCmd::TogglePlayPause);
    }
    pub fn next(&self) {
        let _ = self.tx.send(MediaCmd::Next);
    }
    pub fn seek_ms(&self, ms: u64) {
        let _ = self.tx.send(MediaCmd::SeekMs(ms));
    }
    pub fn toggle_shuffle(&self) {
        let _ = self.tx.send(MediaCmd::ToggleShuffle);
    }
    pub fn cycle_repeat(&self) {
        let _ = self.tx.send(MediaCmd::CycleRepeat);
    }
    pub fn select_session(&self, id: String) {
        let _ = self.tx.send(MediaCmd::SelectSession(id));
    }
    pub fn refresh(&self) {
        let _ = self.tx.send(MediaCmd::Refresh);
    }
}

pub fn spawn(state: Arc<AppState>) -> MediaSender {
    let (tx, rx) = mpsc::channel::<MediaCmd>();
    thread::Builder::new()
        .name("media".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut manager_opt: Option<GlobalSystemMediaTransportControlsSessionManager> =
                GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .ok()
                    .and_then(|op| op.get().ok());
            let mut preferred_session_id: Option<String> = None;
            let mut art_cache = ArtCache::default();

            loop {
                if manager_opt.is_none() {
                    manager_opt = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }

                let include_all_titles = state.is_media_popup_open();
                let next = read_media_state(
                    &manager_opt,
                    preferred_session_id.as_deref(),
                    &mut art_cache,
                    include_all_titles,
                );
                let last_is_playing = next.is_playing;
                let changed = if let Ok(mut guard) = state.media.write() {
                    let same = guard.title == next.title
                        && guard.artist == next.artist
                        && guard.album == next.album
                        && guard.source_app == next.source_app
                        && guard.is_playing == next.is_playing
                        && guard.can_prev == next.can_prev
                        && guard.can_next == next.can_next
                        && guard.can_seek == next.can_seek
                        && guard.shuffle == next.shuffle
                        && guard.repeat == next.repeat
                        && guard.duration_ms == next.duration_ms
                        && guard.position_ms / 1000 == next.position_ms / 1000
                        && guard.art_hash == next.art_hash
                        && guard.art_w == next.art_w
                        && guard.art_h == next.art_h
                        && guard.active_session_id == next.active_session_id
                        && guard.sessions == next.sessions;
                    if !same {
                        *guard = next;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                if changed {
                    state.notify(DIRTY_MEDIA);
                }

                let wait = if manager_opt.is_none() {
                    Duration::from_millis(NO_MANAGER_RETRY_MS)
                } else if last_is_playing {
                    Duration::from_millis(PLAYING_POLL_MS)
                } else {
                    Duration::from_millis(IDLE_POLL_MS)
                };

                let first = match rx.recv_timeout(wait) {
                    Ok(cmd) => Some(cmd),
                    Err(mpsc::RecvTimeoutError::Timeout) => None,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                };
                let mut handle_cmd = |cmd: MediaCmd| match cmd {
                    MediaCmd::SelectSession(id) => preferred_session_id = Some(id),
                    MediaCmd::Refresh => {}
                    other => dispatch_cmd(&manager_opt, preferred_session_id.as_deref(), other),
                };
                if let Some(cmd) = first {
                    handle_cmd(cmd);
                    while let Ok(cmd) = rx.try_recv() {
                        handle_cmd(cmd);
                    }
                }
            }
            CoUninitialize();
        })
        .expect("spawn media thread");
    MediaSender { tx }
}

pub(super) fn list_sessions(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
) -> Vec<MediaSession> {
    let Some(mgr) = manager_opt.as_ref() else {
        return Vec::new();
    };
    let Ok(sessions) = mgr.GetSessions() else {
        return Vec::new();
    };
    let count = sessions.Size().unwrap_or(0);
    (0..count).filter_map(|i| sessions.GetAt(i).ok()).collect()
}

pub(super) fn session_id(sess: &MediaSession) -> String {
    // windows 0.58 does not expose IGlobalSystemMediaTransportControlsSession::Id;
    // the app user model id is the stable per-session identifier available here.
    sess.SourceAppUserModelId()
        .map(|v| v.to_string())
        .unwrap_or_default()
}

pub(super) fn session_is_playing(sess: &MediaSession) -> bool {
    sess.GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// Prefer the explicitly selected session, then any playing session, then the
/// current OS session, and finally the first available session.
pub(super) fn choose_active_session(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    preferred_session_id: Option<&str>,
    sessions: &[MediaSession],
) -> Option<MediaSession> {
    if let Some(pref) = preferred_session_id {
        if let Some(sess) = sessions.iter().find(|s| session_id(s) == pref) {
            return Some(sess.clone());
        }
    }
    if let Some(sess) = sessions.iter().find(|s| session_is_playing(s)) {
        return Some(sess.clone());
    }
    if let Some(mgr) = manager_opt.as_ref() {
        if let Ok(current) = mgr.GetCurrentSession() {
            return Some(current);
        }
    }
    sessions.first().cloned()
}

fn active_session(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    preferred_session_id: Option<&str>,
) -> Option<MediaSession> {
    let sessions = list_sessions(manager_opt);
    choose_active_session(manager_opt, preferred_session_id, &sessions)
}

fn dispatch_cmd(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    preferred_session_id: Option<&str>,
    cmd: MediaCmd,
) {
    let handled = if let Some(sess) = active_session(manager_opt, preferred_session_id) {
        match cmd {
            MediaCmd::Prev => sess
                .TrySkipPreviousAsync()
                .and_then(|op| op.get())
                .unwrap_or(false),
            MediaCmd::Next => sess
                .TrySkipNextAsync()
                .and_then(|op| op.get())
                .unwrap_or(false),
            MediaCmd::TogglePlayPause => {
                let is_playing = session_is_playing(&sess);
                let direct = if is_playing {
                    sess.TryPauseAsync()
                        .and_then(|op| op.get())
                        .unwrap_or(false)
                } else {
                    sess.TryPlayAsync().and_then(|op| op.get()).unwrap_or(false)
                };
                if direct {
                    true
                } else {
                    sess.TryTogglePlayPauseAsync()
                        .and_then(|op| op.get())
                        .unwrap_or(false)
                }
            }
            MediaCmd::SeekMs(ms) => sess
                .TryChangePlaybackPositionAsync((ms as i64).saturating_mul(10_000))
                .and_then(|op| op.get())
                .unwrap_or(false),
            MediaCmd::ToggleShuffle => {
                let current = sess
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|info| info.IsShuffleActive().ok())
                    .and_then(|value| value.Value().ok())
                    .unwrap_or(false);
                sess.TryChangeShuffleActiveAsync(!current)
                    .and_then(|op| op.get())
                    .unwrap_or(false)
            }
            MediaCmd::CycleRepeat => {
                let current = sess
                    .GetPlaybackInfo()
                    .ok()
                    .and_then(|info| info.AutoRepeatMode().ok())
                    .and_then(|value| value.Value().ok())
                    .map(map_repeat_mode)
                    .unwrap_or(MediaRepeatMode::Off);
                let next = match current {
                    MediaRepeatMode::Off => MediaRepeatMode::List,
                    MediaRepeatMode::List => MediaRepeatMode::Track,
                    MediaRepeatMode::Track => MediaRepeatMode::Off,
                };
                sess.TryChangeAutoRepeatModeAsync(windows_repeat_mode(next))
                    .and_then(|op| op.get())
                    .unwrap_or(false)
            }
            MediaCmd::SelectSession(_) | MediaCmd::Refresh => false,
        }
    } else {
        false
    };

    if !handled {
        // Fallback for browsers/players whose SMTC handler rejects async calls.
        if let Some(vk) = media_fallback_key(&cmd) {
            send_media_key(vk);
        }
    }
}

fn media_fallback_key(cmd: &MediaCmd) -> Option<VIRTUAL_KEY> {
    match cmd {
        MediaCmd::Prev => Some(VK_MEDIA_PREV_TRACK),
        MediaCmd::TogglePlayPause => Some(VK_MEDIA_PLAY_PAUSE),
        MediaCmd::Next => Some(VK_MEDIA_NEXT_TRACK),
        _ => None,
    }
}

fn send_media_key(vk: VIRTUAL_KEY) {
    let make = |flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: KEYBD_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(0), make(KEYEVENTF_KEYUP.0)];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn friendly_app_label(raw: &str) -> String {
    let mut label = raw.rsplit('!').find(|part| !part.is_empty()).unwrap_or(raw);
    label = label
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or(label);
    if label.len() >= 4
        && label.is_char_boundary(label.len() - 4)
        && label[label.len() - 4..].eq_ignore_ascii_case(".exe")
    {
        label = &label[..label.len() - 4];
    }
    let trimmed = label.trim();
    if trimmed.is_empty() {
        raw.trim().to_string()
    } else {
        trimmed.to_string()
    }
}

pub fn ticks_to_ms(ticks: i64) -> u64 {
    if ticks <= 0 {
        0
    } else {
        (ticks as u64) / 10_000
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn friendly_label_strips_exe_and_package_prefix() {
        assert_eq!(friendly_app_label("Spotify.exe"), "Spotify");
        assert_eq!(friendly_app_label("chrome.EXE"), "chrome");
        assert_eq!(
            friendly_app_label("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Microsoft.ZuneMusic"
        );
        assert_eq!(friendly_app_label(""), "");
    }

    #[test]
    fn ticks_to_ms_clamps_negative_and_converts() {
        assert_eq!(ticks_to_ms(-10_000), 0);
        assert_eq!(ticks_to_ms(0), 0);
        assert_eq!(ticks_to_ms(10_000), 1);
        assert_eq!(ticks_to_ms(12_345_678), 1234);
    }
}
