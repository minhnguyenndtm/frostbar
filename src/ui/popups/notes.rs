use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_ESCAPE, VK_F3, VK_RETURN};

use crate::core::i18n::{format_notes_stats, strings};
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign,
};
use crate::ui::ime;
use crate::ui::{HitAction, HitRect, PopupKind, PopupState, UiShell};

pub const MAX_NOTES_BYTES: usize = 64 * 1024;
pub const NOTES_AUTOSAVE_MS: u64 = 1200;

const HEADER_H: f32 = 44.0;
const SEARCH_BAR_H: f32 = 30.0;
const FOOTER_H: f32 = 34.0;
const BODY_PAD_X: f32 = 12.0;
const BODY_PAD_Y: f32 = 10.0;
const LINE_H: f32 = 19.0;
const CHECKBOX_SIZE: f32 = 13.0;
const CHECKBOX_GAP: f32 = 6.0;
const CHECKBOX_SLOT_W: f32 = CHECKBOX_SIZE + CHECKBOX_GAP;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WrappedLine<'a> {
    pub text: &'a str,
    pub start_byte: usize,
    pub end_byte: usize,
}

/// `%LOCALAPPDATA%\frostbar\notes.md`, falling back to
/// `%USERPROFILE%\.config\frostbar\notes.md`.
pub fn notes_path() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join("frostbar").join("notes.md");
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile)
            .join(".config")
            .join("frostbar")
            .join("notes.md");
    }
    PathBuf::from(".config").join("frostbar").join("notes.md")
}

pub fn truncate_utf8_bytes(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn normalize_newlines(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            out.push('\n');
        } else if ch == '\t' {
            out.push_str("  ");
        } else if !ch.is_control() || ch == '\n' {
            out.push(ch);
        }
    }
    out
}

pub fn load_notes_from(path: &Path) -> String {
    let Ok(bytes) = std::fs::read(path) else {
        return String::new();
    };
    let lossy = String::from_utf8_lossy(&bytes);
    let normalized = normalize_newlines(&lossy);
    truncate_utf8_bytes(&normalized, MAX_NOTES_BYTES).to_string()
}

pub fn save_notes_to(path: &Path, text: &str) -> std::io::Result<()> {
    let normalized = normalize_newlines(text);
    let capped = truncate_utf8_bytes(&normalized, MAX_NOTES_BYTES);
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    crate::core::write_file_atomic(path, capped.as_bytes())
}

pub fn append_notes_str(dst: &mut String, raw: &str, max_bytes: usize) -> bool {
    let mut changed = false;
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        let mapped = if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let _ = chars.next();
            }
            "\n"
        } else if ch == '\t' {
            "  "
        } else if ch == '\n' || !ch.is_control() {
            let mut buf = [0u8; 4];
            let s = ch.encode_utf8(&mut buf);
            if dst.len() + s.len() > max_bytes {
                break;
            }
            dst.push_str(s);
            changed = true;
            continue;
        } else {
            continue;
        };
        if dst.len() + mapped.len() > max_bytes {
            break;
        }
        dst.push_str(mapped);
        changed = true;
    }
    changed
}

pub fn append_notes_char(dst: &mut String, ch: char, max_bytes: usize) -> bool {
    let mut buf = [0u8; 4];
    let s = ch.encode_utf8(&mut buf);
    append_notes_str(dst, s, max_bytes)
}

pub fn backspace_word(dst: &mut String) -> bool {
    if dst.is_empty() {
        return false;
    }
    if dst.ends_with('\n') {
        dst.pop();
        return true;
    }
    let mut changed = false;
    while dst
        .chars()
        .next_back()
        .is_some_and(|c| c.is_whitespace() && c != '\n')
    {
        dst.pop();
        changed = true;
    }
    while dst.chars().next_back().is_some_and(|c| !c.is_whitespace()) {
        dst.pop();
        changed = true;
    }
    changed
}

/// Applies an IMM32 composition update to `(committed, comp)` while preserving `\n`
/// and capping total UTF-8 length at `max_bytes`.
/// Returns `(visual_changed, effective_text_changed)`.
pub fn apply_notes_ime_update(
    committed: &mut String,
    comp: &mut String,
    result_str: Option<&str>,
    comp_str: Option<&str>,
    max_bytes: usize,
) -> (bool, bool) {
    let before_eff = ime::effective_query(committed, comp);
    let before_comp = comp.clone();

    if let Some(res) = result_str {
        let _ = append_notes_str(committed, res, max_bytes);
        if comp_str.is_none() {
            comp.clear();
        }
    }
    if let Some(c) = comp_str {
        let remaining = max_bytes.saturating_sub(committed.len());
        let mut next = String::new();
        let _ = append_notes_str(&mut next, c, remaining);
        *comp = next;
    }

    let after_eff = ime::effective_query(committed, comp);
    let eff_changed = before_eff != after_eff;
    let vis_changed = eff_changed || before_comp != *comp;
    (vis_changed, eff_changed)
}

/// Recognizes a Markdown checklist line (`- [ ]`, `- [x]`, or `- [X]` with
/// optional leading spaces/tabs and either end-of-line or a trailing space).
/// Returns `(indent_bytes, checked)`.
pub fn parse_checklist_line(line: &str) -> Option<(usize, bool)> {
    let indent = line
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let bytes = &line.as_bytes()[indent..];
    if bytes.len() < 5
        || bytes[0] != b'-'
        || bytes[1] != b' '
        || bytes[2] != b'['
        || bytes[4] != b']'
    {
        return None;
    }
    let checked = match bytes[3] {
        b' ' => false,
        b'x' | b'X' => true,
        _ => return None,
    };
    if bytes.len() > 5 && bytes[5] != b' ' {
        return None;
    }
    Some((indent, checked))
}

fn checklist_content_offset(line: &str, indent: usize) -> usize {
    if line.as_bytes().get(indent + 5) == Some(&b' ') {
        indent + 6
    } else {
        indent + 5
    }
}

/// Toggles `[ ]` <-> `[x]` on 0-based paragraph `line_idx`, preserving all UTF-8 text.
pub fn toggle_checklist_line(text: &str, line_idx: usize) -> Option<String> {
    let mut offset = 0usize;
    for (idx, line) in text.split('\n').enumerate() {
        if idx == line_idx {
            let (indent, checked) = parse_checklist_line(line)?;
            let mark_pos = offset + indent + 3;
            let mut out = String::with_capacity(text.len());
            out.push_str(&text[..mark_pos]);
            out.push(if checked { ' ' } else { 'x' });
            out.push_str(&text[mark_pos + 1..]);
            return Some(out);
        }
        offset += line.len() + 1;
    }
    None
}

/// Toggles checklist state on the last line, or prefixes `- [ ] ` after leading
/// indentation if the last line is not yet a checklist item.
pub fn toggle_last_line_checklist(text: &str) -> Option<String> {
    toggle_last_line_checklist_capped(text, MAX_NOTES_BYTES)
}

fn toggle_last_line_checklist_capped(text: &str, max_bytes: usize) -> Option<String> {
    let line_start = text.rfind('\n').map_or(0, |pos| pos + 1);
    let last_line = &text[line_start..];
    if let Some((indent, checked)) = parse_checklist_line(last_line) {
        let mark_pos = line_start + indent + 3;
        let mut out = String::with_capacity(text.len());
        out.push_str(&text[..mark_pos]);
        out.push(if checked { ' ' } else { 'x' });
        out.push_str(&text[mark_pos + 1..]);
        return Some(out);
    }
    const PREFIX: &str = "- [ ] ";
    if text.len() + PREFIX.len() > max_bytes {
        return None;
    }
    let indent = last_line
        .bytes()
        .take_while(|&b| b == b' ' || b == b'\t')
        .count();
    let insert_at = line_start + indent;
    let mut out = String::with_capacity(text.len() + PREFIX.len());
    out.push_str(&text[..insert_at]);
    out.push_str(PREFIX);
    out.push_str(&text[insert_at..]);
    Some(out)
}

/// Returns `(line_count, char_count)` for display in the Notes stats footer.
pub fn notes_stats(text: &str) -> (usize, usize) {
    if text.is_empty() {
        return (0, 0);
    }
    (text.split('\n').count(), text.chars().count())
}

/// Returns 0-based paragraph indices whose text contains `query` (case-insensitive UTF-8).
pub fn find_notes_matching_lines(text: &str, query: &str) -> Vec<usize> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let needle = trimmed.to_lowercase();
    text.split('\n')
        .enumerate()
        .filter_map(|(idx, line)| line.to_lowercase().contains(&needle).then_some(idx))
        .collect()
}

/// Steps cyclically through search match indices (`forward = true` -> next, `false` -> prev).
pub fn step_notes_match(cur: usize, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let idx = cur.min(count - 1);
    Some(if forward {
        (idx + 1) % count
    } else if idx == 0 {
        count - 1
    } else {
        idx - 1
    })
}

/// Computes `notes_scroll_y` so `[line_top, line_bottom]` stays inside the editor viewport.
pub fn compute_notes_match_scroll(
    cur_scroll: f32,
    max_scroll: f32,
    line_top: f32,
    line_bottom: f32,
    view_h: f32,
) -> f32 {
    let max_s = max_scroll.max(0.0);
    let cur = cur_scroll.clamp(0.0, max_s);
    if line_top < cur {
        line_top.clamp(0.0, max_s)
    } else if line_bottom > cur + view_h {
        (line_bottom - view_h).clamp(0.0, max_s)
    } else {
        cur
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotesSearchKeyAction {
    ExitSearch,
    NextMatch,
    PrevMatch,
    Backspace,
    ClearQuery,
    PasteQuery,
}

pub fn resolve_notes_search_key(
    vk: u16,
    ctrl: bool,
    alt: bool,
    shift: bool,
) -> Option<NotesSearchKeyAction> {
    if alt {
        return None;
    }
    if vk == VK_ESCAPE.0 {
        return Some(NotesSearchKeyAction::ExitSearch);
    }
    if !ctrl && (vk == VK_RETURN.0 || vk == VK_F3.0) {
        return Some(if shift {
            NotesSearchKeyAction::PrevMatch
        } else {
            NotesSearchKeyAction::NextMatch
        });
    }
    if vk == VK_BACK.0 {
        return Some(if ctrl {
            NotesSearchKeyAction::ClearQuery
        } else {
            NotesSearchKeyAction::Backspace
        });
    }
    if vk == b'V' as u16 && ctrl {
        return Some(NotesSearchKeyAction::PasteQuery);
    }
    None
}

fn with_alpha(mut c: D2D1_COLOR_F, a: f32) -> D2D1_COLOR_F {
    c.a = a;
    c
}

fn wrap_paragraph<'a>(
    para: &'a str,
    para_start: usize,
    limit: f32,
    measure: &mut impl FnMut(&str) -> f32,
) -> Vec<WrappedLine<'a>> {
    let mut lines = Vec::new();
    let para_end = para_start + para.len();
    if para.is_empty() {
        lines.push(WrappedLine {
            text: "",
            start_byte: para_start,
            end_byte: para_start,
        });
        return lines;
    }
    let mut line_start = 0usize;
    let mut last_space_end: Option<usize> = None;
    for (ci, ch) in para.char_indices() {
        let char_end = ci + ch.len_utf8();
        if ch.is_whitespace() {
            last_space_end = Some(char_end);
        }
        let candidate = &para[line_start..char_end];
        if char_end > line_start && measure(candidate) > limit {
            if let Some(sp_end) = last_space_end.filter(|&e| e > line_start && e < char_end) {
                lines.push(WrappedLine {
                    text: &para[line_start..sp_end],
                    start_byte: para_start + line_start,
                    end_byte: para_start + sp_end,
                });
                line_start = sp_end;
                last_space_end = ch.is_whitespace().then_some(char_end);
            } else if ci > line_start {
                lines.push(WrappedLine {
                    text: &para[line_start..ci],
                    start_byte: para_start + line_start,
                    end_byte: para_start + ci,
                });
                line_start = ci;
                last_space_end = ch.is_whitespace().then_some(char_end);
            }
        }
    }
    if line_start < para.len() {
        lines.push(WrappedLine {
            text: &para[line_start..],
            start_byte: para_start + line_start,
            end_byte: para_end,
        });
    }
    lines
}

pub fn wrap_lines<'a>(
    text: &'a str,
    max_w: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<WrappedLine<'a>> {
    let limit = max_w.max(24.0);
    let mut lines = Vec::new();
    let mut offset = 0usize;
    for para in text.split('\n') {
        let para_end = offset + para.len();
        lines.extend(wrap_paragraph(para, offset, limit, &mut measure));
        offset = para_end + 1;
    }
    if lines.is_empty() {
        lines.push(WrappedLine {
            text: "",
            start_byte: 0,
            end_byte: 0,
        });
    }
    lines
}

struct VisualNoteLine<'a> {
    text: &'a str,
    start_byte: usize,
    end_byte: usize,
    para_idx: usize,
    checkbox: Option<(bool, f32)>,
    text_x_offset: f32,
    checked_style: bool,
}

fn layout_notes_lines<'a>(
    text: &'a str,
    max_w: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<VisualNoteLine<'a>> {
    let limit = max_w.max(24.0);
    let mut out = Vec::new();
    let mut offset = 0usize;
    for (para_idx, para) in text.split('\n').enumerate() {
        let para_end = offset + para.len();
        if let Some((indent, checked)) = parse_checklist_line(para) {
            let max_indent = (limit - CHECKBOX_SLOT_W - 24.0).max(0.0);
            let indent_w = if indent > 0 {
                measure(&para[..indent]).min(max_indent)
            } else {
                0.0
            };
            let content_rel = checklist_content_offset(para, indent);
            let x_off = indent_w + CHECKBOX_SLOT_W;
            let avail = (limit - x_off).max(24.0);
            let segs = wrap_paragraph(
                &para[content_rel..],
                offset + content_rel,
                avail,
                &mut measure,
            );
            for (i, seg) in segs.into_iter().enumerate() {
                out.push(VisualNoteLine {
                    text: seg.text,
                    start_byte: seg.start_byte,
                    end_byte: seg.end_byte,
                    para_idx,
                    checkbox: (i == 0).then_some((checked, indent_w)),
                    text_x_offset: x_off,
                    checked_style: checked,
                });
            }
        } else {
            let segs = wrap_paragraph(para, offset, limit, &mut measure);
            for seg in segs {
                out.push(VisualNoteLine {
                    text: seg.text,
                    start_byte: seg.start_byte,
                    end_byte: seg.end_byte,
                    para_idx,
                    checkbox: None,
                    text_x_offset: 0.0,
                    checked_style: false,
                });
            }
        }
        offset = para_end + 1;
    }
    if out.is_empty() {
        out.push(VisualNoteLine {
            text: "",
            start_byte: 0,
            end_byte: 0,
            para_idx: 0,
            checkbox: None,
            text_x_offset: 0.0,
            checked_style: false,
        });
    }
    out
}

fn format_byte_count(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else {
        format!("{:.1} KiB", bytes as f32 / 1024.0)
    }
}

pub fn draw_content(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    state: &AppState,
    popup: &mut PopupState,
) {
    let th = theme::active();
    let s = strings(state.lang());
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    // Header
    surf.draw_text(
        ctx,
        s.notes_title,
        D2D_RECT_F {
            left: 16.0,
            top: 8.0,
            right: w - 180.0,
            bottom: HEADER_H,
        },
        FontKind::Title13,
        th.text_bright,
        TextAlign::Left,
    );

    let full_text = ime::effective_query(&popup.notes_text, &popup.notes_ime_comp);
    let comp_start = popup.notes_text.len();
    let comp_end = full_text.len();

    let (status_label, status_col) = if popup.notes_saved_ok == Some(false) {
        (s.notes_save_err, th.accent_danger)
    } else if popup.notes_dirty {
        (s.notes_unsaved, th.accent_warn)
    } else {
        (s.notes_saved, th.accent_teal)
    };
    let status_text = format!("{} · {}", format_byte_count(full_text.len()), status_label);
    surf.draw_text(
        ctx,
        &status_text,
        D2D_RECT_F {
            left: 120.0,
            top: 8.0,
            right: w - 46.0,
            bottom: HEADER_H,
        },
        FontKind::Small10,
        status_col,
        TextAlign::Right,
    );

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    crate::ui::popups::common::draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: HEADER_H,
            right: w - 12.0,
            bottom: HEADER_H + 1.0,
        },
        th.divider,
    );

    // Optional Ctrl+F live search bar
    let eff_search = if popup.notes_search_active {
        ime::effective_query(&popup.notes_search_query, &popup.notes_search_ime_comp)
    } else {
        String::new()
    };
    let matches = if popup.notes_search_active {
        find_notes_matching_lines(&full_text, &eff_search)
    } else {
        Vec::new()
    };
    if matches.is_empty() {
        popup.notes_match_idx = 0;
    } else {
        popup.notes_match_idx = popup.notes_match_idx.min(matches.len() - 1);
    }
    let active_match_para = matches.get(popup.notes_match_idx).copied();

    let mut body_top = HEADER_H + 8.0;
    if popup.notes_search_active {
        let search_r = D2D_RECT_F {
            left: 12.0,
            top: body_top,
            right: w - 12.0,
            bottom: body_top + SEARCH_BAR_H,
        };
        if th.liquid_glass {
            surf.draw_glass_control(search_r, 11.0, GlassControlStyle::Container);
            surf.stroke_rounded_rect(search_r, 11.0, with_alpha(th.accent_cyan, 0.55), 1.0, None);
        } else {
            surf.fill_rounded_rect(search_r, 7.0, th.input_bg);
            surf.stroke_rounded_rect(search_r, 7.0, th.accent_cyan, 1.1, None);
        }
        let is_empty_q = eff_search.trim().is_empty();
        let count_lbl = if matches.is_empty() {
            "0/0".to_string()
        } else {
            format!("{}/{}", popup.notes_match_idx + 1, matches.len())
        };
        let count_w = (ctx.measure_text(&count_lbl, FontKind::Small10Semi) + 12.0).max(34.0);
        let count_r = D2D_RECT_F {
            left: (search_r.right - 5.0 - count_w).max(search_r.left + 40.0),
            top: search_r.top + 5.0,
            right: search_r.right - 5.0,
            bottom: search_r.bottom - 5.0,
        };
        let count_rad = if th.liquid_glass { 6.0 } else { 5.0 };
        surf.fill_rounded_rect(count_r, count_rad, th.pill_bg);
        surf.stroke_rounded_rect(count_r, count_rad, th.border_subtle, 1.0, None);
        let count_col = if is_empty_q {
            th.text_muted
        } else if matches.is_empty() {
            th.accent_danger
        } else {
            th.accent_cyan
        };
        surf.draw_text(
            ctx,
            &count_lbl,
            count_r,
            FontKind::Small10Semi,
            count_col,
            TextAlign::Center,
        );

        let q_r = D2D_RECT_F {
            left: search_r.left + 10.0,
            top: search_r.top,
            right: (count_r.left - 8.0).max(search_r.left + 20.0),
            bottom: search_r.bottom,
        };
        let (q_draw_r, q_full_w) = if eff_search.is_empty() {
            (q_r, 0.0)
        } else {
            let fw = ctx.measure_text(&eff_search, FontKind::Regular12);
            let (dr, _) = crate::ui::popups::common::single_line_input_layout(q_r, fw);
            (dr, fw)
        };
        surf.push_clip(q_r);
        let shown_q = if eff_search.is_empty() {
            s.notes_search_placeholder
        } else {
            eff_search.as_str()
        };
        surf.draw_text(
            ctx,
            shown_q,
            q_draw_r,
            FontKind::Regular12,
            if eff_search.is_empty() {
                th.text_muted
            } else {
                th.text_bright
            },
            TextAlign::Left,
        );
        if !popup.notes_search_ime_comp.is_empty() {
            let base_w = ctx.measure_text(&popup.notes_search_query, FontKind::Regular12);
            let u0 = (q_draw_r.left + base_w).max(q_r.left).min(q_r.right - 2.0);
            let u1 = (q_draw_r.left + q_full_w).min(q_r.right - 2.0);
            if u1 > u0 {
                surf.draw_line(
                    (u0, search_r.bottom - 6.0),
                    (u1, search_r.bottom - 6.0),
                    th.accent_cyan,
                    1.2,
                    None,
                );
            }
        }
        let caret_x = if eff_search.is_empty() {
            q_r.left
        } else {
            (q_draw_r.left + q_full_w).clamp(q_r.left, q_r.right - 1.5)
        };
        let caret_r = D2D_RECT_F {
            left: caret_x,
            top: search_r.top + 6.0,
            right: caret_x + 1.5,
            bottom: search_r.bottom - 6.0,
        };
        surf.draw_line(
            (caret_x, caret_r.top),
            (caret_x, caret_r.bottom),
            th.accent_cyan,
            1.5,
            None,
        );
        popup.ime_caret_rect = Some(caret_r);
        surf.pop_clip();
        body_top += SEARCH_BAR_H + 6.0;
    }

    // Multiline editor box
    let body_r = D2D_RECT_F {
        left: 12.0,
        top: body_top,
        right: w - 12.0,
        bottom: (h - FOOTER_H - 6.0).max(body_top + 60.0),
    };
    if th.liquid_glass {
        surf.draw_glass_control(body_r, 12.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(body_r, 8.0, th.input_bg);
        surf.stroke_rounded_rect(body_r, 8.0, th.border_subtle, 1.0, None);
    }

    let text_left = body_r.left + BODY_PAD_X;
    let text_right = body_r.right - BODY_PAD_X - 6.0;
    let text_top = body_r.top + BODY_PAD_Y;
    let text_bottom = (body_r.bottom - BODY_PAD_Y).max(text_top + LINE_H);
    let view_w = (text_right - text_left).max(40.0);
    let view_h = (text_bottom - text_top).max(LINE_H);

    let clip_r = D2D_RECT_F {
        left: text_left - 2.0,
        top: text_top - 2.0,
        right: text_right + 2.0,
        bottom: text_bottom + 2.0,
    };

    let lines = layout_notes_lines(&full_text, view_w, |seg| {
        ctx.measure_text(seg, FontKind::Regular12)
    });
    let content_h = (lines.len() as f32) * LINE_H;
    popup.notes_max_scroll_y = (content_h - view_h).max(0.0);
    if popup.notes_follow_match {
        popup.notes_follow_match = false;
        if let Some(target_para) = active_match_para {
            if let Some(first_vis) = lines.iter().position(|l| l.para_idx == target_para) {
                let last_vis = lines
                    .iter()
                    .rposition(|l| l.para_idx == target_para)
                    .unwrap_or(first_vis);
                let line_top = (first_vis as f32) * LINE_H;
                let line_bottom = ((last_vis + 1) as f32) * LINE_H;
                popup.notes_scroll_y = compute_notes_match_scroll(
                    popup.notes_scroll_y,
                    popup.notes_max_scroll_y,
                    line_top,
                    line_bottom,
                    view_h,
                );
            }
        } else {
            popup.notes_scroll_y = popup.notes_scroll_y.clamp(0.0, popup.notes_max_scroll_y);
        }
    } else if popup.notes_follow_caret {
        popup.notes_scroll_y = popup.notes_max_scroll_y;
    } else {
        popup.notes_scroll_y = popup.notes_scroll_y.clamp(0.0, popup.notes_max_scroll_y);
    }

    surf.push_clip(clip_r);
    if full_text.is_empty() {
        surf.draw_text(
            ctx,
            s.notes_placeholder,
            D2D_RECT_F {
                left: text_left,
                top: text_top,
                right: text_right,
                bottom: text_top + LINE_H,
            },
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Left,
        );
        if !popup.notes_search_active {
            let caret_r = D2D_RECT_F {
                left: text_left,
                top: text_top + 2.0,
                right: text_left + 1.5,
                bottom: text_top + LINE_H - 2.0,
            };
            surf.draw_line(
                (caret_r.left, caret_r.top),
                (caret_r.left, caret_r.bottom),
                th.accent_cyan,
                1.5,
                None,
            );
            popup.ime_caret_rect = Some(caret_r);
        }
    } else {
        for (idx, line) in lines.iter().enumerate() {
            let y0 = text_top + (idx as f32) * LINE_H - popup.notes_scroll_y;
            let y1 = y0 + LINE_H;
            if y1 < text_top - 2.0 || y0 > text_bottom + 2.0 {
                continue;
            }
            if active_match_para == Some(line.para_idx) {
                let hi_r = D2D_RECT_F {
                    left: text_left - 2.0,
                    top: y0,
                    right: text_right + 1.0,
                    bottom: y1,
                };
                surf.fill_rounded_rect(hi_r, 4.0, with_alpha(th.accent_cyan, 0.22));
                surf.fill_rect(
                    D2D_RECT_F {
                        left: hi_r.left,
                        top: y0 + 2.0,
                        right: hi_r.left + 2.5,
                        bottom: y1 - 2.0,
                    },
                    th.accent_cyan,
                );
            } else if matches.binary_search(&line.para_idx).is_ok() {
                surf.fill_rounded_rect(
                    D2D_RECT_F {
                        left: text_left - 2.0,
                        top: y0,
                        right: text_right + 1.0,
                        bottom: y1,
                    },
                    4.0,
                    with_alpha(th.accent_cyan, 0.10),
                );
            }
            let line_left = (text_left + line.text_x_offset).min(text_right);
            if let Some((checked, indent_w)) = line.checkbox {
                let cb_x = text_left + indent_w;
                let cb_y = y0 + (LINE_H - CHECKBOX_SIZE) * 0.5;
                let cb_r = D2D_RECT_F {
                    left: cb_x,
                    top: cb_y,
                    right: cb_x + CHECKBOX_SIZE,
                    bottom: cb_y + CHECKBOX_SIZE,
                };
                let hit_r = D2D_RECT_F {
                    left: (cb_x - 2.0).max(clip_r.left),
                    top: y0.max(clip_r.top),
                    right: (cb_x + CHECKBOX_SIZE + 3.0).min(clip_r.right),
                    bottom: y1.min(clip_r.bottom),
                };
                let hit_visible = hit_r.bottom > hit_r.top + 4.0 && hit_r.right > hit_r.left + 4.0;
                let cb_hov = hit_visible && is_hover(hit_r);
                if checked {
                    surf.fill_rounded_rect(cb_r, 3.5, th.toast_ok_bg);
                    surf.stroke_rounded_rect(
                        cb_r,
                        3.5,
                        if cb_hov {
                            th.accent_cyan
                        } else {
                            th.accent_teal
                        },
                        1.3,
                        None,
                    );
                    surf.draw_line(
                        (cb_x + 3.0, cb_y + 6.8),
                        (cb_x + 5.6, cb_y + 9.6),
                        th.accent_teal,
                        1.6,
                        None,
                    );
                    surf.draw_line(
                        (cb_x + 5.6, cb_y + 9.6),
                        (cb_x + 10.2, cb_y + 3.8),
                        th.accent_teal,
                        1.6,
                        None,
                    );
                } else {
                    surf.fill_rounded_rect(
                        cb_r,
                        3.5,
                        if cb_hov { th.card_hover } else { th.pill_bg },
                    );
                    surf.stroke_rounded_rect(
                        cb_r,
                        3.5,
                        if cb_hov {
                            th.accent_cyan
                        } else {
                            th.text_muted
                        },
                        1.2,
                        None,
                    );
                }
                if hit_visible {
                    popup.hits.push(HitRect {
                        rect: hit_r,
                        action: HitAction::ToggleNoteCheck(line.para_idx),
                        tooltip: None,
                    });
                }
            }
            if !line.text.is_empty() {
                let text_col = if line.checked_style {
                    th.text_muted
                } else {
                    th.text_bright
                };
                surf.draw_text(
                    ctx,
                    line.text,
                    D2D_RECT_F {
                        left: line_left,
                        top: y0,
                        right: text_right,
                        bottom: y1,
                    },
                    FontKind::Regular12,
                    text_col,
                    TextAlign::Left,
                );
                if line.checked_style {
                    let tw = ctx
                        .measure_text(line.text, FontKind::Regular12)
                        .min((text_right - line_left).max(0.0));
                    if tw > 1.0 {
                        let sy = y0 + LINE_H * 0.52;
                        surf.draw_line(
                            (line_left, sy),
                            (line_left + tw, sy),
                            th.text_muted,
                            1.0,
                            None,
                        );
                    }
                }
            }
            // Underline active IMM32 composition range on this line.
            if !popup.notes_ime_comp.is_empty()
                && line.end_byte > comp_start
                && line.start_byte < comp_end
            {
                let ov_start = comp_start.max(line.start_byte) - line.start_byte;
                let ov_end = comp_end.min(line.end_byte) - line.start_byte;
                let prefix_w = ctx.measure_text(&line.text[..ov_start], FontKind::Regular12);
                let up_to_end_w = ctx.measure_text(&line.text[..ov_end], FontKind::Regular12);
                let u0 = (line_left + prefix_w).min(text_right);
                let u1 = (line_left + up_to_end_w).min(text_right);
                if u1 > u0 {
                    surf.draw_line((u0, y1 - 2.0), (u1, y1 - 2.0), th.accent_cyan, 1.2, None);
                }
            }
        }
        // Draw caret at the end of the last wrapped line when editing (not searching).
        if !popup.notes_search_active {
            if let Some(last) = lines.last() {
                let last_idx = lines.len() - 1;
                let cy0 = text_top + (last_idx as f32) * LINE_H - popup.notes_scroll_y;
                let cy1 = cy0 + LINE_H;
                if cy1 >= text_top - 2.0 && cy0 <= text_bottom + 2.0 {
                    let line_left = (text_left + last.text_x_offset).min(text_right);
                    let cx = (line_left + ctx.measure_text(last.text, FontKind::Regular12))
                        .min(text_right - 1.0);
                    let caret_r = D2D_RECT_F {
                        left: cx,
                        top: cy0 + 2.0,
                        right: cx + 1.5,
                        bottom: cy1 - 2.0,
                    };
                    surf.draw_line(
                        (caret_r.left, caret_r.top),
                        (caret_r.left, caret_r.bottom),
                        th.accent_cyan,
                        1.5,
                        None,
                    );
                    popup.ime_caret_rect = Some(caret_r);
                }
            }
        }
    }
    surf.pop_clip();

    if popup.notes_max_scroll_y > 0.0 {
        let track_h = (body_r.bottom - body_r.top - 12.0).max(20.0);
        let thumb_h = (track_h * (view_h / content_h)).max(22.0);
        let ty = body_r.top
            + 6.0
            + (popup.notes_scroll_y / popup.notes_max_scroll_y) * (track_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: body_r.right - 7.0,
                top: ty,
                right: body_r.right - 3.0,
                bottom: ty + thumb_h,
            },
            2.0,
            crate::ui::popups::common::scrollbar_color(&th),
        );
    }

    // Stats footer + Copy button
    let footer_top = (h - FOOTER_H).max(body_r.bottom + 4.0);
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: footer_top + 1.0,
        },
        th.divider,
    );

    let (line_count, char_count) = notes_stats(&full_text);
    let stats_text = format_notes_stats(state.lang(), line_count, char_count);
    let copy_w = (ctx.measure_text(s.notes_copy, FontKind::Small10Semi) + 18.0).max(52.0);
    let copy_r = D2D_RECT_F {
        left: (w - 12.0 - copy_w).max(12.0),
        top: footer_top + 6.0,
        right: w - 12.0,
        bottom: (h - 5.0).max(footer_top + 24.0),
    };
    let can_copy = !full_text.is_empty();
    let copy_hov = can_copy && is_hover(copy_r);
    if th.liquid_glass {
        surf.draw_glass_control(
            copy_r,
            10.0,
            if copy_hov {
                GlassControlStyle::Prominent
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(
            copy_r,
            6.0,
            if copy_hov { th.card_hover } else { th.card_bg },
        );
        surf.stroke_rounded_rect(
            copy_r,
            6.0,
            if copy_hov {
                th.accent_cyan
            } else {
                th.border_subtle
            },
            1.0,
            None,
        );
    }
    surf.draw_text(
        ctx,
        s.notes_copy,
        copy_r,
        FontKind::Small10Semi,
        if !can_copy {
            th.text_dim
        } else if copy_hov {
            if th.liquid_glass {
                th.prominent_text
            } else {
                th.accent_cyan
            }
        } else {
            th.text_bright
        },
        TextAlign::Center,
    );
    if can_copy {
        crate::ui::popups::common::push_hit(&mut popup.hits, copy_r, HitAction::NotesCopy);
    }

    let stats_w = ctx.measure_text(&stats_text, FontKind::Small10) + 8.0;
    let stats_right = (14.0 + stats_w).min((copy_r.left - 8.0).max(14.0));
    surf.draw_text(
        ctx,
        &stats_text,
        D2D_RECT_F {
            left: 14.0,
            top: footer_top + 1.0,
            right: stats_right,
            bottom: h,
        },
        FontKind::Small10,
        th.text,
        TextAlign::Left,
    );

    let hint_left = stats_right + 6.0;
    let hint_right = copy_r.left - 8.0;
    if hint_right - hint_left >= 120.0 {
        let hint = if popup.notes_search_active {
            s.notes_search_hint
        } else {
            s.notes_hint
        };
        surf.draw_text(
            ctx,
            hint,
            D2D_RECT_F {
                left: hint_left,
                top: footer_top + 1.0,
                right: hint_right,
                bottom: h,
            },
            FontKind::Small10,
            th.text_muted,
            TextAlign::Right,
        );
    }
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let Some(surf) = popup.surface.take() else {
        return;
    };
    surf.begin();
    draw_content(ctx, &surf, state, popup);
    crate::ui::popups::common::draw_active_toast(ctx, &surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}

impl UiShell {
    pub fn open_notes_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Notes, m);
        }
    }

    pub fn mark_notes_dirty(&mut self) {
        self.popup.notes_dirty = true;
        self.popup.notes_last_edit = Some(Instant::now());
        self.popup.notes_follow_caret = true;
        self.ensure_bright_timer();
    }

    pub fn save_notes_now(&mut self) {
        if !self.popup.notes_dirty {
            return;
        }
        let path = notes_path();
        match save_notes_to(&path, &self.popup.notes_text) {
            Ok(()) => {
                self.popup.notes_dirty = false;
                self.popup.notes_last_edit = None;
                self.popup.notes_saved_ok = Some(true);
            }
            Err(_) => {
                self.popup.notes_saved_ok = Some(false);
                self.popup.notes_last_edit = Some(Instant::now());
            }
        }
        self.ensure_bright_timer();
    }

    pub fn toggle_note_checkbox(&mut self, line_idx: usize) {
        self.popup.notes_high_surrogate = None;
        if !self.popup.notes_ime_comp.is_empty() {
            self.popup.notes_ime_comp.clear();
            ime::cancel_composition(self.popup_hwnd);
        }
        if let Some(updated) = toggle_checklist_line(&self.popup.notes_text, line_idx) {
            self.popup.notes_text = updated;
            self.mark_notes_dirty();
            self.popup.notes_follow_caret = false;
            self.render_popup();
        }
    }

    pub fn toggle_last_note_checkbox(&mut self) {
        self.popup.notes_high_surrogate = None;
        let max_bytes = MAX_NOTES_BYTES.saturating_sub(self.popup.notes_ime_comp.len());
        if let Some(updated) = toggle_last_line_checklist_capped(&self.popup.notes_text, max_bytes)
        {
            self.popup.notes_text = updated;
            self.mark_notes_dirty();
            self.render_popup();
        }
    }

    pub fn notes_enter_search(&mut self) {
        self.popup.notes_high_surrogate = None;
        self.popup.notes_ime_comp.clear();
        self.popup.notes_search_active = true;
        self.popup.notes_follow_caret = false;
        self.popup.notes_follow_match = true;
        self.render_popup();
    }

    pub fn notes_exit_search(&mut self) {
        self.popup.clear_notes_search();
        self.render_popup();
    }

    pub fn on_notes_search_changed(&mut self) {
        self.popup.notes_match_idx = 0;
        self.popup.notes_follow_caret = false;
        self.popup.notes_follow_match = true;
        self.render_popup();
    }

    pub fn notes_step_match(&mut self, forward: bool) {
        let full_text = ime::effective_query(&self.popup.notes_text, &self.popup.notes_ime_comp);
        let eff_q = ime::effective_query(
            &self.popup.notes_search_query,
            &self.popup.notes_search_ime_comp,
        );
        let count = find_notes_matching_lines(&full_text, &eff_q).len();
        if let Some(next) = step_notes_match(self.popup.notes_match_idx, count, forward) {
            self.popup.notes_match_idx = next;
            self.popup.notes_follow_caret = false;
            self.popup.notes_follow_match = true;
            self.render_popup();
        }
    }

    pub fn flush_pending_notes(&mut self, force: bool) {
        if !self.popup.notes_dirty {
            return;
        }
        let due = force
            || self
                .popup
                .notes_last_edit
                .is_some_and(|at| at.elapsed() >= Duration::from_millis(NOTES_AUTOSAVE_MS));
        if due {
            self.save_notes_now();
            if self.popup.kind == Some(PopupKind::Notes) {
                self.render_popup();
            }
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
            .join(format!("frostbar_f7_{}_{}", std::process::id(), nanos))
            .join(name)
    }

    #[test]
    fn notes_atomic_round_trip_newline_norm_and_missing_file() {
        let path = unique_tmp_path("notes.md");
        assert_eq!(load_notes_from(&path), "");

        let sample = "Ghi chú sáng\r\n- Kiểm tra Tiếng Việt: ă â đ ê ô ơ ư\r\t- OK 😀";
        save_notes_to(&path, sample).expect("save_notes_to should succeed");
        let loaded = load_notes_from(&path);
        assert_eq!(
            loaded,
            "Ghi chú sáng\n- Kiểm tra Tiếng Việt: ă â đ ê ô ơ ư\n  - OK 😀"
        );

        // Overwrite atomically and ensure no .tmp file lingers
        save_notes_to(&path, "Mới").expect("overwrite should succeed");
        assert_eq!(load_notes_from(&path), "Mới");
        let parent = path.parent().unwrap();
        let leftover_tmp = std::fs::read_dir(parent)
            .unwrap()
            .filter_map(Result::ok)
            .any(|e| e.file_name().to_string_lossy().ends_with(".tmp"));
        assert!(!leftover_tmp, "atomic rename should leave no .tmp file");
        let _ = std::fs::remove_dir_all(parent);
    }

    #[test]
    fn notes_respects_utf8_byte_cap_with_vietnamese() {
        let path = unique_tmp_path("cap.md");
        let chunk = "ệ"; // 3 UTF-8 bytes
        let oversized = chunk.repeat((MAX_NOTES_BYTES / 3) + 50);
        save_notes_to(&path, &oversized).expect("capped save should succeed");
        let loaded = load_notes_from(&path);
        assert!(loaded.len() <= MAX_NOTES_BYTES);
        assert!(loaded.ends_with('ệ'));
        assert_eq!(loaded.len() % 3, 0);
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn notes_ime_telex_composition_multiline_and_backspace_word() {
        let mut text = String::new();
        let mut comp = String::new();

        assert_eq!(
            apply_notes_ime_update(&mut text, &mut comp, None, Some("tiê"), MAX_NOTES_BYTES),
            (true, true)
        );
        assert_eq!(ime::effective_query(&text, &comp), "tiê");

        assert_eq!(
            apply_notes_ime_update(&mut text, &mut comp, None, Some("tiếng"), MAX_NOTES_BYTES),
            (true, true)
        );
        // Verbatim commit clears underline without changing effective text.
        assert_eq!(
            apply_notes_ime_update(&mut text, &mut comp, Some("tiếng"), None, MAX_NOTES_BYTES),
            (true, false)
        );
        assert_eq!(text, "tiếng");
        assert_eq!(comp, "");

        assert!(append_notes_str(
            &mut text,
            " Việt\r\nDòng hai\x00",
            MAX_NOTES_BYTES
        ));
        assert_eq!(text, "tiếng Việt\nDòng hai");

        assert!(backspace_word(&mut text));
        assert_eq!(text, "tiếng Việt\nDòng ");
        assert!(backspace_word(&mut text));
        assert_eq!(text, "tiếng Việt\n");
        assert!(backspace_word(&mut text));
        assert_eq!(text, "tiếng Việt");
    }

    #[test]
    fn notes_wrap_lines_handles_empty_multiline_and_long_words() {
        let measure = |s: &str| s.chars().count() as f32 * 10.0;
        let empty = wrap_lines("", 100.0, measure);
        assert_eq!(empty.len(), 1);
        assert_eq!(empty[0].text, "");

        let wrapped = wrap_lines("ab cd ef\n\n0123456789abcdef", 60.0, measure);
        let texts: Vec<&str> = wrapped.iter().map(|l| l.text).collect();
        assert_eq!(texts, vec!["ab cd ", "ef", "", "012345", "6789ab", "cdef"]);
        // Verify byte offsets slice back into the original string accurately.
        let src = "ab cd ef\n\n0123456789abcdef";
        for line in wrapped {
            assert_eq!(&src[line.start_byte..line.end_byte], line.text);
        }
    }

    #[test]
    fn notes_checklist_parse_and_toggle_preserves_utf8_and_indent() {
        assert_eq!(parse_checklist_line("- [ ] task"), Some((0, false)));
        assert_eq!(parse_checklist_line("- [x] done"), Some((0, true)));
        assert_eq!(parse_checklist_line("  - [X] Tiếng Việt"), Some((2, true)));
        assert_eq!(parse_checklist_line("\t- [ ] tab"), Some((1, false)));
        assert_eq!(parse_checklist_line("- [ ]"), Some((0, false)));
        assert_eq!(parse_checklist_line("- [x]"), Some((0, true)));
        assert_eq!(parse_checklist_line("- [ ]no-space"), None);
        assert_eq!(parse_checklist_line("- [?] unknown"), None);
        assert_eq!(parse_checklist_line("plain text"), None);

        let src = "Tiêu đề\n- [ ] Mua cà phê\n  - [X] Kiểm tra tiếng Việt ệ\nGhi chú\n";
        let t1 = toggle_checklist_line(src, 1).expect("line 1 should toggle");
        assert_eq!(
            t1,
            "Tiêu đề\n- [x] Mua cà phê\n  - [X] Kiểm tra tiếng Việt ệ\nGhi chú\n"
        );
        let t2 = toggle_checklist_line(&t1, 2).expect("line 2 should untick");
        assert_eq!(
            t2,
            "Tiêu đề\n- [x] Mua cà phê\n  - [ ] Kiểm tra tiếng Việt ệ\nGhi chú\n"
        );
        assert_eq!(toggle_checklist_line(&t2, 0), None);
        assert_eq!(toggle_checklist_line(&t2, 99), None);
    }

    #[test]
    fn notes_toggle_last_line_checklist_inserts_toggles_and_respects_cap() {
        assert_eq!(toggle_last_line_checklist(""), Some("- [ ] ".into()));
        assert_eq!(
            toggle_last_line_checklist("Dòng 1\n  Ghi chú tiếng Việt"),
            Some("Dòng 1\n  - [ ] Ghi chú tiếng Việt".into())
        );
        assert_eq!(
            toggle_last_line_checklist("Dòng 1\n  - [ ] Ghi chú tiếng Việt"),
            Some("Dòng 1\n  - [x] Ghi chú tiếng Việt".into())
        );
        assert_eq!(
            toggle_last_line_checklist("Dòng 1\n  - [X] Xong"),
            Some("Dòng 1\n  - [ ] Xong".into())
        );
        assert_eq!(
            toggle_last_line_checklist("line\n"),
            Some("line\n- [ ] ".into())
        );
        // Byte cap prevents insertion overflow, while toggling existing item still succeeds.
        let full_plain = "a".repeat(MAX_NOTES_BYTES - 2);
        assert_eq!(toggle_last_line_checklist(&full_plain), None);
        let full_check = format!("- [ ] {}", "a".repeat(MAX_NOTES_BYTES - 6));
        assert_eq!(full_check.len(), MAX_NOTES_BYTES);
        assert!(toggle_last_line_checklist(&full_check)
            .expect("toggling existing checklist keeps length")
            .starts_with("- [x] "));
    }

    #[test]
    fn notes_stats_and_formatting_en_vi() {
        use crate::core::i18n::Lang;

        assert_eq!(notes_stats(""), (0, 0));
        assert_eq!(notes_stats("a"), (1, 1));
        assert_eq!(notes_stats("Tiếng Việt\n- [ ] OK 😀"), (2, 21));

        assert_eq!(format_notes_stats(Lang::En, 0, 0), "0 lines · 0 chars");
        assert_eq!(format_notes_stats(Lang::En, 1, 1), "1 line · 1 char");
        assert_eq!(format_notes_stats(Lang::En, 3, 42), "3 lines · 42 chars");
        assert_eq!(format_notes_stats(Lang::Vi, 1, 1), "1 dòng · 1 ký tự");
        assert_eq!(format_notes_stats(Lang::Vi, 3, 42), "3 dòng · 42 ký tự");
    }

    #[test]
    fn notes_live_search_matching_stepping_scroll_and_key_resolver() {
        let doc = "Ghi chú sáng\n- [ ] Mua Cà Phê\nHọp nhóm\n- [x] uống cà phê chiều\nĐọc sách";
        assert!(find_notes_matching_lines(doc, "").is_empty());
        assert!(find_notes_matching_lines(doc, "   ").is_empty());
        assert_eq!(find_notes_matching_lines(doc, "cà phê"), vec![1, 3]);
        assert_eq!(find_notes_matching_lines(doc, "CÀ PHÊ"), vec![1, 3]);
        assert_eq!(
            find_notes_matching_lines(doc, "không có"),
            Vec::<usize>::new()
        );

        assert_eq!(step_notes_match(0, 0, true), None);
        assert_eq!(step_notes_match(0, 0, false), None);
        assert_eq!(step_notes_match(0, 3, true), Some(1));
        assert_eq!(step_notes_match(2, 3, true), Some(0));
        assert_eq!(step_notes_match(0, 3, false), Some(2));
        assert_eq!(step_notes_match(99, 3, true), Some(0));

        // Auto-scroll keeps matched line inside viewport.
        assert_eq!(
            compute_notes_match_scroll(0.0, 200.0, 40.0, 59.0, 120.0),
            0.0
        );
        assert_eq!(
            compute_notes_match_scroll(0.0, 200.0, 150.0, 169.0, 120.0),
            49.0
        );
        assert_eq!(
            compute_notes_match_scroll(120.0, 200.0, 38.0, 57.0, 120.0),
            38.0
        );

        // Key resolver branches.
        assert_eq!(
            resolve_notes_search_key(VK_ESCAPE.0, false, false, false),
            Some(NotesSearchKeyAction::ExitSearch)
        );
        assert_eq!(
            resolve_notes_search_key(VK_RETURN.0, false, false, false),
            Some(NotesSearchKeyAction::NextMatch)
        );
        assert_eq!(
            resolve_notes_search_key(VK_RETURN.0, false, false, true),
            Some(NotesSearchKeyAction::PrevMatch)
        );
        assert_eq!(
            resolve_notes_search_key(VK_F3.0, false, false, false),
            Some(NotesSearchKeyAction::NextMatch)
        );
        assert_eq!(
            resolve_notes_search_key(VK_F3.0, false, false, true),
            Some(NotesSearchKeyAction::PrevMatch)
        );
        assert_eq!(
            resolve_notes_search_key(VK_BACK.0, false, false, false),
            Some(NotesSearchKeyAction::Backspace)
        );
        assert_eq!(
            resolve_notes_search_key(VK_BACK.0, true, false, false),
            Some(NotesSearchKeyAction::ClearQuery)
        );
        assert_eq!(
            resolve_notes_search_key(b'V' as u16, true, false, false),
            Some(NotesSearchKeyAction::PasteQuery)
        );
        // Alt guard & Ctrl+Enter ignored in search mode.
        assert_eq!(
            resolve_notes_search_key(VK_ESCAPE.0, false, true, false),
            None
        );
        assert_eq!(
            resolve_notes_search_key(VK_RETURN.0, true, false, false),
            None
        );

        // State cleanup on close.
        let mut popup = PopupState {
            notes_search_active: true,
            notes_search_query: "cà phê".into(),
            notes_search_ime_comp: "ê".into(),
            notes_search_high_surrogate: Some(0xD83D),
            notes_match_idx: 2,
            notes_follow_match: true,
            ..Default::default()
        };
        popup.clear_notes_search();
        assert!(!popup.notes_search_active);
        assert!(popup.notes_search_query.is_empty());
        assert!(popup.notes_search_ime_comp.is_empty());
        assert_eq!(popup.notes_search_high_surrogate, None);
        assert_eq!(popup.notes_match_idx, 0);
        assert!(!popup.notes_follow_match);
    }
}
