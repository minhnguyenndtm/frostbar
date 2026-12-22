use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, ERROR_ACCESS_DENIED, HWND, LPARAM, LRESULT, POINT, RECT,
    WPARAM,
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
    GetAsyncKeyState, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{
    BeginDeferWindowPos, BringWindowToTop, CreateWindowExW, DefWindowProcW, DeferWindowPos,
    DestroyWindow, DispatchMessageW, EndDeferWindowPos, EnumWindows, GetClassNameW, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetShellWindow, GetWindow, GetWindowLongW, GetWindowRect,
    GetWindowTextW, GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    KillTimer, PostMessageW, PostQuitMessage, RegisterClassW, SendMessageTimeoutW, SetCursorPos,
    SetForegroundWindow, SetTimer, SetWindowPos, ShowWindow, TranslateMessage, GWL_EXSTYLE,
    GWL_STYLE, GW_OWNER, MINMAXINFO, MSG, SMTO_ABORTIFHUNG, SWP_FRAMECHANGED, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNORMAL, WM_APP, WM_CLOSE, WM_GETMINMAXINFO, WM_TIMER, WNDCLASSW, WS_CHILD,
    WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_THICKFRAME,
};

use crate::config::WmConfig;
use crate::state::{
    AppState, BorderTarget, DIRTY_BORDERS, DIRTY_GLAZEWM, WM_OPEN_PALETTE, WM_OPEN_WALLPAPERS,
    WM_RELOAD_CONFIG,
};
use crate::taskbar;
use crate::ui::enum_monitors;
use crate::wm::rules::{evaluate_rules, RuleAction, WindowMatchInfo};
use crate::wm::tree::{MonitorRect, Rect, WindowMode, WmTree};
use crate::wm::WmCommand;

const WM_WM_WAKE: u32 = WM_APP + 20;
const TIMER_PRUNE: usize = 1;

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

fn hidden_state_path() -> PathBuf {
    std::env::temp_dir().join("frostbar-hidden-windows.json")
}

fn hidden_set() -> &'static Mutex<HashSet<isize>> {
    static SET: OnceLock<Mutex<HashSet<isize>>> = OnceLock::new();
    SET.get_or_init(|| Mutex::new(HashSet::new()))
}

fn mark_hidden(raw: isize) {
    if let Ok(mut s) = hidden_set().lock() {
        s.insert(raw);
    }
}

fn unmark_hidden(raw: isize) {
    if let Ok(mut s) = hidden_set().lock() {
        s.remove(&raw);
    }
}

fn is_hidden_by_us(raw: isize) -> bool {
    hidden_set().lock().is_ok_and(|s| s.contains(&raw))
}

fn write_file_atomic(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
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

fn parse_hidden_state(raw: &str) -> Vec<isize> {
    serde_json::from_str::<Vec<isize>>(raw).unwrap_or_default()
}

pub fn persist_hidden_windows() {
    let list: Vec<isize> = hidden_set()
        .lock()
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default();
    let path = hidden_state_path();
    if list.is_empty() {
        let _ = std::fs::remove_file(&path);
    } else if let Ok(json) = serde_json::to_vec(&list) {
        let _ = write_file_atomic(&path, &json);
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
        for h in parse_hidden_state(&raw) {
            unhide_hwnd(h);
        }
    }
    unhide_all_tracked();
    taskbar::restore_on_exit();
}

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

fn focus_window_reliable(hwnd: HWND) {
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        let cur_tid = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(hwnd, None);

        let attach_fg =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attach_target = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attach_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attach_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

fn rect_to_wm(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn get_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn get_process_name(hwnd: HWND) -> (u32, String) {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return (0, String::new());
    }
    let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (pid, String::new());
    };
    let mut buf = [0u16; 520];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_h,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { CloseHandle(proc_h) };
    if ok.is_err() || size == 0 {
        return (pid, String::new());
    }
    let full = OsString::from_wide(&buf[..size as usize]);
    let name = full
        .to_string_lossy()
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_string();
    (pid, name)
}

fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr.is_ok() && cloaked != 0
}

fn extended_frame_rect(hwnd: HWND) -> Option<RECT> {
    let mut frame = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr.is_ok() && frame.right > frame.left && frame.bottom > frame.top {
        Some(frame)
    } else {
        let mut wr = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut wr) }.is_ok()
            && wr.right > wr.left
            && wr.bottom > wr.top
        {
            Some(wr)
        } else {
            None
        }
    }
}

fn invisible_frame_insets(hwnd: HWND) -> (i32, i32, i32, i32) {
    let mut wr = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut wr) }.is_err() {
        return (0, 0, 0, 0);
    }
    let mut frame = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr.is_err() {
        return (0, 0, 0, 0);
    }
    (
        (frame.left - wr.left).clamp(-24, 24),
        (frame.top - wr.top).clamp(-24, 24),
        (wr.right - frame.right).clamp(-24, 24),
        (wr.bottom - frame.bottom).clamp(-24, 24),
    )
}

fn query_min_track_size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut mmi = MINMAXINFO::default();
    let mut result: usize = 0;
    // Short timeout avoids stalling the WM thread on hung or UIPI-protected windows.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(&mut mmi as *mut MINMAXINFO as isize),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        )
    };
    if ok.0 == 0 || (mmi.ptMinTrackSize.x <= 0 && mmi.ptMinTrackSize.y <= 0) {
        return None;
    }
    let (li, ti, ri, bi) = invisible_frame_insets(hwnd);
    Some((
        (mmi.ptMinTrackSize.x - li - ri).max(0),
        (mmi.ptMinTrackSize.y - ti - bi).max(0),
    ))
}

/// Returns an updated `(min_w, min_h)` when an actual frame exceeds its requested cell
/// (from a fresh `WM_GETMINMAXINFO` or a position-accepted Win32 clamp).
fn detect_clamped_min_size(
    requested: Rect,
    actual: Rect,
    current_min: (i32, i32),
    queried_min: Option<(i32, i32)>,
) -> Option<(i32, i32)> {
    let mut next = current_min;
    if let Some((qw, qh)) = queried_min {
        next = (next.0.max(qw), next.1.max(qh));
    }
    let pos_accepted =
        (actual.left - requested.left).abs() <= 2 && (actual.top - requested.top).abs() <= 2;
    if pos_accepted {
        if actual.width() > requested.width() + 2 {
            next.0 = next.0.max(actual.width());
        }
        if actual.height() > requested.height() + 2 {
            next.1 = next.1.max(actual.height());
        }
    }
    (next != current_min).then_some(next)
}

fn query_corner_radius(hwnd: HWND) -> Option<f32> {
    // DWM_WINDOW_CORNER_PREFERENCE: 0=Default, 1=DoNotRound, 2=Round, 3=RoundSmall
    let mut pref: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &mut pref as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if hr.is_err() {
        return None;
    }
    match pref {
        1 => Some(0.0),
        2 => Some(8.0),
        3 => Some(4.0),
        _ => None,
    }
}

fn current_monitors() -> Vec<MonitorRect> {
    let mut list: Vec<MonitorRect> = enum_monitors()
        .into_iter()
        .map(|m| MonitorRect {
            id: m.device_name.clone(),
            device_name: m.device_name,
            rect: Rect {
                left: m.left,
                top: m.top,
                right: m.right,
                bottom: m.bottom,
            },
            dpi: m.dpi,
            is_primary: m.is_primary,
        })
        .collect();
    list.sort_by_key(|m| (m.rect.left, m.rect.top));
    list
}

fn evaluate_window_eligibility(
    hwnd: HWND,
    cfg: &WmConfig,
    ignored_uipi: &HashSet<isize>,
) -> Option<(RuleAction, String, String, Rect)> {
    let raw = hwnd.0 as isize;
    if raw == 0 || ignored_uipi.contains(&raw) {
        return None;
    }
    let style;
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if (style & WS_CHILD.0) != 0 {
            return None;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & (WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return None;
        }
        let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
        if is_tool && !is_app {
            return None;
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() && !is_app {
            return None;
        }
    }

    if is_cloaked(hwnd) {
        return None;
    }

    let (pid, proc_name) = get_process_name(hwnd);
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let cls = get_window_class(hwnd);
    let title = get_window_title(hwnd);
    let mut action = evaluate_rules(
        &WindowMatchInfo {
            process: &proc_name,
            class: &cls,
            title: &title,
        },
        cfg,
    );
    if action == RuleAction::Ignore {
        return None;
    }
    if action == RuleAction::Tiling && (style & WS_THICKFRAME.0) == 0 {
        action = RuleAction::Floating;
    }

    let rect = extended_frame_rect(hwnd)
        .map(rect_to_wm)
        .unwrap_or_default();
    if !unsafe { IsIconic(hwnd).as_bool() } && (rect.width() < 40 || rect.height() < 40) {
        return None;
    }

    Some((action, title, proc_name, rect))
}

fn spawn_shell_exec(command: String) {
    let _ = thread::Builder::new()
        .name("frostbar-exec".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let trimmed = command.trim();
            let (file, args) = split_command_line(trimmed);
            let file_w: Vec<u16> = file.encode_utf16().chain(std::iter::once(0)).collect();
            let args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
            let params = if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(args_w.as_ptr())
            };
            let _ = ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(file_w.as_ptr()),
                params,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            CoUninitialize();
        });
}

fn split_command_line(cmd: &str) -> (String, String) {
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    match cmd.split_once(char::is_whitespace) {
        Some((exe, args)) => (exe.to_string(), args.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

/// Returns `true` when Windows auto-activates an off-workspace window as a fallback
/// right after switching to an empty workspace or dismissing an ignored overlay.
pub fn should_ignore_empty_ws_fallback(
    focused_hwnd_is_none: bool,
    win_in_focused_ws: bool,
    in_switch_guard: bool,
    after_overlay: bool,
    cursor_in_window: bool,
    mouse_button_down: bool,
) -> bool {
    if !focused_hwnd_is_none || win_in_focused_ws {
        return false;
    }
    if in_switch_guard && !(cursor_in_window && mouse_button_down) {
        return true;
    }
    after_overlay && !cursor_in_window
}

fn cursor_inside_window(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    let Some(r) = extended_frame_rect(hwnd) else {
        return false;
    };
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

fn any_mouse_button_down() -> bool {
    unsafe {
        GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_MBUTTON.0 as i32) < 0
    }
}

fn is_task_switcher_class(cls: &str) -> bool {
    cls.eq_ignore_ascii_case("MultitaskingViewFrame")
        || cls.eq_ignore_ascii_case("TaskSwitcherWnd")
        || cls.eq_ignore_ascii_case("XamlExplorerHostIslandWindow")
}

struct WmRuntime {
    state: Arc<AppState>,
    cfg: WmConfig,
    tree: WmTree,
    rx: mpsc::Receiver<WmCommand>,
    hk_handle: crate::wm::hotkeys::HotkeyHandle,
    resize_mode: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    ignored_uipi: HashSet<isize>,
    last_borders: Vec<BorderTarget>,
    in_movesize: bool,
    suppress_events: bool,
    last_focus_mon_id: Option<String>,
    /// Tracks windows we placed so we preserve normal/restored sizing properly.
    last_placed_rects: HashMap<isize, Rect>,
    empty_ws_guard_until: Option<Instant>,
    overlay_over_empty_ws: bool,
}

thread_local! {
    static WM_RT: RefCell<Option<WmRuntime>> = const { RefCell::new(None) };
}

impl WmRuntime {
    fn arm_empty_ws_guard_if_needed(&mut self) {
        if self.tree.focused_hwnd.is_none() {
            self.empty_ws_guard_until = Some(Instant::now() + Duration::from_millis(500));
            let fg = unsafe { GetForegroundWindow().0 as isize };
            if self.tree.windows.contains_key(&fg) {
                let shell = unsafe { GetShellWindow() };
                if !shell.0.is_null() {
                    self.suppress_events = true;
                    focus_window_reliable(shell);
                    self.suppress_events = false;
                }
            }
        }
    }

    fn sync_flags(&self) {
        self.resize_mode.store(
            self.tree.binding_mode.as_deref() == Some("resize"),
            Ordering::Release,
        );
        self.paused.store(self.tree.paused, Ordering::Release);
    }

    fn publish_state(&self) {
        let gs = self.tree.to_glaze_state();
        if let Ok(mut guard) = self.state.glaze.write() {
            *guard = gs;
        }
        self.state.notify(DIRTY_GLAZEWM);
        self.sync_flags();
    }

    fn publish_borders(&mut self, force_zorder: bool) {
        let enabled = self
            .state
            .live_borders_cfg
            .read()
            .ok()
            .and_then(|c| c.enabled)
            .unwrap_or(true);
        let targets = if !enabled || self.tree.paused {
            Vec::new()
        } else {
            let mut list = Vec::new();
            for mon in &self.tree.monitors {
                let Some(ws_name) = self.tree.displayed_ws.get(&mon.id) else {
                    continue;
                };
                let Some(ws) = self.tree.workspaces.get(ws_name) else {
                    continue;
                };
                for hwnd_raw in ws.all_hwnds() {
                    let Some(w) = self.tree.windows.get(&hwnd_raw) else {
                        continue;
                    };
                    if matches!(w.mode, WindowMode::Fullscreen | WindowMode::Minimized) {
                        continue;
                    }
                    let hwnd = HWND(hwnd_raw as _);
                    unsafe {
                        if !IsWindow(hwnd).as_bool()
                            || !IsWindowVisible(hwnd).as_bool()
                            || IsIconic(hwnd).as_bool()
                        {
                            continue;
                        }
                        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                        if (ex & WS_EX_TOPMOST.0) != 0 {
                            continue;
                        }
                    }
                    let Some(frame) = extended_frame_rect(hwnd) else {
                        continue;
                    };
                    if frame.right - frame.left < 40 || frame.bottom - frame.top < 40 {
                        continue;
                    }
                    list.push(BorderTarget {
                        hwnd: hwnd_raw,
                        rect: [frame.left, frame.top, frame.right, frame.bottom],
                        dpi: mon.dpi,
                        is_focused: self.tree.focused_hwnd == Some(hwnd_raw),
                        corner_radius: query_corner_radius(hwnd),
                    });
                }
            }
            // Keep focused border first, cap overlay count for low RAM.
            list.sort_by_key(|b| if b.is_focused { 0u8 } else { 1u8 });
            list.truncate(12);
            list
        };

        if force_zorder || targets != self.last_borders {
            self.last_borders = targets.clone();
            if let Ok(mut guard) = self.state.borders.write() {
                *guard = targets;
            }
            self.state.notify(DIRTY_BORDERS);
        }
    }

    fn refresh_displayed_min_sizes(&mut self) {
        let mut to_query = Vec::new();
        for mon in &self.tree.monitors {
            let Some(ws_name) = self.tree.displayed_ws.get(&mon.id) else {
                continue;
            };
            let Some(ws) = self.tree.workspaces.get(ws_name) else {
                continue;
            };
            if let Some(root) = &ws.root {
                let mut leaves = Vec::new();
                root.collect_leaves(&mut leaves);
                for raw in leaves {
                    if self.ignored_uipi.contains(&raw) {
                        continue;
                    }
                    if matches!(
                        self.tree.windows.get(&raw).map(|w| w.mode),
                        Some(WindowMode::Tiling)
                    ) {
                        to_query.push(raw);
                    }
                }
            }
        }
        for raw in to_query {
            let hwnd = HWND(raw as _);
            let can_query = unsafe {
                IsWindow(hwnd).as_bool()
                    && IsWindowVisible(hwnd).as_bool()
                    && !IsIconic(hwnd).as_bool()
            };
            if !can_query {
                continue;
            }
            if let Some((mw, mh)) = query_min_track_size(hwnd) {
                self.tree.set_min_size(raw, mw, mh);
            }
        }
    }

    fn apply_layout(&mut self, do_focus: bool, allow_cursor_jump: bool) {
        if self.tree.paused {
            self.publish_state();
            self.publish_borders(true);
            return;
        }
        self.suppress_events = true;
        self.refresh_displayed_min_sizes();
        let mut last_plan = None;

        for attempt in 0..3 {
            let plan = self.tree.compute_layout(&self.cfg);
            let mut removed_uipi = false;
            let mut need_relayout = false;

            // Defense-in-depth: never leave a minimized window on the displayed workspace hidden by us.
            for p in &plan.placements {
                if p.is_minimized && !self.ignored_uipi.contains(&p.hwnd) && is_hidden_by_us(p.hwnd)
                {
                    unmark_hidden(p.hwnd);
                    unhide_hwnd(p.hwnd);
                }
            }

            // 1. Show & position visible windows of target workspaces first (prevents flicker).
            let to_place: Vec<_> = plan
                .placements
                .iter()
                .filter(|p| p.visible && !self.ignored_uipi.contains(&p.hwnd))
                .collect();

            for p in &to_place {
                let hwnd = HWND(p.hwnd as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                unmark_hidden(p.hwnd);
                if !p.is_floating && !p.is_fullscreen && unsafe { IsZoomed(hwnd).as_bool() } {
                    self.last_placed_rects.remove(&p.hwnd);
                    unsafe {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                }
            }

            // Compute outer rects accounting for Windows invisible frame insets.
            let mut outer_rects: Vec<(isize, i32, i32, i32, i32, bool)> =
                Vec::with_capacity(to_place.len());
            for p in &to_place {
                let hwnd = HWND(p.hwnd as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                let (li, ti, ri, bi) = invisible_frame_insets(hwnd);
                let x = p.rect.left - li;
                let y = p.rect.top - ti;
                let w = (p.rect.width() + li + ri).max(80);
                let h = (p.rect.height() + ti + bi).max(60);
                let need_show = !unsafe { IsWindowVisible(hwnd).as_bool() };
                let unchanged = !need_show
                    && self
                        .last_placed_rects
                        .get(&p.hwnd)
                        .is_some_and(|r| *r == p.rect);
                if !unchanged || need_show {
                    outer_rects.push((p.hwnd, x, y, w, h, need_show));
                    self.last_placed_rects.insert(p.hwnd, p.rect);
                }
            }

            if !outer_rects.is_empty() {
                let mut batch_ok = false;
                unsafe {
                    if let Ok(mut hdwp) = BeginDeferWindowPos(outer_rects.len() as i32) {
                        let mut all_ok = true;
                        for &(raw, x, y, w, h, need_show) in &outer_rects {
                            let flags = SWP_NOACTIVATE
                                | SWP_NOZORDER
                                | SWP_FRAMECHANGED
                                | if need_show {
                                    SWP_SHOWWINDOW
                                } else {
                                    Default::default()
                                };
                            match DeferWindowPos(
                                hdwp,
                                HWND(raw as _),
                                HWND::default(),
                                x,
                                y,
                                w,
                                h,
                                flags,
                            ) {
                                Ok(next) => hdwp = next,
                                Err(_) => {
                                    all_ok = false;
                                    break;
                                }
                            }
                        }
                        if all_ok && EndDeferWindowPos(hdwp).is_ok() {
                            batch_ok = true;
                        }
                    }
                }
                if !batch_ok {
                    for &(raw, x, y, w, h, need_show) in &outer_rects {
                        let flags = SWP_NOACTIVATE
                            | SWP_NOZORDER
                            | SWP_FRAMECHANGED
                            | if need_show {
                                SWP_SHOWWINDOW
                            } else {
                                Default::default()
                            };
                        let res = unsafe {
                            SetWindowPos(HWND(raw as _), HWND::default(), x, y, w, h, flags)
                        };
                        if res.is_err() {
                            let err = unsafe { GetLastError() };
                            if err == ERROR_ACCESS_DENIED {
                                self.ignored_uipi.insert(raw);
                                self.last_placed_rects.remove(&raw);
                                if self.tree.remove_window(raw) {
                                    removed_uipi = true;
                                }
                            }
                        }
                    }
                }
            }

            // Verify actual DWM frames after placement so late/timed-out WM_GETMINMAXINFO clamps re-tile immediately.
            if !outer_rects.is_empty() {
                for p in &to_place {
                    if p.is_floating || p.is_fullscreen || self.ignored_uipi.contains(&p.hwnd) {
                        continue;
                    }
                    let hwnd = HWND(p.hwnd as _);
                    let checkable = unsafe {
                        IsWindow(hwnd).as_bool()
                            && IsWindowVisible(hwnd).as_bool()
                            && !IsIconic(hwnd).as_bool()
                            && !IsZoomed(hwnd).as_bool()
                    };
                    if !checkable {
                        continue;
                    }
                    let Some(frame) = extended_frame_rect(hwnd) else {
                        continue;
                    };
                    let actual = rect_to_wm(frame);
                    if actual.width() > p.rect.width() + 2 || actual.height() > p.rect.height() + 2
                    {
                        self.last_placed_rects.remove(&p.hwnd);
                        let cur_min = self
                            .tree
                            .windows
                            .get(&p.hwnd)
                            .map(|w| w.min_size)
                            .unwrap_or((0, 0));
                        let queried = query_min_track_size(hwnd);
                        if let Some((mw, mh)) =
                            detect_clamped_min_size(p.rect, actual, cur_min, queried)
                        {
                            if self.tree.set_min_size(p.hwnd, mw, mh) && attempt < 2 {
                                need_relayout = true;
                            }
                        }
                    }
                }
            }

            // 2. Focus target window before hiding previous workspace windows.
            if do_focus && attempt == 0 {
                if let Some(fh) = plan.focus_hwnd {
                    self.empty_ws_guard_until = None;
                    self.overlay_over_empty_ws = false;
                    focus_window_reliable(HWND(fh as _));
                } else {
                    self.empty_ws_guard_until = Some(Instant::now() + Duration::from_millis(350));
                    self.overlay_over_empty_ws = false;
                    let fg = unsafe { GetForegroundWindow().0 as isize };
                    if self.tree.windows.contains_key(&fg) || plan.hide_hwnds.contains(&fg) {
                        let shell = unsafe { GetShellWindow() };
                        if !shell.0.is_null() {
                            focus_window_reliable(shell);
                        }
                    }
                }
            }

            // 3. Hide windows on non-displayed workspaces.
            for raw in &plan.hide_hwnds {
                if self.ignored_uipi.contains(raw) {
                    continue;
                }
                let hwnd = HWND(*raw as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    continue;
                }
                if unsafe { IsWindowVisible(hwnd).as_bool() } {
                    mark_hidden(*raw);
                    self.last_placed_rects.remove(raw);
                    let res = unsafe {
                        SetWindowPos(
                            hwnd,
                            HWND::default(),
                            0,
                            0,
                            0,
                            0,
                            SWP_HIDEWINDOW
                                | SWP_NOACTIVATE
                                | SWP_NOMOVE
                                | SWP_NOSIZE
                                | SWP_NOZORDER,
                        )
                    };
                    if res.is_err() {
                        unmark_hidden(*raw);
                        let err = unsafe { GetLastError() };
                        if err == ERROR_ACCESS_DENIED {
                            self.ignored_uipi.insert(*raw);
                            if self.tree.remove_window(*raw) {
                                removed_uipi = true;
                            }
                        }
                    }
                }
            }

            last_plan = Some(plan);
            if !removed_uipi && !need_relayout {
                break;
            }
        }

        persist_hidden_windows();

        // Optional cursor jump on explicit monitor switch.
        let cur_mon_id = self.tree.focused_monitor().map(|m| m.id.clone());
        if let Some(plan) = last_plan {
            if allow_cursor_jump
                && self.cfg.cursor_jump
                && cur_mon_id.is_some()
                && cur_mon_id != self.last_focus_mon_id
            {
                let target_pt = plan
                    .focus_hwnd
                    .and_then(|fh| plan.placements.iter().find(|p| p.hwnd == fh))
                    .map(|p| p.rect.center())
                    .or_else(|| {
                        self.tree
                            .focused_monitor()
                            .map(|m| self.tree.usable_area(m, &self.cfg).center())
                    });
                if let Some((cx, cy)) = target_pt {
                    unsafe {
                        let _ = SetCursorPos(cx, cy);
                    }
                }
            }
        }
        self.last_focus_mon_id = cur_mon_id;

        self.suppress_events = false;
        self.publish_state();
        self.publish_borders(true);
    }

    fn scan_initial_windows(&mut self) {
        struct Ctx {
            hwnds: Vec<isize>,
        }
        unsafe extern "system" fn cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let ctx = &mut *(lparam.0 as *mut Ctx);
            ctx.hwnds.push(hwnd.0 as isize);
            BOOL(1)
        }
        let mut ctx = Ctx { hwnds: Vec::new() };
        unsafe {
            let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
        }

        let fg = unsafe { GetForegroundWindow().0 as isize };
        for raw in ctx.hwnds {
            let hwnd = HWND(raw as _);
            if let Some((action, title, proc_name, rect)) =
                evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
            {
                let floating = action == RuleAction::Floating;
                self.tree
                    .add_window(raw, title, proc_name, rect, floating, None);
                if unsafe { IsIconic(hwnd).as_bool() } {
                    self.tree.set_minimized(raw, true);
                }
            }
        }
        if self.tree.windows.contains_key(&fg) {
            self.tree.set_focus(fg);
        }
        self.apply_layout(false, false);
    }

    fn handle_win_event(&mut self, event: u32, hwnd: HWND) {
        if self.suppress_events {
            return;
        }
        let raw = hwnd.0 as isize;
        if raw == 0 {
            return;
        }
        match event {
            EVENT_SYSTEM_MOVESIZESTART => {
                self.in_movesize = true;
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                self.in_movesize = false;
                if let Some(win) = self.tree.windows.get(&raw).cloned() {
                    if let Some(frame) = extended_frame_rect(hwnd) {
                        let r = rect_to_wm(frame);
                        if matches!(win.mode, WindowMode::Floating(_)) {
                            self.tree.update_floating_rect(raw, r);
                            self.publish_borders(true);
                        } else {
                            // Re-snap tiled window back into its BSP cell.
                            self.last_placed_rects.remove(&raw);
                            self.apply_layout(false, false);
                        }
                    }
                }
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if self.tree.windows.contains_key(&raw) {
                    self.publish_borders(false);
                }
            }
            EVENT_OBJECT_NAMECHANGE => {
                if self.tree.windows.contains_key(&raw) {
                    let title = get_window_title(hwnd);
                    if self.tree.update_title(raw, title) {
                        self.publish_state();
                    }
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                let focused_dying = self.tree.focused_hwnd.is_some_and(|fh| {
                    let fhwnd = HWND(fh as _);
                    unsafe {
                        !IsWindow(fhwnd).as_bool()
                            || !IsWindowVisible(fhwnd).as_bool()
                            || IsIconic(fhwnd).as_bool()
                    }
                });
                let focused_empty_or_dying = self.tree.focused_hwnd.is_none() || focused_dying;
                if self.tree.windows.contains_key(&raw) {
                    let was_hidden = is_hidden_by_us(raw);
                    let is_vis = unsafe { IsWindowVisible(hwnd).as_bool() };
                    if !was_hidden || is_vis {
                        if !was_hidden {
                            let focused_ws = self.tree.focused_workspace_name();
                            let win_ws =
                                self.tree.windows.get(&raw).map(|w| w.workspace_id.as_str());
                            let win_in_focused_ws = win_ws == focused_ws.as_deref();
                            let in_switch_guard = focused_dying
                                || self
                                    .empty_ws_guard_until
                                    .is_some_and(|u| Instant::now() < u);
                            if should_ignore_empty_ws_fallback(
                                focused_empty_or_dying,
                                win_in_focused_ws,
                                in_switch_guard,
                                self.overlay_over_empty_ws,
                                cursor_inside_window(hwnd),
                                any_mouse_button_down(),
                            ) {
                                self.empty_ws_guard_until =
                                    Some(Instant::now() + Duration::from_millis(500));
                                self.overlay_over_empty_ws = false;
                                let shell = unsafe { GetShellWindow() };
                                if !shell.0.is_null() {
                                    self.suppress_events = true;
                                    focus_window_reliable(shell);
                                    self.suppress_events = false;
                                }
                                return;
                            }
                            self.empty_ws_guard_until = None;
                            self.overlay_over_empty_ws = false;
                        }
                        if was_hidden {
                            unmark_hidden(raw);
                            persist_hidden_windows();
                        }
                        let unminimized = !unsafe { IsIconic(hwnd).as_bool() }
                            && self.tree.set_minimized(raw, false);
                        if unminimized {
                            self.last_placed_rects.remove(&raw);
                        }
                        let prev_ws = self.tree.focused_workspace_name();
                        if self.tree.set_focus(raw) || unminimized {
                            let next_ws = self.tree.focused_workspace_name();
                            if prev_ws != next_ws || unminimized {
                                self.apply_layout(false, false);
                            } else {
                                self.publish_state();
                                self.publish_borders(true);
                            }
                        }
                    }
                } else {
                    let mut added = false;
                    if let Some((action, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        if !self.in_movesize {
                            let floating = action == RuleAction::Floating;
                            let ws_target = self.tree.focused_workspace_name();
                            if self.tree.add_window(
                                raw,
                                title,
                                proc_name,
                                rect,
                                floating,
                                ws_target.as_deref(),
                            ) {
                                self.empty_ws_guard_until = None;
                                self.overlay_over_empty_ws = false;
                                added = true;
                                self.apply_layout(false, false);
                            }
                        }
                    }
                    if !added {
                        if focused_empty_or_dying {
                            let cls = get_window_class(hwnd);
                            if is_task_switcher_class(&cls) {
                                self.overlay_over_empty_ws = false;
                                self.empty_ws_guard_until = None;
                            } else if !cls.eq_ignore_ascii_case("Progman")
                                && !cls.eq_ignore_ascii_case("WorkerW")
                            {
                                self.overlay_over_empty_ws = true;
                            }
                        }
                        self.publish_borders(true);
                    }
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                if is_hidden_by_us(raw) {
                    return;
                }
                if !self.tree.windows.contains_key(&raw) {
                    if let Some((action, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        let floating = action == RuleAction::Floating;
                        let ws_target = self.tree.focused_workspace_name();
                        if self.tree.add_window(
                            raw,
                            title,
                            proc_name,
                            rect,
                            floating,
                            ws_target.as_deref(),
                        ) {
                            self.empty_ws_guard_until = None;
                            self.overlay_over_empty_ws = false;
                            self.apply_layout(false, false);
                        }
                    } else if self.tree.focused_hwnd.is_none()
                        && unsafe { IsWindowVisible(hwnd).as_bool() }
                        && !is_cloaked(hwnd)
                    {
                        let cls = get_window_class(hwnd);
                        if !is_task_switcher_class(&cls)
                            && !cls.eq_ignore_ascii_case("Progman")
                            && !cls.eq_ignore_ascii_case("WorkerW")
                            && !cls.eq_ignore_ascii_case("FrostBar")
                            && !cls.eq_ignore_ascii_case("FrostBarBorder")
                            && !cls.eq_ignore_ascii_case("FrostBarTooltip")
                        {
                            self.overlay_over_empty_ws = true;
                        }
                    }
                } else {
                    self.publish_borders(false);
                }
            }
            EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if is_hidden_by_us(raw) {
                    return;
                }
                if self.tree.remove_window(raw) {
                    self.last_placed_rects.remove(&raw);
                    self.apply_layout(false, false);
                    self.arm_empty_ws_guard_if_needed();
                }
            }
            EVENT_OBJECT_DESTROY => {
                unmark_hidden(raw);
                self.last_placed_rects.remove(&raw);
                if self.tree.remove_window(raw) {
                    persist_hidden_windows();
                    self.apply_layout(false, false);
                    self.arm_empty_ws_guard_if_needed();
                }
            }
            EVENT_SYSTEM_MINIMIZESTART if self.tree.set_minimized(raw, true) => {
                self.last_placed_rects.remove(&raw);
                self.apply_layout(false, false);
                self.arm_empty_ws_guard_if_needed();
            }
            EVENT_SYSTEM_MINIMIZEEND if self.tree.set_minimized(raw, false) => {
                unmark_hidden(raw);
                self.empty_ws_guard_until = None;
                self.overlay_over_empty_ws = false;
                self.tree.set_focus(raw);
                self.last_placed_rects.remove(&raw);
                self.apply_layout(false, false);
            }
            _ => {}
        }
    }

    fn prune_dead_windows(&mut self) {
        let stale: Vec<isize> = self
            .tree
            .windows
            .iter()
            .filter_map(|(&raw, win)| {
                let hwnd = HWND(raw as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    return Some(raw);
                }
                let is_displayed = self
                    .tree
                    .workspaces
                    .get(&win.workspace_id)
                    .is_some_and(|ws| {
                        self.tree
                            .displayed_ws
                            .get(&ws.monitor_id)
                            .is_some_and(|d| d == &win.workspace_id)
                    });
                if is_displayed
                    && !matches!(win.mode, WindowMode::Minimized)
                    && !is_hidden_by_us(raw)
                {
                    let vis = unsafe { IsWindowVisible(hwnd).as_bool() };
                    if !vis || is_cloaked(hwnd) {
                        return Some(raw);
                    }
                }
                None
            })
            .collect();
        let mut changed = false;
        for raw in stale {
            unmark_hidden(raw);
            self.last_placed_rects.remove(&raw);
            changed |= self.tree.remove_window(raw);
        }
        if let Ok(mut s) = hidden_set().lock() {
            s.retain(|&raw| unsafe { IsWindow(HWND(raw as _)).as_bool() });
        }
        if changed {
            persist_hidden_windows();
            self.apply_layout(false, false);
            return;
        }
        // Self-heal displayed tiled windows that grew past their cell after initial launch.
        let mut min_changed = false;
        if !self.tree.paused && !self.in_movesize {
            let candidates: Vec<(isize, Rect, (i32, i32))> = self
                .tree
                .windows
                .iter()
                .filter_map(|(&raw, win)| {
                    if !matches!(win.mode, WindowMode::Tiling) || self.ignored_uipi.contains(&raw) {
                        return None;
                    }
                    let is_displayed =
                        self.tree
                            .workspaces
                            .get(&win.workspace_id)
                            .is_some_and(|ws| {
                                self.tree
                                    .displayed_ws
                                    .get(&ws.monitor_id)
                                    .is_some_and(|d| d == &win.workspace_id)
                            });
                    if !is_displayed {
                        return None;
                    }
                    let placed = self.last_placed_rects.get(&raw).copied()?;
                    Some((raw, placed, win.min_size))
                })
                .collect();
            for (raw, placed, cur_min) in candidates {
                let hwnd = HWND(raw as _);
                let checkable = unsafe {
                    IsWindow(hwnd).as_bool()
                        && IsWindowVisible(hwnd).as_bool()
                        && !IsIconic(hwnd).as_bool()
                        && !IsZoomed(hwnd).as_bool()
                };
                if !checkable {
                    continue;
                }
                let Some(frame) = extended_frame_rect(hwnd) else {
                    continue;
                };
                let actual = rect_to_wm(frame);
                if actual.width() > placed.width() + 2 || actual.height() > placed.height() + 2 {
                    let queried = query_min_track_size(hwnd);
                    if let Some((mw, mh)) =
                        detect_clamped_min_size(placed, actual, cur_min, queried)
                    {
                        min_changed |= self.tree.set_min_size(raw, mw, mh);
                    }
                }
            }
        }
        if min_changed {
            self.apply_layout(false, false);
        } else {
            self.publish_borders(false);
        }
    }

    fn drain_commands(&mut self) -> bool {
        let mut quit = false;
        while let Ok(cmd) = self.rx.try_recv() {
            if self.handle_command(cmd) {
                quit = true;
            }
        }
        quit
    }

    fn handle_command(&mut self, cmd: WmCommand) -> bool {
        match cmd {
            WmCommand::Shutdown => {
                unhide_all_tracked();
                return true;
            }
            WmCommand::WmExit => {
                unhide_all_tracked();
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                return true;
            }
            WmCommand::OpenWallpapers => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_WALLPAPERS, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenPalette => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_OPEN_PALETTE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::ShellExec(command) => {
                let resolved = if command == "__TERMINAL__" {
                    self.cfg.terminal.clone()
                } else {
                    command
                };
                spawn_shell_exec(resolved);
            }
            WmCommand::ReloadConfig => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_RELOAD_CONFIG, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::ApplyReloadedConfig => {
                self.cfg = self.state.config_snapshot().wm;
                self.tree.update_config(&self.cfg);
                let (km, _) = crate::wm::hotkeys::compile_keybindings(&self.cfg.keybindings);
                self.hk_handle.update_keymap(km);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::DisplayChanged | WmCommand::SystemResumed => {
                if matches!(cmd, WmCommand::SystemResumed) {
                    self.hk_handle.reinstall();
                }
                let mons = current_monitors();
                self.tree.sync_monitors(mons);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::Redraw => {
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::FocusDirection(dir) => {
                if self.tree.focus_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveDirection(dir) => {
                if self.tree.move_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::Resize { dw_pct, dh_pct } => {
                if self.tree.resize_focused(dw_pct, dh_pct) {
                    self.apply_layout(false, false);
                }
            }
            WmCommand::FocusWorkspace(name) => {
                if self.tree.focus_workspace(&name) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveToWorkspace { name, follow } => {
                if let Some(fh) = self.tree.focused_hwnd {
                    if self.tree.move_window_to_workspace(fh, &name, follow) {
                        self.apply_layout(true, true);
                    }
                }
            }
            WmCommand::FocusNextActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusPrevActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(-1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusRecentWorkspace => {
                if self.tree.focus_recent_workspace() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveWorkspaceDirection(dir) => {
                if self.tree.move_workspace_direction(dir) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusContainerId(raw) => {
                if self.tree.set_focus(raw) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::ToggleTilingDir => {
                self.tree.toggle_tiling_dir();
                self.publish_state();
            }
            WmCommand::ToggleFloating { centered } => {
                if self.tree.toggle_floating(centered, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::SetTiling => {
                if self.tree.set_tiling() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleFullscreen => {
                if self.tree.toggle_fullscreen() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleMinimized => {
                if let Some((raw, minimize)) = self.tree.toggle_minimized_focused() {
                    if !minimize {
                        unmark_hidden(raw);
                        self.last_placed_rects.remove(&raw);
                    }
                    unsafe {
                        let _ = ShowWindow(
                            HWND(raw as _),
                            if minimize { SW_MINIMIZE } else { SW_RESTORE },
                        );
                    }
                    self.apply_layout(true, false);
                }
            }
            WmCommand::CloseFocused => {
                if let Some(fh) = self.tree.focused_hwnd {
                    unsafe {
                        let _ = PostMessageW(HWND(fh as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::CycleFocus => {
                if self.tree.cycle_focus() {
                    self.apply_layout(true, false);
                }
            }
            WmCommand::TogglePause => {
                self.tree.toggle_pause();
                self.publish_state();
                self.publish_borders(true);
                if !self.tree.paused {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::EnableBindingMode(name) => {
                self.tree.set_binding_mode(Some(name));
                self.publish_state();
            }
            WmCommand::DisableBindingMode(name) => {
                if self.tree.binding_mode.as_deref() == Some(name.as_str()) {
                    self.tree.set_binding_mode(None);
                    self.publish_state();
                }
            }
            WmCommand::ToggleDesktop => {
                if self.tree.toggle_desktop() {
                    self.apply_layout(true, true);
                }
            }
        }
        false
    }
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
    match msg {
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
            }
            if let Some(hk) = self.hk_handle.take() {
                hk.stop();
            }
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
            WM_RT.with(|cell| {
                if let Ok(mut b) = cell.try_borrow_mut() {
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
                    crate::i18n::strings(state.lang()).toast_cfg_bad_keys,
                    true,
                    3500,
                );
            }
            let hk_handle = crate::wm::hotkeys::spawn(hk_sender, hk_resize, hk_paused, initial_km);
            guard.hk_handle = Some(hk_handle.clone());
            let mons = current_monitors();
            let tree = WmTree::new(mons, &cfg);
            let mut rt = WmRuntime {
                state,
                cfg,
                tree,
                rx,
                hk_handle: hk_handle.clone(),
                resize_mode,
                paused,
                ignored_uipi: HashSet::new(),
                last_borders: Vec::new(),
                in_movesize: false,
                suppress_events: false,
                last_focus_mon_id: None,
                last_placed_rects: HashMap::new(),
                empty_ws_guard_until: None,
                overlay_over_empty_ws: false,
            };
            rt.scan_initial_windows();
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

            let _ = SetTimer(hwnd, TIMER_PRUNE, 2000, None);
            guard.timer_armed = true;

            let mut msg = MSG::default();
            while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });

    sender
}

#[cfg(test)]
mod tests {
    use super::detect_clamped_min_size;
    use crate::wm::tree::Rect;

    #[test]
    fn clamped_min_size_updates_when_timeout_but_position_accepted() {
        let req = Rect {
            left: -435,
            top: -1034,
            right: 194,
            bottom: -8,
        };
        let actual = Rect {
            left: -435,
            top: -1034,
            right: 287,
            bottom: -8,
        };
        assert_eq!(
            detect_clamped_min_size(req, actual, (0, 0), None),
            Some((722, 0))
        );
    }

    #[test]
    fn clamped_min_size_ignores_unmoved_hung_window_without_mmi() {
        let req = Rect {
            left: -435,
            top: -1034,
            right: 194,
            bottom: -8,
        };
        let old_unmoved = Rect {
            left: -1072,
            top: -1034,
            right: -124,
            bottom: -8,
        };
        assert_eq!(
            detect_clamped_min_size(req, old_unmoved, (0, 0), None),
            None
        );
    }

    #[test]
    fn clamped_min_size_uses_queried_mmi_and_max_with_actual() {
        let req = Rect {
            left: 0,
            top: 0,
            right: 629,
            bottom: 1026,
        };
        let actual = Rect {
            left: 0,
            top: 0,
            right: 722,
            bottom: 1026,
        };
        assert_eq!(
            detect_clamped_min_size(req, actual, (0, 0), Some((700, 481))),
            Some((722, 481))
        );
    }

    #[test]
    fn atomic_write_preserves_prior_file_and_parses_corrupt_json() {
        let dir = std::env::temp_dir().join(format!("frostbar-ledger-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("hidden.json");
        super::write_file_atomic(&path, br#"[1,2,3]"#).expect("first write");
        assert_eq!(
            super::parse_hidden_state(&std::fs::read_to_string(&path).unwrap()),
            vec![1, 2, 3]
        );
        super::write_file_atomic(&path, br#"[4,5]"#).expect("overwrite");
        assert_eq!(
            super::parse_hidden_state(&std::fs::read_to_string(&path).unwrap()),
            vec![4, 5]
        );
        assert!(super::parse_hidden_state("{corrupt").is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
