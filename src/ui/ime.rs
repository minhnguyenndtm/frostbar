use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::{s, w};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub const WM_IME_STARTCOMPOSITION: u32 = 0x010D;
pub const WM_IME_ENDCOMPOSITION: u32 = 0x010E;
pub const WM_IME_COMPOSITION: u32 = 0x010F;

pub const GCS_COMPSTR: u32 = 0x0008;
pub const GCS_RESULTSTR: u32 = 0x0800;

const NI_COMPOSITIONSTR: u32 = 0x0015;
const CPS_CANCEL: u32 = 0x0004;
const MAX_IME_UTF16_UNITS: usize = 256;

type Himc = isize;
type FarProc = unsafe extern "system" fn() -> isize;
type ImmGetContextFn = unsafe extern "system" fn(*mut c_void) -> Himc;
type ImmReleaseContextFn = unsafe extern "system" fn(*mut c_void, Himc) -> i32;
type ImmGetCompositionStringWFn = unsafe extern "system" fn(Himc, u32, *mut c_void, u32) -> i32;
type ImmNotifyImeFn = unsafe extern "system" fn(Himc, u32, u32, u32) -> i32;

struct ImmApi {
    get_context: ImmGetContextFn,
    release_context: ImmReleaseContextFn,
    get_comp_str_w: ImmGetCompositionStringWFn,
    notify_ime: ImmNotifyImeFn,
}

fn imm_api() -> Option<&'static ImmApi> {
    static API: OnceLock<Option<ImmApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let module = LoadLibraryW(w!("imm32.dll")).ok()?;
        let get_context = std::mem::transmute::<FarProc, ImmGetContextFn>(GetProcAddress(
            module,
            s!("ImmGetContext"),
        )?);
        let release_context = std::mem::transmute::<FarProc, ImmReleaseContextFn>(GetProcAddress(
            module,
            s!("ImmReleaseContext"),
        )?);
        let get_comp_str_w = std::mem::transmute::<FarProc, ImmGetCompositionStringWFn>(
            GetProcAddress(module, s!("ImmGetCompositionStringW"))?,
        );
        let notify_ime = std::mem::transmute::<FarProc, ImmNotifyImeFn>(GetProcAddress(
            module,
            s!("ImmNotifyIME"),
        )?);
        Some(ImmApi {
            get_context,
            release_context,
            get_comp_str_w,
            notify_ime,
        })
    })
    .as_ref()
}

struct ImcGuard {
    api: &'static ImmApi,
    hwnd: *mut c_void,
    himc: Himc,
}

impl ImcGuard {
    fn acquire(hwnd: HWND) -> Option<Self> {
        if hwnd.0.is_null() {
            return None;
        }
        let api = imm_api()?;
        let himc = unsafe { (api.get_context)(hwnd.0) };
        if himc == 0 {
            None
        } else {
            Some(Self {
                api,
                hwnd: hwnd.0,
                himc,
            })
        }
    }
}

impl Drop for ImcGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.api.release_context)(self.hwnd, self.himc);
        }
    }
}

/// Reads either `GCS_COMPSTR` or `GCS_RESULTSTR` from the window's active IME context.
/// Returns `Some(String::new())` when the composition string is explicitly empty (0 bytes).
pub fn read_composition_string(hwnd: HWND, index: u32) -> Option<String> {
    let guard = ImcGuard::acquire(hwnd)?;
    let byte_len =
        unsafe { (guard.api.get_comp_str_w)(guard.himc, index, std::ptr::null_mut(), 0) };
    if byte_len < 0 {
        return None;
    }
    if byte_len == 0 {
        return Some(String::new());
    }
    let units = ((byte_len as usize) / 2).min(MAX_IME_UTF16_UNITS);
    let mut buf = vec![0u16; units];
    let got = unsafe {
        (guard.api.get_comp_str_w)(
            guard.himc,
            index,
            buf.as_mut_ptr() as *mut c_void,
            (units * 2) as u32,
        )
    };
    if got <= 0 {
        return Some(String::new());
    }
    let count = ((got as usize) / 2).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..count]))
}

/// Cancels any in-progress IME composition so stale syllables do not bleed across popup sessions.
pub fn cancel_composition(hwnd: HWND) {
    if let Some(guard) = ImcGuard::acquire(hwnd) {
        unsafe {
            let _ = (guard.api.notify_ime)(guard.himc, NI_COMPOSITIONSTR, CPS_CANCEL, 0);
        }
    }
}

pub fn effective_query(committed: &str, comp: &str) -> String {
    if comp.is_empty() {
        committed.to_string()
    } else {
        let mut out = String::with_capacity(committed.len() + comp.len());
        out.push_str(committed);
        out.push_str(comp);
        out
    }
}

pub fn sanitize_ime_text(raw: &str, max_chars: usize) -> String {
    if max_chars == 0 {
        return String::new();
    }
    raw.chars()
        .filter(|c| !c.is_control())
        .take(max_chars)
        .collect()
}

/// Applies an IME update (`GCS_RESULTSTR` and/or `GCS_COMPSTR`) to `(committed, comp)`.
/// Returns `(visual_changed, effective_query_changed)` so callers can preserve list selection
/// when a composition commits verbatim without changing the effective search string.
pub fn apply_ime_update(
    committed: &mut String,
    comp: &mut String,
    result_str: Option<&str>,
    comp_str: Option<&str>,
    max_chars: usize,
) -> (bool, bool) {
    let before_eff = effective_query(committed, comp);
    let before_comp = comp.clone();

    if let Some(res) = result_str {
        let remaining = max_chars.saturating_sub(committed.chars().count());
        let clean = sanitize_ime_text(res, remaining);
        committed.push_str(&clean);
        if comp_str.is_none() {
            comp.clear();
        }
    }
    if let Some(c) = comp_str {
        let remaining = max_chars.saturating_sub(committed.chars().count());
        *comp = sanitize_ime_text(c, remaining);
    }

    let after_eff = effective_query(committed, comp);
    let eff_changed = before_eff != after_eff;
    let vis_changed = eff_changed || before_comp != *comp;
    (vis_changed, eff_changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vietnamese_telex_composition_and_verbatim_commit() {
        let mut q = String::new();
        let mut comp = String::new();

        // Typing 't', 'o', 'o', 'i' under Windows Vietnamese Telex
        assert_eq!(
            apply_ime_update(&mut q, &mut comp, None, Some("t"), 120),
            (true, true)
        );
        assert_eq!(effective_query(&q, &comp), "t");

        assert_eq!(
            apply_ime_update(&mut q, &mut comp, None, Some("tô"), 120),
            (true, true)
        );
        assert_eq!(
            apply_ime_update(&mut q, &mut comp, None, Some("tôi"), 120),
            (true, true)
        );
        assert_eq!(q, "");
        assert_eq!(comp, "tôi");

        // Committing 'tôi' verbatim (e.g. when pressing Down/Enter) redraws underline off
        // without resetting selection because the effective query did not change.
        assert_eq!(
            apply_ime_update(&mut q, &mut comp, Some("tôi"), None, 120),
            (true, false)
        );
        assert_eq!(q, "tôi");
        assert_eq!(comp, "");
    }

    #[test]
    fn backspace_clears_composition_and_respects_cap() {
        let mut q = "abc".to_string();
        let mut comp = "t".to_string();
        assert_eq!(
            apply_ime_update(&mut q, &mut comp, None, Some(""), 120),
            (true, true)
        );
        assert_eq!(comp, "");
        assert_eq!(q, "abc");

        // Strips control chars and enforces remaining cap
        let (vis, eff) = apply_ime_update(&mut q, &mut comp, Some("1\r\n2345"), None, 5);
        assert!(vis && eff);
        assert_eq!(q, "abc12");
        assert_eq!(comp, "");
    }
}
