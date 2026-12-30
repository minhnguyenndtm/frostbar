use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, HWND_TOPMOST, IDC_ARROW, MA_NOACTIVATE, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE,
    WM_MOUSEACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::theme;

use super::{scale_px, D2DContext, FontKind, GlassKind, LayeredSurface, ScreenRegion, TextAlign};

unsafe extern "system" fn tooltip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: windows::Win32::Foundation::WPARAM,
    lp: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    match msg {
        WM_MOUSEACTIVATE => windows::Win32::Foundation::LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn clamp_tooltip_pos(
    screen_x: i32,
    screen_y: i32,
    pw: i32,
    ph: i32,
    mon_left: i32,
    mon_top: i32,
    mon_right: i32,
    mon_bottom: i32,
    pad: i32,
) -> (i32, i32) {
    (
        screen_x.clamp(mon_left + pad, (mon_right - pw - pad).max(mon_left + pad)),
        screen_y.clamp(mon_top + pad, (mon_bottom - ph - pad).max(mon_top + pad)),
    )
}

pub struct TooltipWindow {
    hwnd: HWND,
    surface: Option<LayeredSurface>,
    last_text: String,
    last_dpi: f32,
    last_glass: (u8, u8, u8, u64),
    last_pos: (i32, i32),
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
                last_dpi: 0.0,
                last_glass: (0, 0, 0, 0),
                last_pos: (0, 0),
                visible: false,
            })
        }
    }

    pub fn show(&mut self, ctx: &D2DContext, text: &str, screen_x: i32, screen_y: i32, dpi: f32) {
        self.show_in_bounds(ctx, text, screen_x, screen_y, dpi, None);
    }

    pub fn show_in_bounds(
        &mut self,
        ctx: &D2DContext,
        text: &str,
        screen_x: i32,
        screen_y: i32,
        dpi: f32,
        mon_bounds: Option<(i32, i32, i32, i32)>,
    ) {
        self.show_in_bounds_anchored(ctx, text, screen_x, screen_y, dpi, mon_bounds, false);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_in_bounds_anchored(
        &mut self,
        ctx: &D2DContext,
        text: &str,
        screen_x: i32,
        screen_y: i32,
        dpi: f32,
        mon_bounds: Option<(i32, i32, i32, i32)>,
        anchor_above: bool,
    ) {
        let th = theme::active();
        if text.is_empty() {
            self.hide();
            return;
        }
        let max_w = 460.0f32;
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

        let pw = surf.phys_width;
        let ph = surf.phys_height;
        let raw_y = if anchor_above {
            screen_y.saturating_sub(ph)
        } else {
            screen_y
        };
        let (screen_x, screen_y) = match mon_bounds {
            Some((left, top, right, bottom)) => {
                let pad = scale_px(4, safe_dpi);
                clamp_tooltip_pos(screen_x, raw_y, pw, ph, left, top, right, bottom, pad)
            }
            None => (screen_x, raw_y),
        };

        let glass_key = (
            u8::from(th.liquid_glass),
            theme::glass_variant().as_u8(),
            theme::glass_appearance().as_u8(),
            theme::glass_backdrop_rev(),
        );
        let pos_changed = th.liquid_glass && self.last_pos != (screen_x, screen_y);
        if self.last_text != text
            || !self.visible
            || (self.last_dpi - safe_dpi).abs() >= 0.01
            || self.last_glass != glass_key
            || pos_changed
        {
            let region = if th.liquid_glass {
                mon_bounds.and_then(|(ml, mt, mr, mb)| {
                    ScreenRegion::from_phys_rect(
                        screen_x,
                        screen_y,
                        screen_x + pw,
                        screen_y + ph,
                        ml,
                        mt,
                        mr,
                        mb,
                    )
                })
            } else {
                None
            };
            let avg_luma = theme::glass_backdrop().map_or(0.25, |b| b.avg_luma);
            let is_light = theme::resolve_surface_is_light(avg_luma, None);
            theme::with_surface_tone(is_light, || {
                let toned = theme::active();
                surf.set_backdrop_region(region);
                surf.begin();
                let rect = D2D_RECT_F {
                    left: 0.0,
                    top: 0.0,
                    right: w as f32,
                    bottom: h as f32,
                };
                surf.draw_themed_panel(
                    rect,
                    if toned.liquid_glass { 10.0 } else { 6.0 },
                    toned.tooltip_bg,
                    toned.popup_border,
                    GlassKind::Tooltip,
                    None,
                );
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
                    toned.text_bright,
                    TextAlign::Left,
                );
                let _ = surf.end_and_present(self.hwnd, screen_x, screen_y);
            });
            self.last_text = text.to_string();
            self.last_dpi = safe_dpi;
            self.last_glass = glass_key;
            self.last_pos = (screen_x, screen_y);
        }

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
        self.last_pos = (screen_x, screen_y);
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

#[cfg(test)]
mod tests {
    use super::{clamp_tooltip_pos, scale_px};

    #[test]
    fn clamp_in_bounds_keeps_position() {
        assert_eq!(
            clamp_tooltip_pos(200, 150, 90, 36, 0, 0, 1920, 1080, 5),
            (200, 150)
        );
    }

    #[test]
    fn clamp_dpi_125_percent_right_and_bottom() {
        // 125% DPI: 36x24 logical pill -> 45x30 physical, pad = scale_px(4, 120) = 5
        let pw = scale_px(36, 120.0);
        let ph = scale_px(24, 120.0);
        let pad = scale_px(4, 120.0);
        assert_eq!(
            clamp_tooltip_pos(1900, 1060, pw, ph, 0, 0, 1920, 1080, pad),
            (1920 - pw - pad, 1080 - ph - pad)
        );
    }

    #[test]
    fn clamp_dpi_150_percent_left_and_top() {
        // 150% DPI: 36x24 logical pill -> 54x36 physical, pad = scale_px(4, 144) = 6
        let pw = scale_px(36, 144.0);
        let ph = scale_px(24, 144.0);
        let pad = scale_px(4, 144.0);
        assert_eq!(
            clamp_tooltip_pos(-20, -10, pw, ph, 0, 0, 2560, 1440, pad),
            (pad, pad)
        );
    }

    #[test]
    fn clamp_negative_monitor_coordinates() {
        // Secondary monitor left of primary: (-1920, 0) .. (0, 1080)
        let pw = scale_px(36, 144.0);
        let ph = scale_px(24, 144.0);
        let pad = scale_px(4, 144.0);
        assert_eq!(
            clamp_tooltip_pos(-1930, 1070, pw, ph, -1920, 0, 0, 1080, pad),
            (-1920 + pad, 1080 - ph - pad)
        );
        assert_eq!(
            clamp_tooltip_pos(-1900, 10, pw, ph, -1920, 0, 0, 1080, pad),
            (-1900, 10)
        );
    }

    #[test]
    fn clamp_oversized_tooltip_falls_back_to_monitor_origin() {
        assert_eq!(
            clamp_tooltip_pos(100, 100, 3000, 3000, 0, 0, 1920, 1080, 5),
            (5, 5)
        );
    }
}
