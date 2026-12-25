use windows::core::PCWSTR;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Registry::{
    RegCreateKeyExW, RegGetValueW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
    REG_DWORD, REG_OPTION_NON_VOLATILE, RRF_RT_REG_DWORD,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE,
};

use super::wide_null;

const THEME_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
const NOTIF_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Notifications\\Settings";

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

pub(super) fn read_dark_mode() -> bool {
    read_reg_dword(THEME_KEY, "AppsUseLightTheme").unwrap_or(0) != 1
}

pub(super) fn toggle_theme() -> bool {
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

pub(super) fn read_dnd() -> bool {
    read_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED").unwrap_or(1) == 0
}

pub(super) fn toggle_dnd() -> bool {
    let cur = read_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED").unwrap_or(1);
    let next = if cur == 0 { 1u32 } else { 0u32 };
    write_reg_dword(NOTIF_KEY, "NOC_GLOBAL_SETTING_TOASTS_ENABLED", next);
    next == 0
}

pub(super) fn read_bluetooth() -> windows::core::Result<Option<bool>> {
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

pub(super) fn toggle_bluetooth(missing_msg: &str) -> Result<bool, String> {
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
