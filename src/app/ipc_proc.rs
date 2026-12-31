use std::sync::atomic::Ordering;
use std::time::Instant;

use frostbar::core::config::Config;
use frostbar::core::i18n::strings;
use frostbar::core::state::{
    TIMER_ANIM, TIMER_BRIGHT, WM_APP_DIRTY, WM_AUDIO_NEXT_OUTPUT, WM_AUDIO_TOGGLE_MIC_MUTE,
    WM_AUDIO_TOGGLE_MUTE, WM_BRIGHTNESS_CMD, WM_MEDIA_CMD, WM_OPEN_CHEATSHEET, WM_OPEN_CLIPBOARD,
    WM_OPEN_NOTES, WM_OPEN_OVERVIEW, WM_OPEN_PALETTE, WM_OPEN_SETTINGS, WM_OPEN_SWITCHER,
    WM_OPEN_WALLPAPERS, WM_PICK_COLOR, WM_RELOAD_CONFIG, WM_SWITCHER_CANCEL, WM_SWITCHER_CLOSE,
    WM_SWITCHER_COMMIT, WM_SWITCHER_STEP, WM_SYS_TOGGLE_CMD, WM_TOGGLE_DESKTOP, WM_VOLUME_CMD,
};
use frostbar::core::theme::ThemePreset;
use frostbar::services::actions::SysAction;
use frostbar::services::taskbar;
use frostbar::ui::{self, PopupKind};
use frostbar::wm::{resolve_brightness_target, resolve_volume_target, WmCommand};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    GetClipboardSequenceNumber, RemoveClipboardFormatListener,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, KillTimer, PostQuitMessage, SPI_SETDESKWALLPAPER, WM_CLIPBOARDUPDATE, WM_CLOSE,
    WM_DESTROY, WM_DISPLAYCHANGE, WM_ENDSESSION, WM_SETTINGCHANGE, WM_TIMER,
};

use super::dirty::handle_dirty;
use super::{
    with_shell, CFG_POLL_TICK, CUSTOM_PILL_TICK, LAST_CFG_MTIME, LAST_MINUTE,
    PBT_APMRESUMEAUTOMATIC, TASKBAR_CREATED_MSG, TIMER_CLOCK, WM_DPICHANGED, WM_POWERBROADCAST,
};

pub unsafe extern "system" fn ipc_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> LRESULT {
    let tb_msg = TASKBAR_CREATED_MSG.load(Ordering::Acquire);
    if tb_msg != 0 && msg == tb_msg {
        taskbar::invalidate_taskbar_cache();
        if with_shell(|sh| sh.svc.state.hide_taskbar()).unwrap_or(false) {
            taskbar::set_explorer_taskbar_autohide(true);
            taskbar::set_explorer_taskbar_visible(false);
        }
        return LRESULT(0);
    }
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
        WM_OPEN_CHEATSHEET => {
            with_shell(|sh| sh.open_cheatsheet_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_NOTES => {
            with_shell(|sh| sh.open_notes_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_OVERVIEW => {
            with_shell(|sh| sh.open_overview_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_CLIPBOARD => {
            with_shell(|sh| sh.open_clipboard_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_SETTINGS => {
            with_shell(|sh| sh.open_settings_on_focused_monitor());
            LRESULT(0)
        }
        WM_OPEN_SWITCHER => {
            with_shell(|sh| sh.open_switcher_on_focused_monitor());
            LRESULT(0)
        }
        WM_PICK_COLOR => {
            let rgb_format = wp.0 != 0;
            with_shell(|sh| {
                sh.svc
                    .actions
                    .send(SysAction::PickColorAtCursor { rgb_format });
            });
            LRESULT(0)
        }
        WM_AUDIO_NEXT_OUTPUT => {
            with_shell(|sh| sh.cycle_audio_output());
            LRESULT(0)
        }
        WM_AUDIO_TOGGLE_MUTE => {
            with_shell(|sh| sh.toggle_default_playback_mute());
            LRESULT(0)
        }
        WM_AUDIO_TOGGLE_MIC_MUTE => {
            with_shell(|sh| sh.toggle_default_recording_mute());
            LRESULT(0)
        }
        WM_MEDIA_CMD => {
            with_shell(|sh| {
                let s = strings(sh.svc.state.lang());
                let msg = match wp.0 {
                    0 => {
                        let playing = sh.svc.state.media.read().ok().is_some_and(|m| m.is_playing);
                        sh.svc.media.toggle();
                        if playing {
                            s.media_pause_tip
                        } else {
                            s.media_play_tip
                        }
                    }
                    1 => {
                        sh.svc.media.next();
                        s.media_next_tip
                    }
                    2 => {
                        sh.svc.media.prev();
                        s.media_prev_tip
                    }
                    _ => return,
                };
                sh.svc.state.set_toast(msg, false, 1500);
            });
            LRESULT(0)
        }
        WM_BRIGHTNESS_CMD => {
            let cmd = match wp.0 {
                0 if (0..=100).contains(&lp.0) => WmCommand::SetBrightness(lp.0 as u8),
                1 if (-100..=100).contains(&lp.0) && lp.0 != 0 => {
                    WmCommand::AdjustBrightness(lp.0 as i16)
                }
                _ => return LRESULT(0),
            };
            with_shell(|sh| {
                let cur = sh.svc.state.control.read().ok().and_then(|c| c.brightness);
                if let Some(target) = resolve_brightness_target(cur, &cmd) {
                    sh.svc.actions.send(SysAction::SetBrightness(target));
                }
            });
            LRESULT(0)
        }
        WM_VOLUME_CMD => {
            let cmd = match wp.0 {
                0 if (0..=100).contains(&lp.0) => WmCommand::SetVolume(lp.0 as u8),
                1 if (-100..=100).contains(&lp.0) && lp.0 != 0 => {
                    WmCommand::AdjustVolume(lp.0 as i16)
                }
                _ => return LRESULT(0),
            };
            with_shell(|sh| {
                let cur = sh
                    .svc
                    .state
                    .audio
                    .read()
                    .ok()
                    .and_then(|a| a.default_playback().map(|d| (d.id.clone(), d.volume)));
                if let Some((id, vol)) = cur {
                    if let Some(target) = resolve_volume_target(Some(vol), &cmd) {
                        sh.svc.audio.set_volume(id, target);
                    }
                }
            });
            LRESULT(0)
        }
        WM_SYS_TOGGLE_CMD => {
            if wp.0 == 8 {
                with_shell(|sh| {
                    let next = sh.svc.state.control.read().ok().and_then(|c| {
                        frostbar::services::actions::next_power_plan_guid(&c.power_plans)
                    });
                    if let Some(guid) = next {
                        sh.svc.actions.send(SysAction::SetPowerPlan(guid));
                    }
                });
                return LRESULT(0);
            }
            if matches!(wp.0, 9 | 10) {
                let shuffle = wp.0 == 10;
                with_shell(|sh| {
                    let _ = sh.cycle_wallpaper(shuffle);
                });
                return LRESULT(0);
            }
            if wp.0 == 11 {
                with_shell(|sh| {
                    sh.apply_glass_variant(frostbar::core::theme::glass_variant().next());
                });
                return LRESULT(0);
            }
            if wp.0 == 12 {
                with_shell(|sh| {
                    sh.apply_glass_appearance(frostbar::core::theme::glass_appearance().next());
                });
                return LRESULT(0);
            }
            if wp.0 == 13 {
                with_shell(|sh| {
                    let cur = sh
                        .svc
                        .state
                        .config
                        .read()
                        .map(|c| c.theme.clone())
                        .unwrap_or_default();
                    let next = frostbar::core::theme::ThemePreset::parse(&cur).next();
                    sh.apply_theme(next.as_str());
                });
                return LRESULT(0);
            }
            if wp.0 == 14 {
                with_shell(|sh| {
                    let next = sh.svc.state.lang().toggle();
                    sh.svc.state.set_lang(next);
                    let label = if next == frostbar::core::i18n::Lang::Vi {
                        "Tiếng Việt"
                    } else {
                        "English"
                    };
                    sh.pending_reload_toast = Some(label.to_string());
                    sh.patch_and_reload_config(
                        &["language"],
                        serde_json::Value::String(next.as_str().to_string()),
                    );
                    if sh.popup.kind == Some(PopupKind::Palette) {
                        sh.refresh_palette_entries();
                        sh.render_popup();
                    }
                });
                return LRESULT(0);
            }
            if matches!(wp.0, 15..=18) {
                let kind = match wp.0 {
                    15 => PopupKind::Calendar,
                    16 => PopupKind::Control,
                    17 => PopupKind::System,
                    18 => PopupKind::Media,
                    _ => unreachable!(),
                };
                with_shell(|sh| {
                    if let Some(mon) = sh.focused_or_primary_monitor() {
                        sh.open_popup(kind, mon);
                    }
                });
                return LRESULT(0);
            }
            if wp.0 == 19 {
                with_shell(|sh| sh.close_popup());
                return LRESULT(0);
            }
            if wp.0 == 23 {
                with_shell(|sh| {
                    let enabled = sh
                        .svc
                        .state
                        .config
                        .write()
                        .map(|mut cfg| {
                            cfg.bar_autohide = !cfg.bar_autohide;
                            cfg.bar_autohide
                        })
                        .unwrap_or(false);
                    sh.set_bar_autohide(enabled);
                    let msg = match (sh.svc.state.lang(), enabled) {
                        (frostbar::core::i18n::Lang::Vi, true) => "Tự ẩn thanh bar: Bật",
                        (frostbar::core::i18n::Lang::Vi, false) => "Tự ẩn thanh bar: Tắt",
                        (frostbar::core::i18n::Lang::En, true) => "Bar auto-hide: ON",
                        (frostbar::core::i18n::Lang::En, false) => "Bar auto-hide: OFF",
                    };
                    sh.svc.state.set_toast(msg, false, 1800);
                });
                return LRESULT(0);
            }
            let action = match wp.0 {
                0 => SysAction::ToggleCaffeine,
                1 => SysAction::ToggleDnd,
                2 => SysAction::ToggleBluetooth,
                3 => SysAction::ToggleTheme,
                4 => SysAction::Screenshot,
                5 => SysAction::Notifications,
                6 => SysAction::Settings,
                7 => SysAction::Lock,
                20 => SysAction::RefreshState,
                21 => SysAction::SwitchWindows,
                22 => SysAction::LaunchPath(Config::config_path()),
                _ => return LRESULT(0),
            };
            with_shell(|sh| sh.svc.actions.send(action));
            LRESULT(0)
        }
        WM_TOGGLE_DESKTOP => {
            with_shell(|sh| sh.svc.wm.send_cmd(WmCommand::ToggleDesktop));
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
        WM_SWITCHER_CLOSE => {
            with_shell(|sh| sh.switcher_close_selected());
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
            taskbar::invalidate_taskbar_cache();
            with_shell(|sh| {
                sh.close_popup();
                sh.tooltip.hide();
                sh.osd.hide();
                sh.borders.invalidate_all();
                sh.rebuild_bars();
                sh.svc.wm.send_cmd(WmCommand::DisplayChanged);
            });
            LRESULT(0)
        }
        WM_SETTINGCHANGE => {
            let param_str = if lp.0 != 0 {
                // SAFETY: Windows passes a null-terminated UTF-16 section name in lParam.
                let ptr = lp.0 as *const u16;
                let mut len = 0usize;
                while len < 64 && unsafe { *ptr.add(len) } != 0 {
                    len += 1;
                }
                String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(ptr, len) })
            } else {
                String::new()
            };
            frostbar::surface::refresh_system_accessibility();
            let wp_changed = wp.0 == SPI_SETDESKWALLPAPER.0 as usize
                || param_str.eq_ignore_ascii_case("Wallpaper");
            let visual_changed = wp_changed
                || param_str.is_empty()
                || param_str.eq_ignore_ascii_case("ImmersiveColorSet")
                || param_str.eq_ignore_ascii_case("UserPreferencesMask")
                || param_str.eq_ignore_ascii_case("VisualEffects")
                || param_str.eq_ignore_ascii_case("HighContrast");
            if visual_changed {
                with_shell(|sh| {
                    if wp_changed {
                        match ThemePreset::parse(&sh.svc.state.config_snapshot().theme) {
                            ThemePreset::LiquidGlass => {
                                sh.svc.actions.send(SysAction::RefreshGlassBackdrop(None));
                            }
                            ThemePreset::Wallpaper => {
                                sh.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
                            }
                            _ => {}
                        }
                    }
                    if param_str.eq_ignore_ascii_case("ImmersiveColorSet") {
                        let st = frostbar::ui::local_systemtime();
                        let _ = sh.apply_theme_schedule_at(st.wHour * 60 + st.wMinute);
                    }
                    if wp_changed || param_str.eq_ignore_ascii_case("ImmersiveColorSet") {
                        sh.recapture_popup_backdrop();
                    }
                    sh.sync_borders();
                    sh.render_all_bars();
                    if sh.popup.kind.is_some() {
                        sh.render_popup();
                    }
                });
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            let seq = unsafe { GetClipboardSequenceNumber() };
            if with_shell(|sh| sh.svc.state.consume_self_clipboard_seq(seq)).unwrap_or(false) {
                return LRESULT(0);
            }
            let enabled =
                with_shell(|sh| sh.svc.state.config_snapshot().clipboard_history).unwrap_or(false);
            if enabled {
                if let Some(payload) = super::input::read_clipboard_payload_if_allowed(
                    hwnd,
                    frostbar::core::state::MAX_CLIPBOARD_CHARS,
                ) {
                    with_shell(|sh| match payload {
                        super::input::ClipboardPayload::Text(text) => {
                            if sh.svc.state.record_clipboard_entry_kind(
                                text,
                                frostbar::core::state::ClipboardKind::Text,
                            ) && sh.popup.kind == Some(PopupKind::Clipboard)
                            {
                                sh.render_popup();
                            }
                        }
                        super::input::ClipboardPayload::Files(paths) => {
                            if sh.svc.state.record_clipboard_entry_kind(
                                paths,
                                frostbar::core::state::ClipboardKind::Files,
                            ) && sh.popup.kind == Some(PopupKind::Clipboard)
                            {
                                sh.render_popup();
                            }
                        }
                        super::input::ClipboardPayload::ImagePng(data) => {
                            sh.svc
                                .actions
                                .send(SysAction::IngestClipboardImage { data, is_png: true });
                        }
                        super::input::ClipboardPayload::ImageDib(data) => {
                            sh.svc.actions.send(SysAction::IngestClipboardImage {
                                data,
                                is_png: false,
                            });
                        }
                    });
                }
            }
            LRESULT(0)
        }
        WM_POWERBROADCAST if wp.0 == PBT_APMRESUMEAUTOMATIC => {
            taskbar::invalidate_taskbar_cache();
            with_shell(|sh| {
                sh.close_popup();
                sh.tooltip.hide();
                sh.hide_hover_preview();
                sh.osd.hide();
                sh.borders.invalidate_all();
                sh.rebuild_bars();
                sh.svc.wm.send_cmd(WmCommand::SystemResumed);
            });
            LRESULT(1)
        }
        WM_TIMER => match wp.0 {
            TIMER_CLOCK => {
                if with_shell(|sh| sh.svc.state.hide_taskbar()).unwrap_or(false) {
                    taskbar::set_explorer_taskbar_visible(false);
                }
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
                    sh.borders
                        .evict_idle_scratch(frostbar::ui::borders::BORDER_SCRATCH_IDLE_EVICT);
                    if cfg_changed {
                        sh.apply_config_reload();
                    }
                    let cfg_snap = sh.svc.state.config_snapshot();
                    if cfg_snap.pomodoro.enabled {
                        let ticked = sh.svc.state.pomodoro.write().ok().and_then(|mut p| {
                            if !p.running {
                                return None;
                            }
                            let switched =
                                p.tick(cfg_snap.pomodoro.work_mins, cfg_snap.pomodoro.break_mins);
                            Some(switched)
                        });
                        if let Some(switched) = ticked {
                            if let Some(new_phase) = switched {
                                let msg = match (sh.svc.state.lang(), new_phase) {
                                    (
                                        frostbar::core::i18n::Lang::Vi,
                                        frostbar::core::state::PomodoroPhase::Break,
                                    ) => "Pomodoro: Nghỉ giải lao!",
                                    (frostbar::core::i18n::Lang::Vi, _) => {
                                        "Pomodoro: Quay lại tập trung!"
                                    }
                                    (_, frostbar::core::state::PomodoroPhase::Break) => {
                                        "Pomodoro: Break time!"
                                    }
                                    _ => "Pomodoro: Focus time!",
                                };
                                sh.svc.state.set_toast(msg, false, 4000);
                            }
                            sh.render_all_bars();
                        }
                    }
                    if cfg_snap.custom_pill.enabled {
                        let due = CUSTOM_PILL_TICK.with(|c| {
                            let mut b = c.borrow_mut();
                            let prev = *b;
                            *b = prev.wrapping_add(1);
                            prev == 0
                                || prev.is_multiple_of(cfg_snap.custom_pill.interval_secs.max(5))
                        });
                        if due {
                            frostbar::services::actions::spawn_custom_pill_refresh(
                                sh.svc.state.clone(),
                                cfg_snap.custom_pill.clone(),
                            );
                        }
                    } else {
                        CUSTOM_PILL_TICK.with(|c| *c.borrow_mut() = 0);
                    }
                    if minute_changed {
                        let switched = sh
                            .apply_theme_schedule_at(st.wHour * 60 + st.wMinute)
                            .is_some();
                        if !switched {
                            sh.render_all_bars();
                        }
                        sh.tick_wallpaper_slideshow();
                    }
                    if sh.popup.kind == Some(PopupKind::Calendar) {
                        let expired_toast = sh.svc.state.toast.read().ok().is_some_and(|t| {
                            t.as_ref().is_some_and(|m| Instant::now() >= m.expires_at)
                        });
                        if expired_toast {
                            if let Ok(mut t) = sh.svc.state.toast.write() {
                                *t = None;
                            }
                        }
                        sh.render_popup();
                    }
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
                    sh.tick_bright_timer();
                });
                LRESULT(0)
            }
            TIMER_ANIM => {
                with_shell(|sh| {
                    sh.tick_animations();
                });
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        },
        WM_CLOSE => {
            let _ = KillTimer(hwnd, TIMER_CLOCK);
            let _ = KillTimer(hwnd, TIMER_BRIGHT);
            let _ = KillTimer(hwnd, TIMER_ANIM);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_ENDSESSION => {
            frostbar::wm::win32::unhide_all_tracked();
            taskbar::restore_on_exit();
            let _ = KillTimer(hwnd, TIMER_CLOCK);
            let _ = KillTimer(hwnd, TIMER_BRIGHT);
            let _ = KillTimer(hwnd, TIMER_ANIM);
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                let _ = RemoveClipboardFormatListener(hwnd);
            }
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}
