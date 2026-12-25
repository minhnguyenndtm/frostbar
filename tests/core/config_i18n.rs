use frostbar::core::config::{expand_path, BorderConfig, Config, WmConfig};
use frostbar::core::i18n::{
    dow_long, dow_short, format_date_long, format_load_more, format_month_year,
    format_open_windows, format_tray_tip, format_wp_applied, format_wp_title, strings, Lang,
};
use frostbar::core::state::{AppState, DIRTY_BORDERS, DIRTY_VIZ, DIRTY_WM};

#[test]
fn config_ignores_legacy_glazewm_fields_and_clamps_bounds() {
    let mut cfg: Config = serde_json::from_str(
        r#"{"wm_mode":"glazewm","glazewm_port":7001,"bar_height":10,"bar_offset_y":99}"#,
    )
    .expect("parse legacy config");
    cfg.normalize();
    assert_eq!(cfg.bar_height, 24);
    assert_eq!(cfg.bar_offset_y, 32);
    assert!(cfg.borders_enabled());

    assert!(strings(Lang::En).toast_font_missing.contains("Nerd Font"));
    assert!(strings(Lang::Vi).toast_font_missing.contains("Nerd Font"));
}

#[test]
fn app_state_notify_coalesces_dirty_flags() {
    let st = AppState::new(Config::default());
    assert_eq!(st.take_dirty(), 0);
    st.notify(DIRTY_VIZ);
    st.notify(DIRTY_WM);
    st.notify(DIRTY_BORDERS);
    let flags = st.take_dirty();
    assert_eq!(flags, DIRTY_VIZ | DIRTY_WM | DIRTY_BORDERS);
    assert_eq!(st.take_dirty(), 0);
}

#[test]
fn config_normalize_clamps_wm_borders_and_handles_invalid_json_and_nan() {
    let fallback: Config = serde_json::from_str("{invalid json").unwrap_or_default();
    assert_eq!(fallback.bar_height, 32);

    let mut cfg = Config {
        font_family: "   ".into(),
        ..Config::default()
    };
    cfg.wm.inner_gap = -10;
    cfg.wm.outer_top = 999;
    cfg.wm.outer_right = -5;
    cfg.wm.outer_bottom = 200;
    cfg.wm.outer_left = 500;
    cfg.wm.workspaces = vec!["   ".into()];
    cfg.wm.terminal = "".into();
    cfg.wm
        .keybindings
        .insert("  Alt+X ".into(), " close ".into());
    cfg.wm.keybindings.insert("Alt+W".into(), "   ".into());
    cfg.wm.keybindings.insert("   ".into(), "close".into());
    cfg.borders.width = 0;
    cfg.borders.offset = -50;
    cfg.borders.radius = " ".into();
    cfg.borders.active_colors.clear();
    cfg.borders.inactive_color = "".into();
    cfg.borders.active_angle_deg = f32::NAN;

    cfg.normalize();

    assert!(!cfg.font_family.trim().is_empty());
    assert_eq!(cfg.wm.inner_gap, 0);
    assert_eq!(cfg.wm.outer_top, 128);
    assert_eq!(cfg.wm.outer_right, 0);
    assert_eq!(cfg.wm.outer_bottom, 128);
    assert_eq!(cfg.wm.outer_left, 128);
    assert_eq!(cfg.wm.workspaces, vec!["1", "2", "3", "4", "5", "6"]);
    assert_eq!(cfg.wm.terminal, "wt");
    assert_eq!(
        cfg.wm.keybindings.get("alt+x").map(String::as_str),
        Some("close")
    );
    assert_eq!(
        cfg.wm.keybindings.get("alt+w").map(String::as_str),
        Some("")
    );
    assert_eq!(cfg.wm.keybindings.len(), 2);
    assert_eq!(cfg.borders.width, 1);
    assert_eq!(cfg.borders.offset, -16);
    assert_eq!(cfg.borders.radius, "auto");
    assert!(!cfg.borders.active_colors.is_empty());
    assert!(!cfg.borders.inactive_color.is_empty());
    assert_eq!(cfg.borders.active_angle_deg, 45.0);
}

#[test]
fn config_try_load_and_state_update_config_work() {
    let dir = std::env::temp_dir().join(format!("frostbar-cfg-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("config.json");

    assert!(Config::try_load_from(&dir.join("missing.json")).is_err());

    std::fs::write(&path, "   ").expect("write empty");
    assert!(Config::try_load_from(&path).is_err());

    std::fs::write(&path, "{ broken json").expect("write broken");
    assert!(Config::try_load_from(&path).is_err());

    std::fs::write(
        &path,
        r#"{"language":"vi","bar_height":40,"bar_offset_y":10,"hide_taskbar":false,"borders":{"width":4}}"#,
    )
    .expect("write valid");
    let loaded = Config::try_load_from(&path).expect("try_load_from valid");
    let _ = std::fs::remove_dir_all(&dir);

    let st = AppState::new(Config::default());
    assert_eq!(st.lang(), Lang::En);
    assert_eq!(st.bar_metrics(), (32, 6));
    assert!(st.hide_taskbar());

    st.update_config(loaded);
    assert_eq!(st.lang(), Lang::Vi);
    assert_eq!(st.bar_metrics(), (40, 10));
    assert!(!st.hide_taskbar());
    assert_eq!(st.live_borders_cfg.read().expect("borders lock").width, 4);
}

#[test]
fn config_normalize_survives_infinities_int_extremes_whitespace_and_bad_json() {
    // f32 non-finite + i32 extremes on numeric fields.
    let mut cfg = Config {
        bar_height: i32::MAX,
        bar_offset_y: i32::MIN,
        wm: WmConfig {
            inner_gap: i32::MIN,
            outer_top: i32::MAX,
            outer_right: i32::MIN,
            outer_bottom: i32::MAX,
            outer_left: i32::MIN,
            ..WmConfig::default()
        },
        borders: BorderConfig {
            width: i32::MIN,
            offset: i32::MAX,
            active_angle_deg: f32::INFINITY,
            ..BorderConfig::default()
        },
        ..Config::default()
    };
    cfg.normalize();
    assert_eq!(cfg.bar_height, 48);
    assert_eq!(cfg.bar_offset_y, 0);
    assert_eq!(cfg.wm.inner_gap, 0);
    assert_eq!(cfg.wm.outer_top, 128);
    assert_eq!(cfg.wm.outer_right, 0);
    assert_eq!(cfg.wm.outer_bottom, 128);
    assert_eq!(cfg.wm.outer_left, 0);
    assert_eq!(cfg.borders.width, 1);
    assert_eq!(cfg.borders.offset, 16);
    assert_eq!(cfg.borders.active_angle_deg, 45.0);

    // f32::NEG_INFINITY through serde (also rejects as unparseable via normalize path).
    let mut neg = Config::default();
    neg.borders.active_angle_deg = f32::NEG_INFINITY;
    neg.normalize();
    assert_eq!(neg.borders.active_angle_deg, 45.0);

    // workspace_monitors with whitespace-padded keys/values.
    let mut ws = Config::default();
    ws.wm
        .workspace_monitors
        .insert("  1  ".into(), "  \\\\.\\DISPLAY2  ".into());
    ws.wm
        .workspace_monitors
        .insert("   ".into(), "DISPLAY3".into());
    ws.wm.workspace_monitors.insert("2".into(), "   ".into());
    ws.wm.normalize();
    assert_eq!(
        ws.wm.workspace_monitors.get("1").map(String::as_str),
        Some(r"\\.\DISPLAY2")
    );
    assert_eq!(ws.wm.workspace_monitors.len(), 1);
    assert!(ws.wm.workspaces.iter().any(|w| w == "1"));

    // Malformed JSON documents: "" / "null" / "{bad" error out.
    for bad in ["", "null", "{bad"] {
        let parsed: Result<Config, _> = serde_json::from_str(bad);
        assert!(parsed.is_err(), "expected error for {bad:?}");
    }
    // serde allows struct-from-sequence, so "[]" yields defaults instead of an error.
    let empty_seq: Config = serde_json::from_str("[]").expect("seq deserialization");
    assert_eq!(empty_seq.bar_height, 32);
    let fallback: Config = serde_json::from_str("{bad").unwrap_or_default();
    assert_eq!(fallback.bar_height, 32);

    // try_load_from on an empty file errors out.
    let dir = std::env::temp_dir().join(format!("frostbar-cfg-m22-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("empty.json");
    std::fs::write(&path, "").expect("write empty file");
    assert!(Config::try_load_from(&path).is_err());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn expand_path_and_i18n_formatters_cover_en_and_vi_edge_cases() {
    let profile = std::env::var("USERPROFILE").unwrap_or_default();
    if !profile.is_empty() {
        assert_eq!(expand_path("~"), profile);
        assert_eq!(expand_path("~/Walls"), format!("{profile}\\Walls"));
        assert_eq!(expand_path("~\\Walls"), format!("{profile}\\Walls"));
        assert_eq!(
            expand_path("%userprofile%\\Pics"),
            format!("{profile}\\Pics")
        );
        let default_wp = Config::default().resolved_wallpaper_dir();
        assert!(default_wp.starts_with(&profile));
    }
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        assert_eq!(expand_path("%localappdata%\\X"), format!("{local}\\X"));
    }

    for lang in [Lang::En, Lang::Vi] {
        for d in 0u16..=6 {
            assert!(!dow_short(lang, d).is_empty());
            assert!(!dow_long(lang, d).is_empty());
        }
        assert_eq!(dow_short(lang, 99), "");
        assert_eq!(dow_long(lang, 99), "");
        assert!(!format_date_long(lang, 1, 21, 12, 2026).is_empty());
        assert!(!format_month_year(lang, 12, 2026).is_empty());
        assert!(format_open_windows(lang, 3).contains('3'));
        assert!(format_wp_title(lang, 12).contains("12"));
        assert!(format_load_more(lang, 5).contains('5'));
        assert!(format_tray_tip(lang, 4).contains('4'));
        assert!(format_wp_applied(lang, "sky.png").contains("sky.png"));
    }
}
