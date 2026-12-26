use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

use crate::core::i18n::Strings;
use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, LayeredSurface, TextAlign};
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
    pub hits: &'a mut Vec<HitRect>,
    pub ws_scroll_rect: &'a mut Option<D2D_RECT_F>,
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
        hits,
        ws_scroll_rect,
    } = p;
    let (v22_t, v22_b) = super::vband(h, 22.0);
    let (v20_t, v20_b) = super::vband(h, 20.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    // ---- LEFT ISLAND ----
    surf.push_clip(D2D_RECT_F {
        left: left_rect.left + 4.0,
        top: 0.0,
        right: left_rect.right - 4.0,
        bottom: h,
    });
    let mut lx = left_rect.left + pad_x;
    if let Some(m) = gl_mon {
        let ws_start = lx;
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

            if ws.has_focus {
                surf.fill_gradient_rounded_rect(
                    r,
                    6.0,
                    theme::WS_FOCUSED_A,
                    theme::WS_FOCUSED_B,
                    false,
                );
                surf.stroke_rounded_rect(r, 6.0, theme::WS_FOCUSED_BORDER, 1.0, None);
            } else if hovered {
                surf.fill_rounded_rect(r, 6.0, theme::WS_HOVER_BG);
            } else if ws.is_displayed {
                surf.fill_rounded_rect(r, 6.0, theme::WS_DISPLAYED_BG);
            }
            if is_prev {
                surf.stroke_rounded_rect(
                    r,
                    6.0,
                    theme::WS_PREV_BORDER,
                    1.5,
                    Some(&ctx.dashed_stroke),
                );
            }
            if ws.has_notification && !ws.has_focus {
                surf.fill_circle(r.right - 4.0, r.top + 4.0, 2.0, theme::WS_PREV_DOT);
            }

            let rendered_label = workspace_label(ws, show_ws_count, show_app_icons);
            let rendered_label = rendered_label.as_str();
            let col = if ws.has_focus {
                theme::TEXT_BRIGHT
            } else if ws.is_displayed || is_prev || hovered {
                theme::TEXT
            } else {
                theme::TEXT_MUTED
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
            surf.fill_rounded_rect(pr, 6.0, theme::PAUSED_BG);
            surf.stroke_rounded_rect(pr, 6.0, theme::PAUSED_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                "PAUSED",
                pr,
                FontKind::Small10Semi,
                theme::ACCENT_WARN,
                TextAlign::Center,
            );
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
            surf.fill_rounded_rect(br, 6.0, theme::BINDING_BG);
            surf.stroke_rounded_rect(br, 6.0, theme::BINDING_BORDER, 1.0, None);
            surf.draw_text(
                ctx,
                label,
                br,
                FontKind::Small11,
                theme::TEXT_BRIGHT,
                TextAlign::Center,
            );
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
        surf.fill_rounded_rect(
            dr,
            6.0,
            if is_hover(dr) {
                theme::rgba(125, 207, 255, 0.22)
            } else {
                theme::BTN_ICON_BG
            },
        );
        surf.stroke_rounded_rect(dr, 6.0, theme::BTN_ICON_BORDER, 1.0, None);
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
            theme::ACCENT_CYAN,
            TextAlign::Center,
        );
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
                theme::DIVIDER,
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
                if win.has_focus {
                    surf.fill_rounded_rect(pr, 5.0, theme::PILL_FOCUSED_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::PILL_FOCUSED_BORDER, 1.0, None);
                } else if is_hover(pr) {
                    surf.fill_rounded_rect(pr, 5.0, theme::WS_HOVER_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::WS_HOVER_BORDER, 1.0, None);
                } else {
                    surf.fill_rounded_rect(pr, 5.0, theme::PILL_BG);
                    surf.stroke_rounded_rect(pr, 5.0, theme::PILL_BORDER, 1.0, None);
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
                        theme::TEXT_BRIGHT
                    } else {
                        theme::TEXT_MUTED
                    },
                    TextAlign::Center,
                );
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
                surf.fill_rounded_rect(
                    er,
                    5.0,
                    if is_hover(er) {
                        theme::WS_HOVER_BG
                    } else {
                        theme::PILL_BG
                    },
                );
                surf.stroke_rounded_rect(er, 5.0, theme::PILL_BORDER, 1.0, None);
                surf.draw_text(
                    ctx,
                    &format!("+{extra_count}"),
                    er,
                    FontKind::Small10,
                    theme::ACCENT_CYAN,
                    TextAlign::Center,
                );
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
            theme::TEXT_MUTED,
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
