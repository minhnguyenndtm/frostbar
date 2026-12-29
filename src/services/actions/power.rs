use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, LocalFree, ERROR_SUCCESS, HANDLE, HLOCAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    ACCESS_SCHEME,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_LWIN,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

use super::{wide_null, CREATE_NO_WINDOW};
use crate::core::state::PowerPlan;

pub(super) fn guid_to_string(g: &GUID) -> String {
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

pub(super) fn parse_guid(s: &str) -> Option<GUID> {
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

pub(super) fn read_power_plans() -> Vec<PowerPlan> {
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

pub fn next_power_plan_guid(plans: &[PowerPlan]) -> Option<String> {
    if plans.len() < 2 {
        return None;
    }
    let idx = plans
        .iter()
        .position(|p| p.active)
        .map(|i| (i + 1) % plans.len())
        .unwrap_or(0);
    Some(plans[idx].guid.clone())
}

pub(super) fn set_power_plan(guid_str: &str) -> bool {
    let Some(g) = parse_guid(guid_str) else {
        return false;
    };
    unsafe { PowerSetActiveScheme(None, Some(&g)) == ERROR_SUCCESS }
}

pub(super) fn shell_open(target: &str) {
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

pub const CLR_INVALID: u32 = 0xFFFF_FFFF;

pub fn format_colorref_hex(colorref: u32) -> Option<String> {
    if colorref == CLR_INVALID {
        return None;
    }
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

pub fn format_colorref_rgb(colorref: u32) -> Option<String> {
    if colorref == CLR_INVALID {
        return None;
    }
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    Some(format!("rgb({r}, {g}, {b})"))
}

pub(super) fn sample_color_at_cursor() -> Option<u32> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let cr = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(None, hdc);
        (cr.0 != CLR_INVALID).then_some(cr.0)
    }
}

pub(super) fn copy_text_to_clipboard(text: &str) -> bool {
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && set_unicode_text_locked(text);
        let _ = CloseClipboard();
        ok
    }
}

/// Serializes `paths` into a Win32 `DROPFILES` (20-byte header + UTF-16 double-NUL payload).
pub(super) fn build_dropfiles_bytes(paths: &[String]) -> Option<Vec<u8>> {
    let valid: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if valid.is_empty() {
        return None;
    }
    let mut out =
        Vec::with_capacity(20 + valid.iter().map(|s| (s.len() + 1) * 2).sum::<usize>() + 2);
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.x
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.y
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide = TRUE
    for p in valid {
        for u in p.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    Some(out)
}

pub(super) fn copy_files_to_clipboard(paths: &[String]) -> bool {
    let Some(drop_bytes) = build_dropfiles_bytes(paths) else {
        return false;
    };
    let text_fallback = paths
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\r\n");
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = if EmptyClipboard().is_ok() {
            let hdrop_ok = set_raw_clipboard_locked(15, &drop_bytes);
            let _ = set_unicode_text_locked(&text_fallback);
            hdrop_ok
        } else {
            false
        };
        let _ = CloseClipboard();
        ok
    }
}

unsafe fn set_raw_clipboard_locked(format: u32, data: &[u8]) -> bool {
    let Ok(hglobal) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else {
        return false;
    };
    let ptr = GlobalLock(hglobal);
    if ptr.is_null() {
        let _ = GlobalFree(hglobal);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len());
    let _ = GlobalUnlock(hglobal);
    if SetClipboardData(format, HANDLE(hglobal.0)).is_err() {
        let _ = GlobalFree(hglobal);
        return false;
    }
    true
}

unsafe fn set_unicode_text_locked(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = std::slice::from_raw_parts(
        wide.as_ptr() as *const u8,
        wide.len() * std::mem::size_of::<u16>(),
    );
    set_raw_clipboard_locked(13, bytes)
}

pub(super) fn send_win_a() {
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

pub(super) fn lock_workstation() {
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn LockWorkStation() -> i32;
        }
        let _ = LockWorkStation();
    }
}

pub(super) fn switch_to_windows_mode() {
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
