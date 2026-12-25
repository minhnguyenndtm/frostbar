use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::{AudioDevice, AudioState, ControlState};
use crate::core::theme::{self, icons};
use crate::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::popups::common::push_hit;
use crate::ui::{HitAction, HitRect, SliderKind};

fn draw_device_selector(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    dev: &AudioDevice,
    sy: f32,
    cw: f32,
    action: HitAction,
) -> D2D_RECT_F {
    let sr = D2D_RECT_F {
        left: 22.0,
        top: sy,
        right: 22.0 + cw - 20.0,
        bottom: sy + 22.0,
    };
    surf.fill_rounded_rect(sr, 6.0, theme::INPUT_BG);
    surf.stroke_rounded_rect(sr, 6.0, theme::BORDER_SUBTLE, 1.0, None);
    let label = format!("{}{}", if dev.is_default { "★ " } else { "" }, dev.name);
    surf.draw_text(
        ctx,
        &label,
        D2D_RECT_F {
            left: sr.left + 7.0,
            top: sr.top,
            right: sr.right - 22.0,
            bottom: sr.bottom,
        },
        FontKind::Small10,
        theme::TEXT,
        TextAlign::Left,
    );
    surf.draw_text(
        ctx,
        icons::CHEV_DOWN,
        D2D_RECT_F {
            left: sr.right - 20.0,
            top: sr.top,
            right: sr.right - 4.0,
            bottom: sr.bottom,
        },
        FontKind::Icon13,
        theme::TEXT_MUTED,
        TextAlign::Center,
    );
    push_hit(hits, sr, action);
    sr
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_sliders(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    hits: &mut Vec<HitRect>,
    selected_out_id: &str,
    selected_in_id: &str,
    show_out_menu: bool,
    show_in_menu: bool,
    s: &Strings,
    ctrl: &ControlState,
    audio: &AudioState,
    w: f32,
    y: f32,
    cw: f32,
    is_hover: impl Fn(D2D_RECT_F) -> bool,
) -> (f32, Option<D2D_RECT_F>, Option<D2D_RECT_F>) {
    let out_dev = audio
        .playback
        .iter()
        .find(|d| d.id == selected_out_id)
        .or_else(|| audio.default_playback());
    let in_dev = audio
        .recording
        .iter()
        .find(|d| d.id == selected_in_id)
        .or_else(|| audio.default_recording());

    let mut card2_h = 16.0;
    if ctrl.brightness.is_some() {
        card2_h += 44.0;
    }
    if out_dev.is_some() {
        card2_h += 44.0 + if audio.playback.len() > 1 { 26.0 } else { 0.0 };
    }
    if in_dev.is_some() {
        card2_h += 44.0 + if audio.recording.len() > 1 { 26.0 } else { 0.0 };
    }
    let card2 = D2D_RECT_F {
        left: 12.0,
        top: y,
        right: 12.0 + cw,
        bottom: y + card2_h,
    };
    surf.fill_rounded_rect(card2, 9.0, theme::CARD_BG);
    surf.stroke_rounded_rect(card2, 9.0, theme::BORDER_SUBTLE, 1.0, None);

    let mut sy = y + 8.0;
    let draw_slider = |hits: &mut Vec<HitRect>,
                       y_top: f32,
                       label: &str,
                       icon: &str,
                       val: u8,
                       val_text: &str,
                       mute_action: Option<HitAction>,
                       kind: SliderKind| {
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: 22.0,
                top: y_top,
                right: 22.0 + cw - 20.0,
                bottom: y_top + 14.0,
            },
            FontKind::Small10Semi,
            theme::TEXT_MUTED,
            TextAlign::Left,
        );
        let row_y = y_top + 16.0;
        let icon_r = D2D_RECT_F {
            left: 22.0,
            top: row_y,
            right: 46.0,
            bottom: row_y + 24.0,
        };
        if let Some(mact) = mute_action {
            surf.fill_rounded_rect(
                icon_r,
                6.0,
                if is_hover(icon_r) {
                    theme::CARD_HOVER
                } else {
                    theme::rgba(15, 23, 42, 0.7)
                },
            );
            surf.stroke_rounded_rect(icon_r, 6.0, theme::BORDER_SUBTLE, 1.0, None);
            push_hit(hits, icon_r, mact);
        }
        surf.draw_text(
            ctx,
            icon,
            icon_r,
            FontKind::Icon13,
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );

        let track_r = D2D_RECT_F {
            left: 54.0,
            top: row_y + 9.5,
            right: w - 62.0,
            bottom: row_y + 14.5,
        };
        let hit_track = D2D_RECT_F {
            left: track_r.left - 4.0,
            top: row_y,
            right: track_r.right + 4.0,
            bottom: row_y + 24.0,
        };
        surf.fill_rounded_rect(track_r, 2.5, theme::SLIDER_TRACK);
        let frac = (val as f32 / 100.0).clamp(0.0, 1.0);
        let thumb_x = track_r.left + frac * (track_r.right - track_r.left);
        if thumb_x > track_r.left {
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: track_r.left,
                    top: track_r.top,
                    right: thumb_x,
                    bottom: track_r.bottom,
                },
                2.5,
                theme::ACCENT_SKY,
            );
        }
        let cy = (track_r.top + track_r.bottom) * 0.5;
        surf.fill_circle(thumb_x, cy, 8.5, theme::rgba(125, 207, 255, 0.25));
        surf.fill_circle(thumb_x, cy, 6.0, theme::ACCENT_CYAN);
        surf.stroke_circle(thumb_x, cy, 6.0, theme::SLIDER_THUMB_BORDER, 1.8);

        surf.draw_text(
            ctx,
            val_text,
            D2D_RECT_F {
                left: w - 58.0,
                top: row_y,
                right: w - 20.0,
                bottom: row_y + 24.0,
            },
            FontKind::Small11,
            theme::TEXT_BRIGHT,
            TextAlign::Right,
        );
        push_hit(hits, hit_track, HitAction::Slider(kind, track_r));
    };

    if let Some(b) = ctrl.brightness {
        draw_slider(
            hits,
            sy,
            s.brightness_label,
            icons::BRIGHT,
            b,
            &format!("{b}%"),
            None,
            SliderKind::Brightness,
        );
        sy += 44.0;
    }

    let mut out_menu_rect = None;
    if let Some(d) = out_dev {
        let icon = if d.is_muted {
            icons::VOL_OFF
        } else {
            icons::VOL_HIGH
        };
        let vt = if d.is_muted {
            "Mute".to_string()
        } else {
            format!("{}%", d.volume)
        };
        draw_slider(
            hits,
            sy,
            s.playback_label,
            icon,
            d.volume,
            &vt,
            Some(HitAction::TogglePlaybackMute),
            SliderKind::PlaybackVol,
        );
        sy += 44.0;
        if audio.playback.len() > 1 {
            let sr =
                draw_device_selector(ctx, surf, hits, d, sy, cw, HitAction::ToggleOutDeviceMenu);
            if show_out_menu {
                out_menu_rect = Some(sr);
            }
            sy += 26.0;
        }
    }

    let mut in_menu_rect = None;
    if let Some(d) = in_dev {
        let icon = if d.is_muted {
            icons::MIC_OFF
        } else {
            icons::MIC
        };
        let vt = if d.is_muted {
            "Mute".to_string()
        } else {
            format!("{}%", d.volume)
        };
        draw_slider(
            hits,
            sy,
            s.mic_label,
            icon,
            d.volume,
            &vt,
            Some(HitAction::ToggleRecordingMute),
            SliderKind::RecordingVol,
        );
        sy += 44.0;
        if audio.recording.len() > 1 {
            let sr =
                draw_device_selector(ctx, surf, hits, d, sy, cw, HitAction::ToggleInDeviceMenu);
            if show_in_menu {
                in_menu_rect = Some(sr);
            }
        }
    }

    (card2_h, out_menu_rect, in_menu_rect)
}
