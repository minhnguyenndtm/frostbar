use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::Mutex;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{
    SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, ShowWindow,
    SW_HIDE, SW_SHOW,
};

static CACHED_TASKBARS: Mutex<Vec<(isize, bool)>> = Mutex::new(Vec::new());

pub fn invalidate_taskbar_cache() {
    if let Ok(mut g) = CACHED_TASKBARS.lock() {
        g.clear();
    }
}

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

fn cached_explorer_taskbars() -> Vec<(HWND, bool)> {
    if let Ok(g) = CACHED_TASKBARS.lock() {
        if !g.is_empty()
            && g.iter()
                .all(|&(raw, _)| raw != 0 && unsafe { IsWindow(HWND(raw as _)).as_bool() })
        {
            return g.iter().map(|&(raw, p)| (HWND(raw as _), p)).collect();
        }
    }
    let fresh = collect_explorer_taskbars();
    if let Ok(mut g) = CACHED_TASKBARS.lock() {
        *g = fresh.iter().map(|&(h, p)| (h.0 as isize, p)).collect();
    }
    fresh
}

pub fn set_explorer_taskbar_autohide(auto_hide: bool) {
    invalidate_taskbar_cache();
    let taskbars = cached_explorer_taskbars();
    for &(hwnd, is_primary) in &taskbars {
        if !is_primary {
            continue;
        }
        let mut abd = APPBARDATA {
            cbSize: std::mem::size_of::<APPBARDATA>() as u32,
            hWnd: hwnd,
            ..Default::default()
        };
        let cur = unsafe { SHAppBarMessage(ABM_GETSTATE, &mut abd) } as u32;
        if ((cur & ABS_AUTOHIDE) != 0) == auto_hide {
            continue;
        }
        abd.lParam = LPARAM(if auto_hide {
            ABS_AUTOHIDE as isize
        } else {
            ABS_ALWAYSONTOP as isize
        });
        unsafe {
            let _ = SHAppBarMessage(ABM_SETSTATE, &mut abd);
        }
    }
    // UI-08: Windows applies ABM_SETSTATE globally via primary; keep secondary Explorer
    // taskbars synchronized in visibility when restoring from autohide.
    if !auto_hide {
        for &(hwnd, is_primary) in &taskbars {
            if !is_primary && !unsafe { IsWindowVisible(hwnd).as_bool() } {
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOW);
                }
            }
        }
    }
}

pub fn set_explorer_taskbar_visible(visible: bool) {
    let cmd = if visible { SW_SHOW } else { SW_HIDE };
    for (hwnd, _) in cached_explorer_taskbars() {
        let currently_visible = unsafe { IsWindowVisible(hwnd).as_bool() };
        if currently_visible != visible {
            unsafe {
                let _ = ShowWindow(hwnd, cmd);
            }
        }
    }
}

pub fn is_any_explorer_taskbar_hidden() -> bool {
    collect_explorer_taskbars()
        .into_iter()
        .any(|(hwnd, _)| !unsafe { IsWindowVisible(hwnd).as_bool() })
}

pub fn restore_on_exit() {
    set_explorer_taskbar_visible(true);
    set_explorer_taskbar_autohide(false);
}

#[cfg(not(test))]
static GUARD_SPAWNED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Spawns a lightweight `--guard <pid> [--taskbar]` watchdog process once per run so a hard
/// crash or `End Task` still restores hidden Explorer taskbars and WM-hidden windows.
pub fn spawn_guard_once(restore_taskbar: bool) {
    #[cfg(not(test))]
    {
        use std::os::windows::process::CommandExt;
        use std::sync::atomic::Ordering;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if GUARD_SPAWNED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("--guard")
            .arg(std::process::id().to_string())
            .creation_flags(CREATE_NO_WINDOW);
        if restore_taskbar {
            cmd.arg("--taskbar");
        }
        let _ = cmd.spawn();
    }
    #[cfg(test)]
    let _ = restore_taskbar;
}
