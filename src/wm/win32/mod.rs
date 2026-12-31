mod commands;
mod events;
mod layout_apply;
mod ledger;
mod window_query;
use ledger::{hidden_set, is_hidden_by_us, mark_hidden, unmark_hidden};
pub use ledger::{persist_hidden_windows, restore_all_windows, unhide_all_tracked, unhide_hwnd};
pub(crate) use window_query::focus_window_reliable;
use window_query::*;
pub use window_query::{inspect_window, WindowInspectInfo};

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, COLORREF, ERROR_ACCESS_DENIED, HWND, LPARAM, LRESULT, POINT,
    RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_MENU, VK_RBUTTON,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, BringWindowToTop, CreateWindowExW, DefWindowProcW, DeferWindowPos,
    DeregisterShellHookWindow, DestroyWindow, DispatchMessageW, EndDeferWindowPos, EnumWindows,
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetMessageW, GetShellWindow,
    GetWindow, GetWindowLongW, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, KillTimer, PostMessageW, PostQuitMessage, RegisterClassW,
    RegisterShellHookWindow, RegisterWindowMessageW, SendMessageTimeoutW, SetCursorPos,
    SetForegroundWindow, SetLayeredWindowAttributes, SetTimer, SetWindowLongW, SetWindowPos,
    ShowWindow, TranslateMessage, WindowFromPoint, GA_ROOT, GWL_EXSTYLE, GWL_STYLE, GW_OWNER,
    HWND_NOTOPMOST, HWND_TOPMOST, LWA_ALPHA, MINMAXINFO, MSG, SMTO_ABORTIFHUNG, SMTO_BLOCK,
    SWP_FRAMECHANGED, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER,
    SWP_SHOWWINDOW, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, WM_APP, WM_CLOSE, WM_DESTROY,
    WM_GETMINMAXINFO, WM_GETTEXT, WM_TIMER, WNDCLASSW, WS_CHILD, WS_EX_APPWINDOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_THICKFRAME,
};

use crate::core::config::WmConfig;
use crate::core::state::{
    AppState, BorderTarget, DIRTY_BORDERS, DIRTY_WM, POPUP_NONE, WM_AUDIO_NEXT_OUTPUT,
    WM_AUDIO_TOGGLE_MIC_MUTE, WM_AUDIO_TOGGLE_MUTE, WM_BRIGHTNESS_CMD, WM_MEDIA_CMD,
    WM_OPEN_CHEATSHEET, WM_OPEN_CLIPBOARD, WM_OPEN_NOTES, WM_OPEN_OVERVIEW, WM_OPEN_PALETTE,
    WM_OPEN_SETTINGS, WM_OPEN_SWITCHER, WM_OPEN_WALLPAPERS, WM_PICK_COLOR, WM_RELOAD_CONFIG,
    WM_SYS_TOGGLE_CMD, WM_VOLUME_CMD,
};
use crate::services::taskbar;
use crate::ui::enum_monitors;
use crate::wm::rules::{evaluate_rules_detail, RuleAction, RuleMatch, WindowMatchInfo};
use crate::wm::tree::{MonitorRect, Rect, WindowMode, WmTree};
use crate::wm::WmCommand;

const WM_WM_WAKE: u32 = WM_APP + 20;
const TIMER_PRUNE: usize = 1;
const TIMER_POINTER: usize = 2;
const POINTER_POLL_MS: u32 = 40;
const POINTER_DRAG_MS: u32 = 16;

const OBJID_WINDOW: i32 = 0;
const CHILDID_SELF: i32 = 0;

const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MOVESIZESTART: u32 = 0x000A;
const EVENT_SYSTEM_MOVESIZEEND: u32 = 0x000B;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_NAMECHANGE: u32 = 0x800C;
const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;

const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const HSHELL_FLASH: u32 = 0x8006;

static SHELLHOOK_MSG: AtomicU32 = AtomicU32::new(0);

#[derive(Clone)]
pub struct BuiltinWmSender {
    tx: mpsc::Sender<WmCommand>,
    wm_hwnd: Arc<std::sync::atomic::AtomicUsize>,
    pub resize_mode: Arc<AtomicBool>,
    pub paused: Arc<AtomicBool>,
}

impl BuiltinWmSender {
    pub fn send(&self, cmd: WmCommand) {
        let _ = self.tx.send(cmd);
        let raw = self.wm_hwnd.load(Ordering::Acquire);
        if raw != 0 {
            unsafe {
                let _ = PostMessageW(HWND(raw as _), WM_WM_WAKE, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn shutdown(&self) {
        self.send(WmCommand::Shutdown);
        for _ in 0..30 {
            if self.wm_hwnd.load(Ordering::Acquire) == 0 {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        unhide_all_tracked();
    }

    #[doc(hidden)]
    pub fn channel_for_test() -> (Self, mpsc::Receiver<WmCommand>) {
        let (tx, rx) = mpsc::channel();
        let sender = Self {
            tx,
            wm_hwnd: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
            resize_mode: Arc::new(AtomicBool::new(false)),
            paused: Arc::new(AtomicBool::new(false)),
        };
        (sender, rx)
    }
}

mod helpers;
use helpers::*;
pub use helpers::{
    alt_drag_can_start, alt_drag_exceeded_threshold, alt_drag_should_continue, alt_drag_start_kind,
    claim_pending_startup_workspace, compute_alt_drag_rect, ffm_step, is_owned_app_dialog,
    is_unread_title_change, normalize_process_stem, plan_startup_launches,
    prune_expired_startup_launches, should_ignore_empty_ws_fallback, startup_app_already_running,
    startup_app_process_name, AltDragKind, FfmInputs, FfmStep, PendingStartupLaunch,
    ALT_DRAG_THRESHOLD_PX, FFM_DEBOUNCE, STARTUP_LAUNCH_TTL,
};

struct WmRuntime {
    wm_hwnd: HWND,
    state: Arc<AppState>,
    cfg: WmConfig,
    tree: WmTree,
    rx: mpsc::Receiver<WmCommand>,
    hk_handle: crate::wm::hotkeys::HotkeyHandle,
    resize_mode: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    ignored_uipi: HashSet<isize>,
    hidden_companions: HashMap<isize, Vec<isize>>,
    last_borders: Vec<BorderTarget>,
    in_movesize: bool,
    suppress_events: bool,
    last_focus_mon_id: Option<String>,
    /// Tracks windows we placed so we preserve normal/restored sizing properly.
    last_placed_rects: HashMap<isize, Rect>,
    empty_ws_guard_until: Option<Instant>,
    overlay_over_empty_ws: bool,
    pending_scratchpad_spawn: Option<(String, Instant)>,
    pending_startup_launches: Vec<PendingStartupLaunch>,
    /// HWNDs whose opacity was modified by FrostBar (`true` if we added `WS_EX_LAYERED`).
    opacity_modified: HashMap<isize, bool>,
    /// HWNDs pinned topmost by FrostBar so we restore `HWND_NOTOPMOST` on exit.
    topmost_by_us: HashSet<isize>,
    pointer_timer_ms: u32,
    last_cursor: Option<(i32, i32)>,
    ffm_pending: Option<(isize, Instant)>,
    alt_drag: Option<AltDragState>,
    prev_drag_button_down: bool,
}

thread_local! {
    static WM_RT: RefCell<Option<WmRuntime>> = const { RefCell::new(None) };
}

unsafe extern "system" fn winevent_proc(
    _hook: HWINEVENTHOOK,
    event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _event_thread: u32,
    _event_time: u32,
) {
    if id_object != OBJID_WINDOW || id_child != CHILDID_SELF || hwnd.0.is_null() {
        return;
    }
    WM_RT.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(rt) = b.as_mut() {
                rt.handle_win_event(event, hwnd);
            }
        }
    });
}

unsafe extern "system" fn wm_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let shellhook_msg = SHELLHOOK_MSG.load(Ordering::Acquire);
    if shellhook_msg != 0 && msg == shellhook_msg {
        if wp.0 as u32 == HSHELL_FLASH {
            let raw = lp.0;
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(rt) = b.as_mut() {
                        rt.handle_shell_flash(raw);
                    }
                }
            });
        }
        return LRESULT(0);
    }
    match msg {
        WM_DESTROY => {
            if !hwnd.0.is_null() {
                let _ = DeregisterShellHookWindow(hwnd);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_WM_WAKE => {
            let should_quit = WM_RT.with(|cell| {
                cell.try_borrow_mut()
                    .ok()
                    .and_then(|mut b| b.as_mut().map(|rt| rt.drain_commands()))
                    .unwrap_or(false)
            });
            if should_quit {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_PRUNE => {
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(rt) = b.as_mut() {
                        rt.prune_dead_windows();
                    }
                }
            });
            LRESULT(0)
        }
        WM_TIMER if wp.0 == TIMER_POINTER => {
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(rt) = b.as_mut() {
                        rt.handle_pointer_tick();
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn install_panic_restore_hook() {
    static INSTALLED: OnceLock<()> = OnceLock::new();
    INSTALLED.get_or_init(|| {
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            unhide_all_tracked();
            taskbar::restore_on_exit();
            prev(info);
        }));
    });
}

struct WmThreadGuard {
    hwnd: HWND,
    wm_hwnd: Arc<std::sync::atomic::AtomicUsize>,
    hk_handle: Option<crate::wm::hotkeys::HotkeyHandle>,
    hooks: Vec<HWINEVENTHOOK>,
    timer_armed: bool,
}

impl Drop for WmThreadGuard {
    fn drop(&mut self) {
        unsafe {
            if self.timer_armed && !self.hwnd.0.is_null() {
                let _ = KillTimer(self.hwnd, TIMER_PRUNE);
                let _ = KillTimer(self.hwnd, TIMER_POINTER);
            }
            if !self.hwnd.0.is_null() {
                let _ = DeregisterShellHookWindow(self.hwnd);
            }
            if let Some(hk) = self.hk_handle.take() {
                hk.stop();
            }
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(rt) = b.as_mut() {
                        rt.restore_window_effects();
                    }
                    *b = None;
                }
            });
            if !self.hwnd.0.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        self.wm_hwnd.store(0, Ordering::Release);
        unhide_all_tracked();
    }
}

pub fn spawn(state: Arc<AppState>) -> BuiltinWmSender {
    install_panic_restore_hook();

    let (tx, rx) = mpsc::channel::<WmCommand>();
    let wm_hwnd = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let resize_mode = Arc::new(AtomicBool::new(false));
    let paused = Arc::new(AtomicBool::new(false));

    let sender = BuiltinWmSender {
        tx,
        wm_hwnd: wm_hwnd.clone(),
        resize_mode: resize_mode.clone(),
        paused: paused.clone(),
    };
    let hk_sender = sender.clone();
    let hk_resize = resize_mode.clone();
    let hk_paused = paused.clone();

    let _ = thread::Builder::new()
        .name("frostbar-wm".into())
        .spawn(move || unsafe {
            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let cls = w!("FrostBarWm");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(wm_wnd_proc),
                hInstance: hinst.into(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                cls,
                Default::default(),
                0,
                0,
                0,
                0,
                HWND::default(),
                None,
                hinst,
                None,
            )
            .unwrap_or_default();
            wm_hwnd.store(hwnd.0 as usize, Ordering::Release);
            if !hwnd.0.is_null() {
                let shellhook_msg = RegisterWindowMessageW(w!("SHELLHOOK"));
                SHELLHOOK_MSG.store(shellhook_msg, Ordering::Release);
                let _ = RegisterShellHookWindow(hwnd);
            }
            let mut guard = WmThreadGuard {
                hwnd,
                wm_hwnd: wm_hwnd.clone(),
                hk_handle: None,
                hooks: Vec::new(),
                timer_armed: false,
            };

            let cfg = state.config_snapshot().wm;
            let (initial_km, bad_keys) = crate::wm::hotkeys::compile_keybindings(&cfg.keybindings);
            if !bad_keys.is_empty() {
                state.set_toast(
                    crate::core::i18n::strings(state.lang()).toast_cfg_bad_keys,
                    true,
                    3500,
                );
            }
            let hk_handle = crate::wm::hotkeys::spawn(
                hk_sender,
                hk_resize,
                hk_paused,
                state.active_popup_flag(),
                state.switcher_active_flag(),
                initial_km,
            );
            guard.hk_handle = Some(hk_handle.clone());
            let mons = current_monitors();
            let tree = WmTree::new(mons, &cfg);
            let mut rt = WmRuntime {
                wm_hwnd: hwnd,
                state,
                cfg,
                tree,
                rx,
                hk_handle: hk_handle.clone(),
                resize_mode,
                paused,
                ignored_uipi: HashSet::new(),
                hidden_companions: HashMap::new(),
                last_borders: Vec::new(),
                in_movesize: false,
                suppress_events: false,
                last_focus_mon_id: None,
                last_placed_rects: HashMap::new(),
                empty_ws_guard_until: None,
                overlay_over_empty_ws: false,
                pending_scratchpad_spawn: None,
                pending_startup_launches: Vec::new(),
                opacity_modified: HashMap::new(),
                topmost_by_us: HashSet::new(),
                pointer_timer_ms: 0,
                last_cursor: None,
                ffm_pending: None,
                alt_drag: None,
                prev_drag_button_down: false,
            };
            rt.sync_flags();
            // Recover windows left hidden in the persisted ledger by a crashed or killed
            // prior instance before scan_initial_windows() and apply_layout() overwrite it.
            unhide_all_tracked();
            rt.scan_initial_windows();
            if !rt.state.is_try_mode() {
                let session_file = crate::wm::session::session_path();
                if let Some(snap) = crate::wm::session::load_session(&session_file) {
                    let live: HashSet<isize> = rt.tree.windows.keys().copied().collect();
                    crate::wm::session::apply_session(&mut rt.tree, &snap, &live);
                    rt.apply_layout(false, false);
                }
            }
            rt.sync_pointer_timer();
            WM_RT.with(|cell| *cell.borrow_mut() = Some(rt));

            // Install WinEvent hooks covering foreground, lifecycle, movesize, location, title, cloak.
            let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
            let ranges = [
                (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
                (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
                (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
                (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
                (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE),
                (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
            ];
            for (lo, hi) in ranges {
                let h = SetWinEventHook(lo, hi, None, Some(winevent_proc), 0, 0, flags);
                if !h.is_invalid() {
                    guard.hooks.push(h);
                }
            }

            // Launch opt-in startup app profiles once hooks are active so new windows
            // are routed straight to their configured workspaces.
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
                    if let Some(rt) = b.as_mut() {
                        if !rt.state.is_try_mode() && !rt.cfg.startup_apps.is_empty() {
                            rt.launch_startup_apps(true);
                        }
                    }
                }
            });

            let _ = SetTimer(hwnd, TIMER_PRUNE, 2000, None);
            guard.timer_armed = true;

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

    sender
}

#[cfg(test)]
mod tests;
