mod actions;
pub mod bar;
pub mod popup_calendar;
pub mod popup_control;
mod popup_lifecycle;
pub mod popup_media;
pub mod popup_palette;
pub mod popup_switcher;
pub mod popup_system;
pub mod popup_wallpapers;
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

use crate::actions::SysAction;
use crate::borders::BorderManager;
use crate::i18n::strings;
use crate::surface::{scale_px, D2DContext, LayeredSurface, TooltipWindow};

pub struct UiShell {
    pub hinstance: HINSTANCE,
    pub bars: Vec<BarWindow>,
    pub popup_hwnd: HWND,
    pub popup: PopupState,
    pub tooltip: TooltipWindow,
    pub borders: BorderManager,
    pub ctx: D2DContext,
    pub svc: Services,
    pub last_pos: (i32, i32),
}

impl UiShell {
    pub fn new(hinstance: HINSTANCE, svc: Services) -> windows::core::Result<Self> {
        let cfg = svc.state.config_snapshot();
        let ctx = D2DContext::new(&cfg.font_family)?;
        let tooltip = TooltipWindow::new(hinstance)?;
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
            borders: BorderManager::new(hinstance),
            svc,
            last_pos: (0, 0),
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
        let fresh = match crate::config::Config::try_load() {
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
                crate::taskbar::set_explorer_taskbar_autohide(true);
                crate::taskbar::set_explorer_taskbar_visible(false);
            } else {
                crate::taskbar::restore_on_exit();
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
            .glaze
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

    pub fn shutdown(&mut self) {
        self.borders.destroy_all();
        self.close_popup();
        self.tooltip.destroy();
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
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use super::*;
    use crate::config::Config;
    use crate::i18n::Lang;
    use crate::state::{
        AppState, AudioDevice, AudioState, GlazeMonitor, GlazeState, GlazeWindow, GlazeWorkspace,
        MediaState, SysInfoState,
    };

    /// Builds an offscreen bar window with a fake HWND and a 1920x32 surface at 96 DPI.
    fn offscreen_bar(ctx: &D2DContext) -> BarWindow {
        offscreen_bar_at_dpi(ctx, 96.0)
    }

    /// Builds an offscreen bar window with a fake HWND and a 1920x32 logical surface at `dpi`.
    fn offscreen_bar_at_dpi(ctx: &D2DContext, dpi: f32) -> BarWindow {
        let monitor = MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            is_primary: true,
            dpi,
        };
        let surface = LayeredSurface::new(ctx, 1920, 32, dpi)
            .expect("offscreen bar surface should be created");
        BarWindow {
            hwnd: HWND::default(),
            monitor,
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
        }
    }

    /// Populates a state with monitor/workspaces (including `monocle_indicator`),
    /// audio, media, sysinfo, and visualizer bars.
    fn populated_state(lang: Lang) -> Arc<AppState> {
        let state = Arc::new(AppState::new(Config::default()));
        state.set_lang(lang);

        if let Ok(mut glaze) = state.glaze.write() {
            *glaze = GlazeState {
                connected: true,
                paused: false,
                tiling_direction: "horizontal".into(),
                binding_modes: Vec::new(),
                monitors: vec![GlazeMonitor {
                    id: "m1".into(),
                    device_name: r"\\.\DISPLAY1".into(),
                    x: 0,
                    y: 0,
                    has_focus: true,
                    workspaces: vec![
                        GlazeWorkspace {
                            name: "1".into(),
                            display_name: None,
                            has_focus: false,
                            is_displayed: false,
                            has_notification: false,
                            windows: Vec::new(),
                            layout_mode: "bsp".into(),
                            monocle_indicator: None,
                        },
                        GlazeWorkspace {
                            name: "2".into(),
                            display_name: Some("web".into()),
                            has_focus: true,
                            is_displayed: true,
                            has_notification: false,
                            windows: vec![GlazeWindow {
                                id: "w1".into(),
                                handle: 1234,
                                title: "Frostbar — Docs".into(),
                                process_name: "firefox".into(),
                                has_focus: true,
                                is_minimized: false,
                            }],
                            layout_mode: "monocle".into(),
                            monocle_indicator: Some("[1/2]".into()),
                        },
                    ],
                }],
                prev_workspace: None,
                last_focused_ws: None,
                ..Default::default()
            };
        }

        if let Ok(mut audio) = state.audio.write() {
            *audio = AudioState {
                playback: vec![AudioDevice {
                    id: "sp1".into(),
                    name: "Speakers".into(),
                    volume: 65,
                    is_muted: false,
                    is_default: true,
                }],
                recording: vec![AudioDevice {
                    id: "mic1".into(),
                    name: "Microphone".into(),
                    volume: 40,
                    is_muted: true,
                    is_default: true,
                }],
                default_playback_id: "sp1".into(),
                default_recording_id: "mic1".into(),
            };
        }

        if let Ok(mut media) = state.media.write() {
            *media = MediaState {
                title: "Midnight City".into(),
                artist: "M83".into(),
                is_playing: true,
                can_prev: true,
                can_next: true,
                ..Default::default()
            };
        }

        if let Ok(mut sys) = state.sysinfo.write() {
            let mut history = VecDeque::new();
            for i in 0..10u8 {
                history.push_back((i * 10, 100 - i * 5));
            }
            *sys = SysInfoState {
                cpu_usage: 37.5,
                mem_usage: 62.0,
                mem_used_gb: 9.9,
                mem_total_gb: 16.0,
                history,
                has_battery: true,
                battery_pct: 81,
                is_charging: false,
                net_kind: crate::state::NetworkKind::Wifi,
                net_ssid: "FrostNet".into(),
                wifi_signal: 4,
            };
        }

        state.set_viz_bars([1, 4, 8, 9, 6, 3, 7, 2]);
        state
    }

    #[test]
    fn popup_dims_and_pos_clamps_high_dpi_and_negative_monitor_coords() {
        let kinds = [
            PopupKind::Calendar,
            PopupKind::Control,
            PopupKind::System,
            PopupKind::Wallpapers,
            PopupKind::Palette,
            PopupKind::Switcher,
            PopupKind::Media,
        ];
        let monitors = [
            MonitorInfo {
                device_name: r"\\.\DISPLAY1".into(),
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
                is_primary: true,
                dpi: 120.0,
            },
            MonitorInfo {
                device_name: r"\\.\DISPLAY1".into(),
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
                is_primary: true,
                dpi: 144.0,
            },
            MonitorInfo {
                device_name: r"\\.\DISPLAY1".into(),
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
                is_primary: true,
                dpi: 192.0,
            },
            MonitorInfo {
                device_name: r"\\.\DISPLAY2".into(),
                left: -1920,
                top: -200,
                right: 0,
                bottom: 880,
                is_primary: false,
                dpi: 192.0,
            },
        ];
        for mon in &monitors {
            let scale = mon.scale();
            let edge_pad = (8.0 * scale).round() as i32;
            for &kind in &kinds {
                let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(kind, mon, 0, 32);
                assert!(lw > 0 && lh > 0 && pw > 0 && ph > 0);
                let max_lw = (mon.logical_width() - 24).max(200);
                let max_lh = (mon.logical_height() - (32 + 16)).max(180);
                match kind {
                    PopupKind::Calendar => {
                        assert_eq!(lw, 300.min(max_lw));
                        assert_eq!(lh, 316.min(max_lh));
                    }
                    PopupKind::Control => {
                        assert_eq!(lw, 344.min(max_lw));
                        assert_eq!(lh, 540.min(max_lh));
                    }
                    PopupKind::System => {
                        assert_eq!(lw, 420.min(max_lw));
                        assert_eq!(lh, 460.min(max_lh));
                    }
                    _ => {}
                }
                assert!(x >= mon.left + edge_pad, "{:?} x clipped on {mon:?}", kind);
                assert!(
                    x <= (mon.right - pw - edge_pad).max(mon.left),
                    "{:?} x overflow on {mon:?}",
                    kind
                );
                assert!(y >= mon.top + edge_pad, "{:?} y clipped on {mon:?}", kind);
                assert!(
                    y <= (mon.bottom - ph - edge_pad).max(mon.top),
                    "{:?} y overflow on {mon:?}",
                    kind
                );
            }
        }
    }

    #[test]
    fn popup_top_anchored_stays_below_bar_when_fitting() {
        let mon = MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
            is_primary: false,
            dpi: 144.0,
        };
        let (x, y, _lw, _lh, _pw, _ph) =
            UiShell::popup_dims_and_pos(PopupKind::Calendar, &mon, 0, 32);
        let scale = mon.scale();
        let top_gap = ((32 + 6) as f32 * scale).round() as i32;
        assert_eq!(y, mon.top + top_gap);
        assert!(x >= mon.left);
        assert!(x <= mon.right);
    }

    #[test]
    fn bar_render_offscreen_populates_hits_and_scroll_rects_in_en_and_vi() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            let mut bw = offscreen_bar(&ctx);
            crate::ui::bar::render(&ctx, &state, &mut bw);
            assert!(!bw.hits.is_empty(), "bar should register hit rects");
            assert!(bw.ws_scroll_rect.is_some(), "workspace scroll rect missing");
            assert!(bw.vol_scroll_rect.is_some(), "volume scroll rect missing");
        }
    }

    #[test]
    fn bar_render_handles_prev_ws_and_notification_dot_and_marquee_edges() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
        let state = populated_state(Lang::En);
        if let Ok(mut g) = state.glaze.write() {
            g.prev_workspace = Some("2".into());
            g.monitors[0].workspaces[1].has_notification = true;
            g.monitors[0].workspaces[0].has_notification = true;
        }
        let mut bw = offscreen_bar(&ctx);

        // Short title should not overflow.
        if let Ok(mut m) = state.media.write() {
            m.artist.clear();
            m.title = "Hi".into();
        }
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(!bw.media_marquee_overflows);
        assert_eq!(bw.media_marquee_px, 0.0);
        assert_eq!(bw.media_marquee_title, "Hi");

        // Artist and title combine into the display label.
        if let Ok(mut m) = state.media.write() {
            m.artist = "Artist".into();
        }
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert_eq!(bw.media_marquee_title, "Artist – Hi");
        if let Ok(mut m) = state.media.write() {
            m.artist.clear();
        }

        // Long title should overflow and keep positive offset.
        let long_a = "Very Long Track Title One That Definitely Overflows The Center Media Width";
        if let Ok(mut m) = state.media.write() {
            m.title = long_a.into();
        }
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(bw.media_marquee_overflows);
        assert!(bw.media_full_w > 155.0);
        assert_eq!(bw.media_marquee_px, 0.0);

        bw.media_marquee_px = 42.0;
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert_eq!(bw.media_marquee_px, 42.0);

        // Track change resets marquee offset even when both tracks overflow.
        let long_b = "Another Very Long Track Title Two That Also Overflows The Center Island";
        if let Ok(mut m) = state.media.write() {
            m.title = long_b.into();
        }
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(bw.media_marquee_overflows);
        assert_eq!(bw.media_marquee_px, 0.0);
        assert_eq!(bw.media_marquee_title, long_b);

        // Offset past wrap resets to 0.
        bw.media_marquee_px = bw.media_full_w + 40.0;
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert_eq!(bw.media_marquee_px, 0.0);

        // Clearing media clears overflow state and offset.
        bw.media_marquee_px = 18.0;
        if let Ok(mut m) = state.media.write() {
            m.title.clear();
        }
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(!bw.media_marquee_overflows);
        assert_eq!(bw.media_marquee_px, 0.0);
        assert_eq!(bw.media_marquee_title, "");
    }

    #[test]
    fn bar_render_offscreen_at_125_percent_dpi_with_window_counts_and_custom_names() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
        let state = populated_state(Lang::En);
        let cfg = Config {
            show_workspace_window_count: true,
            ..Config::default()
        };
        state.update_config(cfg);
        if let Ok(mut g) = state.glaze.write() {
            let ws = &mut g.monitors[0].workspaces[1];
            ws.display_name = Some("Dev".into());
            ws.has_notification = true;
        }
        let mut bw = offscreen_bar_at_dpi(&ctx, 120.0);
        crate::ui::bar::render(&ctx, &state, &mut bw);
        assert!(
            !bw.hits.is_empty(),
            "125% DPI bar should register hit rects"
        );
    }
}
