use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::Command;
use std::thread;
use std::time::Duration;

use windows::core::{w, GUID, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, LocalFree, ERROR_SUCCESS, HANDLE, HGLOBAL, HLOCAL, HWND,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber,
    IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Power::{
    PowerEnumerate, PowerGetActiveScheme, PowerReadFriendlyName, PowerSetActiveScheme,
    ACCESS_SCHEME,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT,
    KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN,
};
use windows::Win32::UI::Shell::{DragQueryFileW, ShellExecuteW, HDROP};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsIconic, IsWindow, IsWindowVisible, SW_SHOWNORMAL,
};

use super::{wide_null, CREATE_NO_WINDOW};
use crate::core::state::{
    AppState, ClipboardImage, PowerPlan, MAX_CLIPBOARD_IMAGE_BYTES, MAX_CLIPBOARD_IMAGE_DIM,
};

pub(super) fn guid_to_string(g: &GUID) -> String {
    format!(
        "{:08x}-{:04x}-{:04x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7]
    )
}

pub(super) fn parse_guid(s: &str) -> Option<GUID> {
    let clean = s.replace('-', "");
    if clean.len() != 32 || !clean.is_ascii() {
        return None;
    }
    let data1 = u32::from_str_radix(&clean[0..8], 16).ok()?;
    let data2 = u16::from_str_radix(&clean[8..12], 16).ok()?;
    let data3 = u16::from_str_radix(&clean[12..16], 16).ok()?;
    let mut data4 = [0u8; 8];
    for i in 0..8 {
        data4[i] = u8::from_str_radix(&clean[16 + i * 2..18 + i * 2], 16).ok()?;
    }
    Some(GUID::from_values(data1, data2, data3, data4))
}

pub(super) fn read_power_plans() -> Vec<PowerPlan> {
    let mut plans = Vec::new();
    unsafe {
        let mut active_ptr: *mut GUID = std::ptr::null_mut();
        let active_str = if PowerGetActiveScheme(None, &mut active_ptr) == ERROR_SUCCESS
            && !active_ptr.is_null()
        {
            let s = guid_to_string(&*active_ptr);
            let _ = LocalFree(HLOCAL(active_ptr as *mut _));
            s
        } else {
            String::new()
        };

        let mut index = 0u32;
        loop {
            let mut g = GUID::zeroed();
            let mut size = std::mem::size_of::<GUID>() as u32;
            let err = PowerEnumerate(
                None,
                None,
                None,
                ACCESS_SCHEME,
                index,
                Some(&mut g as *mut GUID as *mut u8),
                &mut size,
            );
            if err != ERROR_SUCCESS {
                break;
            }
            let guid_s = guid_to_string(&g);
            let mut name_size = 0u32;
            let _ = PowerReadFriendlyName(None, Some(&g), None, None, None, &mut name_size);
            let name = if name_size > 0 {
                let mut buf = vec![0u8; name_size as usize];
                if PowerReadFriendlyName(
                    None,
                    Some(&g),
                    None,
                    None,
                    Some(buf.as_mut_ptr()),
                    &mut name_size,
                ) == ERROR_SUCCESS
                {
                    let u16s: Vec<u16> = buf
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|c| u16::from_le_bytes([c[0], c[1]]))
                        .take_while(|&c| c != 0)
                        .collect();
                    String::from_utf16_lossy(&u16s)
                } else {
                    guid_s.clone()
                }
            } else {
                guid_s.clone()
            };
            let active = guid_s.eq_ignore_ascii_case(&active_str);
            plans.push(PowerPlan {
                guid: guid_s,
                name,
                active,
            });
            index += 1;
        }
    }
    plans
}

pub fn next_power_plan_guid(plans: &[PowerPlan]) -> Option<String> {
    if plans.len() < 2 {
        return None;
    }
    let idx = plans
        .iter()
        .position(|p| p.active)
        .map(|i| (i + 1) % plans.len())
        .unwrap_or(0);
    Some(plans[idx].guid.clone())
}

pub(super) fn set_power_plan(guid_str: &str) -> bool {
    let Some(g) = parse_guid(guid_str) else {
        return false;
    };
    unsafe { PowerSetActiveScheme(None, Some(&g)) == ERROR_SUCCESS }
}

pub(super) fn shell_open(target: &str) {
    shell_open_verb(target, None, false);
}

pub(super) fn shell_open_verb(target: &str, params: Option<&str>, as_admin: bool) {
    let target = target.to_string();
    let params = params.map(str::to_string);
    // ShellExecuteW recommends STA (COINIT_APARTMENTTHREADED).
    let _ = thread::Builder::new()
        .name("shell-open".into())
        .spawn(move || {
            let t = wide_null(&target);
            let p_wide = params.as_deref().map(wide_null);
            let verb = if as_admin { w!("runas") } else { w!("open") };
            unsafe {
                let _ = windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
                );
                let params_ptr = p_wide
                    .as_ref()
                    .map(|v| PCWSTR(v.as_ptr()))
                    .unwrap_or_else(PCWSTR::null);
                let _ = ShellExecuteW(
                    HWND::default(),
                    verb,
                    PCWSTR(t.as_ptr()),
                    params_ptr,
                    PCWSTR::null(),
                    SW_SHOWNORMAL,
                );
                windows::Win32::System::Com::CoUninitialize();
            }
        });
}

fn split_exec_command(cmd: &str) -> Option<(String, Option<String>)> {
    let t = cmd.trim();
    if t.is_empty() {
        return None;
    }
    if let Some(rest) = t.strip_prefix('"') {
        let end = rest.find('"')?;
        let file = rest[..end].trim();
        if file.is_empty() {
            return None;
        }
        let args = rest[end + 1..].trim();
        return Some((
            file.to_string(),
            (!args.is_empty()).then(|| args.to_string()),
        ));
    }
    match t.split_once(char::is_whitespace) {
        Some((file, rest)) => {
            let args = rest.trim();
            Some((
                file.to_string(),
                (!args.is_empty()).then(|| args.to_string()),
            ))
        }
        None => Some((t.to_string(), None)),
    }
}

pub(super) fn shell_exec_admin(command: &str) {
    if let Some((file, args)) = split_exec_command(command) {
        shell_open_verb(&file, args.as_deref(), true);
    }
}

pub(super) fn reveal_in_explorer(path: &std::path::Path) {
    let arg = format!("/select,\"{}\"", path.to_string_lossy());
    shell_open_verb("explorer.exe", Some(&arg), false);
}

pub(super) enum ClipboardPayload {
    Text(String),
    Files(String),
    ImagePng(Vec<u8>),
    ImageDib(Vec<u8>),
}

const CF_DIB_READ: u32 = 8;
const CF_UNICODETEXT_READ: u32 = 13;
const CF_HDROP_READ: u32 = 15;
const MAX_CLIPBOARD_FILES_READ: u32 = 32;
const MAX_CLIPBOARD_DIB_BYTES_READ: usize = 64 * 1024 * 1024;

struct ReadClipboardGuard;
impl Drop for ReadClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct ReadGlobalLockGuard(HGLOBAL);
impl Drop for ReadGlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

unsafe fn open_clipboard_retry(hwnd: HWND) -> bool {
    for attempt in 0..3 {
        if OpenClipboard(hwnd).is_ok() {
            return true;
        }
        if attempt < 2 {
            thread::sleep(Duration::from_millis(5));
        }
    }
    false
}

unsafe fn read_raw_bytes_locked(format: u32, max_bytes: usize) -> Option<Vec<u8>> {
    let handle = GetClipboardData(format).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let size = GlobalSize(hglobal);
    if size == 0 || size > max_bytes {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u8;
    if ptr.is_null() {
        return None;
    }
    let _lock = ReadGlobalLockGuard(hglobal);
    Some(std::slice::from_raw_parts(ptr, size).to_vec())
}

unsafe fn read_unicode_text_locked(max_units: usize) -> Option<String> {
    if max_units == 0 {
        return None;
    }
    let handle = GetClipboardData(CF_UNICODETEXT_READ).ok()?;
    let hglobal = HGLOBAL(handle.0);
    let byte_size = GlobalSize(hglobal);
    let safe_units = max_units.min(byte_size / std::mem::size_of::<u16>());
    if safe_units == 0 {
        return None;
    }
    let ptr = GlobalLock(hglobal) as *const u16;
    if ptr.is_null() {
        return None;
    }
    let _lock = ReadGlobalLockGuard(hglobal);
    let slice = std::slice::from_raw_parts(ptr, safe_units);
    let len = slice.iter().position(|&u| u == 0).unwrap_or(slice.len());
    Some(String::from_utf16_lossy(&slice[..len]))
}

/// Reads clipboard payload (`CF_HDROP`, `CF_UNICODETEXT`, or `PNG`/`CF_DIB`) on a background
/// thread while skipping entries tagged with `ExcludeClipboardContentFromMonitorProcessing`.
pub(super) fn read_clipboard_payload_if_allowed(
    hwnd: HWND,
    max_units: usize,
) -> Option<ClipboardPayload> {
    unsafe {
        if !open_clipboard_retry(hwnd) {
            return None;
        }
        let _cb = ReadClipboardGuard;
        let excl_fmt = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if excl_fmt != 0 && IsClipboardFormatAvailable(excl_fmt).is_ok() {
            return None;
        }
        if IsClipboardFormatAvailable(CF_HDROP_READ).is_ok() {
            if let Ok(handle) = GetClipboardData(CF_HDROP_READ) {
                let hdrop = HDROP(handle.0);
                let count = DragQueryFileW(hdrop, u32::MAX, None).min(MAX_CLIPBOARD_FILES_READ);
                if count > 0 {
                    let mut paths = Vec::with_capacity(count as usize);
                    let mut buf = [0u16; 1024];
                    let mut total_chars = 0usize;
                    for i in 0..count {
                        let len = DragQueryFileW(hdrop, i, Some(&mut buf)) as usize;
                        if len == 0 || len >= buf.len() {
                            continue;
                        }
                        if total_chars + len + 1 > max_units {
                            break;
                        }
                        let path = String::from_utf16_lossy(&buf[..len]);
                        if !path.trim().is_empty() {
                            total_chars += len + 1;
                            paths.push(path);
                        }
                    }
                    if !paths.is_empty() {
                        return Some(ClipboardPayload::Files(paths.join("\n")));
                    }
                }
            }
        }
        if let Some(text) = read_unicode_text_locked(max_units) {
            if !text.trim().is_empty() {
                return Some(ClipboardPayload::Text(text));
            }
        }
        let png_fmt = RegisterClipboardFormatW(w!("PNG"));
        if png_fmt != 0 && IsClipboardFormatAvailable(png_fmt).is_ok() {
            if let Some(bytes) = read_raw_bytes_locked(png_fmt, MAX_CLIPBOARD_IMAGE_BYTES) {
                return Some(ClipboardPayload::ImagePng(bytes));
            }
        }
        if IsClipboardFormatAvailable(CF_DIB_READ).is_ok() {
            if let Some(bytes) = read_raw_bytes_locked(CF_DIB_READ, MAX_CLIPBOARD_DIB_BYTES_READ) {
                return Some(ClipboardPayload::ImageDib(bytes));
            }
        }
        None
    }
}

pub(super) fn empty_recycle_bin() -> bool {
    use windows::Win32::UI::Shell::{
        SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND,
    };
    const E_UNEXPECTED: i32 = 0x8000_FFFFu32 as i32;
    let flags = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
    // Run on a short-lived STA thread so SHEmptyRecycleBinW never mismatches or uninitializes
    // the actions thread's MTA COM apartment.
    let handle = thread::Builder::new()
        .name("recycle-bin".into())
        .spawn(move || unsafe {
            let co_ok = windows::Win32::System::Com::CoInitializeEx(
                None,
                windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
            )
            .is_ok();
            let res = SHEmptyRecycleBinW(HWND::default(), PCWSTR::null(), flags);
            if co_ok {
                windows::Win32::System::Com::CoUninitialize();
            }
            match res {
                Ok(()) => true,
                Err(e) => e.code().0 == E_UNEXPECTED,
            }
        });
    handle.ok().and_then(|h| h.join().ok()).unwrap_or(false)
}

pub const CLR_INVALID: u32 = 0xFFFF_FFFF;

pub fn format_colorref_hex(colorref: u32) -> Option<String> {
    if colorref == CLR_INVALID {
        return None;
    }
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    Some(format!("#{r:02X}{g:02X}{b:02X}"))
}

pub fn format_colorref_rgb(colorref: u32) -> Option<String> {
    if colorref == CLR_INVALID {
        return None;
    }
    let r = colorref & 0xFF;
    let g = (colorref >> 8) & 0xFF;
    let b = (colorref >> 16) & 0xFF;
    Some(format!("rgb({r}, {g}, {b})"))
}

pub(super) fn sample_color_at_cursor() -> Option<u32> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetDC, GetPixel, ReleaseDC};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;
    unsafe {
        let mut pt = POINT::default();
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let hdc = GetDC(None);
        if hdc.is_invalid() {
            return None;
        }
        let cr = GetPixel(hdc, pt.x, pt.y);
        let _ = ReleaseDC(None, hdc);
        (cr.0 != CLR_INVALID).then_some(cr.0)
    }
}

unsafe fn open_clipboard_with_retry() -> bool {
    for attempt in 0..5 {
        if OpenClipboard(HWND::default()).is_ok() {
            return true;
        }
        if attempt < 4 {
            thread::sleep(Duration::from_millis(10));
        }
    }
    false
}

pub(super) fn copy_text_to_clipboard(text: &str, suppress_echo: Option<&AppState>) -> bool {
    unsafe {
        if !open_clipboard_with_retry() {
            return false;
        }
        let ok = EmptyClipboard().is_ok() && set_unicode_text_locked(text);
        if ok {
            if let Some(st) = suppress_echo {
                st.begin_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        let _ = CloseClipboard();
        if ok {
            if let Some(st) = suppress_echo {
                st.finish_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        ok
    }
}

/// Serializes `paths` into a Win32 `DROPFILES` (20-byte header + UTF-16 double-NUL payload).
pub(super) fn build_dropfiles_bytes(paths: &[String]) -> Option<Vec<u8>> {
    let valid: Vec<&str> = paths
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if valid.is_empty() {
        return None;
    }
    let mut out =
        Vec::with_capacity(20 + valid.iter().map(|s| (s.len() + 1) * 2).sum::<usize>() + 2);
    out.extend_from_slice(&20u32.to_le_bytes()); // pFiles
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.x
    out.extend_from_slice(&0i32.to_le_bytes()); // pt.y
    out.extend_from_slice(&0u32.to_le_bytes()); // fNC
    out.extend_from_slice(&1u32.to_le_bytes()); // fWide = TRUE
    for p in valid {
        for u in p.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    Some(out)
}

pub(super) fn copy_files_to_clipboard(paths: &[String], suppress_echo: Option<&AppState>) -> bool {
    let Some(drop_bytes) = build_dropfiles_bytes(paths) else {
        return false;
    };
    let text_fallback = paths
        .iter()
        .map(String::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\r\n");
    unsafe {
        if !open_clipboard_with_retry() {
            return false;
        }
        let ok = if EmptyClipboard().is_ok() {
            let hdrop_ok = set_raw_clipboard_locked(15, &drop_bytes);
            let _ = set_unicode_text_locked(&text_fallback);
            hdrop_ok
        } else {
            false
        };
        if ok {
            if let Some(st) = suppress_echo {
                st.begin_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        let _ = CloseClipboard();
        if ok {
            if let Some(st) = suppress_echo {
                st.finish_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        ok
    }
}

const CF_DIB: u32 = 8;
const CLIP_THUMB_MAX_W: u32 = 56;
const CLIP_THUMB_MAX_H: u32 = 32;

fn fnv1a_image_hash(w: u32, h: u32, rgba: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in w.to_le_bytes().into_iter().chain(h.to_le_bytes()) {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    for &b in rgba {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

pub(super) fn fit_thumb_dims(src_w: u32, src_h: u32, max_w: u32, max_h: u32) -> (u32, u32) {
    if src_w == 0 || src_h == 0 || max_w == 0 || max_h == 0 {
        return (1, 1);
    }
    let scale = (max_w as f64 / src_w as f64)
        .min(max_h as f64 / src_h as f64)
        .min(1.0);
    let tw = ((src_w as f64 * scale).round() as u32).clamp(1, max_w);
    let th = ((src_h as f64 * scale).round() as u32).clamp(1, max_h);
    (tw, th)
}

/// Area-averaged RGBA downscaler emitting premultiplied BGRA ready for Direct2D.
pub(super) fn downscale_rgba_to_premul_bgra(
    src_w: u32,
    src_h: u32,
    rgba: &[u8],
    dst_w: u32,
    dst_h: u32,
) -> Vec<u8> {
    let sw = src_w as usize;
    let sh = src_h as usize;
    let dw = dst_w as usize;
    let dh = dst_h as usize;
    let mut out = vec![0u8; dw * dh * 4];
    for dy in 0..dh {
        let y0 = dy * sh / dh;
        let y1 = ((dy + 1) * sh / dh).max(y0 + 1).min(sh);
        for dx in 0..dw {
            let x0 = dx * sw / dw;
            let x1 = ((dx + 1) * sw / dw).max(x0 + 1).min(sw);
            let mut r_sum = 0u64;
            let mut g_sum = 0u64;
            let mut b_sum = 0u64;
            let mut a_sum = 0u64;
            let count = ((x1 - x0) * (y1 - y0)) as u64;
            for sy in y0..y1 {
                let row = sy * sw * 4;
                for sx in x0..x1 {
                    let i = row + sx * 4;
                    r_sum += rgba[i] as u64;
                    g_sum += rgba[i + 1] as u64;
                    b_sum += rgba[i + 2] as u64;
                    a_sum += rgba[i + 3] as u64;
                }
            }
            let r = (r_sum / count) as u32;
            let g = (g_sum / count) as u32;
            let b = (b_sum / count) as u32;
            let a = (a_sum / count) as u32;
            let o = (dy * dw + dx) * 4;
            out[o] = ((b * a + 127) / 255) as u8;
            out[o + 1] = ((g * a + 127) / 255) as u8;
            out[o + 2] = ((r * a + 127) / 255) as u8;
            out[o + 3] = a as u8;
        }
    }
    out
}

fn extract_masked_u8(px: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let max_val = mask >> shift;
    let v = (px & mask) >> shift;
    if max_val == 255 {
        v as u8
    } else if max_val == 0 {
        0
    } else {
        ((v as u64 * 255 + (max_val as u64 / 2)) / max_val as u64) as u8
    }
}

/// Decodes a Win32 `CF_DIB` (`BI_RGB` or `BI_BITFIELDS`, 24/32-bit, top-down or bottom-up)
/// into `(width, height, rgba8)`.
pub(super) fn decode_dib_to_rgba(dib: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    if dib.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(dib[0..4].try_into().ok()?) as usize;
    if header_size < 40 || header_size > dib.len() {
        return None;
    }
    let raw_w = i32::from_le_bytes(dib[4..8].try_into().ok()?);
    let raw_h = i32::from_le_bytes(dib[8..12].try_into().ok()?);
    let planes = u16::from_le_bytes(dib[12..14].try_into().ok()?);
    let bpp = u16::from_le_bytes(dib[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(dib[16..20].try_into().ok()?);
    let clr_used = u32::from_le_bytes(dib[32..36].try_into().ok()?) as usize;

    if raw_w <= 0 || raw_h == 0 || planes != 1 || !matches!(bpp, 24 | 32) {
        return None;
    }
    let width = raw_w as u32;
    let height = raw_h.unsigned_abs();
    if width > MAX_CLIPBOARD_IMAGE_DIM || height > MAX_CLIPBOARD_IMAGE_DIM {
        return None;
    }
    let top_down = raw_h < 0;

    let (pixel_offset, bitfields) = match compression {
        0 => {
            // BI_RGB
            let off = header_size.checked_add(clr_used.checked_mul(4)?)?;
            (off, None)
        }
        3 if bpp == 32 => {
            // BI_BITFIELDS: masks follow a 40-byte BITMAPINFOHEADER, or sit inside V4/V5 headers.
            let (mask_off, off) = if header_size == 40 {
                (40usize, 52usize)
            } else if header_size >= 52 {
                (40usize, header_size.checked_add(clr_used.checked_mul(4)?)?)
            } else {
                return None;
            };
            if mask_off + 12 > dib.len() {
                return None;
            }
            let r_mask = u32::from_le_bytes(dib[mask_off..mask_off + 4].try_into().ok()?);
            let g_mask = u32::from_le_bytes(dib[mask_off + 4..mask_off + 8].try_into().ok()?);
            let b_mask = u32::from_le_bytes(dib[mask_off + 8..mask_off + 12].try_into().ok()?);
            let a_mask = if header_size >= 56 && mask_off + 16 <= dib.len() {
                u32::from_le_bytes(dib[mask_off + 12..mask_off + 16].try_into().ok()?)
            } else {
                0
            };
            (off, Some((r_mask, g_mask, b_mask, a_mask)))
        }
        _ => return None,
    };

    let row_stride = ((width as usize)
        .checked_mul(bpp as usize)?
        .checked_add(31)?
        / 32)
        .checked_mul(4)?;
    let data_bytes = row_stride.checked_mul(height as usize)?;
    if pixel_offset.checked_add(data_bytes)? > dib.len() {
        return None;
    }

    let pixel_count = (width as usize).checked_mul(height as usize)?;
    let mut rgba = vec![0u8; pixel_count.checked_mul(4)?];
    let mut any_alpha = false;
    for y in 0..height as usize {
        let src_y = if top_down {
            y
        } else {
            (height as usize) - 1 - y
        };
        let src_row = pixel_offset + src_y * row_stride;
        let dst_row = y * (width as usize) * 4;
        if bpp == 24 {
            for x in 0..width as usize {
                let s = src_row + x * 3;
                let d = dst_row + x * 4;
                rgba[d] = dib[s + 2];
                rgba[d + 1] = dib[s + 1];
                rgba[d + 2] = dib[s];
                rgba[d + 3] = 255;
            }
            any_alpha = true;
        } else if let Some((rm, gm, bm, am)) = bitfields {
            for x in 0..width as usize {
                let s = src_row + x * 4;
                let px = u32::from_le_bytes([dib[s], dib[s + 1], dib[s + 2], dib[s + 3]]);
                let d = dst_row + x * 4;
                rgba[d] = extract_masked_u8(px, rm);
                rgba[d + 1] = extract_masked_u8(px, gm);
                rgba[d + 2] = extract_masked_u8(px, bm);
                let a = if am != 0 {
                    extract_masked_u8(px, am)
                } else {
                    255
                };
                if a != 0 {
                    any_alpha = true;
                }
                rgba[d + 3] = a;
            }
        } else {
            for x in 0..width as usize {
                let s = src_row + x * 4;
                let d = dst_row + x * 4;
                rgba[d] = dib[s + 2];
                rgba[d + 1] = dib[s + 1];
                rgba[d + 2] = dib[s];
                let a = dib[s + 3];
                if a != 0 {
                    any_alpha = true;
                }
                rgba[d + 3] = a;
            }
        }
    }
    // Many Win32 apps write 32-bit RGBX with alpha=0; treat all-zero alpha as opaque.
    if !any_alpha {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    Some((width, height, rgba))
}

/// Serializes RGBA8 pixels into a standard bottom-up 32-bit `BI_RGB` Win32 `CF_DIB`.
pub(super) fn build_dib_from_rgba(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    if width == 0
        || height == 0
        || width > MAX_CLIPBOARD_IMAGE_DIM
        || height > MAX_CLIPBOARD_IMAGE_DIM
    {
        return None;
    }
    let pixel_bytes = (width as usize)
        .checked_mul(height as usize)?
        .checked_mul(4)?;
    if rgba.len() < pixel_bytes {
        return None;
    }
    let mut out = Vec::with_capacity(40 + pixel_bytes);
    out.extend_from_slice(&40u32.to_le_bytes()); // biSize
    out.extend_from_slice(&(width as i32).to_le_bytes()); // biWidth
    out.extend_from_slice(&(height as i32).to_le_bytes()); // biHeight (positive = bottom-up)
    out.extend_from_slice(&1u16.to_le_bytes()); // biPlanes
    out.extend_from_slice(&32u16.to_le_bytes()); // biBitCount
    out.extend_from_slice(&0u32.to_le_bytes()); // biCompression = BI_RGB
    out.extend_from_slice(&(pixel_bytes as u32).to_le_bytes()); // biSizeImage
    out.extend_from_slice(&0i32.to_le_bytes()); // biXPelsPerMeter
    out.extend_from_slice(&0i32.to_le_bytes()); // biYPelsPerMeter
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrUsed
    out.extend_from_slice(&0u32.to_le_bytes()); // biClrImportant
    let row_bytes = (width as usize) * 4;
    for y in (0..height as usize).rev() {
        let row = &rgba[y * row_bytes..(y + 1) * row_bytes];
        for px in row.as_chunks::<4>().0 {
            out.push(px[2]); // B
            out.push(px[1]); // G
            out.push(px[0]); // R
            out.push(px[3]); // A
        }
    }
    Some(out)
}

fn encode_rgba_fast_png(width: u32, height: u32, rgba: &[u8]) -> Option<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut buf, CompressionType::Fast, FilterType::Sub);
    enc.write_image(rgba, width, height, image::ExtendedColorType::Rgba8)
        .ok()?;
    (buf.len() <= MAX_CLIPBOARD_IMAGE_BYTES).then_some(buf)
}

fn build_clipboard_image_parts(
    width: u32,
    height: u32,
    rgba: &[u8],
    png: Vec<u8>,
) -> Option<ClipboardImage> {
    if png.is_empty() || png.len() > MAX_CLIPBOARD_IMAGE_BYTES {
        return None;
    }
    let hash = fnv1a_image_hash(width, height, rgba);
    let (thumb_w, thumb_h) = fit_thumb_dims(width, height, CLIP_THUMB_MAX_W, CLIP_THUMB_MAX_H);
    let thumb_bgra = downscale_rgba_to_premul_bgra(width, height, rgba, thumb_w, thumb_h);
    Some(ClipboardImage {
        hash,
        width,
        height,
        png: png.into(),
        thumb_w,
        thumb_h,
        thumb_bgra: thumb_bgra.into(),
    })
}

const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
const MAX_CLIPBOARD_IMAGE_ALLOC_BYTES: u64 = 64 * 1024 * 1024;

pub(super) fn build_clipboard_image_from_png(png_bytes: Vec<u8>) -> Option<ClipboardImage> {
    if png_bytes.is_empty()
        || png_bytes.len() > MAX_CLIPBOARD_IMAGE_BYTES
        || !png_bytes.starts_with(PNG_MAGIC)
    {
        return None;
    }
    let rgba = crate::surface::decode_image_rgba_bounded(
        &png_bytes,
        MAX_CLIPBOARD_IMAGE_DIM,
        MAX_CLIPBOARD_IMAGE_ALLOC_BYTES,
    )?;
    let (w, h) = rgba.dimensions();
    build_clipboard_image_parts(w, h, rgba.as_raw(), png_bytes)
}

pub(super) fn build_clipboard_image_from_dib(dib_bytes: &[u8]) -> Option<ClipboardImage> {
    let (w, h, rgba) = decode_dib_to_rgba(dib_bytes)?;
    let png = encode_rgba_fast_png(w, h, &rgba)?;
    build_clipboard_image_parts(w, h, &rgba, png)
}

pub(super) fn copy_image_to_clipboard(
    img: &ClipboardImage,
    suppress_echo: Option<&AppState>,
) -> bool {
    if !img.png.starts_with(PNG_MAGIC) {
        return false;
    }
    let Some(rgba) = crate::surface::decode_image_rgba_bounded(
        &img.png,
        MAX_CLIPBOARD_IMAGE_DIM,
        MAX_CLIPBOARD_IMAGE_ALLOC_BYTES,
    ) else {
        return false;
    };
    let Some(dib) = build_dib_from_rgba(rgba.width(), rgba.height(), rgba.as_raw()) else {
        return false;
    };
    unsafe {
        if !open_clipboard_with_retry() {
            return false;
        }
        let ok = if EmptyClipboard().is_ok() {
            let dib_ok = set_raw_clipboard_locked(CF_DIB, &dib);
            let png_fmt = RegisterClipboardFormatW(w!("PNG"));
            let png_ok = if png_fmt != 0 {
                set_raw_clipboard_locked(png_fmt, &img.png)
            } else {
                false
            };
            dib_ok || png_ok
        } else {
            false
        };
        if ok {
            if let Some(st) = suppress_echo {
                st.begin_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        let _ = CloseClipboard();
        if ok {
            if let Some(st) = suppress_echo {
                st.finish_self_clipboard_write(GetClipboardSequenceNumber());
            }
        }
        ok
    }
}

unsafe fn set_raw_clipboard_locked(format: u32, data: &[u8]) -> bool {
    let Ok(hglobal) = GlobalAlloc(GMEM_MOVEABLE, data.len()) else {
        return false;
    };
    let ptr = GlobalLock(hglobal);
    if ptr.is_null() {
        let _ = GlobalFree(hglobal);
        return false;
    }
    std::ptr::copy_nonoverlapping(data.as_ptr(), ptr as *mut u8, data.len());
    let _ = GlobalUnlock(hglobal);
    if SetClipboardData(format, HANDLE(hglobal.0)).is_err() {
        let _ = GlobalFree(hglobal);
        return false;
    }
    true
}

unsafe fn set_unicode_text_locked(text: &str) -> bool {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = std::slice::from_raw_parts(
        wide.as_ptr() as *const u8,
        wide.len() * std::mem::size_of::<u16>(),
    );
    set_raw_clipboard_locked(13, bytes)
}

pub(super) fn build_ctrl_v_inputs() -> [INPUT; 4] {
    let make_key = |vk: u16, flags: u32| {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: crate::wm::hotkeys::FROSTBAR_INJECTED_TAG,
                },
            },
        }
    };
    [
        make_key(VK_CONTROL.0, 0),
        make_key(0x56, 0), // 'V'
        make_key(0x56, KEYEVENTF_KEYUP.0),
        make_key(VK_CONTROL.0, KEYEVENTF_KEYUP.0),
    ]
}

fn any_paste_modifier_down() -> bool {
    const MODS: [VIRTUAL_KEY; 8] = [
        VK_LWIN,
        VK_RWIN,
        VK_LMENU,
        VK_RMENU,
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
    ];
    unsafe { MODS.iter().any(|vk| GetAsyncKeyState(vk.0 as i32) < 0) }
}

fn wait_modifiers_clear() -> bool {
    for _ in 0..12 {
        if !any_paste_modifier_down() {
            return true;
        }
        thread::sleep(Duration::from_millis(10));
    }
    false
}

pub(super) fn paste_into_window(raw_hwnd: isize) -> bool {
    if raw_hwnd == 0 {
        return false;
    }
    let hwnd = HWND(raw_hwnd as _);
    let is_valid = unsafe {
        IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
    };
    if !is_valid {
        return false;
    }

    let mut is_fg = false;
    for _ in 0..16 {
        if unsafe { GetForegroundWindow() == hwnd } {
            is_fg = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    if !is_fg {
        crate::wm::win32::focus_window_reliable(hwnd);
        thread::sleep(Duration::from_millis(20));
        if unsafe { GetForegroundWindow() != hwnd } {
            return false;
        }
    }

    if !wait_modifiers_clear() {
        return false;
    }

    // Allow multi-process renderers (Browser/Electron/WinUI) time to restore the caret.
    thread::sleep(Duration::from_millis(30));

    let still_target = unsafe { IsWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd };
    if !still_target {
        return false;
    }

    let inputs = build_ctrl_v_inputs();
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    sent == inputs.len() as u32
}

pub(super) fn build_win_a_inputs() -> [INPUT; 4] {
    let make_key = |vk: u16, flags: u32| {
        let scan = unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) as u16 };
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: scan,
                    dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::KEYBD_EVENT_FLAGS(flags),
                    time: 0,
                    dwExtraInfo: crate::wm::hotkeys::FROSTBAR_INJECTED_TAG,
                },
            },
        }
    };
    [
        make_key(VK_LWIN.0, 0),
        make_key(0x41, 0), // 'A'
        make_key(0x41, KEYEVENTF_KEYUP.0),
        make_key(VK_LWIN.0, KEYEVENTF_KEYUP.0),
    ]
}

pub(super) fn send_win_a() {
    let _ = wait_modifiers_clear();
    let inputs = build_win_a_inputs();
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub(super) fn lock_workstation() {
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn LockWorkStation() -> i32;
        }
        let _ = LockWorkStation();
    }
}

pub(super) fn switch_to_windows_mode() {
    let Ok(profile) = std::env::var("USERPROFILE") else {
        return;
    };
    let script = PathBuf::from(&profile)
        .join(".config")
        .join("frostbar")
        .join("switch-mode.ps1");
    if !script.exists() {
        return;
    }
    let _ = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-ExecutionPolicy",
            "Bypass",
            "-WindowStyle",
            "Hidden",
            "-File",
        ])
        .arg(script)
        .args(["-Mode", "Windows"])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}
