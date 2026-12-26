mod actions;
pub mod bar;
pub mod borders;
pub mod ime;
pub mod osd;
pub mod popups;
pub mod types;
pub use types::*;

use std::collections::HashMap;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ShowWindow, SW_SHOW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::core::i18n::strings;
use crate::services::actions::SysAction;
use crate::surface::{scale_px, D2DContext, LayeredSurface, TooltipWindow};
use crate::ui::borders::BorderManager;

pub struct UiShell {
    pub hinstance: HINSTANCE,
    pub bars: Vec<BarWindow>,
    pub popup_hwnd: HWND,
    pub popup: PopupState,
    pub tooltip: TooltipWindow,
    pub osd: osd::OsdWindow,
    pub borders: BorderManager,
    pub ctx: D2DContext,
    pub svc: Services,
    pub last_pos: (i32, i32),
    pub started_at: Instant,
    last_osd_audio: Option<(String, u8, bool)>,
    last_osd_brightness: Option<u8>,
    last_osd_media: Option<(String, String, bool)>,
}

impl UiShell {
    pub fn new(hinstance: HINSTANCE, svc: Services) -> windows::core::Result<Self> {
        let cfg = svc.state.config_snapshot();
        let ctx = D2DContext::new(&cfg.font_family)?;
        let tooltip = TooltipWindow::new(hinstance)?;
        let osd = osd::OsdWindow::new(hinstance)?;
        let popup_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                w!("FrostBarPopup"),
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
            )?
        };
        if !ctx.nerd_font_found {
            svc.state
                .set_toast(strings(svc.state.lang()).toast_font_missing, true, 6000);
        }
        let mut shell = Self {
            hinstance,
            ctx,
            bars: Vec::new(),
            popup_hwnd,
            popup: PopupState::default(),
            tooltip,
            osd,
            borders: BorderManager::new(hinstance),
            svc,
            last_pos: (0, 0),
            started_at: Instant::now(),
            last_osd_audio: None,
            last_osd_brightness: None,
            last_osd_media: None,
        };
        shell.rebuild_bars();
        Ok(shell)
    }

    pub fn sync_borders(&mut self) {
        let targets = self
            .svc
            .state
            .borders
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let cfg = self
            .svc
            .state
            .live_borders_cfg
            .read()
            .map(|g| g.clone())
            .unwrap_or_else(|_| self.svc.state.config_snapshot().borders);
        let enabled = cfg.enabled.unwrap_or(true);
        self.borders.sync(&self.ctx, &targets, &cfg, enabled);
    }

    pub fn apply_config_reload(&mut self) {
        let fresh = match crate::core::config::Config::try_load() {
            Ok(c) => c,
            Err(_) => {
                let msg = strings(self.svc.state.lang()).toast_cfg_err;
                self.svc.state.set_toast(msg, true, 3500);
                return;
            }
        };

        let old = self.svc.state.config_snapshot();
        let viz_changed = old.visualizer_enabled != fresh.visualizer_enabled;
        let bar_geom_changed =
            old.bar_height != fresh.bar_height || old.bar_offset_y != fresh.bar_offset_y;
        let font_changed = old.font_family != fresh.font_family;
        let hide_changed = old.hide_taskbar != fresh.hide_taskbar;
        let (_, bad_keys) = crate::wm::hotkeys::compile_keybindings(&fresh.wm.keybindings);

        self.svc.state.update_config(fresh.clone());
        crate::core::theme::apply_preset(&fresh.theme);
        if fresh.theme == "wallpaper" {
            self.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
        }

        if font_changed {
            let _ = self.ctx.reload_font(&fresh.font_family);
        }
        if bar_geom_changed {
            self.close_popup();
            self.rebuild_bars();
        } else {
            self.render_all_bars();
            if self.popup.kind.is_some() {
                self.render_popup();
            }
        }
        if hide_changed {
            if fresh.hide_taskbar {
                crate::services::taskbar::set_explorer_taskbar_autohide(true);
                crate::services::taskbar::set_explorer_taskbar_visible(false);
            } else {
                crate::services::taskbar::restore_on_exit();
            }
        }
        if self.svc.wallpapers.set_root(fresh.resolved_wallpaper_dir()) {
            self.popup.wp_bmps.clear();
            if self.popup.kind == Some(PopupKind::Wallpapers) {
                let _ = self.svc.wallpapers.scan(true);
                self.render_popup();
            }
        }
        self.sync_borders();
        self.svc
            .wm
            .send_cmd(crate::wm::WmCommand::ApplyReloadedConfig);

        let s = strings(self.svc.state.lang());
        if viz_changed {
            self.svc.state.set_toast(s.toast_cfg_restart, false, 3500);
        } else if !bad_keys.is_empty() {
            self.svc.state.set_toast(s.toast_cfg_bad_keys, true, 3500);
        } else {
            self.svc.state.set_toast(s.toast_cfg_reloaded, false, 2000);
        }
    }

    pub fn rebuild_bars(&mut self) {
        for b in self.bars.drain(..) {
            unsafe {
                let _ = DestroyWindow(b.hwnd);
            }
        }
        let monitors = enum_monitors();
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        for mon in monitors {
            let scale = mon.scale();
            let x = mon.left;
            let y = mon.top + ((bar_offset_y as f32) * scale).round() as i32;
            let phys_w = mon.width().max(200);
            let phys_h = scale_px(bar_height, mon.dpi);
            let logical_w = mon.logical_width().max(200);
            let hwnd = unsafe {
                CreateWindowExW(
                    WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                    w!("FrostBar"),
                    w!(""),
                    WS_POPUP,
                    x,
                    y,
                    phys_w,
                    phys_h,
                    HWND::default(),
                    None,
                    self.hinstance,
                    None,
                )
            };
            let Ok(hwnd) = hwnd else { continue };
            let Ok(surface) = LayeredSurface::new(&self.ctx, logical_w, bar_height, mon.dpi) else {
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                continue;
            };
            let mut bw = BarWindow {
                hwnd,
                monitor: mon,
                surface,
                hits: Vec::new(),
                tray_scroll_rect: None,
                ws_scroll_rect: None,
                vol_scroll_rect: None,
                tray_expanded: false,
                tray_scroll_x: 0.0,
                tray_max_scroll_x: 0.0,
                hover_pt: None,
                tray_bmps: HashMap::new(),
                media_marquee_px: 0.0,
                media_full_w: 0.0,
                media_marquee_overflows: false,
                media_marquee_title: String::new(),
            };
            bar::render(&self.ctx, &self.svc.state, &mut bw);
            unsafe {
                let _ = ShowWindow(hwnd, SW_SHOW);
            }
            self.bars.push(bw);
        }
    }

    pub fn render_all_bars(&mut self) {
        for bw in &mut self.bars {
            bar::render(&self.ctx, &self.svc.state, bw);
        }
    }

    pub fn render_bar_for_hwnd(&mut self, hwnd: HWND) {
        if let Some(bw) = self.bars.iter_mut().find(|b| b.hwnd == hwnd) {
            bar::render(&self.ctx, &self.svc.state, bw);
        }
    }

    /// Advances the media marquee only while media is playing and the title
    /// overflows its allotted width; re-renders only the affected bars.
    pub fn tick_media_marquee(&mut self) {
        let playing = self
            .svc
            .state
            .media
            .read()
            .ok()
            .is_some_and(|m| m.is_playing);
        if !playing {
            return;
        }
        let mut redraw = Vec::new();
        for bw in &mut self.bars {
            if !bw.media_marquee_overflows {
                continue;
            }
            let wrap = bw.media_full_w + 32.0;
            bw.media_marquee_px += 1.5;
            if wrap > 0.0 && bw.media_marquee_px >= wrap {
                bw.media_marquee_px -= wrap;
            }
            redraw.push(bw.hwnd);
        }
        for hwnd in redraw {
            self.render_bar_for_hwnd(hwnd);
        }
    }

    pub fn find_bar_idx(&self, hwnd: HWND) -> Option<usize> {
        self.bars.iter().position(|b| b.hwnd == hwnd)
    }

    /// Triggers the non-activating OSD pill on volume, brightness, or media changes,
    /// suppressing during startup grace (2s) or while the corresponding popup is open.
    pub fn maybe_show_osd_for_dirty(&mut self, flags: usize) {
        use crate::core::state::{DIRTY_AUDIO, DIRTY_MEDIA, DIRTY_SYSSTATE};
        let cfg = self.svc.state.config_snapshot();
        let in_grace = self.started_at.elapsed() < std::time::Duration::from_secs(2);
        let mut payload: Option<osd::OsdPayload> = None;

        if flags & DIRTY_AUDIO != 0 {
            let cur = self.svc.state.audio.read().ok().and_then(|a| {
                a.default_playback()
                    .map(|d| (d.id.clone(), d.volume, d.is_muted))
            });
            if let Some(next) = cur {
                let prev = self.last_osd_audio.replace(next.clone());
                if !in_grace
                    && cfg.osd.enabled
                    && self.popup.kind != Some(PopupKind::Control)
                    && prev.is_some_and(|p| p.1 != next.1 || p.2 != next.2)
                {
                    payload = Some(osd::OsdPayload::Volume {
                        pct: next.1,
                        muted: next.2,
                    });
                }
            }
        }
        if flags & DIRTY_SYSSTATE != 0 {
            let cur = self
                .svc
                .state
                .control
                .read()
                .ok()
                .and_then(|c| c.brightness);
            if let Some(next) = cur {
                let prev = self.last_osd_brightness.replace(next);
                if payload.is_none()
                    && !in_grace
                    && cfg.osd.enabled
                    && self.popup.kind != Some(PopupKind::Control)
                    && prev.is_some_and(|p| p != next)
                {
                    payload = Some(osd::OsdPayload::Brightness { pct: next });
                }
            }
        }
        if flags & DIRTY_MEDIA != 0 {
            let cur = self
                .svc
                .state
                .media
                .read()
                .ok()
                .map(|m| (m.title.clone(), m.artist.clone(), m.is_playing));
            if let Some(next) = cur {
                let prev = self.last_osd_media.replace(next.clone());
                if payload.is_none()
                    && !in_grace
                    && cfg.osd.enabled
                    && !next.0.is_empty()
                    && self.popup.kind != Some(PopupKind::Media)
                    && prev.is_some_and(|p| p != next)
                {
                    payload = Some(osd::OsdPayload::Media {
                        title: next.0,
                        artist: next.1,
                        is_playing: next.2,
                    });
                }
            }
        }

        if let Some(p) = payload {
            if let Some(mon) = self.focused_or_primary_monitor() {
                let (bar_h, bar_y) = self.svc.state.bar_metrics();
                self.osd.show(
                    &self.ctx,
                    &p,
                    &mon,
                    &cfg.osd,
                    bar_y,
                    bar_h,
                    self.svc.state.lang(),
                );
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.borders.destroy_all();
        self.close_popup();
        self.tooltip.destroy();
        self.osd.destroy();
        for mut b in self.bars.drain(..) {
            b.tray_bmps.clear();
            let hwnd = b.hwnd;
            drop(b);
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        if !self.popup_hwnd.0.is_null() {
            unsafe {
                let _ = DestroyWindow(self.popup_hwnd);
            }
            self.popup_hwnd = HWND::default();
        }
    }

    pub fn flush_pending_brightness(&mut self, force: bool) {
        if let Some((val, due)) = self.popup.pending_brightness {
            if force || Instant::now() >= due {
                self.popup.pending_brightness = None;
                self.svc.actions.send(SysAction::SetBrightness(val));
            }
        }
    }

    pub fn hit_test(hits: &[HitRect], x: f32, y: f32) -> Option<&HitRect> {
        types::hit_test(hits, x, y)
    }
}

#[cfg(test)]
mod tests;
