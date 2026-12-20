use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindow, SetWindowPos, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW,
};

use crate::state::AppState;
use crate::taskbar;
use crate::wm::WmCommand;

fn hidden_state_path() -> PathBuf {
    std::env::temp_dir().join("frostbar-hidden-windows.json")
}

fn hidden_set() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

pub fn persist_hidden_windows() {
    let list: Vec<isize> = hidden_set()
        .lock()
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default();
    if list.is_empty() {
        let _ = std::fs::remove_file(hidden_state_path());
    } else if let Ok(json) = serde_json::to_string(&list) {
        let _ = std::fs::write(hidden_state_path(), json);
    }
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

/// Restores all windows previously hidden by this instance (safe for Drop / panic hook).
pub fn unhide_all_tracked() {
    let hwnds: Vec<isize> = hidden_set()
        .lock()
        .map(|mut s| s.drain().collect())
        .unwrap_or_default();
    for raw in hwnds {
        unhide_hwnd(raw);
    }
    let _ = std::fs::remove_file(hidden_state_path());
}

/// Emergency CLI recovery (`--restore-windows`): restores persisted hidden HWNDs
/// and brings back the native Explorer taskbar.
pub fn restore_all_windows() {
    if let Ok(raw) = std::fs::read_to_string(hidden_state_path()) {
        if let Ok(list) = serde_json::from_str::<Vec<isize>>(&raw) {
            for h in list {
                unhide_hwnd(h);
            }
        }
    }
    unhide_all_tracked();
    taskbar::restore_on_exit();
}

#[derive(Clone)]
pub struct BuiltinWmSender {
    tx: mpsc::Sender<WmCommand>,
}

impl BuiltinWmSender {
    pub fn send(&self, cmd: WmCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(WmCommand::Shutdown);
        unhide_all_tracked();
    }
}

pub fn spawn(_state: Arc<AppState>) -> BuiltinWmSender {
    // Phase 1 placeholder loop; replaced by full WinEventHook runtime in Phase 2.
    let (tx, rx) = mpsc::channel::<WmCommand>();
    let _ = thread::Builder::new()
        .name("frostbar-wm".into())
        .spawn(move || {
            while let Ok(cmd) = rx.recv() {
                if matches!(cmd, WmCommand::Shutdown) {
                    break;
                }
            }
            unhide_all_tracked();
        });
    BuiltinWmSender { tx }
}
