use std::time::{Duration, Instant};

use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, GetWindowThreadProcessId, IsIconic, IsWindow,
    IsWindowVisible, KillTimer, SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY,
    HWND_NOTOPMOST, HWND_TOPMOST, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW,
};

pub(crate) fn select_prev_foreground(
    existing: Option<isize>,
    current_fg: isize,
    is_own_process: bool,
    preserve_existing: bool,
) -> Option<isize> {
    if preserve_existing && existing.is_some() {
        existing
    } else if current_fg != 0 && !is_own_process {
        Some(current_fg)
    } else if existing.is_some() && (current_fg == 0 || is_own_process) {
        existing
    } else {
        None
    }
}

fn is_own_process_hwnd(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid == std::process::id()
}

fn is_restorable_hwnd(raw: isize) -> bool {
    if raw == 0 {
        return false;
    }
    let hwnd = HWND(raw as _);
    unsafe {
        IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool()
    }
}

fn restore_foreground_window(raw: isize) -> bool {
    if !is_restorable_hwnd(raw) {
        return false;
    }
    let hwnd = HWND(raw as _);
    let mut target_pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut target_pid));
        if target_pid != 0 {
            let _ = AllowSetForegroundWindow(target_pid);
        }
        let _ = SetForegroundWindow(hwnd);
        if GetForegroundWindow() != hwnd {
            crate::wm::win32::focus_window_reliable(hwnd);
        }
        GetForegroundWindow() == hwnd
    }
}

use crate::surface::ScreenRegion;
use crate::ui::popups::{
    calendar, cheatsheet, clipboard, control, media, notes, overview, palette, settings, switcher,
    system, wallpapers,
};
use crate::ui::*;

impl UiShell {
    /// Returns `(screen_x, screen_y, logical_w, logical_h, phys_w, phys_h)`.
    pub fn popup_dims_and_pos(
        kind: PopupKind,
        mon: &MonitorInfo,
        bar_offset_y: i32,
        bar_height: i32,
    ) -> (i32, i32, i32, i32, i32, i32) {
        Self::popup_dims_and_pos_for_edge(kind, mon, bar_offset_y, bar_height, false)
    }

    /// Like `popup_dims_and_pos`, flipping bar-anchored popups upward when `bar_bottom == true`.
    pub fn popup_dims_and_pos_for_edge(
        kind: PopupKind,
        mon: &MonitorInfo,
        bar_offset_y: i32,
        bar_height: i32,
        bar_bottom: bool,
    ) -> (i32, i32, i32, i32, i32, i32) {
        Self::popup_dims_and_pos_with_sessions(
            kind,
            mon,
            bar_offset_y,
            bar_height,
            0,
            None,
            bar_bottom,
        )
    }

    fn control_desired_height(&self) -> i32 {
        let is_apple = crate::core::theme::active().liquid_glass;
        let is_mixer = self.popup.control_tab == crate::ui::ControlTab::Mixer;
        let ctrl = self
            .svc
            .state
            .control
            .read()
            .ok()
            .map(|c| c.clone())
            .unwrap_or_default();
        let audio = self
            .svc
            .state
            .audio
            .read()
            .ok()
            .map(|a| a.clone())
            .unwrap_or_default();
        control::required_height(&ctrl, &audio, is_apple, is_mixer)
    }

    fn popup_dims_and_pos_with_sessions(
        kind: PopupKind,
        mon: &MonitorInfo,
        bar_offset_y: i32,
        bar_height: i32,
        media_sessions: usize,
        control_h: Option<i32>,
        bar_bottom: bool,
    ) -> (i32, i32, i32, i32, i32, i32) {
        let scale = mon.scale();
        let top_gap = ((bar_offset_y + bar_height + 6) as f32 * scale).round() as i32;
        let edge_pad = (8.0 * scale).round() as i32;
        let max_lw = (mon.logical_width() - 24).max(200);
        let max_lh = (mon.logical_height() - (bar_offset_y + bar_height + 16)).max(180);
        let (lw, lh) = match kind {
            PopupKind::Calendar => (312.min(max_lw), 468.min(max_lh)),
            PopupKind::Control => {
                if crate::core::theme::active().liquid_glass {
                    let base = 564;
                    (
                        356.min(max_lw),
                        control_h.unwrap_or(base).max(base).min(max_lh),
                    )
                } else {
                    let base = 540;
                    (
                        344.min(max_lw),
                        control_h.unwrap_or(base).max(base).min(max_lh),
                    )
                }
            }
            PopupKind::System => (420.min(max_lw), 460.min(max_lh)),
            PopupKind::Wallpapers => (
                780.min((mon.logical_width() - 24).max(200)),
                540.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Palette => (
                560.min((mon.logical_width() - 24).max(200)),
                400.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Switcher => (
                760.min((mon.logical_width() - 24).max(200)),
                440.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Media => (
                348.min((mon.logical_width() - 24).max(200)),
                (if media_sessions > 1 { 270 } else { 224 })
                    .min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Cheatsheet => (
                680.min((mon.logical_width() - 24).max(240)),
                480.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Notes => (
                480.min((mon.logical_width() - 24).max(200)),
                420.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Overview => (
                720.min((mon.logical_width() - 24).max(200)),
                480.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Clipboard => (
                480.min((mon.logical_width() - 24).max(200)),
                440.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Settings => (
                520.min((mon.logical_width() - 24).max(260)),
                540.min((mon.logical_height() - 60).max(260)),
            ),
        };
        let pw = scale_px(lw, mon.dpi);
        let ph = scale_px(lh, mon.dpi);
        let (x, y) = match kind {
            PopupKind::Calendar | PopupKind::Media => (
                mon.left + (mon.width() - pw) / 2,
                if bar_bottom {
                    mon.bottom - top_gap - ph
                } else {
                    mon.top + top_gap
                },
            ),
            PopupKind::Control | PopupKind::System => (
                mon.right - pw - edge_pad,
                if bar_bottom {
                    mon.bottom - top_gap - ph
                } else {
                    mon.top + top_gap
                },
            ),
            PopupKind::Wallpapers
            | PopupKind::Switcher
            | PopupKind::Cheatsheet
            | PopupKind::Notes
            | PopupKind::Overview
            | PopupKind::Clipboard
            | PopupKind::Settings => {
                let bar_min_y = if bar_bottom {
                    mon.top + edge_pad
                } else {
                    mon.top + top_gap
                };
                let bar_max_y = if bar_bottom {
                    mon.bottom - top_gap - ph
                } else {
                    mon.bottom - ph - edge_pad
                };
                let cy = mon.top + (mon.height() - ph) / 2;
                let y = if bar_max_y >= bar_min_y {
                    cy.clamp(bar_min_y, bar_max_y)
                } else {
                    cy
                };
                (mon.left + (mon.width() - pw) / 2, y)
            }
            PopupKind::Palette => {
                let max_y = if bar_bottom {
                    (mon.bottom - top_gap - ph).max(mon.top + edge_pad)
                } else {
                    (mon.bottom - ph - edge_pad).max(mon.top)
                };
                (
                    mon.left + (mon.width() - pw) / 2,
                    (mon.top + ((mon.height() - ph) as f32 * 0.22).round() as i32)
                        .max(mon.top + if bar_bottom { edge_pad } else { top_gap })
                        .min(max_y),
                )
            }
        };
        let x = x.clamp(
            mon.left + edge_pad,
            (mon.right - pw - edge_pad).max(mon.left + edge_pad),
        );
        let y = y.clamp(
            mon.top + edge_pad,
            (mon.bottom - ph - edge_pad).max(mon.top + edge_pad),
        );
        (x, y, lw, lh, pw, ph)
    }

    pub fn open_popup(&mut self, kind: PopupKind, mon: MonitorInfo) {
        self.open_popup_inner(kind, mon, None);
    }

    pub(super) fn open_popup_inner(
        &mut self,
        kind: PopupKind,
        mon: MonitorInfo,
        switcher_alt: Option<(bool, bool)>,
    ) {
        // Click-to-toggle bounce guard (250ms); skip for keyboard-driven Alt+Tab switcher.
        if kind != PopupKind::Switcher {
            if let Some((last_kind, at)) = self.popup.last_closed {
                if last_kind == kind && at.elapsed() < Duration::from_millis(250) {
                    return;
                }
            }
        }
        if self.popup.kind == Some(kind) {
            let _ = self.close_popup_restore_focus();
            return;
        }
        let was_open = self.popup.kind.is_some();
        let fg = unsafe { GetForegroundWindow() };
        let next_prev_fg = select_prev_foreground(
            self.popup.prev_foreground,
            fg.0 as isize,
            is_own_process_hwnd(fg),
            was_open,
        );
        let last_closed_ms = self
            .popup
            .last_closed
            .map(|(_, at)| at.elapsed().as_millis() as u64);
        let allow_live_capture = crate::surface::should_capture_live(was_open, last_closed_ms);
        if was_open {
            let _ = self.close_popup_inner(false);
        }
        self.popup.prev_foreground = next_prev_fg;

        self.tooltip.hide();
        self.hover_preview.hide(&mut self.thumb);
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        let bar_bottom = self.svc.state.bar_is_bottom();
        let media_sessions = if kind == PopupKind::Media {
            let count = self
                .svc
                .state
                .media
                .read()
                .map(|m| m.sessions.len())
                .unwrap_or(0);
            let has_pref = !self
                .svc
                .state
                .config_snapshot()
                .media_preferred_app
                .trim()
                .is_empty();
            if has_pref && count >= 1 {
                count.max(2)
            } else {
                count
            }
        } else {
            0
        };
        let control_h = (kind == PopupKind::Control).then(|| self.control_desired_height());
        let (x, y, lw, lh, pw, ph) = Self::popup_dims_and_pos_with_sessions(
            kind,
            &mon,
            bar_offset_y,
            bar_height,
            media_sessions,
            control_h,
            bar_bottom,
        );
        self.last_pos = (x, y);

        let popup_code = match kind {
            PopupKind::Control => crate::core::state::POPUP_CONTROL,
            PopupKind::System => crate::core::state::POPUP_SYSTEM,
            PopupKind::Media => crate::core::state::POPUP_MEDIA,
            _ => crate::core::state::POPUP_OTHER,
        };
        self.svc.state.set_active_popup(popup_code);
        let active_modes: Vec<String> = self
            .svc
            .state
            .wm
            .read()
            .ok()
            .map(|w| w.binding_modes.iter().map(|(n, _)| n.clone()).collect())
            .unwrap_or_default();
        for mode in active_modes {
            self.svc
                .wm
                .send_cmd(crate::wm::WmCommand::DisableBindingMode(mode));
        }

        match kind {
            PopupKind::Calendar => {
                let (cy, cm, cd) = local_ymd();
                self.popup.cal_year = cy;
                self.popup.cal_month = cm;
                self.popup.cal_selected = (cy, cm, cd);
                self.popup.cal_notes =
                    calendar::load_calendar_notes_from(&calendar::calendar_notes_path());
                self.popup.cal_note_input.clear();
                self.popup.cal_note_ime_comp.clear();
                self.popup.cal_note_high_surrogate = None;
                self.popup.cal_notes_scroll_y = 0.0;
                self.popup.cal_notes_max_scroll_y = 0.0;
            }
            PopupKind::Control => {
                self.popup.control_tab = ControlTab::Controls;
                self.popup.mixer_scroll_y = 0.0;
                self.popup.clear_control_audio_selection();
                self.popup.show_out_menu = false;
                self.popup.show_in_menu = false;
                self.popup.confirm_power = None;
                self.svc.audio.refresh();
                self.svc.actions.send(SysAction::RefreshState);
            }
            PopupKind::System => {
                self.popup.clear_sys_state();
                crate::services::sysinfo::refresh_disks(&self.svc.state);
            }
            PopupKind::Wallpapers => {
                self.popup.clear_wp_state();
                self.popup.wp_limit = wallpapers::WP_PAGE_SIZE;
                self.popup.wp_active_path = self.slideshow_last_path.clone();
                let catalog = self.svc.wallpapers.scan(false);
                let filtered = wallpapers::filter_wallpapers(
                    &catalog.items,
                    &self.popup.wp_folder,
                    &self.popup.wp_query,
                );
                self.popup.wp_selected_idx = self
                    .popup
                    .wp_active_path
                    .as_deref()
                    .and_then(|active| filtered.iter().position(|it| it.full_path == active))
                    .or_else(|| (!filtered.is_empty()).then_some(0));
                self.popup.wp_follow_selected = self.popup.wp_selected_idx.is_some();
            }
            PopupKind::Palette => {
                let apps_empty = self
                    .svc
                    .state
                    .start_apps
                    .read()
                    .map(|g| g.is_empty())
                    .unwrap_or(true);
                if apps_empty {
                    if let Ok(mut g) = self.svc.state.start_apps.write() {
                        *g = crate::core::apps::scan_start_menu_apps();
                    }
                }
                self.popup.palette_query.clear();
                self.popup.palette_ime_comp.clear();
                self.popup.palette_selected = 0;
                self.popup.palette_scroll = 0;
                self.popup.palette_high_surrogate = None;
                self.popup.palette_confirm = None;
                self.popup.palette_file_icon_bmps.clear();
                self.popup.palette_inspect = self
                    .svc
                    .state
                    .wm
                    .read()
                    .ok()
                    .and_then(|g| g.focused_window_handle())
                    .and_then(crate::wm::win32::inspect_window);
                self.refresh_palette_entries();
            }
            PopupKind::Switcher => {
                self.popup.clear_switcher_state();
                self.popup.switcher_entries = self
                    .svc
                    .state
                    .wm
                    .read()
                    .map(|g| crate::core::state::build_switcher_entries(&g))
                    .unwrap_or_default();
                self.popup.switcher_focused_ws = self
                    .svc
                    .state
                    .wm
                    .read()
                    .ok()
                    .and_then(|g| g.focused_workspace_name());
                self.popup.switcher_selected = 0;
                if let Some((reverse, ws_only)) = switcher_alt {
                    // Set Alt+Tab mode, scope, and initial selection before the first render to avoid flashing the filter box.
                    self.popup.switcher_alt_mode = true;
                    self.popup.switcher_workspace_only = ws_only;
                    let len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
                    let on_desk = self.svc.state.wm.read().map(|g| g.on_desk).unwrap_or(true);
                    self.popup.switcher_selected =
                        crate::ui::popups::palette_switcher::next_switcher_index_ext(
                            0,
                            len,
                            reverse,
                            true,
                            ws_only || !on_desk,
                        );
                }
            }
            PopupKind::Media => {
                self.svc.media.refresh();
            }
            PopupKind::Cheatsheet => {
                self.popup.clear_cheatsheet_filter();
            }
            PopupKind::Notes => {
                self.popup.notes_text = notes::load_notes_from(&notes::notes_path());
                self.popup.notes_ime_comp.clear();
                self.popup.notes_high_surrogate = None;
                self.popup.notes_scroll_y = 0.0;
                self.popup.notes_max_scroll_y = 0.0;
                self.popup.notes_dirty = false;
                self.popup.notes_saved_ok = Some(true);
                self.popup.notes_last_edit = None;
                self.popup.notes_follow_caret = true;
                self.popup.clear_notes_search();
            }
            PopupKind::Overview => {
                self.popup.clear_overview_filter();
                let workspaces = self
                    .svc
                    .state
                    .wm
                    .read()
                    .map(|wm| overview::collect_overview_workspaces(&wm))
                    .unwrap_or_default();
                self.popup.overview_selected = overview::initial_overview_selection(&workspaces);
                self.popup.overview_cols = 1;
                self.popup.overview_follow_selected = true;
            }
            PopupKind::Clipboard => {
                self.popup.clip_query.clear();
                self.popup.clip_ime_comp.clear();
                self.popup.clip_high_surrogate = None;
                self.popup.clip_selected = 0;
                self.popup.clip_scroll = 0;
            }
            PopupKind::Settings => {
                self.popup.settings_scroll_y = 0.0;
                self.popup.settings_max_scroll_y = 0.0;
            }
        }

        let surf_opt = LayeredSurface::new(&self.ctx, lw, lh, mon.dpi).ok();
        if let Some(surf) = surf_opt.as_ref() {
            if crate::core::theme::active().liquid_glass {
                // Flush DWM after closing a previous popup so BitBlt captures what is actually
                // behind the popup instead of self-capturing or falling back to wallpaper.
                if !allow_live_capture {
                    unsafe {
                        let _ = windows::Win32::Graphics::Dwm::DwmFlush();
                    }
                }
                if let Some(cap) = crate::surface::capture_screen_rect(x, y, pw, ph) {
                    surf.set_captured_backdrop(Some(std::sync::Arc::new(cap)));
                }
            }
        }
        self.popup.surface = surf_opt;
        self.popup.last_glass_light = None;
        self.popup.kind = Some(kind);
        let mon_scale = mon.scale();
        self.popup.monitor = Some(mon);
        self.tick_bar_autohide();
        self.popup.opened_at = Instant::now();
        self.popup.hover_pt = None;
        self.popup.glass_pointer.reset();
        self.popup.press_pulse.clear();
        self.popup.tab_droplet.clear();
        self.popup.list_droplet.clear();
        if crate::core::theme::active().liquid_glass && !crate::surface::system_reduce_motion() {
            let dur = if kind == PopupKind::Switcher {
                170
            } else {
                280
            };
            self.popup.flow_anim.start(-10.0 * mon_scale, dur);
        } else {
            self.popup.flow_anim.clear();
        }
        self.popup.hits.clear();

        crate::ui::ime::cancel_composition(self.popup_hwnd);
        self.last_pos = (x, y);
        self.render_popup();
        let init_dy =
            if crate::core::theme::active().liquid_glass && self.popup.flow_anim.is_active() {
                self.popup.flow_anim.sample(Instant::now()).0
            } else {
                0
            };
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetWindowPos(
                self.popup_hwnd,
                HWND_TOPMOST,
                x,
                y + init_dy,
                pw,
                ph,
                SWP_NOACTIVATE,
            );
            let _ = ShowWindow(self.popup_hwnd, SW_SHOW);
        }
        self.ensure_anim_timer();
        crate::wm::win32::focus_window_reliable(self.popup_hwnd);
        if matches!(
            kind,
            PopupKind::Calendar
                | PopupKind::Control
                | PopupKind::System
                | PopupKind::Palette
                | PopupKind::Wallpapers
                | PopupKind::Media
                | PopupKind::Switcher
                | PopupKind::Cheatsheet
                | PopupKind::Notes
                | PopupKind::Overview
                | PopupKind::Clipboard
                | PopupKind::Settings
        ) {
            unsafe {
                let _ = SetFocus(self.popup_hwnd);
            }
        }
    }

    pub fn focused_or_primary_monitor(&self) -> Option<MonitorInfo> {
        let g = self.svc.state.wm.read().ok();
        let focused_dev = g
            .as_ref()
            .and_then(|st| st.focused_monitor())
            .map(|m| (m.device_name.clone(), m.x, m.y));
        focused_dev
            .and_then(|(dev, x, y)| {
                self.bars
                    .iter()
                    .find(|b| {
                        (!dev.is_empty() && b.monitor.device_name.eq_ignore_ascii_case(&dev))
                            || ((b.monitor.left - x).abs() <= 4 && (b.monitor.top - y).abs() <= 4)
                    })
                    .map(|b| b.monitor.clone())
            })
            .or_else(|| {
                self.bars
                    .iter()
                    .find(|b| b.monitor.is_primary)
                    .or_else(|| self.bars.first())
                    .map(|b| b.monitor.clone())
            })
    }

    pub fn close_popup(&mut self) {
        let _ = self.close_popup_inner(false);
    }

    pub fn close_popup_restore_focus(&mut self) -> Option<isize> {
        self.close_popup_inner(true)
    }

    fn close_popup_inner(&mut self, restore_focus: bool) -> Option<isize> {
        unsafe {
            let _ = KillTimer(
                self.popup_hwnd,
                crate::core::state::TIMER_POPUP_FOCUS_RECHECK,
            );
        }
        let prev_fg = self.popup.prev_foreground.take();
        self.svc
            .state
            .set_active_popup(crate::core::state::POPUP_NONE);
        if let Some(kind) = self.popup.kind.take() {
            if kind == PopupKind::System {
                if let Ok(mut s) = self.svc.state.sysinfo.write() {
                    s.disks.clear();
                }
            }
            if kind == PopupKind::Switcher {
                self.svc.state.set_switcher_active(false);
            }
            self.popup.last_closed = Some((kind, Instant::now()));
        }
        self.popup.clear_sys_state();
        self.popup.clear_control_audio_selection();
        self.popup.show_out_menu = false;
        self.popup.show_in_menu = false;
        self.popup.confirm_power = None;
        self.popup.monitor = None;
        self.popup.hits.clear();
        self.popup.hover_pt = None;
        self.popup.glass_pointer.reset();
        self.popup.press_pulse.clear();
        self.popup.flow_anim.clear();
        self.popup.tab_droplet.clear();
        self.popup.list_droplet.clear();
        if self.popup.dragging_slider.is_some() || unsafe { GetCapture() == self.popup_hwnd } {
            unsafe {
                let _ = ReleaseCapture();
            }
        }
        self.popup.dragging_slider = None;
        self.popup.clear_wp_state();
        self.popup.wp_bmps.clear();
        self.popup.media_art_bmp = None;
        self.popup.app_icon_bmps.clear();
        self.popup.palette_file_icon_bmps.clear();
        self.popup.clip_img_bmps.clear();
        self.popup.palette_query.clear();
        self.popup.palette_ime_comp.clear();
        self.popup.palette_inspect = None;
        self.popup.palette_confirm = None;
        self.popup.palette_entries.clear();
        self.popup.palette_selected = 0;
        self.popup.palette_scroll = 0;
        self.popup.palette_high_surrogate = None;
        crate::ui::ime::cancel_composition(self.popup_hwnd);
        self.popup.switcher_entries.clear();
        self.popup.clear_switcher_state();
        self.thumb.hide();
        self.popup.clear_cheatsheet_filter();
        if self.popup.notes_dirty {
            self.save_notes_now();
        }
        self.popup.notes_text.clear();
        self.popup.notes_ime_comp.clear();
        self.popup.notes_high_surrogate = None;
        self.popup.notes_scroll_y = 0.0;
        self.popup.notes_max_scroll_y = 0.0;
        self.popup.notes_dirty = false;
        self.popup.notes_saved_ok = None;
        self.popup.notes_last_edit = None;
        self.popup.notes_follow_caret = false;
        self.popup.clear_notes_search();
        self.popup.clear_overview_filter();
        self.popup.overview_selected = None;
        self.popup.overview_cols = 1;
        self.popup.overview_follow_selected = false;
        self.popup.clip_query.clear();
        self.popup.clip_ime_comp.clear();
        self.popup.clip_high_surrogate = None;
        self.popup.clip_selected = 0;
        self.popup.clip_scroll = 0;
        self.popup.clip_follow_selected = true;
        self.popup.palette_follow_selected = true;
        self.popup.switcher_scroll = 0;
        self.popup.switcher_follow_selected = true;
        self.popup.settings_scroll_y = 0.0;
        self.popup.settings_max_scroll_y = 0.0;
        self.popup.cal_notes.clear();
        self.popup.cal_note_input.clear();
        self.popup.cal_note_ime_comp.clear();
        self.popup.cal_note_high_surrogate = None;
        self.popup.cal_notes_scroll_y = 0.0;
        self.popup.cal_notes_max_scroll_y = 0.0;
        self.popup.control_scroll_y = 0.0;
        self.popup.control_max_scroll_y = 0.0;
        self.popup.mixer_scroll_y = 0.0;
        self.popup.mixer_max_scroll_y = 0.0;
        self.popup.ime_caret_rect = None;
        self.tooltip.hide();
        // Release popup DIB, text layout cache & wallpaper RAM immediately when hidden
        self.popup.last_glass_light = None;
        self.popup.surface = None;
        self.svc.wallpapers.clear_memory_cache();
        self.ctx.clear_text_caches();
        // Hand foreground back BEFORE hiding popup_hwnd so FrostBar still holds the foreground lock.
        let restored_target = if restore_focus {
            prev_fg.filter(|&raw| {
                if !is_restorable_hwnd(raw) {
                    return false;
                }
                let _ = restore_foreground_window(raw);
                true
            })
        } else {
            None
        };
        unsafe {
            let _ = SetWindowPos(
                self.popup_hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
        }
        self.tick_bar_autohide();
        restored_target
    }

    /// Temporarily hides the open popup, flushes DWM, and re-captures the screen area
    /// behind it so theme/wallpaper changes reflect real windows instead of falling back.
    pub fn recapture_popup_backdrop(&mut self) {
        self.tooltip.hide();
        if self.popup.kind.is_none() || !crate::core::theme::active().liquid_glass {
            return;
        }
        let (Some(kind), Some(mon)) = (self.popup.kind, self.popup.monitor.clone()) else {
            return;
        };
        if self.popup.surface.is_none() {
            return;
        }
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        let media_sessions = if kind == PopupKind::Media {
            let count = self
                .svc
                .state
                .media
                .read()
                .map(|m| m.sessions.len())
                .unwrap_or(0);
            let has_pref = !self
                .svc
                .state
                .config_snapshot()
                .media_preferred_app
                .trim()
                .is_empty();
            if has_pref && count >= 1 {
                count.max(2)
            } else {
                count
            }
        } else {
            0
        };
        let bar_bottom = self.svc.state.bar_is_bottom();
        let control_h = (kind == PopupKind::Control).then(|| self.control_desired_height());
        let (x, y, _lw, _lh, pw, ph) = Self::popup_dims_and_pos_with_sessions(
            kind,
            &mon,
            bar_offset_y,
            bar_height,
            media_sessions,
            control_h,
            bar_bottom,
        );
        unsafe {
            let _ = SetWindowPos(
                self.popup_hwnd,
                HWND_NOTOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_HIDEWINDOW,
            );
            let _ = windows::Win32::Graphics::Dwm::DwmFlush();
        }
        if let Some(surf) = self.popup.surface.as_ref() {
            match crate::surface::capture_screen_rect(x, y, pw, ph) {
                Some(cap) => surf.set_captured_backdrop(Some(std::sync::Arc::new(cap))),
                None => surf.invalidate_captured_backdrop(),
            }
        }
        unsafe {
            let _ = SetWindowPos(self.popup_hwnd, HWND_TOPMOST, x, y, pw, ph, SWP_NOACTIVATE);
            let _ = ShowWindow(self.popup_hwnd, SW_SHOW);
        }
    }

    pub fn render_popup(&mut self) {
        let (Some(kind), Some(mon)) = (self.popup.kind, self.popup.monitor.clone()) else {
            return;
        };
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        let media_sessions = if kind == PopupKind::Media {
            let count = self
                .svc
                .state
                .media
                .read()
                .map(|m| m.sessions.len())
                .unwrap_or(0);
            let has_pref = !self
                .svc
                .state
                .config_snapshot()
                .media_preferred_app
                .trim()
                .is_empty();
            if has_pref && count >= 1 {
                count.max(2)
            } else {
                count
            }
        } else {
            0
        };
        let bar_bottom = self.svc.state.bar_is_bottom();
        let control_h = (kind == PopupKind::Control).then(|| self.control_desired_height());
        let (x, y, lw, lh, pw, ph) = Self::popup_dims_and_pos_with_sessions(
            kind,
            &mon,
            bar_offset_y,
            bar_height,
            media_sessions,
            control_h,
            bar_bottom,
        );
        let prev_pos = self.last_pos;
        self.last_pos = (x, y);
        let mut geom_changed = prev_pos != (x, y);
        let mut resized = false;
        if let Some(surf) = self.popup.surface.as_mut() {
            let need_resize =
                surf.width != lw || surf.height != lh || (surf.dpi - mon.dpi).abs() >= 0.01;
            if need_resize {
                let _ = surf.resize(lw, lh, mon.dpi);
                geom_changed = true;
                resized = true;
            }
        }
        if geom_changed {
            self.tooltip.hide();
        }
        let is_glass = crate::core::theme::active().liquid_glass;
        if (resized || prev_pos != (x, y))
            && is_glass
            && unsafe { IsWindowVisible(self.popup_hwnd).as_bool() }
        {
            self.recapture_popup_backdrop();
        }
        let reduce_motion = crate::surface::system_reduce_motion();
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
        let (dy, alpha, _) = if is_glass && !reduce_motion && self.popup.flow_anim.is_active() {
            self.popup.flow_anim.sample(Instant::now())
        } else {
            self.popup.flow_anim.clear();
            (0, 255, false)
        };
        let press = if is_glass && !reduce_motion {
            self.popup.press_pulse.sample(Instant::now())
        } else {
            self.popup.press_pulse.clear();
            None
        };
        let popup_is_light = if is_glass {
            let live_luma = self
                .popup
                .surface
                .as_ref()
                .and_then(|s| s.captured_backdrop())
                .map(|c| if c.suspected_drm_black { 0.0 } else { c.luma });
            let luma = live_luma.unwrap_or_else(|| {
                crate::core::theme::glass_backdrop().map_or(0.25, |b| b.avg_luma)
            });
            let next =
                crate::core::theme::resolve_surface_is_light(luma, self.popup.last_glass_light);
            self.popup.last_glass_light = Some(next);
            next
        } else {
            self.popup.last_glass_light = None;
            false
        };
        if kind == PopupKind::Switcher {
            let scale = mon.scale();
            let pbox = switcher::switcher_preview_box(lw as f32, lh as f32);
            let phys_box = (
                x + (pbox.left * scale).round() as i32,
                y + (pbox.top * scale).round() as i32,
                ((pbox.right - pbox.left) * scale).round() as i32,
                ((pbox.bottom - pbox.top) * scale).round() as i32,
            );
            let sel_hwnd = switcher::selected_filtered_entry(&self.popup).map(|e| e.hwnd);
            self.popup.switcher_live_preview_ok =
                sel_hwnd.is_some_and(|src| self.thumb.sync(src, phys_box, dy, alpha));
        } else {
            self.thumb.hide();
        }
        let Some(surf) = self.popup.surface.as_ref() else {
            return;
        };
        surf.set_backdrop_region(region);
        surf.set_glass_pointer(if is_glass {
            self.popup.glass_pointer.glass_pointer()
        } else {
            None
        });
        surf.set_glass_press(press);
        surf.set_present_transform(dy, alpha);
        self.popup.hits.clear();
        crate::core::theme::with_surface_tone(popup_is_light, || match kind {
            PopupKind::Calendar => {
                calendar::render(
                    &self.ctx,
                    self.popup_hwnd,
                    self.svc.state.lang(),
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Control => {
                control::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::System => {
                system::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Wallpapers => {
                wallpapers::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &self.svc.wallpapers,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Palette => {
                palette::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Switcher => {
                switcher::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Media => {
                media::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Cheatsheet => {
                cheatsheet::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Notes => {
                notes::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Overview => {
                overview::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Clipboard => {
                clipboard::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Settings => {
                settings::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
        });
        self.ensure_anim_timer();
    }
}
