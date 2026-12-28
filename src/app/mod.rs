pub mod bar_proc;
pub mod cli;
pub mod dirty;
pub mod input;
pub mod ipc_proc;
pub mod popup_proc;

use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::SystemTime;

use frostbar::core::theme;
use frostbar::services::actions::SysAction;
use frostbar::ui::UiShell;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::AddClipboardFormatListener;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    LoadCursorW, LoadIconW, RegisterClassW, RegisterWindowMessageW, IDC_ARROW, WNDCLASSW,
};

pub const WM_POWERBROADCAST: u32 = 0x0218;
pub const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
pub const WM_MOUSELEAVE: u32 = 0x02A3;
pub const WM_DPICHANGED: u32 = 0x02E0;

pub const TIMER_CLOCK: usize = 2;

pub(super) static TASKBAR_CREATED_MSG: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static SHELL: RefCell<Option<UiShell>> = const { RefCell::new(None) };
    pub static LAST_MINUTE: RefCell<u16> = const { RefCell::new(99) };
    pub static CFG_POLL_TICK: RefCell<u8> = const { RefCell::new(0) };
    pub static LAST_CFG_MTIME: RefCell<Option<SystemTime>> = const { RefCell::new(None) };
    pub static CUSTOM_PILL_TICK: RefCell<u64> = const { RefCell::new(0) };
}

pub fn init_shell(mut shell: UiShell, init_mtime: Option<SystemTime>) {
    frostbar::surface::refresh_system_accessibility();
    let cfg = shell.svc.state.config_snapshot();
    theme::set_glass_variant(theme::GlassVariant::parse(&cfg.glass_variant));
    let sched_slot = cfg
        .theme_schedule
        .current_slot(frostbar::ui::local_minutes());
    let (init_theme, init_appearance) = match sched_slot {
        Some(slot) => cfg.theme_schedule.slot_target(slot),
        None => (cfg.theme.as_str(), cfg.glass_appearance.as_str()),
    };
    let appearance = theme::GlassAppearance::parse(init_appearance);
    theme::set_glass_appearance(appearance);
    let preset = theme::apply_preset(init_theme);
    if sched_slot.is_some() {
        shell.set_last_schedule_slot(sched_slot);
        if let Ok(mut c) = shell.svc.state.config.write() {
            c.theme = preset.as_str().to_string();
            c.glass_appearance = appearance.as_str().to_string();
        }
    }
    match preset {
        theme::ThemePreset::Wallpaper => {
            shell.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
        }
        theme::ThemePreset::LiquidGlass => {
            shell
                .svc
                .actions
                .send(SysAction::RefreshGlassBackdrop(None));
        }
        _ => {}
    }
    if shell.svc.state.is_try_mode() {
        let msg = frostbar::core::i18n::strings(shell.svc.state.lang()).toast_try_mode;
        shell.svc.state.set_toast(msg, false, 5000);
    }
    shell.render_all_bars();
    let ipc_hwnd = HWND(shell.svc.state.ipc_hwnd.load(Ordering::Acquire) as usize as _);
    if !ipc_hwnd.0.is_null() && cfg.clipboard_history {
        unsafe {
            let _ = AddClipboardFormatListener(ipc_hwnd);
        }
    }
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
    LAST_CFG_MTIME.with(|m| *m.borrow_mut() = init_mtime);
}

pub fn shutdown_shell() {
    SHELL.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(mut sh) = b.take() {
                sh.svc.wm.shutdown();
                sh.shutdown();
            }
        }
    });
}

/// Re-entrancy safe access to UiShell. Prevents RefCell double-borrow panics when
/// synchronous Win32 messages (e.g. WM_ACTIVATE during ShowWindow(SW_HIDE)) fire.
pub fn with_shell<R>(f: impl FnOnce(&mut UiShell) -> R) -> Option<R> {
    SHELL.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        borrow.as_mut().map(f)
    })
}

pub fn lo_i16(lp: LPARAM) -> f32 {
    (lp.0 as i32 & 0xFFFF) as i16 as f32
}

pub fn hi_i16(lp: LPARAM) -> f32 {
    ((lp.0 as i32 >> 16) & 0xFFFF) as i16 as f32
}

pub fn wheel_delta(wp: WPARAM) -> i32 {
    ((wp.0 >> 16) & 0xFFFF) as i16 as i32
}

pub fn popup_scale(sh: &UiShell) -> f32 {
    sh.popup.monitor.as_ref().map(|m| m.scale()).unwrap_or(1.0)
}

pub fn track_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

pub fn register_classes(hinstance: HINSTANCE) {
    unsafe {
        TASKBAR_CREATED_MSG.store(
            RegisterWindowMessageW(w!("TaskbarCreated")),
            Ordering::Release,
        );
        let classes: [(
            _,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        ); 3] = [
            (w!("FrostBarIpc"), ipc_proc::ipc_wnd_proc),
            (w!("FrostBar"), bar_proc::bar_wnd_proc),
            (w!("FrostBarPopup"), popup_proc::popup_wnd_proc),
        ];
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        // Resource ID 1 is embedded by build.rs (RT_GROUP_ICON #1) for Explorer/Task Manager/window icon.
        let icon =
            LoadIconW(hinstance, PCWSTR(std::ptr::without_provenance(1))).unwrap_or_default();
        for (name, proc_fn) in classes {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_fn),
                hInstance: hinstance,
                hIcon: icon,
                hCursor: cursor,
                lpszClassName: name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        }
    }
}
