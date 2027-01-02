use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, KillTimer, SetTimer, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE,
};

use super::{bar, BarWindow, MonitorInfo, UiShell};
use crate::core::config::ScheduleSlot;
use crate::core::state::{TIMER_ANIM, TIMER_BRIGHT};
use crate::services::actions::SysAction;

const AUTOHIDE_ANIM_SECS: f32 = 0.16;

fn bar_base_win_y(bw: &BarWindow, bar_height: i32, bar_offset_y: i32, bar_bottom: bool) -> i32 {
    let extra_h = (bw.surface.height - bar_height).max(0) as f32;
    let pad_top = bw.bleed_top.clamp(0.0, extra_h);
    bar::bar_window_y(&bw.monitor, bar_height, bar_offset_y, pad_top, bar_bottom)
}

fn monitors_match(a: &MonitorInfo, b: &MonitorInfo) -> bool {
    (!a.device_name.is_empty() && a.device_name.eq_ignore_ascii_case(&b.device_name))
        || (a.left == b.left && a.top == b.top)
}

fn show_bar_noactivate(hwnd: HWND) {
    // Keep FrostBar in normal (non-topmost) Z-order while raising it above regular windows.
    unsafe {
        let _ = SetWindowPos(
            hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

fn snap_bar_autohide(bw: &mut BarWindow, bar_h: i32, bar_off_y: i32, bar_bottom: bool) {
    if bw.autohide_shown {
        bw.autohide_progress = 1.0;
        bw.surface.set_present_transform(0, 255);
        let win_y = bar_base_win_y(bw, bar_h, bar_off_y, bar_bottom);
        let _ = bw
            .surface
            .present_only(bw.hwnd, bw.monitor.left, win_y, 255);
        if !bw.autohide_visible {
            show_bar_noactivate(bw.hwnd);
            bw.autohide_visible = true;
        }
    } else {
        bw.autohide_progress = 0.0;
        bw.surface.set_present_transform(0, 0);
        if bw.autohide_visible {
            unsafe {
                let _ = ShowWindow(bw.hwnd, SW_HIDE);
            }
            bw.autohide_visible = false;
        }
    }
}

impl UiShell {
    pub fn is_anim_timer_active(&self) -> bool {
        self.anim_timer_active
    }

    pub fn is_anim_tick_due(&self) -> bool {
        self.anim_timer_active && self.last_anim_tick.elapsed() >= Duration::from_millis(14)
    }

    pub fn is_bright_tick_due(&self) -> bool {
        self.bright_timer_active && self.last_bright_tick.elapsed() >= Duration::from_millis(80)
    }

    pub fn has_active_ws_droplet(&self) -> bool {
        crate::core::theme::active().liquid_glass
            && !crate::surface::system_reduce_motion()
            && self.bars.iter().any(|b| b.ws_droplet.active)
    }

    pub fn needs_bright_timer(&self) -> bool {
        if self.popup.pending_brightness.is_some()
            || self.popup.notes_dirty
            || self.osd.is_visible()
            || self.svc.state.config_snapshot().bar_autohide
        {
            return true;
        }
        self.bars.iter().any(|b| b.media_marquee_overflows)
            && self
                .svc
                .state
                .media
                .read()
                .ok()
                .is_some_and(|m| m.is_playing)
    }

    /// Runs the 80ms utility timer only while brightness debounce, OSD expiry, or an
    /// overflowing playing media marquee is active (0 wakeups/s at idle).
    pub fn ensure_bright_timer(&mut self) {
        if !self.needs_bright_timer() {
            if self.bright_timer_active {
                self.stop_bright_timer();
            }
            return;
        }
        if self.bright_timer_active {
            return;
        }
        let ipc = self.svc.state.ipc_hwnd.load(Ordering::Acquire);
        if ipc != 0 {
            unsafe {
                let _ = SetTimer(HWND(ipc as usize as _), TIMER_BRIGHT, 80, None);
            }
            self.bright_timer_active = true;
            self.last_bright_tick = Instant::now();
        }
    }

    pub(super) fn stop_bright_timer(&mut self) {
        if !self.bright_timer_active {
            return;
        }
        let ipc = self.svc.state.ipc_hwnd.load(Ordering::Acquire);
        if ipc != 0 {
            unsafe {
                let _ = KillTimer(HWND(ipc as usize as _), TIMER_BRIGHT);
            }
        }
        self.bright_timer_active = false;
    }

    pub fn tick_bright_timer(&mut self) -> bool {
        self.last_bright_tick = Instant::now();
        self.flush_pending_brightness(false);
        self.flush_pending_notes(false);
        self.tick_bar_autohide();
        let all_bars_redrawn = self.tick_media_marquee();
        self.osd.hide_if_expired();
        self.ensure_bright_timer();
        all_bars_redrawn
    }

    pub fn set_bar_autohide(&mut self, enabled: bool) {
        if !enabled {
            for bw in &mut self.bars {
                bw.autohide_shown = true;
                bw.autohide_progress = 1.0;
                bw.surface.set_present_transform(0, 255);
                bar::render(&self.ctx, &self.svc.state, bw);
                if !bw.autohide_visible {
                    show_bar_noactivate(bw.hwnd);
                    bw.autohide_visible = true;
                }
            }
            self.ensure_bright_timer();
            self.ensure_anim_timer();
            return;
        }
        self.tick_bar_autohide();
        self.ensure_bright_timer();
        self.ensure_anim_timer();
    }

    pub fn invalidate_dodge_cache(&mut self) {
        self.dodge_rects_at = None;
    }

    fn cached_dodge_rects(&mut self) -> Vec<[i32; 4]> {
        let fresh = self
            .dodge_rects_at
            .is_some_and(|t| t.elapsed().as_millis() < 200);
        if !fresh {
            self.dodge_rects = bar::collect_visible_window_rects();
            self.dodge_rects_at = Some(Instant::now());
        }
        self.dodge_rects.clone()
    }

    pub fn tick_bar_autohide(&mut self) {
        let cfg = self.svc.state.config_snapshot();
        if !cfg.bar_autohide {
            return;
        }
        let dodge = cfg.bar_autohide_is_dodge();
        let win_rects = if dodge {
            self.cached_dodge_rects()
        } else {
            Vec::new()
        };
        let mut pt = POINT::default();
        let cursor = unsafe { GetCursorPos(&mut pt).is_ok() }.then_some((pt.x, pt.y));
        let (bar_h, bar_off_y) = self.svc.state.bar_metrics();
        let bar_bottom = self.svc.state.bar_is_bottom();
        let reduce_motion = crate::surface::system_reduce_motion();
        let popup_mon = self.popup.kind.and(self.popup.monitor.as_ref()).cloned();

        let mut hide_tip = false;
        let mut need_anim = false;
        for bw in &mut self.bars {
            let popup_on_mon = popup_mon
                .as_ref()
                .is_some_and(|pm| monitors_match(pm, &bw.monitor));
            let bar_clear = dodge
                && !bar::any_window_overlaps_bar(
                    bar::monitor_bar_strip_rect(&bw.monitor, bar_h, bar_off_y, bar_bottom),
                    &win_rects,
                );
            let want = if bar_clear {
                true
            } else {
                bar::should_show_autohide_bar_for_monitor_edge(
                    cursor,
                    &bw.monitor,
                    bar_h,
                    bar_off_y,
                    bw.autohide_shown,
                    popup_on_mon || bw.drag.is_some(),
                    bar_bottom,
                )
            };
            if want != bw.autohide_shown {
                bw.autohide_shown = want;
                if want {
                    if reduce_motion {
                        bw.autohide_progress = 1.0;
                        bw.surface.set_present_transform(0, 255);
                        bar::render(&self.ctx, &self.svc.state, bw);
                        if !bw.autohide_visible {
                            show_bar_noactivate(bw.hwnd);
                            bw.autohide_visible = true;
                        }
                    } else if !bw.autohide_visible {
                        bw.autohide_progress = bw.autohide_progress.max(0.08);
                        let (dy, alpha) = bar::autohide_present_params_for_edge(
                            bar_h,
                            bar_off_y,
                            bw.monitor.scale(),
                            bw.autohide_progress,
                            bar_bottom,
                        );
                        bw.surface.set_present_transform(dy, alpha);
                        bar::render(&self.ctx, &self.svc.state, bw);
                        show_bar_noactivate(bw.hwnd);
                        bw.autohide_visible = true;
                        need_anim = true;
                    } else {
                        need_anim = true;
                    }
                } else {
                    if bw.hover_pt.take().is_some() {
                        hide_tip = true;
                    }
                    bw.dock_hover.clear_all();
                    if reduce_motion {
                        bw.autohide_progress = 0.0;
                        bw.surface.set_present_transform(0, 0);
                        if bw.autohide_visible {
                            unsafe {
                                let _ = ShowWindow(bw.hwnd, SW_HIDE);
                            }
                            bw.autohide_visible = false;
                        }
                    } else {
                        need_anim = true;
                    }
                }
            } else if bw.autohide_is_animating() {
                if reduce_motion {
                    snap_bar_autohide(bw, bar_h, bar_off_y, bar_bottom);
                } else {
                    need_anim = true;
                }
            }
        }
        if hide_tip {
            self.tooltip.hide();
            self.hide_hover_preview();
        }
        if need_anim {
            self.ensure_anim_timer();
        }
    }

    pub fn has_active_animations(&self) -> bool {
        if crate::surface::system_reduce_motion() {
            return false;
        }
        if self
            .bars
            .iter()
            .any(|b| b.dock_hover.is_active() || b.autohide_is_animating())
        {
            return true;
        }
        if !crate::core::theme::active().liquid_glass {
            return false;
        }
        self.bars.iter().any(|b| {
            b.ws_droplet.active
                || b.hover_droplet.active
                || b.tray_anim.active
                || b.glass_pointer.active
                || b.press_pulse.is_active()
        }) || (self.popup.kind.is_some()
            && (self.popup.glass_pointer.active
                || self.popup.press_pulse.is_active()
                || self.popup.flow_anim.is_active()
                || self.popup.tab_droplet.active
                || self.popup.list_droplet.active))
            || self.osd.has_active_flow()
    }

    /// Starts the on-demand 60fps animation timer only when Liquid Glass has active motion.
    pub fn ensure_anim_timer(&mut self) {
        if !self.has_active_animations() {
            if self.anim_timer_active {
                self.stop_anim_timer();
            }
            return;
        }
        if self.anim_timer_active {
            return;
        }
        let ipc = self.svc.state.ipc_hwnd.load(Ordering::Acquire);
        if ipc != 0 {
            unsafe {
                let _ = SetTimer(HWND(ipc as usize as _), TIMER_ANIM, 16, None);
            }
            self.anim_timer_active = true;
            self.last_anim_tick = Instant::now();
        }
    }

    pub(super) fn stop_anim_timer(&mut self) {
        if !self.anim_timer_active {
            return;
        }
        let ipc = self.svc.state.ipc_hwnd.load(Ordering::Acquire);
        if ipc != 0 {
            unsafe {
                let _ = KillTimer(HWND(ipc as usize as _), TIMER_ANIM);
            }
        }
        self.anim_timer_active = false;
    }

    /// Steps all active Liquid Glass animations (viscous workspace droplet, pointer spotlight,
    /// and popup/OSD flow entrance) and stops the timer automatically when settled (0% idle CPU).
    /// Returns `true` when every visible bar was redrawn during this tick.
    pub fn tick_animations(&mut self) -> bool {
        let now = Instant::now();
        let dt = now
            .saturating_duration_since(self.last_anim_tick)
            .as_secs_f32()
            .clamp(0.001, 0.25);
        self.last_anim_tick = now;

        if crate::surface::system_reduce_motion() {
            let (bar_h, bar_off_y) = self.svc.state.bar_metrics();
            let bar_bottom = self.svc.state.bar_is_bottom();
            for bw in &mut self.bars {
                bw.dock_hover.reset();
                bw.ws_droplet.clear();
                bw.hover_droplet.clear();
                bw.tray_anim.clear();
                bw.hover_island = 0;
                bw.glass_pointer.reset();
                bw.press_pulse.clear();
                if bw.autohide_is_animating() {
                    snap_bar_autohide(bw, bar_h, bar_off_y, bar_bottom);
                }
            }
            self.popup.glass_pointer.reset();
            self.popup.press_pulse.clear();
            self.popup.flow_anim.clear();
            self.popup.tab_droplet.clear();
            self.popup.list_droplet.clear();
            self.stop_anim_timer();
            return false;
        }

        let liquid = crate::core::theme::active().liquid_glass;
        if !liquid {
            for bw in &mut self.bars {
                bw.ws_droplet.clear();
                bw.hover_droplet.clear();
                bw.tray_anim.clear();
                bw.hover_island = 0;
                bw.glass_pointer.reset();
                bw.press_pulse.clear();
            }
            self.popup.glass_pointer.reset();
            self.popup.press_pulse.clear();
            self.popup.flow_anim.clear();
            self.popup.tab_droplet.clear();
            self.popup.list_droplet.clear();
        }

        let (bar_h, bar_off_y) = self.svc.state.bar_metrics();
        let bar_bottom = self.svc.state.bar_is_bottom();
        let mut redraw_bars = Vec::new();
        for bw in &mut self.bars {
            if bw.autohide_is_animating() {
                let step = dt / AUTOHIDE_ANIM_SECS;
                if bw.autohide_shown {
                    bw.autohide_progress = (bw.autohide_progress + step).min(1.0);
                } else {
                    bw.autohide_progress = (bw.autohide_progress - step).max(0.0);
                }
                if bw.autohide_progress <= 0.001 && !bw.autohide_shown {
                    bw.autohide_progress = 0.0;
                    bw.surface.set_present_transform(0, 0);
                    if bw.autohide_visible {
                        unsafe {
                            let _ = ShowWindow(bw.hwnd, SW_HIDE);
                        }
                        bw.autohide_visible = false;
                    }
                } else {
                    let (dy, alpha) = bar::autohide_present_params_for_edge(
                        bar_h,
                        bar_off_y,
                        bw.monitor.scale(),
                        bw.autohide_progress,
                        bar_bottom,
                    );
                    bw.surface.set_present_transform(dy, alpha);
                    let win_y = bar_base_win_y(bw, bar_h, bar_off_y, bar_bottom);
                    let _ = bw
                        .surface
                        .present_only(bw.hwnd, bw.monitor.left, win_y + dy, alpha);
                    if !bw.autohide_visible {
                        show_bar_noactivate(bw.hwnd);
                        bw.autohide_visible = true;
                    }
                }
            }
            if !bw.autohide_visible && !bw.autohide_shown {
                continue;
            }
            let dock_active = bw.dock_hover.is_active();
            if dock_active {
                bw.dock_hover.step(dt);
            }
            let (droplet_active, hover_active, tray_active, ptr_active, press_active) = if liquid {
                let d = bw.ws_droplet.active;
                let h = bw.hover_droplet.active;
                let t = bw.tray_anim.active;
                let p = bw.glass_pointer.active;
                let pr = bw.press_pulse.is_active();
                if d {
                    bw.ws_droplet.step(dt);
                }
                if h {
                    bw.hover_droplet.step(dt);
                }
                if t {
                    bw.tray_anim.step(dt);
                }
                if p {
                    bw.glass_pointer.step(dt);
                }
                (d, h, t, p, pr)
            } else {
                (false, false, false, false, false)
            };
            if dock_active
                || droplet_active
                || hover_active
                || tray_active
                || ptr_active
                || press_active
            {
                redraw_bars.push(bw.hwnd);
            }
        }
        let visible_bars = self
            .bars
            .iter()
            .filter(|b| b.autohide_visible || b.autohide_shown)
            .count();
        let all_bars_redrawn = visible_bars > 0 && redraw_bars.len() >= visible_bars;
        for hwnd in redraw_bars {
            if let Some(bw) = self.bars.iter_mut().find(|b| b.hwnd == hwnd) {
                bar::render(&self.ctx, &self.svc.state, bw);
            }
        }

        if liquid && self.popup.kind.is_some() {
            let ptr_was_active = self.popup.glass_pointer.active;
            let press_was_active = self.popup.press_pulse.is_active();
            let tab_was_active = self.popup.tab_droplet.active;
            let list_was_active = self.popup.list_droplet.active;
            if ptr_was_active {
                self.popup.glass_pointer.step(dt);
            }
            if tab_was_active {
                self.popup.tab_droplet.step(dt);
            }
            if list_was_active {
                self.popup.list_droplet.step(dt);
            }
            let flow_was_active = self.popup.flow_anim.is_active();
            if ptr_was_active || press_was_active || tab_was_active || list_was_active {
                // Redraw popup with updated spotlight/press/droplet (render_popup also samples flow_anim).
                self.render_popup();
            } else if flow_was_active {
                // Zero-redraw fast path: only update layered alpha + vertical flow offset.
                let (dy, alpha, _) = self.popup.flow_anim.sample(now);
                if let Some(surf) = self.popup.surface.as_ref() {
                    surf.set_present_transform(dy, alpha);
                    let _ = surf.present_only(
                        self.popup_hwnd,
                        self.last_pos.0,
                        self.last_pos.1 + dy,
                        alpha,
                    );
                }
                if self.popup.kind == Some(super::PopupKind::Switcher)
                    && self.popup.switcher_live_preview_ok
                {
                    self.thumb.reposition_offset(dy, alpha);
                }
            }
        }

        if liquid {
            let _ = self.osd.tick_flow(now);
        }

        if !self.has_active_animations() {
            self.stop_anim_timer();
        }
        all_bars_redrawn
    }

    /// Advances the media marquee only while media is playing and the title
    /// overflows its allotted width; re-renders only the affected bars.
    pub fn tick_media_marquee(&mut self) -> bool {
        let playing = self
            .svc
            .state
            .media
            .read()
            .ok()
            .is_some_and(|m| m.is_playing);
        if !playing {
            return false;
        }
        let mut visible_bars = 0usize;
        let mut redraw = Vec::new();
        for bw in &mut self.bars {
            if bw.autohide_visible || bw.autohide_shown {
                visible_bars += 1;
            }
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
        let all_bars_redrawn = visible_bars > 0 && redraw.len() >= visible_bars;
        for hwnd in redraw {
            self.render_bar_for_hwnd(hwnd);
        }
        all_bars_redrawn
    }

    pub fn set_last_schedule_slot(&mut self, slot: Option<ScheduleSlot>) {
        self.last_schedule_slot = slot;
    }

    pub fn note_manual_wallpaper(&mut self, path: std::path::PathBuf) {
        self.slideshow_last_change = Instant::now();
        self.slideshow_last_path = Some(path);
    }

    /// Selects and applies the next or random wallpaper via `SysAction::SetWallpaper`,
    /// resetting the slideshow timer so auto-advance won't fire immediately afterward.
    pub fn cycle_wallpaper(&mut self, shuffle: bool) -> bool {
        self.slideshow_last_change = Instant::now();
        let cat = self.svc.wallpapers.scan(false);
        self.slideshow_seed = self.slideshow_seed.wrapping_add(1);
        let Some(item) = crate::services::wallpapers::select_next_wallpaper(
            &cat.items,
            self.slideshow_last_path.as_deref(),
            shuffle,
            self.slideshow_seed,
        ) else {
            return false;
        };
        let next_path = item.full_path.clone();
        self.slideshow_last_path = Some(next_path.clone());
        self.svc.actions.send(SysAction::SetWallpaper(next_path));
        true
    }

    /// Advances the wallpaper slideshow on the existing clock timer when enabled and due.
    /// Uses `SysAction::SetWallpaper`, which also refreshes wallpaper auto-color / glass backdrop.
    pub fn tick_wallpaper_slideshow(&mut self) -> bool {
        if self.svc.state.is_fullscreen_paused() {
            return false;
        }
        let (interval_mins, shuffle) = match self.svc.state.config.read() {
            Ok(cfg) => (
                cfg.wallpaper_slideshow_mins,
                cfg.wallpaper_slideshow_shuffle,
            ),
            Err(_) => return false,
        };
        if !crate::services::wallpapers::is_slideshow_due(
            interval_mins,
            self.slideshow_last_change.elapsed().as_secs(),
        ) {
            return false;
        }
        self.cycle_wallpaper(shuffle)
    }

    /// Applies the scheduled Day/Night theme only when the active slot changes,
    /// preserving manual theme switches until the next boundary.
    pub fn apply_theme_schedule_at(&mut self, now_mins: u16) -> Option<ScheduleSlot> {
        let sched = self.svc.state.config_snapshot().theme_schedule;
        let win_light = sched
            .is_windows_mode()
            .then(crate::core::config::read_windows_apps_light_theme)
            .flatten();
        let Some(slot) = sched.effective_slot(now_mins, win_light) else {
            self.last_schedule_slot = None;
            return None;
        };
        if self.last_schedule_slot == Some(slot) {
            return None;
        }
        self.last_schedule_slot = Some(slot);
        let (theme_name, appearance_name) = sched.slot_target(slot);
        let appearance = crate::core::theme::GlassAppearance::parse(appearance_name);
        crate::core::theme::set_glass_appearance(appearance);
        let preset = crate::core::theme::apply_preset(theme_name);
        if let Ok(mut cfg) = self.svc.state.config.write() {
            cfg.theme = preset.as_str().to_string();
            cfg.glass_appearance = appearance.as_str().to_string();
        }
        match preset {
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
        self.sync_borders();
        self.render_all_bars();
        if self.popup.kind.is_some() {
            self.render_popup();
        }
        Some(slot)
    }

    pub fn flush_pending_brightness(&mut self, force: bool) {
        if let Some((val, due)) = self.popup.pending_brightness {
            if force || Instant::now() >= due {
                self.popup.pending_brightness = None;
                self.svc.actions.send(SysAction::SetBrightness(val));
            }
        }
    }
}
