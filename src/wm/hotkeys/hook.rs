use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    VIRTUAL_KEY, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_PACKET, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, PostMessageW, HHOOK, KBDLLHOOKSTRUCT, KBDLLHOOKSTRUCT_FLAGS, LLKHF_INJECTED,
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use super::{match_hotkey_ext, match_mark_mode_key, CustomKeymap, Modifiers};
use crate::core::state::{
    POPUP_NONE, WM_OPEN_CLIPBOARD, WM_SWITCHER_CANCEL, WM_SWITCHER_CLOSE, WM_SWITCHER_COMMIT,
    WM_SWITCHER_STEP,
};
use crate::wm::win32::BuiltinWmSender;
use crate::wm::WmCommand;

pub const FROSTBAR_INJECTED_TAG: usize = 0xF505_7B4A;
const VK_UNASSIGNED_MASK: u16 = 0xE8;

pub(super) struct HookCtx {
    pub(super) sender: BuiltinWmSender,
    pub(super) resize_mode: Arc<AtomicBool>,
    pub(super) paused: Arc<AtomicBool>,
    pub(super) active_popup: Arc<AtomicU8>,
    pub(super) keymap: Arc<RwLock<CustomKeymap>>,
    pub(super) on_desk: Arc<AtomicBool>,
    pub(super) workspace_alt_tab: Arc<AtomicBool>,
    pub(super) clipboard_win_v: Arc<AtomicBool>,
    pub(super) switcher_active: Arc<AtomicBool>,
    pub(super) ipc_hwnd: Arc<AtomicIsize>,
    pub(super) merge_mode: Arc<AtomicBool>,
    pub(super) mark_mode: Arc<AtomicU8>,
    pub(super) resize_step_bits: Arc<AtomicU32>,
}

thread_local! {
    static HOOK_CTX: RefCell<Option<HookCtx>> = const { RefCell::new(None) };
}

pub(super) fn install_ctx(ctx: HookCtx) {
    HOOK_CTX.with(|cell| {
        *cell.borrow_mut() = Some(ctx);
    });
}

pub(super) fn clear_ctx() {
    HOOK_CTX.with(|cell| {
        *cell.borrow_mut() = None;
    });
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

/// Keys that close the selected window while the Alt+Tab switcher is held open.
fn is_switcher_close_key(vk: u32) -> bool {
    vk == VK_DELETE.0 as u32 || vk == 0x57 // 'W'
}

/// Pure predicate deciding whether `VK_TAB` should be swallowed by the built-in Alt+Tab switcher.
/// When the switcher is already active, both `Alt+Tab` and `Alt+Shift+Tab` step it.
/// Otherwise only unshifted `Alt+Tab` opens the switcher on `0 Desk` or with `workspace_alt_tab`,
/// letting `Alt+Shift+Tab` fall through to the keymap (`OpenOverview`).
pub(super) fn should_intercept_alt_tab(
    mods: Modifiers,
    on_desk: bool,
    ws_alt_tab: bool,
    switcher_active: bool,
    paused: bool,
) -> bool {
    if paused || !mods.alt || mods.ctrl || mods.any_win() {
        return false;
    }
    if switcher_active {
        true
    } else {
        !mods.shift && (on_desk || ws_alt_tab)
    }
}

/// Suppresses WM modal key interception (`resize`, `merge`, `mark-set`, `mark-jump`)
/// whenever a FrostBar popup is open so typing, navigation, Enter, and Esc reach the popup.
pub(super) fn effective_modal_flags(
    popup_open: bool,
    resize_mode: bool,
    merge_mode: bool,
    mark_mode: u8,
) -> (bool, bool, u8) {
    if popup_open {
        (false, false, 0)
    } else {
        (resize_mode, merge_mode, mark_mode)
    }
}

/// Pure predicate for opt-in `Win+V` Clipboard History interception.
pub(super) fn is_clipboard_win_v_trigger(
    vk: u32,
    mods: Modifiers,
    enabled: bool,
    paused: bool,
) -> bool {
    enabled && !paused && vk == 0x56 && mods.any_win() && !mods.alt && !mods.ctrl && !mods.shift
}

/// Commands that replace or dismiss the active Alt+Tab switcher so releasing Alt
/// later must not send a stale `WM_SWITCHER_COMMIT` or hijack keys in the new popup.
pub(super) fn should_clear_switcher_on_cmd(cmd: &WmCommand) -> bool {
    matches!(
        cmd,
        WmCommand::OpenWallpapers
            | WmCommand::OpenPalette
            | WmCommand::OpenCheatsheet
            | WmCommand::OpenNotes
            | WmCommand::OpenOverview
            | WmCommand::OpenClipboard
            | WmCommand::OpenQuickSettings
            | WmCommand::OpenSwitcher
            | WmCommand::OpenSettings
            | WmCommand::OpenCalendar
            | WmCommand::OpenControl
            | WmCommand::OpenSystem
            | WmCommand::OpenMedia
            | WmCommand::ClosePopup
            | WmCommand::OpenNotifications
            | WmCommand::SwitchWindows
            | WmCommand::LockWorkstation
            | WmCommand::Screenshot
    )
}

pub(super) unsafe extern "system" fn keyboard_hook_proc(
    code: i32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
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
                        let ws_alt_tab = ctx.workspace_alt_tab.load(Ordering::Acquire);
                        let paused = ctx.paused.load(Ordering::Acquire);
                        if should_intercept_alt_tab(mods, on_desk, ws_alt_tab, active, paused) {
                            // Mask the swallowed Alt+Tab so releasing Alt won't focus app menu bars.
                            send_unassigned_mask_key();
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
                    } else if (vk == VK_DOWN.0 as u32 || vk == VK_UP.0 as u32)
                        && ctx.switcher_active.load(Ordering::Acquire)
                    {
                        let step_wp = WPARAM(if vk == VK_UP.0 as u32 { 1 } else { 0 });
                        unsafe {
                            let _ =
                                PostMessageW(HWND(ipc as _), WM_SWITCHER_STEP, step_wp, LPARAM(0));
                        }
                        return Some(LRESULT(1));
                    } else if is_switcher_close_key(vk)
                        && ctx.switcher_active.load(Ordering::Acquire)
                    {
                        unsafe {
                            let _ = PostMessageW(
                                HWND(ipc as _),
                                WM_SWITCHER_CLOSE,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                        return Some(LRESULT(1));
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
                        let popup_open = ctx.active_popup.load(Ordering::Acquire) != POPUP_NONE;
                        let (resize_mode, merge_mode, mark_mode) = effective_modal_flags(
                            popup_open,
                            ctx.resize_mode.load(Ordering::Acquire),
                            ctx.merge_mode.load(Ordering::Acquire),
                            ctx.mark_mode.load(Ordering::Acquire),
                        );
                        let resize_step =
                            f32::from_bits(ctx.resize_step_bits.load(Ordering::Acquire));
                        let paused = ctx.paused.load(Ordering::Acquire);
                        let win_v = ctx.clipboard_win_v.load(Ordering::Acquire);
                        if is_clipboard_win_v_trigger(vk, mods, win_v, paused) {
                            let ipc = ctx.ipc_hwnd.load(Ordering::Acquire);
                            if ipc != 0 {
                                ctx.switcher_active.store(false, Ordering::Release);
                                send_unassigned_mask_key();
                                unsafe {
                                    let _ = PostMessageW(
                                        HWND(ipc as _),
                                        WM_OPEN_CLIPBOARD,
                                        WPARAM(0),
                                        LPARAM(0),
                                    );
                                }
                                return true;
                            }
                        }
                        if !paused && mark_mode != 0 {
                            if let Some(cmd) = match_mark_mode_key(vk, mods, mark_mode == 2) {
                                ctx.mark_mode.store(0, Ordering::Release);
                                ctx.sender.send(cmd);
                                return true;
                            }
                        }
                        // Never block the WH_KEYBOARD_LL hook thread waiting on a writer.
                        let km_guard = ctx.keymap.try_read().ok();
                        if let Some(cmd) = match_hotkey_ext(
                            vk,
                            mods,
                            resize_mode,
                            merge_mode,
                            paused,
                            resize_step,
                            "__TERMINAL__",
                            km_guard.as_deref(),
                        ) {
                            if should_clear_switcher_on_cmd(&cmd) {
                                ctx.switcher_active.store(false, Ordering::Release);
                            }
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

#[cfg(test)]
mod switcher_close_tests {
    use super::{
        effective_modal_flags, is_clipboard_win_v_trigger, is_switcher_close_key,
        should_clear_switcher_on_cmd, should_intercept_alt_tab,
    };
    use crate::wm::hotkeys::{match_hotkey_ext, match_mark_mode_key, Modifiers};
    use crate::wm::WmCommand;

    #[test]
    fn del_and_w_close_only() {
        assert!(is_switcher_close_key(0x2E));
        assert!(is_switcher_close_key(0x57));
        assert!(!is_switcher_close_key(0x09));
    }

    #[test]
    fn alt_tab_intercept_matrix_preserves_overview_shortcut() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        let alt_ctrl = Modifiers {
            alt: true,
            ctrl: true,
            ..Default::default()
        };
        let alt_win = Modifiers {
            alt: true,
            lwin: true,
            ..Default::default()
        };

        // switcher_active = false, shift = false: intercepts only on 0 Desk or workspace_alt_tab.
        assert!(!should_intercept_alt_tab(alt, false, false, false, false));
        assert!(should_intercept_alt_tab(alt, true, false, false, false));
        assert!(should_intercept_alt_tab(alt, false, true, false, false));
        assert!(should_intercept_alt_tab(alt, true, true, false, false));

        // switcher_active = false, shift = true: never intercepts so Overview hotkey still fires.
        assert!(!should_intercept_alt_tab(
            alt_shift, false, false, false, false
        ));
        assert!(!should_intercept_alt_tab(
            alt_shift, true, false, false, false
        ));
        assert!(!should_intercept_alt_tab(
            alt_shift, false, true, false, false
        ));
        assert!(!should_intercept_alt_tab(
            alt_shift, true, true, false, false
        ));
        assert_eq!(
            match_hotkey_ext(0x09, alt_shift, false, false, false, 5.0, "wt", None),
            Some(WmCommand::OpenOverview)
        );

        // switcher_active = true: both forward Alt+Tab and reverse Alt+Shift+Tab step the switcher.
        assert!(should_intercept_alt_tab(alt, false, false, true, false));
        assert!(should_intercept_alt_tab(
            alt_shift, false, false, true, false
        ));
        assert!(should_intercept_alt_tab(alt_shift, true, true, true, false));

        // Paused or extra modifiers never intercept.
        assert!(!should_intercept_alt_tab(alt, true, true, true, true));
        assert!(!should_intercept_alt_tab(alt_shift, true, true, true, true));
        assert!(!should_intercept_alt_tab(alt_ctrl, true, true, true, false));
        assert!(!should_intercept_alt_tab(alt_win, true, true, true, false));
    }

    #[test]
    fn clipboard_win_v_requires_opt_in_and_clean_win_mod() {
        let win = Modifiers {
            lwin: true,
            ..Default::default()
        };
        assert!(is_clipboard_win_v_trigger(0x56, win, true, false));
        assert!(!is_clipboard_win_v_trigger(0x56, win, false, false));
        assert!(!is_clipboard_win_v_trigger(0x56, win, true, true));
        assert!(!is_clipboard_win_v_trigger(
            0x56,
            Modifiers {
                lwin: true,
                shift: true,
                ..Default::default()
            },
            true,
            false,
        ));
        assert!(!is_clipboard_win_v_trigger(0x43, win, true, false));
    }

    #[test]
    fn popup_open_bypasses_modal_modes_for_typing_and_navigation() {
        assert_eq!(
            effective_modal_flags(false, true, false, 0),
            (true, false, 0)
        );
        assert_eq!(
            effective_modal_flags(false, false, true, 0),
            (false, true, 0)
        );
        assert_eq!(
            effective_modal_flags(false, false, false, 1),
            (false, false, 1)
        );
        assert_eq!(
            effective_modal_flags(false, false, false, 2),
            (false, false, 2)
        );

        let (resize, merge, mark) = effective_modal_flags(true, true, true, 2);
        assert_eq!((resize, merge, mark), (false, false, 0));

        // Plain keys (h/j/k/l, a-z, arrows, Enter, Esc) must reach the popup instead of WM modes.
        let none = Modifiers::default();
        for vk in [
            0x48, 0x4A, 0x4B, 0x4C, // h, j, k, l
            0x41, 0x5A, // a, z
            0x25, 0x26, 0x27, 0x28, // arrow keys
            0x0D, 0x1B, // Enter, Esc
        ] {
            assert_eq!(
                match_hotkey_ext(vk, none, resize, merge, false, 5.0, "wt", None),
                None,
                "vk {vk:#x} must not be swallowed when popup is open"
            );
        }
        // Without popup open, resize/merge/mark still swallow those keys.
        assert_eq!(
            match_hotkey_ext(0x48, none, true, false, false, 5.0, "wt", None),
            Some(WmCommand::ResizeEdge {
                dx_pct: -5.0,
                dy_pct: 0.0
            })
        );
        assert_eq!(
            match_hotkey_ext(0x1B, none, false, true, false, 5.0, "wt", None),
            Some(WmCommand::DisableBindingMode("merge".into()))
        );
        assert_eq!(
            match_mark_mode_key(0x41, none, false),
            Some(WmCommand::MarkSet('a'))
        );
        // Regular global hotkeys (e.g. Alt+Space, Alt+Shift+Tab) remain reachable while a popup is open.
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        assert_eq!(
            match_hotkey_ext(0x20, alt, resize, merge, false, 5.0, "wt", None),
            Some(WmCommand::OpenPalette)
        );
        assert_eq!(
            match_hotkey_ext(0x09, alt_shift, resize, merge, false, 5.0, "wt", None),
            Some(WmCommand::OpenOverview)
        );
    }

    #[test]
    fn popup_commands_clear_switcher_active_flag() {
        for cmd in [
            WmCommand::OpenPalette,
            WmCommand::OpenNotes,
            WmCommand::OpenSettings,
            WmCommand::OpenQuickSettings,
            WmCommand::OpenOverview,
            WmCommand::OpenCheatsheet,
            WmCommand::OpenClipboard,
            WmCommand::OpenWallpapers,
            WmCommand::OpenCalendar,
            WmCommand::OpenControl,
            WmCommand::OpenSystem,
            WmCommand::OpenMedia,
            WmCommand::OpenSwitcher,
            WmCommand::ClosePopup,
            WmCommand::OpenNotifications,
            WmCommand::SwitchWindows,
            WmCommand::LockWorkstation,
            WmCommand::Screenshot,
        ] {
            assert!(
                should_clear_switcher_on_cmd(&cmd),
                "{cmd:?} should clear switcher_active"
            );
        }

        for cmd in [
            WmCommand::ToggleMute,
            WmCommand::ToggleMicMute,
            WmCommand::MediaToggle,
            WmCommand::ToggleDnd,
            WmCommand::AdjustVolume(5),
        ] {
            assert!(
                !should_clear_switcher_on_cmd(&cmd),
                "{cmd:?} should keep switcher_active"
            );
        }
    }

    #[test]
    fn kb22_kb23_hook_predicate_sequences() {
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Default::default()
        };
        let win = Modifiers {
            lwin: true,
            ..Default::default()
        };

        // KB-2.3: holding Alt+Tab activates switcher (Alt+Shift+Tab steps back),
        // then switching to another popup clears switcher_active so releasing Alt won't commit.
        for (vk, mods, expected) in [
            (0x20, alt, WmCommand::OpenPalette),
            (b'N' as u32, alt, WmCommand::OpenNotes),
            (0xBC, alt, WmCommand::OpenQuickSettings),
            (b'V' as u32, alt_shift, WmCommand::OpenClipboard),
            (0x09, alt_shift, WmCommand::OpenOverview),
        ] {
            assert!(should_intercept_alt_tab(alt_shift, true, true, true, false));
            let cmd = match_hotkey_ext(vk, mods, false, false, false, 5.0, "wt", None)
                .expect("expected popup command");
            assert_eq!(cmd, expected);
            assert!(should_clear_switcher_on_cmd(&cmd));
            assert!(!should_intercept_alt_tab(
                alt_shift, true, true, false, false
            ));
        }

        // KB-2.2: popup_open bypasses all modal flags while Win+V remains active when opted in.
        assert_eq!(
            effective_modal_flags(true, true, true, 2),
            (false, false, 0)
        );
        assert!(is_clipboard_win_v_trigger(0x56, win, true, false));
        // Paused blocks both Alt+Tab interception and Win+V even on 0 Desk.
        assert!(!should_intercept_alt_tab(alt, true, true, true, true));
        assert!(!is_clipboard_win_v_trigger(0x56, win, true, true));
    }
}
