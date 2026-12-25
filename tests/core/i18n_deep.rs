use frostbar::core::i18n::{
    dow_long, dow_short, format_date_long, format_load_more, format_month_year,
    format_open_windows, format_tray_tip, format_wp_applied, format_wp_title, strings, Lang,
};

const EN_MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

const ALL_LANGS: [Lang; 2] = [Lang::En, Lang::Vi];

#[test]
fn strings_are_non_empty_and_differ_between_languages() {
    for lang in ALL_LANGS {
        let s = strings(lang);
        assert!(!s.today.is_empty());
        assert!(!s.quick_controls.is_empty());
        assert!(!s.lock.is_empty());
        assert!(!s.palette_empty.is_empty());
        assert!(!s.toast_theme.is_empty());
        assert_eq!(s.dow_headers.len(), 7);
        for header in s.dow_headers {
            assert!(!header.is_empty());
        }
    }

    let en = strings(Lang::En);
    let vi = strings(Lang::Vi);
    assert_ne!(en.today, vi.today);
    assert_ne!(en.quick_controls, vi.quick_controls);
    assert_ne!(en.lock, vi.lock);
    assert_ne!(en.palette_empty, vi.palette_empty);
    assert_ne!(en.toast_theme, vi.toast_theme);
    assert_ne!(en.dow_headers, vi.dow_headers);
}

#[test]
fn dow_short_covers_all_days_and_out_of_range() {
    let en = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    let vi = ["CN", "T2", "T3", "T4", "T5", "T6", "T7"];

    for d in 0u16..=6 {
        assert_eq!(dow_short(Lang::En, d), en[d as usize]);
        assert_eq!(dow_short(Lang::Vi, d), vi[d as usize]);
    }
    for lang in ALL_LANGS {
        assert_eq!(dow_short(lang, 7), "");
        assert_eq!(dow_short(lang, 99), "");
        assert_eq!(dow_short(lang, u16::MAX), "");
    }
}

#[test]
fn dow_long_covers_all_days_and_out_of_range() {
    let en = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    let vi = [
        "Chủ nhật",
        "Thứ hai",
        "Thứ ba",
        "Thứ tư",
        "Thứ năm",
        "Thứ sáu",
        "Thứ bảy",
    ];

    for d in 0u16..=6 {
        assert_eq!(dow_long(Lang::En, d), en[d as usize]);
        assert_eq!(dow_long(Lang::Vi, d), vi[d as usize]);
    }
    for lang in ALL_LANGS {
        assert_eq!(dow_long(lang, 7), "");
        assert_eq!(dow_long(lang, 99), "");
        assert_eq!(dow_long(lang, u16::MAX), "");
    }
}

#[test]
fn format_date_long_handles_normal_and_boundary_values() {
    assert_eq!(
        format_date_long(Lang::En, 1, 21, 12, 2026),
        "Monday, December 21, 2026"
    );
    assert_eq!(
        format_date_long(Lang::Vi, 1, 21, 12, 2026),
        "Thứ hai, 21 tháng 12, 2026"
    );

    // Day zero-padding.
    assert_eq!(
        format_date_long(Lang::En, 0, 1, 1, 2026),
        "Sunday, January 01, 2026"
    );
    assert_eq!(
        format_date_long(Lang::Vi, 0, 1, 1, 2026),
        "Chủ nhật, 01 tháng 1, 2026"
    );

    // Zero day and year boundaries.
    assert_eq!(
        format_date_long(Lang::En, 6, 0, 6, 0),
        "Saturday, June 00, 0"
    );
    assert_eq!(
        format_date_long(Lang::Vi, 6, 0, 6, 0),
        "Thứ bảy, 00 tháng 6, 0"
    );

    // Out-of-range day of week (blank name) and month 0 (saturates to January).
    assert_eq!(
        format_date_long(Lang::En, 7, 5, 0, 2026),
        ", January 05, 2026"
    );
    assert_eq!(
        format_date_long(Lang::Vi, 7, 5, 0, 2026),
        ", 05 tháng 0, 2026"
    );

    // Max u16 inputs stay deterministic.
    assert_eq!(format_date_long(Lang::En, 99, 99, 13, 2026), ",  99, 2026");
    assert_eq!(
        format_date_long(Lang::Vi, 99, 99, 13, 2026),
        ", 99 tháng 13, 2026"
    );
    // Month beyond 12 yields an empty month name; the numeric fields still render.
    assert_eq!(
        format_date_long(Lang::En, 1, u16::MAX, u16::MAX, u16::MAX),
        "Monday,  65535, 65535"
    );
}

#[test]
fn format_month_year_covers_all_months_and_out_of_range() {
    for month in 1u32..=12 {
        assert_eq!(
            format_month_year(Lang::En, month, 2026),
            format!("{} 2026", EN_MONTHS[(month - 1) as usize])
        );
        assert_eq!(
            format_month_year(Lang::Vi, month, 2026),
            format!("Tháng {month}, 2026")
        );
    }

    // Out-of-range months.
    assert_eq!(format_month_year(Lang::En, 0, 2026), "January 2026");
    assert_eq!(format_month_year(Lang::En, 13, 2026), " 2026");
    assert_eq!(format_month_year(Lang::Vi, 0, 2026), "Tháng 0, 2026");
    assert_eq!(format_month_year(Lang::Vi, 13, 2026), "Tháng 13, 2026");

    // Negative and zero years are formatted verbatim.
    assert_eq!(format_month_year(Lang::En, 1, 0), "January 0");
    assert_eq!(format_month_year(Lang::En, 12, -1), "December -1");
    assert_eq!(format_month_year(Lang::Vi, 12, -1), "Tháng 12, -1");
}

#[test]
fn format_open_windows_counts() {
    for (count, suffix) in [(0usize, "0"), (1, "1"), (5, "5")] {
        assert_eq!(
            format_open_windows(Lang::En, count),
            format!("OPEN WINDOWS ({suffix})")
        );
        assert_eq!(
            format_open_windows(Lang::Vi, count),
            format!("CỬA SỔ ĐANG MỞ ({suffix})")
        );
    }
}

#[test]
fn format_wp_title_counts() {
    for (count, suffix) in [(0usize, "0"), (1, "1"), (42, "42")] {
        assert_eq!(
            format_wp_title(Lang::En, count),
            format!("Wallpapers ({suffix})")
        );
        assert_eq!(
            format_wp_title(Lang::Vi, count),
            format!("Hình nền ({suffix} ảnh)")
        );
    }
}

#[test]
fn format_load_more_counts() {
    for (rem, suffix) in [(0usize, "0"), (1, "1"), (25, "25")] {
        assert_eq!(
            format_load_more(Lang::En, rem),
            format!("Load more ({suffix} remaining)")
        );
        assert_eq!(
            format_load_more(Lang::Vi, rem),
            format!("Xem thêm ({suffix} ảnh còn lại)")
        );
    }
}

#[test]
fn format_tray_tip_counts() {
    for (count, suffix) in [(0usize, "0"), (1, "1"), (12, "12")] {
        assert_eq!(
            format_tray_tip(Lang::En, count),
            format!("System tray ({suffix})")
        );
        assert_eq!(
            format_tray_tip(Lang::Vi, count),
            format!("Khay hệ thống ({suffix})")
        );
    }
}

#[test]
fn format_wp_applied_includes_ascii_and_unicode_names() {
    let name = "ảnh nền mùa thu 🌄.png";
    assert_eq!(
        format_wp_applied(Lang::En, name),
        format!("Wallpaper set: {name}")
    );
    assert_eq!(
        format_wp_applied(Lang::Vi, name),
        format!("Đã đổi hình nền: {name}")
    );

    assert_eq!(format_wp_applied(Lang::En, ""), "Wallpaper set: ");
    assert_eq!(
        format_wp_applied(Lang::Vi, "sky.png"),
        "Đã đổi hình nền: sky.png"
    );
}
