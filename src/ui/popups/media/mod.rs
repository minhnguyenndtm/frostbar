mod controls;

pub use controls::{
    hit_media_seek_slider, resolve_media_key, step_media_position_ms, MediaKeyAction,
    MEDIA_SEEK_STEP_MS,
};

#[cfg(test)]
mod tests;

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::strings;
use crate::core::state::{AppState, MediaState};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, GlassControlStyle, TextAlign};
use crate::ui::popups::common::{draw_close_btn, draw_panel};
use crate::ui::{PopupState, SliderKind};

fn source_badge(media: &MediaState) -> String {
    if let Some(sess) = media.sessions.iter().find(|sess| {
        (!media.active_session_id.is_empty() && sess.id == media.active_session_id)
            || (!media.source_app.is_empty() && sess.id == media.source_app)
    }) {
        if !sess.label.is_empty() {
            return sess.label.clone();
        }
    }
    let raw = media.source_app.trim();
    if raw.is_empty() {
        return String::new();
    }
    let base = raw.rsplit(['\\', '/']).next().unwrap_or(raw);
    let lower = base.to_ascii_lowercase();
    if lower.ends_with(".exe") {
        base[..base.len() - 4].to_string()
    } else {
        base.to_string()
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
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let media = state
        .media
        .read()
        .ok()
        .map(|m| m.clone())
        .unwrap_or_default();

    surf.begin();
    draw_panel(surf, w, h);

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    if media.title.is_empty() {
        surf.draw_text(
            ctx,
            icons::PLAY,
            D2D_RECT_F {
                left: 0.0,
                top: h * 0.5 - 40.0,
                right: w,
                bottom: h * 0.5 - 10.0,
            },
            FontKind::Icon15,
            th.text_dim,
            TextAlign::Center,
        );
        surf.draw_text(
            ctx,
            s.media_no_media,
            D2D_RECT_F {
                left: 14.0,
                top: h * 0.5 - 4.0,
                right: w - 14.0,
                bottom: h * 0.5 + 24.0,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Center,
        );
        crate::ui::popups::common::draw_active_toast(ctx, surf, state, &mut popup.hits);
        let _ = surf.end_and_present(hwnd, win_x, win_y);
        return;
    }

    // Keep the uploaded album art bitmap in sync with the current track hash.
    if media.art_hash == 0 || media.art_w == 0 || media.art_h == 0 || media.art_bgra.is_empty() {
        popup.media_art_bmp = None;
    } else {
        let needs_upload = popup
            .media_art_bmp
            .as_ref()
            .is_none_or(|(hash, _)| *hash != media.art_hash);
        if needs_upload {
            popup.media_art_bmp = surf
                .create_bitmap_bgra(media.art_w, media.art_h, &media.art_bgra)
                .map(|bmp| (media.art_hash, bmp));
        }
    }

    // ---- Top row: album art + track info + source badge ----
    let art_r = D2D_RECT_F {
        left: 14.0,
        top: 14.0,
        right: 98.0,
        bottom: 98.0,
    };
    if let Some((_, bmp)) = popup.media_art_bmp.as_ref() {
        surf.fill_rounded_rect(art_r, 10.0, th.card_bg);
        surf.draw_bitmap_rounded(bmp, art_r, 10.0);
        surf.stroke_rounded_rect(art_r, 10.0, th.pill_focused_border, 1.0, None);
    } else {
        if th.liquid_glass {
            surf.draw_glass_control(art_r, 12.0, GlassControlStyle::Container);
        } else {
            surf.fill_gradient_rounded_rect(art_r, 10.0, th.card_hover, th.card_bg, false);
            surf.stroke_rounded_rect(art_r, 10.0, th.border_subtle, 1.0, None);
        }
        surf.draw_text(
            ctx,
            icons::PLAY,
            art_r,
            FontKind::Icon15,
            th.accent_cyan,
            TextAlign::Center,
        );
    }

    let text_left = 110.0;
    let text_right = w - 46.0;
    let mut ty = 15.0;
    surf.draw_text(
        ctx,
        &media.title,
        D2D_RECT_F {
            left: text_left,
            top: ty,
            right: text_right,
            bottom: ty + 22.0,
        },
        FontKind::Semi12,
        th.text_bright,
        TextAlign::Left,
    );
    ty += 22.0;
    if !media.artist.is_empty() {
        surf.draw_text(
            ctx,
            &media.artist,
            D2D_RECT_F {
                left: text_left,
                top: ty,
                right: text_right,
                bottom: ty + 16.0,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Left,
        );
        ty += 16.0;
    }
    if !media.album.is_empty() {
        surf.draw_text(
            ctx,
            &media.album,
            D2D_RECT_F {
                left: text_left,
                top: ty,
                right: text_right,
                bottom: ty + 14.0,
            },
            FontKind::Small10,
            th.text_muted,
            TextAlign::Left,
        );
        ty += 15.0;
    }
    let badge = source_badge(&media);
    if !badge.is_empty() {
        let badge_top = ty.max(70.0);
        let badge_w = (ctx.measure_text(&badge, FontKind::Small10Semi) + 16.0)
            .clamp(36.0, (w - 14.0 - text_left).max(36.0));
        let badge_r = D2D_RECT_F {
            left: text_left,
            top: badge_top,
            right: text_left + badge_w,
            bottom: badge_top + 20.0,
        };
        if badge_r.bottom <= 98.0 {
            if th.liquid_glass {
                surf.draw_glass_control(badge_r, 10.0, GlassControlStyle::Regular);
            } else {
                surf.fill_rounded_rect(badge_r, 7.0, th.pill_focused_bg);
                surf.stroke_rounded_rect(badge_r, 7.0, th.pill_focused_border, 1.0, None);
            }
            surf.draw_text(
                ctx,
                &badge,
                D2D_RECT_F {
                    left: badge_r.left + 6.0,
                    top: badge_r.top,
                    right: badge_r.right - 6.0,
                    bottom: badge_r.bottom,
                },
                FontKind::Small10Semi,
                th.accent_cyan,
                TextAlign::Center,
            );
        }
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: 106.0,
            right: w - 12.0,
            bottom: 107.0,
        },
        th.border_subtle,
    );

    let dragging_seek = matches!(popup.dragging_slider, Some((SliderKind::MediaSeek, _)));
    controls::draw_seek_bar(
        ctx,
        surf,
        &mut popup.hits,
        s,
        &media,
        w,
        dragging_seek,
        is_hover,
    );
    controls::draw_transport(ctx, surf, &mut popup.hits, s, &media, w, is_hover);
    let preferred_app = state.config_snapshot().media_preferred_app;
    let is_vi = state.lang() == crate::core::i18n::Lang::Vi;
    let show_sessions = media.sessions.len() > 1
        || (!preferred_app.trim().is_empty() && !media.sessions.is_empty());
    let auto_tip = if is_vi {
        "Tự động theo Windows"
    } else {
        "Follow Windows automatically"
    };
    controls::draw_sessions(
        ctx,
        surf,
        &mut popup.hits,
        &media,
        &preferred_app,
        auto_tip,
        is_hover,
    );
    let content_bottom = if show_sessions { 244.0 } else { 198.0 };
    if h >= content_bottom + 16.0 {
        surf.draw_text(
            ctx,
            s.media_hint,
            D2D_RECT_F {
                left: 12.0,
                top: h - 20.0,
                right: w - 12.0,
                bottom: h - 6.0,
            },
            FontKind::Small10,
            th.text_muted,
            TextAlign::Center,
        );
    }

    crate::ui::popups::common::draw_active_toast(ctx, surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
}
