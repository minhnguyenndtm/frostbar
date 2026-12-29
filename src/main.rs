#![windows_subsystem = "windows"]

mod app;

use std::sync::Arc;

use frostbar::core::config::Config;
use frostbar::core::state::AppState;
use frostbar::services::{
    actions, audio, ipc, media, sysinfo, systray, taskbar, visualizer, wallpapers,
};
use frostbar::ui::{Services, UiShell};
use frostbar::wm::{self, WmSender};
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, SetTimer, TranslateMessage,
    CREATESTRUCTW, MSG,
};

fn main() {
    // Enable Per-Monitor DPI v2 without requiring windres/build.rs on GNU toolchains.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if app::cli::handle_cli_args(&args) {
        return;
    }
    let try_mode = args.iter().any(|a| a == "--try");

    // Single instance guard
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\FrostBar_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
    app::register_classes(hinstance);

    let mut config = Config::load();
    if try_mode {
        config.hide_taskbar = false;
    }
    let hide_taskbar = config.hide_taskbar;
    let viz_enabled = config.visualizer_enabled;
    let state = Arc::new(AppState::new(config));
    if try_mode {
        state.set_try_mode(true);
    }

    let ipc_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("FrostBarIpc"),
            w!("FrostBarIpc"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        )
        .expect("create IPC window")
    };
    state.set_ipc_hwnd(ipc_hwnd);

    // Hide Explorer taskbar safely (strictly explorer.exe)
    if hide_taskbar {
        taskbar::set_explorer_taskbar_autohide(true);
        taskbar::set_explorer_taskbar_visible(false);
        taskbar::spawn_guard_once(true);
    } else if !try_mode {
        taskbar::spawn_guard_once(false);
    }

    // Start background providers
    let wm = WmSender::spawn(state.clone());
    sysinfo::spawn(state.clone());
    let audio = audio::spawn(state.clone());
    if viz_enabled {
        visualizer::spawn(state.clone());
    }
    let media = media::spawn(state.clone());
    let actions = actions::spawn(state.clone());
    let ipc_server = ipc::spawn(state.clone(), wm.clone(), audio.clone(), actions.clone());
    let tray = systray::spawn(state.clone());
    let wallpapers = wallpapers::WallpaperManager::new(state.clone());

    let svc = Services {
        state: state.clone(),
        wm,
        audio,
        media,
        actions,
        tray,
        wallpapers,
    };

    let shell = UiShell::new(hinstance, svc).expect("create UI shell");
    app::init_shell(shell, Config::config_mtime(&Config::config_path()));

    unsafe {
        let _ = SetTimer(ipc_hwnd, app::TIMER_CLOCK, 1000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    ipc_server.stop();
    app::shutdown_shell();
    wm::win32::unhide_all_tracked();
    unsafe {
        let _ = DestroyWindow(ipc_hwnd);
    }

    if state.hide_taskbar() {
        taskbar::restore_on_exit();
    }
    let _ = CREATESTRUCTW::default();
}
