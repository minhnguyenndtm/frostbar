use frostbar::core::state::{WM_OPEN_PALETTE, WM_OPEN_WALLPAPERS, WM_TOGGLE_DESKTOP};
use frostbar::wm;
use windows::core::w;
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

fn post_ipc(msg: u32) {
    unsafe {
        if let Ok(hwnd) = FindWindowW(w!("FrostBarIpc"), None) {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Handles one-shot CLI flags. Returns `true` when the process should exit immediately.
pub fn handle_cli_args(args: &[String]) -> bool {
    if args.iter().any(|a| a == "--version" || a == "-V") {
        let msg = format!("frostbar {}", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(std::env::temp_dir().join("frostbar-version.txt"), &msg);
        return true;
    }

    if args.iter().any(|a| a == "--restore-windows") {
        wm::win32::restore_all_windows();
        return true;
    }

    if args.iter().any(|a| a == "--toggle-desktop") {
        post_ipc(WM_TOGGLE_DESKTOP);
        return true;
    }
    if args.iter().any(|a| a == "--open-wallpapers") {
        post_ipc(WM_OPEN_WALLPAPERS);
        return true;
    }
    if args.iter().any(|a| a == "--open-palette") {
        post_ipc(WM_OPEN_PALETTE);
        return true;
    }

    false
}
