use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};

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
                if manager_opt.is_none() && tick % 20 == 0 {
                    manager_opt = GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                        .ok()
                        .and_then(|op| op.get().ok());
                }

                let mut force_poll = false;
                while let Ok(cmd) = rx.try_recv() {
                    force_poll = true;
                    if let Some(mgr) = &manager_opt {
                        if let Ok(sess) = mgr.GetCurrentSession() {
                            match cmd {
                                MediaCmd::Prev => {
                                    if let Ok(op) = sess.TrySkipPreviousAsync() {
                                        let _ = op.get();
                                    }
                                }
                                MediaCmd::TogglePlayPause => {
                                    if let Ok(op) = sess.TryTogglePlayPauseAsync() {
                                        let _ = op.get();
                                    }
                                }
                                MediaCmd::Next => {
                                    if let Ok(op) = sess.TrySkipNextAsync() {
                                        let _ = op.get();
                                    }
                                }
                            }
                        }
                    }
                }

                if force_poll || tick % 5 == 0 {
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

fn read_media_state(
    manager_opt: &Option<GlobalSystemMediaTransportControlsSessionManager>,
) -> MediaState {
    let Some(mgr) = manager_opt else {
        return MediaState::default();
    };
    let Ok(sess) = mgr.GetCurrentSession() else {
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
            let playing = info
                .PlaybackStatus()
                .is_ok_and(|s| s == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing);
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
    }
}
