use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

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
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "en".into(),
            font_family: "JetBrainsMono NF".into(),
            wallpaper_dir: String::new(),
            hide_taskbar: true,
            glazewm_port: 6123,
            bar_height: 32,
            bar_offset_y: 6,
            visualizer_enabled: true,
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

    fn normalize(&mut self) {
        self.bar_height = self.bar_height.clamp(24, 48);
        self.bar_offset_y = self.bar_offset_y.clamp(0, 32);
        if self.glazewm_port == 0 {
            self.glazewm_port = 6123;
        }
        if self.font_family.trim().is_empty() {
            self.font_family = "JetBrainsMono NF".into();
        }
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
    fn parses_partial_json_and_expands_paths() {
        let mut cfg: Config =
            serde_json::from_str(r#"{"language":"vi","bar_height":99,"glazewm_port":0}"#)
                .expect("parse partial config");
        cfg.normalize();
        assert_eq!(cfg.lang(), Lang::Vi);
        assert_eq!(cfg.bar_height, 48);
        assert_eq!(cfg.glazewm_port, 6123);
        assert_eq!(cfg.font_family, "JetBrainsMono NF");
        assert!(cfg.hide_taskbar);
        assert!(cfg.visualizer_enabled);

        let def = Config::default();
        assert_eq!(def.lang(), Lang::En);

        let expanded = expand_path("~/Pictures/Wallpapers");
        if let Ok(profile) = std::env::var("USERPROFILE") {
            assert!(expanded.starts_with(&profile));
            assert!(expand_path("%userprofile%\\Walls").starts_with(&profile));
        }
    }
}
