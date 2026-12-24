pub mod bar;
pub mod popup_calendar;
pub mod popup_control;
pub mod popup_media;
pub mod popup_palette;
pub mod popup_switcher;
pub mod popup_system;
pub mod popup_wallpapers;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use systray_util::{StableId, SystrayIconAction};
use windows::core::w;
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, CreateWindowExW, DestroyWindow,
    SetForegroundWindow, SetWindowPos, ShowWindow, ASFW_ANY, HWND_NOTOPMOST, HWND_TOPMOST,
    SWP_HIDEWINDOW, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::actions::{ActionSender, SysAction};
use crate::audio::AudioSender;
use crate::borders::BorderManager;
use crate::i18n::strings;
use crate::media::MediaSender;
use crate::state::AppState;
use crate::surface::{rect_contains, scale_px, D2DContext, LayeredSurface, TooltipWindow};
use crate::systray::TraySender;
use crate::wallpapers::{WallpaperItem, WallpaperManager};
use crate::wm::WmSender;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupKind {
    Calendar,
    Control,
    System,
    Wallpapers,
    Palette,
    Switcher,
    Media,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Brightness,
    PlaybackVol,
    RecordingVol,
    MediaSeek,
}

#[derive(Clone, Debug)]
pub enum HitAction {
    // WM
    FocusWorkspace(String),
    ToggleTilingDir,
    TogglePause,
    DisableBindingMode(String),
    FocusWindow(String), // container id
    CloseWindow(isize),  // hwnd
    // Popups
    OpenPopup(PopupKind),
    ClosePopup,
    // Media
    MediaPrev,
    MediaToggle,
    MediaNext,
    MediaToggleShuffle,
    MediaCycleRepeat,
    MediaSelectSession(String),
    // Audio
    TogglePlaybackMute,
    ToggleRecordingMute,
    SelectPlaybackDevice(String),
    SelectRecordingDevice(String),
    ToggleOutDeviceMenu,
    ToggleInDeviceMenu,
    // Systray
    ToggleTray,
    TrayClick(StableId),
    // Quick Actions
    ToggleBluetooth,
    ToggleDnd,
    ToggleTheme,
    Screenshot,
    Notifications,
    Settings,
    SwitchWindows,
    SetPowerPlan(String),
    PowerConfirm(PowerOp),
    Slider(SliderKind, D2D_RECT_F),
    // Calendar
    CalShiftMonth(i32),
    CalToday,
    // Wallpapers
    WpFocusSearch,
    WpRefresh,
    WpSelectFolder(String),
    WpApply(WallpaperItem),
    WpLoadMore,
    // Palette
    PaletteRun(usize),
    PaletteHover(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerOp {
    Lock,
    Sleep,
    Restart,
    Shutdown,
}

impl PowerOp {
    pub fn to_sys_action(self) -> SysAction {
        match self {
            PowerOp::Lock => SysAction::Lock,
            PowerOp::Sleep => SysAction::Sleep,
            PowerOp::Restart => SysAction::Restart,
            PowerOp::Shutdown => SysAction::Shutdown,
        }
    }
}

#[derive(Clone, Debug)]
pub struct HitRect {
    pub rect: D2D_RECT_F,
    pub action: HitAction,
    pub tooltip: Option<String>,
}

#[derive(Clone, Debug)]
pub struct MonitorInfo {
    pub device_name: String,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
    pub is_primary: bool,
    pub dpi: f32,
}

impl MonitorInfo {
    pub fn width(&self) -> i32 {
        self.right - self.left
    }
    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }
    pub fn scale(&self) -> f32 {
        (self.dpi / 96.0).max(0.5)
    }
    pub fn logical_width(&self) -> i32 {
        ((self.width() as f32) / self.scale()).round().max(1.0) as i32
    }
    pub fn logical_height(&self) -> i32 {
        ((self.height() as f32) / self.scale()).round().max(1.0) as i32
    }
}

pub fn enum_monitors() -> Vec<MonitorInfo> {
    unsafe extern "system" fn cb(
        hmon: HMONITOR,
        _hdc: HDC,
        _rc: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        let out = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut mi.monitorInfo).as_bool() {
            let len = mi
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(mi.szDevice.len());
            let device_name = String::from_utf16_lossy(&mi.szDevice[..len]);
            let r = mi.monitorInfo.rcMonitor;
            let is_primary = (mi.monitorInfo.dwFlags & 1) != 0;
            let mut dx = 96u32;
            let mut dy = 96u32;
            let dpi = if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_ok()
                && dx >= 48
            {
                dx as f32
            } else {
                96.0
            };
            out.push(MonitorInfo {
                device_name,
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: r.bottom,
                is_primary,
                dpi,
            });
        }
        BOOL(1)
    }

    let mut list: Vec<MonitorInfo> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(cb),
            LPARAM(&mut list as *mut Vec<MonitorInfo> as isize),
        );
    }
    list
}

pub struct BarWindow {
    pub hwnd: HWND,
    pub monitor: MonitorInfo,
    tray_bmps: HashMap<String, (u64, ID2D1Bitmap)>,
    pub surface: LayeredSurface,
    pub hits: Vec<HitRect>,
    pub tray_scroll_rect: Option<D2D_RECT_F>,
    pub ws_scroll_rect: Option<D2D_RECT_F>,
    pub vol_scroll_rect: Option<D2D_RECT_F>,
    pub tray_expanded: bool,
    pub tray_scroll_x: f32,
    pub tray_max_scroll_x: f32,
    pub hover_pt: Option<(f32, f32)>,
    pub media_marquee_px: f32,
    pub media_full_w: f32,
    pub media_marquee_overflows: bool,
    pub media_marquee_title: String,
}

impl BarWindow {
    pub fn get_or_upload_tray_bmp(
        &mut self,
        id_key: &str,
        hash: u64,
        w: u32,
        h: u32,
        bgra: &[u8],
    ) -> Option<ID2D1Bitmap> {
        if let Some((h_old, bmp)) = self.tray_bmps.get(id_key) {
            if *h_old == hash {
                return Some(bmp.clone());
            }
        }
        let bmp = self.surface.create_bitmap_bgra(w, h, bgra)?;
        self.tray_bmps
            .insert(id_key.to_string(), (hash, bmp.clone()));
        Some(bmp)
    }

    pub fn prune_tray_bmps(&mut self, valid_keys: &[&str]) {
        self.tray_bmps
            .retain(|k, _| valid_keys.iter().any(|vk| vk == &k.as_str()));
    }
}

pub struct PopupState {
    pub kind: Option<PopupKind>,
    pub monitor: Option<MonitorInfo>,
    pub opened_at: Instant,
    pub last_closed: Option<(PopupKind, Instant)>,
    pub wp_bmps: HashMap<u64, ID2D1Bitmap>,
    pub media_art_bmp: Option<(u64, ID2D1Bitmap)>,
    pub surface: Option<LayeredSurface>,
    pub hits: Vec<HitRect>,
    pub hover_pt: Option<(f32, f32)>,
    // Calendar
    pub cal_year: i32,
    pub cal_month: u32, // 1..=12
    // Control
    pub selected_out_id: String,
    pub selected_in_id: String,
    pub show_out_menu: bool,
    pub show_in_menu: bool,
    pub confirm_power: Option<(PowerOp, Instant)>,
    pub dragging_slider: Option<(SliderKind, D2D_RECT_F)>,
    pub pending_brightness: Option<(u8, Instant)>,
    // System
    pub sys_scroll_y: f32,
    pub sys_max_scroll_y: f32,
    // Wallpapers
    pub wp_folder: String,
    pub wp_query: String,
    pub wp_search_focused: bool,
    pub wp_limit: usize,
    pub wp_scroll_y: f32,
    pub wp_max_scroll_y: f32,
    pub wp_folder_scroll_x: f32,
    pub wp_folder_max_scroll_x: f32,
    pub wp_folder_strip_rect: Option<D2D_RECT_F>,
    pub wp_high_surrogate: Option<u16>,
    // Palette
    pub palette_query: String,
    pub palette_entries: Vec<crate::palette::PaletteEntry>,
    pub palette_selected: usize,
    pub palette_scroll: usize,
    pub palette_high_surrogate: Option<u16>,
    // Switcher
    pub switcher_entries: Vec<crate::state::SwitcherEntry>,
    pub switcher_selected: usize,
}

impl Default for PopupState {
    fn default() -> Self {
        let (y, m, _) = local_ymd();
        Self {
            kind: None,
            monitor: None,
            opened_at: Instant::now(),
            last_closed: None,
            surface: None,
            hits: Vec::new(),
            hover_pt: None,
            cal_year: y,
            cal_month: m,
            selected_out_id: String::new(),
            selected_in_id: String::new(),
            show_out_menu: false,
            show_in_menu: false,
            confirm_power: None,
            dragging_slider: None,
            pending_brightness: None,
            sys_scroll_y: 0.0,
            sys_max_scroll_y: 0.0,
            wp_folder: "__ALL__".into(),
            wp_query: String::new(),
            wp_search_focused: false,
            wp_limit: 24,
            wp_scroll_y: 0.0,
            wp_max_scroll_y: 0.0,
            wp_folder_scroll_x: 0.0,
            wp_folder_max_scroll_x: 0.0,
            wp_folder_strip_rect: None,
            wp_bmps: HashMap::new(),
            media_art_bmp: None,
            wp_high_surrogate: None,
            palette_query: String::new(),
            palette_entries: Vec::new(),
            palette_selected: 0,
            palette_scroll: 0,
            palette_high_surrogate: None,
            switcher_entries: Vec::new(),
            switcher_selected: 0,
        }
    }
}

pub struct Services {
    pub state: Arc<AppState>,
    pub glaze: WmSender,
    pub audio: AudioSender,
    pub media: MediaSender,
    pub actions: ActionSender,
    pub tray: TraySender,
    pub wallpapers: Arc<WallpaperManager>,
}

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
        let (lw, lh) = match kind {
            PopupKind::Calendar => (300, 316),
            PopupKind::Control => (344, 540),
            PopupKind::System => (420, 460),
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
                    .glaze
                    .read()
                    .map(|g| crate::state::build_switcher_entries(&g))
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
        let g = self.svc.state.glaze.read().ok();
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
            .glaze
            .read()
            .map(|g| crate::palette::build_entries(&self.popup.palette_query, &g, lang))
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
            self.popup.palette_scroll = popup_palette::clamp_palette_scroll(
                self.popup.palette_selected,
                self.popup.palette_scroll,
                self.popup.palette_entries.len(),
                popup_palette::VISIBLE_ROWS,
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
            crate::palette::PaletteAction::FocusWindow(h) => {
                self.svc
                    .glaze
                    .send_cmd(crate::wm::WmCommand::FocusContainerId(h));
            }
            crate::palette::PaletteAction::FocusWorkspace(name) => {
                self.svc
                    .glaze
                    .send_cmd(crate::wm::WmCommand::FocusWorkspace(name));
            }
            crate::palette::PaletteAction::WmCmd(cmd) => {
                self.svc.glaze.send_cmd(cmd);
            }
            crate::palette::PaletteAction::OpenPopup(kind) => {
                if let Some(m) = mon.or_else(|| self.focused_or_primary_monitor()) {
                    self.open_popup(kind, m);
                }
            }
            crate::palette::PaletteAction::ShellExec(cmd) => {
                self.svc
                    .glaze
                    .send_cmd(crate::wm::WmCommand::ShellExec(cmd));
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
                popup_calendar::render(
                    &self.ctx,
                    self.popup_hwnd,
                    self.svc.state.lang(),
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Control => {
                popup_control::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::System => {
                popup_system::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Wallpapers => {
                popup_wallpapers::render(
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
                popup_palette::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Switcher => {
                popup_switcher::render(
                    &self.ctx,
                    self.popup_hwnd,
                    &self.svc.state,
                    &mut self.popup,
                    x,
                    y,
                );
            }
            PopupKind::Media => {
                popup_media::render(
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
            .glaze
            .send(format!("focus --container-id {}", entry.win_id));
    }

    pub fn switcher_cancel(&mut self) {
        if self.popup.kind == Some(PopupKind::Switcher) {
            self.close_popup();
        }
    }

    pub fn handle_action(
        &mut self,
        action: HitAction,
        mon: Option<MonitorInfo>,
        is_right: bool,
        is_middle: bool,
    ) {
        match action {
            HitAction::FocusWorkspace(name) => {
                self.svc.glaze.send(format!("focus --workspace {name}"));
            }
            HitAction::ToggleTilingDir => {
                self.svc.glaze.send("toggle-tiling-direction");
            }
            HitAction::TogglePause => {
                self.svc.glaze.send("wm-toggle-pause");
            }
            HitAction::DisableBindingMode(name) => {
                self.svc
                    .glaze
                    .send(format!("wm-disable-binding-mode --name {name}"));
            }
            HitAction::FocusWindow(cid) => {
                self.svc.glaze.send(format!("focus --container-id {cid}"));
                if matches!(
                    self.popup.kind,
                    Some(PopupKind::System | PopupKind::Switcher)
                ) {
                    self.close_popup();
                }
            }
            HitAction::CloseWindow(hwnd) => {
                self.svc.actions.send(SysAction::CloseWindow(hwnd));
            }
            HitAction::OpenPopup(kind) => {
                if let Some(m) = mon.or_else(|| {
                    self.bars
                        .iter()
                        .find(|b| b.monitor.is_primary)
                        .or_else(|| self.bars.first())
                        .map(|b| b.monitor.clone())
                }) {
                    self.open_popup(kind, m);
                }
            }
            HitAction::ClosePopup => self.close_popup(),
            HitAction::MediaPrev => self.svc.media.prev(),
            HitAction::MediaToggle => self.svc.media.toggle(),
            HitAction::MediaNext => self.svc.media.next(),
            HitAction::MediaToggleShuffle => self.svc.media.toggle_shuffle(),
            HitAction::MediaCycleRepeat => self.svc.media.cycle_repeat(),
            HitAction::MediaSelectSession(id) => self.svc.media.select_session(id),
            HitAction::TogglePlaybackMute => {
                let target = self.svc.state.audio.read().ok().and_then(|a| {
                    let dev = if !self.popup.selected_out_id.is_empty()
                        && self.popup.kind == Some(PopupKind::Control)
                    {
                        a.playback
                            .iter()
                            .find(|d| d.id == self.popup.selected_out_id)
                            .or_else(|| a.default_playback())
                    } else {
                        a.default_playback()
                    };
                    dev.map(|d| (d.id.clone(), !d.is_muted))
                });
                if let Some((id, mute)) = target {
                    self.svc.audio.set_mute(id, mute);
                }
            }
            HitAction::ToggleRecordingMute => {
                let target = self.svc.state.audio.read().ok().and_then(|a| {
                    let dev = a
                        .recording
                        .iter()
                        .find(|d| d.id == self.popup.selected_in_id)
                        .or_else(|| a.default_recording());
                    dev.map(|d| (d.id.clone(), !d.is_muted))
                });
                if let Some((id, mute)) = target {
                    self.svc.audio.set_mute(id, mute);
                }
            }
            HitAction::SelectPlaybackDevice(id) => {
                self.svc.audio.set_default(id.clone());
                self.popup.selected_out_id = id;
                self.popup.show_out_menu = false;
                self.render_popup();
            }
            HitAction::SelectRecordingDevice(id) => {
                self.svc.audio.set_default(id.clone());
                self.popup.selected_in_id = id;
                self.popup.show_in_menu = false;
                self.render_popup();
            }
            HitAction::ToggleOutDeviceMenu => {
                self.popup.show_out_menu = !self.popup.show_out_menu;
                self.popup.show_in_menu = false;
                self.render_popup();
            }
            HitAction::ToggleInDeviceMenu => {
                self.popup.show_in_menu = !self.popup.show_in_menu;
                self.popup.show_out_menu = false;
                self.render_popup();
            }
            HitAction::ToggleTray => {} // handled in main with specific bar index
            HitAction::TrayClick(id) => {
                let act = if is_right {
                    SystrayIconAction::RightClick
                } else if is_middle {
                    SystrayIconAction::MiddleClick
                } else {
                    SystrayIconAction::LeftClick
                };
                self.svc.tray.send(id, act);
            }
            HitAction::ToggleBluetooth => self.svc.actions.send(SysAction::ToggleBluetooth),
            HitAction::ToggleDnd => self.svc.actions.send(SysAction::ToggleDnd),
            HitAction::ToggleTheme => self.svc.actions.send(SysAction::ToggleTheme),
            HitAction::Screenshot => {
                self.svc.actions.send(SysAction::Screenshot);
                self.close_popup();
            }
            HitAction::Notifications => {
                let was_popup = self.popup.kind.is_some();
                if was_popup {
                    self.close_popup();
                }
                self.svc.actions.send(SysAction::Notifications);
            }
            HitAction::Settings => {
                self.svc.actions.send(SysAction::Settings);
                self.close_popup();
            }
            HitAction::SwitchWindows => {
                self.svc.actions.send(SysAction::SwitchWindows);
                self.close_popup();
            }
            HitAction::SetPowerPlan(guid) => self.svc.actions.send(SysAction::SetPowerPlan(guid)),
            HitAction::PowerConfirm(op) => {
                let confirmed = self
                    .popup
                    .confirm_power
                    .is_some_and(|(cur, at)| cur == op && at.elapsed() < Duration::from_secs(4));
                if confirmed {
                    self.popup.confirm_power = None;
                    self.svc.actions.send(op.to_sys_action());
                    if matches!(op, PowerOp::Lock | PowerOp::Sleep) {
                        self.close_popup();
                    }
                } else {
                    self.popup.confirm_power = Some((op, Instant::now()));
                    self.render_popup();
                }
            }
            HitAction::Slider(kind, rect) => {
                self.popup.dragging_slider = Some((kind, rect));
            }
            HitAction::CalShiftMonth(delta) => {
                let mut total =
                    self.popup.cal_year * 12 + (self.popup.cal_month as i32 - 1) + delta;
                if total < 0 {
                    total = 0;
                }
                self.popup.cal_year = total / 12;
                self.popup.cal_month = (total % 12 + 1) as u32;
                self.render_popup();
            }
            HitAction::CalToday => {
                let (y, m, _) = local_ymd();
                self.popup.cal_year = y;
                self.popup.cal_month = m;
                self.render_popup();
            }
            HitAction::WpFocusSearch => {
                self.popup.wp_search_focused = true;
                self.render_popup();
            }
            HitAction::WpRefresh => {
                let _ = self.svc.wallpapers.scan(true);
                self.popup.wp_bmps.clear();
                self.svc.wallpapers.clear_memory_cache();
                self.popup.wp_limit = 24;
                self.popup.wp_scroll_y = 0.0;
                self.render_popup();
            }
            HitAction::WpSelectFolder(folder) => {
                self.popup.wp_folder = folder;
                self.popup.wp_limit = 24;
                self.popup.wp_scroll_y = 0.0;
                self.popup.wp_search_focused = false;
                self.render_popup();
            }
            HitAction::WpApply(item) => {
                self.svc
                    .actions
                    .send(SysAction::SetWallpaper(item.full_path));
            }
            HitAction::WpLoadMore => {
                self.popup.wp_limit += 24;
                self.render_popup();
            }
            HitAction::PaletteHover(idx) => {
                if self.popup.palette_selected != idx && idx < self.popup.palette_entries.len() {
                    self.popup.palette_selected = idx;
                    self.render_popup();
                }
            }
            HitAction::PaletteRun(idx) => {
                self.run_palette_entry(idx);
            }
        }
    }

    pub fn update_slider_at(&mut self, x: f32) {
        let Some((kind, rect)) = self.popup.dragging_slider else {
            return;
        };
        let w = (rect.right - rect.left).max(1.0);
        let pct = (((x - rect.left) / w) * 100.0).round().clamp(0.0, 100.0) as u8;
        match kind {
            SliderKind::Brightness => {
                if let Ok(mut c) = self.svc.state.control.write() {
                    c.brightness = Some(pct);
                }
                self.popup.pending_brightness =
                    Some((pct, Instant::now() + Duration::from_millis(80)));
                self.render_popup();
            }
            SliderKind::PlaybackVol => {
                let id = self.svc.state.audio.read().ok().and_then(|a| {
                    a.playback
                        .iter()
                        .find(|d| d.id == self.popup.selected_out_id)
                        .or_else(|| a.default_playback())
                        .map(|d| d.id.clone())
                });
                if let Some(id) = id {
                    if let Ok(mut a) = self.svc.state.audio.write() {
                        if let Some(d) = a.playback.iter_mut().find(|d| d.id == id) {
                            d.volume = pct;
                        }
                    }
                    self.svc.audio.set_volume(id, pct);
                    self.render_popup();
                }
            }
            SliderKind::RecordingVol => {
                let id = self.svc.state.audio.read().ok().and_then(|a| {
                    a.recording
                        .iter()
                        .find(|d| d.id == self.popup.selected_in_id)
                        .or_else(|| a.default_recording())
                        .map(|d| d.id.clone())
                });
                if let Some(id) = id {
                    if let Ok(mut a) = self.svc.state.audio.write() {
                        if let Some(d) = a.recording.iter_mut().find(|d| d.id == id) {
                            d.volume = pct;
                        }
                    }
                    self.svc.audio.set_volume(id, pct);
                    self.render_popup();
                }
            }
            SliderKind::MediaSeek => {
                let duration = self
                    .svc
                    .state
                    .media
                    .read()
                    .map(|m| m.duration_ms)
                    .unwrap_or(0);
                if duration > 0 {
                    let target_ms = ((pct as f64 / 100.0) * duration as f64).round() as u64;
                    let target_ms = target_ms.min(duration);
                    if let Ok(mut m) = self.svc.state.media.write() {
                        m.position_ms = target_ms;
                    }
                    self.svc.media.seek_ms(target_ms);
                    self.render_popup();
                }
            }
        }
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
        hits.iter().rev().find(|h| rect_contains(h.rect, x, y))
    }
}

pub fn local_systemtime() -> windows::Win32::Foundation::SYSTEMTIME {
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

pub fn local_ymd() -> (i32, u32, u32) {
    let st = local_systemtime();
    (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;
    use std::sync::Arc;

    use super::*;
    use crate::config::Config;
    use crate::i18n::Lang;
    use crate::state::{
        AudioDevice, AudioState, GlazeMonitor, GlazeState, GlazeWindow, GlazeWorkspace, MediaState,
        SysInfoState,
    };

    /// Builds an offscreen bar window with a fake HWND and a 1920x32 surface at 96 DPI.
    fn offscreen_bar(ctx: &D2DContext) -> BarWindow {
        let monitor = MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
            is_primary: true,
            dpi: 96.0,
        };
        let surface = LayeredSurface::new(ctx, 1920, 32, 96.0)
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
}
