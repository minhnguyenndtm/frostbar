use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use frostbar::core::config::{expand_path, BorderConfig, Config, WindowRule, WmConfig};
use frostbar::core::i18n::Lang;
use frostbar::core::theme;

/// Serializes tests that mutate process-wide environment variables.
static ENV_LOCK: Mutex<()> = Mutex::new(());

const PROFILE: &str = r"C:\Users\Tester";

fn lock_env() -> MutexGuard<'static, ()> {
    ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sets an environment variable and restores its previous value on drop.
struct EnvGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvGuard {
    fn set(key: &'static str, value: &str) -> Self {
        let previous = std::env::var_os(key);
        std::env::set_var(key, value);
        Self { key, previous }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        match &self.previous {
            Some(value) => std::env::set_var(self.key, value),
            None => std::env::remove_var(self.key),
        }
    }
}

/// Temporary directory under cargo's target tmp dir, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "f08_config_deep_{label}_{}_{nanos}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn default_workspaces() -> Vec<String> {
    (1..=6).map(|i| i.to_string()).collect()
}

#[test]
fn normalize_clamps_bar_and_wm_bounds_upper_and_lower() {
    let mut cfg = Config {
        bar_height: 200,
        bar_offset_y: -5,
        wm: WmConfig {
            inner_gap: 100,
            outer_top: 500,
            outer_right: -1,
            outer_bottom: 129,
            outer_left: 0,
            ..WmConfig::default()
        },
        ..Config::default()
    };
    cfg.normalize();
    assert_eq!(cfg.bar_height, 48);
    assert_eq!(cfg.bar_offset_y, 0);
    assert_eq!(cfg.wm.inner_gap, 64);
    assert_eq!(cfg.wm.outer_top, 128);
    assert_eq!(cfg.wm.outer_right, 0);
    assert_eq!(cfg.wm.outer_bottom, 128);
    assert_eq!(cfg.wm.outer_left, 0);

    let mut low = Config {
        bar_height: -1,
        ..Config::default()
    };
    low.wm.inner_gap = -20;
    low.normalize();
    assert_eq!(low.bar_height, 24);
    assert_eq!(low.wm.inner_gap, 0);
}

#[test]
fn normalize_clamps_border_width_and_offset() {
    let mut cfg = Config::default();
    cfg.borders.width = 99;
    cfg.borders.offset = 40;
    cfg.normalize();
    assert_eq!(cfg.borders.width, 12);
    assert_eq!(cfg.borders.offset, 16);

    let mut low = BorderConfig {
        width: -3,
        offset: -40,
        ..BorderConfig::default()
    };
    low.normalize();
    assert_eq!(low.width, 1);
    assert_eq!(low.offset, -16);
}

#[test]
fn normalize_resets_blank_workspaces_terminal_and_font() {
    let mut cfg = Config {
        font_family: "  ".into(),
        ..Config::default()
    };
    cfg.wm.workspaces = vec!["  ".into(), "".into()];
    cfg.wm.terminal = "   ".into();
    cfg.normalize();
    assert_eq!(cfg.font_family, theme::FONT_FAMILY);
    assert_eq!(cfg.wm.workspaces, default_workspaces());
    assert_eq!(cfg.wm.terminal, "wt");
}

#[test]
fn wm_normalize_drops_blank_monitor_pins_and_adds_missing_workspaces() {
    let mut wm = WmConfig::default();
    wm.workspace_monitors
        .insert("  7 ".into(), " DISPLAY2 ".into());
    wm.workspace_monitors.insert("".into(), "primary".into());
    wm.workspace_monitors.insert("3".into(), "   ".into());
    wm.normalize();

    assert_eq!(wm.workspace_monitors.len(), 1);
    assert_eq!(
        wm.workspace_monitors.get("7").map(String::as_str),
        Some("DISPLAY2")
    );
    assert!(wm.workspaces.contains(&"7".to_string()));
    assert_eq!(wm.workspaces.len(), 7);
}

#[test]
fn wm_normalize_prunes_empty_rules_and_clamps_dimensions() {
    let mut wm = WmConfig {
        rules: vec![
            // Only action set: no match field, must be pruned.
            WindowRule {
                process: Some("  ".into()),
                class: Some("".into()),
                action: Some("floating".into()),
                ..WindowRule::default()
            },
            // Valid rule; blank action becomes None; dimensions clamped up/down.
            WindowRule {
                process: Some("  notepad.exe  ".into()),
                action: Some("   ".into()),
                width: Some(10),
                height: Some(99999),
                ..WindowRule::default()
            },
            // Whitespace-only title: pruned.
            WindowRule {
                title: Some("  ".into()),
                ..WindowRule::default()
            },
            // Valid class-only rule with in-range-high width and low height.
            WindowRule {
                class: Some("Chrome".into()),
                width: Some(5000),
                height: Some(50),
                ..WindowRule::default()
            },
            // Workspace-only rule has no match field: pruned.
            WindowRule {
                workspace: Some("3".into()),
                ..WindowRule::default()
            },
            // Valid title-only rule with unset dimensions stays None.
            WindowRule {
                title: Some(" x ".into()),
                ..WindowRule::default()
            },
        ],
        ..WmConfig::default()
    };
    wm.normalize();

    assert_eq!(wm.rules.len(), 3);

    assert_eq!(wm.rules[0].process.as_deref(), Some("notepad.exe"));
    assert_eq!(wm.rules[0].action, None);
    assert_eq!(wm.rules[0].width, Some(120));
    assert_eq!(wm.rules[0].height, Some(4320));

    assert_eq!(wm.rules[1].class.as_deref(), Some("Chrome"));
    assert_eq!(wm.rules[1].width, Some(5000));
    assert_eq!(wm.rules[1].height, Some(80));

    assert_eq!(wm.rules[2].title.as_deref(), Some("x"));
    assert_eq!(wm.rules[2].width, None);
    assert_eq!(wm.rules[2].height, None);
}

#[test]
fn legacy_wm_mode_and_glazewm_port_are_ignored() {
    let cfg: Config = serde_json::from_str(
        r#"{"wm_mode":"glazewm","glazewm_port":7001,"language":"vi","wm":{"glazewm_port":9,"inner_gap":4}}"#,
    )
    .expect("legacy fields must not fail deserialization");
    assert_eq!(cfg.language, "vi");
    assert_eq!(cfg.wm.inner_gap, 4);
    assert_eq!(cfg.bar_height, Config::default().bar_height);
}

#[test]
fn try_load_from_missing_file_returns_err() {
    let dir = TempDir::new("missing");
    let result = Config::try_load_from(&dir.path().join("does_not_exist.json"));
    assert!(result.is_err());
}

#[test]
fn try_load_from_corrupt_or_empty_file_returns_err() {
    let dir = TempDir::new("corrupt");
    let corrupt = dir.path().join("corrupt.json");
    std::fs::write(&corrupt, "{not json").expect("write corrupt");
    assert!(Config::try_load_from(&corrupt).is_err());

    let empty = dir.path().join("empty.json");
    std::fs::write(&empty, "   \n").expect("write empty");
    assert!(Config::try_load_from(&empty).is_err());
}

#[test]
fn try_load_from_partial_json_fills_defaults() {
    let dir = TempDir::new("partial");
    let path = dir.path().join("partial.json");
    std::fs::write(&path, r#"{"language":"vi","bar_height":30}"#).expect("write partial");

    let cfg = Config::try_load_from(&path).expect("partial config loads");
    assert_eq!(cfg.language, "vi");
    assert_eq!(cfg.bar_height, 30);
    assert_eq!(cfg.bar_offset_y, Config::default().bar_offset_y);
    assert_eq!(cfg.font_family, theme::FONT_FAMILY);
    assert_eq!(cfg.wm.inner_gap, 8);
    assert_eq!(cfg.wm.workspaces, default_workspaces());
    assert_eq!(cfg.borders.width, 2);
}

#[test]
fn try_load_from_full_json_round_trips_values() {
    let mut original = Config {
        language: "vi".into(),
        font_family: "Consolas".into(),
        wallpaper_dir: r"D:\Walls".into(),
        hide_taskbar: false,
        bar_height: 40,
        bar_offset_y: 10,
        visualizer_enabled: false,
        ..Config::default()
    };
    original.wm.inner_gap = 12;
    original.wm.outer_top = 50;
    original.wm.workspaces = vec!["a".into(), "b".into()];
    original.wm.terminal = "pwsh".into();
    original.wm.rules = vec![WindowRule {
        process: Some("code.exe".into()),
        action: Some("floating".into()),
        width: Some(900),
        height: Some(600),
        centered: Some(true),
        ..WindowRule::default()
    }];
    original.borders = BorderConfig {
        enabled: Some(false),
        auto_sync_theme: false,
        width: 3,
        offset: 2,
        radius: "8".into(),
        active_colors: vec!["#FFFFFF".into()],
        active_angle_deg: 90.0,
        inactive_color: "#000000".into(),
        show_inactive: false,
    };

    let dir = TempDir::new("roundtrip");
    let path = dir.path().join("full.json");
    std::fs::write(&path, serde_json::to_string(&original).expect("serialize")).expect("write");

    let loaded = Config::try_load_from(&path).expect("full config loads");
    assert_eq!(loaded.language, "vi");
    assert_eq!(loaded.font_family, "Consolas");
    assert_eq!(loaded.wallpaper_dir, r"D:\Walls");
    assert!(!loaded.hide_taskbar);
    assert_eq!(loaded.bar_height, 40);
    assert_eq!(loaded.bar_offset_y, 10);
    assert!(!loaded.visualizer_enabled);
    assert_eq!(loaded.wm.inner_gap, 12);
    assert_eq!(loaded.wm.outer_top, 50);
    assert_eq!(loaded.wm.workspaces, vec!["a".to_string(), "b".to_string()]);
    assert_eq!(loaded.wm.terminal, "pwsh");
    assert_eq!(loaded.wm.rules, original.wm.rules);
    assert_eq!(loaded.borders.enabled, Some(false));
    assert_eq!(loaded.borders.width, 3);
    assert_eq!(loaded.borders.offset, 2);
    assert_eq!(loaded.borders.radius, "8");
    assert_eq!(loaded.borders.active_colors, vec!["#FFFFFF".to_string()]);
    assert_eq!(loaded.borders.active_angle_deg, 90.0);
    assert_eq!(loaded.borders.inactive_color, "#000000");
    assert!(!loaded.borders.show_inactive);
}

#[test]
fn config_mtime_is_none_for_missing_and_some_for_existing_file() {
    let dir = TempDir::new("mtime");
    let missing = dir.path().join("nope.json");
    assert!(Config::config_mtime(&missing).is_none());

    let existing = dir.path().join("exists.json");
    std::fs::write(&existing, "{}").expect("write");
    assert!(Config::config_mtime(&existing).is_some());
}

#[test]
fn expand_path_resolves_tilde_and_userprofile_variants() {
    let _lock = lock_env();
    let _profile = EnvGuard::set("USERPROFILE", PROFILE);

    assert_eq!(expand_path("~"), PROFILE);
    assert_eq!(expand_path("~/foo"), format!("{PROFILE}\\foo"));
    assert_eq!(expand_path("~\\foo"), format!("{PROFILE}\\foo"));
    assert_eq!(expand_path("%USERPROFILE%\\foo"), format!("{PROFILE}\\foo"));
    assert_eq!(expand_path("%userprofile%\\foo"), format!("{PROFILE}\\foo"));
    assert_eq!(expand_path(r"D:\plain\path"), r"D:\plain\path");
}

#[test]
fn borders_enabled_defaults_to_true_and_honours_override() {
    let mut cfg = Config::default();
    assert!(cfg.borders_enabled());
    cfg.borders.enabled = Some(false);
    assert!(!cfg.borders_enabled());
    cfg.borders.enabled = Some(true);
    assert!(cfg.borders_enabled());
}

#[test]
fn lang_maps_vi_case_insensitively_and_falls_back_to_en() {
    let mut cfg = Config::default();
    for value in ["vi", " VI ", "Vi"] {
        cfg.language = value.into();
        assert!(matches!(cfg.lang(), Lang::Vi), "expected Vi for {value:?}");
    }
    for value in ["en", "", "fr"] {
        cfg.language = value.into();
        assert!(matches!(cfg.lang(), Lang::En), "expected En for {value:?}");
    }
}

#[test]
fn resolved_wallpaper_dir_uses_default_expanded_or_literal_paths() {
    let _lock = lock_env();
    let _profile = EnvGuard::set("USERPROFILE", PROFILE);

    let blank = Config {
        wallpaper_dir: "   ".into(),
        ..Config::default()
    };
    assert_eq!(
        blank.resolved_wallpaper_dir(),
        PathBuf::from(PROFILE).join("Pictures").join("Wallpapers")
    );

    let profile_relative = Config {
        wallpaper_dir: "%USERPROFILE%\\Walls".into(),
        ..Config::default()
    };
    assert_eq!(
        profile_relative.resolved_wallpaper_dir(),
        PathBuf::from(format!("{PROFILE}\\Walls"))
    );

    let literal = Config {
        wallpaper_dir: r"D:\Walls".into(),
        ..Config::default()
    };
    assert_eq!(literal.resolved_wallpaper_dir(), PathBuf::from(r"D:\Walls"));
}
