use frostbar::surface::rect_contains;
use frostbar::ui::ime::{
    self, GCS_COMPSTR, GCS_RESULTSTR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION,
    WM_IME_STARTCOMPOSITION,
};
use frostbar::ui::popups::calendar::{resolve_calendar_nav_key, MAX_CAL_NOTE_CHARS};
use frostbar::ui::popups::clipboard::CLIPBOARD_VISIBLE_ROWS;
use frostbar::ui::popups::control::{
    hit_app_session_for_middle_click, hit_app_session_slider, resolve_control_key, ControlKeyAction,
};
use frostbar::ui::popups::media::{hit_media_seek_slider, resolve_media_key, MEDIA_SEEK_STEP_MS};
use frostbar::ui::popups::notes::{
    self, resolve_notes_search_key, NotesSearchKeyAction, MAX_NOTES_BYTES,
};
use frostbar::ui::popups::overview::{resolve_overview_key, OverviewKeyAction};
use frostbar::ui::popups::palette::{clamp_palette_scroll, VISIBLE_ROWS};
use frostbar::ui::popups::switcher::{self, resolve_switcher_key, SwitcherKeyAction};
use frostbar::ui::popups::system::{resolve_system_key, SystemKeyAction};
use frostbar::ui::popups::wallpapers::{resolve_wallpaper_key, WpKeyAction};
use frostbar::ui::{ControlTab, HitAction, PopupKind, UiShell};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_ESCAPE,
    VK_MENU, VK_NEXT, VK_PRIOR, VK_RETURN, VK_SHIFT, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetForegroundWindow, GetWindowThreadProcessId, KillTimer, SetTimer,
    WA_INACTIVE, WM_ACTIVATE, WM_CANCELMODE, WM_CAPTURECHANGED, WM_CHAR, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SYSCHAR,
    WM_SYSKEYDOWN, WM_TIMER,
};

use frostbar::core::state::TIMER_POPUP_FOCUS_RECHECK;

fn is_own_process_window(hwnd: HWND) -> bool {
    if hwnd.0.is_null() {
        return false;
    }
    let mut pid = 0u32;
    unsafe {
        let _ = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    pid == std::process::id()
}

use super::input::{
    append_sanitized_query, decode_utf16_unit, read_clipboard_text, read_clipboard_text_capped,
    MAX_WP_QUERY_CHARS,
};
use super::{hi_i16, lo_i16, popup_scale, track_leave, wheel_delta, with_shell, WM_MOUSELEAVE};

fn is_text_input_active(sh: &UiShell) -> bool {
    matches!(
        sh.popup.kind,
        Some(
            PopupKind::Calendar
                | PopupKind::System
                | PopupKind::Palette
                | PopupKind::Switcher
                | PopupKind::Cheatsheet
                | PopupKind::Notes
                | PopupKind::Clipboard
        )
    ) || (sh.popup.kind == Some(PopupKind::Wallpapers) && sh.popup.wp_search_focused)
        || (sh.popup.kind == Some(PopupKind::Overview) && sh.popup.overview_search_active)
}

pub unsafe extern "system" fn popup_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    match msg {
        WM_ACTIVATE => {
            if (wp.0 as u16) == WA_INACTIVE as u16 {
                let target = HWND(lp.0 as _);
                if !is_own_process_window(target) {
                    with_shell(|sh| {
                        if sh.popup.kind.is_some() && !sh.svc.wallpapers.is_upload_dialog_open() {
                            let elapsed = sh.popup.opened_at.elapsed().as_millis();
                            if elapsed >= 220 {
                                sh.close_popup();
                            } else {
                                unsafe {
                                    let _ = SetTimer(
                                        hwnd,
                                        TIMER_POPUP_FOCUS_RECHECK,
                                        (250 - elapsed) as u32,
                                        None,
                                    );
                                }
                            }
                        }
                    });
                }
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_TIMER => {
            if wp.0 == TIMER_POPUP_FOCUS_RECHECK {
                unsafe {
                    let _ = KillTimer(hwnd, TIMER_POPUP_FOCUS_RECHECK);
                }
                with_shell(|sh| {
                    if sh.popup.kind.is_some() && !sh.svc.wallpapers.is_upload_dialog_open() {
                        let fg = unsafe { GetForegroundWindow() };
                        if fg != hwnd && !is_own_process_window(fg) {
                            sh.close_popup();
                        }
                    }
                });
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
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
                if frostbar::core::theme::active().liquid_glass {
                    sh.popup.glass_pointer.set_target(x, y);
                }
                let changed = prev.is_none_or(|(px, py)| {
                    let a = UiShell::hit_test(&sh.popup.hits, px, py).map(|h| h.rect);
                    let b = UiShell::hit_test(&sh.popup.hits, x, y).map(|h| h.rect);
                    a.map(|r| (r.left, r.top, r.right, r.bottom))
                        != b.map(|r| (r.left, r.top, r.right, r.bottom))
                });
                let sel_changed = match sh.popup.kind {
                    Some(PopupKind::System) => sh.sys_sync_hover(x, y),
                    Some(PopupKind::Overview) => sh.overview_sync_hover(x, y),
                    Some(PopupKind::Wallpapers) => sh.wp_sync_hover(x, y),
                    Some(PopupKind::Switcher) => sh.switcher_sync_hover(x, y),
                    _ => false,
                };
                if (changed || sel_changed)
                    && !(frostbar::core::theme::active().liquid_glass && sh.is_anim_timer_active())
                {
                    sh.render_popup();
                }
                let tip_hit = UiShell::hit_test(&sh.popup.hits, x, y)
                    .and_then(|h| h.tooltip.as_deref().map(|t| (t.to_string(), h.rect)));
                if let Some((tip, hr)) = tip_hit {
                    let sx = sh.last_pos.0 + (hr.left * scale).round() as i32;
                    let sy_below = sh.last_pos.1 + ((hr.bottom + 4.0) * scale).round() as i32;
                    let sy_above = sh.last_pos.1 + ((hr.top - 4.0) * scale).round() as i32;
                    let bounds = sh
                        .popup
                        .monitor
                        .as_ref()
                        .map(|m| (m.left, m.top, m.right, m.bottom));
                    let dpi = sh.popup.monitor.as_ref().map_or(96.0, |m| m.dpi);
                    let anchor_above = bounds.is_some_and(|(_, _, _, mb)| {
                        sy_below + frostbar::surface::scale_px(28, dpi) > mb
                    });
                    sh.tooltip.show_in_bounds_anchored(
                        &sh.ctx,
                        &tip,
                        sx,
                        if anchor_above { sy_above } else { sy_below },
                        dpi,
                        bounds,
                        anchor_above,
                    );
                } else {
                    sh.tooltip.hide();
                }
                sh.ensure_anim_timer();
            });
            LRESULT(0)
        }
        WM_CAPTURECHANGED | WM_CANCELMODE => {
            with_shell(|sh| {
                if sh.popup.dragging_slider.take().is_some() {
                    sh.render_popup();
                }
            });
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_shell(|sh| {
                sh.tooltip.hide();
                sh.popup.hover_pt = None;
                if frostbar::core::theme::active().liquid_glass {
                    sh.popup.glass_pointer.clear_target();
                }
                sh.render_popup();
                sh.ensure_anim_timer();
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            let mut open_wp_upload = false;
            with_shell(|sh| {
                sh.tooltip.hide();
                let scale = popup_scale(sh);
                let x = raw_x / scale;
                let y = raw_y / scale;
                let hit =
                    UiShell::hit_test(&sh.popup.hits, x, y).map(|h| (h.rect, h.action.clone()));
                let Some((hit_rect, action)) = hit else {
                    if sh.popup.wp_search_focused {
                        sh.popup.wp_search_focused = false;
                        sh.popup.wp_ime_comp.clear();
                        sh.popup.wp_high_surrogate = None;
                        ime::cancel_composition(hwnd);
                        sh.render_popup();
                    } else if sh.popup.overview_search_active {
                        sh.popup.overview_search_active = false;
                        sh.popup.overview_ime_comp.clear();
                        sh.popup.overview_high_surrogate = None;
                        ime::cancel_composition(hwnd);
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
                if matches!(action, HitAction::MixerAppRow(_)) {
                    return;
                }
                if frostbar::core::theme::active().liquid_glass
                    && !frostbar::surface::system_reduce_motion()
                {
                    sh.popup.press_pulse.trigger(hit_rect);
                }
                if !matches!(action, HitAction::WpFocusSearch) && sh.popup.wp_search_focused {
                    sh.popup.wp_search_focused = false;
                    sh.popup.wp_ime_comp.clear();
                    sh.popup.wp_high_surrogate = None;
                    ime::cancel_composition(hwnd);
                }
                if !matches!(action, HitAction::OverviewFocusSearch)
                    && sh.popup.overview_search_active
                {
                    sh.popup.overview_search_active = false;
                    sh.popup.overview_ime_comp.clear();
                    sh.popup.overview_high_surrogate = None;
                    ime::cancel_composition(hwnd);
                }
                if matches!(action, HitAction::WpUpload) {
                    open_wp_upload = true;
                    return;
                }
                sh.handle_action(action, None, false, false);
                if sh.popup.kind.is_some() && sh.popup.press_pulse.is_active() {
                    sh.render_popup();
                }
            });
            if open_wp_upload {
                let wp_mgr = with_shell(|sh| sh.svc.wallpapers.clone());
                if let Some(wp_mgr) = wp_mgr {
                    if !wp_mgr.is_upload_dialog_open() {
                        wp_mgr.set_upload_dialog_open(true);
                        let res = frostbar::services::wallpapers::pick_wallpaper_files(hwnd);
                        wp_mgr.set_upload_dialog_open(false);
                        match res {
                            Ok(files) if !files.is_empty() => wp_mgr.upload_files_async(files),
                            Err(err) => {
                                with_shell(|sh| {
                                    let prefix = frostbar::core::i18n::strings(sh.svc.state.lang())
                                        .toast_wp_upload_err;
                                    sh.svc
                                        .state
                                        .set_toast(format!("{prefix}: {err}"), true, 4000);
                                    sh.render_popup();
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let raw_x = lo_i16(lp);
            let raw_y = hi_i16(lp);
            with_shell(|sh| {
                sh.tooltip.hide();
                let scale = popup_scale(sh);
                let x = raw_x / scale;
                let y = raw_y / scale;
                if sh.popup.kind == Some(PopupKind::Control)
                    && sh.popup.control_tab == ControlTab::Mixer
                {
                    if let Some(id) =
                        hit_app_session_for_middle_click(&sh.popup.hits, x, y).map(str::to_string)
                    {
                        sh.handle_action(HitAction::ToggleAppSessionMute(id), None, false, true);
                    }
                } else if sh.popup.kind == Some(PopupKind::Switcher) {
                    if let Some(HitAction::FocusWindow(id)) =
                        UiShell::hit_test(&sh.popup.hits, x, y).map(|h| h.action.clone())
                    {
                        sh.switcher_close_window_id(&id);
                    }
                } else if let Some(action) = UiShell::hit_test(&sh.popup.hits, x, y)
                    .map(|h| h.action.clone())
                    .filter(|a| matches!(a, HitAction::OverviewWindow { .. }))
                {
                    sh.handle_action(action, None, false, true);
                }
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
                sh.tooltip.hide();
                let kind = sh.popup.kind;
                let scale = popup_scale(sh);
                match kind {
                    Some(PopupKind::Calendar) => {
                        sh.popup.cal_notes_scroll_y = (sh.popup.cal_notes_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.cal_notes_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::System) => {
                        let lx = (pt.x - sh.last_pos.0) as f32 / scale;
                        let ly = (pt.y - sh.last_pos.1) as f32 / scale;
                        if sh.popup.sys_tab == frostbar::ui::SystemTab::Storage
                            && sh
                                .popup
                                .sys_disk_rect
                                .is_some_and(|r| frostbar::surface::rect_contains(r, lx, ly))
                        {
                            sh.popup.sys_disk_scroll_y = (sh.popup.sys_disk_scroll_y
                                - delta * 0.45)
                                .clamp(0.0, sh.popup.sys_disk_max_scroll_y);
                        } else {
                            sh.popup.sys_follow_selected = false;
                            sh.popup.sys_scroll_y = (sh.popup.sys_scroll_y - delta * 0.45)
                                .clamp(0.0, sh.popup.sys_max_scroll_y);
                        }
                        sh.render_popup();
                    }
                    Some(PopupKind::Control) if sh.popup.control_tab == ControlTab::Mixer => {
                        let lx = (pt.x - sh.last_pos.0) as f32 / scale;
                        let ly = (pt.y - sh.last_pos.1) as f32 / scale;
                        let raw_delta = wheel_delta(wp) as i16;
                        if let Some(id) =
                            hit_app_session_slider(&sh.popup.hits, lx, ly).map(str::to_string)
                        {
                            sh.adjust_app_session_volume(&id, raw_delta);
                        } else {
                            sh.popup.mixer_scroll_y = (sh.popup.mixer_scroll_y - delta * 0.45)
                                .clamp(0.0, sh.popup.mixer_max_scroll_y);
                            sh.render_popup();
                        }
                    }
                    Some(PopupKind::Control)
                        if sh.popup.control_tab == ControlTab::Controls
                            && sh.popup.control_max_scroll_y > 0.0 =>
                    {
                        sh.popup.control_scroll_y = (sh.popup.control_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.control_max_scroll_y);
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
                            sh.popup.wp_follow_selected = false;
                            sh.popup.wp_scroll_y = (sh.popup.wp_scroll_y - delta * 0.6)
                                .clamp(0.0, sh.popup.wp_max_scroll_y);
                        }
                        sh.render_popup();
                    }
                    Some(PopupKind::Palette) => {
                        let max_scroll = sh.popup.palette_entries.len().saturating_sub(1);
                        let step: isize = if delta > 0.0 { -1 } else { 1 };
                        sh.popup.palette_follow_selected = false;
                        sh.popup.palette_scroll = (sh.popup.palette_scroll as isize + step)
                            .clamp(0, max_scroll as isize)
                            as usize;
                        sh.render_popup();
                    }
                    Some(PopupKind::Cheatsheet) => {
                        sh.popup.cheatsheet_scroll_y = (sh.popup.cheatsheet_scroll_y
                            - delta * 0.45)
                            .clamp(0.0, sh.popup.cheatsheet_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Settings) => {
                        sh.popup.settings_scroll_y = (sh.popup.settings_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.settings_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Notes) => {
                        sh.popup.notes_follow_caret = false;
                        sh.popup.notes_follow_match = false;
                        sh.popup.notes_scroll_y = (sh.popup.notes_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.notes_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Overview) => {
                        sh.popup.overview_follow_selected = false;
                        sh.popup.overview_scroll_y = (sh.popup.overview_scroll_y - delta * 0.45)
                            .clamp(0.0, sh.popup.overview_max_scroll_y);
                        sh.render_popup();
                    }
                    Some(PopupKind::Clipboard) => {
                        let len = sh.clipboard_filtered_entries().len();
                        let max_scroll = len.saturating_sub(1);
                        let step: isize = if delta > 0.0 { -1 } else { 1 };
                        sh.popup.clip_follow_selected = false;
                        sh.popup.clip_scroll = (sh.popup.clip_scroll as isize + step)
                            .clamp(0, max_scroll as isize)
                            as usize;
                        sh.render_popup();
                    }
                    Some(PopupKind::Switcher) => {
                        let len = switcher::filtered_indices(&sh.popup).len();
                        if len > 1 {
                            let max_scroll = len.saturating_sub(1);
                            let step: isize = if delta > 0.0 { -1 } else { 1 };
                            sh.popup.switcher_follow_selected = false;
                            sh.popup.switcher_scroll = (sh.popup.switcher_scroll as isize + step)
                                .clamp(0, max_scroll as isize)
                                as usize;
                            sh.render_popup();
                        }
                    }
                    Some(PopupKind::Media) => {
                        let lx = (pt.x - sh.last_pos.0) as f32 / scale;
                        let ly = (pt.y - sh.last_pos.1) as f32 / scale;
                        let raw_delta = wheel_delta(wp) as i16;
                        if raw_delta != 0 && hit_media_seek_slider(&sh.popup.hits, lx, ly) {
                            let delta_ms = if raw_delta > 0 {
                                MEDIA_SEEK_STEP_MS
                            } else {
                                -MEDIA_SEEK_STEP_MS
                            };
                            sh.seek_media_delta(delta_ms);
                        }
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
                sh.tooltip.hide();
                if sh.popup.kind == Some(PopupKind::Overview) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    let has_filter = !sh.popup.overview_query.is_empty()
                        || !sh.popup.overview_ime_comp.is_empty();
                    if let Some(act) = resolve_overview_key(
                        vk,
                        ctrl_down,
                        alt_down,
                        shift_down,
                        sh.popup.overview_search_active,
                        has_filter,
                    ) {
                        match act {
                            OverviewKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            OverviewKeyAction::ExitAndClearFilter => {
                                ime::cancel_composition(hwnd);
                                sh.overview_exit_and_clear_filter();
                            }
                            OverviewKeyAction::EnterSearch => sh.overview_enter_search(),
                            OverviewKeyAction::Navigate(dir) => sh.overview_navigate(dir),
                            OverviewKeyAction::ActivateSelected => sh.overview_activate_selected(),
                            OverviewKeyAction::CloseSelected => sh.overview_close_selected(),
                            OverviewKeyAction::JumpDigit(d) => sh.overview_jump_digit(d),
                            OverviewKeyAction::Backspace => {
                                sh.popup.overview_high_surrogate = None;
                                if sh.popup.overview_query.pop().is_some() {
                                    sh.on_overview_filter_changed();
                                }
                            }
                            OverviewKeyAction::ClearQuery => {
                                sh.popup.overview_high_surrogate = None;
                                let had_comp = !sh.popup.overview_ime_comp.is_empty();
                                sh.popup.overview_ime_comp.clear();
                                ime::cancel_composition(hwnd);
                                if !sh.popup.overview_query.is_empty() || had_comp {
                                    sh.popup.overview_query.clear();
                                    sh.on_overview_filter_changed();
                                }
                            }
                            OverviewKeyAction::PasteQuery => {
                                if let Some(text) = read_clipboard_text(hwnd) {
                                    sh.popup.overview_high_surrogate = None;
                                    sh.popup.overview_ime_comp.clear();
                                    ime::cancel_composition(hwnd);
                                    append_sanitized_query(&mut sh.popup.overview_query, &text);
                                    sh.on_overview_filter_changed();
                                }
                            }
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Wallpapers) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    let has_filter =
                        !sh.popup.wp_query.is_empty() || !sh.popup.wp_ime_comp.is_empty();
                    if let Some(act) = resolve_wallpaper_key(
                        vk,
                        ctrl_down,
                        alt_down,
                        shift_down,
                        sh.popup.wp_search_focused,
                        has_filter,
                    ) {
                        match act {
                            WpKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            WpKeyAction::ExitAndClearSearch => {
                                ime::cancel_composition(hwnd);
                                sh.wp_exit_and_clear_search();
                            }
                            WpKeyAction::FocusSearch => sh.wp_focus_search(),
                            WpKeyAction::Navigate(dir) => sh.wp_navigate(dir),
                            WpKeyAction::ApplySelected => sh.wp_apply_selected(),
                            WpKeyAction::Backspace => {
                                sh.popup.wp_high_surrogate = None;
                                if sh.popup.wp_query.pop().is_some() {
                                    sh.on_wp_filter_changed();
                                }
                            }
                            WpKeyAction::ClearQuery => {
                                sh.popup.wp_high_surrogate = None;
                                let had_comp = !sh.popup.wp_ime_comp.is_empty();
                                sh.popup.wp_ime_comp.clear();
                                ime::cancel_composition(hwnd);
                                if !sh.popup.wp_query.is_empty() || had_comp {
                                    sh.popup.wp_query.clear();
                                    sh.on_wp_filter_changed();
                                }
                            }
                            WpKeyAction::PasteQuery => {
                                if let Some(text) = read_clipboard_text(hwnd) {
                                    sh.popup.wp_high_surrogate = None;
                                    sh.popup.wp_ime_comp.clear();
                                    ime::cancel_composition(hwnd);
                                    append_sanitized_query(&mut sh.popup.wp_query, &text);
                                    sh.on_wp_filter_changed();
                                }
                            }
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::System) {
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    let has_filter =
                        !sh.popup.sys_query.is_empty() || !sh.popup.sys_ime_comp.is_empty();
                    if let Some(act) = resolve_system_key(vk, ctrl_down, alt_down, has_filter) {
                        match act {
                            SystemKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            SystemKeyAction::ToggleTab => {
                                sh.popup.sys_tab = sh.popup.sys_tab.toggle();
                                sh.render_popup();
                            }
                            SystemKeyAction::ClearFilter => {
                                ime::cancel_composition(hwnd);
                                sh.sys_clear_filter();
                            }
                            SystemKeyAction::MoveSelection(delta) => sh.sys_move_selection(delta),
                            SystemKeyAction::ActivateSelected => sh.sys_activate_selected(),
                            SystemKeyAction::Backspace => {
                                sh.popup.sys_high_surrogate = None;
                                if sh.popup.sys_query.pop().is_some() {
                                    sh.on_sys_filter_changed();
                                }
                            }
                            SystemKeyAction::ClearQuery => {
                                sh.popup.sys_high_surrogate = None;
                                let had_comp = !sh.popup.sys_ime_comp.is_empty();
                                sh.popup.sys_ime_comp.clear();
                                ime::cancel_composition(hwnd);
                                if !sh.popup.sys_query.is_empty() || had_comp {
                                    sh.popup.sys_query.clear();
                                    sh.on_sys_filter_changed();
                                }
                            }
                            SystemKeyAction::PasteQuery => {
                                if let Some(text) = read_clipboard_text(hwnd) {
                                    sh.popup.sys_high_surrogate = None;
                                    sh.popup.sys_ime_comp.clear();
                                    ime::cancel_composition(hwnd);
                                    append_sanitized_query(&mut sh.popup.sys_query, &text);
                                    sh.on_sys_filter_changed();
                                }
                            }
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Control) {
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    let menu_open = sh.popup.show_out_menu || sh.popup.show_in_menu;
                    let has_confirm = sh.popup.confirm_power.is_some();
                    if let Some(act) = resolve_control_key(
                        vk,
                        ctrl_down,
                        alt_down,
                        sh.popup.control_tab,
                        menu_open,
                        has_confirm,
                    ) {
                        match act {
                            ControlKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            ControlKeyAction::DismissOverlay => {
                                sh.popup.show_out_menu = false;
                                sh.popup.show_in_menu = false;
                                sh.popup.confirm_power = None;
                                sh.render_popup();
                            }
                            ControlKeyAction::SetTab(tab) if sh.popup.dragging_slider.is_none() => {
                                sh.set_control_tab(tab);
                            }
                            ControlKeyAction::SetTab(_) => {}
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Notes) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    if sh.popup.notes_search_active {
                        if vk == b'S' as u16 && ctrl_down && !alt_down {
                            sh.save_notes_now();
                            sh.render_popup();
                        } else if let Some(act) =
                            resolve_notes_search_key(vk, ctrl_down, alt_down, shift_down)
                        {
                            match act {
                                NotesSearchKeyAction::ExitSearch => {
                                    ime::cancel_composition(hwnd);
                                    sh.notes_exit_search();
                                }
                                NotesSearchKeyAction::NextMatch => sh.notes_step_match(true),
                                NotesSearchKeyAction::PrevMatch => sh.notes_step_match(false),
                                NotesSearchKeyAction::Backspace => {
                                    sh.popup.notes_search_high_surrogate = None;
                                    if sh.popup.notes_search_query.pop().is_some() {
                                        sh.on_notes_search_changed();
                                    }
                                }
                                NotesSearchKeyAction::ClearQuery => {
                                    sh.popup.notes_search_high_surrogate = None;
                                    let had_comp = !sh.popup.notes_search_ime_comp.is_empty();
                                    sh.popup.notes_search_ime_comp.clear();
                                    ime::cancel_composition(hwnd);
                                    if !sh.popup.notes_search_query.is_empty() || had_comp {
                                        sh.popup.notes_search_query.clear();
                                        sh.on_notes_search_changed();
                                    }
                                }
                                NotesSearchKeyAction::PasteQuery => {
                                    if let Some(text) = read_clipboard_text(hwnd) {
                                        sh.popup.notes_search_high_surrogate = None;
                                        sh.popup.notes_search_ime_comp.clear();
                                        ime::cancel_composition(hwnd);
                                        append_sanitized_query(
                                            &mut sh.popup.notes_search_query,
                                            &text,
                                        );
                                        sh.on_notes_search_changed();
                                    }
                                }
                            }
                        }
                    } else if vk == VK_ESCAPE.0 {
                        let _ = sh.close_popup_restore_focus();
                    } else if vk == b'F' as u16 && ctrl_down && !alt_down {
                        ime::cancel_composition(hwnd);
                        sh.notes_enter_search();
                    } else if vk == b'S' as u16 && ctrl_down {
                        sh.save_notes_now();
                        sh.render_popup();
                    } else if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text_capped(hwnd, MAX_NOTES_BYTES / 2) {
                            sh.popup.notes_high_surrogate = None;
                            sh.popup.notes_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            if notes::append_notes_str(
                                &mut sh.popup.notes_text,
                                &text,
                                MAX_NOTES_BYTES,
                            ) {
                                sh.mark_notes_dirty();
                            }
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 && ctrl_down {
                        sh.popup.notes_high_surrogate = None;
                        let had_comp = !sh.popup.notes_ime_comp.is_empty();
                        sh.popup.notes_ime_comp.clear();
                        ime::cancel_composition(hwnd);
                        if notes::backspace_word(&mut sh.popup.notes_text) {
                            sh.mark_notes_dirty();
                            sh.render_popup();
                        } else if had_comp {
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.notes_high_surrogate = None;
                        if sh.popup.notes_text.pop().is_some() {
                            sh.mark_notes_dirty();
                            sh.render_popup();
                        }
                    } else if vk == VK_RETURN.0 && ctrl_down {
                        sh.toggle_last_note_checkbox();
                    } else if vk == VK_PRIOR.0 && !ctrl_down && !alt_down {
                        sh.popup.notes_follow_caret = false;
                        sh.popup.notes_follow_match = false;
                        sh.popup.notes_scroll_y = (sh.popup.notes_scroll_y - 200.0)
                            .clamp(0.0, sh.popup.notes_max_scroll_y);
                        sh.render_popup();
                    } else if vk == VK_NEXT.0 && !ctrl_down && !alt_down {
                        sh.popup.notes_follow_caret = false;
                        sh.popup.notes_follow_match = false;
                        sh.popup.notes_scroll_y = (sh.popup.notes_scroll_y + 200.0)
                            .clamp(0.0, sh.popup.notes_max_scroll_y);
                        sh.render_popup();
                    } else if vk == VK_RETURN.0 {
                        sh.popup.notes_high_surrogate = None;
                        sh.popup.notes_ime_comp.clear();
                        if notes::append_notes_char(&mut sh.popup.notes_text, '\n', MAX_NOTES_BYTES)
                        {
                            sh.mark_notes_dirty();
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Settings) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    if let Some(act) = frostbar::ui::popups::settings::resolve_settings_key(
                        vk,
                        ctrl_down,
                        alt_down,
                        shift_down,
                        sh.popup.settings_tab,
                    ) {
                        use frostbar::ui::popups::settings::SettingsKeyAction;
                        match act {
                            SettingsKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            SettingsKeyAction::SetTab(tab) => {
                                if sh.popup.settings_tab != tab {
                                    sh.popup.settings_tab = tab;
                                    sh.popup.settings_scroll_y = 0.0;
                                    sh.popup.settings_max_scroll_y = 0.0;
                                    sh.render_popup();
                                }
                            }
                            SettingsKeyAction::Scroll(delta) => {
                                let next = (sh.popup.settings_scroll_y + delta)
                                    .clamp(0.0, sh.popup.settings_max_scroll_y);
                                if (next - sh.popup.settings_scroll_y).abs() > f32::EPSILON {
                                    sh.popup.settings_scroll_y = next;
                                    sh.render_popup();
                                }
                            }
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Switcher) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    let has_filter = !sh.popup.switcher_query.is_empty()
                        || !sh.popup.switcher_ime_comp.is_empty();
                    if let Some(act) =
                        resolve_switcher_key(vk, ctrl_down, alt_down, shift_down, has_filter)
                    {
                        match act {
                            SwitcherKeyAction::ClosePopup => {
                                let _ = sh.close_popup_restore_focus();
                            }
                            SwitcherKeyAction::ClearFilter => {
                                sh.popup.switcher_high_surrogate = None;
                                sh.popup.switcher_ime_comp.clear();
                                sh.popup.switcher_query.clear();
                                ime::cancel_composition(hwnd);
                                sh.on_switcher_filter_changed();
                            }
                            SwitcherKeyAction::MoveSelection(delta) => {
                                sh.switcher_move_selection(delta);
                            }
                            SwitcherKeyAction::ToggleScope => sh.switcher_toggle_scope(),
                            SwitcherKeyAction::CommitSelected => sh.switcher_commit(),
                            SwitcherKeyAction::CloseSelected => sh.switcher_close_selected(),
                            SwitcherKeyAction::Backspace => {
                                sh.popup.switcher_high_surrogate = None;
                                if sh.popup.switcher_query.pop().is_some() {
                                    sh.on_switcher_filter_changed();
                                }
                            }
                            SwitcherKeyAction::ClearQuery => {
                                sh.popup.switcher_high_surrogate = None;
                                let had_comp = !sh.popup.switcher_ime_comp.is_empty();
                                sh.popup.switcher_ime_comp.clear();
                                ime::cancel_composition(hwnd);
                                if !sh.popup.switcher_query.is_empty() || had_comp {
                                    sh.popup.switcher_query.clear();
                                    sh.on_switcher_filter_changed();
                                }
                            }
                            SwitcherKeyAction::PasteQuery => {
                                if let Some(text) = read_clipboard_text(hwnd) {
                                    sh.popup.switcher_high_surrogate = None;
                                    sh.popup.switcher_ime_comp.clear();
                                    ime::cancel_composition(hwnd);
                                    append_sanitized_query(&mut sh.popup.switcher_query, &text);
                                    sh.on_switcher_filter_changed();
                                }
                            }
                        }
                    }
                } else if vk == VK_ESCAPE.0 {
                    let _ = sh.close_popup_restore_focus();
                } else if sh.popup.kind == Some(PopupKind::Media) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    if let Some(act) = resolve_media_key(vk, ctrl_down, alt_down, shift_down) {
                        sh.handle_media_key(act);
                    }
                } else if sh.popup.kind == Some(PopupKind::Calendar) {
                    let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
                    let alt_down = GetKeyState(VK_MENU.0 as i32) < 0;
                    if vk == VK_RETURN.0 {
                        if (lp.0 & (1 << 30)) == 0 {
                            sh.calendar_commit_note();
                        }
                    } else if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            sh.popup.cal_note_high_surrogate = None;
                            sh.popup.cal_note_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            append_sanitized_query(&mut sh.popup.cal_note_input, &text);
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.cal_note_high_surrogate = None;
                        let changed = if ctrl_down {
                            let had_comp = !sh.popup.cal_note_ime_comp.is_empty();
                            sh.popup.cal_note_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            if sh.popup.cal_note_input.is_empty() {
                                had_comp
                            } else {
                                sh.popup.cal_note_input.clear();
                                true
                            }
                        } else {
                            sh.popup.cal_note_input.pop().is_some()
                        };
                        if changed {
                            sh.render_popup();
                        }
                    } else if let Some(nav) = resolve_calendar_nav_key(
                        vk,
                        ctrl_down,
                        alt_down,
                        shift_down,
                        sh.popup.cal_note_input.is_empty(),
                        !sh.popup.cal_note_ime_comp.is_empty(),
                    ) {
                        sh.calendar_navigate(nav);
                    }
                } else if sh.popup.kind == Some(PopupKind::Cheatsheet) {
                    if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            sh.popup.cheatsheet_high_surrogate = None;
                            sh.popup.cheatsheet_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            append_sanitized_query(&mut sh.popup.cheatsheet_query, &text);
                            sh.popup.cheatsheet_scroll_y = 0.0;
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.cheatsheet_high_surrogate = None;
                        let changed = if ctrl_down {
                            let had_comp = !sh.popup.cheatsheet_ime_comp.is_empty();
                            sh.popup.cheatsheet_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            if sh.popup.cheatsheet_query.is_empty() {
                                had_comp
                            } else {
                                sh.popup.cheatsheet_query.clear();
                                true
                            }
                        } else {
                            sh.popup.cheatsheet_query.pop().is_some()
                        };
                        if changed {
                            sh.popup.cheatsheet_scroll_y = 0.0;
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Clipboard) {
                    if vk == VK_UP.0 || (vk == b'P' as u16 && ctrl_down) {
                        let len = sh.clipboard_filtered_entries().len();
                        if len > 0 {
                            sh.popup.clip_selected = if sh.popup.clip_selected == 0 {
                                len - 1
                            } else {
                                sh.popup.clip_selected - 1
                            };
                            sh.popup.clip_scroll = clamp_palette_scroll(
                                sh.popup.clip_selected,
                                sh.popup.clip_scroll,
                                len,
                                CLIPBOARD_VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_DOWN.0 || (vk == b'N' as u16 && ctrl_down) {
                        let len = sh.clipboard_filtered_entries().len();
                        if len > 0 {
                            sh.popup.clip_selected = (sh.popup.clip_selected + 1) % len;
                            sh.popup.clip_scroll = clamp_palette_scroll(
                                sh.popup.clip_selected,
                                sh.popup.clip_scroll,
                                len,
                                CLIPBOARD_VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_RETURN.0 {
                        if (lp.0 & (1 << 30)) == 0 {
                            sh.clipboard_paste_selected();
                        }
                    } else if vk == b'B' as u16 && ctrl_down {
                        sh.clipboard_toggle_pin_selected();
                    } else if vk == VK_DELETE.0 {
                        sh.clipboard_delete_selected();
                    } else if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            sh.popup.clip_high_surrogate = None;
                            sh.popup.clip_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            append_sanitized_query(&mut sh.popup.clip_query, &text);
                            sh.popup.clip_selected = 0;
                            sh.popup.clip_scroll = 0;
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.clip_high_surrogate = None;
                        let changed = if ctrl_down {
                            let had_comp = !sh.popup.clip_ime_comp.is_empty();
                            sh.popup.clip_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            if sh.popup.clip_query.is_empty() {
                                had_comp
                            } else {
                                sh.popup.clip_query.clear();
                                true
                            }
                        } else {
                            sh.popup.clip_query.pop().is_some()
                        };
                        if changed {
                            sh.popup.clip_selected = 0;
                            sh.popup.clip_scroll = 0;
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Palette) {
                    if vk == VK_UP.0 || (vk == b'P' as u16 && ctrl_down) {
                        let len = sh.popup.palette_entries.len();
                        if len > 0 {
                            sh.popup.palette_confirm = None;
                            sh.popup.palette_selected = if sh.popup.palette_selected == 0 {
                                len - 1
                            } else {
                                sh.popup.palette_selected - 1
                            };
                            sh.popup.palette_scroll = clamp_palette_scroll(
                                sh.popup.palette_selected,
                                sh.popup.palette_scroll,
                                len,
                                VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_DOWN.0 || (vk == b'N' as u16 && ctrl_down) {
                        let len = sh.popup.palette_entries.len();
                        if len > 0 {
                            sh.popup.palette_confirm = None;
                            sh.popup.palette_selected = (sh.popup.palette_selected + 1) % len;
                            sh.popup.palette_scroll = clamp_palette_scroll(
                                sh.popup.palette_selected,
                                sh.popup.palette_scroll,
                                len,
                                VISIBLE_ROWS,
                            );
                            sh.render_popup();
                        }
                    } else if vk == VK_RETURN.0 {
                        if (lp.0 & (1 << 30)) == 0 {
                            let shift_down =
                                unsafe { (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0 };
                            sh.run_palette_entry_with_admin(
                                sh.popup.palette_selected,
                                ctrl_down && shift_down,
                            );
                        }
                    } else if vk == b'B' as u16 && ctrl_down {
                        sh.palette_toggle_pin(sh.popup.palette_selected);
                    } else if vk == b'O' as u16 && ctrl_down {
                        sh.palette_open_location(sh.popup.palette_selected);
                    } else if vk == b'C' as u16 && ctrl_down {
                        sh.palette_copy_selected(sh.popup.palette_selected);
                    } else if vk == VK_DELETE.0 || (vk == b'W' as u16 && ctrl_down) {
                        sh.palette_close_or_delete_selected(sh.popup.palette_selected);
                    } else if vk == b'V' as u16 && ctrl_down {
                        if let Some(text) = read_clipboard_text(hwnd) {
                            sh.popup.palette_high_surrogate = None;
                            sh.popup.palette_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            append_sanitized_query(&mut sh.popup.palette_query, &text);
                            sh.popup.palette_selected = 0;
                            sh.popup.palette_scroll = 0;
                            sh.refresh_palette_entries();
                            sh.render_popup();
                        }
                    } else if vk == VK_BACK.0 {
                        sh.popup.palette_high_surrogate = None;
                        let changed = if ctrl_down {
                            let had_comp = !sh.popup.palette_ime_comp.is_empty();
                            sh.popup.palette_ime_comp.clear();
                            ime::cancel_composition(hwnd);
                            if sh.popup.palette_query.is_empty() {
                                had_comp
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
        WM_SYSKEYDOWN => {
            let vk = wp.0 as u16;
            let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let alt_down = (lp.0 & (1 << 29)) != 0 || GetKeyState(VK_MENU.0 as i32) < 0;
            let handled = with_shell(|sh| {
                if sh.popup.kind != Some(PopupKind::Calendar) {
                    return false;
                }
                if let Some(nav) = resolve_calendar_nav_key(
                    vk,
                    ctrl_down,
                    alt_down,
                    shift_down,
                    sh.popup.cal_note_input.is_empty(),
                    !sh.popup.cal_note_ime_comp.is_empty(),
                ) {
                    sh.calendar_navigate(nav);
                    return true;
                }
                false
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_SYSCHAR => {
            let code = wp.0 as u32;
            let ctrl_down = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let shift_down = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let handled = with_shell(|sh| {
                sh.popup.kind == Some(PopupKind::Calendar)
                    && !ctrl_down
                    && !shift_down
                    && sh.popup.cal_note_ime_comp.is_empty()
                    && (code == b't' as u32 || code == b'T' as u32)
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_IME_STARTCOMPOSITION => {
            if with_shell(|sh| {
                if !is_text_input_active(sh) {
                    return false;
                }
                if let Some(r) = sh.popup.ime_caret_rect {
                    let scale = popup_scale(sh);
                    let x_px = (r.left * scale).round() as i32;
                    let y_px = (r.top * scale).round() as i32;
                    let rect_px = (
                        (r.left * scale).round() as i32,
                        (r.top * scale).round() as i32,
                        (r.right * scale).round() as i32,
                        (r.bottom * scale).round() as i32,
                    );
                    ime::set_ime_anchor(hwnd, x_px, y_px, rect_px);
                }
                true
            })
            .unwrap_or(false)
            {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_IME_COMPOSITION => {
            let handled = with_shell(|sh| {
                if !is_text_input_active(sh) {
                    return false;
                }
                let flags = lp.0 as u32;
                let res_str = if (flags & GCS_RESULTSTR) != 0 {
                    ime::read_composition_string(hwnd, GCS_RESULTSTR)
                } else {
                    None
                };
                let comp_str = if flags == 0 {
                    Some(String::new())
                } else if (flags & GCS_COMPSTR) != 0 {
                    ime::read_composition_string(hwnd, GCS_COMPSTR)
                } else {
                    None
                };
                if sh.popup.kind == Some(PopupKind::Calendar) {
                    let (vis, _) = ime::apply_ime_update(
                        &mut sh.popup.cal_note_input,
                        &mut sh.popup.cal_note_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_CAL_NOTE_CHARS,
                    );
                    if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::System) {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.sys_query,
                        &mut sh.popup.sys_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.on_sys_filter_changed();
                    } else if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Switcher) {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.switcher_query,
                        &mut sh.popup.switcher_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.on_switcher_filter_changed();
                    } else if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Palette) {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.palette_query,
                        &mut sh.popup.palette_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.popup.palette_selected = 0;
                        sh.popup.palette_scroll = 0;
                        sh.refresh_palette_entries();
                    }
                    if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Wallpapers) && sh.popup.wp_search_focused
                {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.wp_query,
                        &mut sh.popup.wp_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.on_wp_filter_changed();
                    } else if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Clipboard) {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.clip_query,
                        &mut sh.popup.clip_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.popup.clip_selected = 0;
                        sh.popup.clip_scroll = 0;
                    }
                    if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Cheatsheet) {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.cheatsheet_query,
                        &mut sh.popup.cheatsheet_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.popup.cheatsheet_scroll_y = 0.0;
                    }
                    if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Overview)
                    && sh.popup.overview_search_active
                {
                    let (vis, eff) = ime::apply_ime_update(
                        &mut sh.popup.overview_query,
                        &mut sh.popup.overview_ime_comp,
                        res_str.as_deref(),
                        comp_str.as_deref(),
                        MAX_WP_QUERY_CHARS,
                    );
                    if eff {
                        sh.on_overview_filter_changed();
                    } else if vis {
                        sh.render_popup();
                    }
                } else if sh.popup.kind == Some(PopupKind::Notes) {
                    if sh.popup.notes_search_active {
                        let (vis, eff) = ime::apply_ime_update(
                            &mut sh.popup.notes_search_query,
                            &mut sh.popup.notes_search_ime_comp,
                            res_str.as_deref(),
                            comp_str.as_deref(),
                            MAX_WP_QUERY_CHARS,
                        );
                        if eff {
                            sh.on_notes_search_changed();
                        } else if vis {
                            sh.render_popup();
                        }
                    } else {
                        let (vis, eff) = notes::apply_notes_ime_update(
                            &mut sh.popup.notes_text,
                            &mut sh.popup.notes_ime_comp,
                            res_str.as_deref(),
                            comp_str.as_deref(),
                            MAX_NOTES_BYTES,
                        );
                        if eff && res_str.is_some() {
                            sh.mark_notes_dirty();
                        } else if eff {
                            sh.popup.notes_follow_caret = true;
                        }
                        if vis {
                            sh.render_popup();
                        }
                    }
                }
                true
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_IME_ENDCOMPOSITION => {
            let handled = with_shell(|sh| {
                if !is_text_input_active(sh) {
                    return false;
                }
                if sh.popup.kind == Some(PopupKind::Calendar)
                    && !sh.popup.cal_note_ime_comp.is_empty()
                {
                    sh.popup.cal_note_ime_comp.clear();
                    sh.render_popup();
                } else if sh.popup.kind == Some(PopupKind::System)
                    && !sh.popup.sys_ime_comp.is_empty()
                {
                    sh.popup.sys_ime_comp.clear();
                    sh.on_sys_filter_changed();
                } else if sh.popup.kind == Some(PopupKind::Switcher)
                    && !sh.popup.switcher_ime_comp.is_empty()
                {
                    sh.popup.switcher_ime_comp.clear();
                    sh.on_switcher_filter_changed();
                } else if sh.popup.kind == Some(PopupKind::Palette)
                    && !sh.popup.palette_ime_comp.is_empty()
                {
                    sh.popup.palette_ime_comp.clear();
                    sh.popup.palette_selected = 0;
                    sh.popup.palette_scroll = 0;
                    sh.refresh_palette_entries();
                    sh.render_popup();
                } else if sh.popup.kind == Some(PopupKind::Wallpapers)
                    && sh.popup.wp_search_focused
                    && !sh.popup.wp_ime_comp.is_empty()
                {
                    sh.popup.wp_ime_comp.clear();
                    sh.on_wp_filter_changed();
                } else if sh.popup.kind == Some(PopupKind::Clipboard)
                    && !sh.popup.clip_ime_comp.is_empty()
                {
                    sh.popup.clip_ime_comp.clear();
                    sh.popup.clip_selected = 0;
                    sh.popup.clip_scroll = 0;
                    sh.render_popup();
                } else if sh.popup.kind == Some(PopupKind::Cheatsheet)
                    && !sh.popup.cheatsheet_ime_comp.is_empty()
                {
                    sh.popup.cheatsheet_ime_comp.clear();
                    sh.popup.cheatsheet_scroll_y = 0.0;
                    sh.render_popup();
                } else if sh.popup.kind == Some(PopupKind::Overview)
                    && sh.popup.overview_search_active
                    && !sh.popup.overview_ime_comp.is_empty()
                {
                    sh.popup.overview_ime_comp.clear();
                    sh.on_overview_filter_changed();
                } else if sh.popup.kind == Some(PopupKind::Notes) {
                    if sh.popup.notes_search_active && !sh.popup.notes_search_ime_comp.is_empty() {
                        sh.popup.notes_search_ime_comp.clear();
                        sh.on_notes_search_changed();
                    } else if !sh.popup.notes_search_active && !sh.popup.notes_ime_comp.is_empty() {
                        sh.popup.notes_ime_comp.clear();
                        sh.render_popup();
                    }
                }
                true
            })
            .unwrap_or(false);
            if handled {
                LRESULT(0)
            } else {
                DefWindowProcW(hwnd, msg, wp, lp)
            }
        }
        WM_CHAR => {
            with_shell(|sh| {
                if sh.popup.kind == Some(PopupKind::Calendar) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.cal_note_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.cal_note_input.chars().count() < MAX_CAL_NOTE_CHARS
                        {
                            sh.popup.cal_note_ime_comp.clear();
                            sh.popup.cal_note_input.push(ch);
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::System) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.sys_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.sys_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.sys_ime_comp.clear();
                            sh.popup.sys_query.push(ch);
                            sh.on_sys_filter_changed();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Wallpapers) {
                    if !sh.popup.wp_search_focused {
                        if wp.0 as u32 == '/' as u32 {
                            sh.wp_focus_search();
                        }
                    } else if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.wp_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.wp_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.wp_ime_comp.clear();
                            sh.popup.wp_query.push(ch);
                            sh.on_wp_filter_changed();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Cheatsheet) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.cheatsheet_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.cheatsheet_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.cheatsheet_ime_comp.clear();
                            sh.popup.cheatsheet_query.push(ch);
                            sh.popup.cheatsheet_scroll_y = 0.0;
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Overview) {
                    if !sh.popup.overview_search_active {
                        if wp.0 as u32 == '/' as u32 {
                            sh.overview_enter_search();
                        }
                    } else if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.overview_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.overview_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.overview_ime_comp.clear();
                            sh.popup.overview_query.push(ch);
                            sh.on_overview_filter_changed();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Notes) {
                    if sh.popup.notes_search_active {
                        if let Some(ch) = decode_utf16_unit(
                            &mut sh.popup.notes_search_high_surrogate,
                            wp.0 as u32,
                        ) {
                            if !ch.is_control()
                                && sh.popup.notes_search_query.chars().count() < MAX_WP_QUERY_CHARS
                            {
                                sh.popup.notes_search_ime_comp.clear();
                                sh.popup.notes_search_query.push(ch);
                                sh.on_notes_search_changed();
                            }
                        }
                    } else if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.notes_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control() || ch == '\t' {
                            sh.popup.notes_ime_comp.clear();
                            if notes::append_notes_char(
                                &mut sh.popup.notes_text,
                                ch,
                                MAX_NOTES_BYTES,
                            ) {
                                sh.mark_notes_dirty();
                                sh.render_popup();
                            }
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Clipboard) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.clip_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.clip_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.clip_ime_comp.clear();
                            sh.popup.clip_query.push(ch);
                            sh.popup.clip_selected = 0;
                            sh.popup.clip_scroll = 0;
                            sh.render_popup();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Switcher) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.switcher_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.switcher_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.switcher_ime_comp.clear();
                            sh.popup.switcher_query.push(ch);
                            sh.on_switcher_filter_changed();
                        }
                    }
                } else if sh.popup.kind == Some(PopupKind::Palette) {
                    if let Some(ch) =
                        decode_utf16_unit(&mut sh.popup.palette_high_surrogate, wp.0 as u32)
                    {
                        if !ch.is_control()
                            && sh.popup.palette_query.chars().count() < MAX_WP_QUERY_CHARS
                        {
                            sh.popup.palette_ime_comp.clear();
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
