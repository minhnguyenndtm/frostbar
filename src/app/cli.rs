use std::io::Write;

use frostbar::core::state::{WM_OPEN_PALETTE, WM_OPEN_WALLPAPERS, WM_TOGGLE_DESKTOP};
use frostbar::services::ipc::{self, IpcRequest};
use frostbar::wm;
use windows::core::w;
use windows::Win32::Foundation::{INVALID_HANDLE_VALUE, LPARAM, WPARAM};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
};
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

/// Emits CLI output to `--out` (if provided) and stdout.
/// Because `frostbar.exe` uses `#![windows_subsystem = "windows"]`, redirected pipes already
/// have a valid `STD_OUTPUT_HANDLE`, whereas interactive shells need `AttachConsole`.
fn emit_cli_output(text: &str, out_path: Option<&str>) {
    if let Some(path) = out_path {
        let _ = std::fs::write(path, format!("{text}\n"));
    }
    unsafe {
        let has_stdout = GetStdHandle(STD_OUTPUT_HANDLE)
            .ok()
            .is_some_and(|h| !h.is_invalid() && h != INVALID_HANDLE_VALUE);
        if !has_stdout {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
    let mut stdout = std::io::stdout();
    let _ = writeln!(stdout, "{text}");
    let _ = stdout.flush();
}

fn parse_out_flag(args: &[String]) -> (Vec<&str>, Option<&str>) {
    let mut rest = Vec::new();
    let mut out_path = None;
    let mut i = 0;
    while i < args.len() {
        if args[i] == "--out" && i + 1 < args.len() {
            out_path = Some(args[i + 1].as_str());
            i += 2;
        } else {
            rest.push(args[i].as_str());
            i += 1;
        }
    }
    (rest, out_path)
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

    if let Some(first) = args.first().map(|s| s.as_str()) {
        if first == "cmd" {
            let (rest, out_path) = parse_out_flag(&args[1..]);
            let command = rest.join(" ");
            let resp = match ipc::send_request(&IpcRequest::Cmd { command }) {
                Ok(json) => json,
                Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
            };
            emit_cli_output(&resp, out_path);
            return true;
        }
        if first == "query" {
            let (rest, out_path) = parse_out_flag(&args[1..]);
            let inspect = rest.contains(&"--inspect");
            let resp = match ipc::send_request(&IpcRequest::Query { inspect }) {
                Ok(json) => json,
                Err(err) => serde_json::json!({ "ok": false, "error": err }).to_string(),
            };
            emit_cli_output(&resp, out_path);
            return true;
        }
    }

    false
}
