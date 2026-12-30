use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use super::DockCtx;
use crate::core::i18n::Strings;
use crate::core::state::MediaState;
use crate::core::theme::{self, icons};
use crate::surface::{rect_contains, D2DContext, FontKind, LayeredSurface, TextAlign};
use crate::ui::{HitAction, HitRect, PopupKind};

pub(super) struct CenterParams<'a> {
    pub ctx: &'a D2DContext,
    pub surf: &'a LayeredSurface,
    pub s: &'static Strings,
    pub media: &'a MediaState,
    pub center_rect: D2D_RECT_F,
    pub show_clock: bool,
    pub show_viz: bool,
    pub date_str: &'a str,
    pub date_w: f32,
    pub viz_bars: &'a [u8; 8],
    pub viz_w: f32,
    pub has_media: bool,
    pub media_label: &'a str,
    pub media_title_w: f32,
    pub media_full_w: f32,
    pub media_marquee_overflows: bool,
    pub media_marquee_px: f32,
    pub pomodoro_label: Option<&'a str>,
    pub pomodoro_w: f32,
    pub pomodoro_running: bool,
    pub pomodoro_break: bool,
    pub custom_pill_label: Option<&'a str>,
    pub custom_pill_w: f32,
    pub pad_x: f32,
    pub gap: f32,
    pub h: f32,
    pub hover: Option<(f32, f32)>,
    pub dock: DockCtx,
    pub hits: &'a mut Vec<HitRect>,
    pub viz_rect_out: &'a mut Option<D2D_RECT_F>,
}

pub(super) fn draw_viz_bars(surf: &LayeredSurface, viz_bars: &[u8; 8], x0: f32, h: f32) {
    let th = theme::active();
    for (i, &lvl) in viz_bars.iter().enumerate() {
        let bh = ((lvl as f32 / 9.0) * 14.0).max(2.0);
        let bx = x0 + (i as f32) * 5.0;
        let by = (h - bh) * 0.5;
        let br = D2D_RECT_F {
            left: bx,
            top: by,
            right: bx + 3.0,
            bottom: by + bh,
        };
        let col = if lvl >= 7 {
            th.accent_cyan
        } else if lvl >= 4 {
            th.accent_sky
        } else {
            D2D1_COLOR_F {
                a: 0.72,
                ..th.accent_sky
            }
        };
        surf.fill_rounded_rect(br, 1.5, col);
    }
}

pub(super) fn draw_center(p: CenterParams<'_>) {
    let CenterParams {
        ctx,
        surf,
        s,
        media,
        center_rect,
        show_clock,
        show_viz,
        date_str,
        date_w,
        viz_bars,
        viz_w,
        has_media,
        media_label,
        media_title_w,
        media_full_w,
        media_marquee_overflows,
        media_marquee_px,
        pomodoro_label,
        pomodoro_w,
        pomodoro_running,
        pomodoro_break,
        custom_pill_label,
        custom_pill_w,
        pad_x,
        gap,
        h,
        hover,
        dock,
        hits,
        viz_rect_out,
    } = p;
    let th = theme::active();
    if center_rect.right <= center_rect.left {
        *viz_rect_out = None;
        return;
    }
    let (v24_t, v24_b) = super::vband(h, 24.0);
    let (v20_t, v20_b) = super::vband(h, 20.0);
    let (v14_t, v14_b) = super::vband(h, 14.0);
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    let hits_start = hits.len();
    let mut cx = center_rect.left + pad_x;
    let mut need_div = false;
    surf.push_clip(D2D_RECT_F {
        left: center_rect.left + 4.0,
        top: dock.clip_top,
        right: center_rect.right - 4.0,
        bottom: dock.clip_bottom,
    });

    if show_clock {
        let date_r = D2D_RECT_F {
            left: cx,
            top: v24_t,
            right: cx + date_w,
            bottom: v24_b,
        };
        let date_hov = is_hover(date_r);
        dock.lift(surf, date_r, 6.0, !th.liquid_glass && date_hov, || {
            if !th.liquid_glass && date_hov {
                surf.fill_rounded_rect(date_r, 6.0, th.ws_hover_bg);
            }
            surf.draw_text(
                ctx,
                icons::CLOCK,
                D2D_RECT_F {
                    left: date_r.left + 3.0,
                    top: date_r.top,
                    right: date_r.left + 17.0,
                    bottom: date_r.bottom,
                },
                FontKind::Icon13,
                th.accent_cyan,
                TextAlign::Center,
            );
            surf.draw_text(
                ctx,
                date_str,
                D2D_RECT_F {
                    left: date_r.left + 21.0,
                    top: date_r.top,
                    right: date_r.right - 3.0,
                    bottom: date_r.bottom,
                },
                FontKind::Regular12,
                th.text_bright,
                TextAlign::Left,
            );
        });
        hits.push(HitRect {
            rect: date_r,
            action: HitAction::OpenPopup(PopupKind::Calendar),
            tooltip: Some(s.open_calendar_tip.into()),
        });
        cx += date_w;
        need_div = true;
    }

    if show_viz {
        if need_div {
            cx += gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: cx,
                    top: v14_t,
                    right: cx + 1.0,
                    bottom: v14_b,
                },
                th.divider,
            );
            cx += 1.0 + gap;
        }
        // 8 Cava-style visualizer bars
        let viz_r = D2D_RECT_F {
            left: cx,
            top: v20_t,
            right: cx + viz_w,
            bottom: v20_b,
        };
        if viz_r.top >= 2.0 && viz_r.bottom <= h - 2.0 {
            *viz_rect_out = Some(viz_r);
        }
        dock.lift(surf, viz_r, 4.0, false, || {
            draw_viz_bars(surf, viz_bars, cx, h);
        });
        cx += viz_w;
        need_div = true;
    }

    if has_media {
        if need_div {
            cx += gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: cx,
                    top: v14_t,
                    right: cx + 1.0,
                    bottom: v14_b,
                },
                th.divider,
            );
            cx += 1.0 + gap;
        }

        if media.can_prev {
            let pr = D2D_RECT_F {
                left: cx,
                top: v20_t,
                right: cx + 20.0,
                bottom: v20_b,
            };
            let pr_hov = is_hover(pr);
            dock.lift(surf, pr, 5.0, !th.liquid_glass && pr_hov, || {
                if !th.liquid_glass && pr_hov {
                    surf.fill_rounded_rect(pr, 5.0, th.ws_hover_bg);
                }
                surf.draw_text(
                    ctx,
                    icons::PREV,
                    pr,
                    FontKind::Icon13,
                    th.accent_cyan,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: pr,
                action: HitAction::MediaPrev,
                tooltip: Some(s.media_prev_tip.into()),
            });
            cx += 20.0;
        }
        let play_r = D2D_RECT_F {
            left: cx,
            top: v20_t,
            right: cx + 20.0,
            bottom: v20_b,
        };
        let play_hov = is_hover(play_r);
        dock.lift(surf, play_r, 5.0, !th.liquid_glass && play_hov, || {
            if !th.liquid_glass && play_hov {
                surf.fill_rounded_rect(play_r, 5.0, th.ws_hover_bg);
            }
            surf.draw_text(
                ctx,
                if media.is_playing {
                    icons::PAUSE
                } else {
                    icons::PLAY
                },
                play_r,
                FontKind::Icon13,
                th.accent_cyan,
                TextAlign::Center,
            );
        });
        hits.push(HitRect {
            rect: play_r,
            action: HitAction::MediaToggle,
            tooltip: Some(
                if media.is_playing {
                    s.media_pause_tip
                } else {
                    s.media_play_tip
                }
                .into(),
            ),
        });
        cx += 20.0;

        let title_r = D2D_RECT_F {
            left: cx + 2.0,
            top: v24_t,
            right: cx + media_title_w + 4.0,
            bottom: v24_b,
        };
        dock.lift(surf, title_r, 5.0, false, || {
            if media_marquee_overflows {
                surf.push_clip(title_r);
                let x = title_r.left - media_marquee_px;
                for offset in [0.0, media_full_w + 32.0] {
                    surf.draw_text(
                        ctx,
                        media_label,
                        D2D_RECT_F {
                            left: x + offset,
                            top: title_r.top,
                            right: x + offset + media_full_w + 1.0,
                            bottom: title_r.bottom,
                        },
                        FontKind::Small11,
                        th.text,
                        TextAlign::Left,
                    );
                }
                surf.pop_clip();
            } else {
                surf.draw_text(
                    ctx,
                    media_label,
                    title_r,
                    FontKind::Small11,
                    th.text,
                    TextAlign::Left,
                );
            }
            if media.duration_ms > 0 {
                let frac = (media.position_ms as f32 / media.duration_ms as f32).clamp(0.0, 1.0);
                let bar_r = D2D_RECT_F {
                    left: title_r.left,
                    top: title_r.bottom - 2.0,
                    right: title_r.right,
                    bottom: title_r.bottom,
                };
                surf.fill_rect(bar_r, th.divider);
                if frac > 0.0 {
                    surf.fill_rect(
                        D2D_RECT_F {
                            left: bar_r.left,
                            top: bar_r.top,
                            right: bar_r.left + (bar_r.right - bar_r.left) * frac,
                            bottom: bar_r.bottom,
                        },
                        th.accent_cyan,
                    );
                }
            }
        });
        hits.push(HitRect {
            rect: title_r,
            action: HitAction::OpenPopup(PopupKind::Media),
            tooltip: Some(s.media_open_tip.into()),
        });
        cx += media_title_w + 6.0;

        if media.can_next {
            let nr = D2D_RECT_F {
                left: cx,
                top: v20_t,
                right: cx + 20.0,
                bottom: v20_b,
            };
            let nr_hov = is_hover(nr);
            dock.lift(surf, nr, 5.0, !th.liquid_glass && nr_hov, || {
                if !th.liquid_glass && nr_hov {
                    surf.fill_rounded_rect(nr, 5.0, th.ws_hover_bg);
                }
                surf.draw_text(
                    ctx,
                    icons::NEXT,
                    nr,
                    FontKind::Icon13,
                    th.accent_cyan,
                    TextAlign::Center,
                );
            });
            hits.push(HitRect {
                rect: nr,
                action: HitAction::MediaNext,
                tooltip: Some(s.media_next_tip.into()),
            });
            cx += 20.0;
        }
        need_div = true;
    }

    if let Some(lbl) = pomodoro_label {
        if need_div {
            cx += gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: cx,
                    top: v14_t,
                    right: cx + 1.0,
                    bottom: v14_b,
                },
                th.divider,
            );
            cx += 1.0 + gap;
        }
        let pr = D2D_RECT_F {
            left: cx,
            top: v24_t,
            right: cx + pomodoro_w,
            bottom: v24_b,
        };
        let p_hov = is_hover(pr);
        let p_col = if pomodoro_break {
            th.accent_teal
        } else if pomodoro_running {
            th.accent_cyan
        } else {
            th.text_muted
        };
        let p_icon = if pomodoro_break {
            icons::COFFEE
        } else {
            icons::CLOCK
        };
        dock.lift(surf, pr, 6.0, !th.liquid_glass && p_hov, || {
            if !th.liquid_glass && p_hov {
                surf.fill_rounded_rect(pr, 6.0, th.ws_hover_bg);
            }
            surf.draw_text(
                ctx,
                p_icon,
                D2D_RECT_F {
                    left: pr.left + 3.0,
                    top: pr.top,
                    right: pr.left + 17.0,
                    bottom: pr.bottom,
                },
                FontKind::Icon13,
                p_col,
                TextAlign::Center,
            );
            surf.draw_text(
                ctx,
                lbl,
                D2D_RECT_F {
                    left: pr.left + 19.0,
                    top: pr.top,
                    right: pr.right - 3.0,
                    bottom: pr.bottom,
                },
                FontKind::Regular12,
                p_col,
                TextAlign::Left,
            );
        });
        hits.push(HitRect {
            rect: pr,
            action: HitAction::PomodoroToggle,
            tooltip: Some("Pomodoro: Click start/pause · Right-click reset".into()),
        });
        cx += pomodoro_w;
        need_div = true;
    }

    if let Some(lbl) = custom_pill_label {
        if need_div {
            cx += gap;
            surf.fill_rect(
                D2D_RECT_F {
                    left: cx,
                    top: v14_t,
                    right: cx + 1.0,
                    bottom: v14_b,
                },
                th.divider,
            );
            cx += 1.0 + gap;
        }
        let cr = D2D_RECT_F {
            left: cx,
            top: v24_t,
            right: cx + custom_pill_w,
            bottom: v24_b,
        };
        let c_hov = is_hover(cr);
        dock.lift(surf, cr, 6.0, !th.liquid_glass && c_hov, || {
            if !th.liquid_glass && c_hov {
                surf.fill_rounded_rect(cr, 6.0, th.ws_hover_bg);
            }
            surf.draw_text(
                ctx,
                lbl,
                D2D_RECT_F {
                    left: cr.left + 5.0,
                    top: cr.top,
                    right: cr.right - 5.0,
                    bottom: cr.bottom,
                },
                FontKind::Small11,
                th.text,
                TextAlign::Center,
            );
        });
        hits.push(HitRect {
            rect: cr,
            action: HitAction::CustomPillRefresh,
            tooltip: Some(lbl.to_string()),
        });
    }
    surf.pop_clip();
    super::clip_hits_x(
        hits,
        hits_start,
        center_rect.left + 4.0,
        center_rect.right - 4.0,
    );
}
