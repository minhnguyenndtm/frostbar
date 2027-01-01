//! Local-only Windows Named Pipe IPC (`\\.\pipe\frostbar-ipc`) for CLI `cmd` and `query`.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_BROKEN_PIPE, ERROR_FILE_NOT_FOUND, ERROR_PIPE_BUSY,
    ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FlushFileBuffers, ReadFile, WriteFile, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, WaitNamedPipeW, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};

use crate::core::state::{AppState, DIRTY_BORDERS, DIRTY_SYSSTATE, DIRTY_WM};
use crate::services::actions::{ActionSender, SysAction};
use crate::services::audio::AudioSender;
use crate::wm::win32::{inspect_window, WindowInspectInfo};
use crate::wm::{WmCommand, WmSender};

pub const PIPE_NAME: &str = r"\\.\pipe\frostbar-ipc";
pub const MAX_IPC_REQUEST_BYTES: usize = 64 * 1024;
pub const MAX_IPC_RESPONSE_BYTES: usize = 256 * 1024;
pub const IPC_CLIENT_TIMEOUT_MS: u32 = 500;
const IPC_OPEN_RETRY_BUDGET_MS: u64 = 150;
const IPC_OPEN_RETRY_STEP_MS: u64 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IpcRequest {
    Cmd {
        command: String,
    },
    Query {
        #[serde(default)]
        inspect: bool,
    },
}

pub fn parse_request(bytes: &[u8]) -> Result<IpcRequest, String> {
    if bytes.len() > MAX_IPC_REQUEST_BYTES {
        return Err(format!(
            "request exceeds {} bytes limit",
            MAX_IPC_REQUEST_BYTES
        ));
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "invalid utf-8".to_string())?;
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Err("empty request".into());
    }
    serde_json::from_str::<IpcRequest>(trimmed).map_err(|e| format!("invalid json: {e}"))
}

pub fn build_query_snapshot(state: &AppState, inspect: Option<WindowInspectInfo>) -> Value {
    let wm_snap = state.wm.read().map(|g| g.clone()).unwrap_or_default();
    let focused_mon = wm_snap.focused_monitor().map(|m| m.id.clone());
    let focused_ws = wm_snap
        .focused_monitor()
        .and_then(|m| m.workspaces.iter().find(|w| w.has_focus))
        .map(|w| w.name.clone());
    let focused_hwnd = wm_snap.focused_window_handle();

    let monitors: Vec<Value> = wm_snap
        .monitors
        .iter()
        .map(|m| {
            let workspaces: Vec<Value> = m
                .workspaces
                .iter()
                .map(|ws| {
                    let windows: Vec<Value> = ws
                        .windows
                        .iter()
                        .map(|w| {
                            json!({
                                "id": w.id,
                                "hwnd": w.handle,
                                "title": w.title,
                                "process": w.process_name,
                                "has_focus": w.has_focus,
                                "is_minimized": w.is_minimized,
                                "has_notification": w.has_notification,
                            })
                        })
                        .collect();
                    json!({
                        "name": ws.name,
                        "display_name": ws.display_name,
                        "has_focus": ws.has_focus,
                        "is_displayed": ws.is_displayed,
                        "has_notification": ws.has_notification,
                        "layout_mode": ws.layout_mode,
                        "windows": windows,
                    })
                })
                .collect();
            json!({
                "id": m.id,
                "device_name": m.device_name,
                "x": m.x,
                "y": m.y,
                "has_focus": m.has_focus,
                "workspaces": workspaces,
            })
        })
        .collect();

    let audio = state
        .audio
        .read()
        .ok()
        .and_then(|a| {
            let playback = a.default_playback();
            let rec = a.default_recording();
            if playback.is_none() && rec.is_none() {
                return None;
            }
            let mut obj = serde_json::Map::new();
            if let Some(d) = playback {
                obj.insert("volume".into(), json!(d.volume));
                obj.insert("is_muted".into(), json!(d.is_muted));
                obj.insert("default_device".into(), json!(d.name));
            }
            obj.insert("mic_muted".into(), json!(rec.map(|d| d.is_muted)));
            obj.insert("default_mic".into(), json!(rec.map(|d| d.name.clone())));
            Some(Value::Object(obj))
        })
        .unwrap_or(Value::Null);

    let media = state
        .media
        .read()
        .map(|m| {
            json!({
                "title": m.title,
                "artist": m.artist,
                "is_playing": m.is_playing,
            })
        })
        .unwrap_or(Value::Null);

    let marks: serde_json::Map<String, Value> = wm_snap
        .marks
        .iter()
        .map(|(k, &v)| (k.to_string(), json!(v)))
        .collect();
    let scratchpads: serde_json::Map<String, Value> = wm_snap
        .named_scratchpads
        .iter()
        .map(|(k, &(hwnd, visible))| (k.clone(), json!({ "hwnd": hwnd, "visible": visible })))
        .collect();

    let pomodoro = state
        .pomodoro
        .read()
        .map(|p| {
            json!({
                "phase": p.phase.as_str(),
                "running": p.running,
                "remaining_secs": p.remaining_secs,
                "completed": p.completed,
            })
        })
        .unwrap_or(Value::Null);
    let custom_pill = state
        .custom_pill_text
        .read()
        .map(|t| t.clone())
        .unwrap_or_default();

    let (privacy, gpus_json) = state
        .sysinfo
        .read()
        .map(|s| {
            let gpus: Vec<Value> = s
                .gpus
                .iter()
                .map(|g| {
                    json!({
                        "name": g.name,
                        "load_pct": g.load_pct,
                        "vram_used_mb": g.vram_used_bytes / (1024 * 1024),
                        "vram_total_mb": g.vram_total_bytes / (1024 * 1024),
                        "temp_c": g.temp_c,
                    })
                })
                .collect();
            (
                json!({
                    "mic_in_use": s.mic_in_use,
                    "mic_apps": s.mic_apps,
                    "cam_in_use": s.cam_in_use,
                    "cam_apps": s.cam_apps,
                }),
                Value::Array(gpus),
            )
        })
        .unwrap_or((Value::Null, Value::Array(Vec::new())));

    let bt_devices_json = state
        .control
        .read()
        .map(|c| {
            Value::Array(
                c.bt_devices
                    .iter()
                    .map(|d| {
                        json!({
                            "name": d.name,
                            "battery": d.battery,
                            "low": d.is_low_battery(),
                        })
                    })
                    .collect(),
            )
        })
        .unwrap_or_else(|_| Value::Array(Vec::new()));

    let cfg = state.config_snapshot();
    let mut out = json!({
        "ok": true,
        "version": env!("CARGO_PKG_VERSION"),
        "try_mode": state.is_try_mode(),
        "bar_position": cfg.bar_position,
        "bar_autohide": cfg.bar_autohide,
        "bar_autohide_mode": cfg.bar_autohide_mode,
        "bar_middle_click": cfg.bar_middle_click,
        "context_rules": {
            "battery_calm": cfg.context_rules.battery_calm,
            "pause_on_fullscreen": cfg.context_rules.pause_on_fullscreen,
            "calm_active": crate::surface::calm_motion_override(),
            "fullscreen_paused": state.is_fullscreen_paused(),
        },
        "pinned_apps_count": cfg.pinned_apps.len(),
        "workspace_alt_tab": cfg.wm.workspace_alt_tab,
        "clipboard_win_v": cfg.clipboard_win_v,
        "bar_hover_preview": cfg.bar_hover_preview,
        "privacy": privacy,
        "gpus": gpus_json,
        "bluetooth_devices": bt_devices_json,
        "theme": cfg.theme,
        "glass_variant": cfg.glass_variant,
        "glass_appearance": cfg.glass_appearance,
        "focused_monitor": focused_mon,
        "focused_workspace": focused_ws,
        "focused_hwnd": focused_hwnd,
        "on_desk": wm_snap.on_desk,
        "paused": wm_snap.paused,
        "tiling_direction": wm_snap.tiling_direction,
        "monitors": monitors,
        "marks": marks,
        "scratchpads": scratchpads,
        "audio": audio,
        "media": media,
        "pomodoro": pomodoro,
        "custom_pill": custom_pill,
    });
    if let Some(info) = inspect {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("inspect".into(), json!(info));
        }
    }
    out
}

fn persist_ipc_config_key(state: &AppState, key_path: &[&str], value: serde_json::Value) {
    let ipc = state.ipc_hwnd.load(Ordering::Acquire) as usize;
    if ipc == 0 || state.is_try_mode() {
        return;
    }
    let path = crate::core::config::Config::config_path();
    if crate::core::config::Config::patch_file(&path, key_path, value).is_ok() {
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                windows::Win32::Foundation::HWND(ipc as _),
                crate::core::state::WM_RELOAD_CONFIG,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            );
        }
    }
}

pub fn dispatch_cmd_text(
    raw: &str,
    state: &AppState,
    wm: &WmSender,
    audio: &AudioSender,
    actions: &ActionSender,
) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return json!({ "ok": false, "error": "empty command" });
    }
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens[0].eq_ignore_ascii_case("inspect") {
        let hwnd = state.wm.read().ok().and_then(|g| g.focused_window_handle());
        let info = hwnd.and_then(inspect_window);
        return json!({ "ok": true, "inspect": info });
    }
    if tokens[0].eq_ignore_ascii_case("diagnostics") {
        let report = crate::core::diagnostics::collect_diagnostics(state);
        return json!({ "ok": true, "diagnostics": report });
    }
    if tokens[0].eq_ignore_ascii_case("autohide-mode") && tokens.len() == 2 {
        let mode = match tokens[1].to_ascii_lowercase().as_str() {
            "always" => "always",
            "dodge" => "dodge",
            _ => {
                return json!({ "ok": false, "error": "invalid autohide-mode (expected always|dodge)" });
            }
        };
        if let Ok(mut cfg) = state.config.write() {
            cfg.bar_autohide_mode = mode.into();
        }
        persist_ipc_config_key(
            state,
            &["bar_autohide_mode"],
            serde_json::Value::String(mode.into()),
        );
        state.notify(DIRTY_WM | DIRTY_SYSSTATE);
        return json!({ "ok": true, "bar_autohide_mode": mode });
    }
    if tokens[0].eq_ignore_ascii_case("pomodoro-toggle") {
        let work_mins = state.config_snapshot().pomodoro.work_mins;
        let snap = state.pomodoro.write().ok().map(|mut p| {
            p.toggle(work_mins);
            (p.phase.as_str(), p.running, p.remaining_secs)
        });
        state.notify(DIRTY_SYSSTATE);
        return match snap {
            Some((phase, running, remaining_secs)) => json!({
                "ok": true, "phase": phase, "running": running, "remaining_secs": remaining_secs
            }),
            None => json!({ "ok": false, "error": "pomodoro lock poisoned" }),
        };
    }
    if tokens[0].eq_ignore_ascii_case("pomodoro-reset") {
        if let Ok(mut p) = state.pomodoro.write() {
            p.reset();
        }
        state.notify(DIRTY_SYSSTATE);
        return json!({ "ok": true, "phase": "idle", "running": false });
    }
    if tokens[0].eq_ignore_ascii_case("theme") && tokens.len() == 2 {
        let preset_enum = crate::core::theme::apply_preset(tokens[1]);
        let preset = preset_enum.as_str().to_string();
        if let Ok(mut cfg) = state.config.write() {
            cfg.theme = preset.clone();
        }
        persist_ipc_config_key(state, &["theme"], serde_json::Value::String(preset.clone()));
        match preset_enum {
            crate::core::theme::ThemePreset::Wallpaper => {
                actions.send(SysAction::ApplyWallpaperTheme(None));
            }
            crate::core::theme::ThemePreset::LiquidGlass => {
                actions.send(SysAction::RefreshGlassBackdrop(None));
                state.notify(
                    DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | crate::core::state::DIRTY_THEME,
                );
            }
            _ => {
                state.notify(
                    DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | crate::core::state::DIRTY_THEME,
                );
            }
        }
        return json!({ "ok": true, "theme": preset });
    }
    if tokens[0].eq_ignore_ascii_case("glass-variant") && tokens.len() == 2 {
        let Some(variant) = crate::core::theme::GlassVariant::parse_strict(tokens[1]) else {
            return json!({ "ok": false, "error": "invalid glass-variant (expected regular|clear|tinted)" });
        };
        crate::core::theme::set_glass_variant(variant);
        if let Ok(mut cfg) = state.config.write() {
            cfg.glass_variant = variant.as_str().to_string();
        }
        persist_ipc_config_key(
            state,
            &["glass_variant"],
            serde_json::Value::String(variant.as_str().to_string()),
        );
        state.notify(DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | crate::core::state::DIRTY_THEME);
        return json!({ "ok": true, "glass_variant": variant.as_str() });
    }
    if tokens[0].eq_ignore_ascii_case("glass-appearance") && tokens.len() == 2 {
        let Some(appearance) = crate::core::theme::GlassAppearance::parse_strict(tokens[1]) else {
            return json!({ "ok": false, "error": "invalid glass-appearance (expected auto|light|dark)" });
        };
        crate::core::theme::set_glass_appearance(appearance);
        if let Ok(mut cfg) = state.config.write() {
            cfg.glass_appearance = appearance.as_str().to_string();
        }
        persist_ipc_config_key(
            state,
            &["glass_appearance"],
            serde_json::Value::String(appearance.as_str().to_string()),
        );
        state.notify(DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | crate::core::state::DIRTY_THEME);
        return json!({ "ok": true, "glass_appearance": appearance.as_str() });
    }
    if tokens[0].eq_ignore_ascii_case("volume") && tokens.len() == 2 {
        let target = state.audio.read().ok().and_then(|a| {
            a.default_playback()
                .map(|d| (d.id.clone(), d.volume, d.is_muted))
        });
        let Some((id, cur_vol, cur_muted)) = target else {
            return json!({ "ok": false, "error": "no default playback device" });
        };
        if tokens[1].eq_ignore_ascii_case("mute") {
            let next = !cur_muted;
            audio.set_mute(id, next);
            return json!({ "ok": true, "muted": next });
        }
        let arg = tokens[1].strip_suffix('%').unwrap_or(tokens[1]);
        let next_vol = if arg.starts_with('+') || arg.starts_with('-') {
            match arg.parse::<i16>() {
                Ok(delta) => (cur_vol as i16).saturating_add(delta).clamp(0, 100) as u8,
                Err(_) => return json!({ "ok": false, "error": "invalid volume delta" }),
            }
        } else {
            match arg.parse::<u8>() {
                Ok(v) => v.min(100),
                Err(_) => return json!({ "ok": false, "error": "invalid volume value" }),
            }
        };
        audio.set_volume(id, next_vol);
        return json!({ "ok": true, "volume": next_vol });
    }

    match WmCommand::parse(trimmed) {
        Some(cmd) => {
            wm.send_cmd(cmd);
            json!({ "ok": true, "command": trimmed })
        }
        None => json!({ "ok": false, "error": format!("unknown command: {trimmed}") }),
    }
}

pub struct IpcServerHandle {
    stop: Arc<AtomicBool>,
    pipe_name: String,
}

impl IpcServerHandle {
    pub fn stop(&self) {
        if self.stop.swap(true, Ordering::AcqRel) {
            return;
        }
        // Wake blocking `ConnectNamedPipe` by opening and immediately closing a client handle.
        let wide = wide_null(&self.pipe_name);
        let open_wake = || unsafe {
            CreateFileW(
                PCWSTR(wide.as_ptr()),
                GENERIC_READ.0 | GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                HANDLE::default(),
            )
        };
        let handle = match open_wake() {
            Ok(h) => Some(h),
            Err(_) if unsafe { GetLastError() } == ERROR_PIPE_BUSY => {
                if unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), 50).as_bool() } {
                    open_wake().ok()
                } else {
                    None
                }
            }
            Err(_) => None,
        };
        if let Some(h) = handle {
            if h != INVALID_HANDLE_VALUE && !h.is_invalid() {
                unsafe {
                    let _ = CloseHandle(h);
                }
            }
        }
    }
}

impl Drop for IpcServerHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

pub fn spawn(
    state: Arc<AppState>,
    wm: WmSender,
    audio: AudioSender,
    actions: ActionSender,
) -> IpcServerHandle {
    spawn_on_pipe(PIPE_NAME.to_string(), state, wm, audio, actions)
}

pub fn spawn_on_pipe(
    pipe_name: String,
    state: Arc<AppState>,
    wm: WmSender,
    audio: AudioSender,
    actions: ActionSender,
) -> IpcServerHandle {
    let stop = Arc::new(AtomicBool::new(false));
    let stop_flag = stop.clone();
    let name_for_thread = pipe_name.clone();

    let _ = thread::Builder::new()
        .name("frostbar-ipc-pipe".into())
        .spawn(move || {
            let wide = wide_null(&name_for_thread);
            let mut pipe = INVALID_HANDLE_VALUE;
            while !stop_flag.load(Ordering::Acquire) {
                if pipe == INVALID_HANDLE_VALUE || pipe.is_invalid() {
                    pipe = create_pipe_instance(&wide);
                    if pipe == INVALID_HANDLE_VALUE || pipe.is_invalid() {
                        thread::sleep(Duration::from_millis(100));
                        continue;
                    }
                }

                let connected = unsafe {
                    ConnectNamedPipe(pipe, None).is_ok() || GetLastError() == ERROR_PIPE_CONNECTED
                };
                if stop_flag.load(Ordering::Acquire) {
                    break;
                }
                if connected {
                    let req_bytes = read_pipe_line(pipe, MAX_IPC_REQUEST_BYTES + 1);
                    let resp = match parse_request(&req_bytes) {
                        Ok(IpcRequest::Cmd { command }) => {
                            dispatch_cmd_text(&command, &state, &wm, &audio, &actions)
                        }
                        Ok(IpcRequest::Query { inspect }) => {
                            let info = if inspect {
                                state
                                    .wm
                                    .read()
                                    .ok()
                                    .and_then(|g| g.focused_window_handle())
                                    .and_then(inspect_window)
                            } else {
                                None
                            };
                            build_query_snapshot(&state, info)
                        }
                        Err(err) => json!({ "ok": false, "error": err }),
                    };
                    let mut out = serde_json::to_vec(&resp)
                        .unwrap_or_else(|_| br#"{"ok":false,"error":"serialize failed"}"#.to_vec());
                    out.push(b'\n');
                    write_all_pipe(pipe, &out);
                    unsafe {
                        let _ = FlushFileBuffers(pipe);
                    }
                }
                // Reuse the pipe handle so the kernel object never disappears between requests.
                if unsafe { DisconnectNamedPipe(pipe).is_err() } {
                    let replacement = create_pipe_instance(&wide);
                    unsafe {
                        let _ = CloseHandle(pipe);
                    }
                    pipe = replacement;
                }
            }
            if pipe != INVALID_HANDLE_VALUE && !pipe.is_invalid() {
                unsafe {
                    let _ = DisconnectNamedPipe(pipe);
                    let _ = CloseHandle(pipe);
                }
            }
        });

    IpcServerHandle { stop, pipe_name }
}

fn create_pipe_instance(wide: &[u16]) -> HANDLE {
    unsafe {
        CreateNamedPipeW(
            PCWSTR(wide.as_ptr()),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            65536,
            65536,
            IPC_CLIENT_TIMEOUT_MS,
            None,
        )
    }
}

pub fn send_request(req: &IpcRequest) -> Result<String, String> {
    send_request_on_pipe(PIPE_NAME, req, IPC_CLIENT_TIMEOUT_MS)
}

pub fn send_request_on_pipe(
    pipe_name: &str,
    req: &IpcRequest,
    timeout_ms: u32,
) -> Result<String, String> {
    let wide = wide_null(pipe_name);
    let open = || unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            HANDLE::default(),
        )
    };

    let start = Instant::now();
    let busy_deadline = start + Duration::from_millis(timeout_ms as u64);
    let not_found_deadline =
        start + Duration::from_millis((timeout_ms as u64).min(IPC_OPEN_RETRY_BUDGET_MS));
    let step = Duration::from_millis(IPC_OPEN_RETRY_STEP_MS);

    let handle = loop {
        match open() {
            Ok(h) if h != INVALID_HANDLE_VALUE && !h.is_invalid() => break h,
            _ => {
                let err = unsafe { GetLastError() };
                if err == ERROR_PIPE_BUSY {
                    let now = Instant::now();
                    if now >= busy_deadline {
                        return Err(format!("frostbar IPC pipe unavailable ({pipe_name})"));
                    }
                    let rem_ms =
                        (busy_deadline - now).as_millis().clamp(1, u32::MAX as u128) as u32;
                    if unsafe { WaitNamedPipeW(PCWSTR(wide.as_ptr()), rem_ms).as_bool() } {
                        continue;
                    }
                    let wait_err = unsafe { GetLastError() };
                    let now = Instant::now();
                    if wait_err == ERROR_FILE_NOT_FOUND && now < not_found_deadline {
                        thread::sleep((not_found_deadline - now).min(step));
                        continue;
                    }
                    return Err(format!("frostbar IPC pipe unavailable ({pipe_name})"));
                } else if err == ERROR_FILE_NOT_FOUND {
                    let now = Instant::now();
                    if now >= not_found_deadline {
                        return Err(format!("frostbar IPC pipe unavailable ({pipe_name})"));
                    }
                    thread::sleep((not_found_deadline - now).min(step));
                } else {
                    return Err(format!("frostbar IPC pipe unavailable ({pipe_name})"));
                }
            }
        }
    };

    let mut payload = serde_json::to_vec(req).map_err(|e| format!("encode request: {e}"))?;
    payload.push(b'\n');
    let write_ok = write_all_pipe(handle, &payload);
    let resp_bytes = if write_ok {
        read_pipe_until_eof(handle, MAX_IPC_RESPONSE_BYTES)
    } else {
        Vec::new()
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !write_ok {
        return Err("failed to write IPC request".into());
    }
    let text = String::from_utf8(resp_bytes)
        .map_err(|_| "invalid utf-8 response".to_string())?
        .trim()
        .to_string();
    if text.is_empty() {
        Err("empty IPC response".into())
    } else {
        Ok(text)
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn write_all_pipe(h: HANDLE, bytes: &[u8]) -> bool {
    let mut off = 0usize;
    while off < bytes.len() {
        let mut written = 0u32;
        let ok = unsafe { WriteFile(h, Some(&bytes[off..]), Some(&mut written as *mut u32), None) };
        if ok.is_err() || written == 0 {
            return false;
        }
        off += written as usize;
    }
    true
}

fn read_pipe_line(h: HANDLE, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    while out.len() < max_bytes {
        let want = (max_bytes - out.len()).min(chunk.len());
        let mut read = 0u32;
        let ok = unsafe {
            ReadFile(
                h,
                Some(&mut chunk[..want]),
                Some(&mut read as *mut u32),
                None,
            )
        };
        if ok.is_err() {
            let err = unsafe { GetLastError() };
            if err == ERROR_BROKEN_PIPE {
                break;
            }
            break;
        }
        if read == 0 {
            break;
        }
        let slice = &chunk[..read as usize];
        out.extend_from_slice(slice);
        if slice.contains(&b'\n') {
            break;
        }
    }
    out
}

fn read_pipe_until_eof(h: HANDLE, max_bytes: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut chunk = [0u8; 4096];
    while out.len() < max_bytes {
        let want = (max_bytes - out.len()).min(chunk.len());
        let mut read = 0u32;
        let ok = unsafe {
            ReadFile(
                h,
                Some(&mut chunk[..want]),
                Some(&mut read as *mut u32),
                None,
            )
        };
        if ok.is_err() || read == 0 {
            break;
        }
        out.extend_from_slice(&chunk[..read as usize]);
        if out.last() == Some(&b'\n') {
            break;
        }
    }
    out
}
