use std::collections::VecDeque;
use std::sync::Arc;

use systray_util::StableId;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BorderTarget {
    pub hwnd: isize,
    pub rect: [i32; 4], // left, top, right, bottom (DWM extended frame bounds)
    pub dpi: f32,
    pub is_focused: bool,
    pub corner_radius: Option<f32>,
}

#[derive(Clone, Debug, Default)]
pub struct WmWindow {
    pub id: String,
    pub handle: isize,
    pub pid: u32,
    pub title: String,
    pub process_name: String,
    pub has_focus: bool,
    pub is_minimized: bool,
    pub has_notification: bool,
}

#[derive(Clone, Debug, Default)]
pub struct WmWorkspace {
    pub name: String,
    pub display_name: Option<String>,
    pub has_focus: bool,
    pub is_displayed: bool,
    pub has_notification: bool,
    pub windows: Vec<WmWindow>,
    pub layout_mode: String,
    pub monocle_indicator: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct WmMonitor {
    pub id: String,
    pub device_name: String,
    pub x: i32,
    pub y: i32,
    pub has_focus: bool,
    pub workspaces: Vec<WmWorkspace>,
}

#[derive(Clone, Debug, Default)]
pub struct WmState {
    pub connected: bool,
    pub paused: bool,
    pub tiling_direction: String,
    pub binding_modes: Vec<(String, Option<String>)>,
    pub monitors: Vec<WmMonitor>,
    pub prev_workspace: Option<String>,
    /// Window handles, most recently used first.
    pub mru_hwnds: Vec<isize>,
    /// True when the focused monitor shows an empty desk workspace.
    pub on_desk: bool,
    /// Active window marks (`a-z` -> HWND).
    pub marks: std::collections::BTreeMap<char, isize>,
    /// Named scratchpads (`name` -> (HWND, visible)).
    pub named_scratchpads: std::collections::BTreeMap<String, (Option<isize>, bool)>,
    /// Window handles currently pinned across workspaces on their monitor.
    pub sticky_hwnds: std::collections::BTreeSet<isize>,
}

#[derive(Clone, Debug, Default)]
pub struct SwitcherEntry {
    pub hwnd: isize,
    pub win_id: String,
    pub process_name: String,
    pub title: String,
    pub workspace_label: String,
    pub workspace_name: String,
    pub is_displayed: bool,
    pub is_minimized: bool,
    pub is_sticky: bool,
    pub on_focused_monitor: bool,
}

/// Lists every window across all monitors and workspaces (empty desk workspaces are
/// skipped), MRU windows first, then the rest in monitor/workspace order.
pub fn build_switcher_entries(wm: &WmState) -> Vec<SwitcherEntry> {
    let focused_mon_idx = wm
        .monitors
        .iter()
        .position(|m| m.has_focus || m.workspaces.iter().any(|w| w.has_focus));
    let mut all: Vec<SwitcherEntry> = Vec::new();
    for (midx, mon) in wm.monitors.iter().enumerate() {
        let on_focused_monitor = focused_mon_idx == Some(midx);
        for ws in &mon.workspaces {
            let workspace_label = ws.display_name.as_deref().unwrap_or(&ws.name).to_string();
            for w in &ws.windows {
                all.push(SwitcherEntry {
                    hwnd: w.handle,
                    win_id: w.id.clone(),
                    process_name: w.process_name.clone(),
                    title: w.title.clone(),
                    workspace_label: workspace_label.clone(),
                    workspace_name: ws.name.clone(),
                    is_displayed: ws.is_displayed,
                    is_minimized: w.is_minimized,
                    is_sticky: wm.sticky_hwnds.contains(&w.handle),
                    on_focused_monitor,
                });
            }
        }
    }
    let rank = |hwnd: isize| {
        wm.mru_hwnds
            .iter()
            .position(|&h| h == hwnd)
            .unwrap_or(usize::MAX)
    };
    // Stable sort keeps monitor/workspace order for windows outside the MRU list.
    all.sort_by_key(|e| rank(e.hwnd));
    all
}

impl WmState {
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

    pub fn focused_monitor(&self) -> Option<&WmMonitor> {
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

    /// Returns the currently focused managed window handle, falling back to MRU.
    /// Avoids `GetForegroundWindow()` returning `FrostBarPopup` while the palette is open.
    pub fn focused_window_handle(&self) -> Option<isize> {
        for mon in &self.monitors {
            if mon.has_focus {
                for ws in &mon.workspaces {
                    if ws.has_focus {
                        if let Some(w) = ws.windows.iter().find(|w| w.has_focus) {
                            return Some(w.handle);
                        }
                    }
                }
            }
        }
        for mon in &self.monitors {
            for ws in &mon.workspaces {
                if let Some(w) = ws.windows.iter().find(|w| w.has_focus) {
                    return Some(w.handle);
                }
            }
        }
        self.mru_hwnds.first().copied()
    }

    pub fn focused_workspace_name(&self) -> Option<String> {
        let mon = self.focused_monitor()?;
        let ws = mon
            .workspaces
            .iter()
            .find(|w| w.has_focus)
            .or_else(|| mon.workspaces.iter().find(|w| w.is_displayed))?;
        let name = ws.name.trim();
        if name.is_empty() || crate::wm::tree::is_desk_name(name) {
            None
        } else {
            Some(name.to_string())
        }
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DiskInfo {
    pub mount: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GpuInfo {
    pub name: String,
    pub load_pct: u8,
    pub vram_used_bytes: u64,
    pub vram_total_bytes: u64,
    pub temp_c: Option<i16>,
}

#[derive(Clone, Debug, Default)]
pub struct SysInfoState {
    pub cpu_usage: f32,
    pub mem_usage: f32,
    pub mem_used_gb: f32,
    pub mem_total_gb: f32,
    pub history: VecDeque<(u8, u8)>, // (cpu, ram) max 60 samples
    pub gpus: Vec<GpuInfo>,
    pub gpu_history: VecDeque<u8>, // active gpu load % max 60 samples
    pub has_battery: bool,
    pub battery_pct: u8,
    pub is_charging: bool,
    pub battery_secs_left: Option<u32>,
    pub net_kind: NetworkKind,
    pub net_ssid: String,
    pub wifi_signal: u8,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
    pub disks: Vec<DiskInfo>,
    pub mic_in_use: bool,
    pub mic_apps: Vec<String>,
    pub cam_in_use: bool,
    pub cam_apps: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub volume: u8,
    pub is_muted: bool,
    pub is_default: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AppAudioSession {
    pub id: String,
    pub pid: u32,
    pub name: String,
    pub volume: u8,
    pub is_muted: bool,
    pub is_active: bool,
}

/// Returns `true` when `pid` has at least one active, unmuted audio session with non-zero volume.
pub fn window_has_audio(pid: u32, sessions: &[AppAudioSession]) -> bool {
    pid != 0
        && sessions
            .iter()
            .any(|s| s.pid == pid && s.is_active && !s.is_muted && s.volume > 0)
}

#[derive(Clone, Debug, Default)]
pub struct AudioState {
    pub playback: Vec<AudioDevice>,
    pub recording: Vec<AudioDevice>,
    pub default_playback_id: String,
    pub default_recording_id: String,
    pub sessions: Vec<AppAudioSession>,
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
    pub art_bgra: Arc<[u8]>,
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BtDeviceKind {
    Mouse,
    Keyboard,
    Headphones,
    Speaker,
    Gamepad,
    Phone,
    #[default]
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BluetoothDevice {
    pub id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
    pub kind: BtDeviceKind,
}

impl BluetoothDevice {
    pub fn is_low_battery(&self) -> bool {
        self.battery.is_some_and(|b| b <= 15)
    }
}

#[derive(Clone, Debug, Default)]
pub struct ControlState {
    pub brightness: Option<u8>,
    pub dark_mode: bool,
    pub dnd: bool,
    pub bluetooth: Option<bool>,
    pub bt_devices: Vec<BluetoothDevice>,
    pub power_plans: Vec<PowerPlan>,
    pub caffeine: bool,
}

#[derive(Clone, Debug)]
pub struct TrayItem {
    pub id: StableId,
    pub id_key: String,
    pub tooltip: String,
    pub window_handle: Option<isize>,
    pub owner_pid: u32,
    pub image_hash: u64,
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels ready for Direct2D
    pub bgra: Arc<[u8]>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardImage {
    pub hash: u64,
    pub width: u32,
    pub height: u32,
    /// Lossless compressed PNG bytes for compact RAM storage & exact re-copy.
    pub png: Arc<[u8]>,
    /// Premultiplied BGRA thumbnail ready for Direct2D row rendering.
    pub thumb_w: u32,
    pub thumb_h: u32,
    pub thumb_bgra: Arc<[u8]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ClipboardKind {
    #[default]
    Text,
    Files,
    Image,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardEntry {
    pub text: String,
    pub pinned: bool,
    pub kind: ClipboardKind,
    pub image: Option<Arc<ClipboardImage>>,
}

pub fn format_clipboard_image_key(width: u32, height: u32, hash: u64) -> String {
    format!("img:{width}x{height}#{hash:016x}")
}

/// Parses `#RGB`, `#RRGGBB`, `#RRGGBBAA`, `rgb(r,g,b)`, or `rgba(r,g,b,a)` into `(r, g, b)`.
pub fn parse_clipboard_color(raw: &str) -> Option<(u8, u8, u8)> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 40 {
        return None;
    }
    if let Some(hex) = s.strip_prefix('#') {
        let bytes = hex.as_bytes();
        let hex_digit = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            b'A'..=b'F' => Some(b - b'A' + 10),
            _ => None,
        };
        return match bytes.len() {
            3 => {
                let r = hex_digit(bytes[0])?;
                let g = hex_digit(bytes[1])?;
                let b = hex_digit(bytes[2])?;
                Some((r * 17, g * 17, b * 17))
            }
            6 | 8 => {
                if bytes.len() == 8 {
                    let _ = (hex_digit(bytes[6])?, hex_digit(bytes[7])?);
                }
                let r = (hex_digit(bytes[0])? << 4) | hex_digit(bytes[1])?;
                let g = (hex_digit(bytes[2])? << 4) | hex_digit(bytes[3])?;
                let b = (hex_digit(bytes[4])? << 4) | hex_digit(bytes[5])?;
                Some((r, g, b))
            }
            _ => None,
        };
    }
    let lower = s.to_ascii_lowercase();
    let (inner, expect_alpha) = if let Some(rest) = lower.strip_prefix("rgb(") {
        (rest.strip_suffix(')')?, false)
    } else {
        let rest = lower.strip_prefix("rgba(")?;
        (rest.strip_suffix(')')?, true)
    };
    let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
    if (!expect_alpha && parts.len() != 3) || (expect_alpha && parts.len() != 4) {
        return None;
    }
    let r: u8 = parts[0].parse().ok()?;
    let g: u8 = parts[1].parse().ok()?;
    let b: u8 = parts[2].parse().ok()?;
    if expect_alpha {
        let a_str = parts[3].strip_suffix('%').unwrap_or(parts[3]);
        let a: f32 = a_str.parse().ok()?;
        if !a.is_finite() || a < 0.0 {
            return None;
        }
    }
    Some((r, g, b))
}

/// Splits a `ClipboardKind::Files` newline-separated payload into non-empty file paths.
pub fn clipboard_file_paths(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(ToOwned::to_owned)
        .collect()
}

/// Compact display label for a `ClipboardKind::Files` entry (e.g. `report.pdf (+2)`).
pub fn format_clipboard_files_label(text: &str) -> String {
    let paths = clipboard_file_paths(text);
    let Some(first) = paths.first() else {
        return String::new();
    };
    let name = first
        .trim_end_matches(['\\', '/'])
        .rsplit(['\\', '/'])
        .next()
        .filter(|n| !n.is_empty())
        .unwrap_or(first.as_str());
    if paths.len() > 1 {
        format!("{name} (+{})", paths.len() - 1)
    } else {
        name.to_string()
    }
}

#[derive(Clone, Debug)]
pub struct ToastMessage {
    pub text: String,
    pub is_error: bool,
    pub expires_at: std::time::Instant,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PomodoroPhase {
    #[default]
    Idle,
    Work,
    Break,
}

impl PomodoroPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Work => "work",
            Self::Break => "break",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PomodoroState {
    pub phase: PomodoroPhase,
    pub running: bool,
    pub remaining_secs: u32,
    pub completed: u32,
}

impl PomodoroState {
    pub fn toggle(&mut self, work_mins: u32) {
        if self.phase == PomodoroPhase::Idle || self.remaining_secs == 0 {
            self.phase = PomodoroPhase::Work;
            self.remaining_secs = work_mins.clamp(1, 180) * 60;
            self.running = true;
        } else {
            self.running = !self.running;
        }
    }

    pub fn reset(&mut self) {
        self.phase = PomodoroPhase::Idle;
        self.running = false;
        self.remaining_secs = 0;
    }

    /// Advances the countdown by 1 second when running. Returns `Some(new_phase)` on phase switch.
    pub fn tick(&mut self, work_mins: u32, break_mins: u32) -> Option<PomodoroPhase> {
        if !self.running || self.phase == PomodoroPhase::Idle {
            return None;
        }
        if self.remaining_secs > 1 {
            self.remaining_secs -= 1;
            return None;
        }
        match self.phase {
            PomodoroPhase::Work => {
                self.completed = self.completed.saturating_add(1);
                self.phase = PomodoroPhase::Break;
                self.remaining_secs = break_mins.clamp(1, 60) * 60;
                Some(PomodoroPhase::Break)
            }
            PomodoroPhase::Break | PomodoroPhase::Idle => {
                self.phase = PomodoroPhase::Work;
                self.remaining_secs = work_mins.clamp(1, 180) * 60;
                Some(PomodoroPhase::Work)
            }
        }
    }

    pub fn display_label(&self, work_mins: u32) -> String {
        let secs = if self.phase == PomodoroPhase::Idle {
            work_mins.clamp(1, 180) * 60
        } else {
            self.remaining_secs
        };
        format!("{:02}:{:02}", secs / 60, secs % 60)
    }
}

/// Sanitizes custom bar pill text to a single short line (max 32 chars).
pub fn sanitize_custom_pill_text(raw: &str) -> String {
    let line = raw
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let count = line.chars().count();
    if count > 32 {
        let mut s: String = line.chars().take(31).collect();
        s.push('…');
        s
    } else {
        line.to_string()
    }
}
