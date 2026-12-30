use std::collections::HashMap;

use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;

use super::measure::{BarAppSlot, APP_EXTRA_W, APP_ICON_GAP, APP_ICON_W};
use super::DockCtx;
use crate::core::config::BarModulesConfig;
use crate::core::i18n::Strings;
use crate::core::state::{window_has_audio, AppAudioSession, WmMonitor, WmState, WmWorkspace};
use crate::core::theme::{self, icons};
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, LiquidDroplet,
    TextAlign,
};
use crate::ui::{BarDragState, BarDropTarget, HitAction, HitRect, PopupKind};

pub(super) struct LeftParams<'a> {
    pub ctx: &'a D2DContext,
    pub surf: &'a LayeredSurface,
    pub s: &'static Strings,
    pub wm: &'a WmState,
    pub gl_mon: Option<&'a WmMonitor>,
    pub mods: &'a BarModulesConfig,
    pub try_mode: bool,
    pub show_ws_count: bool,
    pub show_app_icons: bool,
    pub left_rect: D2D_RECT_F,
    pub ws_widths: &'a [f32],
    pub app_slots: &'a [BarAppSlot],
    pub audio_sessions: &'a [AppAudioSession],
    pub visible_count: usize,
    pub extra_count: usize,
    pub reduce_motion: bool,
    pub pad_x: f32,
    pub gap: f32,
    pub h: f32,
    pub hover: Option<(f32, f32)>,
    pub drag: Option<&'a BarDragState>,
    pub dock: DockCtx,
    pub app_icon_bmps: &'a mut HashMap<isize, Option<ID2D1Bitmap>>,
    pub pinned_icon_bmps: &'a mut HashMap<String, Option<ID2D1Bitmap>>,
    pub hits: &'a mut Vec<HitRect>,
    pub ws_scroll_rect: &'a mut Option<D2D_RECT_F>,
    pub win_scroll_rect: &'a mut Option<D2D_RECT_F>,
    pub ws_droplet: &'a mut LiquidDroplet,
}

pub(super) fn workspace_label(
    ws: &WmWorkspace,
    show_ws_count: bool,
    show_app_icons: bool,
) -> String {
    let label = ws.display_name.as_deref().unwrap_or(&ws.name);
    if let Some(ind) = ws.monocle_indicator.as_deref() {
        format!("{label} {ind}")
    } else if show_app_icons && !ws.windows.is_empty() && !crate::wm::tree::is_desk_name(&ws.name) {
        let mut icons: Vec<&'static str> = Vec::new();
        for win in &ws.windows {
            let icon = theme::process_app_icon(&win.process_name);
            if !icons.contains(&icon) {
                icons.push(icon);
                if icons.len() == 3 {
                    break;
                }
            }
        }
        format!("{label} {}", icons.join(" "))
    } else if show_ws_count && !ws.windows.is_empty() && !crate::wm::tree::is_desk_name(&ws.name) {
        format!("{label}·{}", ws.windows.len())
    } else {
        label.to_string()
    }
}

pub(crate) fn ws_prev_indicator_rect(r: D2D_RECT_F) -> D2D_RECT_F {
    let ww = (r.right - r.left).max(0.0);
    let bar_w = (ww * 0.45).clamp(10.0, 18.0).min((ww - 4.0).max(0.0));
    let cx = (r.left + r.right) * 0.5;
    let half = bar_w * 0.5;
    D2D_RECT_F {
        left: (cx - half).round(),
        top: r.bottom - 3.0,
        right: (cx + half).round(),
        bottom: r.bottom - 1.0,
    }
}

fn draw_ws_prev_indicator(
    surf: &LayeredSurface,
    r: D2D_RECT_F,
    th: &theme::ThemePalette,
    hovered: bool,
) {
    let bar = ws_prev_indicator_rect(r);
    if bar.right - bar.left < 2.0 {
        return;
    }
    let high_contrast = crate::surface::system_high_contrast();
    let reduce_tp = crate::surface::system_reduce_transparency();
    let mut color = th.ws_prev_border;
    color.a = if high_contrast {
        1.0
    } else if th.liquid_glass {
        if th.is_light {
            if hovered {
                0.90
            } else {
                0.72
            }
        } else if hovered {
            0.95
        } else {
            0.80
        }
    } else if hovered {
        1.0
    } else {
        color.a
    };

    // Subtle luminous halo on dark themes (skipped on light glass & accessibility modes).
    if !high_contrast && !reduce_tp && !(th.liquid_glass && th.is_light) {
        let halo = D2D_RECT_F {
            left: bar.left - 2.0,
            top: bar.top - 1.0,
            right: bar.right + 2.0,
            bottom: bar.bottom + 1.0,
        };
        let mut glow = color;
        glow.a = if hovered { 0.28 } else { 0.20 };
        surf.fill_rounded_rect(halo, 2.0, glow);
    }
    surf.fill_rounded_rect(bar, 1.0, color);
}

pub(crate) fn app_audio_badge_rect(pr: D2D_RECT_F) -> D2D_RECT_F {
    D2D_RECT_F {
        left: (pr.right - 9.5).round(),
        top: (pr.bottom - 9.5).round(),
        right: (pr.right - 1.5).round(),
        bottom: (pr.bottom - 3.5).round(),
    }
}

pub(crate) fn format_bar_window_tooltip(
    title: &str,
    process_name: &str,
    is_minimized: bool,
    has_audio: bool,
    s: &Strings,
) -> String {
    let base = if !title.is_empty() {
        title
    } else {
        process_name
    };
    match (is_minimized, has_audio) {
        (false, false) => base.to_string(),
        (true, false) => format!("{base} ({})", s.minimized_tag),
        (false, true) => format!("{base} · {}", s.audio_playing_tag),
        (true, true) => format!("{base} ({}) · {}", s.minimized_tag, s.audio_playing_tag),
    }
}

fn draw_app_audio_badge(
    surf: &LayeredSurface,
    pr: D2D_RECT_F,
    th: &theme::ThemePalette,
    high_contrast: bool,
) {
    let badge = app_audio_badge_rect(pr);
    let mut bg = th.popup_bg;
    bg.a = if high_contrast { 1.0 } else { 0.92 };
    surf.fill_rounded_rect(badge, 3.0, bg);

    let mut fg = th.accent_teal;
    fg.a = 1.0;
    let cy = (badge.top + badge.bottom) * 0.5;
    for (dx, bh) in [(1.5f32, 2.4f32), (3.4, 4.0), (5.3, 3.0)] {
        let half = bh * 0.5;
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: badge.left + dx,
                top: cy - half,
                right: badge.left + dx + 1.2,
                bottom: cy + half,
            },
            0.6,
            fg,
        );
    }
}

pub(super) fn draw_left(p: LeftParams<'_>) {
    let LeftParams {
        ctx,
        surf,
        s,
        wm,
        gl_mon,
        mods,
        try_mode,
        show_ws_count,
        show_app_icons,
        left_rect,
        ws_widths,
        app_slots,
        audio_sessions,
        visible_count,
        extra_count,
        reduce_motion,
        pad_x,
        gap,
        h,
        hover,
        drag,
        dock,
        app_icon_bmps,
        pinned_icon_bmps,
        hits,
        ws_scroll_rect,
        win_scroll_rect,
        ws_droplet,
    } = p;
    let th = theme::active();
    if left_rect.right <= left_rect.left {
        ws_droplet.clear();
        return;
    }
    let ws_r = if th.liquid_glass { 11.0 } else { 6.0 };
    let icon_r = if th.liquid_glass { 11.0 } else { 6.0 };
    let (v22_t, v22_b) = super::vband(h, 22.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    // ---- LEFT ISLAND ----
    let hits_start = hits.len();
    let clip_l = left_rect.left + 4.0;
    let clip_r = left_rect.right - 4.0;
    surf.push_clip(D2D_RECT_F {
        left: clip_l,
        top: dock.clip_top,
        right: clip_r,
        bottom: dock.clip_bottom,
    });
    let mut lx = left_rect.left + pad_x;
    if let Some(m) = gl_mon {
        let mut has_prev = false;
        if mods.workspaces {
            let ws_start = lx;
            if th.liquid_glass {
                let mut probe_x = lx;
                let mut focused_span = None;
                for (i, ws) in m.workspaces.iter().enumerate() {
                    let ww = ws_widths[i];
                    if ws.has_focus {
                        focused_span = Some((probe_x, ww));
                        break;
                    }
                    probe_x += ww + 4.0;
                }
                if let Some((fx, fw)) = focused_span {
                    if crate::surface::system_reduce_motion() {
                        ws_droplet.snap_to(fx, fw);
                    } else {
                        ws_droplet.set_target(fx, fw);
                    }
                } else {
                    ws_droplet.clear();
                }
                if let Some(dr) = ws_droplet.render_rect(v22_t, v22_b) {
                    dock.lift(surf, dr, ws_r, true, || {
                        surf.draw_liquid_droplet(dr);
                    });
                }
            } else {
                ws_droplet.clear();
            }
            for (i, ws) in m.workspaces.iter().enumerate() {
                let ww = ws_widths[i];
                let r = D2D_RECT_F {
                    left: lx,
                    top: v22_t,
                    right: lx + ww,
                    bottom: v22_b,
                };
                let is_prev =
                    !ws.has_focus && wm.prev_workspace.as_deref().is_some_and(|p| p == ws.name);
                let is_drop_target = drag.is_some_and(
                    |d| matches!(&d.target, Some(BarDropTarget::Workspace(t)) if t == &ws.name),
                );
                let hovered = is_hover(r);
                let ws_shadow = is_drop_target
                    || (!th.liquid_glass && (ws.has_focus || hovered || ws.is_displayed))
                    || (th.liquid_glass && ws.is_displayed && !ws.has_focus && !hovered);

                dock.lift(surf, r, ws_r, ws_shadow, || {
                    if is_drop_target {
                        if th.liquid_glass {
                            surf.draw_glass_control(r, ws_r, GlassControlStyle::Accent);
                        } else {
                            let mut fill = th.accent_cyan;
                            fill.a = 0.24;
                            surf.fill_rounded_rect(r, ws_r, fill);
                        }
                        surf.stroke_rounded_rect(r, ws_r, th.accent_cyan, 1.5, None);
                    } else if ws.has_focus {
                        if !th.liquid_glass {
                            surf.fill_gradient_rounded_rect(
                                r,
                                ws_r,
                                th.ws_focused_a,
                                th.ws_focused_b,
                                false,
                            );
                            surf.stroke_rounded_rect(r, ws_r, th.ws_focused_border, 1.0, None);
                        }
                    } else if hovered {
                        if !th.liquid_glass {
                            surf.fill_rounded_rect(r, ws_r, th.ws_hover_bg);
                        }
                    } else if ws.is_displayed {
                        if th.liquid_glass {
                            surf.draw_glass_control(r, ws_r, GlassControlStyle::Regular);
                        } else {
                            surf.fill_rounded_rect(r, ws_r, th.ws_displayed_bg);
                        }
                    }
                    if is_prev {
                        draw_ws_prev_indicator(surf, r, &th, hovered);
                    }
                    if ws.has_notification && !ws.has_focus {
                        surf.fill_circle(r.right - 4.0, r.top + 4.0, 2.0, th.ws_prev_dot);
                    }

                    let rendered_label = workspace_label(ws, show_ws_count, show_app_icons);
                    let rendered_label = rendered_label.as_str();
                    let col = if is_drop_target {
                        th.text_bright
                    } else if ws.has_focus {
                        th.prominent_text
                    } else if ws.is_displayed || is_prev || hovered {
                        th.text
                    } else {
                        th.text_muted
                    };
                    surf.draw_text(
                        ctx,
                        rendered_label,
                        r,
                        if ws.has_focus {
                            FontKind::Semi12
                        } else {
                            FontKind::Regular12
                        },
                        col,
                        TextAlign::Center,
                    );
                });
                hits.push(HitRect {
                    rect: r,
                    action: HitAction::FocusWorkspace(ws.name.clone()),
                    tooltip: is_prev.then(|| s.ws_prev_tip.into()),
                });
                lx += ww + 4.0;
            }
            if !m.workspaces.is_empty() {
                lx -= 4.0;
                *ws_scroll_rect = Some(D2D_RECT_F {
                    left: ws_start,
                    top: 0.0,
                    right: lx,
                    bottom: h,
                });
                has_prev = true;
            }
        } else {
            ws_droplet.clear();
        }

        if try_mode {
            if has_prev {
                lx += gap;
            }
            let tr = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + 38.0,
                bottom: v22_b,
            };
            dock.lift(surf, tr, ws_r, true, || {
                if th.liquid_glass {
                    surf.draw_glass_control(tr, ws_r, GlassControlStyle::Accent);
                } else {
                    surf.fill_rounded_rect(tr, ws_r, th.binding_bg);
                    surf.stroke_rounded_rect(tr, ws_r, th.binding_border, 1.0, None);
                }
                surf.draw_text(
                    ctx,
                    "TRY",
                    tr,
                    FontKind::Small10Semi,
                    th.accent_cyan,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: tr,
                action: HitAction::TryModeInfo,
                tooltip: Some(s.toast_try_mode.into()),
            });
            lx += 38.0;
            has_prev = true;
        }

        if wm.paused {
            if has_prev {
                lx += gap;
            }
            let pr = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + 56.0,
                bottom: v22_b,
            };
            dock.lift(surf, pr, ws_r, true, || {
                if th.liquid_glass {
                    surf.draw_glass_control(pr, ws_r, GlassControlStyle::Warn);
                } else {
                    surf.fill_rounded_rect(pr, ws_r, th.paused_bg);
                    surf.stroke_rounded_rect(pr, ws_r, th.paused_border, 1.0, None);
                }
                surf.draw_text(
                    ctx,
                    "PAUSED",
                    pr,
                    FontKind::Small10Semi,
                    th.accent_warn,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: pr,
                action: HitAction::TogglePause,
                tooltip: Some(s.wm_resume_tip.into()),
            });
            lx += 56.0;
            has_prev = true;
        }

        for (name, disp) in &wm.binding_modes {
            if has_prev {
                lx += gap;
            }
            let label = disp.as_deref().unwrap_or(name.as_str());
            let bw_w = ctx.measure_text(label, FontKind::Small11) + 14.0;
            let br = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + bw_w,
                bottom: v22_b,
            };
            dock.lift(surf, br, ws_r, true, || {
                if th.liquid_glass {
                    surf.draw_glass_control(br, ws_r, GlassControlStyle::Accent);
                } else {
                    surf.fill_rounded_rect(br, ws_r, th.binding_bg);
                    surf.stroke_rounded_rect(br, ws_r, th.binding_border, 1.0, None);
                }
                surf.draw_text(
                    ctx,
                    label,
                    br,
                    FontKind::Small11,
                    th.text_bright,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: br,
                action: HitAction::DisableBindingMode(name.clone()),
                tooltip: Some(s.mode_exit_tip.into()),
            });
            lx += bw_w;
            has_prev = true;
        }

        if mods.tiling_dir {
            if has_prev {
                lx += gap;
            }
            let dr = D2D_RECT_F {
                left: lx,
                top: v22_t,
                right: lx + 24.0,
                bottom: v22_b,
            };
            let dir_hov = is_hover(dr);
            dock.lift(surf, dr, ws_r, !(th.liquid_glass && dir_hov), || {
                if th.liquid_glass {
                    if !dir_hov {
                        surf.draw_glass_control(dr, ws_r, GlassControlStyle::Regular);
                    }
                } else {
                    surf.fill_rounded_rect(
                        dr,
                        ws_r,
                        if dir_hov {
                            theme::rgba(125, 207, 255, 0.22)
                        } else {
                            th.btn_icon_bg
                        },
                    );
                    surf.stroke_rounded_rect(dr, ws_r, th.btn_icon_border, 1.0, None);
                }
                let dir_icon = if wm.tiling_direction == "horizontal" {
                    icons::SWAP_H
                } else {
                    icons::SWAP_V
                };
                surf.draw_text(
                    ctx,
                    dir_icon,
                    dr,
                    FontKind::Icon13,
                    th.accent_cyan,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: dr,
                action: HitAction::ToggleTilingDir,
                tooltip: Some(s.tiling_toggle_tip.into()),
            });
            lx += 24.0;
            has_prev = true;
        }

        if visible_count > 0 || extra_count > 0 {
            if has_prev {
                lx += gap;
                surf.fill_rect(
                    D2D_RECT_F {
                        left: lx,
                        top: v14_t,
                        right: lx + 1.0,
                        bottom: v14_b,
                    },
                    th.divider,
                );
                lx += 1.0 + gap;
            }

            let icons_start = lx;
            let high_contrast = crate::surface::system_high_contrast();
            let reduce_tp = crate::surface::system_reduce_transparency();
            for slot in app_slots.iter().take(visible_count) {
                let pr = D2D_RECT_F {
                    left: lx,
                    top: v22_t,
                    right: lx + APP_ICON_W,
                    bottom: v22_b,
                };
                let icon_hov = is_hover(pr);
                match slot {
                    BarAppSlot::PinnedIdle { pin_idx, pin } => {
                        let is_drag_source =
                            drag.is_some_and(|d| d.source_pin_idx == Some(*pin_idx));
                        let is_drop_target = drag.is_some_and(|d| {
                            matches!(d.target, Some(BarDropTarget::PinnedSlot(t)) if t == *pin_idx)
                        });
                        let base_lift = if is_drop_target && !reduce_motion {
                            0.52
                        } else {
                            0.0
                        };
                        let pill_shadow = is_drop_target || !(th.liquid_glass && icon_hov);
                        dock.lift_with_floor(surf, pr, base_lift, icon_r, pill_shadow, || {
                            if is_drop_target {
                                if th.liquid_glass {
                                    surf.draw_glass_control(pr, icon_r, GlassControlStyle::Accent);
                                } else {
                                    let mut fill = th.accent_cyan;
                                    fill.a = 0.22;
                                    surf.fill_rounded_rect(pr, icon_r, fill);
                                }
                                surf.stroke_rounded_rect(pr, icon_r, th.accent_cyan, 1.5, None);
                            } else if is_drag_source {
                                let mut border = th.accent_cyan;
                                border.a = 0.65;
                                surf.stroke_rounded_rect(pr, icon_r, border, 1.0, None);
                            } else if !th.liquid_glass && icon_hov {
                                surf.fill_rounded_rect(pr, icon_r, th.ws_hover_bg);
                                surf.stroke_rounded_rect(pr, icon_r, th.ws_hover_border, 1.0, None);
                            }
                            let slot_h = (pr.bottom - pr.top).max(12.0);
                            let icon_sz = (slot_h - 6.0).clamp(12.0, 16.0);
                            let icon_l = ((pr.left + pr.right - icon_sz) * 0.5).round();
                            let icon_t = (pr.top + 3.0).round();
                            let icon_rect = D2D_RECT_F {
                                left: icon_l,
                                top: icon_t,
                                right: icon_l + icon_sz,
                                bottom: icon_t + icon_sz,
                            };
                            let opacity = if is_drag_source {
                                0.40
                            } else if icon_hov {
                                1.0
                            } else {
                                0.78
                            };
                            let glyph_col = if icon_hov { th.text } else { th.text_muted };
                            crate::ui::popups::app_icon::draw_pinned_app_icon(
                                ctx,
                                surf,
                                pinned_icon_bmps,
                                &pin.command,
                                &pin.process,
                                icon_rect,
                                glyph_col,
                                opacity,
                            );
                        });
                        let label = if pin.label.is_empty() {
                            &pin.process
                        } else {
                            &pin.label
                        };
                        hits.push(HitRect {
                            rect: pr,
                            action: HitAction::PinnedBarApp {
                                pin_idx: *pin_idx,
                                hwnd: None,
                            },
                            tooltip: Some(format!("{label} — {}", s.pinned_launch_tip)),
                        });
                        lx += APP_ICON_W + APP_ICON_GAP;
                        continue;
                    }
                    BarAppSlot::PinnedRunning { win, .. } | BarAppSlot::Running { win } => {
                        let pin_opt = match slot {
                            BarAppSlot::PinnedRunning { pin_idx, .. } => Some(*pin_idx),
                            _ => None,
                        };
                        let is_focused = win.has_focus && !win.is_minimized;
                        let is_minimized = win.is_minimized;
                        let has_audio = window_has_audio(win.pid, audio_sessions);
                        let is_drag_source = drag.is_some_and(|d| {
                            d.source_hwnd == win.handle
                                || (pin_opt.is_some() && d.source_pin_idx == pin_opt)
                        });
                        let is_drop_target = drag.is_some_and(|d| match &d.target {
                            Some(BarDropTarget::Window(t)) => *t == win.handle,
                            Some(BarDropTarget::PinnedSlot(t)) => pin_opt == Some(*t),
                            _ => false,
                        });
                        let base_lift = if (is_focused || is_drop_target) && !reduce_motion {
                            0.52
                        } else {
                            0.0
                        };
                        let pill_shadow =
                            is_focused || is_drop_target || !(th.liquid_glass && icon_hov);
                        if is_focused && reduce_motion {
                            surf.fill_rounded_rect(
                                D2D_RECT_F {
                                    left: pr.left - 0.8,
                                    top: pr.top + 0.8,
                                    right: pr.right + 0.8,
                                    bottom: pr.bottom + 1.8,
                                },
                                icon_r + 1.0,
                                D2D1_COLOR_F {
                                    r: 0.0,
                                    g: 0.0,
                                    b: 0.0,
                                    a: if th.is_light { 0.07 } else { 0.14 },
                                },
                            );
                        }
                        dock.lift_with_floor(surf, pr, base_lift, icon_r, pill_shadow, || {
                            if is_drop_target {
                                if th.liquid_glass {
                                    surf.draw_glass_control(pr, icon_r, GlassControlStyle::Accent);
                                } else {
                                    let mut fill = th.accent_cyan;
                                    fill.a = 0.22;
                                    surf.fill_rounded_rect(pr, icon_r, fill);
                                }
                                surf.stroke_rounded_rect(pr, icon_r, th.accent_cyan, 1.5, None);
                            } else if is_drag_source {
                                let mut border = th.accent_cyan;
                                border.a = 0.65;
                                surf.stroke_rounded_rect(pr, icon_r, border, 1.0, None);
                            } else if is_focused {
                                if th.liquid_glass {
                                    surf.draw_glass_control(pr, icon_r, GlassControlStyle::Hover);
                                } else {
                                    surf.fill_rounded_rect(pr, icon_r, th.ws_hover_bg);
                                    surf.stroke_rounded_rect(
                                        pr,
                                        icon_r,
                                        th.ws_hover_border,
                                        1.0,
                                        None,
                                    );
                                }
                            } else if !th.liquid_glass && icon_hov {
                                surf.fill_rounded_rect(pr, icon_r, th.ws_hover_bg);
                                surf.stroke_rounded_rect(pr, icon_r, th.ws_hover_border, 1.0, None);
                            }

                            let slot_h = (pr.bottom - pr.top).max(12.0);
                            let icon_sz = (slot_h - 6.0).clamp(12.0, 16.0);
                            let icon_l = ((pr.left + pr.right - icon_sz) * 0.5).round();
                            let icon_t = (pr.top + 2.0).round();
                            let icon_rect = D2D_RECT_F {
                                left: icon_l,
                                top: icon_t,
                                right: icon_l + icon_sz,
                                bottom: icon_t + icon_sz,
                            };
                            let opacity = if is_drag_source {
                                if is_minimized {
                                    0.35
                                } else {
                                    0.55
                                }
                            } else if is_minimized {
                                if icon_hov {
                                    0.80
                                } else {
                                    0.42
                                }
                            } else {
                                1.0
                            };
                            let glyph_col = if is_focused {
                                th.text_bright
                            } else if icon_hov {
                                th.text
                            } else {
                                th.text_muted
                            };
                            crate::ui::popups::app_icon::draw_app_icon_bare(
                                ctx,
                                surf,
                                app_icon_bmps,
                                win.handle,
                                &win.process_name,
                                icon_rect,
                                glyph_col,
                                opacity,
                            );

                            let cx = (pr.left + pr.right) * 0.5;
                            if is_focused {
                                let bar = D2D_RECT_F {
                                    left: (cx - 5.0).round(),
                                    top: pr.bottom - 3.0,
                                    right: (cx + 5.0).round(),
                                    bottom: pr.bottom - 1.0,
                                };
                                if !high_contrast && !reduce_tp && !(th.liquid_glass && th.is_light)
                                {
                                    let mut glow = th.accent_cyan;
                                    glow.a = 0.28;
                                    surf.fill_rounded_rect(
                                        D2D_RECT_F {
                                            left: bar.left - 1.5,
                                            top: bar.top - 0.5,
                                            right: bar.right + 1.5,
                                            bottom: bar.bottom + 0.5,
                                        },
                                        1.5,
                                        glow,
                                    );
                                }
                                surf.fill_rounded_rect(bar, 1.0, th.accent_cyan);
                            } else if !is_minimized {
                                let mut dot = th.text;
                                dot.a = if icon_hov { 0.85 } else { 0.50 };
                                surf.fill_circle(cx, pr.bottom - 2.0, 1.35, dot);
                            }

                            if win.has_notification && !is_focused {
                                let nx = pr.right - 4.0;
                                let ny = pr.top + 4.0;
                                if !high_contrast && !reduce_tp {
                                    let mut halo = th.ws_prev_dot;
                                    halo.a = 0.30;
                                    surf.fill_circle(nx, ny, 3.2, halo);
                                }
                                surf.fill_circle(nx, ny, 2.0, th.ws_prev_dot);
                            }

                            if has_audio {
                                draw_app_audio_badge(surf, pr, &th, high_contrast);
                            }
                        });
                        let base_tip = format_bar_window_tooltip(
                            &win.title,
                            &win.process_name,
                            is_minimized,
                            has_audio,
                            s,
                        );
                        let (action, tip) = match pin_opt {
                            Some(pin_idx) => (
                                HitAction::PinnedBarApp {
                                    pin_idx,
                                    hwnd: Some(win.handle),
                                },
                                format!("{base_tip} · {}", s.pinned_running_hint),
                            ),
                            None => (
                                HitAction::ToggleBarWindow(win.handle),
                                format!("{base_tip} · {}", s.pin_app_hint),
                            ),
                        };
                        hits.push(HitRect {
                            rect: pr,
                            action,
                            tooltip: Some(tip),
                        });
                        lx += APP_ICON_W + APP_ICON_GAP;
                    }
                }
            }
            if visible_count > 0 {
                *win_scroll_rect = Some(D2D_RECT_F {
                    left: icons_start,
                    top: 0.0,
                    right: lx - APP_ICON_GAP,
                    bottom: h,
                });
            }
            if extra_count > 0 {
                let er = D2D_RECT_F {
                    left: lx,
                    top: v22_t,
                    right: lx + APP_EXTRA_W,
                    bottom: v22_b,
                };
                let er_hov = is_hover(er);
                dock.lift(surf, er, icon_r, !(th.liquid_glass && er_hov), || {
                    if th.liquid_glass {
                        if !er_hov {
                            surf.draw_glass_control(er, icon_r, GlassControlStyle::Regular);
                        }
                    } else {
                        surf.fill_rounded_rect(
                            er,
                            icon_r,
                            if er_hov { th.ws_hover_bg } else { th.pill_bg },
                        );
                        surf.stroke_rounded_rect(er, icon_r, th.pill_border, 1.0, None);
                    }
                    surf.draw_text(
                        ctx,
                        &format!("+{extra_count}"),
                        er,
                        FontKind::Small10,
                        th.accent_cyan,
                        TextAlign::Center,
                    );
                });
                hits.push(HitRect {
                    rect: er,
                    action: HitAction::OpenPopup(PopupKind::System),
                    tooltip: Some(s.more_windows_tip.into()),
                });
            }
        }
    } else {
        let label = "FrostWM...";
        surf.draw_text(
            ctx,
            label,
            D2D_RECT_F {
                left: lx,
                top: 0.0,
                right: left_rect.right - pad_x,
                bottom: h,
            },
            FontKind::Small11,
            th.text_muted,
            TextAlign::Left,
        );
    }
    surf.pop_clip();
    super::clip_hits_x(hits, hits_start, clip_l, clip_r);
    *ws_scroll_rect = ws_scroll_rect.and_then(|r| super::clip_rect_x(r, clip_l, clip_r));
    *win_scroll_rect = win_scroll_rect.and_then(|r| super::clip_rect_x(r, clip_l, clip_r));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::state::WmWindow;

    fn ws_with(name: &str, processes: &[&str]) -> WmWorkspace {
        WmWorkspace {
            name: name.into(),
            windows: processes
                .iter()
                .map(|p| WmWindow {
                    process_name: (*p).into(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    #[test]
    fn workspace_label_app_icons_dedupe_and_cap() {
        let ws = ws_with(
            "1",
            &[
                "msedge.exe",
                "CHROME.EXE",
                "code.exe",
                "discord.exe",
                "spotify.exe",
                "code.exe",
            ],
        );
        assert_eq!(
            workspace_label(&ws, false, true),
            format!(
                "1 {} {} {}",
                icons::APP_WEB,
                icons::APP_CODE,
                icons::APP_CHAT
            )
        );
        assert_eq!(workspace_label(&ws, true, false), "1·6");
    }

    #[test]
    fn workspace_label_app_icons_skip_desk() {
        let desk = ws_with("0", &["msedge.exe"]);
        assert_eq!(workspace_label(&desk, false, true), "0");
    }

    #[test]
    fn format_bar_window_tooltip_covers_minimized_audio_and_fallback_en_vi() {
        use crate::core::i18n::{strings, Lang};

        let en = strings(Lang::En);
        assert_eq!(
            format_bar_window_tooltip("Spotify", "spotify.exe", false, false, en),
            "Spotify"
        );
        assert_eq!(
            format_bar_window_tooltip("", "spotify.exe", false, true, en),
            "spotify.exe · Playing audio"
        );
        assert_eq!(
            format_bar_window_tooltip("Spotify", "spotify.exe", true, true, en),
            "Spotify (Minimized) · Playing audio"
        );

        let vi = strings(Lang::Vi);
        assert_eq!(
            format_bar_window_tooltip("Spotify", "spotify.exe", false, true, vi),
            "Spotify · Đang phát âm thanh"
        );
        assert_eq!(
            format_bar_window_tooltip("Spotify", "spotify.exe", true, true, vi),
            "Spotify (Đang thu nhỏ) · Đang phát âm thanh"
        );
    }

    #[test]
    fn app_audio_badge_rect_stays_clear_of_notification_dot_and_focus_bar() {
        let pr = D2D_RECT_F {
            left: 100.0,
            top: 5.0,
            right: 126.0,
            bottom: 27.0,
        };
        let badge = app_audio_badge_rect(pr);
        assert!(badge.right > badge.left && badge.bottom > badge.top);
        // Notification dot sits at (pr.right - 4, pr.top + 4) with r=2 (halo 3.2 -> bottom 12.2).
        assert!(badge.top > pr.top + 8.0);
        // Focus underline occupies pr.bottom - 3.0 .. pr.bottom - 1.0.
        assert!(badge.bottom <= pr.bottom - 3.0);
    }
}
