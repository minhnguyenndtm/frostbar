use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{SearchPathW, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, FindWindowExW, GetClassLongPtrW, GetWindowThreadProcessId, IsWindow,
    SendMessageTimeoutW, DI_NORMAL, GCLP_HICON, GCLP_HICONSM, HICON, ICON_BIG, ICON_SMALL,
    ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
};

use crate::core::theme;
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};

const ICON_BITMAP_SIZE: u32 = 32;

struct IconGuard {
    hicon: HICON,
    owned: bool,
}

impl Drop for IconGuard {
    fn drop(&mut self) {
        if self.owned && !self.hicon.0.is_null() {
            unsafe {
                let _ = DestroyIcon(self.hicon);
            }
        }
    }
}

/// Recovers premultiplied BGRA from two `DrawIconEx` passes over black (`0x000000`) and
/// white (`0xFFFFFF`). Works identically for 32-bit ARGB icons and legacy AND/XOR mask icons.
/// Returns `None` when every pixel is transparent.
pub fn recover_premul_bgra(on_black: &[u8], on_white: &[u8]) -> Option<Vec<u8>> {
    if on_black.len() != on_white.len() || !on_black.len().is_multiple_of(4) || on_black.is_empty()
    {
        return None;
    }
    let mut out = vec![0u8; on_black.len()];
    let mut any_visible = false;
    for ((bpx, wpx), dst) in on_black
        .as_chunks::<4>()
        .0
        .iter()
        .zip(on_white.as_chunks::<4>().0.iter())
        .zip(out.as_chunks_mut::<4>().0.iter_mut())
    {
        let db = wpx[0].saturating_sub(bpx[0]) as u16;
        let dg = wpx[1].saturating_sub(bpx[1]) as u16;
        let dr = wpx[2].saturating_sub(bpx[2]) as u16;
        let avg_diff = ((db + dg + dr + 1) / 3).min(255) as u8;
        let a = 255u8.saturating_sub(avg_diff);
        if a > 0 {
            any_visible = true;
            dst[0] = bpx[0].min(a);
            dst[1] = bpx[1].min(a);
            dst[2] = bpx[2].min(a);
            dst[3] = a;
        }
    }
    any_visible.then_some(out)
}

unsafe fn query_wm_icon(hwnd: HWND, kind: u32) -> Option<HICON> {
    let mut res: usize = 0;
    let ok = SendMessageTimeoutW(
        hwnd,
        WM_GETICON,
        WPARAM(kind as usize),
        LPARAM(0),
        SMTO_ABORTIFHUNG,
        30,
        Some(&mut res),
    );
    (ok.0 != 0 && res != 0).then_some(HICON(res as _))
}

unsafe fn query_class_icon(
    hwnd: HWND,
    idx: windows::Win32::UI::WindowsAndMessaging::GET_CLASS_LONG_INDEX,
) -> Option<HICON> {
    let res = GetClassLongPtrW(hwnd, idx);
    (res != 0).then_some(HICON(res as _))
}

unsafe fn process_exe_wide(hwnd: HWND) -> Option<Vec<u16>> {
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == 0 {
        return None;
    }
    let proc_h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = vec![0u16; 520];
    let mut size = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(
        proc_h,
        PROCESS_NAME_WIN32,
        PWSTR(buf.as_mut_ptr()),
        &mut size,
    );
    let _ = CloseHandle(proc_h);
    if ok.is_err() || size == 0 {
        return None;
    }
    buf.truncate((size as usize).min(buf.len()));
    buf.push(0);
    Some(buf)
}

/// Returns the full UTF-8 executable path for a live Win32 window (resolving UWP CoreWindow first).
pub fn query_window_exe_path(hwnd_raw: isize) -> Option<String> {
    if hwnd_raw == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let target_hwnd = FindWindowExW(
            hwnd,
            HWND::default(),
            w!("Windows.UI.Core.CoreWindow"),
            PCWSTR::null(),
        )
        .ok()
        .filter(|h| !h.0.is_null())
        .unwrap_or(hwnd);
        let mut wide = process_exe_wide(target_hwnd).or_else(|| process_exe_wide(hwnd))?;
        if wide.last() == Some(&0) {
            wide.pop();
        }
        let path = String::from_utf16_lossy(&wide);
        (!path.trim().is_empty()).then_some(path)
    }
}

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn sh_file_icon(path_w: &[u16]) -> Option<IconGuard> {
    let mut shfi = SHFILEINFOW::default();
    let ok = SHGetFileInfoW(
        PCWSTR(path_w.as_ptr()),
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Some(&mut shfi),
        size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    (ok != 0 && !shfi.hIcon.0.is_null()).then_some(IconGuard {
        hicon: shfi.hIcon,
        owned: true,
    })
}

/// Extracts a `size x size` premultiplied BGRA icon from an executable path or bare command on PATH.
pub fn extract_file_icon_bgra(command: &str, size: u32) -> Option<Vec<u8>> {
    let cmd = command.trim().trim_matches('"');
    if cmd.is_empty() || size == 0 {
        return None;
    }
    let cmd_w = wide_null(cmd);
    unsafe {
        if let Some(guard) = sh_file_icon(&cmd_w) {
            return rasterize_hicon(guard.hicon, size);
        }
        // Fallback for bare command names like `notepad.exe` or `wt`.
        let mut buf = vec![0u16; 520];
        let ext_w = wide_null(".exe");
        let n = SearchPathW(
            PCWSTR::null(),
            PCWSTR(cmd_w.as_ptr()),
            PCWSTR(ext_w.as_ptr()),
            Some(&mut buf),
            None,
        ) as usize;
        if n > 0 && n < buf.len() {
            buf.truncate(n);
            buf.push(0);
            if let Some(guard) = sh_file_icon(&buf) {
                return rasterize_hicon(guard.hicon, size);
            }
        }
        None
    }
}

unsafe fn resolve_window_hicon(hwnd: HWND) -> Option<IconGuard> {
    if let Some(h) = query_wm_icon(hwnd, ICON_BIG)
        .or_else(|| query_wm_icon(hwnd, ICON_SMALL2))
        .or_else(|| query_wm_icon(hwnd, ICON_SMALL))
        .or_else(|| query_class_icon(hwnd, GCLP_HICON))
        .or_else(|| query_class_icon(hwnd, GCLP_HICONSM))
    {
        return Some(IconGuard {
            hicon: h,
            owned: false,
        });
    }

    // For UWP apps hosted inside ApplicationFrameHost, resolve the inner CoreWindow exe first.
    let target_hwnd = FindWindowExW(
        hwnd,
        HWND::default(),
        w!("Windows.UI.Core.CoreWindow"),
        PCWSTR::null(),
    )
    .ok()
    .filter(|h| !h.0.is_null())
    .unwrap_or(hwnd);
    let exe_w = process_exe_wide(target_hwnd).or_else(|| process_exe_wide(hwnd))?;
    let mut shfi = SHFILEINFOW::default();
    let ok = SHGetFileInfoW(
        PCWSTR(exe_w.as_ptr()),
        FILE_FLAGS_AND_ATTRIBUTES(0),
        Some(&mut shfi),
        size_of::<SHFILEINFOW>() as u32,
        SHGFI_ICON | SHGFI_LARGEICON,
    );
    if ok != 0 && !shfi.hIcon.0.is_null() {
        Some(IconGuard {
            hicon: shfi.hIcon,
            owned: true,
        })
    } else {
        None
    }
}

unsafe fn rasterize_hicon(hicon: HICON, size: u32) -> Option<Vec<u8>> {
    let hdc = CreateCompatibleDC(HDC::default());
    if hdc.0.is_null() {
        return None;
    }
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32), // top-down DIB
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits: *mut c_void = std::ptr::null_mut();
    let hbmp: HBITMAP = match CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(b) if !b.0.is_null() && !bits.is_null() => b,
        _ => {
            let _ = DeleteDC(hdc);
            return None;
        }
    };
    let old = SelectObject(hdc, hbmp);
    let byte_len = (size as usize) * (size as usize) * 4;
    let slice = std::slice::from_raw_parts_mut(bits as *mut u8, byte_len);

    slice.fill(0x00);
    let ok_black = DrawIconEx(
        hdc,
        0,
        0,
        hicon,
        size as i32,
        size as i32,
        0,
        None,
        DI_NORMAL,
    )
    .is_ok();
    let on_black = if ok_black { slice.to_vec() } else { Vec::new() };

    let on_white = if ok_black {
        for px in slice.as_chunks_mut::<4>().0 {
            px[0] = 0xFF;
            px[1] = 0xFF;
            px[2] = 0xFF;
            px[3] = 0x00;
        }
        if DrawIconEx(
            hdc,
            0,
            0,
            hicon,
            size as i32,
            size as i32,
            0,
            None,
            DI_NORMAL,
        )
        .is_ok()
        {
            slice.to_vec()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };

    SelectObject(hdc, old);
    let _ = DeleteObject(hbmp);
    let _ = DeleteDC(hdc);

    if on_black.is_empty() || on_white.is_empty() {
        return None;
    }
    recover_premul_bgra(&on_black, &on_white)
}

/// Extracts a `size x size` premultiplied BGRA app icon for a live Win32 window.
/// Returns `None` immediately for synthetic/dead HWNDs or windows without an icon.
pub fn extract_window_icon_bgra(hwnd_raw: isize, size: u32) -> Option<Vec<u8>> {
    if hwnd_raw == 0 || size == 0 {
        return None;
    }
    let hwnd = HWND(hwnd_raw as _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return None;
        }
        let guard = resolve_window_hicon(hwnd)?;
        rasterize_hicon(guard.hicon, size)
    }
}

fn get_or_load_icon_bmp<'a>(
    cache: &'a mut HashMap<isize, Option<ID2D1Bitmap>>,
    surf: &LayeredSurface,
    hwnd_raw: isize,
) -> Option<&'a ID2D1Bitmap> {
    cache
        .entry(hwnd_raw)
        .or_insert_with(|| {
            let bgra = extract_window_icon_bgra(hwnd_raw, ICON_BITMAP_SIZE)?;
            surf.create_bitmap_bgra(ICON_BITMAP_SIZE, ICON_BITMAP_SIZE, &bgra)
        })
        .as_ref()
}

/// Draws the real window icon (cached per surface), falling back to a Nerd Font glyph
/// when the HWND has no accessible icon (including synthetic handles in offscreen tests).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_app_icon_bare(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    cache: &mut HashMap<isize, Option<ID2D1Bitmap>>,
    hwnd_raw: isize,
    process_name: &str,
    rect: D2D_RECT_F,
    glyph_color: D2D1_COLOR_F,
    opacity: f32,
) {
    if let Some(bmp) = get_or_load_icon_bmp(cache, surf, hwnd_raw) {
        surf.draw_bitmap_opacity(bmp, rect, opacity);
        return;
    }
    let mut col = glyph_color;
    col.a = (col.a * opacity).clamp(0.0, 1.0);
    surf.draw_text(
        ctx,
        theme::process_app_icon(process_name),
        rect,
        FontKind::Icon13,
        col,
        TextAlign::Center,
    );
}

/// Draws a pinned app icon (cached by command string), falling back to a Nerd Font glyph.
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw_pinned_app_icon(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    cache: &mut HashMap<String, Option<ID2D1Bitmap>>,
    command: &str,
    process_name: &str,
    rect: D2D_RECT_F,
    glyph_color: D2D1_COLOR_F,
    opacity: f32,
) {
    let bmp = cache
        .entry(command.to_string())
        .or_insert_with(|| {
            let bgra = extract_file_icon_bgra(command, ICON_BITMAP_SIZE)?;
            surf.create_bitmap_bgra(ICON_BITMAP_SIZE, ICON_BITMAP_SIZE, &bgra)
        })
        .as_ref();
    if let Some(bmp) = bmp {
        surf.draw_bitmap_opacity(bmp, rect, opacity);
        return;
    }
    let mut col = glyph_color;
    col.a = (col.a * opacity).clamp(0.0, 1.0);
    surf.draw_text(
        ctx,
        theme::process_app_icon(process_name),
        rect,
        FontKind::Icon13,
        col,
        TextAlign::Center,
    );
}

/// Draws the real window icon (cached per popup session), falling back to a framed Nerd Font glyph
/// when the HWND has no accessible icon (including synthetic handles in offscreen tests).
pub(crate) fn draw_app_icon(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    cache: &mut HashMap<isize, Option<ID2D1Bitmap>>,
    hwnd_raw: isize,
    process_name: &str,
    rect: D2D_RECT_F,
    glyph_color: D2D1_COLOR_F,
) {
    if let Some(bmp) = get_or_load_icon_bmp(cache, surf, hwnd_raw) {
        surf.draw_bitmap(bmp, rect);
        return;
    }
    let th = theme::active();
    surf.fill_rounded_rect(rect, 5.0, th.pill_bg);
    surf.stroke_rounded_rect(rect, 5.0, th.border_subtle, 1.0, None);
    surf.draw_text(
        ctx,
        theme::process_app_icon(process_name),
        rect,
        FontKind::Icon13,
        glyph_color,
        TextAlign::Center,
    );
}
