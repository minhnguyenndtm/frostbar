use std::collections::hash_map::DefaultHasher;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_SZ,
};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, FindWindowW, GetWindow, GetWindowLongW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, LoadCursorW, PostMessageW,
    RegisterClassW, SetWindowPos, GWL_EXSTYLE, GW_HWNDPREV, HWND_TOP, IDC_ARROW, SWP_NOACTIVATE,
    SWP_NOZORDER, SWP_SHOWWINDOW, WM_CLOSE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::config::BorderConfig;
use crate::core::state::BorderTarget;
use crate::core::theme::ThemePalette;
use crate::surface::{D2DContext, LayeredSurface};

const MAX_BORDER_OVERLAYS: usize = 12;
/// Delay before releasing the shared border scratch surface after the last redraw.
pub const BORDER_SCRATCH_IDLE_EVICT: Duration = Duration::from_secs(4);

/// Parses `#RRGGBB` or `#RRGGBBAA` into a Direct2D color.
pub fn parse_hex_color(input: &str) -> Option<D2D1_COLOR_F> {
    let hex = input.trim().strip_prefix('#').unwrap_or(input.trim());
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            Some(D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: 1.0,
            })
        }
        8 => {
            let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
            let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
            let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
            let a = u8::from_str_radix(&hex[6..8], 16).ok()?;
            Some(D2D1_COLOR_F {
                r: r as f32 / 255.0,
                g: g as f32 / 255.0,
                b: b as f32 / 255.0,
                a: a as f32 / 255.0,
            })
        }
        _ => None,
    }
}

pub fn is_windows_11() -> bool {
    static IS_WIN11: OnceLock<bool> = OnceLock::new();
    *IS_WIN11.get_or_init(|| unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return false;
        }
        let mut buf = [0u16; 64];
        let mut size = (buf.len() * 2) as u32;
        let mut kind = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            w!("CurrentBuildNumber"),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut size),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return false;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let s = String::from_utf16_lossy(&buf[..len]);
        s.trim().parse::<u32>().is_ok_and(|build| build >= 22000)
    })
}

pub fn resolve_border_radius(radius_cfg: &str, corner_override: Option<f32>, win11: bool) -> f32 {
    let trimmed = radius_cfg.trim();
    if trimmed.eq_ignore_ascii_case("auto") {
        corner_override.unwrap_or(if win11 { 8.0 } else { 0.0 })
    } else {
        trimmed
            .trim_end_matches("px")
            .trim()
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 0.0)
            .unwrap_or(if win11 { 8.0 } else { 0.0 })
    }
}

/// Computes the physical overlay window rect `(x, y, width, height)` for a target frame.
/// Positive `offset_px` expands outward; negative pulls inward over the frame edge.
pub fn compute_border_overlay_rect(
    frame: [i32; 4],
    width_px: i32,
    offset_px: i32,
) -> (i32, i32, i32, i32) {
    let fw = (frame[2] - frame[0]).max(1);
    let fh = (frame[3] - frame[1]).max(1);
    let min_pad = -((fw.min(fh) - 1) / 2);
    let pad = (width_px.max(1) + offset_px).max(min_pad);
    let x = frame[0] - pad;
    let y = frame[1] - pad;
    let r = frame[2] + pad;
    let b = frame[3] + pad;
    (x, y, (r - x).max(1), (b - y).max(1))
}

/// Resolves active gradient colors and inactive stroke color for borders.
/// When `cfg.auto_sync_theme` is `true`, derives them from the active `ThemePalette`.
pub fn resolve_border_colors(
    cfg: &BorderConfig,
    palette: &ThemePalette,
) -> (Vec<D2D1_COLOR_F>, D2D1_COLOR_F) {
    if cfg.auto_sync_theme {
        if palette.liquid_glass {
            let active = vec![
                crate::core::theme::rgba(255, 255, 255, 0.90),
                palette.accent_sky,
                palette.accent_cyan,
                crate::core::theme::rgba(230, 242, 255, 0.84),
            ];
            let inactive = if palette.is_light {
                crate::core::theme::rgba(15, 20, 28, 0.26)
            } else {
                crate::core::theme::rgba(255, 255, 255, 0.22)
            };
            return (active, inactive);
        }
        let active = vec![
            palette.accent_cyan,
            palette.accent_sky,
            palette.accent_indigo,
        ];
        let inactive = D2D1_COLOR_F {
            r: palette.text_muted.r,
            g: palette.text_muted.g,
            b: palette.text_muted.b,
            a: 0.45,
        };
        return (active, inactive);
    }
    let active: Vec<D2D1_COLOR_F> = cfg
        .active_colors
        .iter()
        .filter_map(|s| parse_hex_color(s))
        .collect();
    let inactive = parse_hex_color(&cfg.inactive_color).unwrap_or(D2D1_COLOR_F {
        r: 0.12,
        g: 0.16,
        b: 0.23,
        a: 0.53,
    });
    (active, inactive)
}

fn hash_color(h: &mut DefaultHasher, c: D2D1_COLOR_F) {
    c.r.to_bits().hash(h);
    c.g.to_bits().hash(h);
    c.b.to_bits().hash(h);
    c.a.to_bits().hash(h);
}

pub fn border_config_hash(
    cfg: &BorderConfig,
    active_colors: &[D2D1_COLOR_F],
    inactive_color: D2D1_COLOR_F,
) -> u64 {
    let mut h = DefaultHasher::new();
    cfg.auto_sync_theme.hash(&mut h);
    cfg.width.hash(&mut h);
    cfg.offset.hash(&mut h);
    cfg.radius.hash(&mut h);
    active_colors.len().hash(&mut h);
    for &c in active_colors {
        hash_color(&mut h, c);
    }
    cfg.active_angle_deg.to_bits().hash(&mut h);
    hash_color(&mut h, inactive_color);
    cfg.show_inactive.hash(&mut h);
    h.finish()
}

unsafe extern "system" fn border_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        if let Ok(ipc) = FindWindowW(w!("FrostBarIpc"), None) {
            if !ipc.0.is_null() {
                let mut pid = 0u32;
                GetWindowThreadProcessId(ipc, Some(&mut pid));
                if pid == std::process::id() {
                    let _ = PostMessageW(ipc, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wp, lp)
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct RenderKey {
    phys_w: i32,
    phys_h: i32,
    dpi_bits: u32,
    is_focused: bool,
    radius_bits: u32,
    cfg_hash: u64,
}

struct BorderOverlay {
    hwnd: HWND,
    last_key: Option<RenderKey>,
    last_pos: (i32, i32),
}

impl Drop for BorderOverlay {
    fn drop(&mut self) {
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

pub struct BorderManager {
    hinstance: HINSTANCE,
    class_registered: bool,
    overlays: HashMap<isize, BorderOverlay>,
    scratch: Option<LayeredSurface>,
    last_draw: Option<Instant>,
}

impl BorderManager {
    pub fn new(hinstance: HINSTANCE) -> Self {
        Self {
            hinstance,
            class_registered: false,
            overlays: HashMap::new(),
            scratch: None,
            last_draw: None,
        }
    }

    fn ensure_class(&mut self) {
        if self.class_registered {
            return;
        }
        unsafe {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(border_wnd_proc),
                hInstance: self.hinstance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("FrostBarBorder"),
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        }
        self.class_registered = true;
    }

    pub fn sync(
        &mut self,
        ctx: &D2DContext,
        targets: &[BorderTarget],
        cfg: &BorderConfig,
        enabled: bool,
    ) {
        if !enabled || targets.is_empty() {
            self.destroy_all();
            return;
        }

        let win11 = is_windows_11();
        let palette = crate::core::theme::active();
        let (active_colors, inactive_color) = resolve_border_colors(cfg, &palette);
        let cfg_hash = border_config_hash(cfg, &active_colors, inactive_color);

        let filtered: Vec<&BorderTarget> = targets
            .iter()
            .filter(|t| t.is_focused || cfg.show_inactive)
            .take(MAX_BORDER_OVERLAYS)
            .collect();

        // Destroy overlays for windows that are no longer targeted.
        let keep: Vec<isize> = filtered.iter().map(|t| t.hwnd).collect();
        self.overlays.retain(|k, _| keep.contains(k));

        if filtered.is_empty() {
            return;
        }
        self.ensure_class();

        // Reuse one shared scratch surface during rapid focus/resize bursts, then lazily
        // evict it via `evict_idle_scratch` on `TIMER_CLOCK` after idle grace.
        let mut drew_any = false;

        for target in filtered {
            let target_hwnd = HWND(target.hwnd as _);
            let valid = unsafe {
                IsWindow(target_hwnd).as_bool()
                    && IsWindowVisible(target_hwnd).as_bool()
                    && !IsIconic(target_hwnd).as_bool()
            };
            let mut cloaked: u32 = 0;
            let is_cloaked = unsafe {
                DwmGetWindowAttribute(
                    target_hwnd,
                    DWMWA_CLOAKED,
                    &mut cloaked as *mut u32 as *mut _,
                    std::mem::size_of::<u32>() as u32,
                )
                .is_ok()
                    && cloaked != 0
            };
            if !valid || is_cloaked {
                self.overlays.remove(&target.hwnd);
                continue;
            }

            let dpi = target.dpi.max(48.0);
            let scale = (dpi / 96.0).max(0.5);
            let width_px = ((cfg.width as f32) * scale).round().max(1.0) as i32;
            let offset_px = ((cfg.offset as f32) * scale).round() as i32;
            let (ox, oy, phys_w, phys_h) =
                compute_border_overlay_rect(target.rect, width_px, offset_px);
            let logical_w = ((phys_w as f32) / scale).ceil().max(1.0) as i32;
            let logical_h = ((phys_h as f32) / scale).ceil().max(1.0) as i32;
            let base_radius = resolve_border_radius(&cfg.radius, target.corner_radius, win11);
            let stroke_w = cfg.width.max(1) as f32;
            let radius = if base_radius > 0.0 {
                (base_radius + stroke_w + cfg.offset as f32).max(0.0)
            } else {
                0.0
            };

            let entry = self.overlays.entry(target.hwnd).or_insert_with(|| {
                let hwnd = unsafe {
                    CreateWindowExW(
                        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                        w!("FrostBarBorder"),
                        w!(""),
                        WS_POPUP,
                        ox,
                        oy,
                        phys_w,
                        phys_h,
                        HWND::default(),
                        None,
                        self.hinstance,
                        None,
                    )
                    .unwrap_or_default()
                };
                BorderOverlay {
                    hwnd,
                    last_key: None,
                    last_pos: (ox, oy),
                }
            });

            if entry.hwnd.0.is_null() {
                continue;
            }

            let key = RenderKey {
                phys_w,
                phys_h,
                dpi_bits: dpi.to_bits(),
                is_focused: target.is_focused,
                radius_bits: radius.to_bits(),
                cfg_hash,
            };

            let need_redraw = entry.last_key != Some(key);
            if need_redraw {
                if let Some(surf) = self.scratch.as_mut() {
                    if surf.width != logical_w
                        || surf.height != logical_h
                        || (surf.dpi - dpi).abs() >= 0.01
                    {
                        let _ = surf.resize(logical_w, logical_h, dpi);
                    }
                } else {
                    self.scratch = LayeredSurface::new(ctx, logical_w, logical_h, dpi).ok();
                }

                if let Some(surf) = self.scratch.as_mut() {
                    surf.begin();
                    let stroke_w = cfg.width.max(1) as f32;
                    let draw_rect = D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: (phys_w as f32) / scale,
                        bottom: (phys_h as f32) / scale,
                    };
                    if target.is_focused {
                        let fallback = [D2D1_COLOR_F {
                            r: 0.49,
                            g: 0.81,
                            b: 1.0,
                            a: 1.0,
                        }];
                        let cols = if active_colors.is_empty() {
                            &fallback[..]
                        } else {
                            &active_colors[..]
                        };
                        surf.stroke_rounded_rect_gradient(
                            draw_rect,
                            radius,
                            cols,
                            cfg.active_angle_deg,
                            stroke_w,
                        );
                    } else {
                        surf.stroke_rounded_rect(draw_rect, radius, inactive_color, stroke_w, None);
                    }
                    let _ = surf.end_and_present(entry.hwnd, ox, oy);
                    entry.last_key = Some(key);
                    entry.last_pos = (ox, oy);
                    drew_any = true;
                }
            }

            // Keep overlay immediately above the target window (non-topmost AboveWindow).
            unsafe {
                let prev = GetWindow(target_hwnd, GW_HWNDPREV).unwrap_or_default();
                let mut flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
                let insert_after = if !IsWindowEnabled(target_hwnd).as_bool() || prev == entry.hwnd
                {
                    flags |= SWP_NOZORDER;
                    HWND::default()
                } else if prev.0.is_null()
                    || (GetWindowLongW(prev, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0) != 0
                {
                    HWND_TOP
                } else {
                    prev
                };
                if need_redraw || entry.last_pos != (ox, oy) || (flags & SWP_NOZORDER).0 == 0 {
                    let _ = SetWindowPos(entry.hwnd, insert_after, ox, oy, phys_w, phys_h, flags);
                    entry.last_pos = (ox, oy);
                }
            }
        }
        if drew_any {
            self.last_draw = Some(Instant::now());
        }
    }

    /// Drops the shared scratch surface once idle for `max_idle` so stationary windows hold
    /// zero DIB/D2D memory while rapid Alt+Tab and resize bursts reuse one allocation.
    pub fn evict_idle_scratch(&mut self, max_idle: Duration) -> bool {
        if self.scratch.is_some() && self.last_draw.is_none_or(|t| t.elapsed() >= max_idle) {
            self.scratch = None;
            self.last_draw = None;
            return true;
        }
        false
    }

    pub fn has_scratch(&self) -> bool {
        self.scratch.is_some()
    }

    pub fn invalidate_all(&mut self) {
        for ov in self.overlays.values_mut() {
            ov.last_key = None;
        }
    }

    pub fn destroy_all(&mut self) {
        self.overlays.clear();
        self.scratch = None;
        self.last_draw = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evict_idle_scratch_respects_grace_and_clears_after_idle() {
        let Ok(ctx) = D2DContext::new("Segoe UI") else {
            return;
        };
        let Ok(surf) = LayeredSurface::new(&ctx, 64, 64, 96.0) else {
            return;
        };
        let mut mgr = BorderManager::new(HINSTANCE::default());
        mgr.scratch = Some(surf);
        mgr.last_draw = Some(Instant::now());

        assert!(!mgr.evict_idle_scratch(Duration::from_secs(4)));
        assert!(mgr.has_scratch());

        mgr.last_draw = Instant::now().checked_sub(Duration::from_secs(5));
        assert!(mgr.evict_idle_scratch(Duration::from_secs(4)));
        assert!(!mgr.has_scratch());
        assert!(!mgr.evict_idle_scratch(Duration::from_secs(4)));
    }
}
