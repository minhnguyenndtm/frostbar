#![windows_subsystem = "windows"]

mod actions;
mod audio;
mod config;
mod glazewm;
mod i18n;
mod media;
mod state;
mod surface;
mod sysinfo;
mod systray;
mod taskbar;
mod theme;
mod ui;
mod visualizer;
mod wallpapers;

use std::cell::RefCell;
use std::sync::Arc;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_BACK, VK_ESCAPE,
    VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowW, GetMessageW, KillTimer,
    PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, TranslateMessage, CREATESTRUCTW,
    MSG, WA_INACTIVE, WM_ACTIVATE, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_DISPLAYCHANGE,
    WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_RBUTTONDOWN, WM_TIMER, WNDCLASSW,
};
const WM_MOUSELEAVE: u32 = 0x02A3;

use crate::config::Config;
use crate::state::{
    AppState, DIRTY_AUDIO, DIRTY_GLAZEWM, DIRTY_MEDIA, DIRTY_SYSINFO, DIRTY_SYSSTATE,
    DIRTY_SYSTRAY, DIRTY_TOAST, DIRTY_VIZ, DIRTY_WALLPAPERS, WM_APP_DIRTY, WM_OPEN_WALLPAPERS,
};
use crate::surface::rect_contains;
use crate::ui::{HitAction, PopupKind, Services, UiShell};

const TIMER_GUARD: usize = 1;
const TIMER_CLOCK: usize = 2;
const TIMER_BRIGHT: usize = 3;

thread_local! {
    static SHELL: RefCell<Option<UiShell>> = const { RefCell::new(None) };
    static GLAZE_MISSING_TICKS: RefCell<u32> = const { RefCell::new(0) };
    static LAST_MINUTE: RefCell<u16> = const { RefCell::new(99) };
}

fn with_shell<R>(f: impl FnOnce(&mut UiShell) -> R) -> Option<R> {
    SHELL.with(|cell| {
        let mut borrow = cell.borrow_mut();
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
    ((wp.0 as usize >> 16) & 0xFFFF) as i16 as i32
}

fn handle_dirty(flags: usize) {
    with_shell(|sh| {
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

unsafe extern "system" fn ipc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_APP_DIRTY => {
            handle_dirty(wp.0);
            LRESULT(0)
        }
        WM_OPEN_WALLPAPERS => {
            with_shell(|sh| sh.open_wallpapers_on_focused_monitor());
            LRESULT(0)
        }
        WM_DISPLAYCHANGE => {
            with_shell(|sh| {
                sh.close_popup();
                sh.rebuild_bars();
            });
            LRESULT(0)
        }
        WM_TIMER => match wp.0 {
            TIMER_GUARD => {
                let (hide_tb, connected) = with_shell(|sh| {
                    let hide = sh.svc.state.config.hide_taskbar;
                    let conn = sh
                        .svc
                        .state
                        .glaze
                        .read()
                        .ok()
                        .is_some_and(|g| g.connected);
                    (hide, conn)
                })
                .unwrap_or((false, false));
                if connected || taskbar::is_glazewm_running() {
                    GLAZE_MISSING_TICKS.with(|c| *c.borrow_mut() = 0);
                    if hide_tb {
                        taskbar::set_explorer_taskbar_visible(false);
                    }
                } else {
                    let count = GLAZE_MISSING_TICKS.with(|c| {
                        let mut b = c.borrow_mut();
                        *b += 1;
                        *b
                    });
                    if count >= 6 {
                        if hide_tb {
                            taskbar::restore_on_exit();
                        }
                        PostQuitMessage(0);
                    }
                }
                LRESULT(0)
            }
            TIMER_CLOCK => {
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
                with_shell(|sh| sh.flush_pending_brightness());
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

unsafe extern "system" fn bar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            track_leave(hwnd);
            let x = lo_i16(lp);
            let y = hi_i16(lp);
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                let (changed, tip_info) = {
                    let bw = &mut sh.bars[idx];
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
                            let sx = bw.monitor.left + (h.rect.left as i32);
                            let sy = bw.monitor.top
                                + sh.svc.state.config.bar_offset_y
                                + sh.svc.state.config.bar_height
                                + 4;
                            (t, sx, sy)
                        })
                    });
                    (changed, tip)
                };
                if changed {
                    sh.render_bar_for_hwnd(hwnd);
                }
                if let Some((text, sx, sy)) = tip_info {
                    sh.tooltip.show(&sh.ctx, &text, sx, sy);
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
            let x = lo_i16(lp);
            let y = hi_i16(lp);
            let is_right = msg == WM_RBUTTONDOWN;
            let is_middle = msg == WM_MBUTTONDOWN;
            with_shell(|sh| {
                let Some(idx) = sh.find_bar_idx(hwnd) else {
                    return;
                };
                let (action_opt, mon) = {
                    let bw = &sh.bars[idx];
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
                    (
                        (pt.x - bw.monitor.left) as f32,
                        (pt.y - (bw.monitor.top + sh.svc.state.config.bar_offset_y)) as f32,
                        bw.tray_scroll_rect,
                        bw.ws_scroll_rect,
                        bw.vol_scroll_rect,
                    )
                };
                if tray_r.is_some_and(|r| rect_contains(r, lx, ly)) {
                    let bw = &mut sh.bars[idx];
                    bw.tray_scroll_x = (bw.tray_scroll_x - delta * 0.45)
                        .clamp(0.0, bw.tray_max_scroll_x);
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
                        a.default_playback().map(|d| {
                            (
                                d.id.clone(),
                                (d.volume as i32 + step).clamp(0, 100) as u8,
                            )
                        })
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

unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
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
            let x = lo_i16(lp);
            let y = hi_i16(lp);
            with_shell(|sh| {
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
            let x = lo_i16(lp);
            let y = hi_i16(lp);
            with_shell(|sh| {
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
                    sh.flush_pending_brightness();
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
                match kind {
                    Some(PopupKind::System) => {
                        sh.popup.sys_scroll_y = (sh.popup.sys_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.sys_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Wallpapers) => {
                        let lx = (pt.x - sh.last_pos.0) as f32;
                        let ly = (pt.y - sh.last_pos.1) as f32;
                        if sh
                            .popup
                            .wp_folder_strip_rect
                            .is_some_and(|r: D2D_RECT_F| rect_contains(r, lx, ly))
                        {
                            sh.popup.wp_folder_scroll_x = (sh.popup.wp_folder_scroll_x - delta * 0.5)
                                .clamp(0.0, sh.popup.wp_folder_max_scroll_x);
                        } else {
                            sh.popup.wp_scroll_y = (sh.popup.wp_scroll_y - delta * 0.6)
                                .clamp(0.0, sh.popup.wp_max_scroll_y);
                        }
                        sh.render_popup();
                    }
                    _ => {}
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wp.0 as u16;
            with_shell(|sh| {
                if vk == VK_ESCAPE.0 {
                    sh.close_popup();
                } else if vk == VK_BACK.0 && sh.popup.wp_search_focused {
                    sh.popup.wp_query.pop();
                    sh.popup.wp_limit = 24;
                    sh.popup.wp_scroll_y = 0.0;
                    sh.render_popup();
                } else if vk == VK_RETURN.0 && sh.popup.wp_search_focused {
                    sh.popup.wp_search_focused = false;
                    sh.render_popup();
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            with_shell(|sh| {
                if sh.popup.kind == Some(PopupKind::Wallpapers) && sh.popup.wp_search_focused {
                    if let Some(ch) = char::from_u32(wp.0 as u32) {
                        if !ch.is_control() {
                            sh.popup.wp_query.push(ch);
                            sh.popup.wp_limit = 24;
                            sh.popup.wp_scroll_y = 0.0;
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
        let classes: [(_, unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT); 3] = [
            (w!("FrostBarIpc"), ipc_wnd_proc),
            (w!("FrostBar"), bar_wnd_proc),
            (w!("FrostBarPopup"), popup_wnd_proc),
        ];
        for (name, proc_fn) in classes {
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc_fn),
                hInstance: hinstance,
                lpszClassName: name,
                ..Default::default()
            };
            let _ = RegisterClassW(&wc);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        let msg = format!("frostbar {}", env!("CARGO_PKG_VERSION"));
        let _ = std::fs::write(std::env::temp_dir().join("frostbar-version.txt"), &msg);
        return;
    }

    let config = Config::load();
    if args.iter().any(|a| a == "--toggle-desktop") {
        glazewm::run_toggle_desktop(config.glazewm_port);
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

    // Single instance guard
    unsafe {
        let _mutex = CreateMutexW(None, true, w!("Local\\FrostBar_SingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
    }

    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default().into() };
    register_classes(hinstance);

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
    let glaze = glazewm::spawn(state.clone());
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

    if hide_taskbar {
        taskbar::restore_on_exit();
    }
    let _ = CREATESTRUCTW::default();
}
