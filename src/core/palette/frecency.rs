use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::PaletteAction;

pub const FRECENCY_VERSION: u32 = 1;
pub const MAX_FRECENCY_ENTRIES: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrecencyRecord {
    pub count: u32,
    pub last_used: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaletteFrecency {
    #[serde(default = "default_version")]
    pub version: u32,
    #[serde(default)]
    pub entries: HashMap<String, FrecencyRecord>,
}

fn default_version() -> u32 {
    FRECENCY_VERSION
}

impl Default for PaletteFrecency {
    fn default() -> Self {
        Self {
            version: FRECENCY_VERSION,
            entries: HashMap::new(),
        }
    }
}

pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn frecency_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local)
            .join("frostbar")
            .join("palette_frecency.json");
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile)
            .join(".config")
            .join("frostbar")
            .join("palette_frecency.json");
    }
    PathBuf::from(".config")
        .join("frostbar")
        .join("palette_frecency.json")
}

/// Computes a stable frecency tracking key for repeatable palette actions.
/// Skips ephemeral HWND focus and dynamic clipboard/calc copy actions.
pub fn frecency_key(action: &PaletteAction) -> Option<String> {
    match action {
        PaletteAction::LaunchApp(p) => Some(format!("app:{}", p.to_string_lossy().to_lowercase())),
        PaletteAction::OpenTarget(t) => Some(format!("target:{}", t.trim().to_lowercase())),
        PaletteAction::FocusWorkspace(ws) => Some(format!("ws:{ws}")),
        PaletteAction::WmCmd(cmd) => Some(format!("cmd:{cmd:?}")),
        PaletteAction::OpenPopup(kind) => Some(format!("popup:{kind:?}")),
        PaletteAction::CustomExec { command, .. } => {
            Some(format!("custom:{}", command.trim().to_lowercase()))
        }
        PaletteAction::SetTheme(name) => Some(format!("theme:{}", name.to_lowercase())),
        PaletteAction::SetGlassVariant(v) => Some(format!("glass_v:{}", v.to_lowercase())),
        PaletteAction::SetGlassAppearance(a) => Some(format!("glass_a:{}", a.to_lowercase())),
        PaletteAction::SetAudioOutput(id) => Some(format!("audio:{id}")),
        PaletteAction::SetPowerPlan(guid) => Some(format!("power_plan:{guid}")),
        PaletteAction::OpenConfig => Some("cmd:OpenConfig".into()),
        PaletteAction::CopyDiagnostics => Some("cmd:CopyDiagnostics".into()),
        PaletteAction::FocusWindow(_)
        | PaletteAction::ShellExec(_)
        | PaletteAction::RenameWorkspace(_)
        | PaletteAction::CopyText(_)
        | PaletteAction::SaveWindowRule { .. }
        | PaletteAction::SysPower(_)
        | PaletteAction::ClearClipboard { .. }
        | PaletteAction::EmptyRecycleBin => None,
    }
}

fn score_record(rec: &FrecencyRecord, now_unix: u64) -> i32 {
    let age = now_unix.saturating_sub(rec.last_used);
    let recency_weight = if age < 4 * 3600 {
        4
    } else if age < 24 * 3600 {
        3
    } else if age < 7 * 24 * 3600 {
        2
    } else if age < 30 * 24 * 3600 {
        1
    } else {
        0
    };
    ((rec.count.min(20) as i32) + recency_weight * 3).min(25)
}

impl PaletteFrecency {
    pub fn record_use(&mut self, key: &str, now_unix: u64) {
        if key.is_empty() {
            return;
        }
        let rec = self.entries.entry(key.to_string()).or_default();
        rec.count = rec.count.saturating_add(1);
        rec.last_used = now_unix;
        if self.entries.len() > MAX_FRECENCY_ENTRIES {
            let mut drop_key: Option<String> = None;
            let mut drop_score = i32::MAX;
            let mut drop_ts = u64::MAX;
            for (k, v) in &self.entries {
                if k == key {
                    continue;
                }
                let s = score_record(v, now_unix);
                if (s, v.last_used) < (drop_score, drop_ts) {
                    drop_score = s;
                    drop_ts = v.last_used;
                    drop_key = Some(k.clone());
                }
            }
            if let Some(k) = drop_key {
                self.entries.remove(&k);
            }
        }
    }

    pub fn bonus(&self, key: &str, now_unix: u64) -> i32 {
        self.entries
            .get(key)
            .map(|r| score_record(r, now_unix))
            .unwrap_or(0)
    }

    pub fn load_from(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str::<Self>(&raw).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::core::write_file_atomic(path, json.as_bytes())
    }

    pub fn load_default() -> Self {
        Self::load_from(&frecency_path())
    }

    pub fn save_default(&self) {
        let _ = self.save_to(&frecency_path());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn record_decay_cap_and_atomic_roundtrip() {
        let mut f = PaletteFrecency::default();
        let now = 1_700_000_000u64;
        f.record_use("app:a.lnk", now);
        f.record_use("app:a.lnk", now);
        assert!(f.bonus("app:a.lnk", now) > f.bonus("app:missing.lnk", now));
        assert!(f.bonus("app:a.lnk", now) > f.bonus("app:a.lnk", now + 40 * 86_400));

        for i in 0..(MAX_FRECENCY_ENTRIES + 25) {
            f.record_use(&format!("item:{i}"), now + i as u64);
        }
        assert!(f.entries.len() <= MAX_FRECENCY_ENTRIES);

        let dir = std::env::temp_dir().join(format!(
            "frostbar_frecency_test_{}_{}",
            std::process::id(),
            now_unix_secs()
        ));
        let path = dir.join("palette_frecency.json");
        f.save_to(&path).expect("save frecency");
        let loaded = PaletteFrecency::load_from(&path);
        assert_eq!(loaded, f);
        let _ = fs::remove_dir_all(&dir);
    }
}
