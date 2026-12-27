use windows::core::w;
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};

const CF_UNICODETEXT: u32 = 13;
pub const MAX_WP_QUERY_CHARS: usize = 120;

pub fn decode_utf16_unit(high: &mut Option<u16>, unit: u32) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *high = Some(unit as u16);
        None
    } else if (0xDC00..=0xDFFF).contains(&unit) {
        high.take().and_then(|hi| {
            let code = 0x10000 + (((hi as u32 - 0xD800) << 10) | (unit - 0xDC00));
            char::from_u32(code)
        })
    } else {
        *high = None;
        char::from_u32(unit)
    }
}

pub fn append_sanitized_query(query: &mut String, text: &str) {
    let cur = query.chars().count();
    if cur >= MAX_WP_QUERY_CHARS {
        return;
    }
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        if query.chars().count() >= MAX_WP_QUERY_CHARS {
            break;
        }
        query.push(ch);
    }
}

struct ClipboardGuard;
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalLockGuard(HGLOBAL);
impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

pub fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    read_clipboard_text_capped(hwnd, 512)
}

pub fn read_clipboard_text_capped(hwnd: HWND, max_units: usize) -> Option<String> {
    read_clipboard_text_inner(hwnd, max_units, false)
}

/// Reads clipboard text while skipping entries tagged with
/// `ExcludeClipboardContentFromMonitorProcessing` (used by password managers).
pub fn read_clipboard_text_if_allowed(hwnd: HWND, max_units: usize) -> Option<String> {
    read_clipboard_text_inner(hwnd, max_units, true)
}

fn read_clipboard_text_inner(
    hwnd: HWND,
    max_units: usize,
    respect_exclude_format: bool,
) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let _cb = ClipboardGuard;
        if respect_exclude_format {
            let excl_fmt =
                RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
            if excl_fmt != 0 && IsClipboardFormatAvailable(excl_fmt).is_ok() {
                return None;
            }
        }
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let _lock = GlobalLockGuard(hglobal);
        let mut len = 0usize;
        while len < max_units && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        Some(String::from_utf16_lossy(slice))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{hi_i16, lo_i16, wheel_delta};
    use windows::Win32::Foundation::{LPARAM, WPARAM};

    #[test]
    fn decode_utf16_ascii_and_vietnamese_bmp() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, b'A' as u32), Some('A'));
        assert_eq!(decode_utf16_unit(&mut high, 0x1EC7), Some('ệ'));
        assert_eq!(decode_utf16_unit(&mut high, 0x1EBB), Some('ẻ'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_valid_surrogate_pair() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xD83D), None);
        assert_eq!(high, Some(0xD83D));
        assert_eq!(decode_utf16_unit(&mut high, 0xDE00), Some('😀'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_orphan_high_followed_by_bmp() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xD800), None);
        assert_eq!(high, Some(0xD800));
        assert_eq!(decode_utf16_unit(&mut high, 0x0041), Some('A'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_orphan_low_surrogate() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xDC00), None);
        assert_eq!(high, None);
        assert_eq!(decode_utf16_unit(&mut high, 0xDFFF), None);
        assert_eq!(high, None);
    }

    #[test]
    fn append_sanitized_query_strips_control_chars_and_keeps_unicode() {
        let mut query = String::new();
        append_sanitized_query(&mut query, "a\r\nb\tc\0d ệ😀");
        assert_eq!(query, "abcd ệ😀");
    }

    #[test]
    fn append_sanitized_query_respects_length_cap() {
        let mut query = String::new();
        append_sanitized_query(&mut query, &"x".repeat(200));
        assert_eq!(query.chars().count(), MAX_WP_QUERY_CHARS);

        let mut full = "y".repeat(MAX_WP_QUERY_CHARS);
        append_sanitized_query(&mut full, "abc");
        assert_eq!(full.chars().count(), MAX_WP_QUERY_CHARS);
        assert!(full.chars().all(|c| c == 'y'));

        let mut near = "z".repeat(MAX_WP_QUERY_CHARS - 2);
        append_sanitized_query(&mut near, "12345");
        assert_eq!(near.chars().count(), MAX_WP_QUERY_CHARS);
        assert!(near.ends_with("12"));
    }

    #[test]
    fn lparam_helpers_zero_positive_and_negative() {
        assert_eq!(lo_i16(LPARAM(0)), 0.0);
        assert_eq!(hi_i16(LPARAM(0)), 0.0);

        let pos = (100_u32 | (200_u32 << 16)) as isize;
        assert_eq!(lo_i16(LPARAM(pos)), 100.0);
        assert_eq!(hi_i16(LPARAM(pos)), 200.0);

        let neg = (0xFFFB_u32 | (0xFFF9_u32 << 16)) as i32 as isize;
        assert_eq!(lo_i16(LPARAM(neg)), -5.0);
        assert_eq!(hi_i16(LPARAM(neg)), -7.0);

        assert_eq!(lo_i16(LPARAM(-1)), -1.0);
        assert_eq!(hi_i16(LPARAM(-1)), -1.0);
    }

    #[test]
    fn wheel_delta_zero_positive_and_negative() {
        assert_eq!(wheel_delta(WPARAM(0)), 0);
        assert_eq!(wheel_delta(WPARAM(120_usize << 16)), 120);
        assert_eq!(wheel_delta(WPARAM((0xFF88_u32 as usize) << 16)), -120);
        assert_eq!(wheel_delta(WPARAM(0x0001_0078)), 1);
    }
}
