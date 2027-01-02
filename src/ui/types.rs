use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use systray_util::StableId;
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use crate::core::state::AppState;
use crate::services::actions::{ActionSender, SysAction};
use crate::services::audio::AudioSender;
use crate::services::media::MediaSender;
use crate::services::systray::TraySender;
use crate::services::wallpapers::{WallpaperItem, WallpaperManager};
use crate::surface::{
    rect_contains, DockHover, FlowEntrance, LayeredSurface, LiquidDroplet, PressPulse,
    SmoothPointer,
};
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
    Cheatsheet,
    Notes,
    Overview,
    Clipboard,
    Settings,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    General,
    Bar,
    Wm,
}

impl SettingsTab {
    pub fn next(self) -> Self {
        match self {
            Self::General => Self::Bar,
            Self::Bar => Self::Wm,
            Self::Wm => Self::General,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            Self::General => Self::Wm,
            Self::Bar => Self::General,
            Self::Wm => Self::Bar,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SystemTab {
    #[default]
    Performance,
    Gpu,
    Storage,
}

impl SystemTab {
    pub const fn toggle(self) -> Self {
        match self {
            Self::Performance => Self::Gpu,
            Self::Gpu => Self::Storage,
            Self::Storage => Self::Performance,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ControlTab {
    #[default]
    Controls,
    Mixer,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SliderKind {
    Brightness,
    PlaybackVol,
    RecordingVol,
    MediaSeek,
    AppSession(String),
}

#[derive(Clone, Debug)]
pub enum HitAction {
    // WM
    FocusWorkspace(String),
    ToggleTilingDir,
    TogglePause,
    DisableBindingMode(String),
    FocusWindow(String),    // container id
    ToggleBarWindow(isize), // hwnd (bar icon click: restore / focus / minimize)
    PinnedBarApp { pin_idx: usize, hwnd: Option<isize> },
    OverviewWindow { hwnd: isize }, // left-click focus/restore, middle-click close
    OverviewFocusSearch,
    CloseWindow(isize), // hwnd
    // Status tooltips (read-only)
    NetworkInfo,
    BatteryInfo,
    TryModeInfo,
    PrivacyMicInfo,
    PrivacyCamInfo,
    // Custom Bar Pills (B036)
    PomodoroToggle,
    PomodoroReset,
    CustomPillRefresh,
    // Popups
    OpenPopup(PopupKind),
    ClosePopup,
    SetControlTab(ControlTab),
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
    ToggleAppSessionMute(String),
    MixerAppRow(String),
    // Systray
    ToggleTray,
    TrayClick(StableId),
    // Quick Actions
    ToggleBluetooth,
    ToggleCaffeine,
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
    CalSelectDate(i32, u32, u32),
    CalAddNote,
    CalDeleteNote(usize),
    // Wallpapers
    WpFocusSearch,
    WpUpload,
    WpRefresh,
    WpSelectFolder(String),
    WpApply(WallpaperItem),
    WpLoadMore,
    // Palette
    PaletteRun(usize),
    PaletteTogglePin(usize),
    PaletteDeleteClip(usize),
    // Clipboard
    ClipboardCopy(String),
    ClipboardPin(String),
    ClipboardDelete(String),
    ClipboardClearAll,
    // Notes
    ToggleNoteCheck(usize),
    NotesCopy,
    // Quick Settings
    SetSettingsTab(SettingsTab),
    // System
    SetSystemTab(SystemTab),
    ToggleConfigBool(&'static [&'static str], bool),
    SetConfigString(&'static [&'static str], &'static str),
    OpenConfigFile,
    // Switcher
    SwitcherToggleScope,
    SwitcherCloseWindow(isize),
    // Control overlays
    DismissControlMenus,
    ConsumeClick,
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

/// Valid drop target while dragging a bar app icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BarDropTarget {
    Workspace(String),
    Window(isize),
    PinnedSlot(usize),
}

/// Active or pending left-button drag state for a bar app icon.
#[derive(Clone, Debug, PartialEq)]
pub struct BarDragState {
    pub source_hwnd: isize,
    pub source_pin_idx: Option<usize>,
    pub start_pt: (f32, f32),
    pub current_pt: (f32, f32),
    pub active: bool,
    pub target: Option<BarDropTarget>,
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
    // Direct2D bitmap caches MUST be declared before `surface` so Rust drops them first.
    pub(super) tray_bmps: HashMap<String, (u64, ID2D1Bitmap)>,
    pub(super) app_icon_bmps: HashMap<isize, Option<ID2D1Bitmap>>,
    pub(super) app_icon_light: Option<bool>,
    pub(super) pinned_icon_bmps: HashMap<String, Option<ID2D1Bitmap>>,
    pub surface: LayeredSurface,
    pub hits: Vec<HitRect>,
    pub tray_scroll_rect: Option<D2D_RECT_F>,
    pub ws_scroll_rect: Option<D2D_RECT_F>,
    pub win_scroll_rect: Option<D2D_RECT_F>,
    pub vol_scroll_rect: Option<D2D_RECT_F>,
    pub tray_expanded: bool,
    pub tray_scroll_x: f32,
    pub tray_max_scroll_x: f32,
    pub hover_pt: Option<(f32, f32)>,
    pub media_marquee_px: f32,
    pub media_full_w: f32,
    pub media_marquee_overflows: bool,
    pub media_marquee_title: String,
    pub ws_droplet: LiquidDroplet,
    pub hover_droplet: LiquidDroplet,
    pub tray_anim: LiquidDroplet,
    pub hover_island: u8,
    pub hover_vband: (f32, f32),
    pub glass_pointer: SmoothPointer,
    pub press_pulse: PressPulse,
    pub bleed_top: f32,
    pub island_rects: [D2D_RECT_F; 3],
    pub dock_hover: DockHover,
    pub last_glass_light: Option<bool>,
    pub viz_rect: Option<D2D_RECT_F>,
    pub autohide_shown: bool,
    pub autohide_visible: bool,
    pub autohide_progress: f32,
    pub drag: Option<BarDragState>,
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

    pub fn prune_app_icon_bmps(&mut self, valid_hwnds: &[isize]) {
        self.app_icon_bmps.retain(|h, _| valid_hwnds.contains(h));
    }

    pub fn prune_pinned_icon_bmps(&mut self, valid_cmds: &[&str]) {
        self.pinned_icon_bmps
            .retain(|k, _| valid_cmds.iter().any(|c| c == &k.as_str()));
    }

    pub fn autohide_is_animating(&self) -> bool {
        let target = if self.autohide_shown { 1.0 } else { 0.0 };
        (self.autohide_progress - target).abs() > 0.001
    }
}

pub struct PopupState {
    pub kind: Option<PopupKind>,
    pub monitor: Option<MonitorInfo>,
    pub opened_at: Instant,
    pub last_closed: Option<(PopupKind, Instant)>,
    // Direct2D bitmap caches MUST be declared before `surface` so Rust drops them first.
    pub wp_bmps: HashMap<u64, ID2D1Bitmap>,
    pub media_art_bmp: Option<(u64, ID2D1Bitmap)>,
    pub app_icon_bmps: HashMap<isize, Option<ID2D1Bitmap>>,
    pub palette_file_icon_bmps: HashMap<String, Option<ID2D1Bitmap>>,
    pub clip_img_bmps: HashMap<u64, ID2D1Bitmap>,
    pub surface: Option<LayeredSurface>,
    pub hits: Vec<HitRect>,
    pub hover_pt: Option<(f32, f32)>,
    pub glass_pointer: SmoothPointer,
    pub press_pulse: PressPulse,
    pub flow_anim: FlowEntrance,
    pub tab_droplet: LiquidDroplet,
    pub list_droplet: LiquidDroplet,
    pub last_glass_light: Option<bool>,
    // Calendar
    pub cal_year: i32,
    pub cal_month: u32, // 1..=12
    pub cal_selected: (i32, u32, u32),
    pub cal_notes: BTreeMap<String, Vec<String>>,
    pub cal_note_input: String,
    pub cal_note_ime_comp: String,
    pub cal_note_high_surrogate: Option<u16>,
    pub cal_notes_scroll_y: f32,
    pub cal_notes_max_scroll_y: f32,
    // Control
    pub control_tab: ControlTab,
    pub control_scroll_y: f32,
    pub control_max_scroll_y: f32,
    pub mixer_scroll_y: f32,
    pub mixer_max_scroll_y: f32,
    pub selected_out_id: String,
    pub selected_in_id: String,
    pub show_out_menu: bool,
    pub show_in_menu: bool,
    pub confirm_power: Option<(PowerOp, Instant)>,
    pub dragging_slider: Option<(SliderKind, D2D_RECT_F)>,
    pub pending_brightness: Option<(u8, Instant)>,
    // System
    pub sys_tab: SystemTab,
    pub sys_disk_scroll_y: f32,
    pub sys_disk_max_scroll_y: f32,
    pub sys_disk_rect: Option<D2D_RECT_F>,
    pub sys_query: String,
    pub sys_ime_comp: String,
    pub sys_high_surrogate: Option<u16>,
    pub sys_selected_win: Option<usize>,
    pub sys_follow_selected: bool,
    pub sys_scroll_y: f32,
    pub sys_max_scroll_y: f32,
    // Wallpapers
    pub wp_folder: String,
    pub wp_query: String,
    pub wp_ime_comp: String,
    pub wp_search_focused: bool,
    pub wp_limit: usize,
    pub wp_scroll_y: f32,
    pub wp_max_scroll_y: f32,
    pub wp_folder_scroll_x: f32,
    pub wp_folder_max_scroll_x: f32,
    pub wp_folder_strip_rect: Option<D2D_RECT_F>,
    pub wp_high_surrogate: Option<u16>,
    pub wp_selected_idx: Option<usize>,
    pub wp_follow_selected: bool,
    pub wp_active_path: Option<std::path::PathBuf>,
    // Palette
    pub palette_query: String,
    pub palette_ime_comp: String,
    pub palette_entries: Vec<crate::core::palette::PaletteEntry>,
    pub palette_selected: usize,
    pub palette_scroll: usize,
    pub palette_follow_selected: bool,
    pub palette_high_surrogate: Option<u16>,
    pub palette_inspect: Option<crate::wm::win32::WindowInspectInfo>,
    pub palette_confirm: Option<crate::core::palette::PaletteAction>,
    // Switcher
    pub switcher_entries: Vec<crate::core::state::SwitcherEntry>,
    pub switcher_selected: usize,
    pub switcher_scroll: usize,
    pub switcher_follow_selected: bool,
    pub switcher_alt_mode: bool,
    pub switcher_query: String,
    pub switcher_ime_comp: String,
    pub switcher_high_surrogate: Option<u16>,
    pub switcher_workspace_only: bool,
    pub switcher_live_preview_ok: bool,
    pub switcher_focused_ws: Option<String>,
    // Cheatsheet
    pub cheatsheet_query: String,
    pub cheatsheet_ime_comp: String,
    pub cheatsheet_high_surrogate: Option<u16>,
    pub cheatsheet_scroll_y: f32,
    pub cheatsheet_max_scroll_y: f32,
    // Notes
    pub notes_text: String,
    pub notes_ime_comp: String,
    pub notes_high_surrogate: Option<u16>,
    pub notes_scroll_y: f32,
    pub notes_max_scroll_y: f32,
    pub notes_dirty: bool,
    pub notes_saved_ok: Option<bool>,
    pub notes_last_edit: Option<Instant>,
    pub notes_follow_caret: bool,
    pub notes_search_active: bool,
    pub notes_search_query: String,
    pub notes_search_ime_comp: String,
    pub notes_search_high_surrogate: Option<u16>,
    pub notes_match_idx: usize,
    pub notes_follow_match: bool,
    // Overview
    pub overview_query: String,
    pub overview_ime_comp: String,
    pub overview_high_surrogate: Option<u16>,
    pub overview_search_active: bool,
    pub overview_scroll_y: f32,
    pub overview_max_scroll_y: f32,
    pub overview_selected: Option<usize>,
    pub overview_cols: usize,
    pub overview_follow_selected: bool,
    // Clipboard
    pub clip_query: String,
    pub clip_ime_comp: String,
    pub clip_high_surrogate: Option<u16>,
    pub clip_selected: usize,
    pub clip_scroll: usize,
    pub clip_follow_selected: bool,
    pub prev_foreground: Option<isize>,
    // Quick Settings
    pub settings_tab: SettingsTab,
    pub settings_scroll_y: f32,
    pub settings_max_scroll_y: f32,
    pub ime_caret_rect: Option<D2D_RECT_F>,
}

impl Default for PopupState {
    fn default() -> Self {
        let (y, m, d) = local_ymd();
        Self {
            kind: None,
            monitor: None,
            opened_at: Instant::now(),
            last_closed: None,
            surface: None,
            hits: Vec::new(),
            hover_pt: None,
            glass_pointer: SmoothPointer::default(),
            press_pulse: PressPulse::default(),
            flow_anim: FlowEntrance::default(),
            tab_droplet: LiquidDroplet::default(),
            list_droplet: LiquidDroplet::default(),
            last_glass_light: None,
            cal_year: y,
            cal_month: m,
            cal_selected: (y, m, d),
            cal_notes: BTreeMap::new(),
            cal_note_input: String::new(),
            cal_note_ime_comp: String::new(),
            cal_note_high_surrogate: None,
            cal_notes_scroll_y: 0.0,
            cal_notes_max_scroll_y: 0.0,
            control_tab: ControlTab::Controls,
            control_scroll_y: 0.0,
            control_max_scroll_y: 0.0,
            mixer_scroll_y: 0.0,
            mixer_max_scroll_y: 0.0,
            selected_out_id: String::new(),
            selected_in_id: String::new(),
            show_out_menu: false,
            show_in_menu: false,
            confirm_power: None,
            dragging_slider: None,
            pending_brightness: None,
            sys_tab: SystemTab::Performance,
            sys_disk_scroll_y: 0.0,
            sys_disk_max_scroll_y: 0.0,
            sys_disk_rect: None,
            sys_query: String::new(),
            sys_ime_comp: String::new(),
            sys_high_surrogate: None,
            sys_selected_win: None,
            sys_follow_selected: false,
            sys_scroll_y: 0.0,
            sys_max_scroll_y: 0.0,
            wp_folder: "__ALL__".into(),
            wp_query: String::new(),
            wp_ime_comp: String::new(),
            wp_search_focused: false,
            wp_limit: 24,
            wp_scroll_y: 0.0,
            wp_max_scroll_y: 0.0,
            wp_folder_scroll_x: 0.0,
            wp_folder_max_scroll_x: 0.0,
            wp_folder_strip_rect: None,
            wp_bmps: HashMap::new(),
            media_art_bmp: None,
            app_icon_bmps: HashMap::new(),
            palette_file_icon_bmps: HashMap::new(),
            clip_img_bmps: HashMap::new(),
            wp_high_surrogate: None,
            wp_selected_idx: None,
            wp_follow_selected: false,
            wp_active_path: None,
            palette_query: String::new(),
            palette_ime_comp: String::new(),
            palette_entries: Vec::new(),
            palette_selected: 0,
            palette_scroll: 0,
            palette_follow_selected: true,
            palette_high_surrogate: None,
            palette_inspect: None,
            palette_confirm: None,
            switcher_entries: Vec::new(),
            switcher_selected: 0,
            switcher_scroll: 0,
            switcher_follow_selected: true,
            switcher_alt_mode: false,
            switcher_query: String::new(),
            switcher_ime_comp: String::new(),
            switcher_high_surrogate: None,
            switcher_workspace_only: false,
            switcher_live_preview_ok: false,
            switcher_focused_ws: None,
            cheatsheet_query: String::new(),
            cheatsheet_ime_comp: String::new(),
            cheatsheet_high_surrogate: None,
            cheatsheet_scroll_y: 0.0,
            cheatsheet_max_scroll_y: 0.0,
            notes_text: String::new(),
            notes_ime_comp: String::new(),
            notes_high_surrogate: None,
            notes_scroll_y: 0.0,
            notes_max_scroll_y: 0.0,
            notes_dirty: false,
            notes_saved_ok: None,
            notes_last_edit: None,
            notes_follow_caret: false,
            notes_search_active: false,
            notes_search_query: String::new(),
            notes_search_ime_comp: String::new(),
            notes_search_high_surrogate: None,
            notes_match_idx: 0,
            notes_follow_match: false,
            overview_query: String::new(),
            overview_ime_comp: String::new(),
            overview_high_surrogate: None,
            overview_search_active: false,
            overview_scroll_y: 0.0,
            overview_max_scroll_y: 0.0,
            overview_selected: None,
            overview_cols: 1,
            overview_follow_selected: false,
            clip_query: String::new(),
            clip_ime_comp: String::new(),
            clip_high_surrogate: None,
            clip_selected: 0,
            clip_scroll: 0,
            clip_follow_selected: true,
            prev_foreground: None,
            settings_tab: SettingsTab::General,
            settings_scroll_y: 0.0,
            settings_max_scroll_y: 0.0,
            ime_caret_rect: None,
        }
    }
}

impl PopupState {
    pub fn clear_sys_state(&mut self) {
        self.sys_tab = SystemTab::Performance;
        self.sys_disk_scroll_y = 0.0;
        self.sys_disk_max_scroll_y = 0.0;
        self.sys_disk_rect = None;
        self.sys_query.clear();
        self.sys_ime_comp.clear();
        self.sys_high_surrogate = None;
        self.sys_selected_win = None;
        self.sys_follow_selected = false;
        self.sys_scroll_y = 0.0;
        self.sys_max_scroll_y = 0.0;
    }

    pub fn clear_cheatsheet_filter(&mut self) {
        self.cheatsheet_query.clear();
        self.cheatsheet_ime_comp.clear();
        self.cheatsheet_high_surrogate = None;
        self.cheatsheet_scroll_y = 0.0;
        self.cheatsheet_max_scroll_y = 0.0;
    }

    pub fn clear_overview_filter(&mut self) {
        self.overview_query.clear();
        self.overview_ime_comp.clear();
        self.overview_high_surrogate = None;
        self.overview_search_active = false;
        self.overview_scroll_y = 0.0;
        self.overview_max_scroll_y = 0.0;
    }

    pub fn clear_wp_state(&mut self) {
        self.wp_query.clear();
        self.wp_ime_comp.clear();
        self.wp_search_focused = false;
        self.wp_high_surrogate = None;
        self.wp_selected_idx = None;
        self.wp_follow_selected = false;
        self.wp_scroll_y = 0.0;
        self.wp_max_scroll_y = 0.0;
        self.wp_active_path = None;
    }

    pub fn clear_notes_search(&mut self) {
        self.notes_search_active = false;
        self.notes_search_query.clear();
        self.notes_search_ime_comp.clear();
        self.notes_search_high_surrogate = None;
        self.notes_match_idx = 0;
        self.notes_follow_match = false;
    }

    pub fn clear_control_audio_selection(&mut self) {
        self.selected_out_id.clear();
        self.selected_in_id.clear();
    }

    pub fn clear_switcher_state(&mut self) {
        self.switcher_alt_mode = false;
        self.switcher_scroll = 0;
        self.switcher_follow_selected = true;
        self.switcher_query.clear();
        self.switcher_ime_comp.clear();
        self.switcher_high_surrogate = None;
        self.switcher_workspace_only = false;
        self.switcher_live_preview_ok = false;
        self.switcher_focused_ws = None;
        self.switcher_selected = 0;
    }
}

pub struct Services {
    pub state: Arc<AppState>,
    pub wm: WmSender,
    pub audio: AudioSender,
    pub media: MediaSender,
    pub actions: ActionSender,
    pub tray: TraySender,
    pub wallpapers: Arc<WallpaperManager>,
}

pub fn hit_test(hits: &[HitRect], x: f32, y: f32) -> Option<&HitRect> {
    hits.iter().rev().find(|h| rect_contains(h.rect, x, y))
}

#[cfg(test)]
thread_local! {
    static TEST_LOCAL_TIME: std::cell::Cell<Option<windows::Win32::Foundation::SYSTEMTIME>> =
        const { std::cell::Cell::new(None) };
}

#[cfg(test)]
pub(crate) fn with_fixed_local_time<R>(
    st: windows::Win32::Foundation::SYSTEMTIME,
    f: impl FnOnce() -> R,
) -> R {
    struct Guard(Option<windows::Win32::Foundation::SYSTEMTIME>);
    impl Drop for Guard {
        fn drop(&mut self) {
            TEST_LOCAL_TIME.with(|c| c.set(self.0));
        }
    }
    let prev = TEST_LOCAL_TIME.with(|c| c.replace(Some(st)));
    let _guard = Guard(prev);
    f()
}

pub fn local_systemtime() -> windows::Win32::Foundation::SYSTEMTIME {
    #[cfg(test)]
    if let Some(st) = TEST_LOCAL_TIME.with(|c| c.get()) {
        return st;
    }
    unsafe { windows::Win32::System::SystemInformation::GetLocalTime() }
}

pub fn local_ymd() -> (i32, u32, u32) {
    let st = local_systemtime();
    (st.wYear as i32, st.wMonth as u32, st.wDay as u32)
}

pub fn local_minutes() -> u16 {
    let st = local_systemtime();
    st.wHour * 60 + st.wMinute
}
