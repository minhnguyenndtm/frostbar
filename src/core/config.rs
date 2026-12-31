use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::core::i18n::Lang;
use crate::core::theme;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WmConfig {
    pub inner_gap: i32,
    /// Expand a solo (or monocle) workspace tiled area to monitor left/right/bottom edges.
    pub smart_gaps: bool,
    /// Hide window borders when the workspace is solo (or monocle); floating windows keep borders.
    pub smart_borders: bool,
    #[serde(default = "default_resize_step")]
    pub resize_step: f32,
    pub outer_top: i32,
    pub outer_right: i32,
    pub outer_bottom: i32,
    pub outer_left: i32,
    pub scale_with_dpi: bool,
    pub cursor_jump: bool,
    #[serde(default = "default_true")]
    pub follow_on_move: bool,
    /// Focus managed windows under the cursor after a short debounce (opt-in).
    pub focus_follows_mouse: bool,
    /// Hold Alt + left-drag to move (auto-floating tiled windows) or right-drag to resize floating windows (opt-in).
    pub alt_drag_windows: bool,
    /// Use FrostBar's live-preview Alt+Tab switcher on all workspaces, not only `0 Desk` (opt-in).
    pub workspace_alt_tab: bool,
    /// Derived from `Config::bar_position == "bottom"` (not persisted in `config.json`).
    #[serde(skip)]
    pub bar_at_bottom: bool,
    pub workspaces: Vec<String>,
    /// Optional pin map: workspace name -> `"primary" | "secondary" | "0" | "DISPLAY2" | "\\\\.\\DISPLAY2"`.
    pub workspace_monitors: std::collections::BTreeMap<String, String>,
    /// Optional display labels: workspace name -> label.
    pub workspace_names: std::collections::HashMap<String, String>,
    /// Ordered layout names used by `cycle-layout` (defaults to `bsp`, `master`, `grid`, `monocle`).
    pub layout_cycle: Vec<String>,
    pub terminal: String,
    pub extra_ignore_processes: Vec<String>,
    pub extra_floating_processes: Vec<String>,
    /// Optional hotkey overrides: combo (e.g. `"alt+shift+x"`) -> command string (or `""` to unbind).
    pub keybindings: std::collections::BTreeMap<String, String>,
    /// Declarative window rules, evaluated in order (first match wins).
    pub rules: Vec<WindowRule>,
    /// Named scratchpad slots: slot name -> launch/match/geometry config.
    pub scratchpads: std::collections::BTreeMap<String, ScratchpadConfig>,
    /// Opt-in workspace startup app profiles launched at WM startup or via `launch-startup`.
    pub startup_apps: Vec<StartupAppConfig>,
}

impl Default for WmConfig {
    fn default() -> Self {
        Self {
            inner_gap: 8,
            smart_gaps: false,
            smart_borders: false,
            resize_step: 5.0,
            outer_top: 46,
            outer_right: 8,
            outer_bottom: 8,
            outer_left: 8,
            scale_with_dpi: true,
            cursor_jump: true,
            follow_on_move: true,
            focus_follows_mouse: false,
            alt_drag_windows: false,
            workspace_alt_tab: false,
            bar_at_bottom: false,
            workspaces: (1..=6).map(|i| i.to_string()).collect(),
            workspace_monitors: std::collections::BTreeMap::new(),
            workspace_names: std::collections::HashMap::new(),
            layout_cycle: crate::wm::tree::DEFAULT_LAYOUT_CYCLE
                .iter()
                .map(|s| (*s).to_string())
                .collect(),
            terminal: "wt".into(),
            extra_ignore_processes: Vec::new(),
            extra_floating_processes: Vec::new(),
            keybindings: std::collections::BTreeMap::new(),
            rules: Vec::new(),
            scratchpads: std::collections::BTreeMap::new(),
            startup_apps: Vec::new(),
        }
    }
}

impl WmConfig {
    pub fn normalize(&mut self) {
        self.inner_gap = self.inner_gap.clamp(0, 64);
        if !self.resize_step.is_finite() {
            self.resize_step = 5.0;
        }
        self.resize_step = self.resize_step.clamp(1.0, 25.0);
        self.outer_top = self.outer_top.clamp(0, 128);
        self.outer_right = self.outer_right.clamp(0, 128);
        self.outer_bottom = self.outer_bottom.clamp(0, 128);
        self.outer_left = self.outer_left.clamp(0, 128);
        let mut seen_ws = std::collections::HashSet::new();
        self.workspaces = std::mem::take(&mut self.workspaces)
            .into_iter()
            .filter_map(|w| {
                let tw = w.trim();
                if tw.is_empty()
                    || crate::wm::tree::is_desk_name(tw)
                    || !seen_ws.insert(tw.to_string())
                {
                    None
                } else {
                    Some(tw.to_string())
                }
            })
            .collect();
        if self.workspaces.is_empty() {
            self.workspaces = (1..=6).map(|i| i.to_string()).collect();
        }
        let cleaned: std::collections::BTreeMap<String, String> = self
            .workspace_monitors
            .iter()
            .filter_map(|(k, v)| {
                let tk = k.trim();
                let tv = v.trim();
                if tk.is_empty() || tv.is_empty() || crate::wm::tree::is_desk_name(tk) {
                    None
                } else {
                    Some((tk.to_string(), tv.to_string()))
                }
            })
            .collect();
        self.workspace_monitors = cleaned;
        let cleaned_names: std::collections::HashMap<String, String> = self
            .workspace_names
            .iter()
            .filter_map(|(k, v)| {
                let tk = k.trim();
                let label: String = v.trim().chars().take(24).collect();
                if tk.is_empty() || label.is_empty() || tk == "0" || tk.starts_with("0-") {
                    None
                } else {
                    Some((tk.to_string(), label))
                }
            })
            .collect();
        self.workspace_names = cleaned_names;
        for ws in self.workspace_monitors.keys() {
            if !self.workspaces.iter().any(|w| w == ws) {
                self.workspaces.push(ws.clone());
            }
        }
        let mut normalized_cycle: Vec<String> = Vec::new();
        for name in &self.layout_cycle {
            let trimmed = name.trim().to_ascii_lowercase();
            if crate::wm::tree::LayoutMode::from_name(&trimmed).is_some()
                && !normalized_cycle.iter().any(|existing| existing == &trimmed)
            {
                normalized_cycle.push(trimmed);
            }
        }
        if normalized_cycle.is_empty() {
            normalized_cycle = crate::wm::tree::DEFAULT_LAYOUT_CYCLE
                .iter()
                .map(|s| (*s).to_string())
                .collect();
        }
        self.layout_cycle = normalized_cycle;
        if self.terminal.trim().is_empty() {
            self.terminal = "wt".into();
        }
        self.rules = std::mem::take(&mut self.rules)
            .into_iter()
            .filter_map(|mut rule| {
                rule.process = trim_non_empty(rule.process);
                rule.class = trim_non_empty(rule.class);
                rule.title = trim_non_empty(rule.title);
                rule.action = trim_non_empty(rule.action);
                rule.workspace = trim_non_empty(rule.workspace);
                rule.width = rule.width.map(|w| w.clamp(120, 7680));
                rule.height = rule.height.map(|h| h.clamp(80, 4320));
                let has_match =
                    rule.process.is_some() || rule.class.is_some() || rule.title.is_some();
                has_match.then_some(rule)
            })
            .collect();
        // Preserve empty values so users can explicitly unbind default combos.
        self.keybindings = self
            .keybindings
            .iter()
            .filter_map(|(k, v)| {
                let tk = k.trim().to_ascii_lowercase();
                if tk.is_empty() {
                    None
                } else {
                    Some((tk, v.trim().to_string()))
                }
            })
            .collect();
        self.scratchpads = std::mem::take(&mut self.scratchpads)
            .into_iter()
            .filter_map(|(name, mut sp)| {
                let key = name.trim().to_string();
                sp.command = sp.command.trim().to_string();
                sp.process = sp.process.trim().to_string();
                sp.class = trim_non_empty(sp.class);
                sp.title = trim_non_empty(sp.title);
                sp.width = sp.width.map(|w| w.clamp(240, 3840));
                sp.height = sp.height.map(|h| h.clamp(180, 2160));
                let has_target = !sp.command.is_empty()
                    || !sp.process.is_empty()
                    || sp.class.is_some()
                    || sp.title.is_some();
                (!key.is_empty() && has_target).then_some((key, sp))
            })
            .collect();
        self.startup_apps = std::mem::take(&mut self.startup_apps)
            .into_iter()
            .filter_map(|mut entry| {
                entry.command = entry.command.trim().to_string();
                entry.process = trim_non_empty(entry.process);
                entry.workspace = entry.workspace.trim().to_string();
                let valid = !entry.command.is_empty()
                    && !entry.workspace.is_empty()
                    && !crate::wm::tree::is_desk_name(&entry.workspace);
                valid.then_some(entry)
            })
            .take(MAX_STARTUP_APPS)
            .collect();
    }
}

/// Maximum number of pinned apps retained on the bar after normalization.
pub const MAX_PINNED_APPS: usize = 16;

/// Configuration for a pinned application icon on the left bar island (`pinned_apps`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinnedAppConfig {
    pub process: String,
    pub command: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub label: String,
}

/// Strips a trailing ASCII `.exe` suffix (case-insensitive) without unsafe UTF-8 byte indexing.
pub fn strip_exe_suffix(s: &str) -> &str {
    let b = s.as_bytes();
    if b.len() >= 4 && b[b.len() - 4..].eq_ignore_ascii_case(b".exe") {
        &s[..b.len() - 4]
    } else {
        s
    }
}

/// Normalizes a process name or path to a lowercase stem without trailing `.exe`.
pub fn normalize_process_stem(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches('"').trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let name = trimmed.rsplit(['\\', '/']).next().unwrap_or(trimmed).trim();
    strip_exe_suffix(name).trim().to_lowercase()
}

/// Case-insensitive comparison of two process names/paths ignoring trailing `.exe`.
pub fn process_stem_eq(a: &str, b: &str) -> bool {
    let sa = normalize_process_stem(a);
    !sa.is_empty() && sa == normalize_process_stem(b)
}

/// Maximum number of configured startup app profiles retained after normalization.
pub const MAX_STARTUP_APPS: usize = 32;

/// Configuration for a workspace startup app profile (`wm.startup_apps`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupAppConfig {
    pub command: String,
    pub process: Option<String>,
    pub workspace: String,
    #[serde(default = "default_true")]
    pub launch_on_startup: bool,
}

impl Default for StartupAppConfig {
    fn default() -> Self {
        Self {
            command: String::new(),
            process: None,
            workspace: String::new(),
            launch_on_startup: true,
        }
    }
}

/// Configuration for a named scratchpad slot (`wm.scratchpads.<name>`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScratchpadConfig {
    pub command: String,
    pub process: String,
    pub class: Option<String>,
    pub title: Option<String>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

/// Declarative window rule. Every non-empty `process` / `class` / `title` field must match (AND).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct WindowRule {
    pub process: Option<String>,
    pub class: Option<String>,
    pub title: Option<String>,
    /// `"ignore" | "floating" | "tiling" | "fullscreen"`.
    pub action: Option<String>,
    pub workspace: Option<String>,
    pub centered: Option<bool>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub border: Option<bool>,
    pub sticky: Option<bool>,
}

fn default_resize_step() -> f32 {
    5.0
}

fn default_true() -> bool {
    true
}

fn default_bar_middle_click() -> String {
    "close".into()
}

fn default_bar_autohide_mode() -> String {
    "always".into()
}

fn default_schedule_mode() -> String {
    "hours".into()
}

fn trim_non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

pub fn default_palette_search_url() -> String {
    "https://www.google.com/search?q={query}".into()
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteSnippet {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteBookmark {
    pub name: String,
    pub url: String,
    pub keyword: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteCustomCommand {
    pub name: String,
    pub command: String,
    pub subtitle: String,
    pub admin: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteConfig {
    #[serde(default = "default_palette_search_url")]
    pub search_url: String,
    pub snippets: Vec<PaletteSnippet>,
    pub bookmarks: Vec<PaletteBookmark>,
    pub aliases: std::collections::BTreeMap<String, String>,
    pub custom_commands: Vec<PaletteCustomCommand>,
}

impl Default for PaletteConfig {
    fn default() -> Self {
        Self {
            search_url: default_palette_search_url(),
            snippets: Vec::new(),
            bookmarks: Vec::new(),
            aliases: std::collections::BTreeMap::new(),
            custom_commands: Vec::new(),
        }
    }
}

impl PaletteConfig {
    pub fn normalize(&mut self) {
        let su = self.search_url.trim();
        let valid_scheme = su.starts_with("http://") || su.starts_with("https://");
        if su.is_empty() || !valid_scheme || !su.contains("{query}") {
            self.search_url = default_palette_search_url();
        } else {
            self.search_url = su.to_string();
        }
        self.snippets = std::mem::take(&mut self.snippets)
            .into_iter()
            .filter_map(|mut s| {
                s.name = s.name.trim().to_string();
                s.text = s.text.trim().to_string();
                (!s.name.is_empty() && !s.text.is_empty()).then_some(s)
            })
            .collect();
        self.bookmarks = std::mem::take(&mut self.bookmarks)
            .into_iter()
            .filter_map(|mut b| {
                b.name = b.name.trim().to_string();
                b.url = b.url.trim().to_string();
                b.keyword = b.keyword.trim().to_lowercase();
                (!b.name.is_empty() && !b.url.is_empty()).then_some(b)
            })
            .collect();
        self.aliases = std::mem::take(&mut self.aliases)
            .into_iter()
            .filter_map(|(k, v)| {
                let key = k.trim().to_lowercase();
                let val = v.trim().to_string();
                (!key.is_empty() && !val.is_empty()).then_some((key, val))
            })
            .collect();
        self.custom_commands = std::mem::take(&mut self.custom_commands)
            .into_iter()
            .filter_map(|mut c| {
                c.name = c.name.trim().to_string();
                c.command = c.command.trim().to_string();
                c.subtitle = c.subtitle.trim().to_string();
                (!c.name.is_empty() && !c.command.is_empty()).then_some(c)
            })
            .collect();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BorderConfig {
    pub enabled: Option<bool>,
    pub auto_sync_theme: bool,
    pub width: i32,
    pub offset: i32,
    pub radius: String,
    pub active_colors: Vec<String>,
    pub active_angle_deg: f32,
    pub inactive_color: String,
    pub show_inactive: bool,
}

impl Default for BorderConfig {
    fn default() -> Self {
        Self {
            enabled: None,
            auto_sync_theme: false,
            width: 2,
            offset: -1,
            radius: "auto".into(),
            active_colors: vec!["#7DCFFF".into(), "#38BDF8".into(), "#818CF8".into()],
            active_angle_deg: 45.0,
            inactive_color: "#1E293B88".into(),
            show_inactive: true,
        }
    }
}

impl BorderConfig {
    pub fn normalize(&mut self) {
        self.width = self.width.clamp(1, 12);
        self.offset = self.offset.clamp(-16, 16);
        if self.radius.trim().is_empty() {
            self.radius = "auto".into();
        }
        if self.active_colors.is_empty() {
            self.active_colors = vec!["#7DCFFF".into(), "#38BDF8".into(), "#818CF8".into()];
        }
        if self.inactive_color.trim().is_empty() {
            self.inactive_color = "#1E293B88".into();
        }
        if !self.active_angle_deg.is_finite() {
            self.active_angle_deg = 45.0;
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarModulesConfig {
    pub workspaces: bool,
    pub tiling_dir: bool,
    pub window_icons: bool,
    pub clock: bool,
    pub visualizer: bool,
    pub media: bool,
    pub volume: bool,
    pub network: bool,
    pub cpu: bool,
    pub ram: bool,
    #[serde(default)]
    pub gpu: bool,
    pub battery: bool,
    #[serde(default)]
    pub bluetooth_battery: bool,
    pub tray: bool,
    pub quick_actions: bool,
}

impl Default for BarModulesConfig {
    fn default() -> Self {
        Self {
            workspaces: true,
            tiling_dir: true,
            window_icons: true,
            clock: true,
            visualizer: true,
            media: true,
            volume: true,
            network: true,
            cpu: true,
            ram: true,
            gpu: false,
            battery: true,
            bluetooth_battery: false,
            tray: true,
            quick_actions: true,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OsdConfig {
    pub enabled: bool,
    /// `"bottom_center"` (default) or `"top_center"`.
    pub position: String,
    /// Auto-hide duration in milliseconds (clamped `500..=5000`).
    pub duration_ms: u64,
}

impl Default for OsdConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: "bottom_center".into(),
            duration_ms: 1500,
        }
    }
}

impl OsdConfig {
    pub fn normalize(&mut self) {
        let pos = self.position.trim().to_ascii_lowercase();
        self.position = if pos == "top_center" {
            "top_center".into()
        } else {
            "bottom_center".into()
        };
        self.duration_ms = self.duration_ms.clamp(500, 5000);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleSlot {
    Day,
    Night,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ThemeScheduleConfig {
    pub enabled: bool,
    /// `"hours"` (day_start/night_start) or `"windows"` (follow AppsUseLightTheme).
    #[serde(default = "default_schedule_mode")]
    pub mode: String,
    pub day_start: String,
    pub night_start: String,
    pub day_theme: String,
    pub day_appearance: String,
    pub night_theme: String,
    pub night_appearance: String,
}

impl Default for ThemeScheduleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            mode: "hours".into(),
            day_start: "06:30".into(),
            night_start: "18:30".into(),
            day_theme: "liquid-glass".into(),
            day_appearance: "light".into(),
            night_theme: "liquid-glass".into(),
            night_appearance: "dark".into(),
        }
    }
}

/// Opt-in runtime context overrides (never written back into `config.json`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContextRulesConfig {
    /// On battery or Battery Saver: calm non-essential UI animations.
    pub battery_calm: bool,
    /// During fullscreen / presentation mode: pause visualizer and wallpaper slideshow.
    pub pause_on_fullscreen: bool,
}

/// Maps Windows `AppsUseLightTheme` (`true` = Light, `false` = Dark) to schedule slot.
pub const fn resolve_windows_theme_slot(apps_use_light_theme: bool) -> ScheduleSlot {
    if apps_use_light_theme {
        ScheduleSlot::Day
    } else {
        ScheduleSlot::Night
    }
}

/// Reads `HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize\AppsUseLightTheme`.
pub fn read_windows_apps_light_theme() -> Option<bool> {
    use windows::core::PCWSTR;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ, REG_DWORD,
        REG_VALUE_TYPE,
    };
    let subkey: Vec<u16> = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let name: Vec<u16> = "AppsUseLightTheme".encode_utf16().chain(Some(0)).collect();
    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return None;
    }
    let mut kind = REG_VALUE_TYPE::default();
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if status.is_ok() && kind == REG_DWORD && size == 4 {
        Some(val != 0)
    } else {
        None
    }
}

/// Parses `"HH:MM"` (24-hour clock) into minutes since midnight (`0..=1439`).
pub fn parse_hhmm(raw: &str) -> Option<u16> {
    let s = raw.trim();
    let (h_str, m_str) = s.split_once(':')?;
    if !(1..=2).contains(&h_str.len())
        || m_str.len() != 2
        || !h_str.bytes().all(|b| b.is_ascii_digit())
        || !m_str.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let h: u16 = h_str.parse().ok()?;
    let m: u16 = m_str.parse().ok()?;
    if h >= 24 || m >= 60 {
        return None;
    }
    Some(h * 60 + m)
}

/// Resolves whether `now_mins` falls in the `Day` or `Night` window.
/// Supports wrap-around schedules where `night_start < day_start`.
pub fn resolve_schedule_slot(now_mins: u16, day_start: u16, night_start: u16) -> ScheduleSlot {
    let now = now_mins % 1440;
    let day = day_start % 1440;
    let night = night_start % 1440;
    if day == night {
        return ScheduleSlot::Day;
    }
    if day < night {
        if now >= day && now < night {
            ScheduleSlot::Day
        } else {
            ScheduleSlot::Night
        }
    } else if now >= night && now < day {
        ScheduleSlot::Night
    } else {
        ScheduleSlot::Day
    }
}

impl ThemeScheduleConfig {
    pub fn normalize(&mut self) {
        self.mode = if self.mode.trim().eq_ignore_ascii_case("windows") {
            "windows".into()
        } else {
            "hours".into()
        };
        self.day_start = match parse_hhmm(&self.day_start) {
            Some(m) => format!("{:02}:{:02}", m / 60, m % 60),
            None => "06:30".into(),
        };
        self.night_start = match parse_hhmm(&self.night_start) {
            Some(m) => format!("{:02}:{:02}", m / 60, m % 60),
            None => "18:30".into(),
        };
        self.day_theme = theme::ThemePreset::parse(&self.day_theme)
            .as_str()
            .to_string();
        self.day_appearance = theme::GlassAppearance::parse(&self.day_appearance)
            .as_str()
            .to_string();
        self.night_theme = theme::ThemePreset::parse(&self.night_theme)
            .as_str()
            .to_string();
        self.night_appearance = theme::GlassAppearance::parse(&self.night_appearance)
            .as_str()
            .to_string();
    }

    pub fn is_windows_mode(&self) -> bool {
        self.mode.eq_ignore_ascii_case("windows")
    }

    pub fn effective_slot(
        &self,
        now_mins: u16,
        windows_light: Option<bool>,
    ) -> Option<ScheduleSlot> {
        if !self.enabled {
            return None;
        }
        if self.is_windows_mode() {
            windows_light.map(resolve_windows_theme_slot)
        } else {
            self.current_slot(now_mins)
        }
    }

    pub fn current_slot(&self, now_mins: u16) -> Option<ScheduleSlot> {
        if !self.enabled {
            return None;
        }
        let day = parse_hhmm(&self.day_start).unwrap_or(6 * 60 + 30);
        let night = parse_hhmm(&self.night_start).unwrap_or(18 * 60 + 30);
        Some(resolve_schedule_slot(now_mins, day, night))
    }

    pub fn slot_target(&self, slot: ScheduleSlot) -> (&str, &str) {
        match slot {
            ScheduleSlot::Day => (&self.day_theme, &self.day_appearance),
            ScheduleSlot::Night => (&self.night_theme, &self.night_appearance),
        }
    }
}

/// Opt-in Pomodoro focus timer pill (`pomodoro`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PomodoroConfig {
    pub enabled: bool,
    pub work_mins: u32,
    pub break_mins: u32,
}

impl Default for PomodoroConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            work_mins: 25,
            break_mins: 5,
        }
    }
}

impl PomodoroConfig {
    pub fn normalize(&mut self) {
        self.work_mins = self.work_mins.clamp(1, 180);
        self.break_mins = self.break_mins.clamp(1, 60);
    }
}

/// Opt-in single custom info pill on the center bar (`custom_pill`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomPillConfig {
    pub enabled: bool,
    pub label: String,
    pub file_path: String,
    pub command: String,
    pub interval_secs: u64,
}

impl Default for CustomPillConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            label: String::new(),
            file_path: String::new(),
            command: String::new(),
            interval_secs: 30,
        }
    }
}

impl CustomPillConfig {
    pub fn normalize(&mut self) {
        self.label = self.label.trim().chars().take(16).collect();
        self.file_path = self.file_path.trim().to_string();
        self.command = self.command.trim().to_string();
        self.interval_secs = self.interval_secs.clamp(5, 3600);
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: String,
    pub theme: String,
    pub glass_variant: String,
    pub glass_appearance: String,
    pub theme_schedule: ThemeScheduleConfig,
    pub context_rules: ContextRulesConfig,
    pub font_family: String,
    pub wallpaper_dir: String,
    pub wallpaper_slideshow_mins: u32,
    pub wallpaper_slideshow_shuffle: bool,
    /// Opt-in in-memory clipboard history tracking via `WM_CLIPBOARDUPDATE` (never persisted to disk).
    pub clipboard_history: bool,
    /// Maximum unpinned clipboard entries kept in memory (clamped `5..=50`).
    pub clipboard_history_limit: usize,
    /// Opt-in: intercept `Win+V` to open FrostBar's Clipboard History popup.
    #[serde(default)]
    pub clipboard_win_v: bool,
    pub hide_taskbar: bool,
    pub bar_autohide: bool,
    /// Auto-hide strategy when `bar_autohide` is enabled (`"always"` | `"dodge"`).
    #[serde(default = "default_bar_autohide_mode")]
    pub bar_autohide_mode: String,
    pub bar_position: String,
    pub bar_height: i32,
    pub bar_offset_y: i32,
    /// Middle-click behavior on bar app icons (`"close"` | `"new_window"`).
    #[serde(default = "default_bar_middle_click")]
    pub bar_middle_click: String,
    /// Show live DWM window preview card when hovering bar app icons.
    #[serde(default = "default_true")]
    pub bar_hover_preview: bool,
    /// Preferred SMTC media player app ID (`""` = Auto / follow Windows).
    #[serde(default)]
    pub media_preferred_app: String,
    #[serde(default)]
    pub pinned_apps: Vec<PinnedAppConfig>,
    pub visualizer_enabled: bool,
    #[serde(default)]
    pub show_workspace_window_count: bool,
    #[serde(default)]
    pub workspace_app_icons: bool,
    /// Opt-in Direct2D software (WARP) rendering for GPUs with broken drivers or very low VRAM.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub software_render: bool,
    pub bar_modules: BarModulesConfig,
    pub pomodoro: PomodoroConfig,
    pub custom_pill: CustomPillConfig,
    pub palette: PaletteConfig,
    pub osd: OsdConfig,
    pub wm: WmConfig,
    pub borders: BorderConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "en".into(),
            theme: "frost".into(),
            glass_variant: "regular".into(),
            glass_appearance: "auto".into(),
            theme_schedule: ThemeScheduleConfig::default(),
            context_rules: ContextRulesConfig::default(),
            font_family: theme::FONT_FAMILY.into(),
            wallpaper_dir: String::new(),
            wallpaper_slideshow_mins: 0,
            wallpaper_slideshow_shuffle: false,
            clipboard_history: false,
            clipboard_history_limit: 20,
            clipboard_win_v: false,
            hide_taskbar: true,
            bar_autohide: false,
            bar_autohide_mode: "always".into(),
            bar_position: "top".into(),
            bar_height: 32,
            bar_offset_y: 6,
            bar_middle_click: "close".into(),
            bar_hover_preview: true,
            media_preferred_app: String::new(),
            pinned_apps: Vec::new(),
            visualizer_enabled: true,
            show_workspace_window_count: false,
            workspace_app_icons: false,
            software_render: false,
            bar_modules: BarModulesConfig::default(),
            pomodoro: PomodoroConfig::default(),
            custom_pill: CustomPillConfig::default(),
            palette: PaletteConfig::default(),
            osd: OsdConfig::default(),
            wm: WmConfig::default(),
            borders: BorderConfig::default(),
        }
    }
}

impl Config {
    pub fn config_path() -> PathBuf {
        let profile = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
        PathBuf::from(profile)
            .join(".config")
            .join("frostbar")
            .join("config.json")
    }

    pub fn config_mtime(path: &Path) -> Option<SystemTime> {
        std::fs::metadata(path).and_then(|m| m.modified()).ok()
    }

    pub fn try_load_from(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path).map_err(|e| format!("read config: {e}"))?;
        if raw.trim().is_empty() {
            return Err("config file is empty".into());
        }
        let mut cfg: Self = serde_json::from_str(&raw).map_err(|e| format!("parse config: {e}"))?;
        cfg.normalize();
        Ok(cfg)
    }

    pub fn try_load() -> Result<Self, String> {
        Self::try_load_from(&Self::config_path())
    }

    pub fn load() -> Self {
        Self::try_load().unwrap_or_default()
    }

    pub fn normalize(&mut self) {
        self.theme = theme::ThemePreset::parse(&self.theme).as_str().to_string();
        self.glass_variant = theme::GlassVariant::parse(&self.glass_variant)
            .as_str()
            .to_string();
        self.glass_appearance = theme::GlassAppearance::parse(&self.glass_appearance)
            .as_str()
            .to_string();
        self.theme_schedule.normalize();
        self.wallpaper_slideshow_mins = self.wallpaper_slideshow_mins.min(1440);
        self.clipboard_history_limit = self.clipboard_history_limit.clamp(5, 50);
        if !self.clipboard_history {
            self.clipboard_win_v = false;
        }
        self.bar_height = self.bar_height.clamp(24, 48);
        self.bar_offset_y = self.bar_offset_y.clamp(0, 32);
        self.bar_position = if self.bar_position.trim().eq_ignore_ascii_case("bottom") {
            "bottom".into()
        } else {
            "top".into()
        };
        self.bar_autohide_mode = if self.bar_autohide_mode.trim().eq_ignore_ascii_case("dodge") {
            "dodge".into()
        } else {
            "always".into()
        };
        self.bar_middle_click = if self
            .bar_middle_click
            .trim()
            .eq_ignore_ascii_case("new_window")
        {
            "new_window".into()
        } else {
            "close".into()
        };
        self.media_preferred_app = self.media_preferred_app.trim().to_string();
        let mut seen_pins = std::collections::HashSet::new();
        self.pinned_apps = std::mem::take(&mut self.pinned_apps)
            .into_iter()
            .filter_map(|mut p| {
                p.command = p.command.trim().to_string();
                if p.command.is_empty() {
                    return None;
                }
                p.process = p.process.trim().to_string();
                if p.process.is_empty() {
                    if let Some(fname) = Path::new(&p.command).file_name() {
                        p.process = fname.to_string_lossy().into_owned();
                    }
                }
                let stem = normalize_process_stem(&p.process);
                if stem.is_empty() || !seen_pins.insert(stem.clone()) {
                    return None;
                }
                p.label = p.label.trim().chars().take(32).collect();
                if p.label.is_empty() {
                    p.label = stem;
                }
                Some(p)
            })
            .take(MAX_PINNED_APPS)
            .collect();
        if self.font_family.trim().is_empty() {
            self.font_family = theme::FONT_FAMILY.into();
        }
        self.pomodoro.normalize();
        self.custom_pill.normalize();
        self.palette.normalize();
        self.osd.normalize();
        self.wm.normalize();
        self.wm.bar_at_bottom = self.bar_is_bottom();
        self.borders.normalize();
    }

    pub fn bar_is_bottom(&self) -> bool {
        self.bar_position.eq_ignore_ascii_case("bottom")
    }

    pub fn bar_middle_click_is_new_window(&self) -> bool {
        self.bar_middle_click.eq_ignore_ascii_case("new_window")
    }

    pub fn bar_autohide_is_dodge(&self) -> bool {
        self.bar_autohide_mode.eq_ignore_ascii_case("dodge")
    }

    pub fn borders_enabled(&self) -> bool {
        self.borders.enabled.unwrap_or(true)
    }

    pub fn lang(&self) -> Lang {
        if self.language.trim().eq_ignore_ascii_case("vi") {
            Lang::Vi
        } else {
            Lang::En
        }
    }

    pub fn resolved_wallpaper_dir(&self) -> PathBuf {
        let trimmed = self.wallpaper_dir.trim();
        if trimmed.is_empty() {
            let profile = std::env::var("USERPROFILE").unwrap_or_default();
            return PathBuf::from(profile).join("Pictures").join("Wallpapers");
        }
        PathBuf::from(expand_path(trimmed))
    }

    pub fn upsert_window_rule_file(path: &Path, rule: &WindowRule) -> Result<bool, String> {
        let raw = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".to_string(),
            Err(e) => return Err(format!("read failed: {e}")),
        };
        let (updated_json, replaced) = upsert_window_rule_json(&raw, rule)?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        crate::core::write_file_atomic(path, updated_json.as_bytes())
            .map_err(|e| format!("write failed: {e}"))?;
        Ok(replaced)
    }

    pub fn patch_file(
        path: &Path,
        key_path: &[&str],
        value: serde_json::Value,
    ) -> Result<(), String> {
        let raw = match std::fs::read_to_string(path) {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "{}".to_string(),
            Err(e) => return Err(format!("read failed: {e}")),
        };
        let updated = patch_config_json(&raw, key_path, value)?;
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir failed: {e}"))?;
        }
        crate::core::write_file_atomic(path, updated.as_bytes())
            .map_err(|e| format!("write failed: {e}"))
    }
}

/// Updates a single key or nested object path inside a raw `config.json` string
/// while preserving all unrelated keys.
pub fn patch_config_json(
    raw: &str,
    key_path: &[&str],
    value: serde_json::Value,
) -> Result<String, String> {
    let Some((last, parents)) = key_path.split_last() else {
        return Err("key path cannot be empty".into());
    };
    if key_path.iter().any(|k| k.trim().is_empty()) {
        return Err("key path segment cannot be empty".into());
    }
    let mut root: serde_json::Value = if raw.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(raw).map_err(|e| format!("invalid json: {e}"))?
    };
    let mut cur = root
        .as_object_mut()
        .ok_or_else(|| "config root must be an object".to_string())?;
    for seg in parents {
        let next = cur
            .entry((*seg).to_string())
            .or_insert_with(|| serde_json::json!({}));
        cur = next
            .as_object_mut()
            .ok_or_else(|| format!("{seg} must be an object"))?;
    }
    cur.insert((*last).to_string(), value);
    // Keep Win+V interception coupled with in-memory clipboard history so toggling
    // Win+V on works immediately and turning history off never leaves a dead Win+V trap.
    if let Some(root_obj) = root.as_object_mut() {
        if key_path == ["clipboard_win_v"]
            && root_obj.get("clipboard_win_v") == Some(&serde_json::Value::Bool(true))
        {
            root_obj.insert("clipboard_history".into(), serde_json::Value::Bool(true));
        } else if key_path == ["clipboard_history"]
            && root_obj.get("clipboard_history") == Some(&serde_json::Value::Bool(false))
            && root_obj.get("clipboard_win_v") == Some(&serde_json::Value::Bool(true))
        {
            root_obj.insert("clipboard_win_v".into(), serde_json::Value::Bool(false));
        }
    }
    let mut out =
        serde_json::to_string_pretty(&root).map_err(|e| format!("serialize failed: {e}"))?;
    out.push('\n');
    Ok(out)
}

fn rule_field_trimmed(val: &Option<String>) -> Option<&str> {
    val.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

fn json_str_trimmed<'a>(obj: &'a serde_json::Map<String, serde_json::Value>, key: &str) -> &'a str {
    obj.get(key)
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
}

fn strip_exe_lower(s: &str) -> String {
    strip_exe_suffix(s.trim()).to_lowercase()
}

fn rule_match_key(process: &str, class: &str, title: &str) -> (String, String, String) {
    (
        strip_exe_lower(process),
        class.trim().to_lowercase(),
        title.trim().to_lowercase(),
    )
}

fn write_rule_fields(
    obj: &mut serde_json::Map<String, serde_json::Value>,
    rule: &WindowRule,
    include_match: bool,
) {
    if include_match {
        if let Some(p) = rule_field_trimmed(&rule.process) {
            obj.insert("process".into(), serde_json::Value::String(p.into()));
        }
        if let Some(c) = rule_field_trimmed(&rule.class) {
            obj.insert("class".into(), serde_json::Value::String(c.into()));
        }
        if let Some(t) = rule_field_trimmed(&rule.title) {
            obj.insert("title".into(), serde_json::Value::String(t.into()));
        }
    }
    if let Some(a) = rule_field_trimmed(&rule.action) {
        obj.insert("action".into(), serde_json::Value::String(a.into()));
    }
    if let Some(ws) = rule_field_trimmed(&rule.workspace) {
        obj.insert("workspace".into(), serde_json::Value::String(ws.into()));
    }
    if let Some(v) = rule.centered {
        obj.insert("centered".into(), serde_json::Value::Bool(v));
    }
    if let Some(v) = rule.width {
        obj.insert("width".into(), serde_json::Value::Number(v.into()));
    }
    if let Some(v) = rule.height {
        obj.insert("height".into(), serde_json::Value::Number(v.into()));
    }
    if let Some(v) = rule.border {
        obj.insert("border".into(), serde_json::Value::Bool(v));
    }
    if let Some(v) = rule.sticky {
        obj.insert("sticky".into(), serde_json::Value::Bool(v));
    }
}

/// Inserts or updates a window rule inside a raw `config.json` string without dropping
/// unrelated keys. Returns `(pretty_json, was_updated)`.
pub fn upsert_window_rule_json(raw: &str, rule: &WindowRule) -> Result<(String, bool), String> {
    let process = rule_field_trimmed(&rule.process).unwrap_or("");
    let class = rule_field_trimmed(&rule.class).unwrap_or("");
    let title = rule_field_trimmed(&rule.title).unwrap_or("");
    if process.is_empty() && class.is_empty() && title.is_empty() {
        return Err("rule needs process, class, or title".into());
    }
    let has_effect = rule_field_trimmed(&rule.action).is_some()
        || rule_field_trimmed(&rule.workspace).is_some()
        || rule.centered.is_some()
        || rule.width.is_some()
        || rule.height.is_some()
        || rule.border.is_some()
        || rule.sticky.is_some();
    if !has_effect {
        return Err("rule needs an action or workspace".into());
    }

    let mut root: serde_json::Value = if raw.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(raw).map_err(|e| format!("invalid json: {e}"))?
    };
    let root_obj = root
        .as_object_mut()
        .ok_or_else(|| "config root must be an object".to_string())?;
    let wm_val = root_obj
        .entry("wm".to_string())
        .or_insert_with(|| serde_json::json!({}));
    let wm_obj = wm_val
        .as_object_mut()
        .ok_or_else(|| "wm must be an object".to_string())?;
    let rules_val = wm_obj
        .entry("rules".to_string())
        .or_insert_with(|| serde_json::json!([]));
    let rules = rules_val
        .as_array_mut()
        .ok_or_else(|| "wm.rules must be an array".to_string())?;

    let target_key = rule_match_key(process, class, title);
    let mut updated = false;
    for entry in rules.iter_mut() {
        let Some(obj) = entry.as_object_mut() else {
            continue;
        };
        let key = rule_match_key(
            json_str_trimmed(obj, "process"),
            json_str_trimmed(obj, "class"),
            json_str_trimmed(obj, "title"),
        );
        if key == target_key {
            write_rule_fields(obj, rule, false);
            updated = true;
            break;
        }
    }
    if !updated {
        let mut obj = serde_json::Map::new();
        write_rule_fields(&mut obj, rule, true);
        rules.push(serde_json::Value::Object(obj));
    }

    let mut out =
        serde_json::to_string_pretty(&root).map_err(|e| format!("serialize failed: {e}"))?;
    out.push('\n');
    Ok((out, updated))
}

pub fn expand_path(raw: &str) -> String {
    let mut s = raw.to_string();
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if s == "~" {
            return profile;
        }
        if let Some(rest) = s.strip_prefix("~/").or_else(|| s.strip_prefix("~\\")) {
            s = format!("{profile}\\{rest}");
        }
        s = replace_ci(&s, "%USERPROFILE%", &profile);
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        s = replace_ci(&s, "%LOCALAPPDATA%", &local);
    }
    s
}

fn replace_ci(input: &str, needle: &str, replacement: &str) -> String {
    let lower_in = input.to_ascii_lowercase();
    let lower_nd = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    while let Some(rel) = lower_in[pos..].find(&lower_nd) {
        out.push_str(&input[pos..pos + rel]);
        out.push_str(replacement);
        pos += rel + needle.len();
    }
    out.push_str(&input[pos..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn software_render_defaults_false_and_parses_opt_in() {
        let def = Config::default();
        assert!(!def.software_render);
        let serialized = serde_json::to_string(&def).unwrap();
        assert!(!serialized.contains("software_render"));
        let opted: Config = serde_json::from_str(r#"{"software_render": true}"#).unwrap();
        assert!(opted.software_render);
    }

    #[test]
    fn bar_modules_defaults_all_true_and_supports_partial_override() {
        let def = Config::default();
        assert_eq!(def.bar_modules, BarModulesConfig::default());
        let empty: Config = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.bar_modules, BarModulesConfig::default());

        let partial: Config = serde_json::from_str(
            r#"{"bar_modules": {"visualizer": false, "media": false, "cpu": false, "ram": false, "tray": false}}"#,
        )
        .unwrap();
        assert!(partial.bar_modules.workspaces);
        assert!(partial.bar_modules.tiling_dir);
        assert!(partial.bar_modules.window_icons);
        assert!(partial.bar_modules.clock);
        assert!(!partial.bar_modules.visualizer);
        assert!(!partial.bar_modules.media);
        assert!(partial.bar_modules.volume);
        assert!(partial.bar_modules.network);
        assert!(!partial.bar_modules.cpu);
        assert!(!partial.bar_modules.ram);
        assert!(partial.bar_modules.battery);
        assert!(!partial.bar_modules.tray);
        assert!(partial.bar_modules.quick_actions);
    }

    #[test]
    fn clipboard_history_defaults_false_and_clamps_limit() {
        let def = Config::default();
        assert!(!def.clipboard_history);
        assert_eq!(def.clipboard_history_limit, 20);

        let empty: Config = serde_json::from_str("{}").unwrap();
        assert!(!empty.clipboard_history);
        assert_eq!(empty.clipboard_history_limit, 20);

        let mut low: Config =
            serde_json::from_str(r#"{"clipboard_history": true, "clipboard_history_limit": 1}"#)
                .unwrap();
        low.normalize();
        assert!(low.clipboard_history);
        assert_eq!(low.clipboard_history_limit, 5);

        let mut high: Config =
            serde_json::from_str(r#"{"clipboard_history": true, "clipboard_history_limit": 999}"#)
                .unwrap();
        high.normalize();
        assert_eq!(high.clipboard_history_limit, 50);
    }

    #[test]
    fn patch_config_json_updates_nested_keys_and_preserves_siblings() {
        let raw = r#"{"language":"en","wm":{"inner_gap":10,"smart_gaps":false}}"#;
        let out = patch_config_json(raw, &["wm", "smart_gaps"], serde_json::json!(true)).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(parsed["language"], "en");
        assert_eq!(parsed["wm"]["inner_gap"], 10);
        assert_eq!(parsed["wm"]["smart_gaps"], true);

        let created =
            patch_config_json("", &["bar_modules", "cpu"], serde_json::json!(false)).unwrap();
        let parsed2: serde_json::Value = serde_json::from_str(&created).unwrap();
        assert_eq!(parsed2["bar_modules"]["cpu"], false);

        assert!(patch_config_json("{}", &[], serde_json::json!(true)).is_err());
        assert!(patch_config_json(
            r#"{"wm":123}"#,
            &["wm", "smart_gaps"],
            serde_json::json!(true)
        )
        .is_err());
    }

    #[test]
    fn clipboard_win_v_requires_clipboard_history_and_couples_patches() {
        let mut orphan: Config =
            serde_json::from_str(r#"{"clipboard_history":false,"clipboard_win_v":true}"#).unwrap();
        orphan.normalize();
        assert!(!orphan.clipboard_history);
        assert!(!orphan.clipboard_win_v);

        let mut both: Config =
            serde_json::from_str(r#"{"clipboard_history":true,"clipboard_win_v":true}"#).unwrap();
        both.normalize();
        assert!(both.clipboard_history);
        assert!(both.clipboard_win_v);

        let enabled = patch_config_json(
            r#"{"clipboard_history":false}"#,
            &["clipboard_win_v"],
            serde_json::json!(true),
        )
        .unwrap();
        let v1: serde_json::Value = serde_json::from_str(&enabled).unwrap();
        assert_eq!(v1["clipboard_win_v"], true);
        assert_eq!(v1["clipboard_history"], true);

        let disabled_hist =
            patch_config_json(&enabled, &["clipboard_history"], serde_json::json!(false)).unwrap();
        let v2: serde_json::Value = serde_json::from_str(&disabled_hist).unwrap();
        assert_eq!(v2["clipboard_history"], false);
        assert_eq!(v2["clipboard_win_v"], false);

        let disabled_win_v =
            patch_config_json(&enabled, &["clipboard_win_v"], serde_json::json!(false)).unwrap();
        let v3: serde_json::Value = serde_json::from_str(&disabled_win_v).unwrap();
        assert_eq!(v3["clipboard_history"], true);
        assert_eq!(v3["clipboard_win_v"], false);

        let clean_off = patch_config_json(
            r#"{"clipboard_history":true}"#,
            &["clipboard_history"],
            serde_json::json!(false),
        )
        .unwrap();
        let v4: serde_json::Value = serde_json::from_str(&clean_off).unwrap();
        assert_eq!(v4["clipboard_history"], false);
        assert!(v4.get("clipboard_win_v").is_none());
    }

    #[test]
    fn bar_position_and_pinned_apps_normalize_cleanly() {
        let mut cfg: Config = serde_json::from_str(
            r#"{
                "bar_position": " BOTTOM ",
                "pinned_apps": [
                    {"process": "", "command": "C:\\Windows\\notepad.exe"},
                    {"process": "NOTEPAD", "command": "notepad.exe", "label": "Dup"},
                    {"process": "code.exe", "command": "code.exe", "label": "VS Code"},
                    {"process": "bad", "command": "   "}
                ]
            }"#,
        )
        .unwrap();
        cfg.normalize();
        assert_eq!(cfg.bar_position, "bottom");
        assert!(cfg.bar_is_bottom());
        assert!(cfg.wm.bar_at_bottom);
        assert_eq!(cfg.pinned_apps.len(), 2);
        assert_eq!(cfg.pinned_apps[0].process, "notepad.exe");
        assert_eq!(cfg.pinned_apps[0].label, "notepad");
        assert_eq!(cfg.pinned_apps[1].label, "VS Code");

        let mut bad: Config = serde_json::from_str(r#"{"bar_position": "left"}"#).unwrap();
        bad.normalize();
        assert_eq!(bad.bar_position, "top");
        assert!(!bad.wm.bar_at_bottom);
    }

    #[test]
    fn strip_exe_and_normalize_process_stem_are_utf8_safe() {
        assert_eq!(normalize_process_stem("đề.exe"), "đề");
        assert_eq!(normalize_process_stem("ệab"), "ệab");
        assert_eq!(normalize_process_stem("tiếng_việt"), "tiếng_việt");
        assert_eq!(normalize_process_stem("Code.ExE"), "code");
        assert_eq!(
            normalize_process_stem(r#""C:\Program Files\VS Code\Code.exe""#),
            "code"
        );
        assert_eq!(
            crate::services::sysinfo::parse_privacy_app_name("C#Users#ệab", true),
            "ệab"
        );
        assert_eq!(
            crate::services::sysinfo::parse_privacy_app_name("C#Users#đề.ExE", true),
            "đề"
        );
    }

    #[test]
    fn write_file_atomic_cleans_up_tmp_on_rename_failure() {
        let dir =
            std::env::temp_dir().join(format!("frostbar_atomic_cleanup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Renaming a file onto an existing directory fails on Windows.
        let err = crate::core::write_file_atomic(&dir, b"hello");
        assert!(err.is_err());
        let parent = dir.parent().unwrap();
        let tmp_name = format!(
            "{}.{}.tmp",
            dir.file_name().unwrap().to_str().unwrap(),
            std::process::id()
        );
        assert!(!parent.join(tmp_name).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn patch_file_preserves_theme_across_unrelated_toggle() {
        let path = std::env::temp_dir().join(format!(
            "frostbar_patch_persist_{}.json",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        Config::patch_file(&path, &["theme"], serde_json::json!("nord")).unwrap();
        Config::patch_file(&path, &["bar_autohide"], serde_json::json!(true)).unwrap();
        let raw = std::fs::read_to_string(&path).unwrap();
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["theme"], "nord");
        assert_eq!(v["bar_autohide"], true);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn bar_middle_click_and_media_preferred_normalize() {
        let mut cfg = Config {
            bar_middle_click: " NEW_WINDOW ".into(),
            media_preferred_app: "  Spotify.exe  ".into(),
            ..Default::default()
        };
        cfg.normalize();
        assert_eq!(cfg.bar_middle_click, "new_window");
        assert!(cfg.bar_middle_click_is_new_window());
        assert_eq!(cfg.media_preferred_app, "Spotify.exe");

        cfg.bar_middle_click = "invalid_value".into();
        cfg.normalize();
        assert_eq!(cfg.bar_middle_click, "close");
        assert!(!cfg.bar_middle_click_is_new_window());
    }

    #[test]
    fn wave2_autohide_mode_schedule_mode_and_context_rules() {
        let mut cfg = Config {
            bar_autohide_mode: " DODGE ".into(),
            ..Default::default()
        };
        cfg.theme_schedule.enabled = true;
        cfg.theme_schedule.mode = " WINDOWS ".into();
        cfg.normalize();
        assert_eq!(cfg.bar_autohide_mode, "dodge");
        assert!(cfg.bar_autohide_is_dodge());
        assert_eq!(cfg.theme_schedule.mode, "windows");
        assert!(cfg.theme_schedule.is_windows_mode());
        assert_eq!(
            cfg.theme_schedule.effective_slot(22 * 60, Some(true)),
            Some(ScheduleSlot::Day)
        );
        assert_eq!(
            cfg.theme_schedule.effective_slot(12 * 60, Some(false)),
            Some(ScheduleSlot::Night)
        );
        assert_eq!(cfg.theme_schedule.effective_slot(12 * 60, None), None);
        assert!(!cfg.context_rules.battery_calm);
        assert!(!cfg.context_rules.pause_on_fullscreen);

        cfg.bar_autohide_mode = "bogus".into();
        cfg.theme_schedule.mode = "invalid".into();
        cfg.normalize();
        assert_eq!(cfg.bar_autohide_mode, "always");
        assert!(!cfg.bar_autohide_is_dodge());
        assert_eq!(cfg.theme_schedule.mode, "hours");
        assert!(!cfg.theme_schedule.is_windows_mode());
        assert_eq!(
            cfg.theme_schedule.effective_slot(12 * 60, Some(false)),
            Some(ScheduleSlot::Day)
        );
    }

    #[test]
    fn wm_workspaces_and_monitors_filter_desk_names_trim_and_dedup() {
        let mut cfg = Config::default();
        cfg.wm.workspaces = vec![
            "0".into(),
            "0-1".into(),
            " 1 ".into(),
            "1".into(),
            " ".into(),
            "2".into(),
        ];
        cfg.wm
            .workspace_monitors
            .insert("0".into(), "primary".into());
        cfg.wm
            .workspace_monitors
            .insert("0-2".into(), "secondary".into());
        cfg.wm
            .workspace_monitors
            .insert(" 3 ".into(), " primary ".into());
        cfg.normalize();
        assert_eq!(cfg.wm.workspaces, vec!["1", "2", "3"]);
        assert!(!cfg.wm.workspace_monitors.contains_key("0"));
        assert!(!cfg.wm.workspace_monitors.contains_key("0-2"));
        assert_eq!(
            cfg.wm.workspace_monitors.get("3").map(String::as_str),
            Some("primary")
        );

        cfg.wm.workspaces = vec!["0".into(), "0-1".into()];
        cfg.wm.workspace_monitors.clear();
        cfg.normalize();
        assert_eq!(cfg.wm.workspaces, vec!["1", "2", "3", "4", "5", "6"]);
    }
}
