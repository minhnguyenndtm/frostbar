use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use super::DockCtx;
use crate::core::i18n::Strings;
use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
use crate::core::theme::{self, icons};
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, LayeredSurface, LiquidDroplet,
    TextAlign,
};
use crate::ui::{HitAction, HitRect, PopupKind};

pub(super) struct LeftParams<'a> {
    pub ctx: &'a D2DContext,
    pub surf: &'a LayeredSurface,
    pub s: &'static Strings,
    pub wm: &'a WmState,
    pub gl_mon: Option<&'a WmMonitor>,
    pub show_ws_count: bool,
    pub show_app_icons: bool,
    pub left_rect: D2D_RECT_F,
    pub ws_widths: &'a [f32],
    pub displayed_wins: &'a [WmWindow],
    pub visible_count: usize,
    pub pill_widths: &'a [f32],
    pub extra_count: usize,
    pub pad_x: f32,
    pub gap: f32,
    pub h: f32,
    pub hover: Option<(f32, f32)>,
    pub dock: DockCtx,
    pub hits: &'a mut Vec<HitRect>,
    pub ws_scroll_rect: &'a mut Option<D2D_RECT_F>,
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

pub(super) fn draw_left(p: LeftParams<'_>) {
    let LeftParams {
        ctx,
        surf,
        s,
        wm,
        gl_mon,
        show_ws_count,
        show_app_icons,
        left_rect,
        ws_widths,
        displayed_wins,
        visible_count,
        pill_widths,
        extra_count,
        pad_x,
        gap,
        h,
        hover,
        dock,
        hits,
        ws_scroll_rect,
        ws_droplet,
    } = p;
    let th = theme::active();
    let ws_r = if th.liquid_glass { 11.0 } else { 6.0 };
    let pill_r = if th.liquid_glass { 10.0 } else { 5.0 };
    let (v22_t, v22_b) = super::vband(h, 22.0);
    let (v20_t, v20_b) = super::vband(h, 20.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    // ---- LEFT ISLAND ----
    surf.push_clip(D2D_RECT_F {
        left: left_rect.left + 4.0,
        top: dock.clip_top,
        right: left_rect.right - 4.0,
        bottom: dock.clip_bottom,
    });
    let mut lx = left_rect.left + pad_x;
    if let Some(m) = gl_mon {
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
            let hovered = is_hover(r);
            let ws_shadow = (!th.liquid_glass && (ws.has_focus || hovered || ws.is_displayed))
                || (th.liquid_glass && ws.is_displayed && !ws.has_focus && !hovered);

            dock.lift(surf, r, ws_r, ws_shadow, || {
                if ws.has_focus {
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
                let col = if ws.has_focus {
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
        }

        if wm.paused {
            lx += gap;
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
        }

        for (name, disp) in &wm.binding_modes {
            lx += gap;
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
        }

        lx += gap;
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

        if !pill_widths.is_empty() {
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

            for (idx, win) in displayed_wins.iter().take(visible_count).enumerate() {
                let pw = pill_widths[idx];
                let pr = D2D_RECT_F {
                    left: lx,
                    top: v20_t,
                    right: lx + pw,
                    bottom: v20_b,
                };
                let pill_hov = is_hover(pr);
                let pill_shadow = !(th.liquid_glass && !win.has_focus && pill_hov);
                dock.lift(surf, pr, pill_r, pill_shadow, || {
                    if th.liquid_glass {
                        if win.has_focus {
                            surf.draw_glass_control(pr, pill_r, GlassControlStyle::Prominent);
                        } else if !pill_hov {
                            surf.draw_glass_control(pr, pill_r, GlassControlStyle::Regular);
                        }
                    } else if win.has_focus {
                        surf.fill_rounded_rect(pr, pill_r, th.pill_focused_bg);
                        surf.stroke_rounded_rect(pr, pill_r, th.pill_focused_border, 1.0, None);
                    } else if pill_hov {
                        surf.fill_rounded_rect(pr, pill_r, th.ws_hover_bg);
                        surf.stroke_rounded_rect(pr, pill_r, th.ws_hover_border, 1.0, None);
                    } else {
                        surf.fill_rounded_rect(pr, pill_r, th.pill_bg);
                        surf.stroke_rounded_rect(pr, pill_r, th.pill_border, 1.0, None);
                    }
                    let label = if !win.process_name.is_empty() {
                        &win.process_name
                    } else {
                        &win.title
                    };
                    surf.draw_text(
                        ctx,
                        label,
                        D2D_RECT_F {
                            left: pr.left + 6.0,
                            top: pr.top,
                            right: pr.right - 6.0,
                            bottom: pr.bottom,
                        },
                        FontKind::Small10,
                        if win.has_focus {
                            th.prominent_text
                        } else {
                            th.text_muted
                        },
                        TextAlign::Center,
                    );
                });
                let tip = if !win.title.is_empty() {
                    win.title.clone()
                } else {
                    win.process_name.clone()
                };
                hits.push(HitRect {
                    rect: pr,
                    action: HitAction::FocusWindow(win.id.clone()),
                    tooltip: Some(tip),
                });
                lx += pw + 4.0;
            }
            if extra_count > 0 {
                let er = D2D_RECT_F {
                    left: lx,
                    top: v20_t,
                    right: lx + 26.0,
                    bottom: v20_b,
                };
                let er_hov = is_hover(er);
                dock.lift(surf, er, pill_r, !(th.liquid_glass && er_hov), || {
                    if th.liquid_glass {
                        if !er_hov {
                            surf.draw_glass_control(er, pill_r, GlassControlStyle::Regular);
                        }
                    } else {
                        surf.fill_rounded_rect(
                            er,
                            pill_r,
                            if er_hov { th.ws_hover_bg } else { th.pill_bg },
                        );
                        surf.stroke_rounded_rect(er, pill_r, th.pill_border, 1.0, None);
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
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
