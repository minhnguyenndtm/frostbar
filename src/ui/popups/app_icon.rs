use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;
use std::path::{Component, Path, PathBuf};

use windows::core::{w, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{SearchPathW, FILE_FLAGS_AND_ATTRIBUTES};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::{
    IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY,
};
use windows::Win32::UI::Shell::{SHGetFileInfoW, SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, DrawIconEx, EnumChildWindows, FindWindowExW, GetClassLongPtrW,
    GetWindowThreadProcessId, IsWindow, SendMessageTimeoutW, DI_NORMAL, GCLP_HICON, GCLP_HICONSM,
    HICON, ICON_BIG, ICON_SMALL, ICON_SMALL2, SMTO_ABORTIFHUNG, WM_GETICON,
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

unsafe fn resolve_uwp_child_hwnd(hwnd: HWND) -> HWND {
    let mut host_pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut host_pid));
    if let Ok(cw) = FindWindowExW(
        hwnd,
        HWND::default(),
        w!("Windows.UI.Core.CoreWindow"),
        PCWSTR::null(),
    ) {
        if !cw.0.is_null() {
            let mut cw_pid = 0u32;
            GetWindowThreadProcessId(cw, Some(&mut cw_pid));
            if host_pid == 0 || (cw_pid != 0 && cw_pid != host_pid) {
                return cw;
            }
        }
    }
    struct EnumCtx {
        host_pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn cb(child: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut EnumCtx);
        let mut pid = 0u32;
        GetWindowThreadProcessId(child, Some(&mut pid));
        if pid != 0 && pid != ctx.host_pid {
            ctx.found = child;
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut ctx = EnumCtx {
        host_pid,
        found: HWND::default(),
    };
    let _ = EnumChildWindows(hwnd, Some(cb), LPARAM(&mut ctx as *mut EnumCtx as isize));
    if !ctx.found.0.is_null() {
        ctx.found
    } else {
        hwnd
    }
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
        let target_hwnd = resolve_uwp_child_hwnd(hwnd);
        let mut wide = process_exe_wide(target_hwnd).or_else(|| process_exe_wide(hwnd))?;
        if wide.last() == Some(&0) {
            wide.pop();
        }
        let path = String::from_utf16_lossy(&wide);
        (!path.trim().is_empty()).then_some(path)
    }
}

fn is_safe_rel_path(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains(':') {
        return false;
    }
    let normalized = trimmed.replace('\\', "/");
    if normalized.starts_with('/') {
        return false;
    }
    Path::new(&normalized).components().all(|c| {
        !matches!(
            c,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    })
}

fn find_xml_attr_value(xml_lower: &str, xml_orig: &str, attr_name_lower: &str) -> Option<String> {
    let mut search_from = 0usize;
    while let Some(rel) = xml_lower[search_from..].find(attr_name_lower) {
        let pos = search_from + rel;
        let prev_ok = pos == 0
            || xml_lower.as_bytes()[pos - 1].is_ascii_whitespace()
            || xml_lower.as_bytes()[pos - 1] == b'<';
        let after = pos + attr_name_lower.len();
        if prev_ok {
            let rest = &xml_orig[after..];
            let trimmed = rest.trim_start();
            if let Some(after_eq) = trimmed.strip_prefix('=') {
                let val_part = after_eq.trim_start();
                let quote = val_part.as_bytes().first().copied();
                if quote == Some(b'"') || quote == Some(b'\'') {
                    let qch = quote.unwrap() as char;
                    let inner = &val_part[1..];
                    if let Some(end) = inner.find(qch) {
                        let candidate = inner[..end].trim();
                        if is_safe_rel_path(candidate) {
                            return Some(candidate.to_string());
                        }
                    }
                }
            }
        }
        search_from = after;
    }
    None
}

fn find_xml_tag_body(xml_lower: &str, xml_orig: &str, tag_lower: &str) -> Option<String> {
    let open = format!("<{tag_lower}>");
    let close = format!("</{tag_lower}>");
    let start = xml_lower.find(&open)? + open.len();
    let end = start + xml_lower[start..].find(&close)?;
    let candidate = xml_orig[start..end].trim();
    is_safe_rel_path(candidate).then(|| candidate.to_string())
}

/// Extracts the relative icon asset path declared in an `AppxManifest.xml`.
/// Prefers `Square44x44Logo`, then `Square30x30Logo`, then `<Logo>`.
pub fn parse_appx_logo_rel_path(manifest_xml: &str) -> Option<String> {
    let lower = manifest_xml.to_ascii_lowercase();
    find_xml_attr_value(&lower, manifest_xml, "square44x44logo")
        .or_else(|| find_xml_attr_value(&lower, manifest_xml, "square30x30logo"))
        .or_else(|| find_xml_tag_body(&lower, manifest_xml, "logo"))
}

fn find_appx_manifest(exe_path: &Path) -> Option<(PathBuf, PathBuf)> {
    let exe_dir = exe_path.parent()?;
    for root in [Some(exe_dir), exe_dir.parent()].into_iter().flatten() {
        let manifest = root.join("AppxManifest.xml");
        if manifest.is_file() {
            return Some((root.to_path_buf(), manifest));
        }
    }
    None
}

fn score_appx_logo_candidate(qualifiers_lower: &str, prefer_light_surface: bool) -> i32 {
    if qualifiers_lower.is_empty() {
        return 50;
    }
    let mut score = 0i32;
    if qualifiers_lower.contains("contrast-black") || qualifiers_lower.contains("contrast-white") {
        score -= 1000;
    }
    let has_light_unplated = qualifiers_lower.contains("altform-lightunplated");
    let has_unplated = qualifiers_lower.contains("altform-unplated");
    let has_theme_light = qualifiers_lower.contains("theme-light");
    let has_theme_dark = qualifiers_lower.contains("theme-dark");
    if prefer_light_surface {
        if has_light_unplated {
            score += 300;
        } else if has_theme_light {
            score += 150;
        } else if has_unplated {
            score += 120;
        }
        if has_theme_dark {
            score -= 150;
        }
    } else {
        if has_unplated {
            score += 300;
        } else if has_theme_dark {
            score += 150;
        }
        if has_light_unplated {
            score -= 200;
        }
        if has_theme_light {
            score -= 150;
        }
    }
    for tok in qualifiers_lower.split(['_', '.']) {
        score += match tok {
            "targetsize-32" => 120,
            "targetsize-48" => 115,
            "targetsize-64" => 105,
            "targetsize-24" => 95,
            "targetsize-96" | "targetsize-128" | "targetsize-256" => 80,
            "targetsize-16" | "targetsize-20" => 40,
            "scale-200" => 100,
            "scale-150" => 95,
            "scale-125" => 90,
            "scale-100" => 80,
            "scale-400" => 75,
            _ => 0,
        };
    }
    score
}

/// Picks the best matching icon asset in a package root for the given relative manifest logo path.
pub fn pick_best_appx_logo_file(
    pkg_root: &Path,
    rel_logo: &str,
    prefer_light_surface: bool,
) -> Option<PathBuf> {
    if !is_safe_rel_path(rel_logo) {
        return None;
    }
    let normalized = rel_logo.trim().replace('\\', "/");
    let rel_path = Path::new(&normalized);
    let stem_lower = rel_path.file_stem()?.to_string_lossy().to_ascii_lowercase();
    let dir = match rel_path.parent() {
        Some(p) if !p.as_os_str().is_empty() => pkg_root.join(p),
        _ => pkg_root.to_path_buf(),
    };
    let mut best: Option<(i32, String, PathBuf)> = None;
    if let Ok(entries) = std::fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_file() {
                continue;
            }
            let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
                continue;
            };
            let ext_lower = ext.to_ascii_lowercase();
            if !matches!(ext_lower.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                continue;
            }
            let Some(file_stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let file_stem_lower = file_stem.to_ascii_lowercase();
            let qualifiers = if file_stem_lower == stem_lower {
                ""
            } else if let Some(rest) = file_stem_lower.strip_prefix(&format!("{stem_lower}.")) {
                rest
            } else {
                continue;
            };
            let score = score_appx_logo_candidate(qualifiers, prefer_light_surface);
            let name_lower = path
                .file_name()
                .map(|n| n.to_string_lossy().to_ascii_lowercase())
                .unwrap_or_default();
            let is_better = match &best {
                None => true,
                Some((best_score, best_name, _)) => {
                    score > *best_score || (score == *best_score && name_lower < *best_name)
                }
            };
            if is_better {
                best = Some((score, name_lower, path));
            }
        }
    }
    if let Some((_, _, path)) = best {
        return Some(path);
    }
    let fallback = pkg_root.join(rel_path);
    fallback.is_file().then_some(fallback)
}

fn load_appx_icon_from_root(
    pkg_root: &Path,
    size: u32,
    prefer_light_surface: bool,
) -> Option<Vec<u8>> {
    if size == 0 {
        return None;
    }
    let manifest_path = pkg_root.join("AppxManifest.xml");
    let meta = std::fs::metadata(&manifest_path).ok()?;
    if meta.len() > 256 * 1024 {
        return None;
    }
    let xml = std::fs::read_to_string(&manifest_path).ok()?;
    let rel_logo = parse_appx_logo_rel_path(&xml)?;
    let logo_path = pick_best_appx_logo_file(pkg_root, &rel_logo, prefer_light_surface)?;
    if std::fs::metadata(&logo_path).ok()?.len() > 4 * 1024 * 1024 {
        return None;
    }
    let bytes = std::fs::read(&logo_path).ok()?;
    let img = crate::surface::decode_image_rgba_bounded(&bytes, 2048, 32 * 1024 * 1024)?;
    let (src_w, src_h) = img.dimensions();
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let scale = (size as f32 / src_w as f32).min(size as f32 / src_h as f32);
    let dst_w = ((src_w as f32 * scale).round() as u32).clamp(1, size);
    let dst_h = ((src_h as f32 * scale).round() as u32).clamp(1, size);
    let resized =
        image::imageops::resize(&img, dst_w, dst_h, image::imageops::FilterType::Triangle);
    let mut canvas = image::RgbaImage::new(size, size);
    let ox = i64::from((size - dst_w) / 2);
    let oy = i64::from((size - dst_h) / 2);
    image::imageops::overlay(&mut canvas, &resized, ox, oy);
    Some(crate::surface::rgba_to_premul_bgra(canvas.as_raw()))
}

/// Loads and premultiplies a packaged UWP/MSIX app icon from its `AppxManifest.xml`.
pub fn load_appx_icon_bgra(
    exe_path: &Path,
    size: u32,
    prefer_light_surface: bool,
) -> Option<Vec<u8>> {
    if size == 0 {
        return None;
    }
    let (pkg_root, _) = find_appx_manifest(exe_path)?;
    load_appx_icon_from_root(&pkg_root, size, prefer_light_surface)
}

/// Splits an MSIX AppUserModelID (`<name>_<publisher_id>!<app_id>`) into `(name, publisher_id)`.
pub fn parse_aumid_package_family(aumid: &str) -> Option<(&str, &str)> {
    let (pfn, app_id) = aumid.trim().split_once('!')?;
    if pfn.is_empty() || app_id.is_empty() {
        return None;
    }
    let (name, pub_id) = pfn.rsplit_once('_')?;
    if name.is_empty() || pub_id.is_empty() {
        return None;
    }
    Some((name, pub_id))
}

/// Matches a package full-name registry key (`<name>_<ver>_<arch>_<res>_<pub_id>`) to a family.
pub fn matches_package_family(subkey: &str, name: &str, pub_id: &str) -> bool {
    if subkey.len() <= name.len() + pub_id.len() + 2 {
        return false;
    }
    let sub_l = subkey.to_ascii_lowercase();
    let name_prefix = format!("{}_", name.to_ascii_lowercase());
    let pub_suffix = format!("_{}", pub_id.to_ascii_lowercase());
    sub_l.starts_with(&name_prefix) && sub_l.ends_with(&pub_suffix)
}

fn is_browser_pwa_host(path: &str) -> bool {
    let Some(file) = Path::new(path).file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    matches!(
        file.to_ascii_lowercase().as_str(),
        "msedge.exe" | "chrome.exe" | "brave.exe" | "browser.exe" | "vivaldi.exe"
    )
}

unsafe fn query_window_aumid(hwnd: HWND) -> Option<String> {
    const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
        fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3),
        pid: 5,
    };
    let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
    let pv = store.GetValue(&PKEY_APP_USER_MODEL_ID).ok()?;
    let s = pv.to_string();
    let trimmed = s.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn find_appx_package_root_by_aumid(aumid: &str) -> Option<PathBuf> {
    let (name, pub_id) = parse_aumid_package_family(aumid)?;
    unsafe {
        let mut hkey = HKEY::default();
        let path = w!(
            "Software\\Classes\\Local Settings\\Software\\Microsoft\\Windows\\CurrentVersion\\AppModel\\Repository\\Packages"
        );
        if RegOpenKeyExW(HKEY_CURRENT_USER, path, 0, KEY_READ, &mut hkey) != ERROR_SUCCESS {
            return None;
        }
        let mut idx = 0u32;
        let mut found: Option<PathBuf> = None;
        let mut name_buf = [0u16; 260];
        loop {
            let mut name_len = name_buf.len() as u32;
            let rc = RegEnumKeyExW(
                hkey,
                idx,
                PWSTR(name_buf.as_mut_ptr()),
                &mut name_len,
                None,
                PWSTR::null(),
                None,
                None,
            );
            if rc != ERROR_SUCCESS {
                break;
            }
            idx += 1;
            let subkey = String::from_utf16_lossy(&name_buf[..name_len as usize]);
            if !matches_package_family(&subkey, name, pub_id) {
                continue;
            }
            let mut sub_hkey = HKEY::default();
            let sub_w = wide_null(&subkey);
            if RegOpenKeyExW(hkey, PCWSTR(sub_w.as_ptr()), 0, KEY_READ, &mut sub_hkey)
                != ERROR_SUCCESS
            {
                continue;
            }
            let mut val_type = REG_VALUE_TYPE::default();
            let mut val_buf = vec![0u8; 1024];
            let mut val_len = val_buf.len() as u32;
            let qrc = RegQueryValueExW(
                sub_hkey,
                w!("PackageRootFolder"),
                None,
                Some(&mut val_type),
                Some(val_buf.as_mut_ptr()),
                Some(&mut val_len),
            );
            let _ = RegCloseKey(sub_hkey);
            if qrc == ERROR_SUCCESS && matches!(val_type, REG_SZ | REG_EXPAND_SZ) && val_len >= 2 {
                let units = (val_len as usize) / 2;
                let u16s: Vec<u16> = val_buf[..units * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let root_str = String::from_utf16_lossy(&u16s);
                let root_str = root_str.trim_end_matches('\0').trim();
                if !root_str.is_empty() {
                    let candidate = PathBuf::from(root_str);
                    if candidate.is_dir() {
                        found = Some(candidate);
                        break;
                    }
                }
            }
        }
        let _ = RegCloseKey(hkey);
        found
    }
}

fn load_appx_icon_for_aumid(aumid: &str, size: u32, prefer_light_surface: bool) -> Option<Vec<u8>> {
    let pkg_root = find_appx_package_root_by_aumid(aumid)?;
    load_appx_icon_from_root(&pkg_root, size, prefer_light_surface)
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
    if let Some(bgra) = load_appx_icon_bgra(Path::new(cmd), size, theme::active().is_light) {
        return Some(bgra);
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

unsafe fn query_window_direct_hicon(hwnd: HWND) -> Option<IconGuard> {
    query_wm_icon(hwnd, ICON_BIG)
        .or_else(|| query_wm_icon(hwnd, ICON_SMALL2))
        .or_else(|| query_wm_icon(hwnd, ICON_SMALL))
        .or_else(|| query_class_icon(hwnd, GCLP_HICON))
        .or_else(|| query_class_icon(hwnd, GCLP_HICONSM))
        .map(|h| IconGuard {
            hicon: h,
            owned: false,
        })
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

enum IconExtractResult {
    Ready(Vec<u8>),
    Deferred,
    Missing,
}

pub fn is_application_frame_host_path(path: &str) -> bool {
    Path::new(path)
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("applicationframehost.exe"))
}

/// Returns `true` for executables inside a restricted `Program Files\WindowsApps` package dir
/// (excluding launchable `%LOCALAPPDATA%\Microsoft\WindowsApps` execution aliases).
pub fn is_windows_apps_package_path(path: &str) -> bool {
    let lower = path.replace('/', "\\").to_ascii_lowercase();
    lower.contains("\\program files\\windowsapps\\")
        || lower.contains("\\program files (x86)\\windowsapps\\")
}

fn extract_window_icon_bgra_status(hwnd_raw: isize, size: u32) -> IconExtractResult {
    if hwnd_raw == 0 || size == 0 {
        return IconExtractResult::Missing;
    }
    let hwnd = HWND(hwnd_raw as _);
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return IconExtractResult::Missing;
        }
        let target_hwnd = resolve_uwp_child_hwnd(hwnd);
        let exe_w_opt = process_exe_wide(target_hwnd).or_else(|| process_exe_wide(hwnd));
        let exe_str = exe_w_opt
            .as_deref()
            .map(|w| String::from_utf16_lossy(w.strip_suffix(&[0]).unwrap_or(w)))
            .unwrap_or_default();
        let prefer_light = theme::active().is_light;
        // Edge/Chromium MSIX PWAs run inside the browser exe whose WM_GETICON may be the
        // browser icon; prefer the window's packaged AUMID manifest icon first.
        if is_browser_pwa_host(&exe_str) {
            if let Some(bgra) = query_window_aumid(hwnd)
                .and_then(|id| load_appx_icon_for_aumid(&id, size, prefer_light))
            {
                return IconExtractResult::Ready(bgra);
            }
        }
        if is_application_frame_host_path(&exe_str) {
            return IconExtractResult::Deferred;
        }
        if let Some(guard) = query_window_direct_hicon(hwnd) {
            return match rasterize_hicon(guard.hicon, size) {
                Some(bgra) => IconExtractResult::Ready(bgra),
                None => IconExtractResult::Missing,
            };
        }
        let Some(exe_w) = exe_w_opt else {
            return IconExtractResult::Missing;
        };
        if !exe_str.trim().is_empty() {
            if let Some(bgra) = load_appx_icon_bgra(Path::new(&exe_str), size, prefer_light) {
                return IconExtractResult::Ready(bgra);
            }
        }
        if let Some(bgra) = query_window_aumid(hwnd)
            .and_then(|id| load_appx_icon_for_aumid(&id, size, prefer_light))
        {
            return IconExtractResult::Ready(bgra);
        }
        let Some(guard) = sh_file_icon(&exe_w) else {
            return IconExtractResult::Missing;
        };
        match rasterize_hicon(guard.hicon, size) {
            Some(bgra) => IconExtractResult::Ready(bgra),
            None => IconExtractResult::Missing,
        }
    }
}

/// Extracts a `size x size` premultiplied BGRA app icon for a live Win32 window.
/// Returns `None` immediately for synthetic/dead HWNDs or windows without an icon.
pub fn extract_window_icon_bgra(hwnd_raw: isize, size: u32) -> Option<Vec<u8>> {
    match extract_window_icon_bgra_status(hwnd_raw, size) {
        IconExtractResult::Ready(bgra) => Some(bgra),
        IconExtractResult::Deferred | IconExtractResult::Missing => None,
    }
}

fn get_or_load_icon_bmp<'a>(
    cache: &'a mut HashMap<isize, Option<ID2D1Bitmap>>,
    surf: &LayeredSurface,
    hwnd_raw: isize,
) -> Option<&'a ID2D1Bitmap> {
    if cache.contains_key(&hwnd_raw) {
        return cache.get(&hwnd_raw).and_then(|o| o.as_ref());
    }
    match extract_window_icon_bgra_status(hwnd_raw, ICON_BITMAP_SIZE) {
        IconExtractResult::Ready(bgra) => {
            let bmp = surf.create_bitmap_bgra(ICON_BITMAP_SIZE, ICON_BITMAP_SIZE, &bgra);
            cache.insert(hwnd_raw, bmp);
            cache.get(&hwnd_raw).and_then(|o| o.as_ref())
        }
        IconExtractResult::Deferred => None,
        IconExtractResult::Missing => {
            cache.insert(hwnd_raw, None);
            None
        }
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_tmp_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!(
            "frostbar_uwp_icon_{tag}_{}_{}",
            std::process::id(),
            nanos
        ))
    }

    #[test]
    fn is_application_frame_host_path_detects_uwp_host_case_insensitively() {
        assert!(is_application_frame_host_path(
            r"C:\WINDOWS\system32\ApplicationFrameHost.exe"
        ));
        assert!(is_application_frame_host_path("applicationframehost.exe"));
        assert!(!is_application_frame_host_path(
            r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe"
        ));
        assert!(!is_application_frame_host_path("CalculatorApp.exe"));
    }

    #[test]
    fn is_windows_apps_package_path_distinguishes_package_dir_from_alias() {
        assert!(is_windows_apps_package_path(
            r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.0_x64__8wekyb3d8bbwe\CalculatorApp.exe"
        ));
        assert!(is_windows_apps_package_path(
            "D:/Program Files (x86)/WindowsApps/Pkg/App.exe"
        ));
        assert!(!is_windows_apps_package_path(
            r"C:\Users\demo\AppData\Local\Microsoft\WindowsApps\wt.exe"
        ));
        assert!(!is_windows_apps_package_path(
            r"C:\Windows\System32\notepad.exe"
        ));
    }

    #[test]
    fn parse_appx_logo_rel_path_extracts_square44_fallback_logo_and_rejects_traversal() {
        let xml_sq44 = r#"<Package><Properties><Logo>images\store.png</Logo></Properties><Applications><Application><uap:VisualElements Square44x44Logo="Images\logo.png" /></Application></Applications></Package>"#;
        assert_eq!(
            parse_appx_logo_rel_path(xml_sq44).as_deref(),
            Some(r"Images\logo.png")
        );

        let xml_logo_only =
            r#"<Package><Properties><Logo>images\fallback.png</Logo></Properties></Package>"#;
        assert_eq!(
            parse_appx_logo_rel_path(xml_logo_only).as_deref(),
            Some(r"images\fallback.png")
        );

        let xml_traversal = r#"<Package><Applications><Application><uap:VisualElements Square44x44Logo="..\secret.png" /></Application></Applications></Package>"#;
        assert_eq!(parse_appx_logo_rel_path(xml_traversal), None);
    }

    #[test]
    fn pick_best_appx_logo_file_prefers_dark_or_light_unplated_and_skips_contrast() {
        let dir = unique_tmp_dir("pick");
        let imgs = dir.join("images");
        std::fs::create_dir_all(&imgs).unwrap();
        for name in [
            "logo.png",
            "logo.scale-200_altform-unplated.png",
            "logo.scale-200_altform-lightunplated.png",
            "logo.contrast-black_scale-200.png",
            "logo.contrast-white_scale-200.png",
        ] {
            std::fs::write(imgs.join(name), b"stub").unwrap();
        }

        let dark_pick = pick_best_appx_logo_file(&dir, r"Images\logo.png", false)
            .expect("dark pick should exist");
        assert_eq!(
            dark_pick.file_name().and_then(|n| n.to_str()),
            Some("logo.scale-200_altform-unplated.png")
        );

        let light_pick = pick_best_appx_logo_file(&dir, r"Images\logo.png", true)
            .expect("light pick should exist");
        assert_eq!(
            light_pick.file_name().and_then(|n| n.to_str()),
            Some("logo.scale-200_altform-lightunplated.png")
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn load_appx_icon_bgra_decodes_resizes_and_premultiplies_png() {
        let dir = unique_tmp_dir("decode");
        let imgs = dir.join("images");
        std::fs::create_dir_all(&imgs).unwrap();
        std::fs::write(
            dir.join("AppxManifest.xml"),
            r#"<Package><Applications><Application><uap:VisualElements Square44x44Logo="images\logo.png" /></Application></Applications></Package>"#,
        )
        .unwrap();
        // 44x44 semi-transparent pure red image (RGBA = 255, 0, 0, 128)
        let src = image::RgbaImage::from_pixel(44, 44, image::Rgba([255, 0, 0, 128]));
        src.save(imgs.join("logo.scale-200_altform-unplated.png"))
            .unwrap();

        let fake_exe = dir.join("FakeUwp.exe");
        let bgra = load_appx_icon_bgra(&fake_exe, 32, false).expect("should decode UWP icon");
        assert_eq!(bgra.len(), 32 * 32 * 4);
        let mid = (16 * 32 + 16) * 4;
        assert_eq!(bgra[mid + 3], 128);
        assert!((bgra[mid + 2] as i32 - 128).abs() <= 2); // premultiplied R
        assert_eq!(bgra[mid + 1], 0);
        assert_eq!(bgra[mid], 0);

        let _ = std::fs::remove_dir_all(&dir);

        let settings_exe = Path::new(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe");
        if settings_exe.is_file() {
            let s_bgra = load_appx_icon_bgra(settings_exe, 32, false)
                .expect("SystemSettings.exe Appx icon should load");
            assert_eq!(s_bgra.len(), 32 * 32 * 4);
            let visible = s_bgra
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|p| p[3] > 20)
                .count();
            assert!(
                visible > 20,
                "expected visible pixels in SystemSettings icon"
            );
        }
    }

    #[test]
    fn aumid_package_family_parsing_and_matching() {
        assert_eq!(
            parse_aumid_package_family("github.com-8B11BEB2_2t1n1bqhyggy0!App"),
            Some(("github.com-8B11BEB2", "2t1n1bqhyggy0"))
        );
        assert_eq!(parse_aumid_package_family("MSEdge"), None);
        assert_eq!(parse_aumid_package_family("NoPubId!App"), None);
        assert_eq!(parse_aumid_package_family("Pkg_Pub!"), None);

        assert!(matches_package_family(
            "github.com-8B11BEB2_1.0.0.0_neutral__2t1n1bqhyggy0",
            "github.com-8B11BEB2",
            "2t1n1bqhyggy0"
        ));
        assert!(matches_package_family(
            "GITHUB.COM-8B11BEB2_2.0.0.0_x64__2T1N1BQHYGGY0",
            "github.com-8B11BEB2",
            "2t1n1bqhyggy0"
        ));
        assert!(!matches_package_family(
            "github.com-8B11BEB2_2t1n1bqhyggy0",
            "github.com-8B11BEB2",
            "2t1n1bqhyggy0"
        ));
        assert!(!matches_package_family(
            "other.app_1.0.0.0_neutral__2t1n1bqhyggy0",
            "github.com-8B11BEB2",
            "2t1n1bqhyggy0"
        ));

        assert!(is_browser_pwa_host(
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe"
        ));
        assert!(!is_browser_pwa_host(r"C:\Windows\System32\notepad.exe"));
    }
}
