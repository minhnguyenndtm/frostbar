use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, TextAlign,
};
use crate::ui::ime;
use crate::ui::{PopupKind, PopupState, UiShell};

pub const MAX_NOTES_BYTES: usize = 64 * 1024;
pub const NOTES_AUTOSAVE_MS: u64 = 1200;

const HEADER_H: f32 = 44.0;
const FOOTER_H: f32 = 28.0;
const BODY_PAD_X: f32 = 12.0;
const BODY_PAD_Y: f32 = 10.0;
const LINE_H: f32 = 19.0;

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
    crate::wm::session::write_file_atomic(path, capped.as_bytes())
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

pub fn wrap_lines<'a>(
    text: &'a str,
    max_w: f32,
    mut measure: impl FnMut(&str) -> f32,
) -> Vec<WrappedLine<'a>> {
    let limit = max_w.max(24.0);
    let mut lines = Vec::new();
    let mut offset = 0usize;
    for para in text.split('\n') {
        let para_start = offset;
        let para_end = para_start + para.len();
        if para.is_empty() {
            lines.push(WrappedLine {
                text: "",
                start_byte: para_start,
                end_byte: para_start,
            });
        } else {
            let mut line_start = 0usize;
            let mut last_space_end: Option<usize> = None;
            for (ci, ch) in para.char_indices() {
                let char_end = ci + ch.len_utf8();
                if ch.is_whitespace() {
                    last_space_end = Some(char_end);
                }
                let candidate = &para[line_start..char_end];
                if char_end > line_start && measure(candidate) > limit {
                    if let Some(sp_end) = last_space_end.filter(|&e| e > line_start && e < char_end)
                    {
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
        }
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

    // Multiline editor box
    let body_r = D2D_RECT_F {
        left: 12.0,
        top: HEADER_H + 8.0,
        right: w - 12.0,
        bottom: (h - FOOTER_H - 6.0).max(HEADER_H + 60.0),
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

    let lines = wrap_lines(&full_text, view_w, |seg| {
        ctx.measure_text(seg, FontKind::Regular12)
    });
    let content_h = (lines.len() as f32) * LINE_H;
    popup.notes_max_scroll_y = (content_h - view_h).max(0.0);
    if popup.notes_follow_caret {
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
        surf.draw_line(
            (text_left, text_top + 2.0),
            (text_left, text_top + LINE_H - 2.0),
            th.accent_cyan,
            1.5,
            None,
        );
    } else {
        for (idx, line) in lines.iter().enumerate() {
            let y0 = text_top + (idx as f32) * LINE_H - popup.notes_scroll_y;
            let y1 = y0 + LINE_H;
            if y1 < text_top - 2.0 || y0 > text_bottom + 2.0 {
                continue;
            }
            if !line.text.is_empty() {
                surf.draw_text(
                    ctx,
                    line.text,
                    D2D_RECT_F {
                        left: text_left,
                        top: y0,
                        right: text_right,
                        bottom: y1,
                    },
                    FontKind::Regular12,
                    th.text_bright,
                    TextAlign::Left,
                );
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
                let u0 = (text_left + prefix_w).min(text_right);
                let u1 = (text_left + up_to_end_w).min(text_right);
                if u1 > u0 {
                    surf.draw_line((u0, y1 - 2.0), (u1, y1 - 2.0), th.accent_cyan, 1.2, None);
                }
            }
        }
        // Draw caret at the end of the last wrapped line.
        if let Some(last) = lines.last() {
            let last_idx = lines.len() - 1;
            let cy0 = text_top + (last_idx as f32) * LINE_H - popup.notes_scroll_y;
            let cy1 = cy0 + LINE_H;
            if cy1 >= text_top - 2.0 && cy0 <= text_bottom + 2.0 {
                let cx = (text_left + ctx.measure_text(last.text, FontKind::Regular12))
                    .min(text_right - 1.0);
                surf.draw_line((cx, cy0 + 2.0), (cx, cy1 - 2.0), th.accent_cyan, 1.5, None);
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
            th.border_subtle,
        );
    }

    // Footer hint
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
    surf.draw_text(
        ctx,
        s.notes_hint,
        D2D_RECT_F {
            left: 12.0,
            top: footer_top + 1.0,
            right: w - 12.0,
            bottom: h,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );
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
}
