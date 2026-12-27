use windows::core::{interface, IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{CloseHandle, S_OK};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive,
    AudioSessionStateExpired, EDataFlow, ERole, IAudioSessionControl, IAudioSessionControl2,
    IAudioSessionEnumerator, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
    ISimpleAudioVolume, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::core::state::{AppAudioSession, AudioDevice, AudioState};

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

unsafe fn pwstr_to_string(p: PWSTR) -> String {
    if p.0.is_null() {
        return String::new();
    }
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const _));
    s
}

pub(super) unsafe fn device_id(dev: &IMMDevice) -> String {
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

pub(super) fn friendly_process_name(path: &str) -> String {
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

pub(super) unsafe fn default_render_session_manager(
    en: &IMMDeviceEnumerator,
) -> Option<(String, IAudioSessionManager2)> {
    let dev = en
        .GetDefaultAudioEndpoint(eRender, eConsole)
        .or_else(|_| en.GetDefaultAudioEndpoint(eRender, eMultimedia))
        .ok()?;
    let id = device_id(&dev);
    let mgr: IAudioSessionManager2 = dev.Activate(CLSCTX_ALL, None).ok()?;
    Some((id, mgr))
}

unsafe fn default_render_sessions(en: &IMMDeviceEnumerator) -> Option<IAudioSessionEnumerator> {
    let (_, mgr) = default_render_session_manager(en)?;
    mgr.GetSessionEnumerator().ok()
}

pub(super) unsafe fn enum_app_sessions_with_ctrls(
    en: &IMMDeviceEnumerator,
) -> (Vec<AppAudioSession>, Vec<IAudioSessionControl>) {
    let Some(sessions) = default_render_sessions(en) else {
        return (Vec::new(), Vec::new());
    };
    let count = sessions.GetCount().unwrap_or(0);
    let mut out = Vec::new();
    let mut ctrls = Vec::new();
    for i in 0..count {
        let Ok(ctrl) = sessions.GetSession(i) else {
            continue;
        };
        let session_state = ctrl.GetState().ok();
        if session_state == Some(AudioSessionStateExpired) {
            continue;
        }
        let is_active = session_state == Some(AudioSessionStateActive);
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
        ctrls.push(ctrl);
        out.push(AppAudioSession {
            id,
            pid,
            name,
            volume: vol,
            is_muted,
            is_active,
        });
    }
    out.sort_by(|a, b| {
        a.name
            .to_lowercase()
            .cmp(&b.name.to_lowercase())
            .then_with(|| a.id.cmp(&b.id))
    });
    (out, ctrls)
}

pub(super) unsafe fn set_session_volume(en: &IMMDeviceEnumerator, id: &str, vol: u8) {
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

pub(super) unsafe fn set_session_mute(en: &IMMDeviceEnumerator, id: &str, mute: bool) {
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

pub(super) unsafe fn snapshot_with_ctrls(
    en: &IMMDeviceEnumerator,
) -> (AudioState, Vec<IAudioSessionControl>) {
    let (default_playback_id, playback) = enum_flow(en, eRender);
    let (default_recording_id, recording) = enum_flow(en, eCapture);
    let (sessions, ctrls) = enum_app_sessions_with_ctrls(en);
    (
        AudioState {
            playback,
            recording,
            default_playback_id,
            default_recording_id,
            sessions,
        },
        ctrls,
    )
}

pub(super) unsafe fn set_device_volume(en: &IMMDeviceEnumerator, id: &str, vol: u8) {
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

pub(super) unsafe fn set_device_mute(en: &IMMDeviceEnumerator, id: &str, mute: bool) {
    let wide: Vec<u16> = id.encode_utf16().chain(std::iter::once(0)).collect();
    let Ok(dev) = en.GetDevice(PCWSTR(wide.as_ptr())) else {
        return;
    };
    let Ok(ep): Result<IAudioEndpointVolume, _> = dev.Activate(CLSCTX_ALL, None) else {
        return;
    };
    let _ = ep.SetMute(mute, std::ptr::null());
}

pub(super) unsafe fn set_default_endpoint_all_roles(id: &str) {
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
