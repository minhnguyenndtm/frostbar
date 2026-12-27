use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{format_load_more, Lang, Strings};
use crate::core::theme;
use crate::services::wallpapers::{WallpaperItem, WallpaperManager};
use crate::surface::{D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, PopupState};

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
    let shown_count = filtered.len().min(popup.wp_limit);
    let grid_bottom = if has_toast { h - 44.0 } else { h - 12.0 };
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
        if th.liquid_glass {
            surf.draw_glass_control(er, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_rounded_rect(er, 9.0, th.card_bg);
            surf.stroke_rounded_rect(er, 9.0, th.border_subtle, 1.0, None);
        }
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
            th.text_muted,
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
            th.accent_cyan,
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

        surf.fill_rounded_rect(cr, 8.0, th.card_bg);
        if let Some(b) = bmp {
            surf.draw_bitmap(&b, cr);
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

        // Bottom filename overlay
        surf.fill_rect(
            D2D_RECT_F {
                left: cr.left,
                top: cr.bottom - 20.0,
                right: cr.right,
                bottom: cr.bottom,
            },
            th.wp_overlay_bg,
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
            th.text_bright,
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

        let bdr = if is_hover(cr) {
            th.ws_focused_border
        } else {
            th.border_subtle
        };
        surf.stroke_rounded_rect(cr, 8.0, bdr, if is_hover(cr) { 1.5 } else { 1.0 }, None);

        let clipped = D2D_RECT_F {
            left: cr.left,
            top: cr.top.max(grid_rect.top),
            right: cr.right,
            bottom: cr.bottom.min(grid_rect.bottom),
        };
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
        if more_r.bottom >= grid_rect.top && more_r.top <= grid_rect.bottom {
            if th.liquid_glass {
                surf.draw_glass_control(
                    more_r,
                    14.0,
                    if is_hover(more_r) {
                        GlassControlStyle::Hover
                    } else {
                        GlassControlStyle::Regular
                    },
                );
            } else {
                surf.fill_rounded_rect(
                    more_r,
                    7.0,
                    if is_hover(more_r) {
                        th.card_hover
                    } else {
                        th.card_bg
                    },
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
            push_hit(&mut popup.hits, more_r, HitAction::WpLoadMore);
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
}
