mod mixer;
mod power;
mod sliders;
mod tiles;

pub use mixer::{
    apply_session_wheel, hit_app_session_for_middle_click, hit_app_session_slider,
    step_session_volume, SESSION_VOL_WHEEL_STEP,
};

use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_ESCAPE, VK_LEFT, VK_NUMPAD1, VK_NUMPAD2, VK_RIGHT, VK_TAB,
};

use crate::core::i18n::strings;
use crate::core::state::AppState;
use crate::core::theme::{self, icons};
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, GlassKind, TextAlign,
};
use crate::ui::popups::common::{draw_close_btn, draw_icon_btn, draw_panel, draw_toast};
use crate::ui::{ControlTab, HitAction, HitRect, PopupState};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKeyAction {
    ClosePopup,
    DismissOverlay,
    SetTab(ControlTab),
}

pub fn resolve_control_key(
    vk: u16,
    ctrl: bool,
    alt: bool,
    current: ControlTab,
    menu_open: bool,
    has_confirm: bool,
) -> Option<ControlKeyAction> {
    if alt {
        return None;
    }
    if vk == VK_ESCAPE.0 {
        return Some(if menu_open || has_confirm {
            ControlKeyAction::DismissOverlay
        } else {
            ControlKeyAction::ClosePopup
        });
    }
    let other = match current {
        ControlTab::Controls => ControlTab::Mixer,
        ControlTab::Mixer => ControlTab::Controls,
    };
    if vk == VK_TAB.0 {
        return Some(ControlKeyAction::SetTab(other));
    }
    if !ctrl && (vk == VK_LEFT.0 || vk == VK_RIGHT.0) {
        return Some(ControlKeyAction::SetTab(other));
    }
    if !ctrl && (vk == b'1' as u16 || vk == VK_NUMPAD1.0) {
        return Some(ControlKeyAction::SetTab(ControlTab::Controls));
    }
    if !ctrl && (vk == b'2' as u16 || vk == VK_NUMPAD2.0) {
        return Some(ControlKeyAction::SetTab(ControlTab::Mixer));
    }
    None
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let s = strings(state.lang());
    let th = theme::active();
    let is_apple = th.liquid_glass;
    let Some(surf) = popup.surface.as_ref() else {
        return;
    };
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let ctrl = state
        .control
        .read()
        .ok()
        .map(|c| c.clone())
        .unwrap_or_default();
    let audio = state
        .audio
        .read()
        .ok()
        .map(|a| a.clone())
        .unwrap_or_default();
    let toast = state.toast.read().ok().and_then(|t| {
        t.as_ref()
            .filter(|m| Instant::now() < m.expires_at)
            .cloned()
    });

    if let Some((_, at)) = popup.confirm_power {
        if at.elapsed() >= Duration::from_secs(4) {
            popup.confirm_power = None;
        }
    }
    let confirm_op = popup.confirm_power.map(|(op, _)| op);

    let mod_x = if is_apple { 6.0 } else { 12.0 };
    let mod_w = w - mod_x * 2.0;

    surf.begin();
    if is_apple {
        // Method A: nearly invisible hit-catcher inside the Bento frame (not spilling into outer
        // shadow bleed) prevents accidental click-through closes in the 8px inter-module gaps.
        let bento_bounds = D2D_RECT_F {
            left: mod_x,
            top: 6.0,
            right: w - mod_x,
            bottom: h - 6.0,
        };
        surf.fill_rounded_rect(bento_bounds, 22.0, theme::rgba(0, 0, 0, 1.0 / 255.0));

        // Module 1: floating Header Capsule
        let hdr_rect = D2D_RECT_F {
            left: mod_x,
            top: 6.0,
            right: w - mod_x,
            bottom: 50.0,
        };
        surf.draw_apple_glass_panel(hdr_rect, 22.0, GlassKind::Popup, None, true);
    } else {
        draw_panel(surf, w, h);
    }

    // Header
    let hdr_top = if is_apple { 16.0 } else { 12.0 };
    let hdr_bot = hdr_top + 24.0;
    let icon_left = if is_apple { 20.0 } else { 12.0 };
    surf.draw_text(
        ctx,
        icons::TUNE,
        D2D_RECT_F {
            left: icon_left,
            top: hdr_top,
            right: icon_left + 16.0,
            bottom: hdr_bot,
        },
        FontKind::Icon15,
        th.accent_cyan,
        TextAlign::Left,
    );
    let tab_w = (ctx
        .measure_text(s.tab_controls, FontKind::Small10Semi)
        .max(ctx.measure_text(s.tab_mixer, FontKind::Small10Semi))
        + 10.0)
        .clamp(66.0, 74.0);
    let tab_gap = 2.0;
    let tab_pad = 2.0;
    let close_r = if is_apple {
        D2D_RECT_F {
            left: w - 42.0,
            top: 15.0,
            right: w - 16.0,
            bottom: 41.0,
        }
    } else {
        D2D_RECT_F {
            left: w - 38.0,
            top: 11.0,
            right: w - 12.0,
            bottom: 37.0,
        }
    };
    let tabs_right = close_r.left - 6.0;
    let tabs_left = tabs_right - (tab_w * 2.0 + tab_gap + tab_pad * 2.0);
    let tabs_rect = D2D_RECT_F {
        left: tabs_left,
        top: if is_apple { 15.0 } else { 10.0 },
        right: tabs_right,
        bottom: if is_apple { 41.0 } else { 36.0 },
    };

    surf.draw_text(
        ctx,
        s.control_title,
        D2D_RECT_F {
            left: icon_left + 20.0,
            top: hdr_top,
            right: (tabs_left - 6.0).max(icon_left + 90.0),
            bottom: hdr_bot,
        },
        FontKind::Title13,
        th.text_bright,
        TextAlign::Left,
    );
    if is_apple {
        draw_icon_btn(
            ctx,
            surf,
            &mut popup.hits,
            close_r,
            icons::CLOSE,
            is_hover(close_r),
            HitAction::ClosePopup,
        );
    } else {
        draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));
    }
    if th.liquid_glass {
        surf.draw_glass_control(tabs_rect, 13.0, GlassControlStyle::Container);
        let active_idx = if popup.control_tab == ControlTab::Controls {
            0
        } else {
            1
        };
        let target_left = tabs_left + tab_pad + active_idx as f32 * (tab_w + tab_gap);
        if crate::surface::system_reduce_motion() {
            popup.tab_droplet.snap_to(target_left, tab_w);
        } else {
            popup.tab_droplet.set_target(target_left, tab_w);
        }
        if let Some(dr) = popup
            .tab_droplet
            .render_rect(tabs_rect.top + tab_pad, tabs_rect.bottom - tab_pad)
        {
            surf.draw_liquid_droplet(dr);
        }
    } else {
        popup.tab_droplet.clear();
        surf.fill_rounded_rect(tabs_rect, 8.0, th.input_bg);
        surf.stroke_rounded_rect(tabs_rect, 8.0, th.border_subtle, 1.0, None);
    }
    for (i, (tab, label)) in [
        (ControlTab::Controls, s.tab_controls),
        (ControlTab::Mixer, s.tab_mixer),
    ]
    .into_iter()
    .enumerate()
    {
        let left = tabs_left + tab_pad + i as f32 * (tab_w + tab_gap);
        let r = D2D_RECT_F {
            left,
            top: tabs_rect.top + tab_pad,
            right: left + tab_w,
            bottom: tabs_rect.bottom - tab_pad,
        };
        let active = popup.control_tab == tab;
        if th.liquid_glass {
            if !active && is_hover(r) {
                surf.draw_glass_control(r, 11.0, GlassControlStyle::Hover);
            }
        } else if active {
            surf.fill_gradient_rounded_rect(r, 6.0, th.ws_focused_a, th.ws_focused_b, false);
            surf.stroke_rounded_rect(r, 6.0, th.ws_focused_border, 1.0, None);
        } else if is_hover(r) {
            surf.fill_rounded_rect(r, 6.0, th.card_hover);
        }
        surf.draw_text(
            ctx,
            label,
            r,
            FontKind::Small10Semi,
            if active {
                th.prominent_text
            } else {
                th.text_muted
            },
            TextAlign::Center,
        );
        popup.hits.push(HitRect {
            rect: r,
            action: HitAction::SetControlTab(tab),
            tooltip: Some(s.control_tab_hint.into()),
        });
    }
    if !is_apple {
        surf.fill_rect(
            D2D_RECT_F {
                left: 12.0,
                top: 43.0,
                right: w - 12.0,
                bottom: 44.0,
            },
            th.border_subtle,
        );
    }

    let mut y = if is_apple { 58.0f32 } else { 52.0f32 };
    let cw = mod_w;

    let dragging_kind = popup.dragging_slider.as_ref().map(|(k, _)| k);
    if popup.control_tab == ControlTab::Mixer {
        popup.control_scroll_y = 0.0;
        popup.control_max_scroll_y = 0.0;
        mixer::draw_mixer(
            ctx,
            surf,
            &mut popup.hits,
            s,
            &audio,
            dragging_kind,
            &mut popup.mixer_scroll_y,
            &mut popup.mixer_max_scroll_y,
            w,
            h,
            y,
            cw,
            is_hover,
        );
    } else {
        let body_top = y;
        let bot_pad = if is_apple { 6.0 } else { 12.0 };
        let body_bottom = (h - bot_pad).max(body_top + 40.0);
        let needed_h = required_height(&ctrl, &audio, is_apple, false) as f32;
        let max_scroll = (needed_h - h).max(0.0);
        popup.control_max_scroll_y = max_scroll;
        if max_scroll <= 0.0 {
            popup.control_scroll_y = 0.0;
        } else {
            popup.control_scroll_y = popup.control_scroll_y.clamp(0.0, max_scroll);
        }
        let body_hits_start = popup.hits.len();
        if max_scroll > 0.0 {
            surf.push_clip(D2D_RECT_F {
                left: 0.0,
                top: body_top,
                right: w,
                bottom: body_bottom,
            });
            y -= popup.control_scroll_y;
        }

        y += tiles::draw_quick_tiles(ctx, surf, &mut popup.hits, s, &ctrl, y, cw, is_hover) + 8.0;

        let (card2_h, out_menu_rect, in_menu_rect) = sliders::draw_sliders(
            ctx,
            surf,
            &mut popup.hits,
            &popup.selected_out_id,
            &popup.selected_in_id,
            popup.show_out_menu,
            popup.show_in_menu,
            dragging_kind,
            s,
            &ctrl,
            &audio,
            w,
            y,
            cw,
            is_hover,
        );
        y += card2_h + 8.0;

        y += power::draw_power_plans(
            ctx,
            surf,
            &mut popup.hits,
            s,
            &ctrl,
            y,
            h,
            cw,
            max_scroll > 0.0,
            is_hover,
        );
        power::draw_power_buttons(ctx, surf, &mut popup.hits, s, confirm_op, y, cw, is_hover);

        if max_scroll > 0.0 {
            surf.pop_clip();
            let mut i = body_hits_start;
            while i < popup.hits.len() {
                let r = popup.hits[i].rect;
                let top = r.top.max(body_top);
                let bottom = r.bottom.min(body_bottom);
                if bottom - top > 1.0 {
                    popup.hits[i].rect.top = top;
                    popup.hits[i].rect.bottom = bottom;
                    i += 1;
                } else {
                    popup.hits.swap_remove(i);
                }
            }
            let view_h = body_bottom - body_top;
            let content_h = view_h + max_scroll;
            let track_h = (view_h - 4.0).max(16.0);
            let thumb_h = (track_h * (view_h / content_h)).max(20.0);
            let ty = body_top + 2.0 + (popup.control_scroll_y / max_scroll) * (track_h - thumb_h);
            surf.fill_rounded_rect(
                D2D_RECT_F {
                    left: w - 4.0,
                    top: ty,
                    right: w - 1.0,
                    bottom: ty + thumb_h,
                },
                1.5,
                crate::ui::popups::common::scrollbar_color(&th),
            );
        }

        let shift_anchor = |r: D2D_RECT_F| {
            let top = r.top.max(body_top);
            let bottom = r.bottom.min(body_bottom);
            (bottom > top).then_some(D2D_RECT_F { top, bottom, ..r })
        };
        let out_anchor = if max_scroll > 0.0 {
            out_menu_rect.and_then(shift_anchor)
        } else {
            out_menu_rect
        };
        let in_anchor = if max_scroll > 0.0 {
            in_menu_rect.and_then(shift_anchor)
        } else {
            in_menu_rect
        };
        power::draw_device_menus(
            ctx,
            surf,
            &mut popup.hits,
            &audio,
            out_anchor,
            in_anchor,
            w,
            h,
            is_hover,
        );
    }

    if let Some(t) = toast.as_ref() {
        draw_toast(ctx, surf, w, h, t);
        crate::ui::popups::common::push_hit(
            &mut popup.hits,
            crate::ui::popups::common::toast_rect(w, h),
            HitAction::ConsumeClick,
        );
    }

    let _ = surf.end_and_present(hwnd, win_x, win_y);
}

pub fn required_height(
    ctrl: &crate::core::state::ControlState,
    audio: &crate::core::state::AudioState,
    is_apple: bool,
    is_mixer: bool,
) -> i32 {
    let base = if is_apple { 564 } else { 540 };
    if is_mixer {
        return base;
    }
    let header_h = if is_apple { 58.0 } else { 52.0 };
    let bot_pad = if is_apple { 6.0 } else { 12.0 };
    let total = header_h
        + tiles::quick_tiles_height(is_apple)
        + tiles::bt_strip_height(ctrl)
        + 8.0
        + sliders::sliders_height(ctrl, audio, is_apple)
        + 8.0
        + power::power_plans_height(ctrl.power_plans.len(), is_apple)
        + power::power_buttons_height(is_apple)
        + bot_pad;
    (total.ceil() as i32).max(base)
}

#[cfg(test)]
mod bt_strip_tests {
    use super::*;
    use crate::core::config::Config;
    use crate::core::state::{AudioState, BluetoothDevice, BtDeviceKind, ControlState};
    use crate::surface::LayeredSurface;

    #[test]
    fn required_height_grows_and_control_renders_bt_battery_strip() {
        let mut ctrl = ControlState {
            bluetooth: Some(true),
            ..Default::default()
        };
        let audio = AudioState::default();
        let h_empty = required_height(&ctrl, &audio, false, false);
        ctrl.bt_devices = vec![
            BluetoothDevice {
                id: "c1".into(),
                name: "MX Master 3S".into(),
                connected: true,
                battery: Some(12),
                kind: BtDeviceKind::Mouse,
            },
            BluetoothDevice {
                id: "c2".into(),
                name: "WH-1000XM5".into(),
                connected: true,
                battery: Some(80),
                kind: BtDeviceKind::Headphones,
            },
        ];
        let h_with_bt = required_height(&ctrl, &audio, false, false);
        assert!(h_with_bt >= h_empty);

        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        let state = AppState::new(Config::default());
        if let Ok(mut c) = state.control.write() {
            *c = ctrl;
        }
        let mut popup = PopupState {
            surface: LayeredSurface::new(&ctx, 344, h_with_bt, 96.0).ok(),
            ..Default::default()
        };
        render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(popup.hits.iter().any(|h| h
            .tooltip
            .as_deref()
            .is_some_and(|t| t.contains("MX Master 3S"))));
    }
}
