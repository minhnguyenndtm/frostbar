use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::theme;

use super::{D2DContext, FontKind, LayeredSurface, TextAlign};

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

pub struct TooltipWindow {
    hwnd: HWND,
    surface: Option<LayeredSurface>,
    last_text: String,
    visible: bool,
}

impl TooltipWindow {
    pub fn new(hinstance: HINSTANCE) -> windows::core::Result<Self> {
        unsafe {
            let cls = w!("FrostBarTooltip");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(tooltip_wnd_proc),
                hInstance: hinstance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: cls,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                cls,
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
            Ok(Self {
                hwnd,
                surface: None,
                last_text: String::new(),
                visible: false,
            })
        }
    }

    pub fn show(&mut self, ctx: &D2DContext, text: &str, screen_x: i32, screen_y: i32, dpi: f32) {
        if text.is_empty() {
            self.hide();
            return;
        }
        let max_w = 340.0f32;
        let pad_x = 8.0f32;
        let w = (ctx.measure_text(text, FontKind::Small11) + pad_x * 2.0 + 4.0)
            .clamp(36.0, max_w)
            .ceil() as i32;
        let h = 24i32;
        let safe_dpi = dpi.max(48.0);

        if self.surface.is_none() {
            self.surface = LayeredSurface::new(ctx, w, h, safe_dpi).ok();
        }
        let Some(surf) = self.surface.as_mut() else {
            return;
        };
        if surf.width != w || surf.height != h || (surf.dpi - safe_dpi).abs() >= 0.01 {
            let _ = surf.resize(w, h, safe_dpi);
        }

        if self.last_text != text || !self.visible {
            surf.begin();
            let rect = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w as f32,
                bottom: h as f32,
            };
            surf.fill_rounded_rect(rect, 6.0, theme::TOOLTIP_BG);
            surf.stroke_rounded_rect(rect, 6.0, theme::POPUP_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                text,
                D2D_RECT_F {
                    left: pad_x,
                    top: 0.0,
                    right: w as f32 - pad_x,
                    bottom: h as f32,
                },
                FontKind::Small11,
                theme::TEXT_BRIGHT,
                TextAlign::Left,
            );
            let _ = surf.end_and_present(self.hwnd, screen_x, screen_y);
            self.last_text = text.to_string();
        }

        let pw = surf.phys_width;
        let ph = surf.phys_height;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                screen_x,
                screen_y,
                pw,
                ph,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.visible = true;
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
            self.last_text.clear();
            // Release surface buffer while hidden
            self.surface = None;
        }
    }

    pub fn destroy(&mut self) {
        self.hide();
        self.surface = None;
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}
