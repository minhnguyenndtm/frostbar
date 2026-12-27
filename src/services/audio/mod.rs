mod com;

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::core::{implement, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eConsole, eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::core::state::{AppState, AudioDevice, AudioState, DIRTY_AUDIO};

pub enum AudioCmd {
    SetVolume(String, u8),
    SetMute(String, bool),
    SetDefault(String),
    SetSessionVolume(String, u8),
    SetSessionMute(String, bool),
    Refresh,
    TopologyChanged,
    EndpointVolumeChanged(u8, bool),
}

#[derive(Clone)]
pub struct AudioSender {
    tx: mpsc::Sender<AudioCmd>,
}

impl AudioSender {
    pub fn set_volume(&self, device_id: String, vol: u8) {
        let _ = self.tx.send(AudioCmd::SetVolume(device_id, vol.min(100)));
    }
    pub fn set_mute(&self, device_id: String, mute: bool) {
        let _ = self.tx.send(AudioCmd::SetMute(device_id, mute));
    }
    pub fn set_default(&self, device_id: String) {
        let _ = self.tx.send(AudioCmd::SetDefault(device_id));
    }
    pub fn set_session_volume(&self, session_id: String, vol: u8) {
        let _ = self
            .tx
            .send(AudioCmd::SetSessionVolume(session_id, vol.min(100)));
    }
    pub fn set_session_mute(&self, session_id: String, mute: bool) {
        let _ = self.tx.send(AudioCmd::SetSessionMute(session_id, mute));
    }
    pub fn refresh(&self) {
        let _ = self.tx.send(AudioCmd::Refresh);
    }

    #[doc(hidden)]
    pub fn channel_for_test() -> (Self, mpsc::Receiver<AudioCmd>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx }, rx)
    }
}

#[implement(IMMNotificationClient)]
struct DeviceNotifyClient {
    tx: mpsc::Sender<AudioCmd>,
}

impl IMMNotificationClient_Impl for DeviceNotifyClient_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::TopologyChanged);
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::TopologyChanged);
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::TopologyChanged);
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        _: EDataFlow,
        _: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::TopologyChanged);
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, key: &PROPERTYKEY) -> windows::core::Result<()> {
        if *key == PKEY_Device_FriendlyName {
            let _ = self.tx.send(AudioCmd::TopologyChanged);
        }
        Ok(())
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeNotifyClient {
    tx: mpsc::Sender<AudioCmd>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeNotifyClient_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if !pnotify.is_null() {
            let data = unsafe { &*pnotify };
            let vol = (data.fMasterVolume * 100.0).round().clamp(0.0, 100.0) as u8;
            let muted = data.bMuted.as_bool();
            let _ = self.tx.send(AudioCmd::EndpointVolumeChanged(vol, muted));
        } else {
            let _ = self.tx.send(AudioCmd::TopologyChanged);
        }
        Ok(())
    }
}

struct BoundEndpoint {
    id: String,
    ep: IAudioEndpointVolume,
    cb: IAudioEndpointVolumeCallback,
}

impl Drop for BoundEndpoint {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ep.UnregisterControlChangeNotify(&self.cb);
        }
    }
}

unsafe fn bind_default_playback_callback(
    en: &IMMDeviceEnumerator,
    tx: &mpsc::Sender<AudioCmd>,
    current: &mut Option<BoundEndpoint>,
) -> bool {
    let dev = en
        .GetDefaultAudioEndpoint(eRender, eConsole)
        .or_else(|_| en.GetDefaultAudioEndpoint(eRender, eMultimedia))
        .ok();
    let Some(dev) = dev else {
        *current = None;
        return false;
    };
    let id = com::device_id(&dev);
    if current
        .as_ref()
        .is_some_and(|b| !id.is_empty() && b.id == id)
    {
        return true;
    }
    *current = None;
    let Ok(ep): Result<IAudioEndpointVolume, _> = dev.Activate(CLSCTX_ALL, None) else {
        return false;
    };
    let cb: IAudioEndpointVolumeCallback = VolumeNotifyClient { tx: tx.clone() }.into();
    if ep.RegisterControlChangeNotify(&cb).is_ok() {
        *current = Some(BoundEndpoint { id, ep, cb });
        true
    } else {
        false
    }
}

fn apply_fast_volume_update(state: &AppState, vol: u8, muted: bool) -> bool {
    let Ok(mut guard) = state.audio.write() else {
        return false;
    };
    let target_id = guard.default_playback_id.clone();
    let idx = guard
        .playback
        .iter()
        .position(|d| d.is_default || (!target_id.is_empty() && d.id == target_id))
        .or_else(|| (!guard.playback.is_empty()).then_some(0));
    if let Some(d) = idx.and_then(|i| guard.playback.get_mut(i)) {
        if d.volume != vol || d.is_muted != muted {
            d.volume = vol;
            d.is_muted = muted;
            return true;
        }
    }
    false
}

fn publish_snapshot(state: &AppState, mut next: AudioState, preserve_sessions: bool) {
    let changed = if let Ok(mut guard) = state.audio.write() {
        if preserve_sessions {
            next.sessions = guard.sessions.clone();
        }
        let same = guard.default_playback_id == next.default_playback_id
            && guard.default_recording_id == next.default_recording_id
            && devices_eq(&guard.playback, &next.playback)
            && devices_eq(&guard.recording, &next.recording)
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
        state.notify(DIRTY_AUDIO);
    }
}

pub fn spawn(state: Arc<AppState>) -> AudioSender {
    let (tx, rx) = mpsc::channel::<AudioCmd>();
    let cb_tx = tx.clone();
    thread::Builder::new()
        .name("audio".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
            if let Ok(en) = enumerator {
                let dev_cb: IMMNotificationClient = DeviceNotifyClient { tx: cb_tx.clone() }.into();
                let dev_cb_ok = en.RegisterEndpointNotificationCallback(&dev_cb).is_ok();
                let mut bound_ep: Option<BoundEndpoint> = None;
                let mut ep_cb_ok = bind_default_playback_callback(&en, &cb_tx, &mut bound_ep);

                // Initial snapshot (devices only unless Control Center is already open).
                let init_sessions = state.is_control_popup_open();
                publish_snapshot(&state, com::snapshot(&en, init_sessions), !init_sessions);

                loop {
                    let control_open = state.is_control_popup_open();
                    let wait = if control_open {
                        Duration::from_millis(1000)
                    } else if dev_cb_ok && ep_cb_ok {
                        Duration::from_secs(30)
                    } else {
                        Duration::from_millis(500)
                    };

                    let first = match rx.recv_timeout(wait) {
                        Ok(cmd) => Some(cmd),
                        Err(mpsc::RecvTimeoutError::Timeout) => None,
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    };

                    let mut need_full = first.is_none();
                    let mut need_rebind = first.is_none() && (!ep_cb_ok || !dev_cb_ok);
                    let mut fast_vol: Option<(u8, bool)> = None;

                    let mut handle_cmd = |cmd: AudioCmd| match cmd {
                        AudioCmd::SetVolume(id, vol) => {
                            com::set_device_volume(&en, &id, vol);
                            need_full = true;
                        }
                        AudioCmd::SetMute(id, mute) => {
                            com::set_device_mute(&en, &id, mute);
                            need_full = true;
                        }
                        AudioCmd::SetDefault(id) => {
                            com::set_default_endpoint_all_roles(&id);
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::SetSessionVolume(id, vol) => {
                            com::set_session_volume(&en, &id, vol);
                            need_full = true;
                        }
                        AudioCmd::SetSessionMute(id, mute) => {
                            com::set_session_mute(&en, &id, mute);
                            need_full = true;
                        }
                        AudioCmd::Refresh => {
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::TopologyChanged => {
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::EndpointVolumeChanged(vol, muted) => {
                            fast_vol = Some((vol, muted));
                        }
                    };

                    if let Some(cmd) = first {
                        handle_cmd(cmd);
                        while let Ok(cmd) = rx.try_recv() {
                            handle_cmd(cmd);
                        }
                    }

                    if need_rebind {
                        ep_cb_ok = bind_default_playback_callback(&en, &cb_tx, &mut bound_ep);
                    }

                    if need_full {
                        let include_sessions = state.is_control_popup_open();
                        let next = com::snapshot(&en, include_sessions);
                        publish_snapshot(&state, next, !include_sessions);
                    } else if let Some((vol, muted)) = fast_vol {
                        if apply_fast_volume_update(&state, vol, muted) {
                            state.notify(DIRTY_AUDIO);
                        }
                    }
                }

                drop(bound_ep);
                if dev_cb_ok {
                    let _ = en.UnregisterEndpointNotificationCallback(&dev_cb);
                }
            }
            CoUninitialize();
        })
        .expect("spawn audio thread");
    AudioSender { tx }
}

/// Returns the next playback/output device ID in round-robin order.
/// Returns `None` when fewer than 2 devices exist; falls back to the first device
/// if none is currently marked default.
pub fn next_audio_output_id(devices: &[AudioDevice]) -> Option<String> {
    if devices.len() < 2 {
        return None;
    }
    let next_idx = devices
        .iter()
        .position(|d| d.is_default)
        .map(|i| (i + 1) % devices.len())
        .unwrap_or(0);
    Some(devices[next_idx].id.clone())
}

fn devices_eq(a: &[AudioDevice], b: &[AudioDevice]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b.iter()).all(|(x, y)| {
            x.id == y.id
                && x.volume == y.volume
                && x.is_muted == y.is_muted
                && x.is_default == y.is_default
                && x.name == y.name
        })
}

#[cfg(test)]
mod tests;
