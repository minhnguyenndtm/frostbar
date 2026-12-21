use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use std::thread;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_PACKET, VK_RCONTROL,
    VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK,
    KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

use crate::wm::tree::Direction;
use crate::wm::win32::BuiltinWmSender;
use crate::wm::WmCommand;

pub const FROSTBAR_INJECTED_TAG: usize = 0xF505_7B4A;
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

/// Pure hotkey matcher mirroring `presets/glazewm/config.yaml`.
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
        _ => None,
    }
}

struct HookCtx {
    sender: BuiltinWmSender,
    resize_mode: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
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

unsafe extern "system" fn keyboard_hook_proc(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code >= 0 && lp.0 != 0 {
        let kb = &*(lp.0 as *const KBDLLHOOKSTRUCT);
        // Ignore only our own mask-key injections and IME Unicode packets (`VK_PACKET`),
        // so Remote Desktop, macro pads, PowerToys, and automated E2E key tests still work.
        let injected = kb.dwExtraInfo == FROSTBAR_INJECTED_TAG || kb.vkCode == VK_PACKET.0 as u32;
        if !injected {
            let msg = wp.0 as u32;
            let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
            if is_down {
                let vk = kb.vkCode;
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
                        if let Some(cmd) =
                            match_hotkey(vk, mods, resize_mode, paused, "__TERMINAL__")
                        {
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

pub struct HotkeyHandle {
    thread_id: Arc<AtomicU32>,
}

impl HotkeyHandle {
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
) -> HotkeyHandle {
    let thread_id = Arc::new(AtomicU32::new(0));
    let tid_clone = thread_id.clone();

    let _ = thread::Builder::new()
        .name("frostbar-hotkeys".into())
        .spawn(move || unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            tid_clone.store(tid, Ordering::Release);

            HOOK_CTX.with(|cell| {
                *cell.borrow_mut() = Some(HookCtx {
                    sender,
                    resize_mode,
                    paused,
                });
            });

            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_hook_proc), hinst, 0);
            if let Ok(hh) = hook {
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {}
                let _ = UnhookWindowsHookEx(hh);
            }

            HOOK_CTX.with(|cell| {
                *cell.borrow_mut() = None;
            });
            tid_clone.store(0, Ordering::Release);
        });

    HotkeyHandle { thread_id }
}
