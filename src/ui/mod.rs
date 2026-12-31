mod actions;
pub mod bar;
pub mod borders;
pub mod ime;
pub mod osd;
pub mod popups;
mod timers;
pub mod types;
pub use types::*;

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use windows::core::w;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, ShowWindow, SW_SHOWNOACTIVATE, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::core::config::ScheduleSlot;
use crate::core::i18n::strings;
use crate::services::actions::SysAction;
use crate::surface::{
    scale_px, D2DContext, DockHover, LayeredSurface, LiquidDroplet, PressPulse, SmoothPointer,
    TooltipWindow,
};
use crate::ui::borders::BorderManager;

pub struct UiShell {
    pub hinstance: HINSTANCE,
    pub bars: Vec<BarWindow>,
    pub popup_hwnd: HWND,
    pub popup: PopupState,
    pub thumb: popups::thumb::DwmThumbnailHost,
    pub hover_preview: popups::hover_preview::HoverPreviewWindow,
    pub tooltip: TooltipWindow,
    pub osd: osd::OsdWindow,
    pub borders: BorderManager,
    pub ctx: D2DContext,
    pub svc: Services,
    pub last_pos: (i32, i32),
    pub started_at: Instant,
    last_osd_audio: Option<(String, u8, bool)>,
    last_osd_mic: Option<(String, bool)>,
    last_osd_brightness: Option<u8>,
    last_osd_media: Option<(String, String, bool)>,
    last_schedule_slot: Option<ScheduleSlot>,
    last_cfg_theme: (String, String),
    pending_manual_theme: bool,
    pending_manual_appearance: bool,
    slideshow_last_change: Instant,
    slideshow_last_path: Option<PathBuf>,
    slideshow_seed: u64,
    pub pending_reload_toast: Option<String>,
    anim_timer_active: bool,
    bright_timer_active: bool,
    last_anim_tick: Instant,
    dodge_rects: Vec<[i32; 4]>,
    dodge_rects_at: Option<Instant>,
}

impl UiShell {
    pub fn new(hinstance: HINSTANCE, svc: Services) -> windows::core::Result<Self> {
        let cfg = svc.state.config_snapshot();
        crate::surface::set_software_render(cfg.software_render);
        let ctx = D2DContext::new(&cfg.font_family)?;
        let thumb = popups::thumb::DwmThumbnailHost::new(hinstance)?;
        let hover_preview = popups::hover_preview::HoverPreviewWindow::new(hinstance)?;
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
            thumb,
            hover_preview,
            tooltip,
            osd,
            borders: BorderManager::new(hinstance),
            svc,
            last_pos: (0, 0),
            started_at: Instant::now(),
            last_osd_audio: None,
            last_osd_mic: None,
            last_osd_brightness: None,
            last_osd_media: None,
            last_schedule_slot: None,
            last_cfg_theme: (cfg.theme.clone(), cfg.glass_appearance.clone()),
            pending_manual_theme: false,
            pending_manual_appearance: false,
            slideshow_last_change: Instant::now(),
            slideshow_last_path: None,
            slideshow_seed: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(1),
            pending_reload_toast: None,
            anim_timer_active: false,
            bright_timer_active: false,
            last_anim_tick: Instant::now(),
            dodge_rects: Vec::new(),
            dodge_rects_at: None,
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
                self.pending_manual_theme = false;
                self.pending_manual_appearance = false;
                let msg = strings(self.svc.state.lang()).toast_cfg_err;
                self.svc.state.set_toast(msg, true, 3500);
                return;
            }
        };
        self.apply_loaded_config(fresh);
    }

    pub fn apply_loaded_config(&mut self, mut fresh: crate::core::config::Config) {
        if self.svc.state.is_try_mode() {
            fresh.hide_taskbar = false;
        }
        let old = self.svc.state.config_snapshot();
        let bar_geom_changed = old.bar_height != fresh.bar_height
            || old.bar_offset_y != fresh.bar_offset_y
            || old.bar_position != fresh.bar_position;
        let sw_changed = old.software_render != fresh.software_render;
        let font_changed = old.font_family != fresh.font_family;
        let hide_changed = old.hide_taskbar != fresh.hide_taskbar;
        let autohide_changed = old.bar_autohide != fresh.bar_autohide
            || old.bar_autohide_mode != fresh.bar_autohide_mode;
        let media_pref_changed = old.media_preferred_app != fresh.media_preferred_app;
        let media_pref_next = fresh.media_preferred_app.clone();
        let (_, bad_keys) = crate::wm::hotkeys::compile_keybindings(&fresh.wm.keybindings);

        let manual_theme_pending = std::mem::take(&mut self.pending_manual_theme);
        let manual_appearance_pending = std::mem::take(&mut self.pending_manual_appearance);
        let decision = resolve_reload_theme_schedule(
            &old.theme,
            &old.glass_appearance,
            &old.theme_schedule,
            self.last_schedule_slot,
            &self.last_cfg_theme,
            manual_theme_pending,
            manual_appearance_pending,
            &fresh,
            || {
                let win_light = fresh
                    .theme_schedule
                    .is_windows_mode()
                    .then(crate::core::config::read_windows_apps_light_theme)
                    .flatten();
                fresh
                    .theme_schedule
                    .effective_slot(local_minutes(), win_light)
            },
        );
        self.last_schedule_slot = decision.slot;
        self.last_cfg_theme = (fresh.theme.clone(), fresh.glass_appearance.clone());
        let (eff_theme, eff_appearance) = (decision.theme, decision.appearance);
        let mut stored = fresh.clone();
        stored.theme = eff_theme.clone();
        stored.glass_appearance = eff_appearance.clone();
        self.svc.state.update_config(stored);
        crate::surface::set_software_render(fresh.software_render);
        crate::core::theme::set_glass_variant(crate::core::theme::GlassVariant::parse(
            &fresh.glass_variant,
        ));
        crate::core::theme::set_glass_appearance(crate::core::theme::GlassAppearance::parse(
            &eff_appearance,
        ));
        match crate::core::theme::apply_preset(&eff_theme) {
            crate::core::theme::ThemePreset::Wallpaper => {
                self.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
            }
            crate::core::theme::ThemePreset::LiquidGlass => {
                self.svc.actions.send(SysAction::RefreshGlassBackdrop(None));
            }
            _ => {}
        }
        if let Some(surf) = self.popup.surface.as_ref() {
            surf.clear_lens_cache();
        }

        if !fresh.context_rules.battery_calm {
            crate::surface::set_calm_motion_override(false);
        }
        if !fresh.context_rules.pause_on_fullscreen {
            self.svc.state.set_fullscreen_paused(false);
        }
        if !fresh.bar_hover_preview {
            self.hide_hover_preview();
        }
        if media_pref_changed {
            self.svc.media.select_session(media_pref_next);
        }
        if font_changed {
            let _ = self.ctx.reload_font(&fresh.font_family);
        }
        if bar_geom_changed || sw_changed {
            self.close_popup();
            if sw_changed {
                self.borders.destroy_all();
            }
            self.rebuild_bars();
        } else {
            if autohide_changed {
                self.invalidate_dodge_cache();
                self.set_bar_autohide(fresh.bar_autohide);
            } else {
                self.render_all_bars();
            }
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
        if old.clipboard_history != fresh.clipboard_history {
            let ipc = self
                .svc
                .state
                .ipc_hwnd
                .load(std::sync::atomic::Ordering::Acquire) as usize;
            if ipc != 0 {
                unsafe {
                    if fresh.clipboard_history {
                        let _ = windows::Win32::System::DataExchange::AddClipboardFormatListener(
                            HWND(ipc as _),
                        );
                    } else {
                        let _ = windows::Win32::System::DataExchange::RemoveClipboardFormatListener(
                            HWND(ipc as _),
                        );
                    }
                }
            }
            if !fresh.clipboard_history {
                self.svc.state.clear_clipboard_history(true);
            }
        }
        if old.wallpaper_slideshow_mins != fresh.wallpaper_slideshow_mins
            || old.wallpaper_slideshow_shuffle != fresh.wallpaper_slideshow_shuffle
        {
            self.slideshow_last_change = Instant::now();
        }
        if self.svc.wallpapers.set_root(fresh.resolved_wallpaper_dir()) {
            self.slideshow_last_change = Instant::now();
            self.slideshow_last_path = None;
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
        let custom_toast = self.pending_reload_toast.take();
        if !bad_keys.is_empty() {
            self.svc.state.set_toast(s.toast_cfg_bad_keys, true, 3500);
        } else if let Some(msg) = custom_toast {
            self.svc.state.set_toast(msg, false, 2400);
        } else {
            self.svc.state.set_toast(s.toast_cfg_reloaded, false, 2000);
        }
    }

    pub fn rebuild_bars(&mut self) {
        self.hide_hover_preview();
        for b in self.bars.drain(..) {
            unsafe {
                let _ = DestroyWindow(b.hwnd);
            }
        }
        let monitors = enum_monitors();
        let cfg = self.svc.state.config_snapshot();
        let autohide = cfg.bar_autohide;
        let bar_bottom = cfg.bar_is_bottom();
        let (bar_height, bar_offset_y) = (cfg.bar_height, cfg.bar_offset_y);
        let pad_top = bar::bleed_top_for(bar_offset_y, bar_bottom);
        let pad_bottom = bar::bleed_bottom_for(bar_offset_y, bar_bottom);
        let surf_h = bar_height + pad_top + pad_bottom;
        for mon in monitors {
            let x = mon.left;
            let y = bar::bar_window_y(&mon, bar_height, bar_offset_y, pad_top as f32, bar_bottom);
            let phys_w = mon.width().max(200);
            let phys_h = scale_px(surf_h, mon.dpi);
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
            let Ok(surface) = LayeredSurface::new(&self.ctx, logical_w, surf_h, mon.dpi) else {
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
                win_scroll_rect: None,
                vol_scroll_rect: None,
                tray_expanded: false,
                tray_scroll_x: 0.0,
                tray_max_scroll_x: 0.0,
                hover_pt: None,
                tray_bmps: HashMap::new(),
                app_icon_bmps: HashMap::new(),
                app_icon_light: None,
                pinned_icon_bmps: HashMap::new(),
                media_marquee_px: 0.0,
                media_full_w: 0.0,
                media_marquee_overflows: false,
                media_marquee_title: String::new(),
                ws_droplet: LiquidDroplet::default(),
                hover_droplet: LiquidDroplet::default(),
                tray_anim: LiquidDroplet::default(),
                hover_island: 0,
                hover_vband: (0.0, 0.0),
                glass_pointer: SmoothPointer::default(),
                press_pulse: PressPulse::default(),
                bleed_top: pad_top as f32,
                island_rects: [D2D_RECT_F::default(); 3],
                dock_hover: DockHover::default(),
                last_glass_light: None,
                viz_rect: None,
                autohide_shown: !autohide,
                autohide_visible: !autohide,
                autohide_progress: if autohide { 0.0 } else { 1.0 },
                drag: None,
            };
            if !autohide {
                bar::render(&self.ctx, &self.svc.state, &mut bw);
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                }
            }
            self.bars.push(bw);
        }
        if autohide {
            self.tick_bar_autohide();
            self.ensure_bright_timer();
        }
    }

    pub fn render_all_bars(&mut self) {
        for bw in &mut self.bars {
            if !bw.autohide_visible && !bw.autohide_shown {
                continue;
            }
            bar::render(&self.ctx, &self.svc.state, bw);
        }
        self.ensure_anim_timer();
        self.ensure_bright_timer();
    }

    pub fn render_all_bars_viz_only(&mut self) {
        let mut any_full = false;
        for bw in &mut self.bars {
            if !bw.autohide_visible && !bw.autohide_shown {
                continue;
            }
            if !bar::render_viz_only(&self.svc.state, bw) {
                bar::render(&self.ctx, &self.svc.state, bw);
                any_full = true;
            }
        }
        if any_full {
            self.ensure_anim_timer();
            self.ensure_bright_timer();
        }
    }

    pub fn render_bar_for_hwnd(&mut self, hwnd: HWND) {
        if let Some(bw) = self.bars.iter_mut().find(|b| b.hwnd == hwnd) {
            bar::render(&self.ctx, &self.svc.state, bw);
        }
        self.ensure_anim_timer();
        self.ensure_bright_timer();
    }

    pub fn find_bar_idx(&self, hwnd: HWND) -> Option<usize> {
        self.bars.iter().position(|b| b.hwnd == hwnd)
    }

    /// Triggers the non-activating OSD pill on volume, brightness, media, or fallback toast changes,
    /// suppressing during startup grace (2s) or while the corresponding popup is open.
    pub fn maybe_show_osd_for_dirty(&mut self, flags: usize) {
        use crate::core::state::{DIRTY_AUDIO, DIRTY_MEDIA, DIRTY_SYSSTATE, DIRTY_TOAST};
        let cfg = self.svc.state.config_snapshot();
        let in_grace = self.started_at.elapsed() < std::time::Duration::from_secs(2);
        let mut payload: Option<osd::OsdPayload> = None;

        if flags & DIRTY_AUDIO != 0 {
            let (cur_out, cur_mic) = self
                .svc
                .state
                .audio
                .read()
                .ok()
                .map(|a| {
                    (
                        a.default_playback()
                            .map(|d| (d.id.clone(), d.volume, d.is_muted)),
                        a.default_recording().map(|d| (d.id.clone(), d.is_muted)),
                    )
                })
                .unwrap_or((None, None));
            if let Some(next) = cur_out {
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
            if let Some(next) = cur_mic {
                let prev = self.last_osd_mic.replace(next.clone());
                if payload.is_none()
                    && !in_grace
                    && cfg.osd.enabled
                    && self.popup.kind != Some(PopupKind::Control)
                    && prev.is_some_and(|p| p.1 != next.1)
                {
                    payload = Some(osd::OsdPayload::MicMute { muted: next.1 });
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

        if flags & DIRTY_TOAST != 0 && payload.is_none() {
            let toast = self.svc.state.toast.read().ok().and_then(|t| {
                t.as_ref()
                    .filter(|m| std::time::Instant::now() < m.expires_at)
                    .cloned()
            });
            if let Some(t) = toast {
                if should_show_toast_osd(
                    self.svc.state.lang(),
                    &t,
                    self.popup.kind.is_some(),
                    cfg.osd.enabled,
                    in_grace,
                ) {
                    payload = Some(osd::OsdPayload::Toast {
                        text: t.text,
                        is_error: t.is_error,
                    });
                }
            }
        }

        if let Some(p) = payload {
            if let Some(mon) = self.focused_or_primary_monitor() {
                let (bar_h, bar_y) = self.svc.state.bar_metrics();
                self.osd.show_for_edge(
                    &self.ctx,
                    &p,
                    &mon,
                    &cfg.osd,
                    bar_y,
                    bar_h,
                    cfg.bar_is_bottom(),
                    self.svc.state.lang(),
                );
                self.ensure_anim_timer();
                self.ensure_bright_timer();
            }
        }
    }

    pub fn hide_hover_preview(&mut self) {
        self.hover_preview.hide(&mut self.thumb);
    }

    pub fn shutdown(&mut self) {
        self.stop_anim_timer();
        self.stop_bright_timer();
        self.borders.destroy_all();
        self.hover_preview.destroy(&mut self.thumb);
        self.close_popup();
        self.thumb.destroy();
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

    pub fn hit_test(hits: &[HitRect], x: f32, y: f32) -> Option<&HitRect> {
        types::hit_test(hits, x, y)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) struct ReloadThemeDecision {
    pub(crate) slot: Option<ScheduleSlot>,
    pub(crate) theme: String,
    pub(crate) appearance: String,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn resolve_reload_theme_schedule(
    old_theme: &str,
    old_appearance: &str,
    old_schedule: &crate::core::config::ThemeScheduleConfig,
    last_schedule_slot: Option<ScheduleSlot>,
    last_cfg_theme: &(String, String),
    manual_theme_pending: bool,
    manual_appearance_pending: bool,
    fresh: &crate::core::config::Config,
    eval_slot: impl FnOnce() -> Option<ScheduleSlot>,
) -> ReloadThemeDecision {
    if !fresh.theme_schedule.enabled {
        return ReloadThemeDecision {
            slot: None,
            theme: fresh.theme.clone(),
            appearance: fresh.glass_appearance.clone(),
        };
    }
    if old_schedule != &fresh.theme_schedule {
        let slot = eval_slot();
        let (theme, appearance) = match slot {
            Some(s) => {
                let (t, a) = fresh.theme_schedule.slot_target(s);
                (t.to_string(), a.to_string())
            }
            None => (fresh.theme.clone(), fresh.glass_appearance.clone()),
        };
        return ReloadThemeDecision {
            slot,
            theme,
            appearance,
        };
    }
    let theme_changed = manual_theme_pending || fresh.theme != last_cfg_theme.0;
    let appearance_changed =
        manual_appearance_pending || fresh.glass_appearance != last_cfg_theme.1;
    if theme_changed || appearance_changed {
        return ReloadThemeDecision {
            slot: last_schedule_slot,
            theme: if theme_changed {
                fresh.theme.clone()
            } else {
                old_theme.to_string()
            },
            appearance: if appearance_changed {
                fresh.glass_appearance.clone()
            } else {
                old_appearance.to_string()
            },
        };
    }
    if last_schedule_slot.is_some() {
        return ReloadThemeDecision {
            slot: last_schedule_slot,
            theme: old_theme.to_string(),
            appearance: old_appearance.to_string(),
        };
    }
    let slot = eval_slot();
    let (theme, appearance) = match slot {
        Some(s) => {
            let (t, a) = fresh.theme_schedule.slot_target(s);
            (t.to_string(), a.to_string())
        }
        None => (old_theme.to_string(), old_appearance.to_string()),
    };
    ReloadThemeDecision {
        slot,
        theme,
        appearance,
    }
}

pub(crate) fn should_show_toast_osd(
    lang: crate::core::i18n::Lang,
    toast: &crate::core::state::ToastMessage,
    popup_open: bool,
    osd_enabled: bool,
    in_grace: bool,
) -> bool {
    if !osd_enabled || popup_open {
        return false;
    }
    if in_grace && !toast.is_error {
        return false;
    }
    let dup_audio = toast.text == crate::core::i18n::audio_mute_msg(lang, true)
        || toast.text == crate::core::i18n::audio_mute_msg(lang, false)
        || toast.text == crate::core::i18n::audio_mic_mute_msg(lang, true)
        || toast.text == crate::core::i18n::audio_mic_mute_msg(lang, false);
    !dup_audio
}

#[cfg(test)]
mod tests;
