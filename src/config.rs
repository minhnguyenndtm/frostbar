use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;
use crate::theme;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WmMode {
    Glazewm,
    #[default]
    Builtin,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct WmConfig {
    pub inner_gap: i32,
    pub outer_top: i32,
    pub outer_right: i32,
    pub outer_bottom: i32,
    pub outer_left: i32,
    pub scale_with_dpi: bool,
    pub cursor_jump: bool,
    pub workspaces: Vec<String>,
    /// Optional pin map: workspace name -> `"primary" | "secondary" | "0" | "DISPLAY2" | "\\\\.\\DISPLAY2"`.
    pub workspace_monitors: std::collections::BTreeMap<String, String>,
    pub terminal: String,
    pub extra_ignore_processes: Vec<String>,
    pub extra_floating_processes: Vec<String>,
}

impl Default for WmConfig {
    fn default() -> Self {
        Self {
            inner_gap: 8,
            outer_top: 46,
            outer_right: 8,
            outer_bottom: 8,
            outer_left: 8,
            scale_with_dpi: true,
            cursor_jump: true,
            workspaces: (1..=6).map(|i| i.to_string()).collect(),
            workspace_monitors: std::collections::BTreeMap::new(),
            terminal: "wt".into(),
            extra_ignore_processes: Vec::new(),
            extra_floating_processes: Vec::new(),
        }
    }
}

impl WmConfig {
    pub fn normalize(&mut self) {
        self.inner_gap = self.inner_gap.clamp(0, 64);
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
        for ws in self.workspace_monitors.keys() {
            if !self.workspaces.iter().any(|w| w == ws) {
                self.workspaces.push(ws.clone());
            }
        }
        if self.terminal.trim().is_empty() {
            self.terminal = "wt".into();
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct BorderConfig {
    pub enabled: Option<bool>,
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: String,
    pub font_family: String,
    pub wallpaper_dir: String,
    pub hide_taskbar: bool,
    pub glazewm_port: u16,
    pub bar_height: i32,
    pub bar_offset_y: i32,
    pub visualizer_enabled: bool,
    pub wm_mode: WmMode,
    pub wm: WmConfig,
    pub borders: BorderConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "en".into(),
            font_family: theme::FONT_FAMILY.into(),
            wallpaper_dir: String::new(),
            hide_taskbar: true,
            glazewm_port: 6123,
            bar_height: 32,
            bar_offset_y: 6,
            visualizer_enabled: true,
            wm_mode: WmMode::default(),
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

    pub fn load() -> Self {
        let path = Self::config_path();
        let Ok(raw) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        let mut cfg: Self = serde_json::from_str(&raw).unwrap_or_default();
        cfg.normalize();
        cfg
    }

    pub fn normalize(&mut self) {
        self.bar_height = self.bar_height.clamp(24, 48);
        self.bar_offset_y = self.bar_offset_y.clamp(0, 32);
        if self.glazewm_port == 0 {
            self.glazewm_port = 6123;
        }
        if self.font_family.trim().is_empty() {
            self.font_family = theme::FONT_FAMILY.into();
        }
        self.wm.normalize();
        self.borders.normalize();
    }

    pub fn borders_enabled(&self) -> bool {
        self.borders
            .enabled
            .unwrap_or(self.wm_mode == WmMode::Builtin)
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
