use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
};

use crate::core::i18n::{format_load_more, Lang, Strings};
use crate::core::theme::{self, icons};
use crate::services::wallpapers::{WallpaperItem, WallpaperManager, UPLOADS_FOLDER};
use crate::surface::{D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, PopupState};

pub const WP_GRID_COLS: usize = 3;
pub const WP_FOOTER_H: f32 = 24.0;
pub const WP_PAGE_SIZE: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WpGridDir {
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WpKeyAction {
    ClosePopup,
    ExitAndClearSearch,
    FocusSearch,
    Navigate(WpGridDir),
    ApplySelected,
    Backspace,
    ClearQuery,
    PasteQuery,
}

/// Filters catalog items by selected folder (`"__ALL__"` matches all) and case-insensitive query.
pub fn filter_wallpapers<'a>(
    items: &'a [WallpaperItem],
    folder: &str,
    query: &str,
) -> Vec<&'a WallpaperItem> {
    let q = query.trim().to_lowercase();
    items
        .iter()
        .filter(|it| {
            if folder != "__ALL__" && it.folder != folder {
                return false;
            }
            if !q.is_empty() && !it.rel.to_lowercase().contains(&q) {
                return false;
            }
            true
        })
        .collect()
}

/// Moves keyboard selection across the 2D wallpaper grid with safe wrap/clamp behavior.
pub fn step_wallpaper_grid_selection(
    cur: Option<usize>,
    count: usize,
    cols: usize,
    dir: WpGridDir,
) -> Option<usize> {
    if count == 0 {
        return None;
    }
    let cols = cols.max(1);
    let last = count - 1;
    let Some(idx) = cur.map(|i| i.min(last)) else {
        return Some(match dir {
            WpGridDir::Left | WpGridDir::Up | WpGridDir::End => last,
            WpGridDir::Right | WpGridDir::Down | WpGridDir::Home => 0,
        });
    };

    let next = match dir {
        WpGridDir::Home => 0,
        WpGridDir::End => last,
        WpGridDir::Left => {
            if idx == 0 {
                last
            } else {
                idx - 1
            }
        }
        WpGridDir::Right => {
            if idx >= last {
                0
            } else {
                idx + 1
            }
        }
        WpGridDir::Down => {
            if idx + cols <= last {
                idx + cols
            } else if idx / cols < last / cols {
                last
            } else {
                idx % cols
            }
        }
        WpGridDir::Up => {
            if idx >= cols {
                idx - cols
            } else {
                let last_row = last / cols;
                if last_row == 0 {
                    idx
                } else {
                    let cand = last_row * cols + idx;
                    if cand <= last {
                        cand
                    } else if last_row > 1 {
                        (last_row - 1) * cols + idx
                    } else {
                        last
                    }
                }
            }
        }
    };
    Some(next)
}

/// Computes `wp_scroll_y` so the row containing `selected_idx` stays fully visible inside the grid.
pub fn compute_wp_auto_scroll(
    selected_idx: usize,
    cols: usize,
    card_h: f32,
    grid_gap: f32,
    view_h: f32,
    cur_scroll_y: f32,
    max_scroll_y: f32,
) -> f32 {
    let cols = cols.max(1);
    let max_scroll = max_scroll_y.max(0.0);
    if view_h <= 0.0 || max_scroll <= 0.0 {
        return 0.0;
    }
    let row = selected_idx / cols;
    let stride = card_h + grid_gap;
    let item_top = (row as f32) * stride;
    let item_bottom = item_top + card_h;
    let next = if item_top < cur_scroll_y {
        item_top
    } else if item_bottom > cur_scroll_y + view_h {
        (item_bottom - view_h).max(0.0)
    } else {
        cur_scroll_y
    };
    next.clamp(0.0, max_scroll)
}

/// Resolves `WM_KEYDOWN` for `PopupKind::Wallpapers`, supporting grid navigation, `Ctrl+F` search,
/// and 2-step `Esc` (clears active search/filter before closing popup).
pub fn resolve_wallpaper_key(
    vk: u16,
    ctrl_down: bool,
    alt_down: bool,
    shift_down: bool,
    search_focused: bool,
    has_query_or_ime: bool,
) -> Option<WpKeyAction> {
    if vk == VK_ESCAPE.0 {
        return Some(if search_focused || has_query_or_ime {
            WpKeyAction::ExitAndClearSearch
        } else {
            WpKeyAction::ClosePopup
        });
    }
    if alt_down {
        return None;
    }
    if ctrl_down && !shift_down && vk == b'F' as u16 {
        return Some(WpKeyAction::FocusSearch);
    }
    if search_focused {
        if ctrl_down {
            return match vk {
                v if v == VK_BACK.0 => Some(WpKeyAction::ClearQuery),
                v if v == b'V' as u16 => Some(WpKeyAction::PasteQuery),
                _ => None,
            };
        }
        return match vk {
            v if v == VK_LEFT.0 => Some(WpKeyAction::Navigate(WpGridDir::Left)),
            v if v == VK_RIGHT.0 => Some(WpKeyAction::Navigate(WpGridDir::Right)),
            v if v == VK_UP.0 => Some(WpKeyAction::Navigate(WpGridDir::Up)),
            v if v == VK_DOWN.0 => Some(WpKeyAction::Navigate(WpGridDir::Down)),
            v if v == VK_RETURN.0 => Some(WpKeyAction::ApplySelected),
            v if v == VK_BACK.0 => Some(WpKeyAction::Backspace),
            _ => None,
        };
    }
    if ctrl_down {
        return None;
    }
    match vk {
        v if v == VK_LEFT.0 => Some(WpKeyAction::Navigate(WpGridDir::Left)),
        v if v == VK_RIGHT.0 => Some(WpKeyAction::Navigate(WpGridDir::Right)),
        v if v == VK_UP.0 => Some(WpKeyAction::Navigate(WpGridDir::Up)),
        v if v == VK_DOWN.0 => Some(WpKeyAction::Navigate(WpGridDir::Down)),
        v if v == VK_HOME.0 => Some(WpKeyAction::Navigate(WpGridDir::Home)),
        v if v == VK_END.0 => Some(WpKeyAction::Navigate(WpGridDir::End)),
        v if v == VK_RETURN.0 => Some(WpKeyAction::ApplySelected),
        _ => None,
    }
}

/// Maps a hovered wallpaper card `HitAction` to its index in `filtered` so mouse hover and
/// keyboard selection share a single highlight.
pub fn wallpaper_selection_for_hit(
    filtered: &[&WallpaperItem],
    action: &HitAction,
) -> Option<usize> {
    match action {
        HitAction::WpApply(item) => filtered
            .iter()
            .position(|it| it.cache_key == item.cache_key),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_grid(
    ctx: &D2DContext,
    wp_mgr: &WallpaperManager,
    popup: &mut PopupState,
    lang: Lang,
    s: &Strings,
    filtered: &[&WallpaperItem],
    w: f32,
    h: f32,
    has_toast: bool,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) {
    let th = theme::active();
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };

    if filtered.is_empty() {
        popup.wp_selected_idx = None;
    } else if let Some(sel) = popup.wp_selected_idx {
        let clamped = sel.min(filtered.len() - 1);
        popup.wp_selected_idx = Some(clamped);
        if clamped >= popup.wp_limit {
            popup.wp_limit = ((clamped / WP_PAGE_SIZE) + 1) * WP_PAGE_SIZE;
        }
    }

    let shown_count = filtered.len().min(popup.wp_limit);
    let grid_bottom = if has_toast {
        h - 44.0
    } else {
        h - WP_FOOTER_H - 4.0
    };
    let grid_rect = D2D_RECT_F {
        left: 12.0,
        top: 86.0,
        right: w - 12.0,
        bottom: grid_bottom,
    };
    let grid_gap = 8.0;
    let grid_w = grid_rect.right - grid_rect.left - 8.0; // space for scrollbar
    let card_w = (grid_w - grid_gap * (WP_GRID_COLS - 1) as f32) / WP_GRID_COLS as f32;
    let card_h = (card_w * 9.0 / 16.0).round();
    let rows = shown_count.div_ceil(WP_GRID_COLS);
    let has_more = filtered.len() > shown_count;
    let content_h = (rows as f32) * (card_h + grid_gap) + if has_more { 38.0 } else { 0.0 };
    let view_h = grid_rect.bottom - grid_rect.top;
    popup.wp_max_scroll_y = (content_h - view_h).max(0.0);
    if popup.wp_follow_selected {
        if let Some(sel) = popup.wp_selected_idx {
            popup.wp_scroll_y = compute_wp_auto_scroll(
                sel,
                WP_GRID_COLS,
                card_h,
                grid_gap,
                view_h,
                popup.wp_scroll_y,
                popup.wp_max_scroll_y,
            );
        } else {
            popup.wp_scroll_y = popup.wp_scroll_y.clamp(0.0, popup.wp_max_scroll_y);
        }
        popup.wp_follow_selected = false;
    } else {
        popup.wp_scroll_y = popup.wp_scroll_y.clamp(0.0, popup.wp_max_scroll_y);
    }

    surf.push_clip(grid_rect);
    if filtered.is_empty() {
        let is_uploads_tab = popup.wp_folder == UPLOADS_FOLDER;
        let er = D2D_RECT_F {
            left: grid_rect.left + 20.0,
            top: grid_rect.top + 68.0,
            right: grid_rect.right - 20.0,
            bottom: grid_rect.top + 178.0,
        };
        if th.liquid_glass {
            surf.draw_glass_control(er, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(er, 9.0, th.card_bg);
            surf.stroke_rounded_rect(er, 9.0, th.border_subtle, 1.0, None);
        }
        surf.draw_text(
            ctx,
            if is_uploads_tab {
                s.wp_uploads_empty_hint
            } else {
                s.wp_empty_hint
            },
            D2D_RECT_F {
                left: er.left + 12.0,
                top: er.top + 12.0,
                right: er.right - 12.0,
                bottom: er.top + 34.0,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
        let dir_label = if is_uploads_tab {
            wp_mgr.uploads_dir().to_string_lossy().to_string()
        } else {
            wp_mgr.root_display()
        };
        surf.draw_text(
            ctx,
            &dir_label,
            D2D_RECT_F {
                left: er.left + 12.0,
                top: er.top + 34.0,
                right: er.right - 12.0,
                bottom: er.top + 56.0,
            },
            FontKind::Small11,
            th.accent_cyan,
            TextAlign::Center,
        );
        let btn_label = format!("{}  {}", icons::UPLOAD, s.wp_upload_btn);
        let btn_w = (ctx.measure_text(&btn_label, FontKind::Small11) + 28.0).clamp(132.0, 240.0);
        let cx = (er.left + er.right) * 0.5;
        let btn_r = D2D_RECT_F {
            left: cx - btn_w * 0.5,
            top: er.top + 66.0,
            right: cx + btn_w * 0.5,
            bottom: er.top + 96.0,
        };
        let btn_hov = is_hover(btn_r);
        if th.liquid_glass {
            surf.draw_glass_control(
                btn_r,
                14.0,
                if btn_hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Prominent
                },
            );
        } else {
            surf.fill_rounded_rect(
                btn_r,
                8.0,
                if btn_hov {
                    th.ws_focused_b
                } else {
                    th.ws_focused_a
                },
            );
            surf.stroke_rounded_rect(btn_r, 8.0, th.ws_focused_border, 1.0, None);
        }
        surf.draw_text(
            ctx,
            &btn_label,
            btn_r,
            FontKind::Small11,
            th.prominent_text,
            TextAlign::Center,
        );
        push_hit(&mut popup.hits, btn_r, HitAction::WpUpload);
    }
    for (idx, item) in filtered.iter().take(shown_count).enumerate() {
        let row = idx / WP_GRID_COLS;
        let col = idx % WP_GRID_COLS;
        let x = grid_rect.left + (col as f32) * (card_w + grid_gap);
        let y = grid_rect.top + (row as f32) * (card_h + grid_gap) - popup.wp_scroll_y;
        let cr = D2D_RECT_F {
            left: x,
            top: y,
            right: x + card_w,
            bottom: y + card_h,
        };
        if cr.bottom < grid_rect.top || cr.top > grid_rect.bottom {
            continue;
        }

        // Only request thumbnail decode for items actually in the visible viewport
        let bmp = if let Some(b) = popup.wp_bmps.get(&item.cache_key) {
            Some(b.clone())
        } else if let Some(td) = wp_mgr.get_or_request_thumb(item) {
            let created = surf.create_bitmap_bgra(td.width, td.height, &td.bgra);
            if let Some(b) = created.clone() {
                popup.wp_bmps.insert(item.cache_key, b);
            }
            created
        } else {
            None
        };

        surf.fill_rounded_rect(cr, 8.0, th.card_bg);
        if let Some(b) = bmp {
            surf.draw_bitmap_rounded(&b, cr, 8.0);
        } else {
            surf.draw_text(
                ctx,
                "...",
                cr,
                FontKind::Small11,
                th.text_muted,
                TextAlign::Center,
            );
        }

        // Bottom filename overlay (clipped to card's bottom rounded corners)
        let overlay_r = D2D_RECT_F {
            left: cr.left,
            top: cr.bottom - 20.0,
            right: cr.right,
            bottom: cr.bottom,
        };
        surf.push_clip(overlay_r);
        surf.fill_rounded_rect(cr, 8.0, th.wp_overlay_bg);
        surf.pop_clip();
        surf.draw_text(
            ctx,
            &item.name,
            D2D_RECT_F {
                left: cr.left + 6.0,
                top: cr.bottom - 20.0,
                right: cr.right - 6.0,
                bottom: cr.bottom,
            },
            FontKind::Small10,
            th.prominent_text,
            TextAlign::Left,
        );

        // Active wallpaper dot (top-left, clear of WEBP badge and filename strip)
        let is_active = popup
            .wp_active_path
            .as_deref()
            .is_some_and(|p| p == item.full_path.as_path());
        if is_active {
            let dot_bg = D2D_RECT_F {
                left: cr.left + 5.0,
                top: cr.top + 5.0,
                right: cr.left + 17.0,
                bottom: cr.top + 17.0,
            };
            surf.fill_rounded_rect(dot_bg, 6.0, th.wp_overlay_bg);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: cr.left + 7.5,
                    top: cr.top + 7.5,
                    right: cr.left + 14.5,
                    bottom: cr.top + 14.5,
                },
                3.5,
                th.accent_teal,
            );
        }

        // WEBP badge
        if item.ext == "webp" {
            let br = D2D_RECT_F {
                left: cr.right - 40.0,
                top: cr.top + 5.0,
                right: cr.right - 5.0,
                bottom: cr.top + 19.0,
            };
            surf.fill_rounded_rect(br, 4.0, th.wp_webp_bg);
            surf.draw_text(
                ctx,
                "WEBP",
                br,
                FontKind::Small10Semi,
                th.dark_text,
                TextAlign::Center,
            );
        }

        let clipped = D2D_RECT_F {
            left: cr.left,
            top: cr.top.max(grid_rect.top),
            right: cr.right,
            bottom: cr.bottom.min(grid_rect.bottom),
        };
        // Single shared highlight: keyboard selection takes priority so hover never doubles up.
        let is_selected = popup.wp_selected_idx == Some(idx);
        let highlighted = is_selected
            || (popup.wp_selected_idx.is_none()
                && clipped.bottom > clipped.top
                && is_hover(clipped));
        if highlighted {
            if th.liquid_glass {
                let inner = D2D_RECT_F {
                    left: cr.left + 1.5,
                    top: cr.top + 1.5,
                    right: cr.right - 1.5,
                    bottom: cr.bottom - 1.5,
                };
                surf.stroke_rounded_rect(
                    inner,
                    6.5,
                    if th.is_light {
                        theme::rgba(15, 20, 28, 0.24)
                    } else {
                        theme::rgba(255, 255, 255, 0.34)
                    },
                    1.0,
                    None,
                );
            }
            surf.stroke_rounded_rect(cr, 8.0, th.ws_focused_border, 2.0, None);
        } else {
            surf.stroke_rounded_rect(cr, 8.0, th.border_subtle, 1.0, None);
        }

        if clipped.bottom > clipped.top {
            push_hit(
                &mut popup.hits,
                clipped,
                HitAction::WpApply((*item).clone()),
            );
        }
    }

    if has_more {
        let more_y = grid_rect.top + (rows as f32) * (card_h + grid_gap) - popup.wp_scroll_y;
        let more_r = D2D_RECT_F {
            left: grid_rect.left + (grid_w - 220.0) * 0.5,
            top: more_y + 4.0,
            right: grid_rect.left + (grid_w + 220.0) * 0.5,
            bottom: more_y + 32.0,
        };
        let clipped_more = D2D_RECT_F {
            left: more_r.left,
            top: more_r.top.max(grid_rect.top),
            right: more_r.right,
            bottom: more_r.bottom.min(grid_rect.bottom),
        };
        if clipped_more.bottom > clipped_more.top {
            let more_hov = is_hover(clipped_more);
            if th.liquid_glass {
                surf.draw_glass_control(
                    more_r,
                    14.0,
                    if more_hov {
                        GlassControlStyle::Hover
                    } else {
                        GlassControlStyle::Regular
                    },
                );
            } else {
                surf.fill_rounded_rect(
                    more_r,
                    7.0,
                    if more_hov { th.card_hover } else { th.card_bg },
                );
                surf.stroke_rounded_rect(more_r, 7.0, th.border_subtle, 1.0, None);
            }
            surf.draw_text(
                ctx,
                &format_load_more(lang, filtered.len() - shown_count),
                more_r,
                FontKind::Small11,
                th.text_bright,
                TextAlign::Center,
            );
            push_hit(&mut popup.hits, clipped_more, HitAction::WpLoadMore);
        }
    }
    surf.pop_clip();

    // Scrollbar
    if popup.wp_max_scroll_y > 0.0 {
        let thumb_h = (view_h * (view_h / content_h)).max(26.0);
        let frac = popup.wp_scroll_y / popup.wp_max_scroll_y;
        let ty = grid_rect.top + frac * (view_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: w - 9.0,
                top: ty,
                right: w - 4.0,
                bottom: ty + thumb_h,
            },
            2.5,
            th.pill_focused_border,
        );
    }

    // Keyboard hint footer (hidden while toast banner occupies the bottom strip)
    if !has_toast {
        surf.fill_rect(
            D2D_RECT_F {
                left: 12.0,
                top: h - WP_FOOTER_H,
                right: w - 12.0,
                bottom: h - WP_FOOTER_H + 1.0,
            },
            th.divider,
        );
        let hint = if popup.wp_search_focused {
            s.wp_search_hint
        } else {
            s.wp_nav_hint
        };
        surf.draw_text(
            ctx,
            hint,
            D2D_RECT_F {
                left: 14.0,
                top: h - WP_FOOTER_H + 1.0,
                right: w - 14.0,
                bottom: h,
            },
            FontKind::Small10,
            th.text_muted,
            TextAlign::Center,
        );
    }
}
