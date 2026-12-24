use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::sync::RwLock;

use systray_util::StableId;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::config::{BorderConfig, Config};
use crate::i18n::Lang;

pub const WM_APP_DIRTY: u32 = WM_APP + 1;
pub const WM_OPEN_WALLPAPERS: u32 = WM_APP + 2;
pub const WM_TOGGLE_DESKTOP: u32 = WM_APP + 3;
pub const WM_RELOAD_CONFIG: u32 = WM_APP + 4;
pub const WM_OPEN_PALETTE: u32 = WM_APP + 5;
pub const WM_SWITCHER_STEP: u32 = WM_APP + 6;
pub const WM_SWITCHER_COMMIT: u32 = WM_APP + 7;
pub const WM_SWITCHER_CANCEL: u32 = WM_APP + 8;

pub const DIRTY_GLAZEWM: usize = 1 << 0;
pub const DIRTY_SYSINFO: usize = 1 << 1;
pub const DIRTY_AUDIO: usize = 1 << 2;
pub const DIRTY_MEDIA: usize = 1 << 3;
pub const DIRTY_SYSTRAY: usize = 1 << 4;
pub const DIRTY_SYSSTATE: usize = 1 << 5;
pub const DIRTY_WALLPAPERS: usize = 1 << 6;
pub const DIRTY_VIZ: usize = 1 << 7;
pub const DIRTY_TOAST: usize = 1 << 8;
pub const DIRTY_BORDERS: usize = 1 << 9;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BorderTarget {
    pub hwnd: isize,
    pub rect: [i32; 4], // left, top, right, bottom (DWM extended frame bounds)
    pub dpi: f32,
    pub is_focused: bool,
    pub corner_radius: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct GlazeWindow {
    pub id: String,
    pub handle: isize,
    pub title: String,
    pub process_name: String,
    pub has_focus: bool,
    pub is_minimized: bool,
}

#[derive(Clone, Debug, Default)]
pub struct GlazeWorkspace {
    pub name: String,
    pub display_name: Option<String>,
    pub has_focus: bool,
    pub is_displayed: bool,
    pub has_notification: bool,
    pub windows: Vec<GlazeWindow>,
    pub layout_mode: String,
    pub monocle_indicator: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GlazeMonitor {
    pub id: String,
    pub device_name: String,
    pub x: i32,
    pub y: i32,
    pub has_focus: bool,
    pub workspaces: Vec<GlazeWorkspace>,
}

#[derive(Clone, Debug, Default)]
pub struct GlazeState {
    pub connected: bool,
    pub paused: bool,
    pub tiling_direction: String,
    pub binding_modes: Vec<(String, Option<String>)>,
    pub monitors: Vec<GlazeMonitor>,
    pub prev_workspace: Option<String>,
    pub last_focused_ws: Option<String>,
    /// Window handles, most recently used first.
    pub mru_hwnds: Vec<isize>,
    /// True when the focused monitor shows an empty desk workspace.
    pub on_desk: bool,
}

#[derive(Clone, Debug)]
pub struct SwitcherEntry {
    pub hwnd: isize,
    pub win_id: String,
    pub process_name: String,
    pub title: String,
    pub workspace_label: String,
}

/// Lists every window across all monitors and workspaces (empty desk workspaces are
/// skipped), MRU windows first, then the rest in monitor/workspace order.
pub fn build_switcher_entries(glaze: &GlazeState) -> Vec<SwitcherEntry> {
    let mut all: Vec<SwitcherEntry> = Vec::new();
    for mon in &glaze.monitors {
        for ws in &mon.workspaces {
            let workspace_label = ws.display_name.as_deref().unwrap_or(&ws.name).to_string();
            for w in &ws.windows {
                all.push(SwitcherEntry {
                    hwnd: w.handle,
                    win_id: w.id.clone(),
                    process_name: w.process_name.clone(),
                    title: w.title.clone(),
                    workspace_label: workspace_label.clone(),
                });
            }
        }
    }
    let rank = |hwnd: isize| {
        glaze
            .mru_hwnds
            .iter()
            .position(|&h| h == hwnd)
            .unwrap_or(usize::MAX)
    };
    // Stable sort keeps monitor/workspace order for windows outside the MRU list.
    all.sort_by_key(|e| rank(e.hwnd));
    all
}

impl GlazeState {
    pub fn find_monitor_idx(&self, device_name: &str, x: i32, y: i32) -> Option<usize> {
        if !device_name.is_empty() {
            if let Some(i) = self
                .monitors
                .iter()
                .position(|m| m.device_name.eq_ignore_ascii_case(device_name))
            {
                return Some(i);
            }
        }
        self.monitors
            .iter()
            .position(|m| (m.x - x).abs() <= 4 && (m.y - y).abs() <= 4)
    }

    pub fn focused_monitor(&self) -> Option<&GlazeMonitor> {
        self.monitors
            .iter()
            .find(|m| m.has_focus || m.workspaces.iter().any(|w| w.has_focus))
    }

    pub fn total_windows(&self) -> usize {
        self.monitors
            .iter()
            .flat_map(|m| &m.workspaces)
            .map(|w| w.windows.len())
            .sum()
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NetworkKind {
    #[default]
    Offline,
    Ethernet,
    Vpn,
    Wifi,
}

#[derive(Clone, Debug, Default)]
pub struct SysInfoState {
    pub cpu_usage: f32,
    pub mem_usage: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub history: VecDeque<(u8, u8)>, // (cpu, ram) max 60 samples
    pub has_battery: bool,
    pub battery_pct: u8,
    pub is_charging: bool,
    pub net_kind: NetworkKind,
    pub net_ssid: String,
    pub wifi_signal: u8,
}

#[derive(Clone, Debug, Default)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub volume: u8,
    pub is_muted: bool,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default)]
pub struct AudioState {
    pub playback: Vec<AudioDevice>,
    pub recording: Vec<AudioDevice>,
    pub default_playback_id: String,
    pub default_recording_id: String,
}

impl AudioState {
    pub fn default_playback(&self) -> Option<&AudioDevice> {
        self.playback
            .iter()
            .find(|d| d.is_default || d.id == self.default_playback_id)
            .or_else(|| self.playback.first())
    }

    pub fn default_recording(&self) -> Option<&AudioDevice> {
        self.recording
            .iter()
            .find(|d| d.is_default || d.id == self.default_recording_id)
            .or_else(|| self.recording.first())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MediaRepeatMode {
    #[default]
    Off,
    Track,
    List,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MediaSessionSummary {
    pub id: String,
    pub label: String,
    pub title: String,
    pub is_playing: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MediaState {
    pub title: String,
    pub artist: String,
    pub is_playing: bool,
    pub can_prev: bool,
    pub can_next: bool,
    pub album: String,
    pub source_app: String,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub can_seek: bool,
    pub shuffle: Option<bool>,
    pub repeat: Option<MediaRepeatMode>,
    pub art_hash: u64,
    pub art_w: u32,
    pub art_h: u32,
    pub art_bgra: Vec<u8>,
    pub active_session_id: String,
    pub sessions: Vec<MediaSessionSummary>,
}

impl MediaState {
    pub fn display_label(&self) -> String {
        if !self.artist.is_empty() && !self.title.is_empty() {
            format!("{} – {}", self.artist, self.title)
        } else {
            self.title.clone()
        }
    }

    pub fn format_time_ms(ms: u64) -> String {
        let total_secs = ms / 1000;
        let hours = total_secs / 3600;
        let minutes = (total_secs % 3600) / 60;
        let seconds = total_secs % 60;
        if hours > 0 {
            format!("{hours}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes:02}:{seconds:02}")
        }
    }
}

#[derive(Clone, Debug)]
pub struct PowerPlan {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

#[derive(Clone, Debug, Default)]
pub struct ControlState {
    pub brightness: Option<u8>,
    pub dark_mode: bool,
    pub dnd: bool,
    pub bluetooth: Option<bool>,
    pub power_plans: Vec<PowerPlan>,
}

#[derive(Clone, Debug)]
pub struct TrayItem {
    pub id: StableId,
    pub id_key: String,
    pub tooltip: String,
    pub window_handle: Option<isize>,
    pub image_hash: u64,
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels ready for Direct2D
    pub bgra: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub expires_at: std::time::Instant,
}

pub struct AppState {
    pub config: RwLock<Config>,
    lang: AtomicU8, // 0 = En, 1 = Vi
    pub ipc_hwnd: AtomicU64,
    pub pending_dirty: AtomicUsize,
    pub viz_bars: AtomicU64, // 8 bytes, each 0..=9
    pub glaze: RwLock<GlazeState>,
    pub sysinfo: RwLock<SysInfoState>,
    pub audio: RwLock<AudioState>,
    pub media: RwLock<MediaState>,
    pub control: RwLock<ControlState>,
    pub tray: RwLock<Vec<TrayItem>>,
    pub toast: RwLock<Option<ToastMessage>>,
    pub borders: RwLock<Vec<BorderTarget>>,
    pub live_borders_cfg: RwLock<BorderConfig>,
}

impl AppState {
    pub fn new(config: Config) -> Self {
        let lang_code = if config.lang() == Lang::Vi { 1 } else { 0 };
        let borders_cfg = config.borders.clone();
        Self {
            config: RwLock::new(config),
            lang: AtomicU8::new(lang_code),
            ipc_hwnd: AtomicU64::new(0),
            pending_dirty: AtomicUsize::new(0),
            viz_bars: AtomicU64::new(0),
            glaze: RwLock::new(GlazeState {
                tiling_direction: "horizontal".into(),
                ..Default::default()
            }),
            sysinfo: RwLock::new(SysInfoState::default()),
            audio: RwLock::new(AudioState::default()),
            media: RwLock::new(MediaState::default()),
            control: RwLock::new(ControlState {
                dark_mode: true,
                ..Default::default()
            }),
            tray: RwLock::new(Vec::new()),
            toast: RwLock::new(None),
            borders: RwLock::new(Vec::new()),
            live_borders_cfg: RwLock::new(borders_cfg),
        }
    }

    pub fn lang(&self) -> Lang {
        if self.lang.load(Ordering::Relaxed) == 1 {
            Lang::Vi
        } else {
            Lang::En
        }
    }

    pub fn set_lang(&self, lang: Lang) {
        self.lang
            .store(if lang == Lang::Vi { 1 } else { 0 }, Ordering::Relaxed);
    }

    pub fn config_snapshot(&self) -> Config {
        self.config.read().map(|c| c.clone()).unwrap_or_default()
    }

    pub fn bar_metrics(&self) -> (i32, i32) {
        self.config
            .read()
            .map(|c| (c.bar_height, c.bar_offset_y))
            .unwrap_or((32, 6))
    }

    pub fn hide_taskbar(&self) -> bool {
        self.config.read().map(|c| c.hide_taskbar).unwrap_or(true)
    }

    pub fn update_config(&self, cfg: Config) {
        let lang = cfg.lang();
        let borders = cfg.borders.clone();
        if let Ok(mut g) = self.config.write() {
            *g = cfg;
        }
        if let Ok(mut b) = self.live_borders_cfg.write() {
            *b = borders;
        }
        self.set_lang(lang);
    }

    pub fn set_ipc_hwnd(&self, hwnd: HWND) {
        self.ipc_hwnd
            .store(hwnd.0 as usize as u64, Ordering::Release);
        if self.pending_dirty.load(Ordering::Acquire) != 0 && !hwnd.0.is_null() {
            unsafe {
                let _ = PostMessageW(hwnd, WM_APP_DIRTY, WPARAM(0), LPARAM(0));
            }
        }
    }

    pub fn notify(&self, flag: usize) {
        let prev = self.pending_dirty.fetch_or(flag, Ordering::AcqRel);
        if prev == 0 {
            let raw = self.ipc_hwnd.load(Ordering::Acquire) as usize;
            if raw != 0 {
                unsafe {
                    let _ = PostMessageW(HWND(raw as _), WM_APP_DIRTY, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    pub fn take_dirty(&self) -> usize {
        self.pending_dirty.swap(0, Ordering::AcqRel)
    }

    pub fn set_viz_bars(&self, bars: [u8; 8]) {
        let packed = u64::from_le_bytes(bars);
        self.viz_bars.store(packed, Ordering::Relaxed);
    }

    pub fn get_viz_bars(&self) -> [u8; 8] {
        self.viz_bars.load(Ordering::Relaxed).to_le_bytes()
    }

    pub fn set_toast(&self, text: impl Into<String>, is_error: bool, ms: u64) {
        if let Ok(mut guard) = self.toast.write() {
            *guard = Some(ToastMessage {
                text: text.into(),
                is_error,
                expires_at: std::time::Instant::now() + std::time::Duration::from_millis(ms),
            });
        }
        self.notify(DIRTY_TOAST);
    }
}

#[cfg(test)]
mod tests {
    use super::MediaState;

    #[test]
    fn display_label_uses_artist_and_title_when_both_present() {
        let media = MediaState {
            artist: "M83".into(),
            title: "Midnight City".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "M83 – Midnight City");
    }

    #[test]
    fn display_label_falls_back_to_title() {
        let media = MediaState {
            title: "Midnight City".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "Midnight City");

        let media = MediaState {
            artist: "M83".into(),
            ..Default::default()
        };
        assert_eq!(media.display_label(), "");
    }

    #[test]
    fn format_time_ms_formats_minutes_and_hours() {
        assert_eq!(MediaState::format_time_ms(0), "00:00");
        assert_eq!(MediaState::format_time_ms(59_000), "00:59");
        assert_eq!(MediaState::format_time_ms(65_000), "01:05");
        assert_eq!(MediaState::format_time_ms(3_723_000), "1:02:03");
    }
}
