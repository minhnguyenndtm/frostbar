use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{format_date_long, format_month_year, strings, Lang};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{local_systemtime, HitAction, HitRect, PopupState};

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0)
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap(y) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Sakamoto's algorithm: returns 0 = Monday .. 6 = Sunday
fn first_dow_monday(y: i32, m: u32) -> usize {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let mut yy = y;
    if m < 3 {
        yy -= 1;
    }
    let sun0 = (yy + yy / 4 - yy / 100 + yy / 400 + T[(m - 1) as usize] + 1).rem_euclid(7);
    ((sun0 + 6) % 7) as usize
}

pub fn render(
    ctx: &D2DContext,
    hwnd: windows::Win32::Foundation::HWND,
    lang: Lang,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let s = strings(lang);
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let st = local_systemtime();
    let time_str = format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond);
    let date_str = format_date_long(lang, st.wDayOfWeek, st.wDay, st.wMonth, st.wYear);
    let month_label = format_month_year(lang, popup.cal_month, popup.cal_year);

    surf.begin();
    let panel = D2D_RECT_F {
        left: 0.0,
        top: 0.0,
        right: w,
        bottom: h,
    };
    surf.fill_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BG);
    surf.stroke_rounded_rect(panel, theme::POPUP_RADIUS, theme::POPUP_BORDER, 1.0, None);

    // Header
    surf.draw_text(
        ctx,
        &time_str,
        D2D_RECT_F {
            left: 12.0,
            top: 10.0,
            right: w - 48.0,
            bottom: 36.0,
        },
        FontKind::Clock22,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &date_str,
        D2D_RECT_F {
            left: 12.0,
            top: 37.0,
            right: w - 48.0,
            bottom: 53.0,
        },
        FontKind::Small11,
        theme::TEXT_MUTED,
        TextAlign::Left,
    );

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 14.0,
        right: w - 12.0,
        bottom: 40.0,
    };
    surf.fill_rounded_rect(
        close_r,
        7.0,
        if is_hover(close_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(close_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icons::CLOSE,
        close_r,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: close_r,
        action: HitAction::ClosePopup,
        tooltip: None,
    });

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 60.0,
            right: w - 12.0,
            bottom: 61.0,
        },
        theme::BORDER_SUBTLE,
    );

    // Month nav
    let prev_r = D2D_RECT_F {
        left: 12.0,
        top: 70.0,
        right: 38.0,
        bottom: 96.0,
    };
    surf.fill_rounded_rect(
        prev_r,
        7.0,
        if is_hover(prev_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(prev_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icons::CHEV_L,
        prev_r,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: prev_r,
        action: HitAction::CalShiftMonth(-1),
        tooltip: None,
    });

    let next_r = D2D_RECT_F {
        left: w - 38.0,
        top: 70.0,
        right: w - 12.0,
        bottom: 96.0,
    };
    surf.fill_rounded_rect(
        next_r,
        7.0,
        if is_hover(next_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(next_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        icons::CHEV_R,
        next_r,
        FontKind::Icon13,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: next_r,
        action: HitAction::CalShiftMonth(1),
        tooltip: None,
    });

    let today_r = D2D_RECT_F {
        left: w - 98.0,
        top: 70.0,
        right: w - 42.0,
        bottom: 96.0,
    };
    surf.fill_rounded_rect(
        today_r,
        7.0,
        if is_hover(today_r) {
            theme::CARD_HOVER
        } else {
            theme::CARD_BG
        },
    );
    surf.stroke_rounded_rect(today_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
    surf.draw_text(
        ctx,
        s.today,
        today_r,
        FontKind::Small10,
        theme::TEXT,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: today_r,
        action: HitAction::CalToday,
        tooltip: None,
    });

    surf.draw_text(
        ctx,
        &month_label,
        D2D_RECT_F {
            left: 44.0,
            top: 70.0,
            right: today_r.left - 4.0,
            bottom: 96.0,
        },
        FontKind::Semi12,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );

    // 7x6 Calendar grid
    let grid_left = 12.0;
    let grid_top = 104.0;
    let cell_gap = 3.0;
    let cell_w = (w - 24.0 - cell_gap * 6.0) / 7.0;
    let cell_h = 28.0;

    for (c, &dname) in s.dow_headers.iter().enumerate() {
        let x = grid_left + (c as f32) * (cell_w + cell_gap);
        surf.draw_text(
            ctx,
            dname,
            D2D_RECT_F {
                left: x,
                top: grid_top,
                right: x + cell_w,
                bottom: grid_top + 20.0,
            },
            FontKind::Small10Semi,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
    }

    let start_offset = first_dow_monday(popup.cal_year, popup.cal_month);
    let dim = days_in_month(popup.cal_year, popup.cal_month);
    let (prev_y, prev_m) = if popup.cal_month == 1 {
        (popup.cal_year - 1, 12)
    } else {
        (popup.cal_year, popup.cal_month - 1)
    };
    let prev_dim = days_in_month(prev_y, prev_m);

    for idx in 0..42usize {
        let row = idx / 7;
        let col = idx % 7;
        let x = grid_left + (col as f32) * (cell_w + cell_gap);
        let y = grid_top + 22.0 + (row as f32) * (cell_h + cell_gap);
        let r = D2D_RECT_F {
            left: x,
            top: y,
            right: x + cell_w,
            bottom: y + cell_h,
        };

        let (day_num, other, is_today) = if idx < start_offset {
            (prev_dim - (start_offset - 1 - idx) as u32, true, false)
        } else if idx < start_offset + dim as usize {
            let d = (idx - start_offset + 1) as u32;
            let today = d == st.wDay as u32
                && popup.cal_month == st.wMonth as u32
                && popup.cal_year == st.wYear as i32;
            (d, false, today)
        } else {
            ((idx - start_offset - dim as usize + 1) as u32, true, false)
        };

        if is_today {
            surf.fill_gradient_rounded_rect(
                r,
                6.0,
                theme::rgba(56, 189, 248, 0.35),
                theme::rgba(129, 140, 248, 0.35),
                false,
            );
            surf.stroke_rounded_rect(r, 6.0, theme::rgba(125, 207, 255, 0.7), 1.0, None);
        }

        let txt_col = if is_today {
            theme::TEXT_BRIGHT
        } else if other {
            theme::TEXT_DIM
        } else {
            theme::TEXT
        };
        surf.draw_text(
            ctx,
            &day_num.to_string(),
            r,
            if is_today {
                FontKind::Bold12
            } else {
                FontKind::Small11
            },
            txt_col,
            TextAlign::Center,
        );
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}

#[cfg(test)]
mod tests {
    use super::{days_in_month, first_dow_monday, is_leap};

    #[test]
    fn leap_years_follow_gregorian_rules() {
        assert!(!is_leap(1900));
        assert!(is_leap(2000));
        assert!(is_leap(2024));
        assert!(!is_leap(2025));
    }

    #[test]
    fn days_in_month_covers_all_months_and_leap_february() {
        let expected = [31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
        for (index, days) in expected.iter().enumerate() {
            let month = index as u32 + 1;
            assert_eq!(days_in_month(2025, month), *days, "month {month}");
        }
        assert_eq!(days_in_month(2024, 2), 29);
        assert_eq!(days_in_month(2000, 2), 29);
        assert_eq!(days_in_month(1900, 2), 28);
        assert_eq!(days_in_month(2024, 0), 30);
        assert_eq!(days_in_month(2024, 13), 30);
    }

    #[test]
    fn first_dow_monday_matches_known_dates() {
        assert_eq!(first_dow_monday(2024, 1), 0);
        assert_eq!(first_dow_monday(2026, 12), 1);
        assert_eq!(first_dow_monday(2000, 2), 1);
    }
}
