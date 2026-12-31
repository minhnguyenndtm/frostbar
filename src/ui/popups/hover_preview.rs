//! Lightweight hover preview card (`FrostBarHoverPreview`) paired with `DwmThumbnailHost`.
//!
//! Hovering an active app icon on the left bar island displays a non-activating,
//! click-through preview card anchored cleanly below a top bar or above a bottom bar,
//! reusing the shared non-layered `FrostBarThumb` for live DWM window thumbnails.

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow,
    HWND_TOPMOST, MA_NOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
    WM_MOUSEACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::i18n::{strings, Lang};
use crate::core::theme::{self, icons};
use crate::surface::{
    clamp_tooltip_pos, scale_px, D2DContext, FontKind, GlassKind, LayeredSurface, ScreenRegion,
    TextAlign,
};

use super::thumb::DwmThumbnailHost;

pub const HOVER_PREVIEW_W: i32 = 248;
pub const HOVER_PREVIEW_H: i32 = 176;
const HEADER_H: f32 = 30.0;
const WELL_PAD_X: f32 = 8.0;
const WELL_PAD_BOTTOM: f32 = 8.0;

unsafe extern "system" fn hover_preview_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Computes clamped physical `(x, y)` for the hover preview card centered horizontally on
/// `icon_center_x`, placed below (`anchor_above == false`) or above (`anchor_above == true`)
/// `anchor_y` within `mon_bounds`.
pub fn hover_preview_pos(
    icon_center_x: i32,
    anchor_y: i32,
    pw: i32,
    ph: i32,
    mon_bounds: (i32, i32, i32, i32),
    anchor_above: bool,
    dpi: f32,
) -> (i32, i32) {
    let raw_x = icon_center_x - pw / 2;
    let raw_y = if anchor_above {
        anchor_y.saturating_sub(ph)
    } else {
        anchor_y
    };
    let pad = scale_px(6, dpi.max(48.0));
    clamp_tooltip_pos(
        raw_x,
        raw_y,
        pw,
        ph,
        mon_bounds.0,
        mon_bounds.1,
        mon_bounds.2,
        mon_bounds.3,
        pad,
    )
}

/// Computes the physical `(x, y, w, h)` screen rect of the inner DWM thumbnail well.
pub fn hover_preview_box_phys(card_x: i32, card_y: i32, dpi: f32) -> (i32, i32, i32, i32) {
    let scale = dpi.max(48.0) / 96.0;
    let pad_x = (WELL_PAD_X * scale).round() as i32;
    let top = (HEADER_H * scale).round() as i32;
    let well_w = (((HOVER_PREVIEW_W as f32) - WELL_PAD_X * 2.0) * scale).round() as i32;
    let well_h = (((HOVER_PREVIEW_H as f32) - HEADER_H - WELL_PAD_BOTTOM) * scale).round() as i32;
    (card_x + pad_x, card_y + top, well_w.max(16), well_h.max(16))
}

pub struct HoverPreviewParams<'a> {
    pub hwnd: isize,
    pub title: &'a str,
    pub process_name: &'a str,
    pub is_minimized: bool,
    pub lang: Lang,
    pub icon_center_x: i32,
    pub anchor_y: i32,
    pub dpi: f32,
    pub mon_bounds: (i32, i32, i32, i32),
    pub anchor_above: bool,
}

#[derive(Clone, Debug, PartialEq)]
struct HoverCacheKey {
    hwnd: isize,
    title: String,
    is_minimized: bool,
    card_pos: (i32, i32),
    dpi_tenths: i32,
    lang: Lang,
    bg_bits: (u32, u32, u32),
    glass: (u8, u8, u8, u64),
}

pub struct HoverPreviewWindow {
    hwnd: HWND,
    surface: Option<LayeredSurface>,
    last_key: Option<HoverCacheKey>,
    visible: bool,
}

impl HoverPreviewWindow {
    pub fn new(hinstance: HINSTANCE) -> windows::core::Result<Self> {
        let wc = WNDCLASSW {
            lpfnWndProc: Some(hover_preview_wnd_proc),
            hInstance: hinstance,
            lpszClassName: w!("FrostBarHoverPreview"),
            ..Default::default()
        };
        unsafe {
            let _ = RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST,
                w!("FrostBarHoverPreview"),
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
                last_key: None,
                visible: false,
            })
        }
    }

    pub fn show(
        &mut self,
        ctx: &D2DContext,
        thumb: &mut DwmThumbnailHost,
        p: HoverPreviewParams<'_>,
    ) {
        if self.hwnd.0.is_null() || p.hwnd == 0 {
            self.hide(thumb);
            return;
        }
        let th = theme::active();
        let safe_dpi = p.dpi.max(48.0);
        let pw = scale_px(HOVER_PREVIEW_W, safe_dpi);
        let ph = scale_px(HOVER_PREVIEW_H, safe_dpi);
        let (card_x, card_y) = hover_preview_pos(
            p.icon_center_x,
            p.anchor_y,
            pw,
            ph,
            p.mon_bounds,
            p.anchor_above,
            safe_dpi,
        );
        let glass_key = (
            u8::from(th.liquid_glass),
            theme::glass_variant().as_u8(),
            theme::glass_appearance().as_u8(),
            theme::glass_backdrop_rev(),
        );
        let key = HoverCacheKey {
            hwnd: p.hwnd,
            title: p.title.to_string(),
            is_minimized: p.is_minimized,
            card_pos: (card_x, card_y),
            dpi_tenths: (safe_dpi * 10.0).round() as i32,
            lang: p.lang,
            bg_bits: (
                th.popup_bg.r.to_bits(),
                th.popup_bg.g.to_bits(),
                th.popup_bg.b.to_bits(),
            ),
            glass: glass_key,
        };
        if self.visible && self.last_key.as_ref() == Some(&key) {
            return;
        }

        if self.surface.is_none() {
            self.surface =
                LayeredSurface::new(ctx, HOVER_PREVIEW_W, HOVER_PREVIEW_H, safe_dpi).ok();
        }
        let Some(surf) = self.surface.as_mut() else {
            thumb.hide();
            return;
        };
        if surf.width != HOVER_PREVIEW_W
            || surf.height != HOVER_PREVIEW_H
            || (surf.dpi - safe_dpi).abs() >= 0.01
        {
            let _ = surf.resize(HOVER_PREVIEW_W, HOVER_PREVIEW_H, safe_dpi);
        }

        let box_phys = hover_preview_box_phys(card_x, card_y, safe_dpi);
        let live_ok = if p.is_minimized {
            thumb.hide();
            false
        } else {
            thumb.sync(p.hwnd, box_phys, 0, 255)
        };

        let region = if th.liquid_glass {
            ScreenRegion::from_phys_rect(
                card_x,
                card_y,
                card_x + surf.phys_width,
                card_y + surf.phys_height,
                p.mon_bounds.0,
                p.mon_bounds.1,
                p.mon_bounds.2,
                p.mon_bounds.3,
            )
        } else {
            None
        };
        let avg_luma = theme::glass_backdrop().map_or(0.25, |b| b.avg_luma);
        let is_light = theme::resolve_surface_is_light(avg_luma, None);
        let w = HOVER_PREVIEW_W as f32;
        let h = HOVER_PREVIEW_H as f32;
        let proc_stem = crate::core::config::normalize_process_stem(p.process_name);
        let title_text = if p.title.trim().is_empty() {
            if proc_stem.is_empty() {
                strings(p.lang).app_fallback
            } else {
                proc_stem.as_str()
            }
        } else {
            p.title.trim()
        };
        let well_r = D2D_RECT_F {
            left: WELL_PAD_X,
            top: HEADER_H,
            right: w - WELL_PAD_X,
            bottom: h - WELL_PAD_BOTTOM,
        };

        theme::with_surface_tone(is_light, || {
            let toned = theme::active();
            surf.set_backdrop_region(region);
            surf.begin();
            let panel_r = D2D_RECT_F {
                left: 0.0,
                top: 0.0,
                right: w,
                bottom: h,
            };
            surf.draw_themed_panel(
                panel_r,
                if toned.liquid_glass { 12.0 } else { 8.0 },
                toned.popup_bg,
                toned.popup_border,
                GlassKind::PopupText,
                None,
            );

            // Header: app icon glyph + title + optional MIN badge
            let icon_r = D2D_RECT_F {
                left: 8.0,
                top: 4.0,
                right: 26.0,
                bottom: HEADER_H - 2.0,
            };
            surf.draw_text(
                ctx,
                theme::process_app_icon(p.process_name),
                icon_r,
                FontKind::Icon13,
                toned.accent_sky,
                TextAlign::Center,
            );
            let mut title_right = w - 10.0;
            if p.is_minimized {
                let min_r = D2D_RECT_F {
                    left: w - 38.0,
                    top: 7.0,
                    right: w - 8.0,
                    bottom: 23.0,
                };
                surf.fill_rounded_rect(min_r, 4.0, toned.pill_bg);
                surf.draw_text(
                    ctx,
                    "MIN",
                    min_r,
                    FontKind::Small10Semi,
                    toned.accent_warn,
                    TextAlign::Center,
                );
                title_right = min_r.left - 6.0;
            }
            surf.draw_text(
                ctx,
                title_text,
                D2D_RECT_F {
                    left: 28.0,
                    top: 3.0,
                    right: title_right,
                    bottom: HEADER_H - 2.0,
                },
                FontKind::Small11,
                toned.text_bright,
                TextAlign::Left,
            );

            // Preview well background + fallback info (only when live DWM thumbnail is unavailable)
            surf.fill_rounded_rect(well_r, 7.0, toned.card_bg);
            surf.stroke_rounded_rect(well_r, 7.0, toned.border_subtle, 1.0, None);
            if !live_ok {
                let sub_lbl = if p.is_minimized {
                    strings(p.lang).minimized_tag
                } else if !proc_stem.is_empty() {
                    proc_stem.as_str()
                } else {
                    strings(p.lang).app_fallback
                };
                surf.draw_text(
                    ctx,
                    if p.is_minimized {
                        icons::WIN
                    } else {
                        theme::process_app_icon(p.process_name)
                    },
                    D2D_RECT_F {
                        left: well_r.left,
                        top: well_r.top + 38.0,
                        right: well_r.right,
                        bottom: well_r.top + 66.0,
                    },
                    FontKind::Icon15,
                    toned.text_muted,
                    TextAlign::Center,
                );
                surf.draw_text(
                    ctx,
                    sub_lbl,
                    D2D_RECT_F {
                        left: well_r.left + 8.0,
                        top: well_r.top + 70.0,
                        right: well_r.right - 8.0,
                        bottom: well_r.top + 92.0,
                    },
                    FontKind::Small11,
                    toned.text_muted,
                    TextAlign::Center,
                );
            }
            let _ = surf.end_and_present(self.hwnd, card_x, card_y);
        });

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }

        // Keep live DWM thumbnail strictly above the card when available.
        if live_ok {
            thumb.raise_topmost();
        }

        self.last_key = Some(key);
        self.visible = true;
    }

    pub fn hide(&mut self, thumb: &mut DwmThumbnailHost) {
        if !self.visible {
            return;
        }
        thumb.hide();
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
        self.surface = None;
        self.last_key = None;
        self.visible = false;
    }

    pub fn destroy(&mut self, thumb: &mut DwmThumbnailHost) {
        self.hide(thumb);
        if !self.hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.hwnd);
            }
            self.hwnd = HWND::default();
        }
    }
}

impl Drop for HoverPreviewWindow {
    fn drop(&mut self) {
        self.surface = None;
        self.visible = false;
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
    use super::*;

    #[test]
    fn hover_preview_pos_anchors_top_bottom_and_clamps_negative_monitor() {
        // Primary monitor 1920x1080, top bar
        let (x, y) = hover_preview_pos(500, 44, 248, 176, (0, 0, 1920, 1080), false, 96.0);
        assert_eq!(x, 500 - 124);
        assert_eq!(y, 44);

        // Left edge clamp on negative-coord secondary monitor (-1920..0, -1080..0)
        let (nx, ny) = hover_preview_pos(-1910, -44, 248, 176, (-1920, -1080, 0, 0), true, 96.0);
        assert_eq!(nx, -1914); // -1920 + 6 pad
        assert_eq!(ny, -44 - 176); // flipped upward above bottom bar

        // Right edge clamp
        let (rx, _) = hover_preview_pos(1915, 44, 248, 176, (0, 0, 1920, 1080), false, 96.0);
        assert_eq!(rx, 1920 - 248 - 6);
    }

    #[test]
    fn hover_preview_box_phys_scales_with_dpi() {
        let (x96, y96, w96, h96) = hover_preview_box_phys(100, 50, 96.0);
        assert_eq!((x96, y96, w96, h96), (108, 80, 232, 138));

        let (x120, y120, w120, h120) = hover_preview_box_phys(100, 50, 120.0);
        assert_eq!((x120, y120, w120, h120), (110, 88, 290, 173));
    }
}
