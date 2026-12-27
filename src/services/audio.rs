use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::core::{
    implement, interface, IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR, PWSTR,
};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateExpired, EDataFlow,
    ERole, IAudioSessionControl2, IAudioSessionEnumerator, IAudioSessionManager2, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, ISimpleAudioVolume,
    MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

use crate::core::state::{AppAudioSession, AppState, AudioDevice, AudioState, DIRTY_AUDIO};

const CLSID_POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

// Undocumented Windows COM interface used to switch default audio endpoints.
// Slot order matches IPolicyConfig on Windows 10/11 (SetDefaultEndpoint is slot 13).
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn get_mix_format(&self, device_name: PCWSTR, pp_format: *mut *mut std::ffi::c_void)
        -> HRESULT;
    fn get_device_format(
        &self,
        device_name: PCWSTR,
        default_flag: i32,
        pp_format: *mut *mut std::ffi::c_void,
    ) -> HRESULT;
    fn reset_device_format(&self, device_name: PCWSTR) -> HRESULT;
    fn set_device_format(
        &self,
        device_name: PCWSTR,
        p_endpoint_format: *const std::ffi::c_void,
        p_mix_format: *const std::ffi::c_void,
    ) -> HRESULT;
    fn get_processing_period(
        &self,
        device_name: PCWSTR,
        default_flag: i32,
        pmft_default: *mut i64,
        pmft_minimum: *mut i64,
    ) -> HRESULT;
    fn set_processing_period(&self, device_name: PCWSTR, pmft_period: *const i64) -> HRESULT;
    fn get_share_mode(&self, device_name: PCWSTR, p_mode: *mut std::ffi::c_void) -> HRESULT;
    fn set_share_mode(&self, device_name: PCWSTR, mode: *const std::ffi::c_void) -> HRESULT;
    fn get_property_value(
        &self,
        device_name: PCWSTR,
        fx_store: i32,
        key: *const std::ffi::c_void,
        pv: *mut std::ffi::c_void,
    ) -> HRESULT;
    fn set_property_value(
        &self,
        device_name: PCWSTR,
        fx_store: i32,
        key: *const std::ffi::c_void,
        pv: *const std::ffi::c_void,
    ) -> HRESULT;
    fn set_default_endpoint(&self, device_id: PCWSTR, role: ERole) -> HRESULT;
}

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
    let id = device_id(&dev);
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
                publish_snapshot(&state, snapshot(&en, init_sessions), !init_sessions);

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
                            set_device_volume(&en, &id, vol);
                            need_full = true;
                        }
                        AudioCmd::SetMute(id, mute) => {
                            set_device_mute(&en, &id, mute);
                            need_full = true;
                        }
                        AudioCmd::SetDefault(id) => {
                            set_default_endpoint_all_roles(&id);
                            need_full = true;
                            need_rebind = true;
                        }
                        AudioCmd::SetSessionVolume(id, vol) => {
                            set_session_volume(&en, &id, vol);
                            need_full = true;
                        }
                        AudioCmd::SetSessionMute(id, mute) => {
                            set_session_mute(&en, &id, mute);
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
                        let next = snapshot(&en, include_sessions);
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

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

unsafe fn device_id(dev: &IMMDevice) -> String {
    match dev.GetId() {
        Ok(id) => pwstr_to_string(id),
        Err(_) => String::new(),
    }
}

unsafe fn device_friendly_name(dev: &IMMDevice) -> String {
    let Ok(store) = dev.OpenPropertyStore(STGM_READ) else {
        return "Audio Device".into();
    };
    let Ok(pv) = store.GetValue(&PKEY_Device_FriendlyName) else {
        return "Audio Device".into();
    };
    let name = pv.to_string();
    if name.is_empty() {
        "Audio Device".into()
    } else {
        name
    }
}

unsafe fn enum_flow(en: &IMMDeviceEnumerator, flow: EDataFlow) -> (String, Vec<AudioDevice>) {
    let default_id = en
        .GetDefaultAudioEndpoint(flow, eMultimedia)
        .ok()
        .map(|d| device_id(&d))
        .unwrap_or_default();

    let mut out = Vec::new();
    if let Ok(col) = en.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE) {
        let count = col.GetCount().unwrap_or(0);
        for i in 0..count {
            let Ok(dev) = col.Item(i) else { continue };
            let id = device_id(&dev);
            if id.is_empty() {
                continue;
            }
            let name = device_friendly_name(&dev);
            let Ok(ep): Result<IAudioEndpointVolume, _> = dev.Activate(CLSCTX_ALL, None) else {
                continue;
            };
            let vol = (ep.GetMasterVolumeLevelScalar().unwrap_or(0.0) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            let is_muted = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            let is_default = id == default_id;
            out.push(AudioDevice {
                id,
                name,
                volume: vol,
                is_muted,
                is_default,
            });
        }
    }
    (default_id, out)
}

fn friendly_process_name(path: &str) -> String {
    let trimmed = path.trim().trim_matches('"');
    if trimmed.is_empty() {
        return String::new();
    }
    let base = trimmed.rsplit(['\\', '/']).next().unwrap_or("");
    let stem = if base.len() >= 4 && base.as_bytes()[base.len() - 4..].eq_ignore_ascii_case(b".exe")
    {
        &base[..base.len() - 4]
    } else {
        base
    };
    stem.trim().to_string()
}

unsafe fn process_friendly_name(pid: u32) -> String {
    if pid == 0 {
        return String::new();
    }
    let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
        return String::new();
    };
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        handle,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut len,
    )
    .is_ok();
    let _ = CloseHandle(handle);
    if !ok {
        return String::new();
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    friendly_process_name(&path)
}

unsafe fn default_render_sessions(en: &IMMDeviceEnumerator) -> Option<IAudioSessionEnumerator> {
    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
    let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
    mgr.GetSessionEnumerator().ok()
}

unsafe fn enum_app_sessions(en: &IMMDeviceEnumerator) -> Vec<AppAudioSession> {
    let Some(sessions) = default_render_sessions(en) else {
        return Vec::new();
    };
    let count = sessions.GetCount().unwrap_or(0);
    let mut out = Vec::new();
    for i in 0..count {
        let Ok(ctrl) = sessions.GetSession(i) else {
            continue;
        };
        if ctrl.GetState().ok() == Some(AudioSessionStateExpired) {
            continue;
        }
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let pid = ctrl2.GetProcessId().unwrap_or(0);
        let is_sys = ctrl2.IsSystemSoundsSession() == S_OK;
        let id = match ctrl2.GetSessionInstanceIdentifier() {
            Ok(p) => pwstr_to_string(p),
            Err(_) => String::new(),
        };
        if id.is_empty() {
            continue;
        }
        if !is_sys && (pid == 0 || pid == std::process::id()) {
            continue;
        }
        let name = if is_sys {
            "System Sounds".to_string()
        } else {
            let from_process = process_friendly_name(pid);
            if !from_process.is_empty() {
                from_process
            } else {
                let display = match ctrl.GetDisplayName() {
                    Ok(p) => pwstr_to_string(p),
                    Err(_) => String::new(),
                };
                if display.is_empty() {
                    format!("App #{pid}")
                } else {
                    display
                }
            }
        };
        let Ok(sav) = ctrl.cast::<ISimpleAudioVolume>() else {
            continue;
        };
        let vol = (sav.GetMasterVolume().unwrap_or(1.0) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8;
        let is_muted = sav.GetMute().map(|b| b.as_bool()).unwrap_or(false);
        out.push(AppAudioSession {
            id,
            pid,
            name,
            volume: vol,
            is_muted,
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

unsafe fn set_session_volume(en: &IMMDeviceEnumerator, id: &str, vol: u8) {
    let Some(sessions) = default_render_sessions(en) else {
        return;
    };
    let count = sessions.GetCount().unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = sessions.GetSession(i) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let sid = match ctrl2.GetSessionInstanceIdentifier() {
            Ok(p) => pwstr_to_string(p),
            Err(_) => String::new(),
        };
        if sid != id {
            continue;
        }
        let Ok(sav) = ctrl.cast::<ISimpleAudioVolume>() else {
            return;
        };
        let scalar = vol.min(100) as f32 / 100.0;
        let _ = sav.SetMasterVolume(scalar, std::ptr::null());
        return;
    }
}

unsafe fn set_session_mute(en: &IMMDeviceEnumerator, id: &str, mute: bool) {
    let Some(sessions) = default_render_sessions(en) else {
        return;
    };
    let count = sessions.GetCount().unwrap_or(0);
    for i in 0..count {
        let Ok(ctrl) = sessions.GetSession(i) else {
            continue;
        };
        let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
            continue;
        };
        let sid = match ctrl2.GetSessionInstanceIdentifier() {
            Ok(p) => pwstr_to_string(p),
            Err(_) => String::new(),
        };
        if sid != id {
            continue;
        }
        let Ok(sav) = ctrl.cast::<ISimpleAudioVolume>() else {
            return;
        };
        let _ = sav.SetMute(mute, std::ptr::null());
        return;
    }
}

unsafe fn snapshot(en: &IMMDeviceEnumerator, include_sessions: bool) -> AudioState {
    let (default_playback_id, playback) = enum_flow(en, eRender);
    let (default_recording_id, recording) = enum_flow(en, eCapture);
    AudioState {
        playback,
        recording,
        default_playback_id,
        default_recording_id,
        sessions: if include_sessions {
            enum_app_sessions(en)
        } else {
            Vec::new()
        },
    }
}

unsafe fn set_device_volume(en: &IMMDeviceEnumerator, id: &str, vol: u8) {
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let Ok(dev) = en.GetDevice(PCWSTR(wide.as_ptr())) else {
        return;
    };
    let Ok(ep): Result<IAudioEndpointVolume, _> = dev.Activate(CLSCTX_ALL, None) else {
        return;
    };
    let scalar = (vol as f32 / 100.0).clamp(0.0, 1.0);
    let _ = ep.SetMasterVolumeLevelScalar(scalar, std::ptr::null());
}

unsafe fn set_device_mute(en: &IMMDeviceEnumerator, id: &str, mute: bool) {
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let Ok(dev) = en.GetDevice(PCWSTR(wide.as_ptr())) else {
        return;
    };
    let Ok(ep): Result<IAudioEndpointVolume, _> = dev.Activate(CLSCTX_ALL, None) else {
        return;
    };
    let _ = ep.SetMute(mute, std::ptr::null());
}

unsafe fn set_default_endpoint_all_roles(id: &str) {
    let Ok(policy): Result<IPolicyConfig, _> =
        CoCreateInstance(&CLSID_POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)
    else {
        return;
    };
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    for role in [eConsole, eMultimedia, eCommunications] {
        let _ = policy.set_default_endpoint(PCWSTR(wide.as_ptr()), role);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(id: &str, name: &str, volume: u8, is_muted: bool, is_default: bool) -> AudioDevice {
        AudioDevice {
            id: id.to_string(),
            name: name.to_string(),
            volume,
            is_muted,
            is_default,
        }
    }

    fn base() -> AudioDevice {
        device("{id-1}", "Speakers", 50, false, true)
    }

    #[test]
    fn devices_eq_empty_slices_are_equal() {
        assert!(devices_eq(&[], &[]));
    }

    #[test]
    fn devices_eq_identical_lists_are_equal() {
        let a = vec![base(), device("{id-2}", "Headset", 10, true, false)];
        let b = a.clone();
        assert!(devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_length_mismatch_is_not_equal() {
        let a = vec![base()];
        let b = vec![base(), base()];
        assert!(!devices_eq(&a, &b));
        assert!(!devices_eq(&b, &a));
        assert!(!devices_eq(&[], &a));
    }

    #[test]
    fn devices_eq_detects_id_difference() {
        let a = vec![base()];
        let b = vec![device("{other}", "Speakers", 50, false, true)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_detects_name_difference() {
        let a = vec![base()];
        let b = vec![device("{id-1}", "Headphones", 50, false, true)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_detects_volume_difference() {
        let a = vec![base()];
        let b = vec![device("{id-1}", "Speakers", 51, false, true)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_detects_mute_difference() {
        let a = vec![base()];
        let b = vec![device("{id-1}", "Speakers", 50, true, true)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_detects_default_difference() {
        let a = vec![base()];
        let b = vec![device("{id-1}", "Speakers", 50, false, false)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn devices_eq_compares_all_elements_not_just_first() {
        let a = vec![base(), device("{id-2}", "Headset", 10, true, false)];
        let b = vec![base(), device("{id-2}", "Headset", 11, true, false)];
        assert!(!devices_eq(&a, &b));
    }

    #[test]
    fn friendly_process_name_strips_directory_and_exe() {
        assert_eq!(
            friendly_process_name(r"C:\Program Files\Spotify\Spotify.exe"),
            "Spotify"
        );
        assert_eq!(friendly_process_name("firefox.exe"), "firefox");
        assert_eq!(friendly_process_name(r"\\server\share\Tool.EXE"), "Tool");
        assert_eq!(friendly_process_name("/usr/bin/app"), "app");
    }

    #[test]
    fn friendly_process_name_handles_empty_and_fallback() {
        assert_eq!(friendly_process_name(""), "");
        assert_eq!(friendly_process_name("   "), "");
        assert_eq!(friendly_process_name(r"C:\Windows\"), "");
        assert_eq!(friendly_process_name(r"C:\Tools\my.app"), "my.app");
    }

    #[test]
    fn app_audio_session_equality() {
        let a = AppAudioSession {
            id: "sid-1".into(),
            pid: 42,
            name: "Spotify".into(),
            volume: 75,
            is_muted: false,
        };
        assert_eq!(a, a.clone());
        let mut b = a.clone();
        b.volume = 76;
        assert_ne!(a, b);
        let mut c = a.clone();
        c.is_muted = true;
        assert_ne!(a, c);
        let mut d = a.clone();
        d.name = "Other".into();
        assert_ne!(a, d);
        let mut e = a.clone();
        e.id = "sid-2".into();
        assert_ne!(a, e);
        let mut f = a.clone();
        f.pid = 43;
        assert_ne!(a, f);
    }

    #[test]
    fn fast_volume_update_mutates_only_on_change() {
        let state = AppState::new(crate::core::config::Config::default());
        if let Ok(mut g) = state.audio.write() {
            g.default_playback_id = "{id-1}".into();
            g.playback = vec![base()];
        }
        assert!(!apply_fast_volume_update(&state, 50, false));
        assert!(apply_fast_volume_update(&state, 62, true));
        let g = state.audio.read().unwrap();
        assert_eq!(g.default_playback().unwrap().volume, 62);
        assert!(g.default_playback().unwrap().is_muted);
    }
}
