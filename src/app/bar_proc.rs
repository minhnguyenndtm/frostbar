use std::sync::atomic::Ordering;

use frostbar::surface::rect_contains;
use frostbar::ui::{bar, BarDragState, BarDropTarget, HitAction, MonitorInfo, UiShell};
use frostbar::wm::WmCommand;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, PostMessageW, MA_NOACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CLOSE,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_RBUTTONDOWN,
};

use super::{hi_i16, lo_i16, track_leave, wheel_delta, with_shell, WM_DPICHANGED, WM_MOUSELEAVE};

fn displayed_workspace_for_monitor(sh: &UiShell, mon: &MonitorInfo) -> Option<String> {
    sh.svc.state.wm.read().ok().and_then(|wm| {
        let m = wm
            .find_monitor_idx(&mon.device_name, mon.left, mon.top)
            .map(|i| &wm.monitors[i])?;
        m.workspaces
            .iter()
            .find(|w| w.is_displayed)
            .map(|w| w.name.clone())
    })
}

pub unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => {
            with_shell(|sh| {
                let ipc = sh.svc.state.ipc_hwnd.load(Ordering::Acquire);
                if ipc != 0 {
                    let _ = PostMessageW(HWND(ipc as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            });
            LRESULT(0)
        }
        WM_DPICHANGED => {
            with_shell(|sh| {
                sh.close_popup();
                sh.tooltip.hide();
                sh.hide_hover_preview();
                sh.rebuild_bars();
                sh.svc.wm.send_cmd(WmCommand::DisplayChanged);
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                let displayed_ws = if sh.bars[idx].drag.is_some() {
                    let mon = sh.bars[idx].monitor.clone();
                    displayed_workspace_for_monitor(sh, &mon)
                } else {
                    None
                };
                let (changed, dragging_active, tip_info, hover_win) = {
                    let bw = &mut sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let x = raw_x / scale;
                    let y = raw_y / scale - bw.bleed_top;
                    let prev = bw.hover_pt;
                    bw.hover_pt = Some((x, y));
                    let mut drag_changed = false;
                    let mut dragging_active = false;
                    if let Some(mut drag) = bw.drag.take() {
                        drag.current_pt = (x, y);
                        if !drag.active && bar::exceeded_drag_threshold(drag.start_pt, (x, y)) {
                            drag.active = true;
                            drag_changed = true;
                        }
                        if drag.active {
                            dragging_active = true;
                            let next_target = bar::resolve_bar_drop_target_for_drag(
                                &bw.hits,
                                x,
                                y,
                                drag.source_hwnd,
                                drag.source_pin_idx,
                                displayed_ws.as_deref(),
                            );
                            if next_target != drag.target {
                                drag.target = next_target;
                                drag_changed = true;
                            }
                        }
                        bw.drag = Some(drag);
                    }
                    if frostbar::core::theme::active().liquid_glass {
                        bw.glass_pointer.set_target(x, y);
                    }
                    if frostbar::surface::system_reduce_motion() {
                        bw.dock_hover.reset();
                    } else if let Some(isl_idx) = bw.island_rects.iter().position(|r| {
                        r.right > r.left
                            && x >= r.left - 2.0
                            && x <= r.right + 2.0
                            && y >= r.top - 4.0
                            && y <= r.bottom + 2.0
                    }) {
                        bw.dock_hover.set_target(isl_idx, x);
                    } else {
                        bw.dock_hover.clear_all();
                    }
                    let hover_changed = prev.is_none_or(|(px, py)| {
                        let a = UiShell::hit_test(&bw.hits, px, py).map(|h| h.rect);
                        let b = UiShell::hit_test(&bw.hits, x, y).map(|h| h.rect);
                        a.map(|r| (r.left, r.top, r.right, r.bottom))
                            != b.map(|r| (r.left, r.top, r.right, r.bottom))
                    });
                    let hovered_hit = (!dragging_active)
                        .then(|| UiShell::hit_test(&bw.hits, x, y))
                        .flatten();
                    let (bar_h, bar_off_y) = sh.svc.state.bar_metrics();
                    let bar_bottom = sh.svc.state.bar_is_bottom();
                    let anchor_y = if bar_bottom {
                        bar::bar_edge_y(&bw.monitor, bar_h, bar_off_y, true)
                            - (4.0 * scale).round() as i32
                    } else {
                        bw.monitor.top + (((bar_off_y + bar_h + 4) as f32) * scale).round() as i32
                    };
                    let bounds = (
                        bw.monitor.left,
                        bw.monitor.top,
                        bw.monitor.right,
                        bw.monitor.bottom,
                    );
                    let preview_enabled = sh.svc.state.config_snapshot().bar_hover_preview;
                    let hover_win = if preview_enabled {
                        hovered_hit.and_then(|h| {
                            let win_hwnd = match h.action {
                                HitAction::ToggleBarWindow(wh) => Some(wh),
                                HitAction::PinnedBarApp { hwnd: Some(wh), .. } => Some(wh),
                                _ => None,
                            }?;
                            let icon_cx = bw.monitor.left
                                + (((h.rect.left + h.rect.right) * 0.5) * scale).round() as i32;
                            Some((
                                win_hwnd,
                                icon_cx,
                                anchor_y,
                                bw.monitor.dpi,
                                bounds,
                                bar_bottom,
                            ))
                        })
                    } else {
                        None
                    };
                    let tip = if hover_win.is_some() {
                        None
                    } else {
                        hovered_hit.and_then(|h| {
                            // Refresh live network speed, battery time, and privacy apps without idle bar repaints.
                            let text = match h.action {
                                HitAction::NetworkInfo => {
                                    sh.svc.state.sysinfo.read().ok().map(|s| {
                                        frostbar::core::i18n::format_net_tooltip(
                                            sh.svc.state.lang(),
                                            s.net_kind,
                                            &s.net_ssid,
                                            s.wifi_signal,
                                            s.net_rx_bps,
                                            s.net_tx_bps,
                                        )
                                    })
                                }
                                HitAction::BatteryInfo => {
                                    sh.svc.state.sysinfo.read().ok().map(|s| {
                                        frostbar::core::i18n::format_battery_tooltip(
                                            sh.svc.state.lang(),
                                            s.battery_pct,
                                            s.is_charging,
                                            s.battery_secs_left,
                                        )
                                    })
                                }
                                HitAction::PrivacyMicInfo => {
                                    let mic_muted =
                                        sh.svc.state.audio.read().ok().is_some_and(|a| {
                                            a.default_recording().is_some_and(|d| d.is_muted)
                                        });
                                    sh.svc.state.sysinfo.read().ok().map(|s| {
                                        frostbar::core::i18n::format_mic_bar_tooltip(
                                            sh.svc.state.lang(),
                                            s.mic_in_use,
                                            mic_muted,
                                            &s.mic_apps,
                                        )
                                    })
                                }
                                HitAction::PrivacyCamInfo => {
                                    sh.svc.state.sysinfo.read().ok().map(|s| {
                                        frostbar::core::i18n::format_privacy_tooltip(
                                            sh.svc.state.lang(),
                                            true,
                                            &s.cam_apps,
                                        )
                                    })
                                }
                                _ => h.tooltip.clone(),
                            };
                            text.map(|t| {
                                let sx = bw.monitor.left + (h.rect.left * scale).round() as i32;
                                (t, sx, anchor_y, bw.monitor.dpi, bounds, bar_bottom)
                            })
                        })
                    };
                    (
                        hover_changed || drag_changed,
                        dragging_active,
                        tip,
                        hover_win,
                    )
                };
                if changed {
                    sh.render_bar_for_hwnd(hwnd);
                } else {
                    sh.ensure_anim_timer();
                }
                if !dragging_active && sh.popup.kind.is_none() {
                    if let Some((win_hwnd, icon_cx, sy, dpi, bounds, anchor_above)) = hover_win {
                        sh.tooltip.hide();
                        let meta = sh.svc.state.wm.read().ok().and_then(|wm| {
                            wm.monitors
                                .iter()
                                .flat_map(|m| &m.workspaces)
                                .flat_map(|ws| &ws.windows)
                                .find(|w| w.handle == win_hwnd)
                                .map(|w| (w.title.clone(), w.process_name.clone(), w.is_minimized))
                        });
                        if let Some((title, process_name, is_minimized)) = meta {
                            let lang = sh.svc.state.lang();
                            sh.hover_preview.show(
                                &sh.ctx,
                                &mut sh.thumb,
                                frostbar::ui::popups::hover_preview::HoverPreviewParams {
                                    hwnd: win_hwnd,
                                    title: &title,
                                    process_name: &process_name,
                                    is_minimized,
                                    lang,
                                    icon_center_x: icon_cx,
                                    anchor_y: sy,
                                    dpi,
                                    mon_bounds: bounds,
                                    anchor_above,
                                },
                            );
                        } else {
                            sh.hide_hover_preview();
                        }
                    } else {
                        sh.hide_hover_preview();
                        if let Some((text, sx, sy, dpi, bounds, anchor_above)) = tip_info {
                            sh.tooltip.show_in_bounds_anchored(
                                &sh.ctx,
                                &text,
                                sx,
                                sy,
                                dpi,
                                Some(bounds),
                                anchor_above,
                            );
                        } else {
                            sh.tooltip.hide();
                        }
                    }
                } else {
                    sh.hide_hover_preview();
                    sh.tooltip.hide();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_shell(|sh| {
                if let Some(bw) = sh.bars.iter_mut().find(|b| b.hwnd == hwnd) {
                    bw.hover_pt = None;
                    if frostbar::core::theme::active().liquid_glass {
                        bw.glass_pointer.clear_target();
                    }
                    bw.dock_hover.clear_all();
                }
                if sh.popup.kind.is_none() {
                    sh.tooltip.hide();
                }
                sh.hide_hover_preview();
                sh.render_bar_for_hwnd(hwnd);
                sh.tick_bar_autohide();
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            let is_right = msg == WM_RBUTTONDOWN;
            let is_middle = msg == WM_MBUTTONDOWN;
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                // Right- or middle-click during an active drag cancels the drag cleanly.
                if (is_right || is_middle) && sh.bars[idx].drag.is_some() {
                    let was_active = sh.bars[idx].drag.take().is_some_and(|d| d.active);
                    unsafe {
                        let _ = ReleaseCapture();
                    }
                    if was_active {
                        sh.render_bar_for_hwnd(hwnd);
                    }
                    sh.tick_bar_autohide();
                    return;
                }
                let (pt, hit_opt, mon) = {
                    let bw = &sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let x = raw_x / scale;
                    let y = raw_y / scale - bw.bleed_top;
                    let hit = UiShell::hit_test(&bw.hits, x, y).map(|h| (h.rect, h.action.clone()));
                    ((x, y), hit, bw.monitor.clone())
                };
                let Some((hit_rect, action)) = hit_opt else {
                    return;
                };
                sh.tooltip.hide();
                sh.hide_hover_preview();
                if !is_right
                    && !is_middle
                    && !matches!(
                        action,
                        HitAction::NetworkInfo | HitAction::BatteryInfo | HitAction::TryModeInfo
                    )
                    && frostbar::core::theme::active().liquid_glass
                    && !frostbar::surface::system_reduce_motion()
                {
                    sh.bars[idx].press_pulse.trigger(hit_rect);
                }
                if matches!(action, HitAction::ToggleTray) {
                    if !is_right && !is_middle {
                        let bw = &mut sh.bars[idx];
                        bw.tray_expanded = !bw.tray_expanded;
                        if !bw.tray_expanded {
                            bw.tray_scroll_x = 0.0;
                        }
                        sh.render_bar_for_hwnd(hwnd);
                    }
                    return;
                }
                if is_right || is_middle {
                    if matches!(action, HitAction::TrayClick(_)) {
                        sh.handle_action(action, Some(mon), is_right, is_middle);
                    } else if matches!(action, HitAction::PomodoroToggle) {
                        sh.handle_action(HitAction::PomodoroReset, Some(mon), is_right, is_middle);
                    } else if is_right {
                        match action {
                            HitAction::PinnedBarApp { pin_idx, .. } => {
                                sh.unpin_bar_app(pin_idx);
                            }
                            HitAction::ToggleBarWindow(win_hwnd) => {
                                sh.pin_window_to_bar(win_hwnd);
                            }
                            HitAction::PrivacyMicInfo => {
                                sh.handle_action(action, Some(mon), true, false);
                            }
                            _ => {}
                        }
                    } else if is_middle {
                        let new_win = sh
                            .svc
                            .state
                            .config_snapshot()
                            .bar_middle_click_is_new_window();
                        match action {
                            HitAction::PinnedBarApp { pin_idx, hwnd } => {
                                if new_win {
                                    sh.launch_pinned_app(pin_idx);
                                } else if let Some(win_hwnd) = hwnd {
                                    sh.handle_action(
                                        HitAction::CloseWindow(win_hwnd),
                                        Some(mon),
                                        false,
                                        true,
                                    );
                                }
                            }
                            HitAction::ToggleBarWindow(win_hwnd) => {
                                if new_win {
                                    sh.launch_new_window_for_hwnd(win_hwnd);
                                } else {
                                    sh.handle_action(
                                        HitAction::CloseWindow(win_hwnd),
                                        Some(mon),
                                        false,
                                        true,
                                    );
                                }
                            }
                            _ => {}
                        }
                    }
                    return;
                }
                match action {
                    HitAction::ToggleBarWindow(win_hwnd) => {
                        sh.bars[idx].drag = Some(BarDragState {
                            source_hwnd: win_hwnd,
                            source_pin_idx: None,
                            start_pt: pt,
                            current_pt: pt,
                            active: false,
                            target: None,
                        });
                        unsafe {
                            SetCapture(hwnd);
                        }
                        if sh.bars[idx].press_pulse.is_active() {
                            sh.render_bar_for_hwnd(hwnd);
                        }
                        return;
                    }
                    HitAction::PinnedBarApp {
                        pin_idx,
                        hwnd: win_opt,
                    } => {
                        sh.bars[idx].drag = Some(BarDragState {
                            source_hwnd: win_opt.unwrap_or(0),
                            source_pin_idx: Some(pin_idx),
                            start_pt: pt,
                            current_pt: pt,
                            active: false,
                            target: None,
                        });
                        unsafe {
                            SetCapture(hwnd);
                        }
                        if sh.bars[idx].press_pulse.is_active() {
                            sh.render_bar_for_hwnd(hwnd);
                        }
                        return;
                    }
                    _ => {}
                }
                if sh.bars[idx].press_pulse.is_active() {
                    sh.render_bar_for_hwnd(hwnd);
                }
                sh.handle_action(action, Some(mon), false, false);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                let Some(drag) = sh.bars[idx].drag.take() else {
                    return;
                };
                unsafe {
                    let _ = ReleaseCapture();
                }
                let mon = sh.bars[idx].monitor.clone();
                if !drag.active {
                    if let Some(pin_idx) = drag.source_pin_idx {
                        sh.handle_action(
                            HitAction::PinnedBarApp {
                                pin_idx,
                                hwnd: (drag.source_hwnd != 0).then_some(drag.source_hwnd),
                            },
                            Some(mon),
                            false,
                            false,
                        );
                    } else {
                        sh.handle_action(
                            HitAction::ToggleBarWindow(drag.source_hwnd),
                            Some(mon),
                            false,
                            false,
                        );
                    }
                    sh.tick_bar_autohide();
                    return;
                }
                let displayed_ws = displayed_workspace_for_monitor(sh, &mon);
                let target = {
                    let bw = &sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let x = raw_x / scale;
                    let y = raw_y / scale - bw.bleed_top;
                    bar::resolve_bar_drop_target_for_drag(
                        &bw.hits,
                        x,
                        y,
                        drag.source_hwnd,
                        drag.source_pin_idx,
                        displayed_ws.as_deref(),
                    )
                };
                sh.render_bar_for_hwnd(hwnd);
                match target {
                    Some(BarDropTarget::PinnedSlot(to)) => {
                        if let Some(from) = drag.source_pin_idx {
                            sh.reorder_pinned_app(from, to);
                        }
                    }
                    Some(BarDropTarget::Workspace(ws_name)) if drag.source_hwnd != 0 => {
                        sh.svc.wm.send_cmd(WmCommand::MoveWindowToWorkspace {
                            hwnd: drag.source_hwnd,
                            name: ws_name,
                            follow: false,
                        });
                    }
                    Some(BarDropTarget::Window(target_hwnd)) if drag.source_hwnd != 0 => {
                        sh.svc
                            .wm
                            .send_cmd(WmCommand::SwapWindows(drag.source_hwnd, target_hwnd));
                    }
                    _ => {}
                }
                sh.tick_bar_autohide();
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            let is_cancel = msg == WM_CANCELMODE;
            with_shell(|sh| {
                if let Some(idx) = sh.find_bar_idx(hwnd) {
                    if let Some(drag) = sh.bars[idx].drag.take() {
                        if is_cancel {
                            unsafe {
                                let _ = ReleaseCapture();
                            }
                        }
                        if drag.active {
                            sh.render_bar_for_hwnd(hwnd);
                        }
                        sh.tick_bar_autohide();
                    }
                }
            });
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEWHEEL => {
            let delta = wheel_delta(wp) as f32;
            let pt = POINT {
                x: lo_i16(lp) as i32,
                y: hi_i16(lp) as i32,
            };
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                let (lx, ly, tray_r, ws_r, win_r, vol_r, mon) = {
                    let bw = &sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let (bar_h, bar_off_y) = sh.svc.state.bar_metrics();
                    let bar_bottom = sh.svc.state.bar_is_bottom();
                    let bar_y = bar::bar_edge_y(&bw.monitor, bar_h, bar_off_y, bar_bottom);
                    (
                        (pt.x - bw.monitor.left) as f32 / scale,
                        (pt.y - bar_y) as f32 / scale,
                        bw.tray_scroll_rect,
                        bw.ws_scroll_rect,
                        bw.win_scroll_rect,
                        bw.vol_scroll_rect,
                        bw.monitor.clone(),
                    )
                };
                if tray_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    let bw = &mut sh.bars[idx];
                    bw.tray_scroll_x =
                        (bw.tray_scroll_x - delta * 0.45).clamp(0.0, bw.tray_max_scroll_x);
                    sh.render_bar_for_hwnd(hwnd);
                } else if ws_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    if delta > 0.0 {
                        sh.svc.wm.send("focus --prev-active-workspace");
                    } else {
                        sh.svc.wm.send("focus --next-active-workspace");
                    }
                } else if win_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    let target = sh.svc.state.wm.read().ok().and_then(|wm| {
                        let m = wm
                            .find_monitor_idx(&mon.device_name, mon.left, mon.top)
                            .map(|i| &wm.monitors[i])?;
                        let ws = m.workspaces.iter().find(|w| w.is_displayed)?;
                        let open: Vec<(isize, bool)> = ws
                            .windows
                            .iter()
                            .filter(|w| !w.is_minimized)
                            .map(|w| (w.handle, w.has_focus))
                            .collect();
                        if open.len() >= 2 {
                            let step: isize = if delta > 0.0 { -1 } else { 1 };
                            let cur = open.iter().position(|&(_, f)| f).unwrap_or(0) as isize;
                            let next = (cur + step).rem_euclid(open.len() as isize) as usize;
                            Some(open[next].0)
                        } else if open.len() == 1 && !open[0].1 {
                            Some(open[0].0)
                        } else {
                            None
                        }
                    });
                    if let Some(target_hwnd) = target {
                        sh.svc.wm.send_cmd(WmCommand::FocusContainerId(target_hwnd));
                    }
                } else if vol_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    let step: i32 = if delta > 0.0 { 5 } else { -5 };
                    let target = sh.svc.state.audio.read().ok().and_then(|a| {
                        a.default_playback()
                            .map(|d| (d.id.clone(), (d.volume as i32 + step).clamp(0, 100) as u8))
                    });
                    if let Some((id, next_vol)) = target {
                        sh.svc.audio.set_volume(id, next_vol);
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
