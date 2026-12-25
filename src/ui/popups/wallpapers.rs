use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{format_load_more, format_wp_title, strings};
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::services::wallpapers::WallpaperManager;
use crate::surface::{rect_contains, D2DContext, FontKind, TextAlign};
use crate::ui::{HitAction, HitRect, PopupState};

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    wp_mgr: &WallpaperManager,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let lang = state.lang();
    let s = strings(lang);
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let catalog = wp_mgr.scan(false);
    let q = popup.wp_query.trim().to_lowercase();
    let filtered: Vec<_> = catalog
        .items
        .iter()
        .filter(|it| {
            if popup.wp_folder != "__ALL__" && it.folder != popup.wp_folder {
                return false;
            }
            if !q.is_empty() && !it.rel.to_lowercase().contains(&q) {
                return false;
            }
            true
        })
        .collect();
    let shown_count = filtered.len().min(popup.wp_limit);
    let toast = state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| Instant::now() < m.expires_at)
            .cloned()
    });

    // Keep bitmap cache bounded to match WallpaperManager LRU
    if popup.wp_bmps.len() > 48 {
        popup.wp_bmps.clear();
    }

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
        icons::IMG,
        D2D_RECT_F {
            left: 12.0,
            top: 12.0,
            right: 28.0,
            bottom: 38.0,
        },
        FontKind::Icon15,
        theme::ACCENT_CYAN,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &format_wp_title(lang, filtered.len()),
        D2D_RECT_F {
            left: 32.0,
            top: 12.0,
            right: w - 350.0,
            bottom: 38.0,
        },
        FontKind::Title13,
        theme::TEXT_BRIGHT,
        TextAlign::Left,
    );

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    let refresh_r = D2D_RECT_F {
        left: close_r.left - 32.0,
        top: 11.0,
        right: close_r.left - 6.0,
        bottom: 37.0,
    };
    let search_r = D2D_RECT_F {
        left: refresh_r.left - 246.0,
        top: 11.0,
        right: refresh_r.left - 6.0,
        bottom: 37.0,
    };

    // Search box (pure D2D, no child HWND)
    surf.fill_rounded_rect(search_r, 7.0, theme::INPUT_BG);
    surf.stroke_rounded_rect(
        search_r,
        7.0,
        if popup.wp_search_focused {
            theme::rgba(125, 207, 255, 0.65)
        } else {
            theme::BORDER_SUBTLE
        },
        1.0,
        None,
    );
    let search_text = if popup.wp_query.is_empty() && !popup.wp_search_focused {
        s.wp_search_placeholder
    } else {
        &popup.wp_query
    };
    let search_col = if popup.wp_query.is_empty() && !popup.wp_search_focused {
        theme::TEXT_MUTED
    } else {
        theme::TEXT_BRIGHT
    };
    surf.draw_text(
        ctx,
        search_text,
        D2D_RECT_F {
            left: search_r.left + 9.0,
            top: search_r.top,
            right: search_r.right - 9.0,
            bottom: search_r.bottom,
        },
        FontKind::Small11,
        search_col,
        TextAlign::Left,
    );
    if popup.wp_search_focused {
        let tw = ctx.measure_text(&popup.wp_query, FontKind::Small11);
        let cx = (search_r.left + 10.0 + tw).min(search_r.right - 8.0);
        surf.draw_line(
            (cx, search_r.top + 6.0),
            (cx, search_r.bottom - 6.0),
            theme::ACCENT_CYAN,
            1.4,
            None,
        );
    }
    popup.hits.push(HitRect {
        rect: search_r,
        action: HitAction::WpFocusSearch,
        tooltip: None,
    });

    for (r, icon, act) in [
        (refresh_r, icons::REFRESH, HitAction::WpRefresh),
        (close_r, icons::CLOSE, HitAction::ClosePopup),
    ] {
        surf.fill_rounded_rect(
            r,
            7.0,
            if is_hover(r) {
                theme::CARD_HOVER
            } else {
                theme::CARD_BG
            },
        );
        surf.stroke_rounded_rect(r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
        surf.draw_text(
            ctx,
            icon,
            r,
            FontKind::Icon13,
            theme::TEXT,
            TextAlign::Center,
        );
        popup.hits.push(HitRect {
            rect: r,
            action: act,
            tooltip: None,
        });
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 44.0,
            right: w - 12.0,
            bottom: 45.0,
        },
        theme::BORDER_SUBTLE,
    );

    // Folder pills strip (horizontal scroll)
    let strip_r = D2D_RECT_F {
        left: 12.0,
        top: 52.0,
        right: w - 12.0,
        bottom: 78.0,
    };
    popup.wp_folder_strip_rect = Some(strip_r);
    let mut all_folders: Vec<(String, String)> = Vec::with_capacity(catalog.folders.len() + 1);
    all_folders.push(("__ALL__".to_string(), s.wp_all.to_string()));
    all_folders.extend(catalog.folders.iter().cloned().map(|f| (f.clone(), f)));

    let widths: Vec<f32> = all_folders
        .iter()
        .map(|(_, label)| ctx.measure_text(label, FontKind::Small11) + 18.0)
        .collect();
    let total_fw: f32 = widths.iter().sum::<f32>() + (widths.len().saturating_sub(1)) as f32 * 5.0;
    popup.wp_folder_max_scroll_x = (total_fw - (strip_r.right - strip_r.left)).max(0.0);
    popup.wp_folder_scroll_x = popup
        .wp_folder_scroll_x
        .clamp(0.0, popup.wp_folder_max_scroll_x);

    surf.push_clip(strip_r);
    let mut fx = strip_r.left - popup.wp_folder_scroll_x;
    for (i, (key, label)) in all_folders.iter().enumerate() {
        let fw = widths[i];
        let fr = D2D_RECT_F {
            left: fx,
            top: strip_r.top + 1.0,
            right: fx + fw,
            bottom: strip_r.bottom - 1.0,
        };
        if fr.right >= strip_r.left && fr.left <= strip_r.right {
            let active = &popup.wp_folder == key;
            if active {
                surf.fill_gradient_rounded_rect(
                    fr,
                    7.0,
                    theme::rgba(56, 189, 248, 0.28),
                    theme::rgba(129, 140, 248, 0.28),
                    false,
                );
                surf.stroke_rounded_rect(fr, 7.0, theme::rgba(125, 207, 255, 0.55), 1.0, None);
            } else {
                surf.fill_rounded_rect(
                    fr,
                    7.0,
                    if is_hover(fr) {
                        theme::CARD_HOVER
                    } else {
                        theme::CARD_BG
                    },
                );
                surf.stroke_rounded_rect(fr, 7.0, theme::BORDER_SUBTLE, 1.0, None);
            }
            surf.draw_text(
                ctx,
                label,
                fr,
                FontKind::Small11,
                if active {
                    theme::TEXT_BRIGHT
                } else {
                    theme::TEXT
                },
                TextAlign::Center,
            );
            let clipped = D2D_RECT_F {
                left: fr.left.max(strip_r.left),
                top: fr.top,
                right: fr.right.min(strip_r.right),
                bottom: fr.bottom,
            };
            if clipped.right > clipped.left {
                popup.hits.push(HitRect {
                    rect: clipped,
                    action: HitAction::WpSelectFolder(key.clone()),
                    tooltip: None,
                });
            }
        }
        fx += fw + 5.0;
    }
    surf.pop_clip();

    // Grid area (3 cols, 16:9)
    let grid_bottom = if toast.is_some() { h - 44.0 } else { h - 12.0 };
    let grid_rect = D2D_RECT_F {
        left: 12.0,
        top: 86.0,
        right: w - 12.0,
        bottom: grid_bottom,
    };
    let grid_gap = 8.0;
    let grid_w = grid_rect.right - grid_rect.left - 8.0; // space for scrollbar
    let card_w = (grid_w - grid_gap * 2.0) / 3.0;
    let card_h = (card_w * 9.0 / 16.0).round();
    let rows = shown_count.div_ceil(3);
    let has_more = filtered.len() > shown_count;
    let content_h = (rows as f32) * (card_h + grid_gap) + if has_more { 38.0 } else { 0.0 };
    let view_h = grid_rect.bottom - grid_rect.top;
    popup.wp_max_scroll_y = (content_h - view_h).max(0.0);
    popup.wp_scroll_y = popup.wp_scroll_y.clamp(0.0, popup.wp_max_scroll_y);

    surf.push_clip(grid_rect);
    if filtered.is_empty() {
        let er = D2D_RECT_F {
            left: grid_rect.left + 20.0,
            top: grid_rect.top + 80.0,
            right: grid_rect.right - 20.0,
            bottom: grid_rect.top + 148.0,
        };
        surf.fill_rounded_rect(er, 9.0, theme::CARD_BG);
        surf.stroke_rounded_rect(er, 9.0, theme::BORDER_SUBTLE, 1.0, None);
        surf.draw_text(
            ctx,
            s.wp_empty_hint,
            D2D_RECT_F {
                left: er.left + 12.0,
                top: er.top + 12.0,
                right: er.right - 12.0,
                bottom: er.top + 34.0,
            },
            FontKind::Small11,
            theme::TEXT_MUTED,
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            &wp_mgr.root_display(),
            D2D_RECT_F {
                left: er.left + 12.0,
                top: er.top + 34.0,
                right: er.right - 12.0,
                bottom: er.bottom - 12.0,
            },
            FontKind::Small11,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
    }
    for (idx, item) in filtered.iter().take(shown_count).enumerate() {
        let row = idx / 3;
        let col = idx % 3;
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

        surf.fill_rounded_rect(cr, 8.0, theme::rgba(15, 23, 42, 0.85));
        if let Some(b) = bmp {
            surf.draw_bitmap(&b, cr);
        } else {
            surf.draw_text(
                ctx,
                "...",
                cr,
                FontKind::Small11,
                theme::TEXT_MUTED,
                TextAlign::Center,
            );
        }

        // Bottom filename overlay
        surf.fill_rect(
            D2D_RECT_F {
                left: cr.left,
                top: cr.bottom - 20.0,
                right: cr.right,
                bottom: cr.bottom,
            },
            theme::WP_OVERLAY_BG,
        );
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
            theme::TEXT_BRIGHT,
            TextAlign::Left,
        );

        // WEBP badge
        if item.ext == "webp" {
            let br = D2D_RECT_F {
                left: cr.right - 40.0,
                top: cr.top + 5.0,
                right: cr.right - 5.0,
                bottom: cr.top + 19.0,
            };
            surf.fill_rounded_rect(br, 4.0, theme::WP_WEBP_BG);
            surf.draw_text(
                ctx,
                "WEBP",
                br,
                FontKind::Small10Semi,
                theme::DARK_TEXT,
                TextAlign::Center,
            );
        }

        let bdr = if is_hover(cr) {
            theme::rgba(125, 207, 255, 0.75)
        } else {
            theme::BORDER_SUBTLE
        };
        surf.stroke_rounded_rect(cr, 8.0, bdr, if is_hover(cr) { 1.5 } else { 1.0 }, None);

        let clipped = D2D_RECT_F {
            left: cr.left,
            top: cr.top.max(grid_rect.top),
            right: cr.right,
            bottom: cr.bottom.min(grid_rect.bottom),
        };
        if clipped.bottom > clipped.top {
            popup.hits.push(HitRect {
                rect: clipped,
                action: HitAction::WpApply((*item).clone()),
                tooltip: None,
            });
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
        if more_r.bottom >= grid_rect.top && more_r.top <= grid_rect.bottom {
            surf.fill_rounded_rect(
                more_r,
                7.0,
                if is_hover(more_r) {
                    theme::CARD_HOVER
                } else {
                    theme::CARD_BG
                },
            );
            surf.stroke_rounded_rect(more_r, 7.0, theme::BORDER_SUBTLE, 1.0, None);
            surf.draw_text(
                ctx,
                &format_load_more(lang, filtered.len() - shown_count),
                more_r,
                FontKind::Small11,
                theme::TEXT_BRIGHT,
                TextAlign::Center,
            );
            popup.hits.push(HitRect {
                rect: more_r,
                action: HitAction::WpLoadMore,
                tooltip: None,
            });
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
            theme::rgba(125, 207, 255, 0.35),
        );
    }

    // Toast
    if let Some(t) = toast {
        let tr = D2D_RECT_F {
            left: 12.0,
            top: h - 38.0,
            right: w - 12.0,
            bottom: h - 12.0,
        };
        surf.fill_rounded_rect(tr, 7.0, theme::rgba(9, 14, 26, 0.96));
        surf.fill_rounded_rect(
            tr,
            7.0,
            if t.is_error {
                theme::TOAST_ERR_BG
            } else {
                theme::TOAST_OK_BG
            },
        );
        surf.stroke_rounded_rect(
            tr,
            7.0,
            if t.is_error {
                theme::DANGER_BORDER
            } else {
                theme::TOAST_OK_BORDER
            },
            1.0,
            None,
        );
        surf.draw_text(
            ctx,
            &t.text,
            D2D_RECT_F {
                left: tr.left + 10.0,
                top: tr.top,
                right: tr.right - 10.0,
                bottom: tr.bottom,
            },
            FontKind::Small11,
            if t.is_error {
                theme::ACCENT_DANGER
            } else {
                theme::ACCENT_TEAL
            },
            TextAlign::Left,
        );
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
