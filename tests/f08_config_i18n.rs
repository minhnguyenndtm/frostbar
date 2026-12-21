use frostbar::config::{expand_path, Config};
use frostbar::i18n::{
    dow_long, dow_short, format_date_long, format_load_more, format_month_year,
    format_open_windows, format_tray_tip, format_wp_applied, format_wp_title, strings, Lang,
};
use frostbar::state::{AppState, DIRTY_BORDERS, DIRTY_GLAZEWM, DIRTY_VIZ};

#[test]
fn config_preserves_custom_port_and_clamps_bounds() {
    let mut cfg: Config =
        serde_json::from_str(r#"{"glazewm_port":7001,"bar_height":10,"bar_offset_y":99}"#)
            .expect("parse custom config");
    cfg.normalize();
    assert_eq!(cfg.glazewm_port, 7001);
    assert_eq!(cfg.bar_height, 24);
    assert_eq!(cfg.bar_offset_y, 32);

    assert!(strings(Lang::En).toast_font_missing.contains("Nerd Font"));
    assert!(strings(Lang::Vi).toast_font_missing.contains("Nerd Font"));
}

#[test]
fn app_state_notify_coalesces_dirty_flags() {
    let st = AppState::new(Config::default());
    assert_eq!(st.take_dirty(), 0);
    st.notify(DIRTY_VIZ);
    st.notify(DIRTY_GLAZEWM);
    st.notify(DIRTY_BORDERS);
    let flags = st.take_dirty();
    assert_eq!(flags, DIRTY_VIZ | DIRTY_GLAZEWM | DIRTY_BORDERS);
    assert_eq!(st.take_dirty(), 0);
}

#[test]
fn config_normalize_clamps_wm_borders_and_handles_invalid_json_and_nan() {
    let fallback: Config = serde_json::from_str("{invalid json").unwrap_or_default();
    assert_eq!(fallback.glazewm_port, 6123);

    let mut cfg = Config {
        glazewm_port: 0,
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
    cfg.borders.width = 0;
    cfg.borders.offset = -50;
    cfg.borders.radius = " ".into();
    cfg.borders.active_colors.clear();
    cfg.borders.inactive_color = "".into();
    cfg.borders.active_angle_deg = f32::NAN;

    cfg.normalize();

    assert_eq!(cfg.glazewm_port, 6123);
    assert!(!cfg.font_family.trim().is_empty());
    assert_eq!(cfg.wm.inner_gap, 0);
    assert_eq!(cfg.wm.outer_top, 128);
    assert_eq!(cfg.wm.outer_right, 0);
    assert_eq!(cfg.wm.outer_bottom, 128);
    assert_eq!(cfg.wm.outer_left, 128);
    assert_eq!(cfg.wm.workspaces, vec!["1", "2", "3", "4", "5", "6"]);
    assert_eq!(cfg.wm.terminal, "wt");
    assert_eq!(cfg.borders.width, 1);
    assert_eq!(cfg.borders.offset, -16);
    assert_eq!(cfg.borders.radius, "auto");
    assert!(!cfg.borders.active_colors.is_empty());
    assert!(!cfg.borders.inactive_color.is_empty());
    assert_eq!(cfg.borders.active_angle_deg, 45.0);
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
