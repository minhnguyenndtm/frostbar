//! Non-layered top-level DWM live thumbnail host (`FrostBarThumb`).
//!
//! `FrostBarPopup` uses `WS_EX_LAYERED` + `UpdateLayeredWindow`, which prevents DWM
//! from compositing `DwmRegisterThumbnail` onto the popup HWND directly. This thin
//! companion window omits `WS_EX_LAYERED` so DWM renders live previews reliably.

use windows::core::w;
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute,
    DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWMWA_TRANSITIONS_FORCEDISABLED,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_SOURCECLIENTAREAONLY, DWM_TNP_VISIBLE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IsIconic, IsWindow, IsWindowVisible,
    RegisterClassW, SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, MA_NOACTIVATE, SWP_HIDEWINDOW,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, WM_ERASEBKGND, WM_MOUSEACTIVATE,
    WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const DWMWCP_ROUNDSMALL: u32 = 3;

unsafe extern "system" fn thumb_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Computes centered `(dx, dy, dw, dh)` fitting `(src_w, src_h)` inside `(box_w, box_h)`
/// while preserving aspect ratio. Returns `None` if any dimension is `<= 0`.
pub fn fit_thumbnail_rect(
    box_w: i32,
    box_h: i32,
    src_w: i32,
    src_h: i32,
) -> Option<(i32, i32, i32, i32)> {
    if box_w <= 0 || box_h <= 0 || src_w <= 0 || src_h <= 0 {
        return None;
    }
    let scale = (box_w as f64 / src_w as f64).min(box_h as f64 / src_h as f64);
    let dw = ((src_w as f64 * scale).round() as i32).clamp(1, box_w);
    let dh = ((src_h as f64 * scale).round() as i32).clamp(1, box_h);
    let dx = (box_w - dw) / 2;
    let dy = (box_h - dh) / 2;
    Some((dx, dy, dw, dh))
}

pub struct DwmThumbnailHost {
    hwnd: HWND,
    hthumb: isize,
    current_src: Option<isize>,
    last_rect: Option<(i32, i32, i32, i32)>,
    last_opacity: u8,
}

impl DwmThumbnailHost {
    pub fn new(hinstance: HINSTANCE) -> windows::core::Result<Self> {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(thumb_wnd_proc),
            hInstance: hinstance,
            lpszClassName: w!("FrostBarThumb"),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
                w!("FrostBarThumb"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                HWND::default(),
                None,
                hinstance,
                None,
            )?;
            let disable_trans: u32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TRANSITIONS_FORCEDISABLED,
                &disable_trans as *const u32 as _,
                std::mem::size_of::<u32>() as u32,
            );
            let corner: u32 = DWMWCP_ROUNDSMALL;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                &corner as *const u32 as _,
                std::mem::size_of::<u32>() as u32,
            );
            Ok(Self {
                hwnd,
                hthumb: 0,
                current_src: None,
                last_rect: None,
                last_opacity: 255,
            })
        }
    }

    /// Shows a live DWM thumbnail of `src_hwnd` aspect-fitted inside `base_box_phys` `(x, y, w, h)`
    /// and positioned vertically at `y + dy_offset` without baking `dy_offset` into `last_rect`.
    /// Returns `true` when DWM accepted the live thumbnail; otherwise hides and returns `false`.
    pub fn sync(
        &mut self,
        src_hwnd: isize,
        base_box_phys: (i32, i32, i32, i32),
        dy_offset: i32,
        opacity: u8,
    ) -> bool {
        let (box_x, box_y, box_w, box_h) = base_box_phys;
        if self.hwnd.0.is_null() || src_hwnd == 0 || box_w < 16 || box_h < 16 {
            self.hide();
            return false;
        }
        let src = HWND(src_hwnd as _);
        let valid_src = unsafe {
            IsWindow(src).as_bool() && (IsWindowVisible(src).as_bool() || IsIconic(src).as_bool())
        };
        if !valid_src {
            self.hide();
            return false;
        }

        if self.current_src != Some(src_hwnd) || self.hthumb == 0 {
            self.unregister_only();
            match unsafe { DwmRegisterThumbnail(self.hwnd, src) } {
                Ok(h) if h != 0 => {
                    self.hthumb = h;
                    self.current_src = Some(src_hwnd);
                }
                _ => {
                    self.hide();
                    return false;
                }
            }
        }

        let Ok(sz) = (unsafe { DwmQueryThumbnailSourceSize(self.hthumb) }) else {
            self.hide();
            return false;
        };
        if sz.cx <= 0 || sz.cy <= 0 {
            self.hide();
            return false;
        }
        let Some((dx, dy, dw, dh)) = fit_thumbnail_rect(box_w, box_h, sz.cx, sz.cy) else {
            self.hide();
            return false;
        };

        let rx = box_x + dx;
        let ry = box_y + dy;
        let props = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_VISIBLE
                | DWM_TNP_RECTDESTINATION
                | DWM_TNP_OPACITY
                | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT {
                left: 0,
                top: 0,
                right: dw,
                bottom: dh,
            },
            opacity,
            fVisible: BOOL(1),
            fSourceClientAreaOnly: BOOL(0),
            ..Default::default()
        };
        if unsafe { DwmUpdateThumbnailProperties(self.hthumb, &props) }.is_err() {
            self.hide();
            return false;
        }

        let rect = (rx, ry, dw, dh);
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                rx,
                ry + dy_offset,
                dw,
                dh,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        };
        self.last_rect = Some(rect);
        self.last_opacity = opacity;
        true
    }

    /// Raises the visible thumbnail host window back above a freshly shown preview card.
    pub fn raise_topmost(&self) {
        if self.hwnd.0.is_null() || self.hthumb == 0 {
            return;
        }
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    /// Shifts the visible thumbnail vertically by `dy` and updates opacity during `flow_anim`.
    pub fn reposition_offset(&mut self, dy: i32, opacity: u8) {
        if self.hwnd.0.is_null() || self.hthumb == 0 {
            return;
        }
        let Some((rx, ry, dw, dh)) = self.last_rect else {
            return;
        };
        let _ = unsafe {
            SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                rx,
                ry + dy,
                dw,
                dh,
                SWP_NOACTIVATE | SWP_NOSIZE,
            )
        };
        if opacity != self.last_opacity {
            let props = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_OPACITY,
                opacity,
                ..Default::default()
            };
            let _ = unsafe { DwmUpdateThumbnailProperties(self.hthumb, &props) };
            self.last_opacity = opacity;
        }
    }

    fn unregister_only(&mut self) {
        if self.hthumb != 0 {
            let _ = unsafe { DwmUnregisterThumbnail(self.hthumb) };
            self.hthumb = 0;
        }
        self.current_src = None;
    }

    pub fn hide(&mut self) {
        self.unregister_only();
        self.last_rect = None;
        self.last_opacity = 255;
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
                );
            }
        }
    }

    pub fn destroy(&mut self) {
        self.hide();
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

impl Drop for DwmThumbnailHost {
    fn drop(&mut self) {
        self.destroy();
    }
}

#[cfg(test)]
mod tests {
    use super::fit_thumbnail_rect;

    #[test]
    fn fit_thumbnail_rect_preserves_aspect_and_centers() {
        // Landscape source into wider box -> fit height, center horizontally.
        assert_eq!(
            fit_thumbnail_rect(400, 200, 1600, 1000),
            Some((40, 0, 320, 200))
        );
        // Portrait source into landscape box -> fit height, center horizontally.
        assert_eq!(
            fit_thumbnail_rect(400, 200, 500, 1000),
            Some((150, 0, 100, 200))
        );
        // Wide source into tall box -> fit width, center vertically.
        assert_eq!(
            fit_thumbnail_rect(200, 200, 1000, 500),
            Some((0, 50, 200, 100))
        );
        // Square exact match.
        assert_eq!(
            fit_thumbnail_rect(300, 300, 600, 600),
            Some((0, 0, 300, 300))
        );
        // Invalid dimensions return None.
        assert_eq!(fit_thumbnail_rect(0, 200, 100, 100), None);
        assert_eq!(fit_thumbnail_rect(200, -5, 100, 100), None);
        assert_eq!(fit_thumbnail_rect(200, 200, 0, 100), None);
        assert_eq!(fit_thumbnail_rect(200, 200, 100, -1), None);
    }
}
