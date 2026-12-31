use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use crate::core::i18n::{strings, Lang};
use crate::core::palette::clipboard_preview;
use crate::core::state::{
    clipboard_file_paths, format_clipboard_files_label, parse_clipboard_color, AppState,
    ClipboardEntry, ClipboardKind,
};
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::common;
use crate::ui::popups::palette::clamp_palette_scroll;
use crate::ui::{HitAction, PopupKind, PopupState, UiShell};

pub const CLIPBOARD_VISIBLE_ROWS: usize = 7;
const ROW_H: f32 = 42.0;

pub fn filtered_clipboard_entries(entries: &[ClipboardEntry], query: &str) -> Vec<ClipboardEntry> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return entries.to_vec();
    }
    entries
        .iter()
        .filter(|e| {
            if e.text.to_lowercase().contains(&q) {
                return true;
            }
            if e.kind == ClipboardKind::Image {
                return "image ảnh anh".contains(&q)
                    || e.image
                        .as_ref()
                        .is_some_and(|i| format!("{}x{}", i.width, i.height).contains(&q));
            }
            false
        })
        .cloned()
        .collect()
}

pub fn format_bytes_short(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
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
    let th = theme::active();
    let s = strings(state.lang());
    let enabled = state.config_snapshot().clipboard_history;
    let all_entries = state.clipboard_entries_snapshot();
    let full_query = crate::ui::ime::effective_query(&popup.clip_query, &popup.clip_ime_comp);
    let filtered = filtered_clipboard_entries(&all_entries, &full_query);

    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.begin();
    common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    // Header: title + count badge + Clear + Close
    let title_w = ctx.measure_text(s.clip_title, FontKind::Semi12);
    let title_r = D2D_RECT_F {
        left: 14.0,
        top: 0.0,
        right: 14.0 + title_w + 4.0,
        bottom: 46.0,
    };
    surf.draw_text(
        ctx,
        s.clip_title,
        title_r,
        FontKind::Semi12,
        th.text_bright,
        TextAlign::Left,
    );

    let count_lbl = filtered.len().to_string();
    let count_w = (ctx.measure_text(&count_lbl, FontKind::Small10Semi) + 12.0).max(24.0);
    let count_r = D2D_RECT_F {
        left: title_r.right + 6.0,
        top: 14.0,
        right: title_r.right + 6.0 + count_w,
        bottom: 32.0,
    };
    surf.fill_rounded_rect(count_r, 9.0, th.pill_bg);
    surf.stroke_rounded_rect(count_r, 9.0, th.border_subtle, 1.0, None);
    surf.draw_text(
        ctx,
        &count_lbl,
        count_r,
        FontKind::Small10Semi,
        th.text_muted,
        TextAlign::Center,
    );

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    let _ = common::draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    if !all_entries.is_empty() {
        let clear_w = (ctx.measure_text(s.clip_clear, FontKind::Small11) + 18.0).max(56.0);
        let clear_r = D2D_RECT_F {
            left: close_r.left - 8.0 - clear_w,
            top: 11.0,
            right: close_r.left - 8.0,
            bottom: 37.0,
        };
        let hov = is_hover(clear_r);
        if th.liquid_glass {
            surf.draw_glass_control(
                clear_r,
                13.0,
                if hov {
                    GlassControlStyle::DangerProminent
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            surf.fill_rounded_rect(clear_r, 7.0, if hov { th.danger_bg } else { th.card_bg });
            surf.stroke_rounded_rect(
                clear_r,
                7.0,
                if hov {
                    th.danger_border
                } else {
                    th.border_subtle
                },
                1.0,
                None,
            );
        }
        surf.draw_text(
            ctx,
            s.clip_clear,
            clear_r,
            FontKind::Small11,
            if hov {
                if th.liquid_glass {
                    th.prominent_text
                } else {
                    th.accent_danger
                }
            } else {
                th.text
            },
            TextAlign::Center,
        );
        common::push_hit(&mut popup.hits, clear_r, HitAction::ClipboardClearAll);
    }

    // Filter input
    let search_r = D2D_RECT_F {
        left: 12.0,
        top: 48.0,
        right: w - 12.0,
        bottom: 82.0,
    };
    if th.liquid_glass {
        surf.draw_glass_control(search_r, 10.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(search_r, 8.0, th.input_bg);
        surf.stroke_rounded_rect(search_r, 8.0, th.pill_focused_border, 1.0, None);
    }
    let is_empty_q = full_query.is_empty();
    let shown_q = if is_empty_q {
        s.clip_search_placeholder
    } else {
        &full_query
    };
    let text_r = D2D_RECT_F {
        left: search_r.left + 11.0,
        top: search_r.top,
        right: search_r.right - 11.0,
        bottom: search_r.bottom,
    };
    let (draw_r, full_w) = if is_empty_q {
        (text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_query, FontKind::Regular12);
        let (dr, _) = common::single_line_input_layout(text_r, fw);
        (dr, fw)
    };
    surf.push_clip(text_r);
    surf.draw_text(
        ctx,
        shown_q,
        draw_r,
        FontKind::Regular12,
        if is_empty_q {
            th.text_muted
        } else {
            th.text_bright
        },
        TextAlign::Left,
    );
    if !popup.clip_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.clip_query, FontKind::Regular12);
        let u0 = (draw_r.left + base_w)
            .max(text_r.left)
            .min(text_r.right - 2.0);
        let u1 = (draw_r.left + full_w).min(text_r.right - 2.0);
        if u1 > u0 {
            surf.draw_line(
                (u0, search_r.bottom - 7.0),
                (u1, search_r.bottom - 7.0),
                th.accent_cyan,
                1.2,
                None,
            );
        }
    }
    surf.pop_clip();
    let caret_x = if is_empty_q {
        text_r.left
    } else {
        (draw_r.left + full_w + 2.0).clamp(text_r.left, text_r.right - 2.0)
    };
    let caret_r = D2D_RECT_F {
        left: caret_x,
        top: search_r.top + 9.0,
        right: caret_x + 1.5,
        bottom: search_r.bottom - 9.0,
    };
    if !is_empty_q {
        surf.fill_rect(caret_r, th.accent_cyan);
    }
    popup.ime_caret_rect = Some(caret_r);

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 90.0,
            right: w - 12.0,
            bottom: 91.0,
        },
        th.divider,
    );

    let list_top = 96.0;
    let list_bottom = (h - 30.0).max(list_top);
    let view_h = (list_bottom - list_top).max(0.0);
    let visible = ((view_h / ROW_H).floor() as usize).max(1);
    let len = filtered.len();

    if len == 0 {
        popup.list_droplet.clear();
        let empty_msg = if !enabled && all_entries.is_empty() {
            s.clip_disabled_hint
        } else if all_entries.is_empty() {
            s.clip_empty
        } else {
            s.clip_no_matches
        };
        surf.draw_text(
            ctx,
            empty_msg,
            D2D_RECT_F {
                left: 16.0,
                top: list_top,
                right: w - 16.0,
                bottom: list_bottom,
            },
            FontKind::Small11,
            if !enabled && all_entries.is_empty() {
                th.accent_warn
            } else {
                th.text_muted
            },
            TextAlign::Center,
        );
    } else {
        let selected = popup.clip_selected.min(len - 1);
        popup.clip_selected = selected;
        if popup.clip_follow_selected {
            popup.clip_scroll = clamp_palette_scroll(selected, popup.clip_scroll, len, visible);
        } else {
            popup.clip_scroll = popup.clip_scroll.min(len.saturating_sub(visible));
        }
        let start = popup.clip_scroll;
        let end = (start + visible).min(len);
        let row_right = if len > visible { w - 14.0 } else { w - 10.0 };

        surf.push_clip(D2D_RECT_F {
            left: 0.0,
            top: list_top,
            right: w,
            bottom: list_bottom,
        });
        if th.liquid_glass {
            let rel_sel = selected.saturating_sub(start);
            if selected >= start && selected < end {
                let y0 = list_top + rel_sel as f32 * ROW_H;
                let rh = ((y0 + ROW_H - 3.0).min(list_bottom) - y0).max(1.0);
                if crate::surface::system_reduce_motion() {
                    popup.list_droplet.snap_to(y0, rh);
                } else {
                    popup.list_droplet.set_target(y0, rh);
                }
                if let Some(dr) = popup.list_droplet.render_rect_vertical(10.0, row_right) {
                    surf.draw_glass_control(dr, 10.0, GlassControlStyle::Prominent);
                }
            } else {
                popup.list_droplet.clear();
            }
        } else {
            popup.list_droplet.clear();
        }

        for (rel, idx) in (start..end).enumerate() {
            let entry = &filtered[idx];
            let y0 = list_top + rel as f32 * ROW_H;
            let rr = D2D_RECT_F {
                left: 10.0,
                top: y0,
                right: row_right,
                bottom: y0 + ROW_H - 3.0,
            };
            let is_sel = idx == selected;
            let hovered = is_hover(rr);
            let on_apple_sel = is_sel && th.liquid_glass;
            if is_sel && !th.liquid_glass {
                surf.fill_rounded_rect(rr, 7.0, th.pill_focused_bg);
                surf.stroke_rounded_rect(rr, 7.0, th.pill_focused_border, 1.0, None);
            } else if hovered && !is_sel {
                surf.fill_rounded_rect(rr, 7.0, th.card_hover);
                surf.stroke_rounded_rect(rr, 7.0, th.border_subtle, 1.0, None);
            }

            if entry.pinned {
                surf.fill_rounded_rect(
                    D2D_RECT_F {
                        left: rr.left + 3.0,
                        top: rr.top + 8.0,
                        right: rr.left + 6.0,
                        bottom: rr.bottom - 8.0,
                    },
                    1.5,
                    if on_apple_sel {
                        th.prominent_text
                    } else {
                        th.accent_warn
                    },
                );
            }

            // Right metadata & inline action buttons
            let is_files = entry.kind == ClipboardKind::Files;
            let is_image = entry.kind == ClipboardKind::Image;
            let swatch_rgb = (!is_files && !is_image)
                .then(|| parse_clipboard_color(&entry.text))
                .flatten();
            let size_lbl = if is_image {
                let bytes = entry.image.as_ref().map_or(0, |i| i.png.len());
                format_bytes_short(bytes)
            } else if is_files {
                let n = clipboard_file_paths(&entry.text).len().max(1);
                match state.lang() {
                    Lang::Vi => format!("{n} tệp"),
                    Lang::En if n == 1 => "1 file".into(),
                    Lang::En => format!("{n} files"),
                }
            } else if swatch_rgb.is_some() {
                s.clip_color_badge.into()
            } else {
                format_bytes_short(entry.text.len())
            };
            let size_w = (ctx.measure_text(&size_lbl, FontKind::Small10) + 10.0).max(38.0);
            let mut right_edge = rr.right - 8.0;
            let del_r = D2D_RECT_F {
                left: right_edge - 20.0,
                top: rr.top + (rr.bottom - rr.top - 20.0) * 0.5,
                right: right_edge,
                bottom: rr.top + (rr.bottom - rr.top + 20.0) * 0.5,
            };
            let pin_r = D2D_RECT_F {
                left: del_r.left - 24.0,
                top: del_r.top,
                right: del_r.left - 4.0,
                bottom: del_r.bottom,
            };
            let show_btns = is_sel || hovered;
            if show_btns {
                right_edge = pin_r.left - 6.0;
            }

            let size_r = D2D_RECT_F {
                left: right_edge - size_w,
                top: rr.top,
                right: right_edge,
                bottom: rr.bottom,
            };
            surf.draw_text(
                ctx,
                &size_lbl,
                size_r,
                FontKind::Small10,
                if on_apple_sel {
                    th.prominent_text
                } else {
                    th.text_muted
                },
                TextAlign::Right,
            );
            let text_right = (size_r.left - 8.0).max(rr.left + 16.0);

            if show_btns {
                let pin_hov = is_hover(pin_r);
                let del_hov = is_hover(del_r);
                if th.liquid_glass {
                    surf.draw_glass_control(
                        pin_r,
                        10.0,
                        if pin_hov {
                            GlassControlStyle::Hover
                        } else if entry.pinned {
                            GlassControlStyle::Warn
                        } else {
                            GlassControlStyle::Regular
                        },
                    );
                    surf.draw_glass_control(
                        del_r,
                        10.0,
                        if del_hov {
                            GlassControlStyle::DangerProminent
                        } else {
                            GlassControlStyle::Regular
                        },
                    );
                } else {
                    surf.fill_rounded_rect(
                        pin_r,
                        4.0,
                        if pin_hov {
                            th.pill_focused_bg
                        } else {
                            th.btn_icon_bg
                        },
                    );
                    surf.fill_rounded_rect(
                        del_r,
                        4.0,
                        if del_hov {
                            th.danger_bg
                        } else {
                            th.btn_icon_bg
                        },
                    );
                }
                surf.draw_text(
                    ctx,
                    if entry.pinned {
                        theme::icons::CHECK_CIRCLE
                    } else {
                        theme::icons::CIRCLE_O
                    },
                    pin_r,
                    FontKind::Icon13,
                    if on_apple_sel {
                        th.prominent_text
                    } else if entry.pinned {
                        th.accent_warn
                    } else {
                        th.text_muted
                    },
                    TextAlign::Center,
                );
                surf.draw_text(
                    ctx,
                    theme::icons::CLOSE,
                    del_r,
                    FontKind::Icon13,
                    if del_hov {
                        if th.liquid_glass {
                            th.prominent_text
                        } else {
                            th.accent_danger
                        }
                    } else if on_apple_sel {
                        th.prominent_text
                    } else {
                        th.text_muted
                    },
                    TextAlign::Center,
                );
            }

            let mut text_left = rr.left + 12.0;
            if let Some(img) = is_image.then_some(entry.image.as_ref()).flatten() {
                let box_w = 50.0f32;
                let box_h = 30.0f32;
                let box_y = rr.top + ((rr.bottom - rr.top) - box_h) * 0.5;
                let thumb_box = D2D_RECT_F {
                    left: text_left,
                    top: box_y,
                    right: text_left + box_w,
                    bottom: box_y + box_h,
                };
                surf.fill_rounded_rect(thumb_box, 5.0, th.card_bg);
                if let std::collections::hash_map::Entry::Vacant(slot) =
                    popup.clip_img_bmps.entry(img.hash)
                {
                    if let Some(bmp) =
                        surf.create_bitmap_bgra(img.thumb_w, img.thumb_h, &img.thumb_bgra)
                    {
                        slot.insert(bmp);
                    }
                }
                if let Some(bmp) = popup.clip_img_bmps.get(&img.hash) {
                    let iw = (box_w - 2.0).max(1.0);
                    let ih = (box_h - 2.0).max(1.0);
                    let scale =
                        (iw / img.thumb_w.max(1) as f32).min(ih / img.thumb_h.max(1) as f32);
                    let dw = (img.thumb_w as f32 * scale).clamp(1.0, iw);
                    let dh = (img.thumb_h as f32 * scale).clamp(1.0, ih);
                    let dx = thumb_box.left + (box_w - dw) * 0.5;
                    let dy = thumb_box.top + (box_h - dh) * 0.5;
                    surf.draw_bitmap(
                        bmp,
                        D2D_RECT_F {
                            left: dx,
                            top: dy,
                            right: dx + dw,
                            bottom: dy + dh,
                        },
                    );
                }
                surf.stroke_rounded_rect(thumb_box, 5.0, th.border_subtle, 1.0, None);
                text_left = thumb_box.right + 8.0;
            } else if let Some((r, g, b)) = swatch_rgb {
                let sw_y = rr.top + ((rr.bottom - rr.top) - 16.0) * 0.5;
                let sw_r = D2D_RECT_F {
                    left: text_left,
                    top: sw_y,
                    right: text_left + 16.0,
                    bottom: sw_y + 16.0,
                };
                surf.fill_rounded_rect(
                    sw_r,
                    4.0,
                    D2D1_COLOR_F {
                        r: r as f32 / 255.0,
                        g: g as f32 / 255.0,
                        b: b as f32 / 255.0,
                        a: 1.0,
                    },
                );
                surf.stroke_rounded_rect(sw_r, 4.0, th.border_subtle, 1.0, None);
                text_left = sw_r.right + 8.0;
            } else if is_files {
                let badge_y = rr.top + ((rr.bottom - rr.top) - 18.0) * 0.5;
                let badge_r = D2D_RECT_F {
                    left: text_left,
                    top: badge_y,
                    right: text_left + 22.0,
                    bottom: badge_y + 18.0,
                };
                surf.fill_rounded_rect(badge_r, 4.0, th.pill_bg);
                surf.draw_text(
                    ctx,
                    theme::icons::APP_FOLDER,
                    badge_r,
                    FontKind::Icon13,
                    if on_apple_sel {
                        th.prominent_text
                    } else {
                        th.accent_sky
                    },
                    TextAlign::Center,
                );
                text_left = badge_r.right + 7.0;
            }

            let preview = if let Some(img) = is_image.then_some(entry.image.as_ref()).flatten() {
                match state.lang() {
                    Lang::Vi => format!("Ảnh · {}×{}", img.width, img.height),
                    Lang::En => format!("Image · {}×{}", img.width, img.height),
                }
            } else if is_files {
                format_clipboard_files_label(&entry.text)
            } else {
                clipboard_preview(&entry.text)
            };
            let preview_r = D2D_RECT_F {
                left: text_left,
                top: rr.top,
                right: text_right,
                bottom: rr.bottom,
            };
            surf.draw_text(
                ctx,
                &preview,
                preview_r,
                FontKind::Regular12,
                if on_apple_sel {
                    th.prominent_text
                } else if is_sel {
                    th.text_bright
                } else {
                    th.text
                },
                TextAlign::Left,
            );

            // Push row copy hit BEFORE pin/delete so button hits take priority.
            common::push_hit(
                &mut popup.hits,
                rr,
                HitAction::ClipboardCopy(entry.text.clone()),
            );
            if show_btns {
                common::push_hit(
                    &mut popup.hits,
                    pin_r,
                    HitAction::ClipboardPin(entry.text.clone()),
                );
                common::push_hit(
                    &mut popup.hits,
                    del_r,
                    HitAction::ClipboardDelete(entry.text.clone()),
                );
            }
        }
        surf.pop_clip();

        if len > visible {
            let track_h = view_h;
            let thumb_h = ((visible as f32 / len as f32) * track_h).max(20.0);
            let max_scroll = (len - visible).max(1) as f32;
            let ratio = (start as f32 / max_scroll).clamp(0.0, 1.0);
            let thumb_y = list_top + ratio * (track_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: w - 8.0,
                    top: thumb_y,
                    right: w - 4.0,
                    bottom: thumb_y + thumb_h,
                },
                2.0,
                common::scrollbar_color(&th),
            );
        }
    }

    // Footer hint
    let footer_r = D2D_RECT_F {
        left: 14.0,
        top: h - 26.0,
        right: w - 14.0,
        bottom: h - 4.0,
    };
    let footer_txt = if !enabled && !all_entries.is_empty() {
        s.clip_disabled_hint
    } else {
        s.clip_hint
    };
    surf.draw_text(
        ctx,
        footer_txt,
        footer_r,
        FontKind::Small10,
        if !enabled && !all_entries.is_empty() {
            th.accent_warn
        } else {
            th.text_muted
        },
        TextAlign::Left,
    );

    crate::ui::popups::common::draw_active_toast(ctx, surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
}

impl UiShell {
    pub fn open_clipboard_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Clipboard, m);
        }
    }

    pub fn clipboard_filtered_entries(&self) -> Vec<ClipboardEntry> {
        let all = self.svc.state.clipboard_entries_snapshot();
        let full_query =
            crate::ui::ime::effective_query(&self.popup.clip_query, &self.popup.clip_ime_comp);
        filtered_clipboard_entries(&all, &full_query)
    }

    fn clipboard_payload_for_key(
        &self,
        key: String,
    ) -> Option<crate::services::actions::ClipboardWritePayload> {
        use crate::services::actions::ClipboardWritePayload;
        match self.svc.state.clipboard_entry(&key) {
            Some(entry) if entry.kind == ClipboardKind::Image => {
                entry.image.map(ClipboardWritePayload::Image)
            }
            Some(entry) if entry.kind == ClipboardKind::Files => Some(
                ClipboardWritePayload::Files(clipboard_file_paths(&entry.text)),
            ),
            _ => Some(ClipboardWritePayload::Text(key)),
        }
    }

    pub fn copy_clipboard_key(&mut self, key: String) {
        use crate::services::actions::{ClipboardWritePayload, SysAction};
        let Some(payload) = self.clipboard_payload_for_key(key) else {
            return;
        };
        let act = match payload {
            ClipboardWritePayload::Image(img) => SysAction::CopyImage(img),
            ClipboardWritePayload::Files(paths) => SysAction::CopyFiles(paths),
            ClipboardWritePayload::Text(text) => SysAction::CopyText(text),
        };
        self.svc.actions.send(act);
    }

    pub fn paste_clipboard_key(&mut self, key: String) {
        let Some(payload) = self.clipboard_payload_for_key(key) else {
            return;
        };
        let target_hwnd = self.close_popup_restore_focus();
        self.svc
            .actions
            .send(crate::services::actions::SysAction::PasteClipboard {
                payload,
                target_hwnd,
            });
    }

    pub fn clipboard_paste_selected(&mut self) {
        let filtered = self.clipboard_filtered_entries();
        if let Some(entry) = filtered.get(self.popup.clip_selected) {
            self.paste_clipboard_key(entry.text.clone());
        }
    }

    pub fn clipboard_toggle_pin_selected(&mut self) {
        let filtered = self.clipboard_filtered_entries();
        if let Some(entry) = filtered.get(self.popup.clip_selected) {
            self.svc.state.toggle_clipboard_pin(&entry.text);
            self.render_popup();
        }
    }

    pub fn clipboard_delete_selected(&mut self) {
        let filtered = self.clipboard_filtered_entries();
        if let Some(entry) = filtered.get(self.popup.clip_selected) {
            if self.svc.state.delete_clipboard_entry(&entry.text) {
                let new_len = filtered.len().saturating_sub(1);
                if new_len == 0 {
                    self.popup.clip_selected = 0;
                    self.popup.clip_scroll = 0;
                } else {
                    self.popup.clip_selected = self.popup.clip_selected.min(new_len - 1);
                }
                self.render_popup();
            }
        }
    }

    pub fn clipboard_clear_all(&mut self) {
        if self.svc.state.clear_clipboard_history(true) > 0 {
            self.popup.clip_img_bmps.clear();
            self.popup.clip_selected = 0;
            self.popup.clip_scroll = 0;
            let msg = strings(self.svc.state.lang()).toast_clip_cleared;
            self.svc.state.set_toast(msg, false, 1800);
            self.render_popup();
        }
    }
}
