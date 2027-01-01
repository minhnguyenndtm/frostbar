mod brightness;
mod power;
mod registry;
mod wallpaper;

pub use power::{format_colorref_hex, format_colorref_rgb, next_power_plan_guid, CLR_INVALID};

#[cfg(test)]
mod tests;

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::Power::{
    SetSuspendState, SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED,
    ES_SYSTEM_REQUIRED,
};
use windows::Win32::System::Wmi::IWbemServices;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};

use crate::core::i18n::{format_wp_applied, strings};
use crate::core::state::{
    AppState, ClipboardImage, ClipboardKind, ControlState, DIRTY_BORDERS, DIRTY_CLIPBOARD,
    DIRTY_SYSSTATE, DIRTY_THEME, DIRTY_WM, MAX_CLIPBOARD_CHARS,
};

pub(super) const CREATE_NO_WINDOW: u32 = 0x08000000;

static CUSTOM_PILL_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Reads the configured custom bar pill source (`file_path` capped at 1 KiB, else `cmd /C`).
/// Only updates state and notifies `DIRTY_SYSSTATE` when the sanitized text changes.
pub fn spawn_custom_pill_refresh(state: Arc<AppState>, cfg: crate::core::config::CustomPillConfig) {
    use std::sync::atomic::Ordering;
    if !cfg.enabled || (cfg.file_path.is_empty() && cfg.command.is_empty()) {
        return;
    }
    if CUSTOM_PILL_BUSY
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return;
    }
    struct CustomPillGuard;
    impl Drop for CustomPillGuard {
        fn drop(&mut self) {
            CUSTOM_PILL_BUSY.store(false, Ordering::Release);
        }
    }
    let spawned = thread::Builder::new()
        .name("custom-pill".into())
        .spawn(move || {
            let _guard = CustomPillGuard;
            let raw = if !cfg.file_path.is_empty() {
                use std::io::Read;
                std::fs::File::open(&cfg.file_path)
                    .ok()
                    .and_then(|f| {
                        let mut buf = Vec::with_capacity(1024);
                        f.take(1024).read_to_end(&mut buf).ok()?;
                        Some(String::from_utf8_lossy(&buf).into_owned())
                    })
                    .unwrap_or_default()
            } else {
                Command::new("cmd")
                    .args(["/C", &cfg.command])
                    .creation_flags(CREATE_NO_WINDOW)
                    .output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                    .unwrap_or_default()
            };
            let next = crate::core::state::sanitize_custom_pill_text(&raw);
            let changed = state.custom_pill_text.write().ok().is_some_and(|mut cur| {
                if *cur != next {
                    *cur = next;
                    true
                } else {
                    false
                }
            });
            if changed {
                state.notify(DIRTY_SYSSTATE);
            }
        });
    if spawned.is_err() {
        CUSTOM_PILL_BUSY.store(false, Ordering::Release);
    }
}

pub enum ClipboardWritePayload {
    Text(String),
    Files(Vec<String>),
    Image(Arc<ClipboardImage>),
}

pub enum SysAction {
    RefreshState,
    ToggleBluetooth,
    ToggleDnd,
    ToggleTheme,
    ToggleCaffeine,
    SetBrightness(u8),
    SetPowerPlan(String),
    Screenshot,
    Notifications,
    Settings,
    OpenPrivacySettings {
        camera: bool,
    },
    SwitchWindows,
    Lock,
    Sleep,
    Restart,
    Shutdown,
    CloseWindow(isize),
    SetWallpaper(PathBuf),
    ApplyWallpaperTheme(Option<PathBuf>),
    RefreshGlassBackdrop(Option<PathBuf>),
    CopyText(String),
    CopyFiles(Vec<String>),
    CopyImage(Arc<ClipboardImage>),
    PasteClipboard {
        payload: ClipboardWritePayload,
        target_hwnd: Option<isize>,
    },
    IngestClipboardUpdate {
        expected_seq: u32,
    },
    PickColorAtCursor {
        rgb_format: bool,
    },
    LaunchPath(PathBuf),
    OpenTarget {
        target: String,
        as_admin: bool,
    },
    ShellExecAdmin(String),
    RevealInExplorer(PathBuf),
    EmptyRecycleBin,
    SavePaletteFrecency(crate::core::palette::PaletteFrecency),
}

#[derive(Clone)]
pub struct ActionSender {
    tx: mpsc::Sender<SysAction>,
}

impl ActionSender {
    pub fn send(&self, action: SysAction) {
        let _ = self.tx.send(action);
    }

    #[doc(hidden)]
    pub fn channel_for_test() -> (Self, mpsc::Receiver<SysAction>) {
        let (tx, rx) = mpsc::channel();
        (Self { tx }, rx)
    }
}

pub fn spawn(state: Arc<AppState>) -> ActionSender {
    let (tx, rx) = mpsc::channel::<SysAction>();
    let tx_init = tx.clone();
    thread::Builder::new()
        .name("actions".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wmi = brightness::init_wmi();

            // Initial state load
            refresh_control_state(&state, &wmi);
            let cfg_snap = state.config_snapshot();
            crate::core::theme::set_glass_variant(crate::core::theme::GlassVariant::parse(
                &cfg_snap.glass_variant,
            ));
            crate::core::theme::set_glass_appearance(crate::core::theme::GlassAppearance::parse(
                &cfg_snap.glass_appearance,
            ));
            let t = cfg_snap.theme;
            if t == "wallpaper" {
                apply_wallpaper_palette(&state, None);
            } else {
                let preset = crate::core::theme::apply_preset(&t);
                if preset.uses_glass() {
                    refresh_glass_backdrop(&state, None);
                }
            }

            while let Ok(action) = rx.recv() {
                match action {
                    SysAction::RefreshState => refresh_control_state(&state, &wmi),
                    SysAction::ToggleBluetooth => {
                        let s = strings(state.lang());
                        match registry::toggle_bluetooth(s.toast_bt_missing) {
                            Ok(on) => {
                                if let Ok(mut c) = state.control.write() {
                                    c.bluetooth = Some(on);
                                    if !on {
                                        c.bt_devices.clear();
                                    }
                                }
                                state.notify(DIRTY_SYSSTATE);
                                state.set_toast(
                                    if on { s.toast_bt_on } else { s.toast_bt_off },
                                    false,
                                    2000,
                                );
                            }
                            Err(e) => {
                                state.set_toast(format!("{}: {e}", s.toast_bt_err), true, 2500)
                            }
                        }
                    }
                    SysAction::ToggleDnd => {
                        let s = strings(state.lang());
                        let on = registry::toggle_dnd();
                        if let Ok(mut c) = state.control.write() {
                            c.dnd = on;
                        }
                        state.notify(DIRTY_SYSSTATE);
                        state.set_toast(
                            if on { s.toast_dnd_on } else { s.toast_dnd_off },
                            false,
                            2000,
                        );
                    }
                    SysAction::ToggleTheme => {
                        let s = strings(state.lang());
                        let dark = registry::toggle_theme();
                        if let Ok(mut c) = state.control.write() {
                            c.dark_mode = dark;
                        }
                        state.notify(DIRTY_SYSSTATE);
                        state.set_toast(s.toast_theme, false, 2000);
                    }
                    SysAction::ToggleCaffeine => {
                        // SetThreadExecutionState is per-thread; this actions thread lives for the app lifetime.
                        let s = strings(state.lang());
                        let cur = state.control.read().map(|c| c.caffeine).unwrap_or(false);
                        let on = !cur;
                        let flags = if on {
                            ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED
                        } else {
                            ES_CONTINUOUS
                        };
                        let prev = SetThreadExecutionState(flags);
                        if prev.0 == 0 {
                            state.set_toast(s.toast_caffeine_err, true, 2500);
                        } else {
                            if let Ok(mut c) = state.control.write() {
                                c.caffeine = on;
                            }
                            state.notify(DIRTY_SYSSTATE);
                            state.set_toast(
                                if on {
                                    s.toast_caffeine_on
                                } else {
                                    s.toast_caffeine_off
                                },
                                false,
                                2000,
                            );
                        }
                    }
                    SysAction::SetBrightness(val) => {
                        let v = val.min(100);
                        if brightness::set_brightness_wmi(&wmi, v) {
                            if let Ok(mut c) = state.control.write() {
                                c.brightness = Some(v);
                            }
                            state.notify(DIRTY_SYSSTATE);
                        }
                    }
                    SysAction::SetPowerPlan(guid_str) => {
                        if power::set_power_plan(&guid_str) {
                            let plans = power::read_power_plans();
                            let name = plans
                                .iter()
                                .find(|p| p.active)
                                .map(|p| p.name.clone())
                                .unwrap_or_default();
                            if let Ok(mut c) = state.control.write() {
                                c.power_plans = plans;
                            }
                            state.notify(DIRTY_SYSSTATE);
                            state.set_toast(format!("Power: {name}"), false, 2000);
                        }
                    }
                    SysAction::Screenshot => power::shell_open("ms-screenclip:"),
                    SysAction::Notifications => power::send_win_a(),
                    SysAction::Settings => power::shell_open("ms-settings:"),
                    SysAction::OpenPrivacySettings { camera } => power::shell_open(if camera {
                        "ms-settings:privacy-webcam"
                    } else {
                        "ms-settings:privacy-microphone"
                    }),
                    SysAction::SwitchWindows => power::switch_to_windows_mode(),
                    SysAction::Lock => power::lock_workstation(),
                    SysAction::Sleep => {
                        let _ = SetSuspendState(false, false, false);
                    }
                    SysAction::Restart => {
                        let _ = Command::new("shutdown.exe")
                            .args(["/r", "/t", "0"])
                            .creation_flags(CREATE_NO_WINDOW)
                            .spawn();
                    }
                    SysAction::Shutdown => {
                        let _ = Command::new("shutdown.exe")
                            .args(["/s", "/t", "0"])
                            .creation_flags(CREATE_NO_WINDOW)
                            .spawn();
                    }
                    SysAction::CloseWindow(hwnd) => {
                        if hwnd != 0 {
                            let _ = PostMessageW(HWND(hwnd as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                        }
                    }
                    SysAction::SetWallpaper(path) => {
                        let lang = state.lang();
                        match wallpaper::apply_wallpaper(&path, lang) {
                            Ok(name) => {
                                state.set_toast(format_wp_applied(lang, &name), false, 2200);
                                match crate::core::theme::ThemePreset::parse(
                                    &state.config_snapshot().theme,
                                ) {
                                    crate::core::theme::ThemePreset::Wallpaper => {
                                        apply_wallpaper_palette(&state, Some(&path));
                                    }
                                    p if p.uses_glass() => {
                                        refresh_glass_backdrop(&state, Some(&path));
                                    }
                                    _ => {}
                                }
                            }
                            Err(e) => state.set_toast(e, true, 2800),
                        }
                    }
                    SysAction::ApplyWallpaperTheme(opt_path) => {
                        if !apply_wallpaper_palette(&state, opt_path.as_deref()) {
                            crate::core::theme::apply_preset("frost");
                            state.notify(DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | DIRTY_THEME);
                        }
                    }
                    SysAction::RefreshGlassBackdrop(opt_path) => {
                        refresh_glass_backdrop(&state, opt_path.as_deref());
                    }
                    SysAction::CopyText(text) => {
                        if power::copy_text_to_clipboard(&text, Some(&state)) {
                            let s = strings(state.lang());
                            state.set_toast(s.toast_copied, false, 1800);
                        }
                    }
                    SysAction::CopyFiles(paths) => {
                        if power::copy_files_to_clipboard(&paths, Some(&state)) {
                            let s = strings(state.lang());
                            state.set_toast(s.toast_copied, false, 1800);
                        }
                    }
                    SysAction::CopyImage(img) => {
                        if power::copy_image_to_clipboard(&img, Some(&state)) {
                            let s = strings(state.lang());
                            state.set_toast(s.toast_copied, false, 1800);
                        }
                    }
                    SysAction::PasteClipboard {
                        payload,
                        target_hwnd,
                    } => {
                        let copied = match payload {
                            ClipboardWritePayload::Text(text) => {
                                power::copy_text_to_clipboard(&text, Some(&state))
                            }
                            ClipboardWritePayload::Files(paths) => {
                                power::copy_files_to_clipboard(&paths, Some(&state))
                            }
                            ClipboardWritePayload::Image(img) => {
                                power::copy_image_to_clipboard(&img, Some(&state))
                            }
                        };
                        if !copied {
                            continue;
                        }
                        let pasted = target_hwnd.is_some_and(power::paste_into_window);
                        if !pasted {
                            let s = strings(state.lang());
                            state.set_toast(s.toast_copied, false, 1600);
                        }
                    }
                    SysAction::IngestClipboardUpdate { expected_seq } => {
                        let cur_seq =
                            windows::Win32::System::DataExchange::GetClipboardSequenceNumber();
                        if expected_seq != 0 && cur_seq != expected_seq {
                            continue;
                        }
                        if !state.config_snapshot().clipboard_history {
                            continue;
                        }
                        let Some(payload) = power::read_clipboard_payload_if_allowed(
                            HWND::default(),
                            MAX_CLIPBOARD_CHARS,
                        ) else {
                            continue;
                        };
                        match payload {
                            power::ClipboardPayload::Text(text) => {
                                if state.record_clipboard_entry_kind(text, ClipboardKind::Text) {
                                    state.notify(DIRTY_CLIPBOARD);
                                }
                            }
                            power::ClipboardPayload::Files(paths) => {
                                if state.record_clipboard_entry_kind(paths, ClipboardKind::Files) {
                                    state.notify(DIRTY_CLIPBOARD);
                                }
                            }
                            power::ClipboardPayload::ImagePng(data) => {
                                if let Some(img) = power::build_clipboard_image_from_png(data) {
                                    let _ = state.record_clipboard_image(Arc::new(img));
                                }
                            }
                            power::ClipboardPayload::ImageDib(data) => {
                                if let Some(img) = power::build_clipboard_image_from_dib(&data) {
                                    let _ = state.record_clipboard_image(Arc::new(img));
                                }
                            }
                        }
                    }
                    SysAction::PickColorAtCursor { rgb_format } => {
                        let lang = state.lang();
                        let formatted = power::sample_color_at_cursor().and_then(|cr| {
                            if rgb_format {
                                power::format_colorref_rgb(cr)
                            } else {
                                power::format_colorref_hex(cr)
                            }
                        });
                        match formatted {
                            Some(text) if power::copy_text_to_clipboard(&text, None) => {
                                state.set_toast(
                                    crate::core::i18n::format_color_picked(lang, &text),
                                    false,
                                    2200,
                                );
                            }
                            _ => {
                                state.set_toast(strings(lang).toast_color_err, true, 2200);
                            }
                        }
                    }
                    SysAction::LaunchPath(path) => {
                        power::shell_open(&path.to_string_lossy());
                    }
                    SysAction::OpenTarget { target, as_admin } => {
                        power::shell_open_verb(&target, None, as_admin);
                    }
                    SysAction::ShellExecAdmin(command) => {
                        power::shell_exec_admin(&command);
                    }
                    SysAction::RevealInExplorer(path) => {
                        power::reveal_in_explorer(&path);
                    }
                    SysAction::EmptyRecycleBin => {
                        let lang = state.lang();
                        if power::empty_recycle_bin() {
                            state.set_toast(strings(lang).toast_recycle_emptied, false, 2000);
                        }
                    }
                    SysAction::SavePaletteFrecency(snapshot) => {
                        snapshot.save_default();
                    }
                }
            }
            CoUninitialize();
        })
        .expect("spawn actions thread");
    ActionSender { tx: tx_init }
}

pub(super) fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn apply_wallpaper_palette(state: &AppState, path: Option<&Path>) -> bool {
    let resolved = match path {
        Some(p) => p.to_path_buf(),
        None => match wallpaper::current_desktop_wallpaper() {
            Some(p) => p,
            None => return false,
        },
    };
    let Some((primary, secondary, bg_tint)) =
        crate::services::wallpapers::extract_wallpaper_colors(&resolved)
    else {
        return false;
    };
    crate::core::theme::set_active(crate::core::theme::ThemePalette::from_wallpaper_rgb(
        primary, secondary, bg_tint,
    ));
    state.notify(DIRTY_WM | DIRTY_SYSSTATE | DIRTY_BORDERS | DIRTY_THEME);
    true
}

fn refresh_glass_backdrop(state: &AppState, path: Option<&Path>) {
    let resolved = match path {
        Some(p) => Some(p.to_path_buf()),
        None => wallpaper::current_desktop_wallpaper(),
    };
    let built = resolved
        .as_deref()
        .and_then(crate::services::wallpapers::build_blurred_backdrop);
    match built {
        Some(b) => {
            crate::core::theme::set_glass_backdrop_bands(
                b.width,
                b.height,
                b.bgra,
                b.top_luma,
                b.bottom_luma,
                b.avg_luma,
            );
        }
        None => {
            crate::core::theme::clear_glass_backdrop();
        }
    }
    state.notify(DIRTY_THEME);
}

fn refresh_control_state(state: &AppState, wmi: &Option<IWbemServices>) {
    let (caffeine, bt_devices) = state
        .control
        .read()
        .map(|c| (c.caffeine, c.bt_devices.clone()))
        .unwrap_or((false, Vec::new()));
    let bluetooth = registry::read_bluetooth().ok().flatten();
    let bt_devices = if bluetooth == Some(true) {
        bt_devices
    } else {
        Vec::new()
    };
    let next = ControlState {
        brightness: brightness::get_brightness_wmi(wmi),
        dark_mode: registry::read_dark_mode(),
        dnd: registry::read_dnd(),
        bluetooth,
        bt_devices,
        power_plans: power::read_power_plans(),
        caffeine,
    };
    if let Ok(mut c) = state.control.write() {
        *c = next;
    }
    state.notify(DIRTY_SYSSTATE);
}
