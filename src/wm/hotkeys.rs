use std::cell::RefCell;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_PACKET, VK_RCONTROL,
    VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE, VK_TAB,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, LLKHF_INJECTED, MSG,
    PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::core::state::{WM_SWITCHER_CANCEL, WM_SWITCHER_COMMIT, WM_SWITCHER_STEP};
use crate::wm::tree::Direction;
use crate::wm::win32::BuiltinWmSender;
use crate::wm::WmCommand;

pub const FROSTBAR_INJECTED_TAG: usize = 0xF505_7B4A;
pub const WM_HOTKEY_REINSTALL: u32 = WM_APP + 1;
const VK_UNASSIGNED_MASK: u16 = 0xE8;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub alt: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub lwin: bool,
    pub rwin: bool,
}

impl Modifiers {
    pub fn any_win(self) -> bool {
        self.lwin || self.rwin
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyCombo {
    pub alt: bool,
    pub shift: bool,
    pub ctrl: bool,
    pub win: bool,
    pub vk: u32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomKeymap {
    /// `Some(cmd)` overrides combo; `None` explicitly unbinds a default combo.
    pub entries: Vec<(KeyCombo, Option<WmCommand>)>,
}

pub fn parse_key_combo(raw: &str) -> Option<KeyCombo> {
    let mut alt = false;
    let mut shift = false;
    let mut ctrl = false;
    let mut win = false;
    let mut vk: Option<u32> = None;

    for part in raw.split('+') {
        let tok = part.trim().to_ascii_lowercase();
        if tok.is_empty() {
            return None;
        }
        match tok.as_str() {
            "alt" => alt = true,
            "shift" => shift = true,
            "ctrl" | "control" => ctrl = true,
            "win" | "super" | "lwin" | "rwin" => win = true,
            _ => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(parse_vk_token(&tok)?);
            }
        }
    }

    if !(alt || shift || ctrl || win) {
        return None;
    }
    Some(KeyCombo {
        alt,
        shift,
        ctrl,
        win,
        vk: vk?,
    })
}

fn parse_vk_token(tok: &str) -> Option<u32> {
    if tok.len() == 1 {
        let b = tok.as_bytes()[0];
        return match b {
            b'a'..=b'z' => Some((b - b'a' + b'A') as u32),
            b'0'..=b'9' => Some(b as u32),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b';' => Some(0xBA),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'`' => Some(0xC0),
            _ => None,
        };
    }
    match tok {
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "enter" | "return" => Some(0x0D),
        "space" => Some(0x20),
        "esc" | "escape" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "del" | "delete" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pgup" | "pageup" => Some(0x21),
        "pgdn" | "pagedown" => Some(0x22),
        "minus" => Some(0xBD),
        "plus" | "equal" => Some(0xBB),
        _ => {
            if let Some(num) = tok.strip_prefix('f') {
                let n = num.parse::<u32>().ok()?;
                if (1..=12).contains(&n) {
                    return Some(0x70 + n - 1);
                }
            }
            None
        }
    }
}

pub fn compile_keybindings(map: &BTreeMap<String, String>) -> (CustomKeymap, Vec<String>) {
    let mut entries = Vec::with_capacity(map.len());
    let mut invalid = Vec::new();
    for (combo_str, cmd_str) in map {
        let Some(combo) = parse_key_combo(combo_str) else {
            invalid.push(combo_str.clone());
            continue;
        };
        let trimmed = cmd_str.trim();
        if trimmed.is_empty() {
            entries.push((combo, None));
            continue;
        }
        match WmCommand::parse(trimmed) {
            Some(cmd) => entries.push((combo, Some(cmd))),
            None => invalid.push(combo_str.clone()),
        }
    }
    (CustomKeymap { entries }, invalid)
}

/// Pure hotkey matcher with optional custom override/unbind table.
/// Safety branches (`paused` and `resize_mode`) always use built-in defaults.
pub fn match_hotkey_with_map(
    vk: u32,
    mods: Modifiers,
    resize_mode: bool,
    paused: bool,
    terminal_cmd: &str,
    custom: Option<&CustomKeymap>,
) -> Option<WmCommand> {
    if paused || resize_mode {
        return match_hotkey(vk, mods, resize_mode, paused, terminal_cmd);
    }
    if let Some(km) = custom {
        for (combo, action) in &km.entries {
            if combo.vk == vk
                && combo.alt == mods.alt
                && combo.shift == mods.shift
                && combo.ctrl == mods.ctrl
                && combo.win == mods.any_win()
            {
                return match action {
                    Some(WmCommand::ShellExec(cmd)) if cmd == "__TERMINAL__" => {
                        Some(WmCommand::ShellExec(terminal_cmd.to_string()))
                    }
                    Some(cmd) => Some(cmd.clone()),
                    None => None,
                };
            }
        }
    }
    match_hotkey(vk, mods, resize_mode, paused, terminal_cmd)
}

/// Pure default hotkey matcher (Alt-based tiling WM keymap).
pub fn match_hotkey(
    vk: u32,
    mods: Modifiers,
    resize_mode: bool,
    paused: bool,
    terminal_cmd: &str,
) -> Option<WmCommand> {
    // Allow unpause / exit even while paused.
    if paused {
        if mods.alt && mods.shift && !mods.ctrl && !mods.any_win() {
            return match vk {
                0x50 => Some(WmCommand::TogglePause), // Alt+Shift+P
                0x45 => Some(WmCommand::WmExit),      // Alt+Shift+E
                _ => None,
            };
        }
        return None;
    }

    // Binding mode: resize
    if resize_mode {
        if !mods.alt && !mods.ctrl && !mods.any_win() {
            return match vk {
                0x48 | 0x25 => Some(WmCommand::Resize {
                    dw_pct: -2.0,
                    dh_pct: 0.0,
                }), // H / Left
                0x4C | 0x27 => Some(WmCommand::Resize {
                    dw_pct: 2.0,
                    dh_pct: 0.0,
                }), // L / Right
                0x4B | 0x26 => Some(WmCommand::Resize {
                    dw_pct: 0.0,
                    dh_pct: 2.0,
                }), // K / Up
                0x4A | 0x28 => Some(WmCommand::Resize {
                    dw_pct: 0.0,
                    dh_pct: -2.0,
                }), // J / Down
                0x1B | 0x0D => Some(WmCommand::DisableBindingMode("resize".into())), // Esc / Enter
                _ => None,
            };
        }
        if vk == VK_ESCAPE.0 as u32 {
            return Some(WmCommand::DisableBindingMode("resize".into()));
        }
        return None;
    }

    // Win+D (LWin or RWin) -> empty desktop toggle (keeps frostbar visible).
    if mods.any_win() && !mods.alt && !mods.ctrl && !mods.shift && vk == 0x44 {
        return Some(WmCommand::ToggleDesktop);
    }

    if !mods.alt || mods.ctrl || mods.any_win() {
        return None;
    }

    if mods.shift {
        return match vk {
            0x48 | 0x25 => Some(WmCommand::MoveDirection(Direction::Left)),
            0x4C | 0x27 => Some(WmCommand::MoveDirection(Direction::Right)),
            0x4B | 0x26 => Some(WmCommand::MoveDirection(Direction::Up)),
            0x4A | 0x28 => Some(WmCommand::MoveDirection(Direction::Down)),
            0x50 => Some(WmCommand::TogglePause),
            x if x == VK_SPACE.0 as u32 || x == 0x54 => {
                Some(WmCommand::ToggleFloating { centered: true })
            }
            0x51 => Some(WmCommand::CloseFocused),
            0x45 => Some(WmCommand::WmExit),
            0x52 => Some(WmCommand::ReloadConfig),
            0xBD => Some(WmCommand::MoveToScratchpad), // Alt+Shift+Minus
            0x47 => Some(WmCommand::CycleLayout),      // Alt+Shift+G
            0x4D => Some(WmCommand::SwapMaster),       // Alt+Shift+M
            0x42 => Some(WmCommand::BalanceTree),      // Alt+Shift+B
            0x55 => Some(WmCommand::FocusUrgentWorkspace), // Alt+Shift+U
            0x57 => Some(WmCommand::Redraw),
            0x31..=0x36 => Some(WmCommand::MoveToWorkspace {
                name: ((vk - 0x30) as u8).to_string(),
                follow: true,
            }),
            0x41 => Some(WmCommand::MoveWorkspaceDirection(Direction::Left)),
            0x46 => Some(WmCommand::MoveWorkspaceDirection(Direction::Right)),
            0x44 => Some(WmCommand::MoveWorkspaceDirection(Direction::Up)),
            0x53 => Some(WmCommand::MoveWorkspaceDirection(Direction::Down)),
            _ => None,
        };
    }

    match vk {
        0x48 | 0x25 => Some(WmCommand::FocusDirection(Direction::Left)),
        0x4C | 0x27 => Some(WmCommand::FocusDirection(Direction::Right)),
        0x4B | 0x26 => Some(WmCommand::FocusDirection(Direction::Up)),
        0x4A | 0x28 => Some(WmCommand::FocusDirection(Direction::Down)),
        0x55 => Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0,
        }),
        0x50 => Some(WmCommand::Resize {
            dw_pct: 2.0,
            dh_pct: 0.0,
        }),
        0x4F => Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 2.0,
        }),
        0x49 => Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: -2.0,
        }),
        0x52 => Some(WmCommand::EnableBindingMode("resize".into())),
        0x56 => Some(WmCommand::ToggleTilingDir),
        0x43 => Some(WmCommand::CycleFocus),
        0x54 => Some(WmCommand::SetTiling),
        0x46 => Some(WmCommand::ToggleFullscreen),
        0x4D => Some(WmCommand::ToggleMinimized),
        x if x == VK_RETURN.0 as u32 => Some(WmCommand::ShellExec(terminal_cmd.to_string())),
        0x53 => Some(WmCommand::FocusNextActiveWorkspace),
        0x41 => Some(WmCommand::FocusPrevActiveWorkspace),
        0x44 => Some(WmCommand::FocusRecentWorkspace),
        0x31..=0x36 => Some(WmCommand::FocusWorkspace(((vk - 0x30) as u8).to_string())),
        0x57 => Some(WmCommand::OpenWallpapers),
        0xBD => Some(WmCommand::ToggleScratchpad), // Alt+Minus
        x if x == VK_SPACE.0 as u32 => Some(WmCommand::OpenPalette), // Alt+Space (overridable/unbindable)
        _ => None,
    }
}

struct HookCtx {
    sender: BuiltinWmSender,
    resize_mode: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    keymap: Arc<RwLock<CustomKeymap>>,
    on_desk: Arc<AtomicBool>,
    switcher_active: Arc<AtomicBool>,
    ipc_hwnd: Arc<AtomicIsize>,
}

fn current_modifiers() -> Modifiers {
    unsafe {
        let down = |vk: VIRTUAL_KEY| GetAsyncKeyState(vk.0 as i32) < 0;
        Modifiers {
            alt: down(VK_LMENU) || down(VK_RMENU),
            shift: down(VK_LSHIFT) || down(VK_RSHIFT),
            ctrl: down(VK_LCONTROL) || down(VK_RCONTROL),
            lwin: down(VK_LWIN),
            rwin: down(VK_RWIN),
        }
    }
}

thread_local! {
    static HOOK_CTX: RefCell<Option<HookCtx>> = const { RefCell::new(None) };
}

fn send_unassigned_mask_key() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_UNASSIGNED_MASK),
                    dwExtraInfo: FROSTBAR_INJECTED_TAG,
                    ..Default::default()
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(VK_UNASSIGNED_MASK),
                    dwFlags: KEYEVENTF_KEYUP,
                    dwExtraInfo: FROSTBAR_INJECTED_TAG,
                    ..Default::default()
                },
            },
        },
    ];
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn is_injected_key_event(
    flags: KBDLLHOOKSTRUCT_FLAGS,
    extra_info: usize,
    vk_code: u32,
) -> bool {
    (flags.0 & LLKHF_INJECTED.0) != 0
        || extra_info == FROSTBAR_INJECTED_TAG
        || vk_code == VK_PACKET.0 as u32
}

unsafe extern "system" fn keyboard_hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let kb = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        // Ignore only our own mask-key injections, OS-injected events (`LLKHF_INJECTED`),
        // and IME Unicode packets (`VK_PACKET`), so Remote Desktop, macro pads, PowerToys,
        // and automated E2E key tests still work.
        let injected = is_injected_key_event(kb.flags, kb.dwExtraInfo, kb.vkCode);
        if !injected {
            let msg = wp.0 as u32;
            let vk = kb.vkCode;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

            // Always let Alt keyup reach Windows so Alt never gets stuck when the
            // built-in switcher commits.
            if is_up && (vk == VK_LMENU.0 as u32 || vk == VK_RMENU.0 as u32) {
                HOOK_CTX.with(|cell| {
                    if let Ok(borrow) = cell.try_borrow() {
                        if let Some(ctx) = borrow.as_ref() {
                            if ctx.switcher_active.swap(false, Ordering::AcqRel) {
                                let ipc = ctx.ipc_hwnd.load(Ordering::Acquire);
                                if ipc != 0 {
                                    unsafe {
                                        let _ = PostMessageW(
                                            HWND(ipc as _),
                                            WM_SWITCHER_COMMIT,
                                            WPARAM(0),
                                            LPARAM(0),
                                        );
                                    }
                                }
                            }
                        }
                    }
                });
            }

            if is_down {
                let switcher_result = HOOK_CTX.with(|cell| -> Option<LRESULT> {
                    let borrow = cell.try_borrow().ok()?;
                    let ctx = borrow.as_ref()?;
                    let ipc = ctx.ipc_hwnd.load(Ordering::Acquire);
                    if ipc == 0 {
                        return None;
                    }
                    if vk == VK_TAB.0 as u32 {
                        let mods = current_modifiers();
                        let active = ctx.switcher_active.load(Ordering::Acquire);
                        let on_desk = ctx.on_desk.load(Ordering::Acquire);
                        let paused = ctx.paused.load(Ordering::Acquire);
                        if mods.alt
                            && !mods.ctrl
                            && !mods.any_win()
                            && (on_desk || active)
                            && !paused
                        {
                            ctx.switcher_active.store(true, Ordering::Release);
                            let step_wp = WPARAM(if mods.shift { 1 } else { 0 });
                            unsafe {
                                let _ = PostMessageW(
                                    HWND(ipc as _),
                                    WM_SWITCHER_STEP,
                                    step_wp,
                                    LPARAM(0),
                                );
                            }
                            return Some(LRESULT(1));
                        }
                    } else if vk == VK_ESCAPE.0 as u32
                        && ctx.switcher_active.swap(false, Ordering::AcqRel)
                    {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(ipc as _),
                                WM_SWITCHER_CANCEL,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        return Some(LRESULT(1));
                    }
                    None
                });
                if let Some(result) = switcher_result {
                    return result;
                }

                let is_mod_key = vk == VK_LMENU.0 as u32
                    || vk == VK_RMENU.0 as u32
                    || vk == VK_LSHIFT.0 as u32
                    || vk == VK_RSHIFT.0 as u32
                    || vk == VK_LCONTROL.0 as u32
                    || vk == VK_RCONTROL.0 as u32
                    || vk == VK_LWIN.0 as u32
                    || vk == VK_RWIN.0 as u32;
                if !is_mod_key {
                    let mods = current_modifiers();
                    let swallow = HOOK_CTX.with(|cell| {
                        let Ok(borrow) = cell.try_borrow() else {
                            return false;
                        };
                        let Some(ctx) = borrow.as_ref() else {
                            return false;
                        };
                        let resize_mode = ctx.resize_mode.load(Ordering::Acquire);
                        let paused = ctx.paused.load(Ordering::Acquire);
                        // Never block the WH_KEYBOARD_LL hook thread waiting on a writer.
                        let km_guard = ctx.keymap.try_read().ok();
                        if let Some(cmd) = match_hotkey_with_map(
                            vk,
                            mods,
                            resize_mode,
                            paused,
                            "__TERMINAL__",
                            km_guard.as_deref(),
                        ) {
                            if mods.alt || mods.any_win() {
                                send_unassigned_mask_key();
                            }
                            ctx.sender.send(cmd);
                            return true;
                        }
                        false
                    });

                    if swallow {
                        return LRESULT(1);
                    }
                }
            }
        }
    }

    CallNextHookEx(HHOOK::default(), code, wp, lp)
}

#[derive(Clone, Default)]
pub struct HotkeyHandle {
    thread_id: Arc<AtomicU32>,
    keymap: Arc<RwLock<CustomKeymap>>,
    on_desk: Arc<AtomicBool>,
    ipc_hwnd: Arc<AtomicIsize>,
}

impl HotkeyHandle {
    pub fn thread_id(&self) -> u32 {
        self.thread_id.load(Ordering::Acquire)
    }

    pub fn update_keymap(&self, km: CustomKeymap) {
        if let Ok(mut g) = self.keymap.write() {
            *g = km;
        }
    }

    pub fn set_on_desk(&self, v: bool) {
        self.on_desk.store(v, Ordering::Release);
    }

    pub fn set_ipc_hwnd(&self, h: isize) {
        self.ipc_hwnd.store(h, Ordering::Release);
    }

    /// Reinstalls the low-level keyboard hook on the existing hotkey thread.
    pub fn reinstall(&self) -> bool {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid == 0 {
            return false;
        }
        unsafe { PostThreadMessageW(tid, WM_HOTKEY_REINSTALL, WPARAM(0), LPARAM(0)).is_ok() }
    }

    pub fn stop(&self) {
        let tid = self.thread_id.load(Ordering::Acquire);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
    }
}

pub fn spawn(
    sender: BuiltinWmSender,
    resize_mode: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    initial_keymap: CustomKeymap,
) -> HotkeyHandle {
    let thread_id = Arc::new(AtomicU32::new(0));
    let tid_clone = thread_id.clone();
    let keymap = Arc::new(RwLock::new(initial_keymap));
    let km_clone = keymap.clone();
    let on_desk = Arc::new(AtomicBool::new(false));
    let switcher_active = Arc::new(AtomicBool::new(false));
    let ipc_hwnd = Arc::new(AtomicIsize::new(0));
    let on_desk_clone = on_desk.clone();
    let switcher_active_clone = switcher_active.clone();
    let ipc_hwnd_clone = ipc_hwnd.clone();

    let _ = thread::Builder::new()
        .name("frostbar-hotkeys".into())
        .spawn(move || unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let mut msg = MSG::default();
            // Ensure the thread message queue exists before exposing `thread_id`.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

            HOOK_CTX.with(|cell| {
                *cell.borrow_mut() = Some(HookCtx {
                    sender,
                    resize_mode,
                    paused,
                    keymap: km_clone,
                    on_desk: on_desk_clone,
                    switcher_active: switcher_active_clone,
                    ipc_hwnd: ipc_hwnd_clone,
                });
            });

            struct HookGuard(Option<HHOOK>);
            impl Drop for HookGuard {
                fn drop(&mut self) {
                    if let Some(hh) = self.0.take() {
                        unsafe {
                            let _ = UnhookWindowsHookEx(hh);
                        }
                    }
                    HOOK_CTX.with(|cell| {
                        *cell.borrow_mut() = None;
                    });
                }
            }

            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let mut guard = HookGuard(
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinst, 0).ok(),
            );
            if guard.0.is_some() {
                tid_clone.store(tid, Ordering::Release);
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_HOTKEY_REINSTALL {
                        if let Some(hh) = guard.0.take() {
                            let _ = UnhookWindowsHookEx(hh);
                        }
                        match SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinst, 0)
                        {
                            Ok(new_hh) => guard.0 = Some(new_hh),
                            Err(_) => break,
                        }
                    }
                }
            }
            drop(guard);
            tid_clone.store(0, Ordering::Release);
        });

    HotkeyHandle {
        thread_id,
        keymap,
        on_desk,
        ipc_hwnd,
    }
}
