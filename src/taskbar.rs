use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;

use windows::core::{w, PWSTR};
use windows::Win32::Foundation::{BOOL, CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindowVisible, ShowWindow, SW_HIDE,
    SW_SHOW,
};

fn window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn is_explorer_window(hwnd: HWND) -> bool {
    let my_pid = std::process::id();
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 || pid == my_pid {
        return false;
    }

    let Ok(proc_handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) })
    else {
        return false;
    };

    let mut path_buf = [0u16; 520];
    let mut size = path_buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_handle,
            PROCESS_NAME_WIN32,
            PWSTR(path_buf.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { CloseHandle(proc_handle) };

    if ok.is_err() || size == 0 {
        return false;
    }

    let path = OsString::from_wide(&path_buf[..size as usize]);
    path.to_string_lossy()
        .rsplit('\\')
        .next()
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"))
}

fn collect_explorer_taskbars() -> Vec<(HWND, bool)> {
    struct Ctx {
        found: Vec<(HWND, bool)>,
    }

    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let cls = window_class(hwnd);
        let is_primary = cls == "Shell_TrayWnd";
        let is_secondary = cls == "Shell_SecondaryTrayWnd";
        if (is_primary || is_secondary) && is_explorer_window(hwnd) {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            ctx.found.push((hwnd, is_primary));
        }
        BOOL(1)
    }

    let mut ctx = Ctx { found: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found
}

pub fn set_explorer_taskbar_autohide(auto_hide: bool) {
    for (hwnd, is_primary) in collect_explorer_taskbars() {
        if !is_primary {
            continue;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            lParam: LPARAM(if auto_hide {
                ABS_AUTOHIDE as isize
            } else {
                ABS_ALWAYSONTOP as isize
            }),
            ..Default::default()
        };
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }
}

pub fn set_explorer_taskbar_visible(visible: bool) {
    let cmd = if visible { SW_SHOW } else { SW_HIDE };
    for (hwnd, _) in collect_explorer_taskbars() {
        let currently_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        if currently_visible != visible {
            unsafe {
                let _ = ShowWindow(hwnd, cmd);
            }
        }
    }
}

pub fn is_glazewm_running() -> bool {
    let mut found = false;
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let cls = window_class(hwnd);
        if cls == "glazewm_window" {
            // Fast path not always reliable; fall back to process check below.
            *(lparam.0 as *mut bool) = true;
            return BOOL(0);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut found as *mut bool as isize));
    }
    if found {
        return true;
    }

    // Reliable fallback: check GlazeWM IPC mutex / TCP port 6123
    use std::net::{SocketAddr, TcpStream};
    use std::time::Duration;
    let addr: SocketAddr = "127.0.0.1:6123".parse().unwrap();
    TcpStream::connect_timeout(&addr, Duration::from_millis(80)).is_ok()
}

pub fn restore_on_exit() {
    set_explorer_taskbar_visible(true);
    set_explorer_taskbar_autohide(false);
    // Keep unused import clean
    let _ = w!("");
}
