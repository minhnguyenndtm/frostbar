use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use windows::Win32::Foundation::{CloseHandle, FILETIME, HWND};
use windows::Win32::System::Threading::{
    GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowThreadProcessId, IsWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SWP_SHOWWINDOW,
};

use crate::services::taskbar;

fn hidden_state_path() -> PathBuf {
    std::env::temp_dir().join("frostbar-hidden-windows.json")
}

pub(super) fn hidden_set() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

pub(super) fn mark_hidden(raw: isize) {
    if let Ok(mut s) = hidden_set().lock() {
        s.insert(raw);
    }
}

pub(super) fn unmark_hidden(raw: isize) -> bool {
    hidden_set().lock().is_ok_and(|mut s| s.remove(&raw))
}

pub(super) fn is_hidden_by_us(raw: isize) -> bool {
    hidden_set().lock().is_ok_and(|s| s.contains(&raw))
}

pub(super) fn write_file_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or_else(|| std::path::Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("frostbar");
    let tmp = parent.join(format!("{name}.{}.tmp", std::process::id()));
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        let _ = f.sync_all();
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum PersistedEntry {
    Legacy(isize),
    Tagged {
        hwnd: isize,
        pid: u32,
        #[serde(default)]
        creation_time: u64,
    },
}

#[derive(serde::Serialize)]
struct PersistedOut {
    hwnd: isize,
    pid: u32,
    creation_time: u64,
}

fn window_pid(raw: isize) -> u32 {
    if raw == 0 {
        return 0;
    }
    let mut pid = 0u32;
    unsafe {
        if GetWindowThreadProcessId(HWND(raw as _), Some(&mut pid)) == 0 {
            return 0;
        }
    }
    pid
}

fn process_creation_time(pid: u32) -> u64 {
    if pid == 0 {
        return 0;
    }
    let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return 0;
    };
    let mut ct = FILETIME::default();
    let mut et = FILETIME::default();
    let mut kt = FILETIME::default();
    let mut ut = FILETIME::default();
    let ok = unsafe { GetProcessTimes(proc_h, &mut ct, &mut et, &mut kt, &mut ut) }.is_ok();
    let _ = unsafe { CloseHandle(proc_h) };
    if ok {
        ((ct.dwHighDateTime as u64) << 32) | (ct.dwLowDateTime as u64)
    } else {
        0
    }
}

pub(super) fn parse_hidden_state(raw: &str) -> Vec<(isize, u32, u64)> {
    serde_json::from_str::<Vec<PersistedEntry>>(raw)
        .map(|entries| {
            entries
                .into_iter()
                .map(|entry| match entry {
                    PersistedEntry::Legacy(hwnd) => (hwnd, 0, 0),
                    PersistedEntry::Tagged {
                        hwnd,
                        pid,
                        creation_time,
                    } => (hwnd, pid, creation_time),
                })
                .collect()
        })
        .unwrap_or_default()
}

pub fn persist_hidden_windows() {
    let list: Vec<PersistedOut> = hidden_set()
        .lock()
        .map(|s| {
            s.iter()
                .filter_map(|&hwnd| {
                    let pid = window_pid(hwnd);
                    (pid != 0).then(|| PersistedOut {
                        hwnd,
                        pid,
                        creation_time: process_creation_time(pid),
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    let path = hidden_state_path();
    if list.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else if let Ok(json) = serde_json::to_vec(&list) {
        let _ = write_file_atomic(&path, &json);
    }
}

pub(super) fn unhide_persisted(hwnd: isize, pid: u32, creation_time: u64) {
    if pid != 0 {
        let cur_pid = window_pid(hwnd);
        if cur_pid != pid {
            return;
        }
        if creation_time != 0 {
            let cur_ct = process_creation_time(cur_pid);
            if cur_ct != 0 && cur_ct != creation_time {
                return;
            }
        }
    }
    unhide_hwnd(hwnd);
}

pub fn unhide_hwnd(raw: isize) {
    if raw == 0 {
        return;
    }
    let hwnd = HWND(raw as _);
    unsafe {
        if IsWindow(hwnd).as_bool() {
            let _ = SetWindowPos(
                hwnd,
                HWND::default(),
                0,
                0,
                0,
                0,
                SWP_SHOWWINDOW | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER,
            );
        }
    }
}

pub(super) fn unhide_all_tracked_at(path: &std::path::Path) {
    let hwnds: HashSet<isize> = hidden_set()
        .lock()
        .map(|mut s| s.drain().collect())
        .unwrap_or_default();
    for &raw in &hwnds {
        unhide_hwnd(raw);
    }
    if let Ok(raw) = std::fs::read_to_string(path) {
        for (hwnd, pid, ct) in parse_hidden_state(&raw) {
            if !hwnds.contains(&hwnd) {
                unhide_persisted(hwnd, pid, ct);
            }
        }
    }
    let _ = std::fs::remove_file(path);
}

/// Restores all windows previously hidden by this instance (safe for Drop / panic hook).
pub fn unhide_all_tracked() {
    unhide_all_tracked_at(&hidden_state_path());
}

/// Emergency CLI recovery (`--restore-windows`): restores persisted hidden HWNDs
/// and brings back the native Explorer taskbar.
pub fn restore_all_windows() {
    if let Ok(raw) = std::fs::read_to_string(hidden_state_path()) {
        for (h, pid, ct) in parse_hidden_state(&raw) {
            unhide_persisted(h, pid, ct);
        }
    }
    unhide_all_tracked();
    taskbar::restore_on_exit();
}
