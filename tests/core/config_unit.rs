use frostbar::core::config::{
    expand_path, parse_hhmm, resolve_schedule_slot, Config, ScheduleSlot, ThemeScheduleConfig,
};
use frostbar::core::i18n::Lang;

#[test]
fn smart_gaps_and_borders_default_false_when_missing() {
    let cfg: Config = serde_json::from_str(r#"{"language":"en"}"#).expect("parse minimal config");
    assert!(!cfg.wm.smart_gaps);
    assert!(!cfg.wm.smart_borders);
}

#[test]
fn config_example_json_parses_cleanly() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("presets/config.example.json");
    let cfg = Config::try_load_from(&path).expect("parse presets/config.example.json");
    assert_eq!(cfg.bar_position, "top");
    assert!(cfg.bar_hover_preview);
    assert!(!cfg.clipboard_history);
    assert!(!cfg.clipboard_win_v);
    assert!(!cfg.wm.workspace_alt_tab);
}

#[test]
fn parses_partial_json_and_expands_paths() {
    let mut cfg: Config =
        serde_json::from_str(r#"{"language":"vi","bar_height":99,"glazewm_port":0}"#)
            .expect("parse partial config");
    cfg.normalize();
    assert_eq!(cfg.lang(), Lang::Vi);
    assert_eq!(cfg.bar_height, 48);
    assert_eq!(cfg.font_family, "JetBrainsMono NF");
    assert!(cfg.hide_taskbar);
    assert!(cfg.visualizer_enabled);

    let missing_flags: Config = serde_json::from_str(r#"{"language":"en"}"#)
        .expect("parse config without smart gaps/borders");
    assert!(!missing_flags.wm.smart_gaps);
    assert!(!missing_flags.wm.smart_borders);
    assert!(!missing_flags.workspace_app_icons);

    let def = Config::default();
    assert_eq!(def.lang(), Lang::En);
    assert_eq!(def.theme, "frost");

    let mut unknown_theme = Config {
        theme: "does-not-exist".into(),
        ..Config::default()
    };
    unknown_theme.normalize();
    assert_eq!(unknown_theme.theme, "frost");

    let mut nord_theme = Config {
        theme: "Nord".into(),
        ..Config::default()
    };
    nord_theme.normalize();
    assert_eq!(nord_theme.theme, "nord");

    let expanded = expand_path("~/Pictures/Wallpapers");
    if let Ok(profile) = std::env::var("USERPROFILE") {
        assert!(expanded.starts_with(&profile));
        assert!(expand_path("%userprofile%\\Walls").starts_with(&profile));
    }
}

#[test]
fn theme_schedule_parse_hhmm_valid_and_invalid() {
    assert_eq!(parse_hhmm("00:00"), Some(0));
    assert_eq!(parse_hhmm("6:30"), Some(390));
    assert_eq!(parse_hhmm(" 06:30 "), Some(390));
    assert_eq!(parse_hhmm("18:30"), Some(1110));
    assert_eq!(parse_hhmm("23:59"), Some(1439));

    for bad in [
        "", "24:00", "12:60", "12:5", "ab:cd", "-1:00", "12:30:00", "0830",
    ] {
        assert_eq!(parse_hhmm(bad), None, "expected None for {bad:?}");
    }
}

#[test]
fn theme_schedule_resolve_slot_normal_and_wrap_around() {
    let day = parse_hhmm("06:30").unwrap();
    let night = parse_hhmm("18:30").unwrap();
    assert_eq!(resolve_schedule_slot(0, day, night), ScheduleSlot::Night);
    assert_eq!(
        resolve_schedule_slot(day - 1, day, night),
        ScheduleSlot::Night
    );
    assert_eq!(resolve_schedule_slot(day, day, night), ScheduleSlot::Day);
    assert_eq!(resolve_schedule_slot(720, day, night), ScheduleSlot::Day);
    assert_eq!(
        resolve_schedule_slot(night - 1, day, night),
        ScheduleSlot::Day
    );
    assert_eq!(
        resolve_schedule_slot(night, day, night),
        ScheduleSlot::Night
    );
    assert_eq!(resolve_schedule_slot(1439, day, night), ScheduleSlot::Night);
    // Wraps safely past midnight.
    assert_eq!(
        resolve_schedule_slot(1440 + day, day, night),
        ScheduleSlot::Day
    );

    // Wrap-around case: night_start < day_start (e.g. night 02:00..10:00).
    let late_day = parse_hhmm("10:00").unwrap();
    let early_night = parse_hhmm("02:00").unwrap();
    assert_eq!(
        resolve_schedule_slot(parse_hhmm("01:59").unwrap(), late_day, early_night),
        ScheduleSlot::Day
    );
    assert_eq!(
        resolve_schedule_slot(parse_hhmm("02:00").unwrap(), late_day, early_night),
        ScheduleSlot::Night
    );
    assert_eq!(
        resolve_schedule_slot(parse_hhmm("09:59").unwrap(), late_day, early_night),
        ScheduleSlot::Night
    );
    assert_eq!(
        resolve_schedule_slot(parse_hhmm("10:00").unwrap(), late_day, early_night),
        ScheduleSlot::Day
    );
    assert_eq!(
        resolve_schedule_slot(parse_hhmm("23:30").unwrap(), late_day, early_night),
        ScheduleSlot::Day
    );

    // Degenerate equal timestamps stay deterministic.
    assert_eq!(resolve_schedule_slot(0, 480, 480), ScheduleSlot::Day);
    assert_eq!(resolve_schedule_slot(720, 480, 480), ScheduleSlot::Day);
}

#[test]
fn theme_schedule_defaults_serde_and_normalize() {
    let def = Config::default();
    assert_eq!(def.theme_schedule, ThemeScheduleConfig::default());
    assert!(!def.theme_schedule.enabled);
    assert_eq!(def.theme_schedule.day_start, "06:30");
    assert_eq!(def.theme_schedule.night_start, "18:30");
    assert_eq!(def.theme_schedule.day_theme, "liquid-glass");
    assert_eq!(def.theme_schedule.day_appearance, "light");
    assert_eq!(def.theme_schedule.night_theme, "liquid-glass");
    assert_eq!(def.theme_schedule.night_appearance, "dark");
    assert_eq!(def.theme_schedule.current_slot(720), None);

    let mut cfg: Config = serde_json::from_str(
        r#"{"theme_schedule":{"enabled":true,"day_start":"7:05","night_start":"99:99","day_theme":"Nord","day_appearance":"INVALID","night_theme":"unknown","night_appearance":"DARK"}}"#,
    )
    .expect("parse partial theme_schedule");
    cfg.normalize();
    let s = &cfg.theme_schedule;
    assert!(s.enabled);
    assert_eq!(s.day_start, "07:05");
    assert_eq!(s.night_start, "18:30");
    assert_eq!(s.day_theme, "nord");
    assert_eq!(s.day_appearance, "auto");
    assert_eq!(s.night_theme, "frost");
    assert_eq!(s.night_appearance, "dark");
    assert_eq!(
        s.current_slot(parse_hhmm("07:04").unwrap()),
        Some(ScheduleSlot::Night)
    );
    assert_eq!(
        s.current_slot(parse_hhmm("07:05").unwrap()),
        Some(ScheduleSlot::Day)
    );
    assert_eq!(s.slot_target(ScheduleSlot::Day), ("nord", "auto"));
    assert_eq!(s.slot_target(ScheduleSlot::Night), ("frost", "dark"));
}

#[test]
fn wallpaper_slideshow_defaults_serde_and_clamp() {
    let def = Config::default();
    assert_eq!(def.wallpaper_slideshow_mins, 0);
    assert!(!def.wallpaper_slideshow_shuffle);

    let mut cfg: Config = serde_json::from_str(
        r#"{"wallpaper_slideshow_mins":9999,"wallpaper_slideshow_shuffle":true}"#,
    )
    .expect("parse slideshow config");
    cfg.normalize();
    assert_eq!(cfg.wallpaper_slideshow_mins, 1440);
    assert!(cfg.wallpaper_slideshow_shuffle);

    let partial: Config = serde_json::from_str(r#"{"language":"vi"}"#).expect("parse partial");
    assert_eq!(partial.wallpaper_slideshow_mins, 0);
    assert!(!partial.wallpaper_slideshow_shuffle);
}

#[test]
fn bar_autohide_defaults_false_and_deserializes() {
    assert!(!Config::default().bar_autohide);

    let partial: Config = serde_json::from_str(r#"{"language":"en"}"#).expect("parse partial");
    assert!(!partial.bar_autohide);

    let mut enabled: Config =
        serde_json::from_str(r#"{"bar_autohide":true}"#).expect("parse bar_autohide");
    enabled.normalize();
    assert!(enabled.bar_autohide);
}
