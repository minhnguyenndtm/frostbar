mod center;
mod dock;
mod left;
mod measure;
mod right;
mod right_widgets;

use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use crate::core::i18n::{self, strings};
use crate::core::state::AppState;
use crate::core::theme;
use crate::surface::{D2DContext, DockHover, GlassControlStyle, GlassKind, ScreenRegion};
use crate::ui::{local_systemtime, BarDropTarget, BarWindow, HitAction, HitRect};

use dock::DockCtx;
pub use dock::{
    bleed_bottom_for, bleed_top, bleed_top_for, vband, BAR_BLEED_BOTTOM, BAR_BLEED_TOP,
};
#[cfg(test)]
pub(crate) use left::{app_audio_badge_rect, ws_prev_indicator_rect};
pub use measure::{merge_bar_app_slots, BarAppSlot};

pub(super) fn clip_rect_x(r: D2D_RECT_F, min_x: f32, max_x: f32) -> Option<D2D_RECT_F> {
    let left = r.left.max(min_x);
    let right = r.right.min(max_x);
    (right - left > 1.0).then_some(D2D_RECT_F { left, right, ..r })
}

pub(super) fn clip_hits_x(hits: &mut Vec<HitRect>, start: usize, min_x: f32, max_x: f32) {
    let mut i = start;
    while i < hits.len() {
        if let Some(clipped) = clip_rect_x(hits[i].rect, min_x, max_x) {
            hits[i].rect = clipped;
            i += 1;
        } else {
            hits.swap_remove(i);
        }
    }
}

/// Screen-space top Y of the rendered bar islands (excluding vertical bleed padding).
pub fn bar_edge_y(
    mon: &crate::ui::MonitorInfo,
    bar_height: i32,
    bar_offset_y: i32,
    bar_bottom: bool,
) -> i32 {
    let scale = mon.scale();
    if bar_bottom {
        mon.bottom - (((bar_offset_y + bar_height) as f32) * scale).round() as i32
    } else {
        mon.top + ((bar_offset_y as f32) * scale).round() as i32
    }
}

/// Screen-space top Y of the `FrostBar` HWND (including transparent `pad_top` bleed).
pub fn bar_window_y(
    mon: &crate::ui::MonitorInfo,
    bar_height: i32,
    bar_offset_y: i32,
    pad_top: f32,
    bar_bottom: bool,
) -> i32 {
    bar_edge_y(mon, bar_height, bar_offset_y, bar_bottom) - (pad_top * mon.scale()).round() as i32
}

/// Minimum logical pointer travel (in DIPs) before a bar app-icon press becomes a drag.
pub const BAR_DRAG_THRESHOLD_PX: f32 = 6.0;

/// Returns `true` once pointer displacement from `start` to `cur` reaches `BAR_DRAG_THRESHOLD_PX`.
pub fn exceeded_drag_threshold(start: (f32, f32), cur: (f32, f32)) -> bool {
    let dx = cur.0 - start.0;
    let dy = cur.1 - start.1;
    (dx * dx + dy * dy) >= BAR_DRAG_THRESHOLD_PX * BAR_DRAG_THRESHOLD_PX
}

/// Resolves the valid bar drop target under logical `(x, y)` while dragging `source_hwnd`.
/// Rejects `0` / `0-*` desk workspaces, the currently displayed workspace, and `source_hwnd` itself.
pub fn resolve_bar_drop_target(
    hits: &[HitRect],
    x: f32,
    y: f32,
    source_hwnd: isize,
    displayed_ws_name: Option<&str>,
) -> Option<BarDropTarget> {
    resolve_bar_drop_target_for_drag(hits, x, y, source_hwnd, None, displayed_ws_name)
}

/// Extended drop target resolver supporting both running window drags and pinned-slot reordering.
pub fn resolve_bar_drop_target_for_drag(
    hits: &[HitRect],
    x: f32,
    y: f32,
    source_hwnd: isize,
    source_pin_idx: Option<usize>,
    displayed_ws_name: Option<&str>,
) -> Option<BarDropTarget> {
    let hit = crate::ui::hit_test(hits, x, y)?;
    match &hit.action {
        HitAction::FocusWorkspace(name) => {
            if source_hwnd == 0
                || crate::wm::tree::is_desk_name(name)
                || displayed_ws_name.is_some_and(|cur| cur == name.as_str())
            {
                None
            } else {
                Some(BarDropTarget::Workspace(name.clone()))
            }
        }
        HitAction::PinnedBarApp { pin_idx, hwnd } => {
            if let Some(src_pin) = source_pin_idx {
                (*pin_idx != src_pin).then_some(BarDropTarget::PinnedSlot(*pin_idx))
            } else if source_hwnd != 0 {
                hwnd.filter(|&h| h != source_hwnd)
                    .map(BarDropTarget::Window)
            } else {
                None
            }
        }
        HitAction::ToggleBarWindow(target_hwnd) => (source_hwnd != 0
            && *target_hwnd != source_hwnd)
            .then_some(BarDropTarget::Window(*target_hwnd)),
        _ => None,
    }
}

/// Pure hysteresis check deciding whether an auto-hidden bar should be shown on a monitor.
/// `reveal_band_px` is the top-edge trigger strip from `mon_top`; `bar_bottom_px` is the
/// lower edge (including margin) below which a revealed bar hides again. Works with signed
/// `i32` multi-monitor coordinates.
pub fn should_show_autohide_bar(
    cursor_y: i32,
    mon_top: i32,
    reveal_band_px: i32,
    bar_bottom_px: i32,
    currently_shown: bool,
    popup_open_on_mon: bool,
) -> bool {
    if popup_open_on_mon {
        return true;
    }
    let band = reveal_band_px.max(1);
    if currently_shown {
        let bottom = bar_bottom_px.max(mon_top.saturating_add(band));
        cursor_y >= mon_top && cursor_y <= bottom
    } else {
        cursor_y >= mon_top && cursor_y <= mon_top.saturating_add(band)
    }
}

/// Monitor-aware auto-hide decision verifying that `cursor` lies inside `mon` and scaling
/// reveal/hide hysteresis thresholds by `mon.dpi`.
pub fn should_show_autohide_bar_for_monitor(
    cursor: Option<(i32, i32)>,
    mon: &crate::ui::MonitorInfo,
    bar_height: i32,
    bar_offset_y: i32,
    currently_shown: bool,
    popup_open_on_mon: bool,
) -> bool {
    should_show_autohide_bar_for_monitor_edge(
        cursor,
        mon,
        bar_height,
        bar_offset_y,
        currently_shown,
        popup_open_on_mon,
        false,
    )
}

/// Edge-aware auto-hide decision for either top (`bar_bottom == false`) or bottom bars.
pub fn should_show_autohide_bar_for_monitor_edge(
    cursor: Option<(i32, i32)>,
    mon: &crate::ui::MonitorInfo,
    bar_height: i32,
    bar_offset_y: i32,
    currently_shown: bool,
    popup_open_on_mon: bool,
    bar_bottom: bool,
) -> bool {
    if popup_open_on_mon {
        return true;
    }
    let Some((cx, cy)) = cursor else {
        return false;
    };
    if cx < mon.left || cx >= mon.right || cy < mon.top || cy >= mon.bottom {
        return false;
    }
    let reveal_band_px = crate::surface::scale_px(4, mon.dpi).max(2);
    let hide_margin_px = crate::surface::scale_px(10, mon.dpi);
    if bar_bottom {
        if currently_shown {
            let bar_top_px = mon
                .bottom
                .saturating_sub(crate::surface::scale_px(bar_offset_y + bar_height, mon.dpi))
                .saturating_sub(hide_margin_px)
                .min(mon.bottom.saturating_sub(reveal_band_px));
            cy >= bar_top_px && cy <= mon.bottom
        } else {
            cy >= mon.bottom.saturating_sub(reveal_band_px) && cy <= mon.bottom
        }
    } else {
        let bar_bottom_px = mon
            .top
            .saturating_add(crate::surface::scale_px(bar_offset_y + bar_height, mon.dpi))
            .saturating_add(hide_margin_px);
        should_show_autohide_bar(
            cy,
            mon.top,
            reveal_band_px,
            bar_bottom_px,
            currently_shown,
            false,
        )
    }
}

/// Computes `(present_offset_y, alpha)` for smoothly sliding an auto-hidden bar in/out.
/// At `progress == 1.0`, returns `(0, 255)`; at `progress == 0.0`, slides above the top edge
/// with `alpha == 0`.
pub fn autohide_present_params(
    bar_height: i32,
    bar_offset_y: i32,
    scale: f32,
    progress: f32,
) -> (i32, u8) {
    autohide_present_params_for_edge(bar_height, bar_offset_y, scale, progress, false)
}

/// Edge-aware slide transform for auto-hidden bars (slides up at top, down at bottom).
pub fn autohide_present_params_for_edge(
    bar_height: i32,
    bar_offset_y: i32,
    scale: f32,
    progress: f32,
    bar_bottom: bool,
) -> (i32, u8) {
    let p = progress.clamp(0.0, 1.0);
    let eased = 1.0 - (1.0 - p).powi(3);
    let slide_px = ((bar_offset_y + bar_height).max(1) as f32 * scale.max(0.5)).round();
    let mag = ((1.0 - eased) * slide_px).round() as i32;
    let offset_y = if bar_bottom { mag } else { -mag };
    let alpha = (eased * 255.0).round().clamp(0.0, 255.0) as u8;
    (offset_y, alpha)
}

/// Computes the physical screen rect `[left, top, right, bottom]` occupied by the bar strip.
pub fn monitor_bar_strip_rect(
    mon: &crate::ui::MonitorInfo,
    bar_height: i32,
    bar_offset_y: i32,
    bar_bottom: bool,
) -> [i32; 4] {
    let band_px = crate::surface::scale_px((bar_height + bar_offset_y).max(1), mon.dpi);
    if bar_bottom {
        [
            mon.left,
            mon.bottom.saturating_sub(band_px),
            mon.right,
            mon.bottom,
        ]
    } else {
        [
            mon.left,
            mon.top,
            mon.right,
            mon.top.saturating_add(band_px),
        ]
    }
}

/// Returns `true` when two `[left, top, right, bottom]` rects share positive overlap area.
pub const fn rects_intersect(a: [i32; 4], b: [i32; 4]) -> bool {
    a[0] < b[2] && a[2] > b[0] && a[1] < b[3] && a[3] > b[1]
}

/// Returns `true` if any window rect overlaps `bar_rect`.
pub fn any_window_overlaps_bar(bar_rect: [i32; 4], window_rects: &[[i32; 4]]) -> bool {
    window_rects.iter().any(|&wr| rects_intersect(bar_rect, wr))
}

/// Enumerates visible, non-minimized, non-cloaked top-level app window rects (excluding FrostBar and shell chrome).
pub fn collect_visible_window_rects() -> Vec<[i32; 4]> {
    use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows::Win32::Graphics::Dwm::{
        DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS,
    };
    use windows::Win32::System::Threading::GetCurrentProcessId;
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetClassNameW, GetWindowRect, GetWindowThreadProcessId, IsIconic,
        IsWindowVisible,
    };

    struct Ctx {
        own_pid: u32,
        out: Vec<[i32; 4]>,
    }

    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == 0 || pid == ctx.own_pid {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            (&mut cloaked as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        if cloaked != 0 {
            return BOOL(1);
        }
        let mut cls_buf = [0u16; 64];
        let cls_len = GetClassNameW(hwnd, &mut cls_buf);
        if cls_len > 0 {
            let cls = String::from_utf16_lossy(&cls_buf[..cls_len as usize]);
            if matches!(
                cls.as_str(),
                "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
            ) {
                return BOOL(1);
            }
        }
        let mut rc = RECT::default();
        let ok = DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&mut rc as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
            || GetWindowRect(hwnd, &mut rc).is_ok();
        if ok && rc.right - rc.left > 1 && rc.bottom - rc.top > 1 {
            ctx.out.push([rc.left, rc.top, rc.right, rc.bottom]);
        }
        BOOL(1)
    }

    let mut ctx = Ctx {
        own_pid: unsafe { GetCurrentProcessId() },
        out: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.out
}

pub fn render(ctx: &D2DContext, state: &AppState, bw: &mut BarWindow) {
    let th = theme::active();
    let lang = state.lang();
    let s = strings(lang);
    let w = bw.surface.width as f32;
    let (bar_height, bar_offset_y) = state.bar_metrics();
    let cfg = state.config_snapshot();
    let bar_bottom = cfg.bar_is_bottom();
    let h = bar_height as f32;
    let bar_x = bw.monitor.left;
    let bar_y = bar_edge_y(&bw.monitor, bar_height, bar_offset_y, bar_bottom);
    let prev_hits = std::mem::take(&mut bw.hits);
    bw.tray_scroll_rect = None;
    bw.ws_scroll_rect = None;
    bw.win_scroll_rect = None;
    bw.vol_scroll_rect = None;
    bw.viz_rect = None;

    let hover = bw.hover_pt;

    // Snapshot state briefly so we never hold locks during Direct2D drawing
    let wm = state.wm.read().ok().map(|g| g.clone()).unwrap_or_default();
    let sys = state
        .sysinfo
        .read()
        .ok()
        .map(|s| s.clone())
        .unwrap_or_default();
    let (audio_def, audio_sessions, mic_muted) = state
        .audio
        .read()
        .ok()
        .map(|a| {
            (
                a.default_playback().cloned(),
                a.sessions.clone(),
                a.default_recording().is_some_and(|d| d.is_muted),
            )
        })
        .unwrap_or_default();
    let media = state
        .media
        .read()
        .ok()
        .map(|m| m.clone())
        .unwrap_or_default();
    let (bt_on, caffeine_on, bt_devices) = state
        .control
        .read()
        .ok()
        .map(|c| (c.bluetooth, c.caffeine, c.bt_devices.clone()))
        .unwrap_or((None, false, Vec::new()));
    let tray_items = state
        .tray
        .read()
        .ok()
        .map(|t| t.clone())
        .unwrap_or_default();
    let viz_bars = state.get_viz_bars();

    // Prune unused tray & app icon bitmaps (keep icons for all live windows across workspaces)
    let valid_keys: Vec<&str> = tray_items.iter().map(|t| t.id_key.as_str()).collect();
    bw.prune_tray_bmps(&valid_keys);
    let live_hwnds: Vec<isize> = wm
        .monitors
        .iter()
        .flat_map(|m| &m.workspaces)
        .flat_map(|ws| &ws.windows)
        .map(|w| w.handle)
        .collect();
    bw.prune_app_icon_bmps(&live_hwnds);
    let valid_pins: Vec<&str> = cfg.pinned_apps.iter().map(|p| p.command.as_str()).collect();
    bw.prune_pinned_icon_bmps(&valid_pins);

    // Pre-upload tray bitmaps
    let tray_bmps: Vec<_> = tray_items
        .iter()
        .map(|it| {
            bw.get_or_upload_tray_bmp(&it.id_key, it.image_hash, it.width, it.height, &it.bgra)
        })
        .collect();

    let gl_mon = wm
        .find_monitor_idx(&bw.monitor.device_name, bw.monitor.left, bw.monitor.top)
        .map(|idx| &wm.monitors[idx]);

    let st = local_systemtime();
    let date_str = format!(
        "{:02}:{:02} · {} {:02}/{:02}",
        st.wHour,
        st.wMinute,
        i18n::dow_short(lang, st.wDayOfWeek),
        st.wDay,
        st.wMonth
    );

    let pad_x = 10.0f32;
    let gap = 6.0f32;
    let reduce_motion = crate::surface::system_reduce_motion();
    let tray_count = tray_items.len();
    let mods = cfg.bar_modules;
    let show_ws_count = cfg.show_workspace_window_count;
    let show_app_icons = cfg.workspace_app_icons;
    let (pomodoro_label, pomodoro_running, pomodoro_break) = if cfg.pomodoro.enabled {
        state
            .pomodoro
            .read()
            .ok()
            .map(|p| {
                (
                    Some(p.display_label(cfg.pomodoro.work_mins)),
                    p.running,
                    p.phase == crate::core::state::PomodoroPhase::Break,
                )
            })
            .unwrap_or((None, false, false))
    } else {
        (None, false, false)
    };
    let custom_pill_label = if cfg.custom_pill.enabled {
        state.custom_pill_text.read().ok().and_then(|t| {
            let trimmed = t.trim();
            if trimmed.is_empty() {
                None
            } else if cfg.custom_pill.label.is_empty() {
                Some(trimmed.to_string())
            } else {
                Some(format!("{} {trimmed}", cfg.custom_pill.label))
            }
        })
    } else {
        None
    };

    let cm = measure::measure_center(
        ctx,
        bw,
        &media,
        &date_str,
        &mods,
        cfg.visualizer_enabled,
        pomodoro_label,
        custom_pill_label,
        w,
        h,
        pad_x,
        gap,
    );
    let rm = measure::measure_right(
        ctx,
        bw,
        s,
        &sys,
        &bt_devices,
        audio_def.as_ref(),
        mic_muted,
        tray_count,
        caffeine_on,
        &mods,
        th.liquid_glass,
        reduce_motion,
        cm.rect.right,
        w,
        h,
        pad_x,
        gap,
    );
    let lm = measure::measure_left(
        ctx,
        &wm,
        gl_mon,
        &mods,
        &cfg.pinned_apps,
        state.is_try_mode(),
        show_ws_count,
        show_app_icons,
        cm.rect.left,
        h,
        pad_x,
        gap,
    );

    let left_rect = lm.rect;
    let center_rect = cm.rect;
    let right_rect = rm.rect;
    bw.island_rects = [left_rect, center_rect, right_rect];
    let dock = if reduce_motion {
        bw.dock_hover.reset();
        DockHover::default()
    } else {
        bw.dock_hover
    };
    let extra_h = (bw.surface.height - bar_height).max(0) as f32;
    let pad_top = bw.bleed_top.clamp(0.0, extra_h);
    let pad_bottom = (extra_h - pad_top).max(0.0);
    let clip_top = -pad_top;
    let clip_bottom = h + pad_bottom;
    let v24_top = vband(h, 24.0).0;
    let max_lift = 2.2_f32.min((pad_top + v24_top - 1.32).max(0.0));
    let make_dock = |island_idx: usize| DockCtx {
        dock,
        island_idx,
        max_lift,
        clip_top,
        clip_bottom,
    };

    // ================= DRAW =================
    let bar_is_light = if th.liquid_glass {
        let edge_luma = theme::glass_backdrop().map_or(0.25, |b| {
            if bar_bottom {
                b.bottom_luma
            } else {
                b.top_luma
            }
        });
        let next = theme::resolve_surface_is_light(edge_luma, bw.last_glass_light);
        bw.last_glass_light = Some(next);
        next
    } else {
        bw.last_glass_light = None;
        false
    };
    theme::with_surface_tone(bar_is_light, || {
        let th = theme::active();
        if bw.app_icon_light != Some(th.is_light) {
            bw.app_icon_bmps.clear();
            bw.app_icon_light = Some(th.is_light);
        }
        let surf = &bw.surface;
        surf.set_glass_pointer(if th.liquid_glass {
            bw.glass_pointer.glass_pointer()
        } else {
            None
        });
        surf.set_glass_press(if th.liquid_glass && !reduce_motion {
            bw.press_pulse.sample(std::time::Instant::now())
        } else {
            bw.press_pulse.clear();
            None
        });
        surf.begin();
        if pad_top > 0.0 {
            surf.set_transform(Matrix3x2::translation(0.0, pad_top));
        }

        // Draw 3 floating islands (with subtle ambient under-shadow when hovered)
        let bar_r = theme::bar_radius(h);
        let scale = bw.monitor.scale();
        for (isl_idx, island) in [left_rect, center_rect, right_rect].into_iter().enumerate() {
            if island.right - island.left <= 0.5 {
                continue;
            }
            let isl_int = dock.island_intensity(isl_idx);
            if isl_int > 0.01 && pad_bottom >= 2.0 {
                let sh_outer = D2D_RECT_F {
                    left: island.left + 1.5,
                    top: island.top + 1.4 * isl_int,
                    right: island.right - 1.5,
                    bottom: island.bottom + 3.4 * isl_int,
                };
                let sh_inner = D2D_RECT_F {
                    left: island.left + 3.0,
                    top: island.top + 0.7 * isl_int,
                    right: island.right - 3.0,
                    bottom: island.bottom + 1.7 * isl_int,
                };
                surf.fill_rounded_rect(
                    sh_outer,
                    bar_r + 1.5,
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if th.is_light { 0.07 } else { 0.13 }) * isl_int,
                    },
                );
                surf.fill_rounded_rect(
                    sh_inner,
                    bar_r + 0.5,
                    D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: (if th.is_light { 0.09 } else { 0.16 }) * isl_int,
                    },
                );
            }
            let region = if th.liquid_glass {
                ScreenRegion::from_phys_rect(
                    bar_x + (island.left * scale).round() as i32,
                    bar_y + (island.top * scale).round() as i32,
                    bar_x + (island.right * scale).round() as i32,
                    bar_y + (island.bottom * scale).round() as i32,
                    bw.monitor.left,
                    bw.monitor.top,
                    bw.monitor.right,
                    bw.monitor.bottom,
                )
            } else {
                None
            };
            surf.draw_themed_panel(
                island,
                bar_r,
                th.bar_bg,
                th.bar_border,
                GlassKind::Bar,
                region,
            );
        }

        // Smooth liquid hover droplet gliding between controls inside the same island.
        let active_drag = bw.drag.as_ref().filter(|d| d.active);
        if th.liquid_glass && active_drag.is_none() {
            let hovered_hit = hover
                .and_then(|(hx, hy)| crate::ui::hit_test(&prev_hits, hx, hy))
                .filter(|hit| {
                    // Skip controls that already draw dedicated prominent/status glass capsules.
                    match hit.action {
                        crate::ui::HitAction::FocusWorkspace(ref name) => {
                            !gl_mon.is_some_and(|m| {
                                m.workspaces
                                    .iter()
                                    .any(|ws| ws.has_focus && ws.name == *name)
                            })
                        }
                        crate::ui::HitAction::PinnedBarApp {
                            hwnd: Some(hwnd), ..
                        }
                        | crate::ui::HitAction::ToggleBarWindow(hwnd) => !gl_mon.is_some_and(|m| {
                            m.workspaces.iter().any(|ws| {
                                ws.is_displayed
                                    && ws
                                        .windows
                                        .iter()
                                        .any(|w| w.handle == hwnd && w.has_focus && !w.is_minimized)
                            })
                        }),
                        crate::ui::HitAction::TogglePause
                        | crate::ui::HitAction::TryModeInfo
                        | crate::ui::HitAction::NetworkInfo
                        | crate::ui::HitAction::BatteryInfo
                        | crate::ui::HitAction::DisableBindingMode(_) => false,
                        _ => true,
                    }
                });
            if let Some(hit) = hovered_hit {
                let hr = hit.rect;
                let cx = (hr.left + hr.right) * 0.5;
                let island_id = if cx <= left_rect.right + 2.0 {
                    1
                } else if cx >= right_rect.left - 2.0 {
                    3
                } else {
                    2
                };
                if bw.hover_island != island_id {
                    bw.hover_droplet.clear();
                    bw.hover_island = island_id;
                }
                bw.hover_vband = (hr.top, hr.bottom);
                if reduce_motion {
                    bw.hover_droplet.snap_to(hr.left, hr.right - hr.left);
                } else {
                    bw.hover_droplet.set_target(hr.left, hr.right - hr.left);
                }
            } else {
                bw.hover_droplet.clear();
                bw.hover_island = 0;
            }
            if let Some(dr) = bw
                .hover_droplet
                .render_rect(bw.hover_vband.0, bw.hover_vband.1)
            {
                let isl_idx = (bw.hover_island as usize).saturating_sub(1).min(2);
                let clip_island = match bw.hover_island {
                    1 => left_rect,
                    2 => center_rect,
                    _ => right_rect,
                };
                surf.push_clip(D2D_RECT_F {
                    left: clip_island.left + 3.0,
                    top: clip_top,
                    right: clip_island.right - 3.0,
                    bottom: clip_bottom,
                });
                make_dock(isl_idx).lift(surf, dr, 12.0, true, || {
                    surf.draw_glass_control(dr, 12.0, GlassControlStyle::Hover);
                });
                surf.pop_clip();
            }
        } else {
            bw.hover_droplet.clear();
            bw.hover_island = 0;
        }

        // ---- LEFT ISLAND ----
        left::draw_left(left::LeftParams {
            ctx,
            surf,
            s,
            wm: &wm,
            gl_mon,
            mods: &mods,
            try_mode: state.is_try_mode(),
            show_ws_count,
            show_app_icons,
            left_rect,
            ws_widths: &lm.ws_widths,
            app_slots: &lm.app_slots,
            audio_sessions: &audio_sessions,
            visible_count: lm.visible_count,
            extra_count: lm.extra_count,
            reduce_motion,
            pad_x,
            gap,
            h,
            hover,
            drag: active_drag,
            dock: make_dock(0),
            app_icon_bmps: &mut bw.app_icon_bmps,
            pinned_icon_bmps: &mut bw.pinned_icon_bmps,
            hits: &mut bw.hits,
            ws_scroll_rect: &mut bw.ws_scroll_rect,
            win_scroll_rect: &mut bw.win_scroll_rect,
            ws_droplet: &mut bw.ws_droplet,
        });

        // ---- CENTER ISLAND ----
        center::draw_center(center::CenterParams {
            ctx,
            surf,
            s,
            media: &media,
            center_rect,
            show_clock: cm.show_clock,
            show_viz: cm.show_viz,
            date_str: &date_str,
            date_w: cm.date_w,
            viz_bars: &viz_bars,
            viz_w: cm.viz_w,
            has_media: cm.has_media,
            media_label: &cm.media_label,
            media_title_w: cm.media_title_w,
            media_full_w: cm.media_full_w,
            media_marquee_overflows: cm.media_marquee_overflows,
            media_marquee_px: bw.media_marquee_px,
            pomodoro_label: cm.pomodoro_label.as_deref(),
            pomodoro_w: cm.pomodoro_w,
            pomodoro_running,
            pomodoro_break,
            custom_pill_label: cm.custom_pill_label.as_deref(),
            custom_pill_w: cm.custom_pill_w,
            pad_x,
            gap,
            h,
            hover,
            dock: make_dock(1),
            hits: &mut bw.hits,
            viz_rect_out: &mut bw.viz_rect,
        });

        // ---- RIGHT ISLAND ----
        right::draw_right(
            bw,
            right::RightParams {
                ctx,
                lang,
                s,
                sys: &sys,
                audio_def: audio_def.as_ref(),
                mic_muted,
                bt_on,
                bt_devices: &bt_devices,
                caffeine_on,
                tray_items: &tray_items,
                tray_bmps: &tray_bmps,
                tray_count,
                tray_strip_w: rm.tray_strip_w,
                tray_gap_extra: rm.tray_gap_extra,
                show_tray: rm.show_tray,
                show_actions: rm.show_actions,
                status_w: rm.status_w,
                vol_text: &rm.vol_text,
                vol_w: rm.vol_w,
                net_w: rm.net_w,
                cpu_txt: &rm.cpu_txt,
                ram_txt: &rm.ram_txt,
                gpu_txt: &rm.gpu_txt,
                bt_bat_txt: &rm.bt_bat_txt,
                bat_txt: &rm.bat_txt,
                cpu_w: rm.cpu_w,
                ram_w: rm.ram_w,
                gpu_w: rm.gpu_w,
                bt_bat_w: rm.bt_bat_w,
                bat_w: rm.bat_w,
                right_rect,
                pad_x,
                gap,
                h,
                hover,
                dock: make_dock(2),
            },
        );

        bw.surface.set_transform(Matrix3x2::identity());
        let win_y = bar_window_y(&bw.monitor, bar_height, bar_offset_y, pad_top, bar_bottom);
        let _ = bw.surface.end_and_present(bw.hwnd, bar_x, win_y);
    });
}

/// Fast-path partial repaint for `DIRTY_VIZ`-only ticks: redraws only the 8 equalizer bars
/// inside their cached flat or Liquid Glass center-island background, skipping all text shaping,
/// RwLock clones, and left/right islands. Returns `false` when a full `render` is required.
pub fn render_viz_only(state: &AppState, bw: &mut BarWindow) -> bool {
    let th = theme::active();
    if bw.dock_hover.is_active()
        || bw.hover_pt.is_some()
        || bw.drag.is_some()
        || bw.ws_droplet.active
        || bw.tray_anim.active
        || bw.glass_pointer.active
        || bw.glass_pointer.glass_pointer().is_some()
        || bw.hover_droplet.active
        || bw.press_pulse.is_active()
    {
        return false;
    }
    if th.liquid_glass && bw.last_glass_light.is_none() {
        return false;
    }
    let Some(vr) = bw.viz_rect else {
        return false;
    };
    let center_rect = bw.island_rects[1];
    if th.liquid_glass && center_rect.right - center_rect.left <= 0.5 {
        return false;
    }
    let (bar_height, bar_offset_y) = state.bar_metrics();
    let bar_bottom = state.bar_is_bottom();
    let h = bar_height as f32;
    let extra_h = (bw.surface.height - bar_height).max(0) as f32;
    let pad_top = bw.bleed_top.clamp(0.0, extra_h);
    let bar_x = bw.monitor.left;
    let bar_y = bar_edge_y(&bw.monitor, bar_height, bar_offset_y, bar_bottom);
    let win_y = bar_window_y(&bw.monitor, bar_height, bar_offset_y, pad_top, bar_bottom);
    let viz_bars = state.get_viz_bars();
    let bar_is_light = bw.last_glass_light.unwrap_or(false);

    theme::with_surface_tone(bar_is_light, || {
        let th = theme::active();
        let surf = &bw.surface;
        surf.set_glass_pointer(None);
        surf.set_glass_press(None);
        surf.begin_partial();
        if pad_top > 0.0 {
            surf.set_transform(Matrix3x2::translation(0.0, pad_top));
        }
        let scale = bw.monitor.scale();
        let clip = D2D_RECT_F {
            left: (((vr.left - 1.0).max(0.0) * scale).floor() / scale).max(0.0),
            top: (vr.top * scale).floor() / scale,
            right: ((vr.right + 1.0) * scale).ceil() / scale,
            bottom: (vr.bottom * scale).ceil() / scale,
        };
        surf.push_clip(clip);
        surf.clear_clipped_transparent();
        if th.liquid_glass {
            let region = ScreenRegion::from_phys_rect(
                bar_x + (center_rect.left * scale).round() as i32,
                bar_y + (center_rect.top * scale).round() as i32,
                bar_x + (center_rect.right * scale).round() as i32,
                bar_y + (center_rect.bottom * scale).round() as i32,
                bw.monitor.left,
                bw.monitor.top,
                bw.monitor.right,
                bw.monitor.bottom,
            );
            surf.draw_themed_panel(
                center_rect,
                theme::bar_radius(h),
                th.bar_bg,
                th.bar_border,
                GlassKind::Bar,
                region,
            );
        } else {
            surf.fill_rect(clip, th.bar_bg);
        }
        center::draw_viz_bars(surf, &viz_bars, vr.left, h);
        surf.pop_clip();
        surf.set_transform(Matrix3x2::identity());
        let _ = surf.end_and_present(bw.hwnd, bar_x, win_y);
    });
    true
}

#[cfg(test)]
mod dodge_tests {
    use super::*;

    fn mon(left: i32, top: i32, right: i32, bottom: i32, dpi: f32) -> crate::ui::MonitorInfo {
        crate::ui::MonitorInfo {
            device_name: "DISPLAY1".into(),
            left,
            top,
            right,
            bottom,
            is_primary: true,
            dpi,
        }
    }

    #[test]
    fn strip_rect_and_overlap_handle_edges_dpi_and_signed_coords() {
        let m_top = mon(-1080, -1080, 840, 0, 120.0); // 125% scale: 38 * 1.25 = 48px
        let bar_top = monitor_bar_strip_rect(&m_top, 32, 6, false);
        assert_eq!(bar_top, [-1080, -1080, 840, -1032]);
        assert!(!any_window_overlaps_bar(bar_top, &[[-500, -1032, 0, -200]]));
        assert!(any_window_overlaps_bar(bar_top, &[[-500, -1040, 0, -200]]));
        // Window on another monitor does not overlap.
        assert!(!any_window_overlaps_bar(
            bar_top,
            &[[900, -1080, 1600, -500]]
        ));

        let m_bot = mon(0, 0, 1920, 1080, 96.0);
        let bar_bot = monitor_bar_strip_rect(&m_bot, 32, 6, true);
        assert_eq!(bar_bot, [0, 1042, 1920, 1080]);
        assert!(!any_window_overlaps_bar(bar_bot, &[[100, 100, 800, 1042]]));
        assert!(any_window_overlaps_bar(bar_bot, &[[100, 100, 800, 1050]]));
    }
}
