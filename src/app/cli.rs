use std::io::Write;

use frostbar::core::state::{WM_OPEN_PALETTE, WM_OPEN_WALLPAPERS, WM_TOGGLE_DESKTOP};
use frostbar::services::ipc::{self, IpcRequest};
use frostbar::services::taskbar;
use frostbar::wm;
use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, INVALID_HANDLE_VALUE, LPARAM, WPARAM,
};
use windows::Win32::System::Console::{
    AttachConsole, GetStdHandle, ATTACH_PARENT_PROCESS, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetExitCodeProcess, OpenProcess, WaitForSingleObject, INFINITE,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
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

/// Parses `--guard <pid> [--taskbar]` watchdog arguments.
pub fn parse_guard_args(args: &[String]) -> Option<(u32, bool)> {
    let idx = args.iter().position(|a| a == "--guard")?;
    let pid: u32 = args.get(idx + 1)?.parse().ok()?;
    if pid == 0 {
        return None;
    }
    let restore_taskbar = args.iter().any(|a| a == "--taskbar");
    Some((pid, restore_taskbar))
}

/// Pure decision helper for whether the `--guard` watchdog should restore shell state.
pub fn should_guard_restore(
    exit_code: Option<u32>,
    another_instance_running: bool,
    taskbar_still_hidden: bool,
) -> bool {
    if another_instance_running {
        return false;
    }
    exit_code != Some(0) || taskbar_still_hidden
}

fn is_frostbar_instance_running() -> bool {
    unsafe {
        let Ok(h) = CreateMutexW(None, false, w!("Local\\FrostBar_SingleInstance")) else {
            return false;
        };
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let _ = CloseHandle(h);
        exists
    }
}

fn run_guard(parent_pid: u32, restore_taskbar: bool) {
    let exit_code = unsafe {
        match OpenProcess(
            PROCESS_SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
            false,
            parent_pid,
        ) {
            Ok(h) => {
                let _ = WaitForSingleObject(h, INFINITE);
                let mut code = 1u32;
                let got = GetExitCodeProcess(h, &mut code).is_ok();
                let _ = CloseHandle(h);
                got.then_some(code)
            }
            Err(_) => None,
        }
    };
    let another_running = is_frostbar_instance_running();
    let hidden = taskbar::is_any_explorer_taskbar_hidden();
    if should_guard_restore(exit_code, another_running, hidden) {
        wm::win32::restore_all_windows();
        if restore_taskbar || hidden {
            taskbar::restore_on_exit();
        }
    }
}

/// Handles one-shot CLI flags. Returns `true` when the process should exit immediately.
pub fn handle_cli_args(args: &[String]) -> bool {
    if let Some((parent_pid, restore_taskbar)) = parse_guard_args(args) {
        run_guard(parent_pid, restore_taskbar);
        return true;
    }

    if args.iter().any(|a| a == "--version" || a == "-V") {
        let msg = format!("frostbar {}", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(std::env::temp_dir().join("frostbar-version.txt"), &msg);
        return true;
    }

    if args.iter().any(|a| a == "--restore") {
        wm::win32::restore_all_windows();
        taskbar::restore_on_exit();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_guard_args_valid_and_invalid() {
        let a: Vec<String> = ["--guard", "1234", "--taskbar"]
            .iter()
            .map(|s| (*s).into())
            .collect();
        assert_eq!(parse_guard_args(&a), Some((1234, true)));

        let b: Vec<String> = ["--guard", "42"].iter().map(|s| (*s).into()).collect();
        assert_eq!(parse_guard_args(&b), Some((42, false)));

        let bad_zero: Vec<String> = ["--guard", "0"].iter().map(|s| (*s).into()).collect();
        assert_eq!(parse_guard_args(&bad_zero), None);

        let bad_str: Vec<String> = ["--guard", "abc"].iter().map(|s| (*s).into()).collect();
        assert_eq!(parse_guard_args(&bad_str), None);
    }

    #[test]
    fn should_guard_restore_handles_clean_crash_and_restart() {
        // Clean exit with taskbar already visible -> no action.
        assert!(!should_guard_restore(Some(0), false, false));
        // Crash / End Task (non-zero exit code) -> restore.
        assert!(should_guard_restore(Some(1), false, false));
        assert!(should_guard_restore(None, false, false));
        // Forced kill with code 0 while taskbar still hidden -> restore.
        assert!(should_guard_restore(Some(0), false, true));
        // New FrostBar instance already running -> never fight it.
        assert!(!should_guard_restore(Some(1), true, true));
    }
}
