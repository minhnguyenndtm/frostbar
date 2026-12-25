use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;

use windows::core::{w, BSTR, GUID, PCWSTR, VARIANT};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::{LocalFree, ERROR_SUCCESS, HLOCAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    SetSuspendState, ACCESS_SCHEME,
};
use windows::Win32::System::Registry::{
    RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_DWORD, REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_INFINITE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SendMessageTimeoutW, SystemParametersInfoW, HWND_BROADCAST, SMTO_ABORTIFHUNG,
    SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER, SW_SHOWNORMAL, WM_CLOSE,
    WM_SETTINGCHANGE,
};

use crate::core::i18n::{format_wp_applied, strings, Lang};
use crate::core::state::{AppState, ControlState, PowerPlan, DIRTY_SYSSTATE};

const CREATE_NO_WINDOW: u32 = 0x08000000;

pub enum SysAction {
    RefreshState,
    ToggleBluetooth,
    ToggleDnd,
    ToggleTheme,
    SetBrightness(u8),
    SetPowerPlan(String),
    Screenshot,
    Notifications,
    Settings,
    SwitchWindows,
    Lock,
    Sleep,
    Restart,
    Shutdown,
    CloseWindow(isize),
    SetWallpaper(PathBuf),
}

#[derive(Clone)]
pub struct ActionSender {
    tx: mpsc::Sender<SysAction>,
}

impl ActionSender {
    pub fn send(&self, action: SysAction) {
        let _ = self.tx.send(action);
    }
}

pub fn spawn(state: Arc<AppState>) -> ActionSender {
    let (tx, rx) = mpsc::channel::<SysAction>();
    let tx_init = tx.clone();
    thread::Builder::new()
        .name("actions".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let wmi = init_wmi();

            // Initial state load
            refresh_control_state(&state, &wmi);

            while let Ok(action) = rx.recv() {
                match action {
                    SysAction::RefreshState => refresh_control_state(&state, &wmi),
                    SysAction::ToggleBluetooth => {
                        let s = strings(state.lang());
                        match toggle_bluetooth(s.toast_bt_missing) {
                            Ok(on) => {
                                if let Ok(mut c) = state.control.write() {
                                    c.bluetooth = Some(on);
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
                        let on = toggle_dnd();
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
                        let dark = toggle_theme();
                        if let Ok(mut c) = state.control.write() {
                            c.dark_mode = dark;
                        }
                        state.notify(DIRTY_SYSSTATE);
                        state.set_toast(s.toast_theme, false, 2000);
                    }
                    SysAction::SetBrightness(val) => {
                        let v = val.min(100);
                        if set_brightness_wmi(&wmi, v) {
                            if let Ok(mut c) = state.control.write() {
                                c.brightness = Some(v);
                            }
                            state.notify(DIRTY_SYSSTATE);
                        }
                    }
                    SysAction::SetPowerPlan(guid_str) => {
                        if set_power_plan(&guid_str) {
                            let plans = read_power_plans();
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
                    SysAction::Screenshot => {
                        shell_open("ms-screenclip:");
                    }
                    SysAction::Notifications => {
                        send_win_a();
                    }
                    SysAction::Settings => {
                        shell_open("ms-settings:");
                    }
                    SysAction::SwitchWindows => {
                        switch_to_windows_mode();
                    }
                    SysAction::Lock => {
                        lock_workstation();
                    }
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
                        match apply_wallpaper(&path, lang) {
                            Ok(name) => {
                                state.set_toast(format_wp_applied(lang, &name), false, 2200)
                            }
                            Err(e) => state.set_toast(e, true, 2800),
                        }
                    }
                }
            }
            CoUninitialize();
        })
        .expect("spawn actions thread");
    ActionSender { tx: tx_init }
}

fn wide_null(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

fn refresh_control_state(state: &AppState, wmi: &Option<IWbemServices>) {
    let next = ControlState {
        brightness: get_brightness_wmi(wmi),
        dark_mode: read_dark_mode(),
        dnd: read_dnd(),
        bluetooth: read_bluetooth().ok().flatten(),
        power_plans: read_power_plans(),
    };
    if let Ok(mut c) = state.control.write() {
        *c = next;
    }
    state.notify(DIRTY_SYSSTATE);
}

fn read_reg_dword(subkey: &str, name: &str) -> Option<u32> {
    let sub_w = wide_null(subkey);
    let name_w = wide_null(name);
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            PCWSTR(name_w.as_ptr()),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    if status == ERROR_SUCCESS {
        Some(val)
    } else {
        None
    }
}

fn write_reg_dword(subkey: &str, name: &str, val: u32) -> bool {
    let sub_w = wide_null(subkey);
    let name_w = wide_null(name);
    let mut hkey = HKEY::default();
    let res = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub_w.as_ptr()),
            0,
            None,
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if res != ERROR_SUCCESS {
        return false;
    }
    let bytes = val.to_le_bytes();
    let set_res =
        unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), 0, REG_DWORD, Some(&bytes)) };
    let _ = unsafe { windows::Win32::System::Registry::RegCloseKey(hkey) };
    set_res == ERROR_SUCCESS
}

const THEME_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const NOTIF_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings";

fn read_dark_mode() -> bool {
    read_reg_dword(THEME_KEY, "AppsUseLightTheme").unwrap_or(0) != 1
}

fn toggle_theme() -> bool {
    let currently_light = read_reg_dword(THEME_KEY, "AppsUseLightTheme").unwrap_or(0) == 1;
    let next_val = if currently_light { 0u32 } else { 1u32 };
    write_reg_dword(THEME_KEY, "AppsUseLightTheme", next_val);
    write_reg_dword(THEME_KEY, "SystemUsesLightTheme", next_val);
    // Non-blocking broadcast off the actions worker thread so slow windows never stall toggles.
    std::thread::spawn(|| {
        let param = wide_null("ImmersiveColorSet");
        let mut result = 0usize;
        unsafe {
            let _ = SendMessageTimeoutW(
                HWND_BROADCAST,
                WM_SETTINGCHANGE,
                WPARAM(0),
                LPARAM(param.as_ptr() as isize),
                SMTO_ABORTIFHUNG,
                300,
                Some(&mut result),
            );
        }
    });
    next_val == 0
}

fn read_dnd() -> bool {
    read_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED").unwrap_or(1) == 0
}

fn toggle_dnd() -> bool {
    let cur = read_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED").unwrap_or(1);
    let next = if cur == 0 { 1u32 } else { 0u32 };
    write_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED", next);
    next == 0
}

fn read_bluetooth() -> windows::core::Result<Option<bool>> {
    let radios = Radio::GetRadiosAsync()?.get()?;
    let count = radios.Size()?;
    for i in 0..count {
        let r = radios.GetAt(i)?;
        if r.Kind()? == RadioKind::Bluetooth {
            return Ok(Some(r.State()? == RadioState::On));
        }
    }
    Ok(None)
}

fn toggle_bluetooth(missing_msg: &str) -> Result<bool, String> {
    let access = Radio::RequestAccessAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    if access != RadioAccessStatus::Allowed {
        return Err(format!("{access:?}"));
    }
    let radios = Radio::GetRadiosAsync()
        .map_err(|e| e.to_string())?
        .get()
        .map_err(|e| e.to_string())?;
    let count = radios.Size().map_err(|e| e.to_string())?;
    for i in 0..count {
        let r = radios.GetAt(i).map_err(|e| e.to_string())?;
        if r.Kind().map_err(|e| e.to_string())? == RadioKind::Bluetooth {
            let cur = r.State().map_err(|e| e.to_string())?;
            let next = if cur == RadioState::On {
                RadioState::Off
            } else {
                RadioState::On
            };
            let res = r
                .SetStateAsync(next)
                .map_err(|e| e.to_string())?
                .get()
                .map_err(|e| e.to_string())?;
            if res != RadioAccessStatus::Allowed {
                return Err(format!("{res:?}"));
            }
            return Ok(next == RadioState::On);
        }
    }
    Err(missing_msg.into())
}

unsafe fn init_wmi() -> Option<IWbemServices> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
    let ns = BSTR::from("ROOT\\WMI");
    let svc = locator
        .ConnectServer(
            &ns,
            &BSTR::default(),
            &BSTR::default(),
            &BSTR::default(),
            0,
            &BSTR::default(),
            None,
        )
        .ok()?;
    let _ = CoSetProxyBlanket(
        &svc,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        PCWSTR::null(),
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    );
    Some(svc)
}

fn get_brightness_wmi(wmi: &Option<IWbemServices>) -> Option<u8> {
    let svc = wmi.as_ref()?;
    unsafe {
        let enum_obj = svc
            .ExecQuery(
                &BSTR::from("WQL"),
                &BSTR::from("SELECT CurrentBrightness FROM WmiMonitorBrightness"),
                WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
                None,
            )
            .ok()?;
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut returned = 0u32;
        if enum_obj
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_err()
            || returned == 0
        {
            return None;
        }
        let obj = objs[0].as_ref()?;
        let mut var = VARIANT::default();
        obj.Get(w!("CurrentBrightness"), 0, &mut var, None, None)
            .ok()?;
        let val = var.to_string().parse::<u32>().ok()?;
        Some(val.min(100) as u8)
    }
}

fn set_brightness_wmi(wmi: &Option<IWbemServices>, val: u8) -> bool {
    let Some(svc) = wmi.as_ref() else {
        return false;
    };
    unsafe {
        let Ok(enum_obj) = svc.ExecQuery(
            &BSTR::from("WQL"),
            &BSTR::from("SELECT __PATH FROM WmiMonitorBrightnessMethods"),
            WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
            None,
        ) else {
            return false;
        };
        let mut objs: [Option<IWbemClassObject>; 1] = [None];
        let mut returned = 0u32;
        if enum_obj
            .Next(WBEM_INFINITE, &mut objs, &mut returned)
            .is_err()
            || returned == 0
        {
            return false;
        }
        let Some(inst) = objs[0].as_ref() else {
            return false;
        };
        let mut path_var = VARIANT::default();
        if inst
            .Get(w!("__PATH"), 0, &mut path_var, None, None)
            .is_err()
        {
            return false;
        }
        let path_bstr = BSTR::from(path_var.to_string());

        let mut class_obj = None;
        if svc
            .GetObject(
                &BSTR::from("WmiMonitorBrightnessMethods"),
                Default::default(),
                None,
                Some(&mut class_obj),
                None,
            )
            .is_err()
        {
            return false;
        }
        let Some(class_obj) = class_obj else {
            return false;
        };
        let mut in_sig = None;
        if class_obj
            .GetMethod(w!("WmiSetBrightness"), 0, &mut in_sig, std::ptr::null_mut())
            .is_err()
        {
            return false;
        }
        let Some(in_sig) = in_sig else {
            return false;
        };
        let Ok(in_params) = in_sig.SpawnInstance(0) else {
            return false;
        };

        let timeout_var = VARIANT::from(1i32);
        let _ = in_params.Put(w!("Timeout"), 0, &timeout_var, 0);

        let bright_var = VARIANT::from(val.min(100));
        let _ = in_params.Put(w!("Brightness"), 0, &bright_var, 0);

        svc.ExecMethod(
            &path_bstr,
            &BSTR::from("WmiSetBrightness"),
            Default::default(),
            None,
            &in_params,
            None,
            None,
        )
        .is_ok()
    }
}

fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

fn parse_guid(s: &str) -> Option<GUID> {
    let clean = s.replace('-', "");
    if clean.len() != 32 {
        return None;
    }
    let data1 = u32::from_str_radix(&clean[0..8], 16).ok()?;
    let data2 = u16::from_str_radix(&clean[8..12], 16).ok()?;
    let data3 = u16::from_str_radix(&clean[12..16], 16).ok()?;
    let mut data4 = [0u8; 8];
    for i in 0..8 {
        data4[i] = u8::from_str_radix(&clean[16 + i * 2..18 + i * 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

fn read_power_plans() -> Vec<PowerPlan> {
    let mut plans = Vec::new();
    unsafe {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        let active_str = if PowerGetActiveScheme(None, &mut active_ptr) == ERROR_SUCCESS
            && !active_ptr.is_null()
        {
            let s = guid_to_string(&*active_ptr);
            let _ = LocalFree(HLOCAL(active_ptr as *mut _));
            s
        } else {
            String::new()
        };

        let mut index = 0u32;
        loop {
            let mut g = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let err = PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut g as *mut GUID as *mut u8),
                &mut size,
            );
            if err != ERROR_SUCCESS {
                break;
            }
            let guid_s = guid_to_string(&g);
            let mut name_size = 0u32;
            let _ = PowerReadFriendlyName(None, Some(&g), None, None, None, &mut name_size);
            let name = if name_size > 0 {
                let mut buf = vec![0u8; name_size as usize];
                if PowerReadFriendlyName(
                    None,
                    Some(&g),
                    None,
                    None,
                    Some(buf.as_mut_ptr()),
                    &mut name_size,
                ) == ERROR_SUCCESS
                {
                    let u16s: Vec<u16> = buf
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&c| c != 0)
                        .collect();
                    String::from_utf16_lossy(&u16s)
                } else {
                    guid_s.clone()
                }
            } else {
                guid_s.clone()
            };
            let active = guid_s.eq_ignore_ascii_case(&active_str);
            plans.push(PowerPlan {
                guid: guid_s,
                name,
                active,
            });
            index += 1;
        }
    }
    plans
}

fn set_power_plan(guid_str: &str) -> bool {
    let Some(g) = parse_guid(guid_str) else {
        return false;
    };
    unsafe { PowerSetActiveScheme(None, Some(&g)) == ERROR_SUCCESS }
}

fn shell_open(target: &str) {
    let target = target.to_string();
    // ShellExecuteW recommends STA (COINIT_APARTMENTTHREADED).
    let _ = thread::Builder::new()
        .name("shell-open".into())
        .spawn(move || {
            let t = wide_null(&target);
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
                let _ = ShellExecuteW(
                    HWND::default(),
                    w!("open"),
                    PCWSTR(t.as_ptr()),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                windows::Win32::System::Com::CoUninitialize();
            }
        });
}

fn send_win_a() {
    let make_key = |vk: u16, flags: u32| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [
        make_key(VK_LWIN.0, 0),
        make_key(0x41, 0), // 'A'
        make_key(0x41, KEYEVENTF_KEYUP.0),
        make_key(VK_LWIN.0, KEYEVENTF_KEYUP.0),
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn lock_workstation() {
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn LockWorkStation() -> i32;
        }
        let _ = LockWorkStation();
    }
}

fn switch_to_windows_mode() {
    let Ok(profile) = std::env::var("USERPROFILE") else {
        return;
    };
    let script = PathBuf::from(&profile)
        .join(".config")
        .join("frostbar")
        .join("switch-mode.ps1");
    if !script.exists() {
        return;
    }
    let _ = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(script)
        .args(["-Mode", "Windows"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn apply_wallpaper(path: &PathBuf, lang: Lang) -> Result<String, String> {
    let s = strings(lang);
    if !path.exists() {
        return Err(s.toast_wp_missing.into());
    }
    let display_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "wallpaper".into());

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let target_path = if ext == "webp" {
        use image::ImageEncoder;
        let file =
            std::fs::File::open(path).map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let dec = image::codecs::webp::WebPDecoder::new(std::io::BufReader::new(file))
            .map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let img = image::DynamicImage::from_decoder(dec)
            .map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("frostbar");
        let _ = std::fs::create_dir_all(&base);
        let out_png = base.join("current-wallpaper.png");
        let rgb = img.to_rgb8();
        let out_file =
            std::fs::File::create(&out_png).map_err(|e| format!("{}: {e}", s.toast_wp_png_err))?;
        image::codecs::png::PngEncoder::new(std::io::BufWriter::new(out_file))
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("{}: {e}", s.toast_wp_png_err))?;
        out_png
    } else {
        path.clone()
    };

    let wide: Vec<u16> = target_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok.is_ok() {
        Ok(display_name)
    } else {
        Err(s.toast_wp_api_err.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wide_null_empty_string_yields_only_terminator() {
        assert_eq!(wide_null(""), vec![0u16]);
    }

    #[test]
    fn wide_null_ascii_matches_utf16_with_terminator() {
        let expected: Vec<u16> = "frostbar"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        assert_eq!(wide_null("frostbar"), expected);
    }

    #[test]
    fn wide_null_vietnamese_unicode_is_utf16_encoded() {
        let s = "Tiếng Việt";
        let got = wide_null(s);
        let expected: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
        assert_eq!(got, expected);
        assert_eq!(got.last(), Some(&0u16));
    }

    #[test]
    fn wide_null_emoji_uses_surrogate_pairs() {
        let s = "🎵";
        let got = wide_null(s);
        // One astral code point -> two UTF-16 code units, plus the terminator.
        assert_eq!(got.len(), 3);
        assert_eq!(got[..2], s.encode_utf16().collect::<Vec<u16>>()[..]);
        assert_eq!(got[2], 0);
    }

    #[test]
    fn wide_null_has_exactly_one_terminator_at_end() {
        let got = wide_null("a\0b");
        // Embedded NUL is preserved as a code unit; only the final element is the appended terminator.
        assert_eq!(got.len(), 4);
        assert_eq!(got[3], 0);
        assert_eq!(got.iter().filter(|&&c| c == 0).count(), 2);
    }

    #[test]
    fn guid_round_trip_preserves_value() {
        let g = GUID::from_values(
            0x12345678,
            0x9abc,
            0xdef0,
            [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef],
        );
        let s = guid_to_string(&g);
        assert_eq!(s, "12345678-9abc-def0-0123-456789abcdef");
        assert_eq!(parse_guid(&s), Some(g));
    }

    #[test]
    fn guid_to_string_pads_with_leading_zeros() {
        let g = GUID::from_values(0x1, 0x2, 0x3, [0, 0, 0, 0, 0, 0, 0, 0xff]);
        assert_eq!(guid_to_string(&g), "00000001-0002-0003-0000-0000000000ff");
    }

    #[test]
    fn parse_guid_accepts_lowercase() {
        let g = parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9").expect("valid GUID");
        assert_eq!(g, GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9));
    }

    #[test]
    fn parse_guid_accepts_uppercase_and_matches_lowercase() {
        let upper = parse_guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9");
        let lower = parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9");
        assert!(upper.is_some());
        assert_eq!(upper, lower);
    }

    #[test]
    fn parse_guid_accepts_unhyphenated_form() {
        let g = parse_guid("870af99c171d4f9eaf0de63df40c2bc9");
        assert_eq!(g, parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9"));
        assert!(g.is_some());
    }

    #[test]
    fn parse_guid_rejects_braced_form() {
        // Braces are not stripped, so the cleaned length is 34 and the input is rejected.
        assert!(parse_guid("{870af99c-171d-4f9e-af0d-e63df40c2bc9}").is_none());
    }

    #[test]
    fn parse_guid_rejects_empty_string() {
        assert!(parse_guid("").is_none());
    }

    #[test]
    fn parse_guid_rejects_short_input() {
        assert!(parse_guid("870af99c-171d-4f9e").is_none());
    }

    #[test]
    fn parse_guid_rejects_too_long_input() {
        assert!(parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9-00").is_none());
    }

    #[test]
    fn parse_guid_rejects_non_hex_characters() {
        assert!(parse_guid("g70af99c-171d-4f9e-af0d-e63df40c2bc9").is_none());
        assert!(parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bcz").is_none());
    }
}
