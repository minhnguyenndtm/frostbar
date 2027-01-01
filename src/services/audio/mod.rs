mod com;

use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::core::{implement, GUID, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::BOOL;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eConsole, eMultimedia, eRender, AudioSessionDisconnectReason, AudioSessionState,
    EDataFlow, ERole, IAudioSessionControl, IAudioSessionEvents, IAudioSessionEvents_Impl,
    IAudioSessionManager2, IAudioSessionNotification, IAudioSessionNotification_Impl,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::core::state::{AppAudioSession, AppState, AudioDevice, AudioState, DIRTY_AUDIO};

pub enum AudioCmd {
    SetVolume(String, u8),
    SetMute(String, bool),
    SetDefault(String),
    SetSessionVolume(String, u8),
    SetSessionMute(String, bool),
    Refresh,
    TopologyChanged,
    SessionsChanged,
    EndpointVolumeChanged(u8, bool),
    RecordingVolumeChanged(u8, bool),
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
    is_capture: bool,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeNotifyClient_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if !pnotify.is_null() {
            let data = unsafe { &*pnotify };
            let vol = (data.fMasterVolume * 100.0).round().clamp(0.0, 100.0) as u8;
            let muted = data.bMuted.as_bool();
            let cmd = if self.is_capture {
                AudioCmd::RecordingVolumeChanged(vol, muted)
            } else {
                AudioCmd::EndpointVolumeChanged(vol, muted)
            };
            let _ = self.tx.send(cmd);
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

#[implement(IAudioSessionNotification)]
struct SessionNotifyClient {
    tx: mpsc::Sender<AudioCmd>,
}

impl IAudioSessionNotification_Impl for SessionNotifyClient_Impl {
    fn OnSessionCreated(&self, _: Option<&IAudioSessionControl>) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::SessionsChanged);
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct SessionEventsClient {
    tx: mpsc::Sender<AudioCmd>,
}

impl IAudioSessionEvents_Impl for SessionEventsClient_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const GUID) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::SessionsChanged);
        Ok(())
    }

    fn OnChannelVolumeChanged(
        &self,
        _: u32,
        _: *const f32,
        _: u32,
        _: *const GUID,
    ) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnGroupingParamChanged(&self, _: *const GUID, _: *const GUID) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::SessionsChanged);
        Ok(())
    }

    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        let _ = self.tx.send(AudioCmd::SessionsChanged);
        Ok(())
    }
}

struct BoundSessionManager {
    id: String,
    mgr: IAudioSessionManager2,
    cb: IAudioSessionNotification,
}

impl Drop for BoundSessionManager {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mgr.UnregisterSessionNotification(&self.cb);
        }
    }
}

struct BoundSession {
    ctrl: IAudioSessionControl,
    cb: IAudioSessionEvents,
}

impl Drop for BoundSession {
    fn drop(&mut self) {
        unsafe {
            let _ = self.ctrl.UnregisterAudioSessionNotification(&self.cb);
        }
    }
}

unsafe fn bind_session_manager(
    en: &IMMDeviceEnumerator,
    tx: &mpsc::Sender<AudioCmd>,
    current: &mut Option<BoundSessionManager>,
) {
    let Some((id, mgr)) = com::default_render_session_manager(en) else {
        *current = None;
        return;
    };
    if current
        .as_ref()
        .is_some_and(|b| !id.is_empty() && b.id == id)
    {
        return;
    }
    *current = None;
    let cb: IAudioSessionNotification = SessionNotifyClient { tx: tx.clone() }.into();
    if mgr.RegisterSessionNotification(&cb).is_ok() {
        *current = Some(BoundSessionManager { id, mgr, cb });
    }
}

unsafe fn rebind_session_events(
    ctrls: Vec<IAudioSessionControl>,
    tx: &mpsc::Sender<AudioCmd>,
    bound: &mut Vec<BoundSession>,
) {
    bound.clear();
    for ctrl in ctrls {
        let cb: IAudioSessionEvents = SessionEventsClient { tx: tx.clone() }.into();
        if ctrl.RegisterAudioSessionNotification(&cb).is_ok() {
            bound.push(BoundSession { ctrl, cb });
        }
    }
}

fn publish_sessions(state: &AppState, sessions: Vec<AppAudioSession>) {
    let changed = if let Ok(mut guard) = state.audio.write() {
        if guard.sessions != sessions {
            guard.sessions = sessions;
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

unsafe fn bind_default_endpoint_callback(
    en: &IMMDeviceEnumerator,
    flow: EDataFlow,
    is_capture: bool,
    tx: &mpsc::Sender<AudioCmd>,
    current: &mut Option<BoundEndpoint>,
) -> bool {
    let dev = en
        .GetDefaultAudioEndpoint(flow, eConsole)
        .or_else(|_| en.GetDefaultAudioEndpoint(flow, eMultimedia))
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
    let cb: IAudioEndpointVolumeCallback = VolumeNotifyClient {
        tx: tx.clone(),
        is_capture,
    }
    .into();
    if ep.RegisterControlChangeNotify(&cb).is_ok() {
        *current = Some(BoundEndpoint { id, ep, cb });
        true
    } else {
        false
    }
}

unsafe fn bind_default_playback_callback(
    en: &IMMDeviceEnumerator,
    tx: &mpsc::Sender<AudioCmd>,
    current: &mut Option<BoundEndpoint>,
) -> bool {
    bind_default_endpoint_callback(en, eRender, false, tx, current)
}

unsafe fn bind_default_recording_callback(
    en: &IMMDeviceEnumerator,
    tx: &mpsc::Sender<AudioCmd>,
    current: &mut Option<BoundEndpoint>,
) -> bool {
    bind_default_endpoint_callback(en, eCapture, true, tx, current)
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

pub(crate) fn apply_fast_recording_update(state: &AppState, vol: u8, muted: bool) -> bool {
    let Ok(mut guard) = state.audio.write() else {
        return false;
    };
    let target_id = guard.default_recording_id.clone();
    let idx = guard
        .recording
        .iter()
        .position(|d| d.is_default || (!target_id.is_empty() && d.id == target_id))
        .or_else(|| (!guard.recording.is_empty()).then_some(0));
    if let Some(d) = idx.and_then(|i| guard.recording.get_mut(i)) {
        if d.volume != vol || d.is_muted != muted {
            d.volume = vol;
            d.is_muted = muted;
            return true;
        }
    }
    false
}

fn publish_snapshot(state: &AppState, next: AudioState) {
    let changed = if let Ok(mut guard) = state.audio.write() {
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
                let mut bound_rec_ep: Option<BoundEndpoint> = None;
                let mut rec_cb_ok = bind_default_recording_callback(&en, &cb_tx, &mut bound_rec_ep);
                let mut bound_mgr: Option<BoundSessionManager> = None;
                let mut bound_sessions: Vec<BoundSession> = Vec::new();
                bind_session_manager(&en, &cb_tx, &mut bound_mgr);

                // Initial snapshot + bind session event callbacks (GetSessionEnumerator activates
                // RegisterSessionNotification per WASAPI docs).
                let (init_snap, init_ctrls) = com::snapshot_with_ctrls(&en);
                rebind_session_events(init_ctrls, &cb_tx, &mut bound_sessions);
                publish_snapshot(&state, init_snap);

                loop {
                    let control_open = state.is_control_popup_open();
                    let wait = if control_open {
                        Duration::from_millis(1000)
                    } else if dev_cb_ok && ep_cb_ok && rec_cb_ok {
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
                    let mut need_rebind =
                        first.is_none() && (!ep_cb_ok || !rec_cb_ok || !dev_cb_ok);
                    let mut need_sessions = false;
                    let mut fast_vol: Option<(u8, bool)> = None;
                    let mut fast_rec_vol: Option<(u8, bool)> = None;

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
                            need_sessions = true;
                        }
                        AudioCmd::SetSessionMute(id, mute) => {
                            com::set_session_mute(&en, &id, mute);
                            need_sessions = true;
                        }
                        AudioCmd::Refresh => {
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::TopologyChanged => {
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::SessionsChanged => {
                            need_sessions = true;
                        }
                        AudioCmd::EndpointVolumeChanged(vol, muted) => {
                            fast_vol = Some((vol, muted));
                        }
                        AudioCmd::RecordingVolumeChanged(vol, muted) => {
                            fast_rec_vol = Some((vol, muted));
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
                        rec_cb_ok = bind_default_recording_callback(&en, &cb_tx, &mut bound_rec_ep);
                        bind_session_manager(&en, &cb_tx, &mut bound_mgr);
                    }

                    if need_full {
                        let (next, ctrls) = com::snapshot_with_ctrls(&en);
                        rebind_session_events(ctrls, &cb_tx, &mut bound_sessions);
                        publish_snapshot(&state, next);
                    } else {
                        if let Some((vol, muted)) = fast_vol {
                            if apply_fast_volume_update(&state, vol, muted) {
                                state.notify(DIRTY_AUDIO);
                            }
                        }
                        if let Some((vol, muted)) = fast_rec_vol {
                            if apply_fast_recording_update(&state, vol, muted) {
                                state.notify(DIRTY_AUDIO);
                            }
                        }
                        if need_sessions {
                            let (sessions, ctrls) = com::enum_app_sessions_with_ctrls(&en);
                            rebind_session_events(ctrls, &cb_tx, &mut bound_sessions);
                            publish_sessions(&state, sessions);
                        }
                    }
                }

                drop(bound_sessions);
                drop(bound_mgr);
                drop(bound_rec_ep);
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
