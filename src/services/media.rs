use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as MediaSession,
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionMediaProperties,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode;
use windows::Storage::Streams::DataReader;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_MEDIA_NEXT_TRACK, VK_MEDIA_PLAY_PAUSE, VK_MEDIA_PREV_TRACK,
};

use crate::core::state::{AppState, MediaRepeatMode, MediaSessionSummary, MediaState, DIRTY_MEDIA};

const POLL_TICK_MS: u64 = 200;
const PLAYING_POLL_TICKS: u32 = 2;
const IDLE_POLL_TICKS: u32 = 5;
const MAX_ART_BYTES: u64 = 8 * 1024 * 1024;
const ART_MAX_DIM: u32 = 96;

pub enum MediaCmd {
    Prev,
    TogglePlayPause,
    Next,
    SeekMs(u64),
    ToggleShuffle,
    CycleRepeat,
    SelectSession(String),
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
}

pub fn spawn(state: Arc<AppState>) -> MediaSender {
    let (tx, rx) = mpsc::channel::<MediaCmd>();
    thread::Builder::new()
        .name("media".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut manager_opt: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
            let mut preferred_session_id: Option<String> = None;
            let mut art_cache = ArtCache::default();
            let mut last_is_playing = false;
            let mut tick = 0u32;
            let mut since_poll = IDLE_POLL_TICKS;

            loop {
                if manager_opt.is_none() && tick.is_multiple_of(20) {
                    manager_opt = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }

                let mut force_poll = false;
                while let Ok(cmd) = rx.try_recv() {
                    force_poll = true;
                    match cmd {
                        MediaCmd::SelectSession(id) => preferred_session_id = Some(id),
                        other => dispatch_cmd(&manager_opt, preferred_session_id.as_deref(), other),
                    }
                }

                let interval = if last_is_playing {
                    PLAYING_POLL_TICKS
                } else {
                    IDLE_POLL_TICKS
                };
                if force_poll || since_poll >= interval {
                    let next = read_media_state(
                        &manager_opt,
                        preferred_session_id.as_deref(),
                        &mut art_cache,
                    );
                    last_is_playing = next.is_playing;
                    since_poll = 0;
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
                }

                tick = tick.wrapping_add(1);
                since_poll = since_poll.saturating_add(1);
                thread::sleep(Duration::from_millis(POLL_TICK_MS));
            }
            #[allow(unreachable_code)]
            CoUninitialize();
        })
        .expect("spawn media thread");
    MediaSender { tx }
}

fn list_sessions(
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

fn session_id(sess: &MediaSession) -> String {
    // windows 0.58 does not expose IGlobalSystemMediaTransportControlsSession::Id;
    // the app user model id is the stable per-session identifier available here.
    sess.SourceAppUserModelId()
        .map(|v| v.to_string())
        .unwrap_or_default()
}

fn session_is_playing(sess: &MediaSession) -> bool {
    sess.GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing)
}

/// Prefer the explicitly selected session, then any playing session, then the
/// current OS session, and finally the first available session.
fn choose_active_session(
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

fn map_repeat_mode(mode: MediaPlaybackAutoRepeatMode) -> MediaRepeatMode {
    if mode == MediaPlaybackAutoRepeatMode::Track {
        MediaRepeatMode::Track
    } else if mode == MediaPlaybackAutoRepeatMode::List {
        MediaRepeatMode::List
    } else {
        MediaRepeatMode::Off
    }
}

fn windows_repeat_mode(mode: MediaRepeatMode) -> MediaPlaybackAutoRepeatMode {
    match mode {
        MediaRepeatMode::Off => MediaPlaybackAutoRepeatMode::None,
        MediaRepeatMode::Track => MediaPlaybackAutoRepeatMode::Track,
        MediaRepeatMode::List => MediaPlaybackAutoRepeatMode::List,
    }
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
            MediaCmd::SelectSession(_) => false,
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

#[derive(PartialEq, Eq)]
struct ArtKey {
    source_app: String,
    title: String,
    artist: String,
    album: String,
}

struct ArtData {
    hash: u64,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

#[derive(Default)]
struct ArtCache {
    key: Option<ArtKey>,
    hash: u64,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

impl ArtCache {
    fn resolve(
        &mut self,
        key: ArtKey,
        props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> (u64, u32, u32, Vec<u8>) {
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            match load_album_art(props) {
                Some(art) => {
                    self.hash = art.hash;
                    self.width = art.width;
                    self.height = art.height;
                    self.bgra = art.bgra;
                }
                None => {
                    self.hash = 0;
                    self.width = 0;
                    self.height = 0;
                    self.bgra = Vec::new();
                }
            }
        }
        (self.hash, self.width, self.height, self.bgra.clone())
    }
}

fn load_album_art(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<ArtData> {
    let thumbnail = props.Thumbnail().ok()?;
    let stream = thumbnail.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_ART_BYTES {
        return None;
    }
    let len = u32::try_from(size).ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(len).ok()?.get().ok()?;
    if loaded != len {
        return None;
    }
    let mut bytes = vec![0u8; len as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let _ = reader.Close();

    let decoded = image::load_from_memory(&bytes).ok()?;
    let rgba = decoded.to_rgba8();
    let (src_w, src_h) = rgba.dimensions();
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, ART_MAX_DIM);
    let resized = if (dst_w, dst_h) == (src_w, src_h) {
        rgba
    } else {
        image::imageops::resize(&rgba, dst_w, dst_h, image::imageops::FilterType::Triangle)
    };
    let bgra = crate::surface::rgba_to_premul_bgra(resized.as_raw());
    if bgra.is_empty() {
        return None;
    }
    Some(ArtData {
        hash: fnv1a64(&bgra),
        width: dst_w,
        height: dst_h,
        bgra,
    })
}

fn fit_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_dim || longest == 0 {
        return (width, height);
    }
    let scaled_w = ((u64::from(width) * u64::from(max_dim)) / u64::from(longest)) as u32;
    let scaled_h = ((u64::from(height) * u64::from(max_dim)) / u64::from(longest)) as u32;
    (scaled_w.max(1), scaled_h.max(1))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn read_media_state(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    preferred_session_id: Option<&str>,
    art_cache: &mut ArtCache,
) -> MediaState {
    let raw_sessions = list_sessions(manager_opt);
    let mut sessions = Vec::with_capacity(raw_sessions.len());
    for sess in &raw_sessions {
        let source_app = sess
            .SourceAppUserModelId()
            .map(|v| v.to_string())
            .unwrap_or_default();
        let title = sess
            .TryGetMediaPropertiesAsync()
            .and_then(|op| op.get())
            .ok()
            .and_then(|props| props.Title().ok())
            .map(|v| v.to_string())
            .unwrap_or_default();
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
        None => (0, 0, 0, Vec::new()),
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

    #[test]
    fn fit_dimensions_keeps_aspect_within_bound() {
        assert_eq!(fit_dimensions(192, 108, 96), (96, 54));
        assert_eq!(fit_dimensions(64, 32, 96), (64, 32));
        assert_eq!(fit_dimensions(1, 1000, 96), (1, 96));
    }

    #[test]
    fn fnv_hash_differs_for_different_art() {
        assert_ne!(fnv1a64(&[1, 2, 3]), fnv1a64(&[1, 2, 4]));
    }
}
