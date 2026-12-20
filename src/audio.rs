use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eMultimedia, eRender, EDataFlow, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
    DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED, STGM_READ,
};

use crate::state::{AppState, AudioDevice, AudioState, DIRTY_AUDIO};

pub enum AudioCmd {
    SetVolume(String, u8),
    SetMute(String, bool),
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
}

pub fn spawn(state: Arc<AppState>) -> AudioSender {
    let (tx, rx) = mpsc::channel::<AudioCmd>();
    thread::Builder::new()
        .name("audio".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: Result<IMMDeviceEnumerator, _> =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL);
            if let Ok(en) = enumerator {
                let mut tick = 0u32;
                loop {
                    let mut had_cmd = false;
                    while let Ok(cmd) = rx.try_recv() {
                        had_cmd = true;
                        match cmd {
                            AudioCmd::SetVolume(id, vol) => set_device_volume(&en, &id, vol),
                            AudioCmd::SetMute(id, mute) => set_device_mute(&en, &id, mute),
                        }
                    }
                    if had_cmd || tick % 5 == 0 {
                        let next = snapshot(&en);
                        let changed = if let Ok(mut guard) = state.audio.write() {
                            let same = guard.default_playback_id == next.default_playback_id
                                && guard.default_recording_id == next.default_recording_id
                                && devices_eq(&guard.playback, &next.playback)
                                && devices_eq(&guard.recording, &next.recording);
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
                    tick = tick.wrapping_add(1);
                    thread::sleep(Duration::from_millis(100));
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

unsafe fn snapshot(en: &IMMDeviceEnumerator) -> AudioState {
    let (default_playback_id, playback) = enum_flow(en, eRender);
    let (default_recording_id, recording) = enum_flow(en, eCapture);
    AudioState {
        playback,
        recording,
        default_playback_id,
        default_recording_id,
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
