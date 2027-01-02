mod grid;

pub use grid::{
    compute_wp_auto_scroll, filter_wallpapers, resolve_wallpaper_key,
    step_wallpaper_grid_selection, wallpaper_selection_for_hit, WpGridDir, WpKeyAction,
    WP_FOOTER_H, WP_GRID_COLS, WP_PAGE_SIZE,
};

use std::time::Instant;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::{format_wp_title, strings};
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::services::wallpapers::{WallpaperItem, WallpaperManager, UPLOADS_FOLDER};
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::common::{draw_close_btn, draw_icon_btn, draw_panel, draw_toast, push_hit};
use crate::ui::{HitAction, PopupState, UiShell};

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    wp_mgr: &WallpaperManager,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let th = theme::active();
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
    let full_wp_query = crate::ui::ime::effective_query(&popup.wp_query, &popup.wp_ime_comp);
    let filtered = filter_wallpapers(&catalog.items, &popup.wp_folder, &full_wp_query);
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
    draw_panel(surf, w, h);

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
        th.accent_cyan,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        &format_wp_title(lang, filtered.len()),
        D2D_RECT_F {
            left: 32.0,
            top: 12.0,
            right: w - 382.0,
            bottom: 38.0,
        },
        FontKind::Title13,
        th.text_bright,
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
    let upload_r = D2D_RECT_F {
        left: refresh_r.left - 32.0,
        top: 11.0,
        right: refresh_r.left - 6.0,
        bottom: 37.0,
    };
    let search_r = D2D_RECT_F {
        left: upload_r.left - 246.0,
        top: 11.0,
        right: upload_r.left - 6.0,
        bottom: 37.0,
    };

    // Search box (pure D2D, no child HWND)
    if th.liquid_glass {
        surf.draw_glass_control(
            search_r,
            13.0,
            if popup.wp_search_focused {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Container
            },
        );
    } else {
        surf.fill_rounded_rect(search_r, 7.0, th.input_bg);
        surf.stroke_rounded_rect(
            search_r,
            7.0,
            if popup.wp_search_focused {
                th.ws_focused_border
            } else {
                th.border_subtle
            },
            1.0,
            None,
        );
    }
    let search_text = if full_wp_query.is_empty() && !popup.wp_search_focused {
        s.wp_search_placeholder
    } else {
        full_wp_query.as_str()
    };
    let search_col = if full_wp_query.is_empty() && !popup.wp_search_focused {
        th.text_muted
    } else {
        th.text_bright
    };
    let wp_text_r = D2D_RECT_F {
        left: search_r.left + 9.0,
        top: search_r.top,
        right: search_r.right - 9.0,
        bottom: search_r.bottom,
    };
    let is_wp_empty = full_wp_query.is_empty() && !popup.wp_search_focused;
    let (wp_draw_r, wp_full_w) = if is_wp_empty {
        (wp_text_r, 0.0)
    } else {
        let fw = ctx.measure_text(&full_wp_query, FontKind::Small11);
        let (dr, _) = crate::ui::popups::common::single_line_input_layout(wp_text_r, fw);
        (dr, fw)
    };
    surf.push_clip(wp_text_r);
    surf.draw_text(
        ctx,
        search_text,
        wp_draw_r,
        FontKind::Small11,
        search_col,
        TextAlign::Left,
    );
    if popup.wp_search_focused && !popup.wp_ime_comp.is_empty() {
        let base_w = ctx.measure_text(&popup.wp_query, FontKind::Small11);
        let u0 = (wp_draw_r.left + base_w)
            .max(wp_text_r.left)
            .min(wp_text_r.right - 2.0);
        let u1 = (wp_draw_r.left + wp_full_w).min(wp_text_r.right - 2.0);
        if u1 > u0 {
            surf.draw_line(
                (u0, search_r.bottom - 5.0),
                (u1, search_r.bottom - 5.0),
                th.accent_cyan,
                1.2,
                None,
            );
        }
    }
    surf.pop_clip();
    if popup.wp_search_focused {
        let cx = (wp_draw_r.left + wp_full_w + 1.0).clamp(wp_text_r.left, wp_text_r.right - 2.0);
        surf.draw_line(
            (cx, search_r.top + 6.0),
            (cx, search_r.bottom - 6.0),
            th.accent_cyan,
            1.4,
            None,
        );
        popup.ime_caret_rect = Some(D2D_RECT_F {
            left: cx,
            top: search_r.top + 6.0,
            right: cx + 1.5,
            bottom: search_r.bottom - 6.0,
        });
    } else {
        popup.ime_caret_rect = None;
    }
    push_hit(&mut popup.hits, search_r, HitAction::WpFocusSearch);

    draw_icon_btn(
        ctx,
        surf,
        &mut popup.hits,
        upload_r,
        icons::UPLOAD,
        is_hover(upload_r),
        HitAction::WpUpload,
    );
    if let Some(last) = popup.hits.last_mut() {
        last.tooltip = Some(s.wp_upload_tip.into());
    }
    draw_icon_btn(
        ctx,
        surf,
        &mut popup.hits,
        refresh_r,
        icons::REFRESH,
        is_hover(refresh_r),
        HitAction::WpRefresh,
    );
    draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 44.0,
            right: w - 12.0,
            bottom: 45.0,
        },
        th.border_subtle,
    );

    // Folder pills strip (horizontal scroll)
    let strip_r = D2D_RECT_F {
        left: 12.0,
        top: 52.0,
        right: w - 12.0,
        bottom: 78.0,
    };
    popup.wp_folder_strip_rect = Some(strip_r);
    let mut all_folders: Vec<(String, String)> = Vec::with_capacity(catalog.folders.len() + 2);
    all_folders.push(("__ALL__".to_string(), s.wp_all.to_string()));
    all_folders.push((UPLOADS_FOLDER.to_string(), s.wp_uploads.to_string()));
    all_folders.extend(
        catalog
            .folders
            .iter()
            .filter(|f| f.as_str() != UPLOADS_FOLDER)
            .cloned()
            .map(|f| (f.clone(), f)),
    );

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
        let clipped = D2D_RECT_F {
            left: fr.left.max(strip_r.left),
            top: fr.top,
            right: fr.right.min(strip_r.right),
            bottom: fr.bottom,
        };
        if clipped.right > clipped.left {
            let active = &popup.wp_folder == key;
            let hov = is_hover(clipped);
            if th.liquid_glass {
                let st = if active {
                    GlassControlStyle::Prominent
                } else if hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                };
                surf.draw_glass_control(fr, 12.0, st);
            } else if active {
                surf.fill_gradient_rounded_rect(fr, 7.0, th.ws_focused_a, th.ws_focused_b, false);
                surf.stroke_rounded_rect(fr, 7.0, th.ws_focused_border, 1.0, None);
            } else {
                surf.fill_rounded_rect(fr, 7.0, if hov { th.card_hover } else { th.card_bg });
                surf.stroke_rounded_rect(fr, 7.0, th.border_subtle, 1.0, None);
            }
            surf.draw_text(
                ctx,
                label,
                fr,
                FontKind::Small11,
                if active { th.prominent_text } else { th.text },
                TextAlign::Center,
            );
            if clipped.right > clipped.left {
                push_hit(
                    &mut popup.hits,
                    clipped,
                    HitAction::WpSelectFolder(key.clone()),
                );
            }
        }
        fx += fw + 5.0;
    }
    surf.pop_clip();
    if popup.wp_folder_scroll_x > 1.0 {
        let left_hint = D2D_RECT_F {
            left: strip_r.left,
            top: strip_r.top + 1.0,
            right: strip_r.left + 14.0,
            bottom: strip_r.bottom - 1.0,
        };
        surf.fill_rounded_rect(left_hint, 5.0, th.popup_bg);
        surf.draw_text(
            ctx,
            "<",
            left_hint,
            FontKind::Small10Semi,
            th.text_muted,
            TextAlign::Center,
        );
    }
    if popup.wp_folder_scroll_x < popup.wp_folder_max_scroll_x - 1.0 {
        let right_hint = D2D_RECT_F {
            left: strip_r.right - 14.0,
            top: strip_r.top + 1.0,
            right: strip_r.right,
            bottom: strip_r.bottom - 1.0,
        };
        surf.fill_rounded_rect(right_hint, 5.0, th.popup_bg);
        surf.draw_text(
            ctx,
            ">",
            right_hint,
            FontKind::Small10Semi,
            th.text_muted,
            TextAlign::Center,
        );
    }

    grid::draw_grid(
        ctx,
        wp_mgr,
        popup,
        lang,
        s,
        &filtered,
        w,
        h,
        toast.is_some(),
        is_hover,
    );

    if let Some(t) = toast.as_ref() {
        if let Some(surf) = popup.surface.as_ref() {
            draw_toast(ctx, surf, w, h, t);
            push_hit(
                &mut popup.hits,
                crate::ui::popups::common::toast_rect(w, h),
                HitAction::ConsumeClick,
            );
        }
    }

    if let Some(surf) = popup.surface.as_ref() {
        let _ = surf.end_and_present(hwnd, win_x, win_y);
    }
}

impl UiShell {
    fn wp_filtered_items(&self) -> Vec<WallpaperItem> {
        let catalog = self.svc.wallpapers.scan(false);
        let full_query =
            crate::ui::ime::effective_query(&self.popup.wp_query, &self.popup.wp_ime_comp);
        filter_wallpapers(&catalog.items, &self.popup.wp_folder, &full_query)
            .into_iter()
            .cloned()
            .collect()
    }

    pub fn wp_focus_search(&mut self) {
        self.popup.wp_search_focused = true;
        self.render_popup();
    }

    pub fn wp_exit_and_clear_search(&mut self) {
        self.popup.wp_query.clear();
        self.popup.wp_ime_comp.clear();
        self.popup.wp_high_surrogate = None;
        self.popup.wp_search_focused = false;
        self.on_wp_filter_changed();
    }

    pub fn on_wp_filter_changed(&mut self) {
        let filtered = self.wp_filtered_items();
        self.popup.wp_limit = WP_PAGE_SIZE;
        self.popup.wp_scroll_y = 0.0;
        self.popup.wp_selected_idx = (!filtered.is_empty()).then_some(0);
        self.popup.wp_follow_selected = true;
        self.render_popup();
    }

    pub fn wp_navigate(&mut self, dir: WpGridDir) {
        let filtered = self.wp_filtered_items();
        let next = step_wallpaper_grid_selection(
            self.popup.wp_selected_idx,
            filtered.len(),
            WP_GRID_COLS,
            dir,
        );
        if let Some(idx) = next {
            if idx >= self.popup.wp_limit {
                self.popup.wp_limit = ((idx / WP_PAGE_SIZE) + 1) * WP_PAGE_SIZE;
            }
        }
        self.popup.hover_pt = None;
        self.popup.wp_selected_idx = next;
        self.popup.wp_follow_selected = true;
        self.render_popup();
    }

    pub fn wp_apply_selected(&mut self) {
        let filtered = self.wp_filtered_items();
        if let Some(item) = self
            .popup
            .wp_selected_idx
            .and_then(|idx| filtered.get(idx))
            .cloned()
        {
            self.handle_action(HitAction::WpApply(item), None, false, false);
        } else if self.popup.wp_search_focused {
            self.popup.wp_search_focused = false;
            self.popup.wp_ime_comp.clear();
            self.popup.wp_high_surrogate = None;
            crate::ui::ime::cancel_composition(self.popup_hwnd);
            self.render_popup();
        }
    }

    pub fn wp_sync_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(action) = UiShell::hit_test(&self.popup.hits, x, y).map(|h| h.action.clone())
        else {
            return false;
        };
        let catalog = self.svc.wallpapers.scan(false);
        let full_query =
            crate::ui::ime::effective_query(&self.popup.wp_query, &self.popup.wp_ime_comp);
        let filtered = filter_wallpapers(&catalog.items, &self.popup.wp_folder, &full_query);
        let Some(idx) = wallpaper_selection_for_hit(&filtered, &action) else {
            return false;
        };
        if self.popup.wp_selected_idx == Some(idx) {
            return false;
        }
        self.popup.wp_selected_idx = Some(idx);
        self.popup.wp_follow_selected = false;
        true
    }
}
