use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::palette::{parse_query, PaletteAction, PaletteMode};
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState};

fn is_local_existing_path(target: &str) -> bool {
    let lower = target.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("mailto:")
        || lower.starts_with("ms-settings:")
        || lower.starts_with("shell:")
    {
        return false;
    }
    std::path::Path::new(target).exists()
}

fn palette_fallback_icon(entry: &crate::core::palette::PaletteEntry) -> &'static str {
    match &entry.action {
        PaletteAction::FocusWorkspace(_) => theme::icons::WIN,
        PaletteAction::ShellExec(_) | PaletteAction::CustomExec { .. } => theme::icons::APP_TERM,
        PaletteAction::OpenTarget(t) => {
            if t.starts_with("ms-settings:") {
                theme::icons::COG
            } else if t.starts_with("http://")
                || t.starts_with("https://")
                || t.starts_with("mailto:")
            {
                theme::icons::APP_WEB
            } else {
                theme::icons::APP_FOLDER
            }
        }
        PaletteAction::CopyText(_) => {
            if entry.badge == "CALC" {
                theme::icons::TUNE
            } else {
                theme::icons::APP_DOC
            }
        }
        PaletteAction::SysPower(op) => match op {
            crate::ui::PowerOp::Lock => theme::icons::LOCK,
            crate::ui::PowerOp::Sleep => theme::icons::SLEEP,
            crate::ui::PowerOp::Restart => theme::icons::RESTART,
            crate::ui::PowerOp::Shutdown => theme::icons::POWER,
        },
        PaletteAction::EmptyRecycleBin => theme::icons::CLOSE,
        PaletteAction::OpenConfig => theme::icons::COG,
        PaletteAction::CopyDiagnostics => theme::icons::BOLT,
        _ => theme::icons::BOLT,
    }
}

pub const VISIBLE_ROWS: usize = 8;
const ROW_H: f32 = 38.0;

pub fn clamp_palette_scroll(selected: usize, scroll: usize, len: usize, visible: usize) -> usize {
    if visible == 0 || len <= visible {
        return 0;
    }
    let max_scroll = len - visible;
    let mut s = scroll.min(max_scroll);
    if selected < s {
        s = selected;
    } else if selected >= s + visible {
        s = selected + 1 - visible;
    }
    s.min(max_scroll)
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
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.begin();
    crate::ui::popups::common::draw_panel_kind(surf, w, h, crate::surface::GlassKind::PopupText);

    // Search bar with active mode pill on the left
    let search_r = D2D_RECT_F {
        left: 12.0,
        top: 12.0,
        right: w - 12.0,
        bottom: 50.0,
    };
    if th.liquid_glass {
        surf.draw_glass_control(search_r, 12.0, GlassControlStyle::Container);
    } else {
        surf.fill_rounded_rect(search_r, 8.0, th.input_bg);
        surf.stroke_rounded_rect(search_r, 8.0, th.pill_focused_border, 1.0, None);
    }

    let full_query = crate::ui::ime::effective_query(&popup.palette_query, &popup.palette_ime_comp);
    let (mode, _) = parse_query(&full_query);
    let mode_label = match mode {
        PaletteMode::All => s.palette_mode_all,
        PaletteMode::Windows => s.palette_mode_win,
        PaletteMode::Commands => s.palette_mode_cmd,
        PaletteMode::Workspaces => s.palette_mode_ws,
        PaletteMode::Shell => s.palette_mode_shell,
        PaletteMode::Calc => s.palette_mode_calc,
        PaletteMode::Clipboard => s.palette_mode_clip,
        PaletteMode::Web => s.palette_mode_web,
        PaletteMode::Settings => s.palette_mode_settings,
    };
    let mode_w = (ctx.measure_text(mode_label, FontKind::Small10Semi) + 14.0).max(36.0);
    let mode_r = D2D_RECT_F {
        left: search_r.left + 8.0,
        top: search_r.top + 8.0,
        right: search_r.left + 8.0 + mode_w,
        bottom: search_r.bottom - 8.0,
    };
    let mode_rad = if th.liquid_glass { 7.0 } else { 5.0 };
    surf.fill_rounded_rect(mode_r, mode_rad, th.pill_focused_bg);
    surf.stroke_rounded_rect(mode_r, mode_rad, th.pill_focused_border, 1.0, None);
    surf.draw_text(
        ctx,
        mode_label,
        mode_r,
        FontKind::Small10Semi,
        if th.liquid_glass {
            th.prominent_text
        } else {
            th.accent_cyan
        },
        TextAlign::Center,
    );

    let text_r = D2D_RECT_F {
        left: mode_r.right + 10.0,
        top: search_r.top,
        right: search_r.right - 10.0,
        bottom: search_r.bottom,
    };
    let is_empty_q = full_query.is_empty();
    let shown_text = if is_empty_q {
        s.palette_placeholder
    } else {
        full_query.as_str()
    };
    let (draw_r, full_w) = if is_empty_q {
        (text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_query, FontKind::Regular12);
        let (dr, _) = crate::ui::popups::common::single_line_input_layout(text_r, fw);
        (dr, fw)
    };
    surf.push_clip(text_r);
    surf.draw_text(
        ctx,
        shown_text,
        draw_r,
        FontKind::Regular12,
        if is_empty_q {
            th.text_muted
        } else {
            th.text_bright
        },
        TextAlign::Left,
    );
    if !popup.palette_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.palette_query, FontKind::Regular12);
        let u0 = (draw_r.left + base_w)
            .max(text_r.left)
            .min(text_r.right - 2.0);
        let u1 = (draw_r.left + full_w).min(text_r.right - 2.0);
        if u1 > u0 {
            surf.draw_line(
                (u0, search_r.bottom - 9.0),
                (u1, search_r.bottom - 9.0),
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
        (draw_r.left + full_w).clamp(text_r.left, text_r.right - 2.0)
    };
    let caret_r = D2D_RECT_F {
        left: caret_x,
        top: search_r.top + 10.0,
        right: caret_x + 1.5,
        bottom: search_r.bottom - 10.0,
    };
    surf.draw_line(
        (caret_x, caret_r.top),
        (caret_x, caret_r.bottom),
        th.accent_cyan,
        1.5,
        None,
    );
    popup.ime_caret_rect = Some(caret_r);

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 58.0,
            right: w - 12.0,
            bottom: 59.0,
        },
        th.divider,
    );

    // Results list (up to 8 visible rows)
    let list_top = 66.0;
    let footer_top = (h - 28.0).max(list_top);
    let list_bottom = (footer_top - 1.0).max(list_top);
    let list_rect = D2D_RECT_F {
        left: 10.0,
        top: list_top,
        right: w - 10.0,
        bottom: list_bottom,
    };
    let view_h = (list_bottom - list_top).max(0.0);
    let visible = ((view_h / ROW_H).floor() as usize).clamp(1, VISIBLE_ROWS);
    let len = popup.palette_entries.len();
    if popup.palette_follow_selected {
        popup.palette_scroll =
            clamp_palette_scroll(popup.palette_selected, popup.palette_scroll, len, visible);
    } else {
        popup.palette_scroll = popup.palette_scroll.min(len.saturating_sub(visible));
    }

    surf.push_clip(list_rect);
    if popup.palette_entries.is_empty() {
        popup.list_droplet.clear();
        surf.draw_text(
            ctx,
            s.palette_empty,
            list_rect,
            FontKind::Regular12,
            th.text_muted,
            TextAlign::Center,
        );
    } else {
        let row_right = if len > visible { w - 14.0 } else { w - 10.0 };
        if th.liquid_glass {
            if popup.palette_selected >= popup.palette_scroll
                && popup.palette_selected < popup.palette_scroll + visible
            {
                let rel_sel = popup.palette_selected - popup.palette_scroll;
                let y0 = list_top + (rel_sel as f32) * ROW_H;
                let rh = ((y0 + ROW_H - 2.0).min(list_bottom) - y0).max(1.0);
                if crate::surface::system_reduce_motion() {
                    popup.list_droplet.snap_to(y0, rh);
                } else {
                    popup.list_droplet.set_target(y0, rh);
                }
                if let Some(dr) = popup.list_droplet.render_rect_vertical(10.0, row_right) {
                    surf.draw_glass_control(dr, 12.0, GlassControlStyle::Prominent);
                }
            } else {
                popup.list_droplet.clear();
            }
        } else {
            popup.list_droplet.clear();
        }
        for rel in 0..visible {
            let abs_idx = popup.palette_scroll + rel;
            let Some(entry) = popup.palette_entries.get(abs_idx) else {
                break;
            };
            let y0 = list_top + (rel as f32) * ROW_H;
            let rr = D2D_RECT_F {
                left: 10.0,
                top: y0,
                right: row_right,
                bottom: (y0 + ROW_H - 2.0).min(list_bottom),
            };
            let selected = abs_idx == popup.palette_selected;
            let hovered = is_hover(rr);
            if th.liquid_glass {
                if !selected && hovered {
                    surf.draw_glass_control(rr, 12.0, GlassControlStyle::Hover);
                }
            } else if selected {
                surf.fill_rounded_rect(rr, 7.0, th.pill_focused_bg);
                surf.stroke_rounded_rect(rr, 7.0, th.pill_focused_border, 1.0, None);
            } else if hovered {
                surf.fill_rounded_rect(rr, 7.0, th.card_hover);
                surf.stroke_rounded_rect(rr, 7.0, th.border_subtle, 1.0, None);
            }

            let badge_w = (ctx.measure_text(&entry.badge, FontKind::Small10Semi) + 12.0).max(34.0);
            let badge_r = D2D_RECT_F {
                left: rr.right - 8.0 - badge_w,
                top: rr.top + 8.0,
                right: rr.right - 8.0,
                bottom: rr.bottom - 8.0,
            };
            let is_min = entry.badge == "MIN";
            let is_confirming = selected && popup.palette_confirm.as_ref() == Some(&entry.action);
            if is_confirming {
                surf.stroke_rounded_rect(
                    rr,
                    if th.liquid_glass { 12.0 } else { 7.0 },
                    th.accent_danger,
                    1.5,
                    None,
                );
            }
            let badge_accent = match entry.badge.as_str() {
                "CALC" | "RULE" | "PROC" | "TITLE" | "GEOM" | "SET" => Some(th.accent_teal),
                "CLIP" | "PATH" => Some(th.accent_indigo),
                "PIN" => Some(th.accent_warn),
                "SNIP" | "ADD" | "USER" => Some(th.accent_cyan),
                "APP" | "OUT" | "PWR" | "WEB" | "BMK" => Some(th.accent_sky),
                _ => None,
            };
            let on_apple_sel = selected && th.liquid_glass;
            surf.fill_rounded_rect(
                badge_r,
                4.0,
                if on_apple_sel {
                    theme::rgba(0, 0, 0, 0.22)
                } else if is_min {
                    th.paused_bg
                } else {
                    th.pill_bg
                },
            );
            surf.stroke_rounded_rect(
                badge_r,
                4.0,
                if on_apple_sel {
                    theme::rgba(255, 255, 255, 0.36)
                } else {
                    badge_accent.unwrap_or(if is_min {
                        th.paused_border
                    } else {
                        th.border_subtle
                    })
                },
                1.0,
                None,
            );
            surf.draw_text(
                ctx,
                &entry.badge,
                badge_r,
                FontKind::Small10Semi,
                if on_apple_sel {
                    th.prominent_text
                } else {
                    badge_accent.unwrap_or(if is_min {
                        th.accent_warn
                    } else if selected {
                        th.accent_cyan
                    } else {
                        th.text_muted
                    })
                },
                TextAlign::Center,
            );

            let is_clip_item = entry.mode == PaletteMode::Clipboard
                && matches!(entry.badge.as_str(), "CLIP" | "PIN" | "IMG");
            let show_clip_btns = is_clip_item && (selected || hovered);
            let mut right_edge = badge_r.left - 8.0;
            let mut pin_r = None;
            let mut del_r = None;
            if show_clip_btns {
                let btn_sz = 20.0;
                let btn_top = rr.top + (rr.bottom - rr.top - btn_sz) * 0.5;
                let dr = D2D_RECT_F {
                    left: right_edge - btn_sz,
                    top: btn_top,
                    right: right_edge,
                    bottom: btn_top + btn_sz,
                };
                let pr = D2D_RECT_F {
                    left: dr.left - 4.0 - btn_sz,
                    top: btn_top,
                    right: dr.left - 4.0,
                    bottom: btn_top + btn_sz,
                };
                right_edge = pr.left - 6.0;

                let is_pinned = entry.badge == "PIN";
                if th.liquid_glass {
                    surf.draw_glass_control(
                        pr,
                        10.0,
                        if is_hover(pr) {
                            GlassControlStyle::Hover
                        } else if is_pinned {
                            GlassControlStyle::Warn
                        } else {
                            GlassControlStyle::Regular
                        },
                    );
                } else {
                    surf.fill_rounded_rect(
                        pr,
                        4.0,
                        if is_hover(pr) {
                            th.pill_focused_bg
                        } else {
                            th.btn_icon_bg
                        },
                    );
                }
                surf.draw_text(
                    ctx,
                    if is_pinned {
                        theme::icons::CHECK_CIRCLE
                    } else {
                        theme::icons::CIRCLE_O
                    },
                    pr,
                    FontKind::Icon13,
                    if on_apple_sel {
                        th.prominent_text
                    } else if is_pinned {
                        th.accent_warn
                    } else {
                        th.text_muted
                    },
                    TextAlign::Center,
                );
                if th.liquid_glass {
                    surf.draw_glass_control(
                        dr,
                        10.0,
                        if is_hover(dr) {
                            GlassControlStyle::DangerProminent
                        } else {
                            GlassControlStyle::Regular
                        },
                    );
                } else {
                    surf.fill_rounded_rect(
                        dr,
                        4.0,
                        if is_hover(dr) {
                            th.danger_bg
                        } else {
                            th.btn_icon_bg
                        },
                    );
                }
                surf.draw_text(
                    ctx,
                    theme::icons::CLOSE,
                    dr,
                    FontKind::Icon13,
                    if is_hover(dr) {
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
                pin_r = Some(pr);
                del_r = Some(dr);
            }

            let icon_sz = 18.0;
            let icon_r = D2D_RECT_F {
                left: rr.left + 9.0,
                top: rr.top + (rr.bottom - rr.top - icon_sz) * 0.5,
                right: rr.left + 9.0 + icon_sz,
                bottom: rr.top + (rr.bottom - rr.top + icon_sz) * 0.5,
            };
            let icon_col = if on_apple_sel {
                th.prominent_text
            } else {
                badge_accent.unwrap_or(if selected {
                    th.accent_cyan
                } else {
                    th.text_muted
                })
            };
            match &entry.action {
                PaletteAction::FocusWindow(hwnd_raw) => {
                    crate::ui::popups::app_icon::draw_app_icon_bare(
                        ctx,
                        surf,
                        &mut popup.app_icon_bmps,
                        *hwnd_raw,
                        &entry.subtitle,
                        icon_r,
                        icon_col,
                        1.0,
                    );
                }
                PaletteAction::LaunchApp(path) => {
                    let cmd_str = path.to_string_lossy();
                    crate::ui::popups::app_icon::draw_pinned_app_icon(
                        ctx,
                        surf,
                        &mut popup.palette_file_icon_bmps,
                        &cmd_str,
                        &entry.title,
                        icon_r,
                        icon_col,
                        1.0,
                    );
                }
                PaletteAction::OpenTarget(t) if is_local_existing_path(t) => {
                    crate::ui::popups::app_icon::draw_pinned_app_icon(
                        ctx,
                        surf,
                        &mut popup.palette_file_icon_bmps,
                        t,
                        &entry.title,
                        icon_r,
                        icon_col,
                        1.0,
                    );
                }
                _ => {
                    surf.draw_text(
                        ctx,
                        palette_fallback_icon(entry),
                        icon_r,
                        FontKind::Icon13,
                        icon_col,
                        TextAlign::Center,
                    );
                }
            }

            let t_left = icon_r.right + 8.0;
            let t_right = right_edge.max(t_left);
            let title_col = if selected { th.prominent_text } else { th.text };
            let hl_col = if on_apple_sel {
                th.prominent_text
            } else {
                th.accent_cyan
            };
            let sub_col = if on_apple_sel {
                crate::core::theme::rgba(255, 255, 255, 0.84)
            } else {
                th.text_muted
            };
            if entry.subtitle.is_empty() {
                surf.draw_text_highlighted(
                    ctx,
                    &entry.title,
                    &entry.match_indices,
                    D2D_RECT_F {
                        left: t_left,
                        top: rr.top,
                        right: t_right,
                        bottom: rr.bottom,
                    },
                    FontKind::Regular12,
                    title_col,
                    hl_col,
                    TextAlign::Left,
                );
            } else {
                surf.draw_text_highlighted(
                    ctx,
                    &entry.title,
                    &entry.match_indices,
                    D2D_RECT_F {
                        left: t_left,
                        top: rr.top + 2.0,
                        right: t_right,
                        bottom: rr.top + 20.0,
                    },
                    FontKind::Regular12,
                    title_col,
                    hl_col,
                    TextAlign::Left,
                );
                surf.draw_text(
                    ctx,
                    &entry.subtitle,
                    D2D_RECT_F {
                        left: t_left,
                        top: rr.top + 19.0,
                        right: t_right,
                        bottom: rr.bottom - 2.0,
                    },
                    FontKind::Small10,
                    sub_col,
                    TextAlign::Left,
                );
            }

            popup.hits.push(HitRect {
                rect: rr,
                action: HitAction::PaletteRun(abs_idx),
                tooltip: None,
            });
            if let Some(pr) = pin_r {
                popup.hits.push(HitRect {
                    rect: pr,
                    action: HitAction::PaletteTogglePin(abs_idx),
                    tooltip: None,
                });
            }
            if let Some(dr) = del_r {
                popup.hits.push(HitRect {
                    rect: dr,
                    action: HitAction::PaletteDeleteClip(abs_idx),
                    tooltip: None,
                });
            }
        }
    }
    surf.pop_clip();

    if len > visible && view_h > 0.0 {
        let thumb_h = (view_h * (visible as f32 / len as f32)).max(22.0);
        let max_scroll = (len - visible) as f32;
        let ty = list_top + (popup.palette_scroll as f32 / max_scroll) * (view_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: w - 9.0,
                top: ty,
                right: w - 5.0,
                bottom: ty + thumb_h,
            },
            2.0,
            crate::ui::popups::common::scrollbar_color(&th),
        );
    }

    // Footer hint
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: list_bottom,
            right: w - 12.0,
            bottom: footer_top,
        },
        th.divider,
    );
    let is_confirm_active = popup.palette_confirm.is_some();
    surf.draw_text(
        ctx,
        if is_confirm_active {
            s.palette_confirm_hint
        } else {
            s.palette_hint
        },
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: h,
        },
        FontKind::Small10,
        if is_confirm_active {
            th.accent_danger
        } else {
            th.text_muted
        },
        TextAlign::Center,
    );

    crate::ui::popups::common::draw_active_toast(ctx, surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
