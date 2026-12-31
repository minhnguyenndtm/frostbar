use frostbar::core::i18n::{format_date_long, format_month_year, format_wp_applied, strings, Lang};

/// Every `&'static str` field and `dow_headers` of `Strings` (src/i18n.rs:7-73),
/// enumerated explicitly so a newly added field cannot silently stay empty.
const STRINGS_TEXT_FIELDS: &[&str] = &[
    "ws_prev_tip",
    "wm_resume_tip",
    "mode_exit_tip",
    "tiling_toggle_tip",
    "more_windows_tip",
    "open_calendar_tip",
    "media_prev_tip",
    "media_pause_tip",
    "media_play_tip",
    "media_next_tip",
    "bt_on_tip",
    "bt_off_tip",
    "bt_toggle_tip",
    "wallpapers_tip",
    "control_tip",
    "notif_tip",
    "tray_collapse_tip",
    "cpu_tip",
    "vol_tip",
    "app_fallback",
    "today",
    "control_title",
    "quick_controls",
    "dnd",
    "caffeine",
    "caffeine_tip",
    "dark",
    "light",
    "screenshot",
    "notifications",
    "settings",
    "windows_mode",
    "bt_status_on",
    "bt_status_off",
    "bt_label",
    "brightness_label",
    "playback_label",
    "mic_label",
    "power_plan_label",
    "power_section",
    "lock",
    "sleep",
    "restart",
    "shutdown",
    "confirm",
    "sys_title",
    "no_windows",
    "wp_all",
    "wp_search_placeholder",
    "wp_empty_hint",
    "palette_placeholder",
    "palette_empty",
    "palette_hint",
    "palette_mode_all",
    "palette_mode_win",
    "palette_mode_cmd",
    "palette_mode_ws",
    "palette_mode_shell",
    "toast_bt_on",
    "toast_bt_off",
    "toast_bt_err",
    "toast_bt_missing",
    "toast_dnd_on",
    "toast_dnd_off",
    "toast_theme",
    "toast_theme_applied",
    "toast_wp_missing",
    "toast_wp_webp_err",
    "toast_wp_png_err",
    "toast_wp_api_err",
    "toast_font_missing",
    "toast_cfg_reloaded",
    "toast_cfg_err",
    "toast_cfg_bad_keys",
    "toast_caffeine_on",
    "toast_caffeine_off",
    "toast_caffeine_err",
    "toast_copied",
    "tab_controls",
    "tab_mixer",
    "mixer_empty",
    "pomodoro_tip",
    "muted_short",
    "clip_color_badge",
    "opt_top",
    "opt_bottom",
    "opt_auto",
];

#[test]
fn every_strings_text_field_is_non_empty_for_en_and_vi() {
    for lang in [Lang::En, Lang::Vi] {
        let s = strings(lang);
        let non_empty = [
            s.ws_prev_tip,
            s.wm_resume_tip,
            s.mode_exit_tip,
            s.tiling_toggle_tip,
            s.more_windows_tip,
            s.open_calendar_tip,
            s.media_prev_tip,
            s.media_pause_tip,
            s.media_play_tip,
            s.media_next_tip,
            s.bt_on_tip,
            s.bt_off_tip,
            s.bt_toggle_tip,
            s.wallpapers_tip,
            s.control_tip,
            s.notif_tip,
            s.tray_collapse_tip,
            s.cpu_tip,
            s.vol_tip,
            s.app_fallback,
            s.today,
            s.control_title,
            s.quick_controls,
            s.dnd,
            s.caffeine,
            s.caffeine_tip,
            s.dark,
            s.light,
            s.screenshot,
            s.notifications,
            s.settings,
            s.windows_mode,
            s.bt_status_on,
            s.bt_status_off,
            s.bt_label,
            s.brightness_label,
            s.playback_label,
            s.mic_label,
            s.power_plan_label,
            s.power_section,
            s.lock,
            s.sleep,
            s.restart,
            s.shutdown,
            s.confirm,
            s.sys_title,
            s.no_windows,
            s.wp_all,
            s.wp_search_placeholder,
            s.wp_empty_hint,
            s.palette_placeholder,
            s.palette_empty,
            s.palette_hint,
            s.palette_mode_all,
            s.palette_mode_win,
            s.palette_mode_cmd,
            s.palette_mode_ws,
            s.palette_mode_shell,
            s.toast_bt_on,
            s.toast_bt_off,
            s.toast_bt_err,
            s.toast_bt_missing,
            s.toast_dnd_on,
            s.toast_dnd_off,
            s.toast_theme,
            s.toast_theme_applied,
            s.toast_wp_missing,
            s.toast_wp_webp_err,
            s.toast_wp_png_err,
            s.toast_wp_api_err,
            s.toast_font_missing,
            s.toast_cfg_reloaded,
            s.toast_cfg_err,
            s.toast_cfg_bad_keys,
            s.toast_caffeine_on,
            s.toast_caffeine_off,
            s.toast_caffeine_err,
            s.toast_copied,
            s.tab_controls,
            s.tab_mixer,
            s.mixer_empty,
            s.pomodoro_tip,
            s.muted_short,
            s.clip_color_badge,
            s.opt_top,
            s.opt_bottom,
            s.opt_auto,
        ];
        assert_eq!(
            non_empty.len(),
            STRINGS_TEXT_FIELDS.len(),
            "field list drift vs src/i18n.rs Strings struct"
        );
        for (i, text) in non_empty.iter().enumerate() {
            assert!(
                !text.is_empty(),
                "Strings.{:?} is empty for {lang:?}",
                STRINGS_TEXT_FIELDS[i]
            );
        }
        for h in s.dow_headers {
            assert!(!h.is_empty(), "dow_headers empty entry for {lang:?}");
        }
        assert_eq!(s.dow_headers.len(), 7);
    }
}

#[test]
fn en_and_vi_strings_non_empty() {
    for lang in [Lang::En, Lang::Vi] {
        let s = strings(lang);
        assert!(!s.control_title.is_empty());
        assert!(!s.wp_all.is_empty());
        assert!(!s.today.is_empty());
        assert!(!s.toast_font_missing.is_empty());
        assert!(!format_month_year(lang, 12, 2026).is_empty());
        assert!(!format_date_long(lang, 0, 20, 12, 2026).is_empty());
        assert!(!format_wp_applied(lang, "sky.png").is_empty());
    }
    assert_eq!(strings(Lang::En).wp_all, "All");
    assert_eq!(strings(Lang::Vi).wp_all, "Tất cả");
    let en = strings(Lang::En);
    let vi = strings(Lang::Vi);
    assert_eq!(en.control_tip, "Control Center");
    assert_eq!(en.control_title, "Control");
    assert_eq!(en.dark, "Dark");
    assert_eq!(en.light, "Light");
    assert_eq!(en.power_plan_label, "POWER PLAN");
    assert_ne!(en.control_tip, vi.control_tip);
    assert_ne!(en.control_title, vi.control_title);
    assert_ne!(en.dark, vi.dark);
    assert_ne!(en.light, vi.light);
    assert_ne!(en.power_plan_label, vi.power_plan_label);
}

#[test]
fn lang_toggle_and_as_str_round_trip() {
    assert_eq!(Lang::En.as_str(), "en");
    assert_eq!(Lang::Vi.as_str(), "vi");
    assert_eq!(Lang::En.toggle(), Lang::Vi);
    assert_eq!(Lang::Vi.toggle(), Lang::En);
    assert_eq!(Lang::En.toggle().toggle(), Lang::En);
}
