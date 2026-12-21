use frostbar::i18n::{format_date_long, format_month_year, format_wp_applied, strings, Lang};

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
}
