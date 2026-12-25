use std::time::{Duration, Instant};

use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, SetForegroundWindow, SetWindowPos, ShowWindow,
    ASFW_ANY, HWND_NOTOPMOST, HWND_TOPMOST, SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SW_SHOW,
};

use crate::ui::popups::{calendar, control, media, palette, switcher, system, wallpapers};
use crate::ui::*;

impl UiShell {
    /// Returns `(screen_x, screen_y, logical_w, logical_h, phys_w, phys_h)`.
    pub fn popup_dims_and_pos(
        kind: PopupKind,
        mon: &MonitorInfo,
        bar_offset_y: i32,
        bar_height: i32,
    ) -> (i32, i32, i32, i32, i32, i32) {
        Self::popup_dims_and_pos_with_sessions(kind, mon, bar_offset_y, bar_height, 0)
    }

    fn popup_dims_and_pos_with_sessions(
        kind: PopupKind,
        mon: &MonitorInfo,
        bar_offset_y: i32,
        bar_height: i32,
        media_sessions: usize,
    ) -> (i32, i32, i32, i32, i32, i32) {
        let scale = mon.scale();
        let top_gap = ((bar_offset_y + bar_height + 6) as f32 * scale).round() as i32;
        let edge_pad = (8.0 * scale).round() as i32;
        let max_lw = (mon.logical_width() - 24).max(200);
        let max_lh = (mon.logical_height() - (bar_offset_y + bar_height + 16)).max(180);
        let (lw, lh) = match kind {
            PopupKind::Calendar => (300.min(max_lw), 316.min(max_lh)),
            PopupKind::Control => (344.min(max_lw), 540.min(max_lh)),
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
                520.min((mon.logical_width() - 24).max(200)),
                420.min((mon.logical_height() - 60).max(200)),
            ),
            PopupKind::Media => (
                348.min((mon.logical_width() - 24).max(200)),
                (if media_sessions > 1 { 256 } else { 224 })
                    .min((mon.logical_height() - 60).max(200)),
            ),
        };
        let pw = scale_px(lw, mon.dpi);
        let ph = scale_px(lh, mon.dpi);
        let (x, y) = match kind {
            PopupKind::Calendar | PopupKind::Media => {
                (mon.left + (mon.width() - pw) / 2, mon.top + top_gap)
            }
            PopupKind::Control | PopupKind::System => {
                (mon.right - pw - edge_pad, mon.top + top_gap)
            }
            PopupKind::Wallpapers => (
                mon.left + (mon.width() - pw) / 2,
                mon.top + (mon.height() - ph) / 2,
            ),
            PopupKind::Switcher => (
                mon.left + (mon.width() - pw) / 2,
                mon.top + (mon.height() - ph) / 2,
            ),
            PopupKind::Palette => (
                mon.left + (mon.width() - pw) / 2,
                (mon.top + ((mon.height() - ph) as f32 * 0.22).round() as i32)
                    .max(mon.top + top_gap)
                    .min((mon.bottom - ph - edge_pad).max(mon.top)),
            ),
        };
        let x = x.clamp(
            mon.left + edge_pad,
            (mon.right - pw - edge_pad).max(mon.left),
        );
        let y = y.clamp(
            mon.top + edge_pad,
            (mon.bottom - ph - edge_pad).max(mon.top),
        );
        (x, y, lw, lh, pw, ph)
    }

    pub fn open_popup(&mut self, kind: PopupKind, mon: MonitorInfo) {
        // Click-to-toggle bounce guard (250ms); skip for keyboard-driven Alt+Tab switcher.
        if kind != PopupKind::Switcher {
            if let Some((last_kind, at)) = self.popup.last_closed {
                if last_kind == kind && at.elapsed() < Duration::from_millis(250) {
                    return;
                }
            }
        }
        if self.popup.kind == Some(kind) {
            self.close_popup();
            return;
        }
        if self.popup.kind.is_some() {
            self.close_popup();
        }

        self.tooltip.hide();
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        let media_sessions = if kind == PopupKind::Media {
            self.svc
                .state
                .media
                .read()
                .map(|m| m.sessions.len())
                .unwrap_or(0)
        } else {
            0
        };
        let (x, y, lw, lh, pw, ph) = Self::popup_dims_and_pos_with_sessions(
            kind,
            &mon,
            bar_offset_y,
            bar_height,
            media_sessions,
        );
        self.last_pos = (x, y);

        match kind {
            PopupKind::Calendar => {
                let (cy, cm, _) = local_ymd();
                self.popup.cal_year = cy;
                self.popup.cal_month = cm;
            }
            PopupKind::Control => {
                self.popup.show_out_menu = false;
                self.popup.show_in_menu = false;
                self.popup.confirm_power = None;
                self.svc.actions.send(SysAction::RefreshState);
            }
            PopupKind::System => {
                self.popup.sys_scroll_y = 0.0;
            }
            PopupKind::Wallpapers => {
                self.popup.wp_limit = 24;
                self.popup.wp_scroll_y = 0.0;
                self.popup.wp_search_focused = false;
                self.popup.wp_high_surrogate = None;
                let _ = self.svc.wallpapers.scan(false);
            }
            PopupKind::Palette => {
                self.popup.palette_query.clear();
                self.popup.palette_selected = 0;
                self.popup.palette_scroll = 0;
                self.popup.palette_high_surrogate = None;
                self.refresh_palette_entries();
            }
            PopupKind::Switcher => {
                self.popup.switcher_entries = self
                    .svc
                    .state
                    .wm
                    .read()
                    .map(|g| crate::core::state::build_switcher_entries(&g))
                    .unwrap_or_default();
                self.popup.switcher_selected = 0;
            }
            PopupKind::Media => {}
        }

        self.popup.surface = LayeredSurface::new(&self.ctx, lw, lh, mon.dpi).ok();
        self.popup.kind = Some(kind);
        self.popup.monitor = Some(mon);
        self.popup.opened_at = Instant::now();
        self.popup.hover_pt = None;
        self.popup.hits.clear();

        self.render_popup();
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = SetWindowPos(self.popup_hwnd, HWND_TOPMOST, x, y, pw, ph, SWP_NOACTIVATE);
            let _ = ShowWindow(self.popup_hwnd, SW_SHOW);
            let _ = BringWindowToTop(self.popup_hwnd);
            let _ = SetForegroundWindow(self.popup_hwnd);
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

    pub fn open_wallpapers_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Wallpapers, m);
        }
    }

    pub fn open_palette_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Palette, m);
        }
    }

    pub fn refresh_palette_entries(&mut self) {
        let lang = self.svc.state.lang();
        let entries = self
            .svc
            .state
            .wm
            .read()
            .map(|g| crate::core::palette::build_entries(&self.popup.palette_query, &g, lang))
            .unwrap_or_default();
        self.popup.palette_entries = entries;
        if self.popup.palette_entries.is_empty() {
            self.popup.palette_selected = 0;
            self.popup.palette_scroll = 0;
        } else {
            self.popup.palette_selected = self
                .popup
                .palette_selected
                .min(self.popup.palette_entries.len() - 1);
            self.popup.palette_scroll = palette::clamp_palette_scroll(
                self.popup.palette_selected,
                self.popup.palette_scroll,
                self.popup.palette_entries.len(),
                palette::VISIBLE_ROWS,
            );
        }
    }

    pub fn run_palette_entry(&mut self, idx: usize) {
        let Some(action) = self
            .popup
            .palette_entries
            .get(idx)
            .map(|e| e.action.clone())
        else {
            return;
        };
        let mon = self.popup.monitor.clone();
        self.close_popup();
        match action {
            crate::core::palette::PaletteAction::FocusWindow(h) => {
                self.svc
                    .wm
                    .send_cmd(crate::wm::WmCommand::FocusContainerId(h));
            }
            crate::core::palette::PaletteAction::FocusWorkspace(name) => {
                self.svc
                    .wm
                    .send_cmd(crate::wm::WmCommand::FocusWorkspace(name));
            }
            crate::core::palette::PaletteAction::WmCmd(cmd) => {
                self.svc.wm.send_cmd(cmd);
            }
            crate::core::palette::PaletteAction::OpenPopup(kind) => {
                if let Some(m) = mon.or_else(|| self.focused_or_primary_monitor()) {
                    self.open_popup(kind, m);
                }
            }
            crate::core::palette::PaletteAction::ShellExec(cmd) => {
                self.svc.wm.send_cmd(crate::wm::WmCommand::ShellExec(cmd));
            }
            crate::core::palette::PaletteAction::RenameWorkspace(label) => {
                self.svc
                    .wm
                    .send_cmd(crate::wm::WmCommand::RenameWorkspace(label));
            }
        }
    }

    pub fn close_popup(&mut self) {
        if let Some(kind) = self.popup.kind.take() {
            self.popup.last_closed = Some((kind, Instant::now()));
        }
        self.popup.monitor = None;
        self.popup.hits.clear();
        self.popup.hover_pt = None;
        self.popup.dragging_slider = None;
        self.popup.wp_search_focused = false;
        self.popup.wp_high_surrogate = None;
        self.popup.wp_bmps.clear();
        self.popup.media_art_bmp = None;
        self.popup.palette_query.clear();
        self.popup.palette_entries.clear();
        self.popup.palette_selected = 0;
        self.popup.palette_scroll = 0;
        self.popup.palette_high_surrogate = None;
        self.popup.switcher_entries.clear();
        self.popup.switcher_selected = 0;
        // Release popup DIB & wallpaper RAM immediately when hidden
        self.popup.surface = None;
        self.svc.wallpapers.clear_memory_cache();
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
    }

    pub fn render_popup(&mut self) {
        let (Some(kind), Some(mon)) = (self.popup.kind, self.popup.monitor.clone()) else {
            return;
        };
        let (bar_height, bar_offset_y) = self.svc.state.bar_metrics();
        let media_sessions = if kind == PopupKind::Media {
            self.svc
                .state
                .media
                .read()
                .map(|m| m.sessions.len())
                .unwrap_or(0)
        } else {
            0
        };
        let (x, y, _lw, _lh, _pw, _ph) = Self::popup_dims_and_pos_with_sessions(
            kind,
            &mon,
            bar_offset_y,
            bar_height,
            media_sessions,
        );
        self.last_pos = (x, y);
        if self.popup.surface.is_none() {
            return;
        }
        self.popup.hits.clear();
        match kind {
            PopupKind::Calendar => {
                calendar::render(
                    &self.ctx,
                    self.popup_hwnd,
                    self.svc.state.lang(),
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
        }
    }

    pub fn switcher_step(&mut self, reverse: bool, mon: MonitorInfo) {
        if self.popup.kind != Some(PopupKind::Switcher) {
            self.open_popup(PopupKind::Switcher, mon);
            if self.popup.kind != Some(PopupKind::Switcher) {
                return;
            }
        }
        let len = self.popup.switcher_entries.len();
        if len == 0 {
            self.close_popup();
            return;
        }
        let cur = self.popup.switcher_selected.min(len - 1);
        self.popup.switcher_selected = if len > 1 {
            if reverse {
                (cur + len - 1) % len
            } else {
                (cur + 1) % len
            }
        } else {
            0
        };
        self.render_popup();
    }

    pub fn switcher_commit(&mut self) {
        let Some(entry) = self
            .popup
            .switcher_entries
            .get(self.popup.switcher_selected)
            .cloned()
        else {
            self.close_popup();
            return;
        };
        self.close_popup();
        self.svc
            .wm
            .send(format!("focus --container-id {}", entry.win_id));
    }

    pub fn switcher_cancel(&mut self) {
        if self.popup.kind == Some(PopupKind::Switcher) {
            self.close_popup();
        }
    }
}
