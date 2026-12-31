//! Non-activating, click-through Direct2D OSD pill (`FrostBarOsd`) for Volume, Brightness & Media.

use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, LoadCursorW, RegisterClassW, SetWindowPos,
    ShowWindow, HWND_TOPMOST, IDC_ARROW, SWP_NOACTIVATE, SW_HIDE, SW_SHOWNOACTIVATE, WNDCLASSW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::core::config::OsdConfig;
use crate::core::i18n::{strings, Lang};
use crate::core::theme::{self, icons};
use crate::surface::{
    scale_px, D2DContext, FlowEntrance, FontKind, GlassKind, LayeredSurface, ScreenRegion,
    TextAlign,
};
use crate::ui::MonitorInfo;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OsdPayload {
    Volume {
        pct: u8,
        muted: bool,
    },
    Brightness {
        pct: u8,
    },
    MicMute {
        muted: bool,
    },
    Media {
        title: String,
        artist: String,
        is_playing: bool,
    },
    Toast {
        text: String,
        is_error: bool,
    },
}

unsafe extern "system" fn osd_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    DefWindowProcW(hwnd, msg, wp, lp)
}

/// Computes `(screen_x, screen_y, logical_w, logical_h)` clamped to signed monitor bounds.
pub fn compute_osd_rect(
    mon: &MonitorInfo,
    position: &str,
    bar_offset_y: i32,
    bar_height: i32,
    is_media: bool,
) -> (i32, i32, i32, i32) {
    compute_osd_rect_for_edge(mon, position, bar_offset_y, bar_height, false, is_media)
}

/// Computes `(screen_x, screen_y, logical_w, logical_h)` accounting for top vs bottom bar.
pub fn compute_osd_rect_for_edge(
    mon: &MonitorInfo,
    position: &str,
    bar_offset_y: i32,
    bar_height: i32,
    bar_bottom: bool,
    is_media: bool,
) -> (i32, i32, i32, i32) {
    let (lw, lh) = if is_media { (288, 52) } else { (228, 46) };
    compute_osd_rect_for_size(mon, position, bar_offset_y, bar_height, bar_bottom, lw, lh)
}

fn compute_osd_rect_for_size(
    mon: &MonitorInfo,
    position: &str,
    bar_offset_y: i32,
    bar_height: i32,
    bar_bottom: bool,
    lw: i32,
    lh: i32,
) -> (i32, i32, i32, i32) {
    let pw = scale_px(lw, mon.dpi);
    let ph = scale_px(lh, mon.dpi);
    let pad = scale_px(8, mon.dpi);
    let raw_x = mon.left + (mon.width() - pw) / 2;
    let raw_y = if position.eq_ignore_ascii_case("top_center") {
        if bar_bottom {
            mon.top + scale_px(16, mon.dpi)
        } else {
            mon.top + scale_px(bar_offset_y + bar_height + 12, mon.dpi)
        }
    } else if bar_bottom {
        mon.bottom - ph - scale_px((bar_offset_y + bar_height + 16).max(72), mon.dpi)
    } else {
        mon.bottom - ph - scale_px(72, mon.dpi)
    };
    let x = raw_x.clamp(mon.left + pad, (mon.right - pw - pad).max(mon.left + pad));
    let y = raw_y.clamp(mon.top + pad, (mon.bottom - ph - pad).max(mon.top + pad));
    (x, y, lw, lh)
}

/// Pure Direct2D drawing routine for `OsdWindow` (separated for offscreen tests).
pub fn draw_osd(ctx: &D2DContext, surf: &LayeredSurface, payload: &OsdPayload, lang: Lang) {
    let th = theme::active();
    let s = strings(lang);
    let w = surf.width as f32;
    let h = surf.height as f32;
    let radius = if th.liquid_glass {
        (h * 0.5).min(20.0)
    } else {
        (h * 0.45).min(18.0)
    };
    let pill = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.draw_themed_panel(
        pill,
        radius,
        th.popup_bg,
        th.popup_border,
        GlassKind::Osd,
        None,
    );

    match payload {
        OsdPayload::Volume { pct, muted } => {
            let pct = (*pct).min(100);
            let icon = if *muted || pct == 0 {
                icons::VOL_OFF
            } else if pct < 34 {
                icons::VOL_LOW
            } else if pct < 67 {
                icons::VOL_MED
            } else {
                icons::VOL_HIGH
            };
            let accent = if *muted {
                th.accent_danger
            } else {
                th.accent_cyan
            };
            let label = if *muted {
                s.osd_muted.to_string()
            } else {
                format!("{pct}%")
            };
            draw_meter_osd(
                ctx,
                surf,
                icon,
                &label,
                if *muted { 0 } else { pct },
                accent,
            );
        }
        OsdPayload::Brightness { pct } => {
            let pct = (*pct).min(100);
            let label = format!("{pct}%");
            draw_meter_osd(ctx, surf, icons::BRIGHT, &label, pct, th.accent_warn);
        }
        OsdPayload::MicMute { muted } => {
            let (icon, accent, label) = if *muted {
                (icons::MIC_OFF, th.accent_danger, s.osd_mic_muted)
            } else {
                (icons::MIC, th.accent_cyan, s.osd_mic_live)
            };
            surf.draw_text(
                ctx,
                icon,
                D2D_RECT_F {
                    left: 12.0,
                    top: 0.0,
                    right: 38.0,
                    bottom: h,
                },
                FontKind::Icon15,
                accent,
                TextAlign::Center,
            );
            surf.draw_text(
                ctx,
                label,
                D2D_RECT_F {
                    left: 44.0,
                    top: 0.0,
                    right: (w - 12.0).max(44.0),
                    bottom: h,
                },
                FontKind::Regular12,
                th.text_bright,
                TextAlign::Left,
            );
        }
        OsdPayload::Media {
            title,
            artist,
            is_playing,
        } => {
            let icon = if *is_playing {
                icons::PLAY
            } else {
                icons::PAUSE
            };
            let icon_r = D2D_RECT_F {
                left: 12.0,
                top: 0.0,
                right: 38.0,
                bottom: h,
            };
            surf.draw_text(
                ctx,
                icon,
                icon_r,
                FontKind::Icon15,
                th.accent_cyan,
                TextAlign::Center,
            );
            let t_left = 42.0;
            let t_right = (w - 14.0).max(t_left);
            if artist.is_empty() {
                surf.draw_text(
                    ctx,
                    title,
                    D2D_RECT_F {
                        left: t_left,
                        top: 0.0,
                        right: t_right,
                        bottom: h,
                    },
                    FontKind::Regular12,
                    th.text_bright,
                    TextAlign::Left,
                );
            } else {
                surf.draw_text(
                    ctx,
                    title,
                    D2D_RECT_F {
                        left: t_left,
                        top: 6.0,
                        right: t_right,
                        bottom: 26.0,
                    },
                    FontKind::Regular12,
                    th.text_bright,
                    TextAlign::Left,
                );
                surf.draw_text(
                    ctx,
                    artist,
                    D2D_RECT_F {
                        left: t_left,
                        top: 26.0,
                        right: t_right,
                        bottom: h - 6.0,
                    },
                    FontKind::Small10,
                    th.text_muted,
                    TextAlign::Left,
                );
            }
        }
        OsdPayload::Toast { text, is_error } => {
            let (icon, accent) = if *is_error {
                (icons::CLOSE, th.accent_danger)
            } else {
                (icons::CHECK_CIRCLE, th.accent_teal)
            };
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: 6.0,
                    top: 10.0,
                    right: 9.0,
                    bottom: h - 10.0,
                },
                1.5,
                accent,
            );
            surf.draw_text(
                ctx,
                icon,
                D2D_RECT_F {
                    left: 14.0,
                    top: 0.0,
                    right: 36.0,
                    bottom: h,
                },
                FontKind::Icon13,
                accent,
                TextAlign::Center,
            );
            surf.draw_text(
                ctx,
                text,
                D2D_RECT_F {
                    left: 40.0,
                    top: 0.0,
                    right: (w - 14.0).max(40.0),
                    bottom: h,
                },
                FontKind::Small11,
                th.text_bright,
                TextAlign::Left,
            );
        }
    }
}

fn draw_meter_osd(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    icon: &str,
    label: &str,
    pct: u8,
    accent: windows::Win32::Graphics::Direct2D::Common::D2D1_COLOR_F,
) {
    let th = theme::active();
    let w = surf.width as f32;
    let h = surf.height as f32;
    surf.draw_text(
        ctx,
        icon,
        D2D_RECT_F {
            left: 10.0,
            top: 0.0,
            right: 36.0,
            bottom: h,
        },
        FontKind::Icon15,
        accent,
        TextAlign::Center,
    );
    let val_w = (ctx.measure_text(label, FontKind::Small11) + 6.0).clamp(44.0, 96.0);
    let val_r = D2D_RECT_F {
        left: w - val_w - 10.0,
        top: 0.0,
        right: w - 10.0,
        bottom: h,
    };
    surf.draw_text(
        ctx,
        label,
        val_r,
        FontKind::Small11,
        th.text_bright,
        TextAlign::Right,
    );

    let bar_left = 40.0;
    let bar_right = (val_r.left - 8.0).max(bar_left + 16.0);
    let bar_h = if th.liquid_glass { 8.0 } else { 6.0 };
    let bar_r = bar_h * 0.5;
    let bar_top = (h - bar_h) * 0.5;
    let track = D2D_RECT_F {
        left: bar_left,
        top: bar_top,
        right: bar_right,
        bottom: bar_top + bar_h,
    };
    surf.fill_rounded_rect(track, bar_r, th.slider_track);
    if th.liquid_glass {
        surf.stroke_rounded_rect(
            track,
            bar_r,
            if th.is_light {
                theme::rgba(15, 20, 28, 0.34)
            } else {
                theme::rgba(255, 255, 255, 0.36)
            },
            0.75,
            None,
        );
    }
    let fill_w = (bar_right - bar_left) * (pct.min(100) as f32 / 100.0);
    if fill_w > 1.0 {
        let fill_r = D2D_RECT_F {
            left: bar_left,
            top: bar_top,
            right: bar_left + fill_w,
            bottom: bar_top + bar_h,
        };
        if th.liquid_glass {
            surf.fill_gradient_rounded_rect(fill_r, bar_r, accent, th.accent_sky, false);
        } else {
            surf.fill_rounded_rect(fill_r, bar_r, accent);
        }
    }
}

pub struct OsdWindow {
    hwnd: HWND,
    surface: Option<LayeredSurface>,
    visible: bool,
    expires_at: Instant,
    flow_anim: FlowEntrance,
    last_pos: (i32, i32),
    last_glass_light: Option<bool>,
}

impl OsdWindow {
    pub fn new(hinstance: HINSTANCE) -> windows::core::Result<Self> {
        unsafe {
            let cls = w!("FrostBarOsd");
            let wc = WNDCLASSW {
                lpfnWndProc: Some(osd_wnd_proc),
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
                visible: false,
                expires_at: Instant::now(),
                flow_anim: FlowEntrance::default(),
                last_pos: (0, 0),
                last_glass_light: None,
            })
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &D2DContext,
        payload: &OsdPayload,
        mon: &MonitorInfo,
        cfg: &OsdConfig,
        bar_offset_y: i32,
        bar_height: i32,
        lang: Lang,
    ) {
        self.show_for_edge(
            ctx,
            payload,
            mon,
            cfg,
            bar_offset_y,
            bar_height,
            false,
            lang,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn show_for_edge(
        &mut self,
        ctx: &D2DContext,
        payload: &OsdPayload,
        mon: &MonitorInfo,
        cfg: &OsdConfig,
        bar_offset_y: i32,
        bar_height: i32,
        bar_bottom: bool,
        lang: Lang,
    ) {
        if !cfg.enabled {
            self.hide();
            return;
        }
        let (lw, lh) = match payload {
            OsdPayload::Media { .. } => (288, 52),
            OsdPayload::Toast { .. } => (340, 44),
            _ => (228, 46),
        };
        let (x, y, lw, lh) = compute_osd_rect_for_size(
            mon,
            &cfg.position,
            bar_offset_y,
            bar_height,
            bar_bottom,
            lw,
            lh,
        );
        let safe_dpi = mon.dpi.max(48.0);
        if self.surface.is_none() {
            self.surface = LayeredSurface::new(ctx, lw, lh, safe_dpi).ok();
        }
        let Some(surf) = self.surface.as_mut() else {
            return;
        };
        let resized = surf.width != lw || surf.height != lh || (surf.dpi - safe_dpi).abs() >= 0.01;
        let moved = self.last_pos != (x, y);
        if resized {
            let _ = surf.resize(lw, lh, safe_dpi);
        }
        let pw = surf.phys_width;
        let ph = surf.phys_height;
        let is_glass = theme::active().liquid_glass;
        if is_glass && (!self.visible || resized || moved) {
            if self.visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, windows::Win32::UI::WindowsAndMessaging::SW_HIDE);
                    let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                }
            }
            if let Some(cap) = crate::surface::capture_screen_rect(x, y, pw, ph) {
                if !cap.suspected_drm_black {
                    surf.set_captured_backdrop(Some(std::sync::Arc::new(cap)));
                } else {
                    surf.invalidate_captured_backdrop();
                }
            }
        }
        let osd_is_light = if is_glass {
            let live_luma = surf
                .captured_backdrop()
                .filter(|c| !c.suspected_drm_black)
                .map(|c| c.luma);
            let luma =
                live_luma.unwrap_or_else(|| theme::glass_backdrop().map_or(0.25, |b| b.avg_luma));
            let next = theme::resolve_surface_is_light(luma, self.last_glass_light);
            self.last_glass_light = Some(next);
            next
        } else {
            self.last_glass_light = None;
            false
        };
        let region = if is_glass {
            ScreenRegion::from_phys_rect(
                x,
                y,
                x + pw,
                y + ph,
                mon.left,
                mon.top,
                mon.right,
                mon.bottom,
            )
        } else {
            None
        };
        surf.set_backdrop_region(region);
        self.last_pos = (x, y);
        let reduce_motion = crate::surface::system_reduce_motion();
        let init_dy = if is_glass && !reduce_motion {
            if !self.visible {
                let start_off = if cfg.position.eq_ignore_ascii_case("top_center") {
                    -10.0
                } else {
                    10.0
                } * mon.scale();
                self.flow_anim.start(start_off, 260);
                let (dy, alpha, _) = self.flow_anim.sample(Instant::now());
                surf.set_present_transform(dy, alpha);
                dy
            } else if self.flow_anim.is_active() {
                let (dy, alpha, _) = self.flow_anim.sample(Instant::now());
                surf.set_present_transform(dy, alpha);
                dy
            } else {
                surf.set_present_transform(0, 255);
                0
            }
        } else {
            self.flow_anim.clear();
            surf.set_present_transform(0, 255);
            0
        };

        theme::with_surface_tone(osd_is_light, || {
            surf.begin();
            draw_osd(ctx, surf, payload, lang);
            let _ = surf.end_and_present(self.hwnd, x, y);
        });

        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOPMOST,
                x,
                y + init_dy,
                pw,
                ph,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
        self.visible = true;
        self.expires_at = Instant::now() + Duration::from_millis(cfg.duration_ms.clamp(500, 5000));
    }

    pub fn is_visible(&self) -> bool {
        self.visible
    }

    pub fn has_active_flow(&self) -> bool {
        self.visible && self.flow_anim.is_active()
    }

    pub fn tick_flow(&mut self, now: Instant) -> bool {
        if !self.visible || !self.flow_anim.is_active() {
            return false;
        }
        let (dy, alpha, active) = self.flow_anim.sample(now);
        if let Some(surf) = self.surface.as_ref() {
            surf.set_present_transform(dy, alpha);
            let _ = surf.present_only(self.hwnd, self.last_pos.0, self.last_pos.1 + dy, alpha);
        }
        active
    }

    pub fn hide_if_expired(&mut self) {
        if self.visible && Instant::now() >= self.expires_at {
            self.hide();
        }
    }

    pub fn hide(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
            self.flow_anim.clear();
            self.last_glass_light = None;
            // Release DIBSection RAM immediately when hidden.
            self.surface = None;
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

impl Drop for OsdWindow {
    fn drop(&mut self) {
        self.destroy();
    }
}
