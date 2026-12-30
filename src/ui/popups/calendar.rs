use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_HOME, VK_LEFT, VK_NEXT, VK_PRIOR, VK_RIGHT, VK_UP,
};

use crate::core::i18n::{
    format_cal_notes_count, format_date_long, format_month_year, strings, Lang,
};
use crate::core::theme::{self, icons};
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign,
};
use crate::ui::ime;
use crate::ui::{local_systemtime, HitAction, HitRect, PopupState, UiShell};

pub const MAX_CAL_NOTE_DAYS: usize = 365;
pub const MAX_CAL_NOTES_PER_DAY: usize = 20;
pub const MAX_CAL_NOTE_CHARS: usize = 120;
pub const MIN_CAL_YEAR: i32 = 1970;
pub const MAX_CAL_YEAR: i32 = 2199;

pub type CalendarNotes = BTreeMap<String, Vec<String>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalendarKeyNav {
    ShiftDays(i32),
    ShiftMonths(i32),
    JumpToday,
}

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

/// Howard Hinnant's proleptic Gregorian days-since-1970-01-01 conversion.
fn days_from_civil(y: i32, m: u32, d: u32) -> i32 {
    let y = y - i32::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u32;
    let m_adj = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * m_adj + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe as i32 - 719_468
}

fn civil_from_days(z: i32) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i32 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = y + i32::from(m <= 2);
    (y, m, d)
}

fn clamp_date(year: i32, month: u32, day: u32) -> (i32, u32, u32) {
    let y = year.clamp(MIN_CAL_YEAR, MAX_CAL_YEAR);
    let m = month.clamp(1, 12);
    let d = day.clamp(1, days_in_month(y, m));
    (y, m, d)
}

pub fn shift_date_days(year: i32, month: u32, day: u32, delta_days: i32) -> (i32, u32, u32) {
    let (y, m, d) = clamp_date(year, month, day);
    let min_days = days_from_civil(MIN_CAL_YEAR, 1, 1);
    let max_days = days_from_civil(MAX_CAL_YEAR, 12, 31);
    let target = days_from_civil(y, m, d)
        .saturating_add(delta_days)
        .clamp(min_days, max_days);
    civil_from_days(target)
}

pub fn shift_date_months(year: i32, month: u32, day: u32, delta_months: i32) -> (i32, u32, u32) {
    let (y, m, d) = clamp_date(year, month, day);
    let min_total = MIN_CAL_YEAR * 12;
    let max_total = MAX_CAL_YEAR * 12 + 11;
    let total = (y * 12 + (m as i32 - 1))
        .saturating_add(delta_months)
        .clamp(min_total, max_total);
    let ny = total / 12;
    let nm = (total % 12 + 1) as u32;
    let nd = d.min(days_in_month(ny, nm));
    (ny, nm, nd)
}

/// Resolves keyboard date navigation for `PopupKind::Calendar`.
/// Arrows and `Home` only fire when both the note input and IME composition are empty.
/// `PageUp`/`PageDown` and `Ctrl+T`/`Alt+T` fire whenever IME is not composing.
pub fn resolve_calendar_nav_key(
    vk: u16,
    ctrl: bool,
    alt: bool,
    shift: bool,
    input_empty: bool,
    ime_composing: bool,
) -> Option<CalendarKeyNav> {
    if ime_composing || shift {
        return None;
    }
    if vk == b'T' as u16 && (ctrl ^ alt) {
        return Some(CalendarKeyNav::JumpToday);
    }
    if ctrl || alt {
        return None;
    }
    match vk {
        v if v == VK_PRIOR.0 => Some(CalendarKeyNav::ShiftMonths(-1)),
        v if v == VK_NEXT.0 => Some(CalendarKeyNav::ShiftMonths(1)),
        v if input_empty && v == VK_LEFT.0 => Some(CalendarKeyNav::ShiftDays(-1)),
        v if input_empty && v == VK_RIGHT.0 => Some(CalendarKeyNav::ShiftDays(1)),
        v if input_empty && v == VK_UP.0 => Some(CalendarKeyNav::ShiftDays(-7)),
        v if input_empty && v == VK_DOWN.0 => Some(CalendarKeyNav::ShiftDays(7)),
        v if input_empty && v == VK_HOME.0 => Some(CalendarKeyNav::JumpToday),
        _ => None,
    }
}

pub fn apply_calendar_nav(
    popup: &mut PopupState,
    nav: CalendarKeyNav,
    today: (i32, u32, u32),
) -> bool {
    let next = match nav {
        CalendarKeyNav::ShiftDays(delta) => {
            let (y, m, d) = popup.cal_selected;
            shift_date_days(y, m, d, delta)
        }
        CalendarKeyNav::ShiftMonths(delta) => {
            shift_date_months(popup.cal_year, popup.cal_month, popup.cal_selected.2, delta)
        }
        CalendarKeyNav::JumpToday => {
            let (y, m, d) = today;
            clamp_date(y, m, d)
        }
    };
    let changed =
        popup.cal_selected != next || popup.cal_year != next.0 || popup.cal_month != next.1;
    popup.cal_year = next.0;
    popup.cal_month = next.1;
    popup.cal_selected = next;
    if changed {
        popup.cal_notes_scroll_y = 0.0;
    }
    changed
}

/// `%LOCALAPPDATA%\frostbar\calendar_notes.json`, falling back to
/// `%USERPROFILE%\.config\frostbar\calendar_notes.json`.
pub fn calendar_notes_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local)
            .join("frostbar")
            .join("calendar_notes.json");
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile)
            .join(".config")
            .join("frostbar")
            .join("calendar_notes.json");
    }
    PathBuf::from(".config")
        .join("frostbar")
        .join("calendar_notes.json")
}

pub fn format_date_key(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

pub fn is_valid_date_key(key: &str) -> bool {
    let bytes = key.as_bytes();
    if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
        return false;
    }
    let Ok(year) = key[0..4].parse::<i32>() else {
        return false;
    };
    let Ok(month) = key[5..7].parse::<u32>() else {
        return false;
    };
    let Ok(day) = key[8..10].parse::<u32>() else {
        return false;
    };
    (1..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
}

pub fn sanitize_calendar_note(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_CAL_NOTE_CHARS * 4));
    for ch in raw.chars() {
        if ch == '\r' || ch == '\n' || ch == '\t' {
            cleaned.push(' ');
        } else if !ch.is_control() {
            cleaned.push(ch);
        }
    }
    cleaned
        .trim()
        .chars()
        .take(MAX_CAL_NOTE_CHARS)
        .collect::<String>()
        .trim_end()
        .to_string()
}

pub fn normalize_calendar_notes(raw: CalendarNotes) -> CalendarNotes {
    let mut out = CalendarNotes::new();
    for (key, items) in raw.into_iter().rev() {
        if out.len() >= MAX_CAL_NOTE_DAYS {
            break;
        }
        if !is_valid_date_key(&key) {
            continue;
        }
        let cleaned: Vec<String> = items
            .into_iter()
            .map(|s| sanitize_calendar_note(&s))
            .filter(|s| !s.is_empty())
            .take(MAX_CAL_NOTES_PER_DAY)
            .collect();
        if !cleaned.is_empty() {
            out.insert(key, cleaned);
        }
    }
    out
}

pub fn load_calendar_notes_from(path: &Path) -> CalendarNotes {
    let Ok(bytes) = std::fs::read(path) else {
        return CalendarNotes::new();
    };
    let Ok(parsed) = serde_json::from_slice::<CalendarNotes>(&bytes) else {
        return CalendarNotes::new();
    };
    normalize_calendar_notes(parsed)
}

pub fn save_calendar_notes_to(path: &Path, notes: &CalendarNotes) -> std::io::Result<()> {
    let normalized = normalize_calendar_notes(notes.clone());
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_vec_pretty(&normalized).map_err(std::io::Error::other)?;
    crate::core::write_file_atomic(path, &json)
}

pub fn add_calendar_note(notes: &mut CalendarNotes, date_key: &str, raw_text: &str) -> bool {
    if !is_valid_date_key(date_key) {
        return false;
    }
    let text = sanitize_calendar_note(raw_text);
    if text.is_empty() {
        return false;
    }
    if let Some(list) = notes.get_mut(date_key) {
        if list.len() >= MAX_CAL_NOTES_PER_DAY {
            return false;
        }
        list.push(text);
        return true;
    }
    if notes.len() >= MAX_CAL_NOTE_DAYS {
        if let Some(oldest) = notes.keys().next().cloned() {
            notes.remove(&oldest);
        }
    }
    notes.insert(date_key.to_string(), vec![text]);
    true
}

pub fn delete_calendar_note(notes: &mut CalendarNotes, date_key: &str, index: usize) -> bool {
    let Some(list) = notes.get_mut(date_key) else {
        return false;
    };
    if index >= list.len() {
        return false;
    }
    list.remove(index);
    if list.is_empty() {
        notes.remove(date_key);
    }
    true
}

pub fn draw_content(ctx: &D2DContext, surf: &LayeredSurface, lang: Lang, popup: &mut PopupState) {
    draw_content_with_toast(ctx, surf, lang, popup, None);
}

pub fn draw_content_with_toast(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    lang: Lang,
    popup: &mut PopupState,
    toast: Option<&crate::core::state::ToastMessage>,
) {
    let s = strings(lang);
    let th = theme::active();
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let st = local_systemtime();
    let time_str = format!("{:02}:{:02}:{:02}", st.wHour, st.wMinute, st.wSecond);
    let date_str = format_date_long(lang, st.wDayOfWeek, st.wDay, st.wMonth, st.wYear);
    let month_label = format_month_year(lang, popup.cal_month, popup.cal_year);

    crate::ui::popups::common::draw_panel(surf, w, h);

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
        th.text_bright,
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
        th.text_muted,
        TextAlign::Left,
    );

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 14.0,
        right: w - 12.0,
        bottom: 40.0,
    };
    crate::ui::popups::common::draw_icon_btn(
        ctx,
        surf,
        &mut popup.hits,
        close_r,
        icons::CLOSE,
        is_hover(close_r),
        HitAction::ClosePopup,
    );

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 60.0,
            right: w - 12.0,
            bottom: 61.0,
        },
        th.border_subtle,
    );

    // Month nav
    let prev_r = D2D_RECT_F {
        left: 12.0,
        top: 70.0,
        right: 38.0,
        bottom: 96.0,
    };
    if th.liquid_glass {
        surf.draw_glass_control(
            prev_r,
            13.0,
            if is_hover(prev_r) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(
            prev_r,
            7.0,
            if is_hover(prev_r) {
                th.card_hover
            } else {
                th.card_bg
            },
        );
        surf.stroke_rounded_rect(prev_r, 7.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        icons::CHEV_L,
        prev_r,
        FontKind::Icon13,
        th.text,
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
    if th.liquid_glass {
        surf.draw_glass_control(
            next_r,
            13.0,
            if is_hover(next_r) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(
            next_r,
            7.0,
            if is_hover(next_r) {
                th.card_hover
            } else {
                th.card_bg
            },
        );
        surf.stroke_rounded_rect(next_r, 7.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        icons::CHEV_R,
        next_r,
        FontKind::Icon13,
        th.text,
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
    if th.liquid_glass {
        surf.draw_glass_control(
            today_r,
            13.0,
            if is_hover(today_r) {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(
            today_r,
            7.0,
            if is_hover(today_r) {
                th.card_hover
            } else {
                th.card_bg
            },
        );
        surf.stroke_rounded_rect(today_r, 7.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        s.today,
        today_r,
        FontKind::Small10,
        th.text,
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: today_r,
        action: HitAction::CalToday,
        tooltip: Some(format!("{} (Home / Ctrl+T)", s.today)),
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
        th.text_bright,
        TextAlign::Left,
    );

    // 7x6 Calendar grid
    let grid_left = 12.0;
    let grid_top = 104.0;
    let cell_gap = 2.5;
    let cell_w = (w - 24.0 - cell_gap * 6.0) / 7.0;
    let cell_h = 26.0;

    for (c, &dname) in s.dow_headers.iter().enumerate() {
        let x = grid_left + (c as f32) * (cell_w + cell_gap);
        surf.draw_text(
            ctx,
            dname,
            D2D_RECT_F {
                left: x,
                top: grid_top,
                right: x + cell_w,
                bottom: grid_top + 18.0,
            },
            FontKind::Small10Semi,
            th.accent_cyan,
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
    let (next_y, next_m) = if popup.cal_month == 12 {
        (popup.cal_year + 1, 1)
    } else {
        (popup.cal_year, popup.cal_month + 1)
    };
    let prev_dim = days_in_month(prev_y, prev_m);

    for idx in 0..42usize {
        let row = idx / 7;
        let col = idx % 7;
        let x = grid_left + (col as f32) * (cell_w + cell_gap);
        let y = grid_top + 20.0 + (row as f32) * (cell_h + cell_gap);
        let r = D2D_RECT_F {
            left: x,
            top: y,
            right: x + cell_w,
            bottom: y + cell_h,
        };

        let (cell_y, cell_m, day_num, other) = if idx < start_offset {
            (
                prev_y,
                prev_m,
                prev_dim - (start_offset - 1 - idx) as u32,
                true,
            )
        } else if idx < start_offset + dim as usize {
            (
                popup.cal_year,
                popup.cal_month,
                (idx - start_offset + 1) as u32,
                false,
            )
        } else {
            (
                next_y,
                next_m,
                (idx - start_offset - dim as usize + 1) as u32,
                true,
            )
        };
        let is_today =
            day_num == st.wDay as u32 && cell_m == st.wMonth as u32 && cell_y == st.wYear as i32;
        let is_selected = (cell_y, cell_m, day_num) == popup.cal_selected;
        let date_key = format_date_key(cell_y, cell_m, day_num);
        let note_count = popup.cal_notes.get(&date_key).map_or(0, Vec::len);
        let has_notes = note_count > 0;

        if th.liquid_glass {
            if is_today {
                surf.draw_glass_control(r, 13.0, GlassControlStyle::Prominent);
            } else if is_selected {
                surf.draw_glass_control(r, 13.0, GlassControlStyle::Accent);
            } else if is_hover(r) {
                surf.draw_glass_control(r, 13.0, GlassControlStyle::Hover);
            }
        } else if is_today {
            surf.fill_gradient_rounded_rect(r, 6.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(r, 6.0, th.ws_focused_border, 1.0, None);
        } else if is_selected {
            surf.fill_rounded_rect(r, 6.0, th.card_hover);
            surf.stroke_rounded_rect(r, 6.0, th.accent_cyan, 1.2, None);
        } else if is_hover(r) {
            surf.fill_rounded_rect(r, 6.0, th.card_bg);
        }

        let txt_col = if is_today {
            th.prominent_text
        } else if is_selected {
            th.text_bright
        } else if other {
            th.text_dim
        } else {
            th.text
        };
        let text_r = if has_notes {
            D2D_RECT_F {
                left: r.left,
                top: r.top - 1.0,
                right: r.right,
                bottom: r.bottom - 4.0,
            }
        } else {
            r
        };
        surf.draw_text(
            ctx,
            &day_num.to_string(),
            text_r,
            if is_today || is_selected {
                FontKind::Bold12
            } else {
                FontKind::Small11
            },
            txt_col,
            TextAlign::Center,
        );

        if has_notes {
            let dot_col = if is_today {
                th.prominent_text
            } else if other {
                th.text_muted
            } else {
                th.accent_cyan
            };
            let cx = x + cell_w * 0.5;
            let cy = r.bottom - 3.5;
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: cx - 2.0,
                    top: cy - 2.0,
                    right: cx + 2.0,
                    bottom: cy + 2.0,
                },
                2.0,
                dot_col,
            );
        }

        popup.hits.push(HitRect {
            rect: r,
            action: HitAction::CalSelectDate(cell_y, cell_m, day_num),
            tooltip: has_notes.then(|| format_cal_notes_count(lang, note_count)),
        });
    }

    // Daily notes drawer below grid (skipped gracefully on ultra-compact surfaces)
    if h < 407.0 {
        popup.cal_notes_max_scroll_y = 0.0;
        popup.cal_notes_scroll_y = 0.0;
        if let Some(t) = toast {
            crate::ui::popups::common::draw_toast(ctx, surf, w, h, t);
            crate::ui::popups::common::push_hit(
                &mut popup.hits,
                crate::ui::popups::common::toast_rect(w, h),
                HitAction::ConsumeClick,
            );
        }
        return;
    }

    let div_y = grid_top + 20.0 + 6.0 * (cell_h + cell_gap) + 3.0;
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: div_y,
            right: w - 12.0,
            bottom: div_y + 1.0,
        },
        th.border_subtle,
    );

    let (sel_y, sel_m, sel_d) = popup.cal_selected;
    let sel_key = format_date_key(sel_y, sel_m, sel_d);
    let day_notes: Vec<String> = popup.cal_notes.get(&sel_key).cloned().unwrap_or_default();
    let count_label = format_cal_notes_count(lang, day_notes.len());

    let hdr_top = div_y + 5.0;
    let hdr_bottom = hdr_top + 18.0;
    surf.draw_text(
        ctx,
        &sel_key,
        D2D_RECT_F {
            left: 12.0,
            top: hdr_top,
            right: w * 0.58,
            bottom: hdr_bottom,
        },
        FontKind::Small10Semi,
        th.text_bright,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &count_label,
        D2D_RECT_F {
            left: w * 0.52,
            top: hdr_top,
            right: w - 12.0,
            bottom: hdr_bottom,
        },
        FontKind::Small10,
        if day_notes.is_empty() {
            th.text_muted
        } else {
            th.accent_cyan
        },
        TextAlign::Right,
    );

    // Keyboard navigation hint anchored at bottom, quick-add input row just above it
    let hint_top = h - 19.0;
    let hint_bottom = h - 5.0;
    let input_h = 28.0;
    let input_bottom = if toast.is_some() {
        (h - 42.0).min(hint_top - 4.0)
    } else {
        hint_top - 4.0
    };
    let input_top = (input_bottom - input_h).max(hdr_bottom + 26.0);
    let add_r = D2D_RECT_F {
        left: w - 42.0,
        top: input_top,
        right: w - 12.0,
        bottom: input_bottom,
    };
    let input_r = D2D_RECT_F {
        left: 12.0,
        top: input_top,
        right: add_r.left - 6.0,
        bottom: input_bottom,
    };

    // Scrollable notes list
    let list_top = hdr_bottom + 4.0;
    let list_bottom = (input_top - 6.0).max(list_top + 18.0);
    let view_h = (list_bottom - list_top).max(18.0);

    if day_notes.is_empty() {
        popup.cal_notes_max_scroll_y = 0.0;
        popup.cal_notes_scroll_y = 0.0;
        surf.draw_text(
            ctx,
            s.cal_notes_empty,
            D2D_RECT_F {
                left: 12.0,
                top: list_top,
                right: w - 12.0,
                bottom: list_bottom,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        let row_h = 25.0;
        let row_gap = 4.0;
        let content_h =
            (day_notes.len() as f32) * row_h + (day_notes.len().saturating_sub(1) as f32) * row_gap;
        popup.cal_notes_max_scroll_y = (content_h - view_h).max(0.0);
        popup.cal_notes_scroll_y = popup
            .cal_notes_scroll_y
            .clamp(0.0, popup.cal_notes_max_scroll_y);
        let row_right = if popup.cal_notes_max_scroll_y > 0.0 {
            w - 18.0
        } else {
            w - 12.0
        };

        surf.push_clip(D2D_RECT_F {
            left: 10.0,
            top: list_top,
            right: w - 10.0,
            bottom: list_bottom,
        });
        for (idx, note) in day_notes.iter().enumerate() {
            let ry0 = list_top + (idx as f32) * (row_h + row_gap) - popup.cal_notes_scroll_y;
            let ry1 = ry0 + row_h;
            if ry1 <= list_top || ry0 >= list_bottom {
                continue;
            }
            let row_r = D2D_RECT_F {
                left: 12.0,
                top: ry0,
                right: row_right,
                bottom: ry1,
            };
            if th.liquid_glass {
                surf.draw_glass_control(row_r, 8.0, GlassControlStyle::Container);
            } else {
                surf.fill_rounded_rect(row_r, 6.0, th.card_bg);
                surf.stroke_rounded_rect(row_r, 6.0, th.border_subtle, 1.0, None);
            }
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: row_r.left + 5.0,
                    top: row_r.top + 6.0,
                    right: row_r.left + 7.5,
                    bottom: row_r.bottom - 6.0,
                },
                1.25,
                th.accent_cyan,
            );
            let del_r = D2D_RECT_F {
                left: row_r.right - 22.0,
                top: row_r.top + 2.5,
                right: row_r.right - 2.0,
                bottom: row_r.bottom - 2.5,
            };
            let note_text_r = D2D_RECT_F {
                left: row_r.left + 12.0,
                top: row_r.top,
                right: (del_r.left - 3.0).max(row_r.left + 16.0),
                bottom: row_r.bottom,
            };
            surf.push_clip(note_text_r);
            surf.draw_text(
                ctx,
                note,
                note_text_r,
                FontKind::Small11,
                th.text,
                TextAlign::Left,
            );
            surf.pop_clip();

            let clipped_del = D2D_RECT_F {
                left: del_r.left,
                top: del_r.top.max(list_top),
                right: del_r.right,
                bottom: del_r.bottom.min(list_bottom),
            };
            let del_hov = clipped_del.bottom > clipped_del.top && is_hover(clipped_del);
            if del_hov {
                if th.liquid_glass {
                    surf.draw_glass_control(del_r, 10.0, GlassControlStyle::DangerProminent);
                } else {
                    surf.fill_rounded_rect(del_r, 5.0, th.danger_bg);
                }
            }
            surf.draw_text(
                ctx,
                icons::CLOSE,
                del_r,
                FontKind::Small10,
                if del_hov && !th.liquid_glass {
                    th.accent_danger
                } else {
                    th.text_muted
                },
                TextAlign::Center,
            );
            let hit_del_r = D2D_RECT_F {
                left: del_r.left,
                top: del_r.top.max(list_top),
                right: del_r.right,
                bottom: del_r.bottom.min(list_bottom),
            };
            if hit_del_r.bottom > hit_del_r.top {
                popup.hits.push(HitRect {
                    rect: hit_del_r,
                    action: HitAction::CalDeleteNote(idx),
                    tooltip: Some(s.cal_note_delete_tip.into()),
                });
            }
        }
        surf.pop_clip();

        if popup.cal_notes_max_scroll_y > 0.0 {
            let track_h = (view_h - 4.0).max(16.0);
            let thumb_h = (track_h * (view_h / content_h)).max(18.0);
            let ty = list_top
                + 2.0
                + (popup.cal_notes_scroll_y / popup.cal_notes_max_scroll_y) * (track_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: w - 15.0,
                    top: ty,
                    right: w - 12.0,
                    bottom: ty + thumb_h,
                },
                1.5,
                th.border_subtle,
            );
        }
    }

    // Input box & Add button
    if th.liquid_glass {
        surf.draw_glass_control(input_r, 10.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(input_r, 7.0, th.input_bg);
        surf.stroke_rounded_rect(input_r, 7.0, th.pill_focused_border, 1.0, None);
    }

    let full_input = ime::effective_query(&popup.cal_note_input, &popup.cal_note_ime_comp);
    let inner_r = D2D_RECT_F {
        left: input_r.left + 8.0,
        top: input_r.top,
        right: input_r.right - 8.0,
        bottom: input_r.bottom,
    };
    surf.push_clip(inner_r);
    if full_input.is_empty() {
        surf.draw_text(
            ctx,
            s.cal_notes_placeholder,
            inner_r,
            FontKind::Small11,
            th.text_muted,
            TextAlign::Left,
        );
        surf.fill_rect(
            D2D_RECT_F {
                left: inner_r.left,
                top: input_r.top + 7.0,
                right: inner_r.left + 1.5,
                bottom: input_r.bottom - 7.0,
            },
            th.accent_cyan,
        );
    } else {
        let view_w = (inner_r.right - inner_r.left).max(16.0);
        let full_w = ctx.measure_text(&full_input, FontKind::Small11);
        let shift_x = (full_w + 4.0 - view_w).max(0.0);
        let draw_r = D2D_RECT_F {
            left: inner_r.left - shift_x,
            top: inner_r.top,
            right: inner_r.right.max(inner_r.left + full_w + 8.0),
            bottom: inner_r.bottom,
        };
        surf.draw_text(
            ctx,
            &full_input,
            draw_r,
            FontKind::Small11,
            th.text_bright,
            TextAlign::Left,
        );
        if !popup.cal_note_ime_comp.is_empty() {
            let committed_w = ctx.measure_text(&popup.cal_note_input, FontKind::Small11);
            let u0 = (draw_r.left + committed_w).max(inner_r.left);
            let u1 = (draw_r.left + full_w).min(inner_r.right);
            if u1 > u0 {
                surf.draw_line(
                    (u0, input_r.bottom - 6.0),
                    (u1, input_r.bottom - 6.0),
                    th.accent_cyan,
                    1.2,
                    None,
                );
            }
        }
        let caret_x = (draw_r.left + full_w + 1.5).clamp(inner_r.left, inner_r.right - 1.5);
        surf.fill_rect(
            D2D_RECT_F {
                left: caret_x,
                top: input_r.top + 7.0,
                right: caret_x + 1.5,
                bottom: input_r.bottom - 7.0,
            },
            th.accent_cyan,
        );
    }
    surf.pop_clip();

    let add_hov = is_hover(add_r);
    if th.liquid_glass {
        surf.draw_glass_control(
            add_r,
            10.0,
            if add_hov {
                GlassControlStyle::Prominent
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(add_r, 7.0, if add_hov { th.card_hover } else { th.card_bg });
        surf.stroke_rounded_rect(add_r, 7.0, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        "+",
        add_r,
        FontKind::Bold12,
        if add_hov && th.liquid_glass {
            th.prominent_text
        } else {
            th.accent_cyan
        },
        TextAlign::Center,
    );
    popup.hits.push(HitRect {
        rect: add_r,
        action: HitAction::CalAddNote,
        tooltip: Some(s.cal_note_add_tip.into()),
    });

    surf.draw_text(
        ctx,
        s.cal_nav_hint,
        D2D_RECT_F {
            left: 12.0,
            top: hint_top,
            right: w - 12.0,
            bottom: hint_bottom,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );
    if let Some(t) = toast {
        crate::ui::popups::common::draw_toast(ctx, surf, w, h, t);
        crate::ui::popups::common::push_hit(
            &mut popup.hits,
            crate::ui::popups::common::toast_rect(w, h),
            HitAction::ConsumeClick,
        );
    }
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    lang: Lang,
    state: &crate::core::state::AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let toast = state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| std::time::Instant::now() < m.expires_at)
            .cloned()
    });
    let Some(surf) = popup.surface.take() else {
        return;
    };
    surf.begin();
    draw_content_with_toast(ctx, &surf, lang, popup, toast.as_ref());
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}

impl UiShell {
    pub fn calendar_navigate(&mut self, nav: CalendarKeyNav) {
        if apply_calendar_nav(&mut self.popup, nav, crate::ui::local_ymd()) {
            self.render_popup();
        }
    }

    pub fn calendar_commit_note(&mut self) {
        let raw = ime::effective_query(&self.popup.cal_note_input, &self.popup.cal_note_ime_comp);
        self.popup.cal_note_ime_comp.clear();
        self.popup.cal_note_high_surrogate = None;
        ime::cancel_composition(self.popup_hwnd);

        let (y, m, d) = self.popup.cal_selected;
        let key = format_date_key(y, m, d);
        if add_calendar_note(&mut self.popup.cal_notes, &key, &raw) {
            self.popup.cal_note_input.clear();
            self.popup.cal_notes_scroll_y = f32::MAX;
            if save_calendar_notes_to(&calendar_notes_path(), &self.popup.cal_notes).is_err() {
                let msg = strings(self.svc.state.lang()).notes_save_err;
                self.svc.state.set_toast(msg, true, 2200);
            }
            self.render_popup();
        } else if !self.popup.cal_note_input.is_empty() && raw.trim().is_empty() {
            self.popup.cal_note_input.clear();
            self.render_popup();
        }
    }

    pub fn calendar_delete_note(&mut self, index: usize) {
        let (y, m, d) = self.popup.cal_selected;
        let key = format_date_key(y, m, d);
        if delete_calendar_note(&mut self.popup.cal_notes, &key, index) {
            if save_calendar_notes_to(&calendar_notes_path(), &self.popup.cal_notes).is_err() {
                let msg = strings(self.svc.state.lang()).notes_save_err;
                self.svc.state.set_toast(msg, true, 2200);
            }
            self.render_popup();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_tmp_path(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir()
            .join(format!("frostbar_f35_{}_{}", std::process::id(), nanos))
            .join(name)
    }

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

    #[test]
    fn date_key_validation_and_formatting() {
        assert_eq!(format_date_key(2026, 12, 28), "2026-12-28");
        assert_eq!(format_date_key(2024, 2, 9), "2024-02-09");
        assert!(is_valid_date_key("2024-02-29"));
        assert!(!is_valid_date_key("2025-02-29"));
        assert!(!is_valid_date_key("2026-13-01"));
        assert!(!is_valid_date_key("2026-00-10"));
        assert!(!is_valid_date_key("2026-12-32"));
        assert!(!is_valid_date_key("26-12-28"));
        assert!(!is_valid_date_key("2026/12/28"));
    }

    #[test]
    fn calendar_notes_add_delete_sanitize_and_drop_empty_days() {
        let mut notes = CalendarNotes::new();
        assert!(!add_calendar_note(&mut notes, "bad-key", "hello"));
        assert!(!add_calendar_note(&mut notes, "2026-12-28", "   \r\n\t  "));

        assert!(add_calendar_note(
            &mut notes,
            "2026-12-28",
            "  Họp nhóm\r\n09:00\x00  "
        ));
        assert!(add_calendar_note(&mut notes, "2026-12-28", "Review PR"));
        assert_eq!(
            notes.get("2026-12-28").map(Vec::as_slice),
            Some(["Họp nhóm  09:00".to_string(), "Review PR".to_string()].as_slice())
        );

        // Out-of-bounds delete is a no-op
        assert!(!delete_calendar_note(&mut notes, "2026-12-28", 5));
        assert!(!delete_calendar_note(&mut notes, "2026-12-29", 0));

        assert!(delete_calendar_note(&mut notes, "2026-12-28", 0));
        assert_eq!(notes.get("2026-12-28").map(Vec::len), Some(1));

        // Deleting last note removes the date key cleanly
        assert!(delete_calendar_note(&mut notes, "2026-12-28", 0));
        assert!(!notes.contains_key("2026-12-28"));
    }

    #[test]
    fn calendar_notes_enforces_char_per_day_and_day_caps() {
        let mut notes = CalendarNotes::new();
        let long_vi = "ệ".repeat(MAX_CAL_NOTE_CHARS + 25);
        assert!(add_calendar_note(&mut notes, "2026-12-28", &long_vi));
        assert_eq!(notes["2026-12-28"][0].chars().count(), MAX_CAL_NOTE_CHARS);

        for i in 1..MAX_CAL_NOTES_PER_DAY {
            assert!(add_calendar_note(
                &mut notes,
                "2026-12-28",
                &format!("item {i}")
            ));
        }
        assert!(!add_calendar_note(&mut notes, "2026-12-28", "overflow"));
        assert_eq!(notes["2026-12-28"].len(), MAX_CAL_NOTES_PER_DAY);

        // Day cap evicts oldest date key when exceeding MAX_CAL_NOTE_DAYS
        let mut many = CalendarNotes::new();
        for i in 0..(MAX_CAL_NOTE_DAYS + 5) {
            let y = 2000 + (i / 336) as i32;
            let rem = i % 336;
            let m = (rem / 28) as u32 + 1;
            let d = (rem % 28) as u32 + 1;
            let key = format_date_key(y, m, d);
            assert!(add_calendar_note(&mut many, &key, "pin"));
        }
        assert_eq!(many.len(), MAX_CAL_NOTE_DAYS);
        assert!(!many.contains_key("2000-01-01"));
    }

    #[test]
    fn calendar_notes_atomic_json_round_trip_and_corrupt_fallback() {
        let path = unique_tmp_path("calendar_notes.json");
        assert!(load_calendar_notes_from(&path).is_empty());

        let mut notes = CalendarNotes::new();
        add_calendar_note(
            &mut notes,
            "2026-12-28",
            "Lịch họp tiếng Việt ă â đ ê ô ơ ư",
        );
        add_calendar_note(&mut notes, "2026-12-29", "Release audit");
        // Insert an invalid key and empty list directly to verify save normalizes them out
        notes.insert("not-a-date".into(), vec!["junk".into()]);
        notes.insert("2026-12-30".into(), vec!["   ".into()]);

        save_calendar_notes_to(&path, &notes).expect("atomic save should succeed");
        let loaded = load_calendar_notes_from(&path);
        assert_eq!(loaded.len(), 2);
        assert_eq!(
            loaded["2026-12-28"],
            vec!["Lịch họp tiếng Việt ă â đ ê ô ơ ư"]
        );
        assert_eq!(loaded["2026-12-29"], vec!["Release audit"]);

        // Ensure atomic write left no .tmp file
        let parent = path.parent().unwrap();
        let has_tmp = std::fs::read_dir(parent)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!has_tmp, "atomic save should not leave .tmp files");

        // Corrupt JSON gracefully falls back to empty map
        std::fs::write(&path, b"{not valid json").unwrap();
        assert!(load_calendar_notes_from(&path).is_empty());

        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn shift_date_days_crosses_months_years_leap_days_and_clamps_bounds() {
        // Leap year 2024 & century 2000 vs non-leap 2025 & century 2100
        assert_eq!(shift_date_days(2024, 2, 28, 1), (2024, 2, 29));
        assert_eq!(shift_date_days(2024, 2, 29, 1), (2024, 3, 1));
        assert_eq!(shift_date_days(2024, 3, 1, -1), (2024, 2, 29));
        assert_eq!(shift_date_days(2025, 2, 28, 1), (2025, 3, 1));
        assert_eq!(shift_date_days(2000, 2, 28, 1), (2000, 2, 29));
        assert_eq!(shift_date_days(2100, 2, 28, 1), (2100, 3, 1));

        // Year rollover & week steps (±7)
        assert_eq!(shift_date_days(2026, 12, 31, 1), (2027, 1, 1));
        assert_eq!(shift_date_days(2027, 1, 1, -1), (2026, 12, 31));
        assert_eq!(shift_date_days(2026, 12, 28, 7), (2027, 1, 4));
        assert_eq!(shift_date_days(2027, 1, 4, -7), (2026, 12, 28));

        // Year bounds clamp cleanly without overflow
        assert_eq!(
            shift_date_days(MIN_CAL_YEAR, 1, 1, -1),
            (MIN_CAL_YEAR, 1, 1)
        );
        assert_eq!(
            shift_date_days(MIN_CAL_YEAR, 1, 3, -7),
            (MIN_CAL_YEAR, 1, 1)
        );
        assert_eq!(
            shift_date_days(MAX_CAL_YEAR, 12, 31, 1),
            (MAX_CAL_YEAR, 12, 31)
        );
        assert_eq!(
            shift_date_days(MAX_CAL_YEAR, 12, 29, 7),
            (MAX_CAL_YEAR, 12, 31)
        );
    }

    #[test]
    fn shift_date_months_clamps_end_of_month_leap_and_year_bounds() {
        assert_eq!(shift_date_months(2025, 1, 31, 1), (2025, 2, 28));
        assert_eq!(shift_date_months(2024, 1, 31, 1), (2024, 2, 29));
        assert_eq!(shift_date_months(2026, 3, 31, -1), (2026, 2, 28));
        assert_eq!(shift_date_months(2026, 5, 31, -1), (2026, 4, 30));
        assert_eq!(shift_date_months(2026, 12, 15, 1), (2027, 1, 15));
        assert_eq!(shift_date_months(2027, 1, 15, -1), (2026, 12, 15));
        assert_eq!(
            shift_date_months(MIN_CAL_YEAR, 1, 10, -1),
            (MIN_CAL_YEAR, 1, 10)
        );
        assert_eq!(
            shift_date_months(MAX_CAL_YEAR, 12, 31, 1),
            (MAX_CAL_YEAR, 12, 31)
        );
    }

    #[test]
    fn resolve_calendar_nav_key_guards_non_empty_input_and_ime_composition() {
        // Empty input + idle IME allows arrows, Home, PageUp/Down, Ctrl+T, Alt+T
        assert_eq!(
            resolve_calendar_nav_key(VK_LEFT.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftDays(-1))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_RIGHT.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftDays(1))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_UP.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftDays(-7))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_DOWN.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftDays(7))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_HOME.0, false, false, false, true, false),
            Some(CalendarKeyNav::JumpToday)
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_PRIOR.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftMonths(-1))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_NEXT.0, false, false, false, true, false),
            Some(CalendarKeyNav::ShiftMonths(1))
        );
        assert_eq!(
            resolve_calendar_nav_key(b'T' as u16, true, false, false, true, false),
            Some(CalendarKeyNav::JumpToday)
        );
        assert_eq!(
            resolve_calendar_nav_key(b'T' as u16, false, true, false, true, false),
            Some(CalendarKeyNav::JumpToday)
        );

        // Non-empty note input blocks arrows and Home, keeps PageUp/PageDown and Ctrl+T/Alt+T
        for vk in [VK_LEFT.0, VK_RIGHT.0, VK_UP.0, VK_DOWN.0, VK_HOME.0] {
            assert_eq!(
                resolve_calendar_nav_key(vk, false, false, false, false, false),
                None,
                "vk {vk:#x} must not hijack non-empty note input"
            );
        }
        assert_eq!(
            resolve_calendar_nav_key(VK_PRIOR.0, false, false, false, false, false),
            Some(CalendarKeyNav::ShiftMonths(-1))
        );
        assert_eq!(
            resolve_calendar_nav_key(VK_NEXT.0, false, false, false, false, false),
            Some(CalendarKeyNav::ShiftMonths(1))
        );
        assert_eq!(
            resolve_calendar_nav_key(b'T' as u16, true, false, false, false, false),
            Some(CalendarKeyNav::JumpToday)
        );
        assert_eq!(
            resolve_calendar_nav_key(b'T' as u16, false, true, false, false, false),
            Some(CalendarKeyNav::JumpToday)
        );

        // Active IME composition blocks all calendar navigation keys
        for (vk, ctrl, alt) in [
            (VK_LEFT.0, false, false),
            (VK_PRIOR.0, false, false),
            (VK_HOME.0, false, false),
            (b'T' as u16, true, false),
            (b'T' as u16, false, true),
        ] {
            assert_eq!(
                resolve_calendar_nav_key(vk, ctrl, alt, false, true, true),
                None
            );
        }

        // Shift or Ctrl+Alt combos are ignored
        assert_eq!(
            resolve_calendar_nav_key(VK_LEFT.0, false, false, true, true, false),
            None
        );
        assert_eq!(
            resolve_calendar_nav_key(b'T' as u16, true, true, false, true, false),
            None
        );
    }

    #[test]
    fn apply_calendar_nav_syncs_month_resets_scroll_and_jumps_today() {
        let mut popup = PopupState {
            cal_year: 2026,
            cal_month: 12,
            cal_selected: (2026, 12, 31),
            cal_notes_scroll_y: 42.0,
            ..Default::default()
        };
        let today = (2026, 12, 28);

        assert!(apply_calendar_nav(
            &mut popup,
            CalendarKeyNav::ShiftDays(1),
            today
        ));
        assert_eq!(popup.cal_selected, (2027, 1, 1));
        assert_eq!((popup.cal_year, popup.cal_month), (2027, 1));
        assert_eq!(popup.cal_notes_scroll_y, 0.0);

        // PageDown from Jan 31 clamps cleanly into Feb 28
        popup.cal_selected = (2025, 1, 31);
        popup.cal_year = 2025;
        popup.cal_month = 1;
        popup.cal_notes_scroll_y = 20.0;
        assert!(apply_calendar_nav(
            &mut popup,
            CalendarKeyNav::ShiftMonths(1),
            today
        ));
        assert_eq!(popup.cal_selected, (2025, 2, 28));
        assert_eq!((popup.cal_year, popup.cal_month), (2025, 2));
        assert_eq!(popup.cal_notes_scroll_y, 0.0);

        // JumpToday jumps to today; repeating when already on today reports unchanged
        assert!(apply_calendar_nav(
            &mut popup,
            CalendarKeyNav::JumpToday,
            today
        ));
        assert_eq!(popup.cal_selected, today);
        assert_eq!((popup.cal_year, popup.cal_month), (2026, 12));
        assert!(!apply_calendar_nav(
            &mut popup,
            CalendarKeyNav::JumpToday,
            today
        ));
    }
}
