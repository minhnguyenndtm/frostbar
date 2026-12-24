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

use crate::state::{AppState, MediaState, DIRTY_MEDIA};

pub enum MediaCmd {
    Prev,
    TogglePlayPause,
    Next,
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
}

pub fn spawn(state: Arc<AppState>) -> MediaSender {
    let (tx, rx) = mpsc::channel::<MediaCmd>();
    thread::Builder::new()
        .name("media".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let mut manager_opt: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
            let mut tick = 0u32;

            loop {
                if manager_opt.is_none() && tick.is_multiple_of(20) {
                    manager_opt = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }

                let mut force_poll = false;
                while let Ok(cmd) = rx.try_recv() {
                    force_poll = true;
                    dispatch_cmd(&manager_opt, cmd);
                }

                if force_poll || tick.is_multiple_of(5) {
                    let next = read_media_state(&manager_opt);
                    let changed = if let Ok(mut guard) = state.media.write() {
                        let same = guard.title == next.title
                            && guard.artist == next.artist
                            && guard.is_playing == next.is_playing
                            && guard.can_prev == next.can_prev
                            && guard.can_next == next.can_next;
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
                thread::sleep(Duration::from_millis(200));
            }
            #[allow(unreachable_code)]
            CoUninitialize();
        })
        .expect("spawn media thread");
    MediaSender { tx }
}

/// Prefer any actively playing SMTC session before falling back to GetCurrentSession().
fn active_session(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
) -> Option<MediaSession> {
    let mgr = manager_opt.as_ref()?;
    if let Ok(sessions) = mgr.GetSessions() {
        let count = sessions.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(sess) = sessions.GetAt(i) {
                let playing = sess
                    .GetPlaybackInfo()
                    .and_then(|info| info.PlaybackStatus())
                    .is_ok_and(|s| {
                        s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                    });
                if playing {
                    return Some(sess);
                }
            }
        }
    }
    mgr.GetCurrentSession().ok()
}

fn dispatch_cmd(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
    cmd: MediaCmd,
) {
    let handled = if let Some(sess) = active_session(manager_opt) {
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
                let is_playing = sess
                    .GetPlaybackInfo()
                    .and_then(|info| info.PlaybackStatus())
                    .is_ok_and(|s| {
                        s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
                    });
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
        }
    } else {
        false
    };

    if !handled {
        // Fallback for browsers/players whose SMTC handler rejects async calls.
        let vk = match cmd {
            MediaCmd::Prev => VK_MEDIA_PREV_TRACK,
            MediaCmd::TogglePlayPause => VK_MEDIA_PLAY_PAUSE,
            MediaCmd::Next => VK_MEDIA_NEXT_TRACK,
        };
        send_media_key(vk);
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

fn read_media_state(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
) -> MediaState {
    let Some(sess) = active_session(manager_opt) else {
        return MediaState::default();
    };
    let (title, artist) = match sess.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
        Ok(props) => (
            props.Title().map(|s| s.to_string()).unwrap_or_default(),
            props.Artist().map(|s| s.to_string()).unwrap_or_default(),
        ),
        Err(_) => (String::new(), String::new()),
    };
    let (is_playing, can_prev, can_next) = match sess.GetPlaybackInfo() {
        Ok(info) => {
            let playing = info.PlaybackStatus().is_ok_and(|s| {
                s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing
            });
            let (prev, next) = match info.Controls() {
                Ok(c) => (
                    c.IsPreviousEnabled().unwrap_or(false),
                    c.IsNextEnabled().unwrap_or(false),
                ),
                Err(_) => (false, false),
            };
            (playing, prev, next)
        }
        Err(_) => (false, false, false),
    };
    MediaState {
        title,
        artist,
        is_playing,
        can_prev,
        can_next,
        ..Default::default()
    }
}
