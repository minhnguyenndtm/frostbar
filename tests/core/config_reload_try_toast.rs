use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

use frostbar::core::config::{
    patch_config_json, resolve_schedule_slot, Config, ScheduleSlot, WindowRule,
};
use frostbar::core::i18n::{
    audio_mic_mute_msg, audio_mute_msg, format_rule_save_err, format_rule_saved, strings, Lang,
};
use frostbar::core::state::{AppState, DIRTY_THEME, DIRTY_TOAST, DIRTY_WM};
use frostbar::wm::tree::is_desk_name;
use serde_json::json;

/// Atomic temporary directory under `CARGO_TARGET_TMPDIR`, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "t02_config_reload_{label}_{}_{nanos}",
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

#[test]
fn kb24_bar_autohide_and_nested_patches_preserve_siblings_and_reject_corrupt_json() {
    let dir = TempDir::new("autohide_patch");
    let cfg_path = dir.path().join("nested").join("config.json");
    assert!(Config::config_mtime(&cfg_path).is_none());

    // First patch creates parent dirs and initializes valid config.json.
    Config::patch_file(&cfg_path, &["bar_autohide"], json!(true)).expect("seed bar_autohide");
    assert!(Config::config_mtime(&cfg_path).is_some());

    // Patch unrelated nested keys and bar_autohide_mode; verify all siblings survive.
    Config::patch_file(&cfg_path, &["bar_autohide_mode"], json!("dodge"))
        .expect("patch bar_autohide_mode");
    Config::patch_file(&cfg_path, &["osd", "enabled"], json!(false)).expect("patch osd.enabled");
    Config::patch_file(&cfg_path, &["wm", "inner_gap"], json!(12)).expect("patch wm.inner_gap");
    Config::patch_file(&cfg_path, &["language"], json!("vi")).expect("patch language");
    Config::patch_file(&cfg_path, &["theme"], json!("liquid-glass")).expect("patch theme");
    Config::patch_file(&cfg_path, &["glass_appearance"], json!("light"))
        .expect("patch glass_appearance");

    let loaded = Config::try_load_from(&cfg_path).expect("load patched config");
    assert!(loaded.bar_autohide);
    assert!(loaded.bar_autohide_is_dodge());
    assert!(!loaded.osd.enabled);
    assert_eq!(loaded.wm.inner_gap, 12);
    assert_eq!(loaded.lang(), Lang::Vi);
    assert_eq!(loaded.theme, "liquid-glass");
    assert_eq!(loaded.glass_appearance, "light");

    // Toggle bar_autohide back off and verify sibling fields remain intact.
    Config::patch_file(&cfg_path, &["bar_autohide"], json!(false)).expect("toggle autohide off");
    let reloaded = Config::try_load_from(&cfg_path).expect("reload config");
    assert!(!reloaded.bar_autohide);
    assert!(reloaded.bar_autohide_is_dodge());
    assert!(!reloaded.osd.enabled);
    assert_eq!(reloaded.wm.inner_gap, 12);

    // Corrupt JSON must fail patch, upsert, and load without clobbering raw file bytes.
    let corrupt = "{not-valid-json";
    std::fs::write(&cfg_path, corrupt).expect("write corrupt config");
    assert!(Config::try_load_from(&cfg_path).is_err());
    assert!(Config::patch_file(&cfg_path, &["bar_autohide"], json!(true)).is_err());
    let rule = WindowRule {
        process: Some("notepad.exe".into()),
        action: Some("floating".into()),
        ..Default::default()
    };
    assert!(Config::upsert_window_rule_file(&cfg_path, &rule).is_err());
    assert_eq!(
        std::fs::read_to_string(&cfg_path).expect("read corrupt bytes"),
        corrupt
    );

    // Structural errors in patch_config_json reject cleanly.
    assert!(patch_config_json("{}", &[], json!(1)).is_err());
    assert!(patch_config_json("{}", &[" "], json!(1)).is_err());
    assert!(patch_config_json("[]", &["bar_autohide"], json!(true)).is_err());
    assert!(patch_config_json(r#"{"wm":42}"#, &["wm", "inner_gap"], json!(6)).is_err());
}

#[test]
fn kb24_clipboard_win_v_coupling_via_patch_and_normalize() {
    // Enabling clipboard_win_v forces clipboard_history on.
    let patched = patch_config_json(
        r#"{"clipboard_history":false,"clipboard_win_v":false,"theme":"frost"}"#,
        &["clipboard_win_v"],
        json!(true),
    )
    .expect("enable clipboard_win_v");
    let mut cfg: Config = serde_json::from_str(&patched).expect("parse patched");
    cfg.normalize();
    assert!(cfg.clipboard_history);
    assert!(cfg.clipboard_win_v);
    assert_eq!(cfg.theme, "frost");

    // Disabling clipboard_history clears clipboard_win_v so no dead Win+V hook remains.
    let patched_off = patch_config_json(&patched, &["clipboard_history"], json!(false))
        .expect("disable clipboard_history");
    let mut cfg_off: Config = serde_json::from_str(&patched_off).expect("parse patched off");
    cfg_off.normalize();
    assert!(!cfg_off.clipboard_history);
    assert!(!cfg_off.clipboard_win_v);

    // Direct deserialization with inconsistent flags is also normalized cleanly.
    let mut manual: Config = serde_json::from_str(
        r#"{"clipboard_history":false,"clipboard_win_v":true,"bar_autohide_mode":"BOGUS"}"#,
    )
    .expect("parse inconsistent flags");
    manual.normalize();
    assert!(!manual.clipboard_win_v);
    assert_eq!(manual.bar_autohide_mode, "always");
}

#[test]
fn kb24_try_mode_memory_patch_chain_never_writes_disk_and_keeps_taskbar() {
    let dir = TempDir::new("try_mode");
    let cfg_path = dir.path().join("config.json");
    let initial = r#"{"bar_autohide":false,"hide_taskbar":true,"theme":"frost","language":"en"}"#;
    std::fs::write(&cfg_path, initial).expect("seed config");

    let disk_cfg = Config::try_load_from(&cfg_path).expect("load seeded config");
    let state = AppState::new(disk_cfg.clone());
    assert!(state.hide_taskbar());

    state.set_try_mode(true);
    assert!(state.is_try_mode());
    assert!(!state.hide_taskbar());
    assert!(
        state.config_snapshot().hide_taskbar,
        "raw config snapshot remains untouched when --try only overrides runtime hide_taskbar"
    );

    // Simulate a multi-step --try patch chain in memory without touching disk.
    let mut raw = serde_json::to_string(&disk_cfg).expect("serialize initial");
    for (path, val) in [
        (&["bar_autohide"][..], json!(true)),
        (&["theme"][..], json!("liquid-glass")),
        (&["glass_appearance"][..], json!("dark")),
        (&["language"][..], json!("vi")),
    ] {
        raw = patch_config_json(&raw, path, val).expect("in-memory patch");
    }
    let mut next: Config = serde_json::from_str(&raw).expect("parse memory config");
    next.normalize();
    next.hide_taskbar = false;
    state.update_config(next);

    let snap = state.config_snapshot();
    assert!(snap.bar_autohide);
    assert_eq!(snap.theme, "liquid-glass");
    assert_eq!(snap.glass_appearance, "dark");
    assert_eq!(state.lang(), Lang::Vi);
    assert!(!state.hide_taskbar());

    // Backing file must remain byte-for-byte identical.
    assert_eq!(
        std::fs::read_to_string(&cfg_path).expect("re-read untouched config"),
        initial
    );

    // Leaving --try mode honors the configured hide_taskbar flag again.
    state.set_try_mode(false);
    state.update_config(disk_cfg);
    assert!(state.hide_taskbar());
}

#[test]
fn kb25_theme_schedule_hours_windows_and_unrelated_reload_round_trip() {
    let dir = TempDir::new("theme_schedule");
    let cfg_path = dir.path().join("config.json");
    let seed = json!({
        "theme": "frost",
        "glass_appearance": "auto",
        "bar_autohide": false,
        "theme_schedule": {
            "enabled": true,
            "mode": "HOURS",
            "day_start": "07:00",
            "night_start": "19:30",
            "day_theme": "liquid-glass",
            "day_appearance": "light",
            "night_theme": "frost",
            "night_appearance": "dark"
        },
        "custom_pill": {
            "enabled": true,
            "command": "echo ok"
        }
    });
    std::fs::write(
        &cfg_path,
        serde_json::to_string_pretty(&seed).expect("serialize seed"),
    )
    .expect("write seed");

    // Patch unrelated fields and verify theme_schedule & custom_pill stay untouched.
    Config::patch_file(&cfg_path, &["bar_autohide"], json!(true)).expect("patch autohide");
    Config::patch_file(&cfg_path, &["wm", "smart_gaps"], json!(true)).expect("patch smart_gaps");
    Config::patch_file(&cfg_path, &["language"], json!("vi")).expect("patch language");

    let mut cfg = Config::try_load_from(&cfg_path).expect("load scheduled config");
    assert!(cfg.bar_autohide);
    assert!(cfg.wm.smart_gaps);
    assert_eq!(cfg.theme, "frost");
    assert_eq!(cfg.glass_appearance, "auto");
    assert!(cfg.custom_pill.enabled);
    assert!(cfg.theme_schedule.enabled);
    assert_eq!(cfg.theme_schedule.mode, "hours");
    assert_eq!(
        cfg.theme_schedule.effective_slot(7 * 60, None),
        Some(ScheduleSlot::Day)
    );
    assert_eq!(
        cfg.theme_schedule.slot_target(ScheduleSlot::Day),
        ("liquid-glass", "light")
    );
    assert_eq!(
        cfg.theme_schedule.effective_slot(19 * 60 + 30, None),
        Some(ScheduleSlot::Night)
    );
    assert_eq!(
        cfg.theme_schedule.slot_target(ScheduleSlot::Night),
        ("frost", "dark")
    );

    // Wrap-around overnight schedule (day_start > night_start) and equal fallback.
    assert_eq!(
        resolve_schedule_slot(23 * 60, 22 * 60, 6 * 60),
        ScheduleSlot::Day
    );
    assert_eq!(
        resolve_schedule_slot(2 * 60, 22 * 60, 6 * 60),
        ScheduleSlot::Day
    );
    assert_eq!(
        resolve_schedule_slot(12 * 60, 22 * 60, 6 * 60),
        ScheduleSlot::Night
    );
    assert_eq!(
        resolve_schedule_slot(12 * 60, 8 * 60, 8 * 60),
        ScheduleSlot::Day
    );

    // Windows mode follows AppsUseLightTheme and returns None when unavailable.
    cfg.theme_schedule.mode = "windows".into();
    cfg.theme_schedule.day_start = "99:99".into();
    cfg.theme_schedule.night_start = "bad".into();
    cfg.normalize();
    assert_eq!(cfg.theme_schedule.day_start, "06:30");
    assert_eq!(cfg.theme_schedule.night_start, "18:30");
    assert_eq!(
        cfg.theme_schedule.effective_slot(12 * 60, Some(true)),
        Some(ScheduleSlot::Day)
    );
    assert_eq!(
        cfg.theme_schedule.effective_slot(12 * 60, Some(false)),
        Some(ScheduleSlot::Night)
    );
    assert_eq!(cfg.theme_schedule.effective_slot(12 * 60, None), None);
}

#[test]
fn kb28_upsert_window_rule_inserts_updates_preserves_fields_and_filters_desk() {
    let dir = TempDir::new("upsert_rule");
    let cfg_path = dir.path().join("sub").join("config.json");
    let seed = json!({
        "theme": "liquid-glass",
        "wm": {
            "workspaces": ["0", "0-1", " 1 ", "1", "2"],
            "workspace_monitors": {
                "0": "primary",
                "0-2": "secondary",
                " 2 ": " primary "
            }
        }
    });
    std::fs::create_dir_all(cfg_path.parent().expect("parent dir")).expect("mkdir parent");
    std::fs::write(
        &cfg_path,
        serde_json::to_string_pretty(&seed).expect("serialize seed"),
    )
    .expect("write seed");

    let first_rule = WindowRule {
        process: Some("notepad.exe".into()),
        action: Some("floating".into()),
        centered: Some(true),
        width: Some(900),
        height: Some(600),
        border: Some(false),
        sticky: Some(true),
        ..Default::default()
    };
    let updated_first =
        Config::upsert_window_rule_file(&cfg_path, &first_rule).expect("insert rule");
    assert!(!updated_first);

    // Updating the same process without `.exe` and with different case updates in place
    // and keeps untouched rule fields intact.
    let update_rule = WindowRule {
        process: Some("NOTEPAD".into()),
        action: Some("tiling".into()),
        workspace: Some("2".into()),
        ..Default::default()
    };
    let updated_second =
        Config::upsert_window_rule_file(&cfg_path, &update_rule).expect("update rule");
    assert!(updated_second);

    let cfg = Config::try_load_from(&cfg_path).expect("reload config after upsert");
    assert_eq!(cfg.theme, "liquid-glass");
    assert_eq!(cfg.wm.rules.len(), 1);
    let r = &cfg.wm.rules[0];
    assert_eq!(r.action.as_deref(), Some("tiling"));
    assert_eq!(r.workspace.as_deref(), Some("2"));
    assert_eq!(r.centered, Some(true));
    assert_eq!(r.width, Some(900));
    assert_eq!(r.height, Some(600));
    assert_eq!(r.border, Some(false));
    assert_eq!(r.sticky, Some(true));

    // H01 invariant: 0 Desk names must be stripped from workspaces and workspace_monitors.
    assert_eq!(cfg.wm.workspaces, vec!["1", "2"]);
    assert!(cfg.wm.workspaces.iter().all(|w| !is_desk_name(w)));
    assert!(!cfg.wm.workspace_monitors.contains_key("0"));
    assert!(!cfg.wm.workspace_monitors.contains_key("0-2"));
    assert_eq!(
        cfg.wm.workspace_monitors.get("2").map(String::as_str),
        Some("primary")
    );

    // Invalid rules return Err and leave the file unchanged.
    let before = std::fs::read_to_string(&cfg_path).expect("read before invalid");
    assert!(Config::upsert_window_rule_file(&cfg_path, &WindowRule::default()).is_err());
    assert!(Config::upsert_window_rule_file(
        &cfg_path,
        &WindowRule {
            process: Some("calc.exe".into()),
            ..Default::default()
        },
    )
    .is_err());
    assert_eq!(
        std::fs::read_to_string(&cfg_path).expect("read after invalid"),
        before
    );
}

#[test]
fn kb210_reload_updates_appstate_lang_borders_viz_gate_and_coalesces_toast_dirty() {
    let state = AppState::new(Config::default());
    let mut cfg = Config {
        language: "vi".into(),
        visualizer_enabled: true,
        ..Default::default()
    };
    cfg.bar_modules.visualizer = true;
    cfg.borders.enabled = Some(false);
    cfg.normalize();

    state.update_config(cfg.clone());
    assert_eq!(state.lang(), Lang::Vi);
    assert!(state.viz_wanted());
    assert_eq!(
        state.live_borders_cfg.read().expect("live borders").enabled,
        Some(false)
    );

    // Fullscreen pause blocks viz_wanted even when config requests visualizer.
    state.set_fullscreen_paused(true);
    assert!(!state.viz_wanted());
    state.update_config(cfg);
    assert!(!state.viz_wanted());
    state.set_fullscreen_paused(false);
    // Re-applying config restores viz_wanted cleanly after fullscreen ends.
    let mut cfg_en = Config {
        language: "en".into(),
        visualizer_enabled: true,
        ..Default::default()
    };
    cfg_en.bar_modules.visualizer = true;
    state.update_config(cfg_en);
    assert_eq!(state.lang(), Lang::En);
    assert!(state.viz_wanted());

    // Toast bitwise coalescing preserves concurrent dirty flags and exposes EN/VI strings.
    let _ = state.take_dirty();
    state.notify(DIRTY_WM | DIRTY_THEME);
    state.set_toast(format_rule_saved(Lang::Vi, "Floating", false), false, 2400);
    let dirty = state.take_dirty();
    assert_ne!(dirty & DIRTY_WM, 0);
    assert_ne!(dirty & DIRTY_THEME, 0);
    assert_ne!(dirty & DIRTY_TOAST, 0);
    assert_eq!(state.pending_dirty.load(Ordering::Acquire), 0);

    let msg = state
        .toast
        .read()
        .expect("read toast")
        .clone()
        .expect("toast present");
    assert!(!msg.is_error);
    assert_eq!(msg.text, format_rule_saved(Lang::Vi, "Floating", false));

    for lang in [Lang::En, Lang::Vi] {
        let s = strings(lang);
        assert!(!s.toast_try_mode.trim().is_empty());
        assert!(!s.toast_cfg_err.trim().is_empty());
        assert!(!format_rule_saved(lang, "Floating", true).trim().is_empty());
        assert!(!format_rule_save_err(lang, "io").trim().is_empty());
        assert!(!audio_mute_msg(lang, true).trim().is_empty());
        assert!(!audio_mute_msg(lang, false).trim().is_empty());
        assert!(!audio_mic_mute_msg(lang, true).trim().is_empty());
        assert!(!audio_mic_mute_msg(lang, false).trim().is_empty());
    }
    assert_ne!(
        strings(Lang::En).toast_try_mode,
        strings(Lang::Vi).toast_try_mode
    );
    assert_ne!(
        strings(Lang::En).toast_cfg_err,
        strings(Lang::Vi).toast_cfg_err
    );
}
