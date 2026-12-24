#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use frostbar::config::Config;
use frostbar::state::{
    AppState, DIRTY_AUDIO, DIRTY_BORDERS, DIRTY_GLAZEWM, DIRTY_MEDIA, DIRTY_SYSINFO,
    DIRTY_SYSSTATE, DIRTY_SYSTRAY, DIRTY_TOAST, DIRTY_VIZ, DIRTY_WALLPAPERS, WM_APP_DIRTY,
    WM_OPEN_PALETTE, WM_OPEN_WALLPAPERS, WM_RELOAD_CONFIG, WM_SWITCHER_CANCEL, WM_SWITCHER_COMMIT,
    WM_SWITCHER_STEP, WM_TOGGLE_DESKTOP,
};
use frostbar::surface::rect_contains;
use frostbar::ui::{HitAction, PopupKind, Services, UiShell};
use frostbar::wm::{WmCommand, WmSender};
use frostbar::{actions, audio, media, sysinfo, systray, taskbar, ui, visualizer, wallpapers, wm};
use windows::core::w;
use windows::Win32::Foundation::{
    GetLastError, ERROR_ALREADY_EXISTS, HGLOBAL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM,
};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK,
    VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, GetMessageW,
    KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassW, SetTimer,
    TranslateMessage, CREATESTRUCTW, IDC_ARROW, MSG, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLOSE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_TIMER, WNDCLASSW,
};

const WM_POWERBROADCAST: u32 = 0x0218;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_DPICHANGED: u32 = 0x02E0;
const CF_UNICODETEXT: u32 = 13;
const MAX_WP_QUERY_CHARS: usize = 120;

const TIMER_GUARD: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_BRIGHT: usize = 3;

thread_local! {
    static SHELL: RefCell<Option<UiShell>> = const { RefCell::new(None) };
    static LAST_MINUTE: RefCell<u16> = const { RefCell::new(99) };
    static CFG_POLL_TICK: RefCell<u8> = const { RefCell::new(0) };
    static LAST_CFG_MTIME: RefCell<Option<SystemTime>> = const { RefCell::new(None) };
}

/// Re-entrancy safe access to UiShell. Prevents RefCell double-borrow panics when
/// synchronous Win32 messages (e.g. WM_ACTIVATE during ShowWindow(SW_HIDE)) fire.
fn with_shell<R>(f: impl FnOnce(&mut UiShell) -> R) -> Option<R> {
    SHELL.with(|cell| {
        let mut borrow = cell.try_borrow_mut().ok()?;
        borrow.as_mut().map(f)
    })
}

fn lo_i16(lp: LPARAM) -> f32 {
    (lp.0 as i32 & 0xFFFF) as i16 as f32
}

fn hi_i16(lp: LPARAM) -> f32 {
    ((lp.0 as i32 >> 16) & 0xFFFF) as i16 as f32
}

fn wheel_delta(wp: WPARAM) -> i32 {
    ((wp.0 >> 16) & 0xFFFF) as i16 as i32
}

fn popup_scale(sh: &UiShell) -> f32 {
    sh.popup.monitor.as_ref().map(|m| m.scale()).unwrap_or(1.0)
}

fn decode_utf16_unit(high: &mut Option<u16>, unit: u32) -> Option<char> {
    if (0xD800..=0xDBFF).contains(&unit) {
        *high = Some(unit as u16);
        None
    } else if (0xDC00..=0xDFFF).contains(&unit) {
        high.take().and_then(|hi| {
            let code = 0x10000 + (((hi as u32 - 0xD800) << 10) | (unit - 0xDC00));
            char::from_u32(code)
        })
    } else {
        *high = None;
        char::from_u32(unit)
    }
}

fn append_sanitized_query(query: &mut String, text: &str) {
    let cur = query.chars().count();
    if cur >= MAX_WP_QUERY_CHARS {
        return;
    }
    for ch in text.chars() {
        if ch.is_control() {
            continue;
        }
        if query.chars().count() >= MAX_WP_QUERY_CHARS {
            break;
        }
        query.push(ch);
    }
}

struct ClipboardGuard;
impl Drop for ClipboardGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalLockGuard(HGLOBAL);
impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

fn read_clipboard_text(hwnd: HWND) -> Option<String> {
    unsafe {
        if OpenClipboard(hwnd).is_err() {
            return None;
        }
        let _cb = ClipboardGuard;
        let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
        let hglobal = HGLOBAL(handle.0);
        let ptr = GlobalLock(hglobal) as *const u16;
        if ptr.is_null() {
            return None;
        }
        let _lock = GlobalLockGuard(hglobal);
        let mut len = 0usize;
        while len < 512 && *ptr.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(ptr, len);
        Some(String::from_utf16_lossy(slice))
    }
}

fn handle_dirty(flags: usize) {
    with_shell(|sh| {
        if flags & DIRTY_BORDERS != 0 {
            sh.sync_borders();
        }
        let bar_flags = DIRTY_GLAZEWM
            | DIRTY_SYSINFO
            | DIRTY_AUDIO
            | DIRTY_MEDIA
            | DIRTY_SYSTRAY
            | DIRTY_SYSSTATE
            | DIRTY_VIZ;
        if flags & bar_flags != 0 {
            sh.render_all_bars();
        }
        if let Some(kind) = sh.popup.kind {
            let need_popup = match kind {
                PopupKind::Calendar => false,
                PopupKind::Control => (flags & (DIRTY_SYSSTATE | DIRTY_AUDIO | DIRTY_TOAST)) != 0,
                PopupKind::System => (flags & (DIRTY_SYSINFO | DIRTY_GLAZEWM)) != 0,
                PopupKind::Wallpapers => (flags & (DIRTY_WALLPAPERS | DIRTY_TOAST)) != 0,
                PopupKind::Palette => {
                    let dirty = (flags & (DIRTY_GLAZEWM | DIRTY_TOAST)) != 0;
                    if dirty {
                        sh.refresh_palette_entries();
                    }
                    dirty
                }
                PopupKind::Switcher => false,
                PopupKind::Media => (flags & DIRTY_MEDIA) != 0,
            };
            if need_popup {
                sh.render_popup();
            }
        }
    });
}

fn track_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    unsafe {
        let _ = TrackMouseEvent(&mut tme);
    }
}

unsafe extern "system" fn ipc_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_APP_DIRTY => {
            let flags = with_shell(|sh| sh.svc.state.take_dirty()).unwrap_or(0) | wp.0;
            if flags != 0 {
                handle_dirty(flags);
            }
            LRESULT(0)
        }
        WM_OPEN_WALLPAPERS => {
            with_shell(|sh| sh.open_wallpapers_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_PALETTE => {
            with_shell(|sh| sh.open_palette_on_focused_monitor());
            LRESULT(0)
        }
        WM_TOGGLE_DESKTOP => {
            with_shell(|sh| sh.svc.glaze.send_cmd(WmCommand::ToggleDesktop));
            LRESULT(0)
        }
        WM_SWITCHER_STEP => {
            let reverse = wp.0 != 0;
            with_shell(|sh| {
                if let Some(mon) = sh.focused_or_primary_monitor() {
                    sh.switcher_step(reverse, mon);
                }
            });
            LRESULT(0)
        }
        WM_SWITCHER_COMMIT => {
            with_shell(|sh| sh.switcher_commit());
            LRESULT(0)
        }
        WM_SWITCHER_CANCEL => {
            with_shell(|sh| sh.switcher_cancel());
            LRESULT(0)
        }
        WM_RELOAD_CONFIG => {
            let mtime = Config::config_mtime(&Config::config_path());
            LAST_CFG_MTIME.with(|m| *m.borrow_mut() = mtime);
            with_shell(|sh| sh.apply_config_reload());
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => {
            with_shell(|sh| {
                sh.close_popup();
                sh.rebuild_bars();
                sh.svc.glaze.send_cmd(WmCommand::DisplayChanged);
            });
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC => {
            with_shell(|sh| {
                sh.close_popup();
                sh.rebuild_bars();
                sh.svc.glaze.send_cmd(WmCommand::SystemResumed);
            });
            LRESULT(1)
        }
        WM_TIMER => match wp.0 {
            TIMER_GUARD => {
                let hide_tb = with_shell(|sh| sh.svc.state.hide_taskbar()).unwrap_or(false);
                if hide_tb {
                    taskbar::set_explorer_taskbar_visible(false);
                }
                LRESULT(0)
            }
            TIMER_CLOCK => {
                let should_poll_cfg = CFG_POLL_TICK.with(|c| {
                    let mut b = c.borrow_mut();
                    *b = b.wrapping_add(1);
                    (*b).is_multiple_of(2)
                });
                let cfg_changed = if should_poll_cfg {
                    let mtime = Config::config_mtime(&Config::config_path());
                    LAST_CFG_MTIME.with(|m| {
                        let mut prev = m.borrow_mut();
                        if mtime.is_some() && *prev != mtime {
                            *prev = mtime;
                            true
                        } else {
                            false
                        }
                    })
                } else {
                    false
                };
                let st = ui::local_systemtime();
                let minute_changed = LAST_MINUTE.with(|m| {
                    let mut b = m.borrow_mut();
                    if *b != st.wMinute {
                        *b = st.wMinute;
                        true
                    } else {
                        false
                    }
                });
                with_shell(|sh| {
                    if cfg_changed {
                        sh.apply_config_reload();
                    }
                    if minute_changed {
                        sh.render_all_bars();
                    }
                    if sh.popup.kind == Some(PopupKind::Calendar) {
                        sh.render_popup();
                    }
                    // Expire Control confirmation / toast cleanly
                    if sh.popup.kind == Some(PopupKind::Control) {
                        let expired_conf = sh
                            .popup
                            .confirm_power
                            .is_some_and(|(_, at)| at.elapsed().as_secs() >= 4);
                        let expired_toast = sh.svc.state.toast.read().ok().is_some_and(|t| {
                            t.as_ref().is_some_and(|m| Instant::now() >= m.expires_at)
                        });
                        if expired_toast {
                            if let Ok(mut t) = sh.svc.state.toast.write() {
                                *t = None;
                            }
                        }
                        if expired_conf || expired_toast {
                            sh.render_popup();
                        }
                    } else if sh.popup.kind == Some(PopupKind::Wallpapers) {
                        let expired_toast = sh.svc.state.toast.read().ok().is_some_and(|t| {
                            t.as_ref().is_some_and(|m| Instant::now() >= m.expires_at)
                        });
                        if expired_toast {
                            if let Ok(mut t) = sh.svc.state.toast.write() {
                                *t = None;
                            }
                            sh.render_popup();
                        }
                    }
                });
                LRESULT(0)
            }
            TIMER_BRIGHT => {
                with_shell(|sh| {
                    sh.flush_pending_brightness(false);
                    sh.tick_media_marquee();
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_CLOSE | WM_ENDSESSION => {
            taskbar::restore_on_exit();
            let _ = KillTimer(hwnd, TIMER_GUARD);
            let _ = KillTimer(hwnd, TIMER_CLOCK);
            let _ = KillTimer(hwnd, TIMER_BRIGHT);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            taskbar::restore_on_exit();
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

unsafe extern "system" fn bar_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_DPICHANGED => {
            with_shell(|sh| {
                sh.close_popup();
                sh.rebuild_bars();
                sh.svc.glaze.send_cmd(WmCommand::DisplayChanged);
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
                let (changed, tip_info) = {
                    let bw = &mut sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let x = raw_x / scale;
                    let y = raw_y / scale;
                    let prev = bw.hover_pt;
                    bw.hover_pt = Some((x, y));
                    let changed = prev.is_none_or(|(px, py)| {
                        let a = UiShell::hit_test(&bw.hits, px, py).map(|h| h.rect);
                        let b = UiShell::hit_test(&bw.hits, x, y).map(|h| h.rect);
                        a.map(|r| (r.left, r.top, r.right, r.bottom))
                            != b.map(|r| (r.left, r.top, r.right, r.bottom))
                    });
                    let tip = UiShell::hit_test(&bw.hits, x, y).and_then(|h| {
                        h.tooltip.clone().map(|t| {
                            let sx = bw.monitor.left + (h.rect.left * scale).round() as i32;
                            let (bar_h, bar_off_y) = sh.svc.state.bar_metrics();
                            let sy = bw.monitor.top
                                + (((bar_off_y + bar_h + 4) as f32) * scale).round() as i32;
                            (
                                t,
                                sx,
                                sy,
                                bw.monitor.dpi,
                                (
                                    bw.monitor.left,
                                    bw.monitor.top,
                                    bw.monitor.right,
                                    bw.monitor.bottom,
                                ),
                            )
                        })
                    });
                    (changed, tip)
                };
                if changed {
                    sh.render_bar_for_hwnd(hwnd);
                }
                if sh.popup.kind.is_none() {
                    if let Some((text, sx, sy, dpi, bounds)) = tip_info {
                        sh.tooltip
                            .show_in_bounds(&sh.ctx, &text, sx, sy, dpi, Some(bounds));
                    } else {
                        sh.tooltip.hide();
                    }
                } else {
                    sh.tooltip.hide();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_shell(|sh| {
                if let Some(bw) = sh.bars.iter_mut().find(|b| b.hwnd == hwnd) {
                    bw.hover_pt = None;
                }
                sh.tooltip.hide();
                sh.render_bar_for_hwnd(hwnd);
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
                let (action_opt, mon) = {
                    let bw = &sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let x = raw_x / scale;
                    let y = raw_y / scale;
                    let act = UiShell::hit_test(&bw.hits, x, y).map(|h| h.action.clone());
                    (act, bw.monitor.clone())
                };
                let Some(action) = action_opt else { return };
                sh.tooltip.hide();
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
                    }
                    return;
                }
                sh.handle_action(action, Some(mon), false, false);
            });
            LRESULT(0)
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
                let (lx, ly, tray_r, ws_r, vol_r) = {
                    let bw = &sh.bars[idx];
                    let scale = bw.monitor.scale();
                    let (_, bar_off_y) = sh.svc.state.bar_metrics();
                    let bar_y = bw.monitor.top + ((bar_off_y as f32) * scale).round() as i32;
                    (
                        (pt.x - bw.monitor.left) as f32 / scale,
                        (pt.y - bar_y) as f32 / scale,
                        bw.tray_scroll_rect,
                        bw.ws_scroll_rect,
                        bw.vol_scroll_rect,
                    )
                };
                if tray_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    let bw = &mut sh.bars[idx];
                    bw.tray_scroll_x =
                        (bw.tray_scroll_x - delta * 0.45).clamp(0.0, bw.tray_max_scroll_x);
                    sh.render_bar_for_hwnd(hwnd);
                } else if ws_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    if delta > 0.0 {
                        sh.svc.glaze.send("focus --prev-active-workspace");
                    } else {
                        sh.svc.glaze.send("focus --next-active-workspace");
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

unsafe extern "system" fn popup_wnd_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (wp.0 as u16) == WA_INACTIVE as u16 {
                with_shell(|sh| {
                    if sh.popup.kind.is_some() && sh.popup.opened_at.elapsed().as_millis() >= 220 {
                        sh.close_popup();
                    }
                });
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            with_shell(|sh| {
                let scale = popup_scale(sh);
                let x = raw_x / scale;
                let y = raw_y / scale;
                if sh.popup.dragging_slider.is_some() {
                    sh.update_slider_at(x);
                    return;
                }
                let prev = sh.popup.hover_pt;
                sh.popup.hover_pt = Some((x, y));
                let changed = prev.is_none_or(|(px, py)| {
                    let a = UiShell::hit_test(&sh.popup.hits, px, py).map(|h| h.rect);
                    let b = UiShell::hit_test(&sh.popup.hits, x, y).map(|h| h.rect);
                    a.map(|r| (r.left, r.top, r.right, r.bottom))
                        != b.map(|r| (r.left, r.top, r.right, r.bottom))
                });
                if changed {
                    sh.render_popup();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_shell(|sh| {
                sh.popup.hover_pt = None;
                sh.render_popup();
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            with_shell(|sh| {
                let scale = popup_scale(sh);
                let x = raw_x / scale;
                let y = raw_y / scale;
                let hit = UiShell::hit_test(&sh.popup.hits, x, y).map(|h| h.action.clone());
                let Some(action) = hit else {
                    if sh.popup.wp_search_focused {
                        sh.popup.wp_search_focused = false;
                        sh.render_popup();
                    }
                    return;
                };
                if let HitAction::Slider(_, _) = action {
                    SetCapture(hwnd);
                    sh.handle_action(action, None, false, false);
                    sh.update_slider_at(x);
                    return;
                }
                if !matches!(action, HitAction::WpFocusSearch) && sh.popup.wp_search_focused {
                    sh.popup.wp_search_focused = false;
                }
                sh.handle_action(action, None, false, false);
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            with_shell(|sh| {
                if sh.popup.dragging_slider.take().is_some() {
                    let _ = ReleaseCapture();
                    sh.flush_pending_brightness(true);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = wheel_delta(wp) as f32;
            let pt = POINT {
                x: lo_i16(lp) as i32,
                y: hi_i16(lp) as i32,
            };
            with_shell(|sh| {
                let kind = sh.popup.kind;
                let scale = popup_scale(sh);
                match kind {
                    Some(PopupKind::System) => {
                        sh.popup.sys_scroll_y = (sh.popup.sys_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.sys_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Wallpapers) => {
                        let lx = (pt.x - sh.last_pos.0) as f32 / scale;
                        let ly = (pt.y - sh.last_pos.1) as f32 / scale;
                        if sh
                            .popup
                            .wp_folder_strip_rect
                            .is_some_and(|r: D2D_RECT_F| rect_contains(r, lx, ly))
                        {
                            sh.popup.wp_folder_scroll_x = (sh.popup.wp_folder_scroll_x
                                - delta * 0.5)
                                .clamp(0.0, sh.popup.wp_folder_max_scroll_x);
                        } else {
                            sh.popup.wp_scroll_y = (sh.popup.wp_scroll_y - delta * 0.6)
                                .clamp(0.0, sh.popup.wp_max_scroll_y);
                        }
                        sh.render_popup();
                    }
                    Some(PopupKind::Palette) => {
                        let max_scroll = sh
                            .popup
                            .palette_entries
                            .len()
                            .saturating_sub(ui::popup_palette::VISIBLE_ROWS);
                        let step: isize = if delta > 0.0 { -1 } else { 1 };
                        sh.popup.palette_scroll = (sh.popup.palette_scroll as isize + step)
                            .clamp(0, max_scroll as isize)
                            as usize;
                        sh.render_popup();
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
            with_shell(|sh| {
                if vk == VK_ESCAPE.0 {
                    sh.close_popup();
                } else if sh.popup.kind == Some(PopupKind::Wallpapers) && sh.popup.wp_search_focused
                {
                    if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            append_sanitized_query(&mut sh.popup.wp_query, &text);
                            sh.popup.wp_limit = 24;
                            sh.popup.wp_scroll_y = 0.0;
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 && ctrl_down {
                        sh.popup.wp_query.clear();
                        sh.popup.wp_limit = 24;
                        sh.popup.wp_scroll_y = 0.0;
                        sh.render_popup();
                    } else if vk == VK_BACK.0 {
                        sh.popup.wp_query.pop();
                        sh.popup.wp_limit = 24;
                        sh.popup.wp_scroll_y = 0.0;
                        sh.render_popup();
                    } else if vk == VK_RETURN.0 {
                        sh.popup.wp_search_focused = false;
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Palette) {
                    if vk == VK_UP.0 || (vk == b'P' as u16 && ctrl_down) {
                        let len = sh.popup.palette_entries.len();
                        if len > 0 {
                            sh.popup.palette_selected = if sh.popup.palette_selected == 0 {
                                len - 1
                            } else {
                                sh.popup.palette_selected - 1
                            };
                            sh.popup.palette_scroll = ui::popup_palette::clamp_palette_scroll(
                                sh.popup.palette_selected,
                                sh.popup.palette_scroll,
                                len,
                                ui::popup_palette::VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_DOWN.0 || (vk == b'N' as u16 && ctrl_down) {
                        let len = sh.popup.palette_entries.len();
                        if len > 0 {
                            sh.popup.palette_selected = (sh.popup.palette_selected + 1) % len;
                            sh.popup.palette_scroll = ui::popup_palette::clamp_palette_scroll(
                                sh.popup.palette_selected,
                                sh.popup.palette_scroll,
                                len,
                                ui::popup_palette::VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_RETURN.0 {
                        sh.run_palette_entry(sh.popup.palette_selected);
                    } else if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            sh.popup.palette_high_surrogate = None;
                            append_sanitized_query(&mut sh.popup.palette_query, &text);
                            sh.popup.palette_selected = 0;
                            sh.popup.palette_scroll = 0;
                            sh.refresh_palette_entries();
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.palette_high_surrogate = None;
                        let changed = if ctrl_down {
                            if sh.popup.palette_query.is_empty() {
                                false
                            } else {
                                sh.popup.palette_query.clear();
                                true
                            }
                        } else {
                            sh.popup.palette_query.pop().is_some()
                        };
                        if changed {
                            sh.popup.palette_selected = 0;
                            sh.popup.palette_scroll = 0;
                            sh.refresh_palette_entries();
                            sh.render_popup();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            with_shell(|sh| {
                if sh.popup.kind == Some(PopupKind::Wallpapers) && sh.popup.wp_search_focused {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.wp_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.wp_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.wp_query.push(ch);
                            sh.popup.wp_limit = 24;
                            sh.popup.wp_scroll_y = 0.0;
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Palette) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.palette_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.palette_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.palette_query.push(ch);
                            sh.popup.palette_selected = 0;
                            sh.popup.palette_scroll = 0;
                            sh.refresh_palette_entries();
                            sh.render_popup();
                        }
                    }
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn register_classes(hinstance: HINSTANCE) {
    unsafe {
        let classes: [(
            _,
            unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
        ); 3] = [
            (w!("FrostBarIpc"), ipc_wnd_proc),
            (w!("FrostBar"), bar_wnd_proc),
            (w!("FrostBarPopup"), popup_wnd_proc),
        ];
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        for (name, proc_fn) in classes {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_fn),
                hInstance: hinstance,
                hCursor: cursor,
                lpszClassName: name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        }
    }
}

fn main() {
    // Enable Per-Monitor DPI v2 without requiring windres/build.rs on GNU toolchains.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        let msg = format!("frostbar {}", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(std::env::temp_dir().join("frostbar-version.txt"), &msg);
        return;
    }

    if args.iter().any(|a| a == "--restore-windows") {
        wm::win32::restore_all_windows();
        return;
    }

    if args.iter().any(|a| a == "--toggle-desktop") {
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("FrostBarIpc"), None) {
                if !hwnd.0.is_null() {
                    let _ = PostMessageW(hwnd, WM_TOGGLE_DESKTOP, WPARAM(0), LPARAM(0));
                }
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--open-wallpapers") {
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("FrostBarIpc"), None) {
                if !hwnd.0.is_null() {
                    let _ = PostMessageW(hwnd, WM_OPEN_WALLPAPERS, WPARAM(0), LPARAM(0));
                }
            }
        }
        return;
    }
    if args.iter().any(|a| a == "--open-palette") {
        unsafe {
            if let Ok(hwnd) = FindWindowW(w!("FrostBarIpc"), None) {
                if !hwnd.0.is_null() {
                    let _ = PostMessageW(hwnd, WM_OPEN_PALETTE, WPARAM(0), LPARAM(0));
                }
            }
        }
        return;
    }

    // Single instance guard
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\FrostBar_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
    register_classes(hinstance);

    let config = Config::load();
    let hide_taskbar = config.hide_taskbar;
    let viz_enabled = config.visualizer_enabled;
    let state = Arc::new(AppState::new(config));

    let ipc_hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            w!("FrostBarIpc"),
            w!("FrostBarIpc"),
            Default::default(),
            0,
            0,
            0,
            0,
            HWND::default(),
            None,
            hinstance,
            None,
        )
        .expect("create IPC window")
    };
    state.set_ipc_hwnd(ipc_hwnd);

    // Hide Explorer taskbar safely (strictly explorer.exe)
    if hide_taskbar {
        taskbar::set_explorer_taskbar_autohide(true);
        taskbar::set_explorer_taskbar_visible(false);
    }

    // Start background providers
    let glaze = WmSender::spawn(state.clone());
    sysinfo::spawn(state.clone());
    let audio = audio::spawn(state.clone());
    if viz_enabled {
        visualizer::spawn(state.clone());
    }
    let media = media::spawn(state.clone());
    let actions = actions::spawn(state.clone());
    let tray = systray::spawn(state.clone());
    let wallpapers = wallpapers::WallpaperManager::new(state.clone());

    let svc = Services {
        state: state.clone(),
        glaze,
        audio,
        media,
        actions,
        tray,
        wallpapers,
    };

    let shell = UiShell::new(hinstance, svc).expect("create UI shell");
    SHELL.with(|cell| *cell.borrow_mut() = Some(shell));
    let init_mtime = Config::config_mtime(&Config::config_path());
    LAST_CFG_MTIME.with(|m| *m.borrow_mut() = init_mtime);

    unsafe {
        let _ = SetTimer(ipc_hwnd, TIMER_GUARD, 500, None);
        let _ = SetTimer(ipc_hwnd, TIMER_CLOCK, 1000, None);
        let _ = SetTimer(ipc_hwnd, TIMER_BRIGHT, 80, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, HWND::default(), 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    SHELL.with(|cell| {
        if let Ok(mut b) = cell.try_borrow_mut() {
            if let Some(mut sh) = b.take() {
                sh.svc.glaze.shutdown();
                sh.shutdown();
            }
        }
    });
    wm::win32::unhide_all_tracked();
    unsafe {
        let _ = DestroyWindow(ipc_hwnd);
    }

    if state.hide_taskbar() {
        taskbar::restore_on_exit();
    }
    let _ = CREATESTRUCTW::default();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_utf16_ascii_and_vietnamese_bmp() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, b'A' as u32), Some('A'));
        assert_eq!(decode_utf16_unit(&mut high, 0x1EC7), Some('ệ'));
        assert_eq!(decode_utf16_unit(&mut high, 0x1EBB), Some('ẻ'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_valid_surrogate_pair() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xD83D), None);
        assert_eq!(high, Some(0xD83D));
        assert_eq!(decode_utf16_unit(&mut high, 0xDE00), Some('😀'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_orphan_high_followed_by_bmp() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xD800), None);
        assert_eq!(high, Some(0xD800));
        assert_eq!(decode_utf16_unit(&mut high, 0x0041), Some('A'));
        assert_eq!(high, None);
    }

    #[test]
    fn decode_utf16_orphan_low_surrogate() {
        let mut high = None;
        assert_eq!(decode_utf16_unit(&mut high, 0xDC00), None);
        assert_eq!(high, None);
        assert_eq!(decode_utf16_unit(&mut high, 0xDFFF), None);
        assert_eq!(high, None);
    }

    #[test]
    fn append_sanitized_query_strips_control_chars_and_keeps_unicode() {
        let mut query = String::new();
        append_sanitized_query(&mut query, "a\r\nb\tc\0d ệ😀");
        assert_eq!(query, "abcd ệ😀");
    }

    #[test]
    fn append_sanitized_query_respects_length_cap() {
        let mut query = String::new();
        append_sanitized_query(&mut query, &"x".repeat(200));
        assert_eq!(query.chars().count(), MAX_WP_QUERY_CHARS);

        let mut full = "y".repeat(MAX_WP_QUERY_CHARS);
        append_sanitized_query(&mut full, "abc");
        assert_eq!(full.chars().count(), MAX_WP_QUERY_CHARS);
        assert!(full.chars().all(|c| c == 'y'));

        let mut near = "z".repeat(MAX_WP_QUERY_CHARS - 2);
        append_sanitized_query(&mut near, "12345");
        assert_eq!(near.chars().count(), MAX_WP_QUERY_CHARS);
        assert!(near.ends_with("12"));
    }

    #[test]
    fn lparam_helpers_zero_positive_and_negative() {
        assert_eq!(lo_i16(LPARAM(0)), 0.0);
        assert_eq!(hi_i16(LPARAM(0)), 0.0);

        let pos = (100_u32 | (200_u32 << 16)) as isize;
        assert_eq!(lo_i16(LPARAM(pos)), 100.0);
        assert_eq!(hi_i16(LPARAM(pos)), 200.0);

        let neg = (0xFFFB_u32 | (0xFFF9_u32 << 16)) as i32 as isize;
        assert_eq!(lo_i16(LPARAM(neg)), -5.0);
        assert_eq!(hi_i16(LPARAM(neg)), -7.0);

        assert_eq!(lo_i16(LPARAM(-1)), -1.0);
        assert_eq!(hi_i16(LPARAM(-1)), -1.0);
    }

    #[test]
    fn wheel_delta_zero_positive_and_negative() {
        assert_eq!(wheel_delta(WPARAM(0)), 0);
        assert_eq!(wheel_delta(WPARAM(120_usize << 16)), 120);
        assert_eq!(wheel_delta(WPARAM((0xFF88_u32 as usize) << 16)), -120);
        assert_eq!(wheel_delta(WPARAM(0x0001_0078)), 1);
    }
}
