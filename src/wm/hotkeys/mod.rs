mod display;
mod hook;
mod keymap;

pub use display::{effective_keybindings, format_key_combo, KeybindDisplayItem};
pub use hook::{is_injected_key_event, FROSTBAR_INJECTED_TAG};
pub use keymap::{
    compile_keybindings, match_hotkey, match_hotkey_ext, match_hotkey_with_map,
    match_mark_mode_key, parse_key_combo,
};

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU8, Ordering};
use std::sync::{Arc, RwLock};
use std::thread;

use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, HHOOK,
    MSG, PM_NOREMOVE, WH_KEYBOARD_LL, WM_APP, WM_QUIT,
};

use crate::wm::win32::BuiltinWmSender;
use crate::wm::WmCommand;

pub const WM_HOTKEY_REINSTALL: u32 = WM_APP + 1;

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

#[derive(Clone)]
pub struct HotkeyHandle {
    thread_id: Arc<AtomicU32>,
    keymap: Arc<RwLock<CustomKeymap>>,
    on_desk: Arc<AtomicBool>,
    workspace_alt_tab: Arc<AtomicBool>,
    clipboard_win_v: Arc<AtomicBool>,
    ipc_hwnd: Arc<AtomicIsize>,
    merge_mode: Arc<AtomicBool>,
    mark_mode: Arc<AtomicU8>, // 0 = off, 1 = mark-set, 2 = mark-jump
    resize_step_bits: Arc<AtomicU32>,
}

impl Default for HotkeyHandle {
    fn default() -> Self {
        Self {
            thread_id: Arc::new(AtomicU32::new(0)),
            keymap: Arc::new(RwLock::new(CustomKeymap::default())),
            on_desk: Arc::new(AtomicBool::new(false)),
            workspace_alt_tab: Arc::new(AtomicBool::new(false)),
            clipboard_win_v: Arc::new(AtomicBool::new(false)),
            ipc_hwnd: Arc::new(AtomicIsize::new(0)),
            merge_mode: Arc::new(AtomicBool::new(false)),
            mark_mode: Arc::new(AtomicU8::new(0)),
            resize_step_bits: Arc::new(AtomicU32::new(5.0_f32.to_bits())),
        }
    }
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

    pub fn set_workspace_alt_tab(&self, v: bool) {
        self.workspace_alt_tab.store(v, Ordering::Release);
    }

    pub fn set_clipboard_win_v(&self, v: bool) {
        self.clipboard_win_v.store(v, Ordering::Release);
    }

    pub fn set_ipc_hwnd(&self, h: isize) {
        self.ipc_hwnd.store(h, Ordering::Release);
    }

    pub fn set_merge_mode(&self, v: bool) {
        self.merge_mode.store(v, Ordering::Release);
    }

    pub fn set_mark_mode(&self, mode: u8) {
        self.mark_mode.store(mode, Ordering::Release);
    }

    pub fn set_resize_step(&self, step: f32) {
        let clamped = if step.is_finite() {
            step.clamp(1.0, 25.0)
        } else {
            5.0
        };
        self.resize_step_bits
            .store(clamped.to_bits(), Ordering::Release);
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
    active_popup: Arc<AtomicU8>,
    initial_keymap: CustomKeymap,
) -> HotkeyHandle {
    let thread_id = Arc::new(AtomicU32::new(0));
    let tid_clone = thread_id.clone();
    let keymap = Arc::new(RwLock::new(initial_keymap));
    let km_clone = keymap.clone();
    let on_desk = Arc::new(AtomicBool::new(false));
    let workspace_alt_tab = Arc::new(AtomicBool::new(false));
    let clipboard_win_v = Arc::new(AtomicBool::new(false));
    let switcher_active = Arc::new(AtomicBool::new(false));
    let ipc_hwnd = Arc::new(AtomicIsize::new(0));
    let merge_mode = Arc::new(AtomicBool::new(false));
    let mark_mode = Arc::new(AtomicU8::new(0));
    let resize_step_bits = Arc::new(AtomicU32::new(5.0_f32.to_bits()));
    let on_desk_clone = on_desk.clone();
    let workspace_alt_tab_clone = workspace_alt_tab.clone();
    let clipboard_win_v_clone = clipboard_win_v.clone();
    let switcher_active_clone = switcher_active.clone();
    let ipc_hwnd_clone = ipc_hwnd.clone();
    let merge_mode_clone = merge_mode.clone();
    let mark_mode_clone = mark_mode.clone();
    let resize_step_bits_clone = resize_step_bits.clone();

    let _ = thread::Builder::new()
        .name("frostbar-hotkeys".into())
        .spawn(move || unsafe {
            let tid = windows::Win32::System::Threading::GetCurrentThreadId();
            let mut msg = MSG::default();
            // Ensure the thread message queue exists before exposing `thread_id`.
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);

            hook::install_ctx(hook::HookCtx {
                sender,
                resize_mode,
                paused,
                active_popup,
                keymap: km_clone,
                on_desk: on_desk_clone,
                workspace_alt_tab: workspace_alt_tab_clone,
                clipboard_win_v: clipboard_win_v_clone,
                switcher_active: switcher_active_clone,
                ipc_hwnd: ipc_hwnd_clone,
                merge_mode: merge_mode_clone,
                mark_mode: mark_mode_clone,
                resize_step_bits: resize_step_bits_clone,
            });

            struct HookGuard(Option<HHOOK>);
            impl Drop for HookGuard {
                fn drop(&mut self) {
                    if let Some(hh) = self.0.take() {
                        unsafe {
                            let _ = UnhookWindowsHookEx(hh);
                        }
                    }
                    hook::clear_ctx();
                }
            }

            let hinst = GetModuleHandleW(None).unwrap_or_default();
            let mut guard = HookGuard(
                SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook::keyboard_hook_proc), hinst, 0).ok(),
            );
            if guard.0.is_some() {
                tid_clone.store(tid, Ordering::Release);
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if msg.message == WM_HOTKEY_REINSTALL {
                        if let Some(hh) = guard.0.take() {
                            let _ = UnhookWindowsHookEx(hh);
                        }
                        match SetWindowsHookExW(
                            WH_KEYBOARD_LL,
                            Some(hook::keyboard_hook_proc),
                            hinst,
                            0,
                        ) {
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
        workspace_alt_tab,
        clipboard_win_v,
        ipc_hwnd,
        merge_mode,
        mark_mode,
        resize_step_bits,
    }
}
