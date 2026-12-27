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
        self.workspaces.retain(|w| !w.trim().is_empty());
        if self.workspaces.is_empty() {
            self.workspaces = (1..=6).map(|i| i.to_string()).collect();
        }
        let cleaned: std::collections::BTreeMap<String, String> = self
            .workspace_monitors
            .iter()
            .filter_map(|(k, v)| {
                let tk = k.trim();
                let tv = v.trim();
                if tk.is_empty() || tv.is_empty() {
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

fn trim_non_empty(value: Option<String>) -> Option<String> {
    value
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteSnippet {
    pub name: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteConfig {
    pub snippets: Vec<PaletteSnippet>,
}

impl PaletteConfig {
    pub fn normalize(&mut self) {
        self.snippets = std::mem::take(&mut self.snippets)
            .into_iter()
            .filter_map(|mut s| {
                s.name = s.name.trim().to_string();
                s.text = s.text.trim().to_string();
                (!s.name.is_empty() && !s.text.is_empty()).then_some(s)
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
    pub battery: bool,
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
            battery: true,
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
            day_start: "06:30".into(),
            night_start: "18:30".into(),
            day_theme: "liquid-glass".into(),
            day_appearance: "light".into(),
            night_theme: "liquid-glass".into(),
            night_appearance: "dark".into(),
        }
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: String,
    pub theme: String,
    pub glass_variant: String,
    pub glass_appearance: String,
    pub theme_schedule: ThemeScheduleConfig,
    pub font_family: String,
    pub wallpaper_dir: String,
    pub hide_taskbar: bool,
    pub bar_height: i32,
    pub bar_offset_y: i32,
    pub visualizer_enabled: bool,
    #[serde(default)]
    pub show_workspace_window_count: bool,
    #[serde(default)]
    pub workspace_app_icons: bool,
    /// Opt-in Direct2D software (WARP) rendering for GPUs with broken drivers or very low VRAM.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub software_render: bool,
    pub bar_modules: BarModulesConfig,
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
            font_family: theme::FONT_FAMILY.into(),
            wallpaper_dir: String::new(),
            hide_taskbar: true,
            bar_height: 32,
            bar_offset_y: 6,
            visualizer_enabled: true,
            show_workspace_window_count: false,
            workspace_app_icons: false,
            software_render: false,
            bar_modules: BarModulesConfig::default(),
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
        self.bar_height = self.bar_height.clamp(24, 48);
        self.bar_offset_y = self.bar_offset_y.clamp(0, 32);
        if self.font_family.trim().is_empty() {
            self.font_family = theme::FONT_FAMILY.into();
        }
        self.palette.normalize();
        self.osd.normalize();
        self.wm.normalize();
        self.borders.normalize();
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
}
