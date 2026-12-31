use super::*;
use std::time::{Duration, Instant};

use systray_util::SystrayIconAction;

use crate::services::actions::SysAction;

impl UiShell {
    pub fn cycle_audio_output(&mut self) {
        let next = self.svc.state.audio.read().ok().and_then(|a| {
            let id = crate::services::audio::next_audio_output_id(&a.playback)?;
            let name = a
                .playback
                .iter()
                .find(|d| d.id == id)
                .map(|d| d.name.clone())
                .unwrap_or_default();
            Some((id, name))
        });
        let lang = self.svc.state.lang();
        if let Some((id, name)) = next {
            self.svc.audio.set_default(id);
            let msg = if name.is_empty() {
                strings(lang).toast_audio_switched.to_string()
            } else {
                crate::core::i18n::format_audio_switched(lang, &name)
            };
            self.svc.state.set_toast(msg, false, 1800);
        } else {
            let msg = crate::core::i18n::audio_single_output_msg(lang);
            self.svc.state.set_toast(msg, false, 1800);
        }
    }

    pub fn set_control_tab(&mut self, tab: ControlTab) {
        let changed = self.popup.control_tab != tab
            || self.popup.show_out_menu
            || self.popup.show_in_menu
            || self.popup.confirm_power.is_some()
            || self.popup.control_scroll_y != 0.0
            || self.popup.mixer_scroll_y != 0.0;
        self.popup.control_tab = tab;
        self.popup.show_out_menu = false;
        self.popup.show_in_menu = false;
        self.popup.confirm_power = None;
        self.popup.control_scroll_y = 0.0;
        self.popup.control_max_scroll_y = 0.0;
        self.popup.mixer_scroll_y = 0.0;
        if changed {
            self.render_popup();
        }
    }

    pub fn toggle_default_playback_mute(&mut self) {
        let target = self
            .svc
            .state
            .audio
            .read()
            .ok()
            .and_then(|a| a.default_playback().map(|d| (d.id.clone(), !d.is_muted)));
        if let Some((id, mute)) = target {
            self.svc.audio.set_mute(id, mute);
            let msg = crate::core::i18n::audio_mute_msg(self.svc.state.lang(), mute);
            self.svc.state.set_toast(msg, false, 1500);
        }
    }

    pub fn toggle_default_recording_mute(&mut self) {
        let lang = self.svc.state.lang();
        let target = self
            .svc
            .state
            .audio
            .read()
            .ok()
            .and_then(|a| a.default_recording().map(|d| (d.id.clone(), !d.is_muted)));
        if let Some((id, mute)) = target {
            self.svc.audio.set_mute(id, mute);
            let msg = crate::core::i18n::audio_mic_mute_msg(lang, mute);
            self.svc.state.set_toast(msg, false, 1500);
        } else {
            self.svc
                .state
                .set_toast(crate::core::i18n::strings(lang).no_mic_device, true, 1500);
        }
    }

    pub fn handle_action(
        &mut self,
        action: HitAction,
        mon: Option<MonitorInfo>,
        is_right: bool,
        is_middle: bool,
    ) {
        match action {
            HitAction::FocusWorkspace(name) => {
                self.svc.wm.send(format!("focus --workspace {name}"));
                if self.popup.kind == Some(PopupKind::Overview) {
                    self.close_popup();
                }
            }
            HitAction::ToggleTilingDir => {
                self.svc.wm.send("toggle-tiling-direction");
            }
            HitAction::TogglePause => {
                self.svc.wm.send("wm-toggle-pause");
            }
            HitAction::DisableBindingMode(name) => {
                self.svc
                    .wm
                    .send(format!("wm-disable-binding-mode --name {name}"));
            }
            HitAction::FocusWindow(cid) => {
                self.svc.wm.send(format!("focus --container-id {cid}"));
                if matches!(
                    self.popup.kind,
                    Some(PopupKind::System | PopupKind::Switcher)
                ) {
                    self.close_popup();
                }
            }
            HitAction::ToggleBarWindow(hwnd) => {
                self.svc
                    .wm
                    .send_cmd(crate::wm::WmCommand::FocusOrToggleContainerId(hwnd));
            }
            HitAction::PinnedBarApp { pin_idx, hwnd } => {
                if let Some(win_hwnd) = hwnd {
                    self.svc
                        .wm
                        .send_cmd(crate::wm::WmCommand::FocusOrToggleContainerId(win_hwnd));
                } else {
                    self.launch_pinned_app(pin_idx);
                }
            }
            HitAction::OverviewWindow { hwnd } => {
                if is_middle {
                    self.svc.actions.send(SysAction::CloseWindow(hwnd));
                } else {
                    self.svc
                        .wm
                        .send_cmd(crate::wm::WmCommand::FocusContainerId(hwnd));
                    self.close_popup();
                }
            }
            HitAction::OverviewFocusSearch => {
                self.overview_enter_search();
            }
            HitAction::CloseWindow(hwnd) => {
                self.svc.actions.send(SysAction::CloseWindow(hwnd));
            }
            HitAction::NetworkInfo | HitAction::BatteryInfo | HitAction::TryModeInfo => {}
            HitAction::PrivacyMicInfo => {
                if is_right {
                    self.svc
                        .actions
                        .send(SysAction::OpenPrivacySettings { camera: false });
                } else {
                    self.toggle_default_recording_mute();
                }
            }
            HitAction::PrivacyCamInfo => {
                self.svc
                    .actions
                    .send(SysAction::OpenPrivacySettings { camera: true });
            }
            HitAction::PomodoroToggle => {
                let work_mins = self.svc.state.config_snapshot().pomodoro.work_mins;
                if let Ok(mut p) = self.svc.state.pomodoro.write() {
                    p.toggle(work_mins);
                }
                self.render_all_bars();
            }
            HitAction::PomodoroReset => {
                if let Ok(mut p) = self.svc.state.pomodoro.write() {
                    p.reset();
                }
                self.render_all_bars();
            }
            HitAction::CustomPillRefresh => {
                let cfg = self.svc.state.config_snapshot().custom_pill;
                if cfg.enabled {
                    crate::services::actions::spawn_custom_pill_refresh(
                        self.svc.state.clone(),
                        cfg,
                    );
                }
            }
            HitAction::OpenPopup(kind) => {
                if let Some(m) = mon.or_else(|| {
                    self.bars
                        .iter()
                        .find(|b| b.monitor.is_primary)
                        .or_else(|| self.bars.first())
                        .map(|b| b.monitor.clone())
                }) {
                    self.open_popup(kind, m);
                }
            }
            HitAction::ClosePopup => {
                let _ = self.close_popup_restore_focus();
            }
            HitAction::SetControlTab(tab) => self.set_control_tab(tab),
            HitAction::MediaPrev => self.svc.media.prev(),
            HitAction::MediaToggle => self.svc.media.toggle(),
            HitAction::MediaNext => self.svc.media.next(),
            HitAction::MediaToggleShuffle => self.svc.media.toggle_shuffle(),
            HitAction::MediaCycleRepeat => self.svc.media.cycle_repeat(),
            HitAction::MediaSelectSession(id) => {
                let trimmed = id.trim().to_string();
                self.svc.media.select_session(trimmed.clone());
                if let Ok(mut cfg) = self.svc.state.config.write() {
                    cfg.media_preferred_app = trimmed.clone();
                }
                if !self.svc.state.is_try_mode() {
                    let path = crate::core::config::Config::config_path();
                    if crate::core::config::Config::patch_file(
                        &path,
                        &["media_preferred_app"],
                        serde_json::Value::String(trimmed),
                    )
                    .is_ok()
                    {
                        self.svc.state.note_self_config_mtime(
                            crate::core::config::Config::config_mtime(&path),
                        );
                    }
                }
                if self.popup.kind == Some(PopupKind::Media) {
                    self.render_popup();
                }
            }
            HitAction::TogglePlaybackMute => {
                let target = self.svc.state.audio.read().ok().and_then(|a| {
                    let dev = if !self.popup.selected_out_id.is_empty()
                        && self.popup.kind == Some(PopupKind::Control)
                    {
                        a.playback
                            .iter()
                            .find(|d| d.id == self.popup.selected_out_id)
                            .or_else(|| a.default_playback())
                    } else {
                        a.default_playback()
                    };
                    dev.map(|d| (d.id.clone(), !d.is_muted))
                });
                if let Some((id, mute)) = target {
                    self.svc.audio.set_mute(id, mute);
                }
            }
            HitAction::ToggleRecordingMute => {
                let target = self.svc.state.audio.read().ok().and_then(|a| {
                    let dev = a
                        .recording
                        .iter()
                        .find(|d| d.id == self.popup.selected_in_id)
                        .or_else(|| a.default_recording());
                    dev.map(|d| (d.id.clone(), !d.is_muted))
                });
                if let Some((id, mute)) = target {
                    self.svc.audio.set_mute(id, mute);
                }
            }
            HitAction::SelectPlaybackDevice(id) => {
                self.svc.audio.set_default(id.clone());
                self.popup.selected_out_id = id;
                self.popup.show_out_menu = false;
                self.render_popup();
            }
            HitAction::SelectRecordingDevice(id) => {
                self.svc.audio.set_default(id.clone());
                self.popup.selected_in_id = id;
                self.popup.show_in_menu = false;
                self.render_popup();
            }
            HitAction::ToggleOutDeviceMenu => {
                self.popup.show_out_menu = !self.popup.show_out_menu;
                self.popup.show_in_menu = false;
                self.render_popup();
            }
            HitAction::ToggleInDeviceMenu => {
                self.popup.show_in_menu = !self.popup.show_in_menu;
                self.popup.show_out_menu = false;
                self.render_popup();
            }
            HitAction::ToggleAppSessionMute(id) => {
                let next = if let Ok(mut a) = self.svc.state.audio.write() {
                    a.sessions.iter_mut().find(|s| s.id == id).map(|sess| {
                        sess.is_muted = !sess.is_muted;
                        sess.is_muted
                    })
                } else {
                    None
                };
                if let Some(next_mute) = next {
                    self.svc.audio.set_session_mute(id, next_mute);
                }
                self.render_popup();
            }
            HitAction::MixerAppRow(_) => {}
            HitAction::SwitcherToggleScope => {
                self.switcher_toggle_scope();
            }
            HitAction::SwitcherCloseWindow(hwnd) => {
                self.switcher_close_hwnd(hwnd);
            }
            HitAction::DismissControlMenus => {
                self.popup.show_out_menu = false;
                self.popup.show_in_menu = false;
                self.render_popup();
            }
            HitAction::ConsumeClick => {}
            HitAction::ToggleTray => {} // handled in main with specific bar index
            HitAction::TrayClick(id) => {
                let act = if is_right {
                    SystrayIconAction::RightClick
                } else if is_middle {
                    SystrayIconAction::MiddleClick
                } else {
                    SystrayIconAction::LeftClick
                };
                self.svc.tray.send(id, act);
            }
            HitAction::ToggleBluetooth => self.svc.actions.send(SysAction::ToggleBluetooth),
            HitAction::ToggleCaffeine => self.svc.actions.send(SysAction::ToggleCaffeine),
            HitAction::ToggleDnd => self.svc.actions.send(SysAction::ToggleDnd),
            HitAction::ToggleTheme => {
                self.svc.actions.send(SysAction::ToggleTheme);
            }
            HitAction::Screenshot => {
                self.svc.actions.send(SysAction::Screenshot);
                self.close_popup();
            }
            HitAction::Notifications => {
                let was_popup = self.popup.kind.is_some();
                if was_popup {
                    self.close_popup();
                }
                self.svc.actions.send(SysAction::Notifications);
            }
            HitAction::Settings => {
                self.svc.actions.send(SysAction::Settings);
                self.close_popup();
            }
            HitAction::SwitchWindows => {
                self.svc.actions.send(SysAction::SwitchWindows);
                self.close_popup();
            }
            HitAction::SetPowerPlan(guid) => self.svc.actions.send(SysAction::SetPowerPlan(guid)),
            HitAction::PowerConfirm(op) => {
                let confirmed = self
                    .popup
                    .confirm_power
                    .is_some_and(|(cur, at)| cur == op && at.elapsed() < Duration::from_secs(4));
                if confirmed {
                    self.popup.confirm_power = None;
                    self.svc.actions.send(op.to_sys_action());
                    if matches!(op, PowerOp::Lock | PowerOp::Sleep) {
                        self.close_popup();
                    }
                } else {
                    self.popup.confirm_power = Some((op, Instant::now()));
                    self.render_popup();
                }
            }
            HitAction::Slider(kind, rect) => {
                self.popup.dragging_slider = Some((kind, rect));
            }
            HitAction::CalShiftMonth(delta) => {
                let min_total = crate::ui::popups::calendar::MIN_CAL_YEAR * 12;
                let max_total = crate::ui::popups::calendar::MAX_CAL_YEAR * 12 + 11;
                let total = (self.popup.cal_year * 12 + (self.popup.cal_month as i32 - 1) + delta)
                    .clamp(min_total, max_total);
                self.popup.cal_year = total / 12;
                self.popup.cal_month = (total % 12 + 1) as u32;
                self.render_popup();
            }
            HitAction::CalToday => {
                let (y, m, d) = local_ymd();
                self.popup.cal_year = y;
                self.popup.cal_month = m;
                self.popup.cal_selected = (y, m, d);
                self.popup.cal_notes_scroll_y = 0.0;
                self.render_popup();
            }
            HitAction::CalSelectDate(y, m, d) => {
                self.popup.cal_year = y;
                self.popup.cal_month = m;
                self.popup.cal_selected = (y, m, d);
                self.popup.cal_notes_scroll_y = 0.0;
                self.render_popup();
            }
            HitAction::CalAddNote => {
                self.calendar_commit_note();
            }
            HitAction::CalDeleteNote(idx) => {
                self.calendar_delete_note(idx);
            }
            HitAction::WpFocusSearch => {
                self.wp_focus_search();
            }
            HitAction::WpRefresh => {
                let _ = self.svc.wallpapers.scan(true);
                self.popup.wp_bmps.clear();
                self.svc.wallpapers.clear_memory_cache();
                self.on_wp_filter_changed();
            }
            HitAction::WpSelectFolder(folder) => {
                self.popup.wp_folder = folder;
                self.popup.wp_search_focused = false;
                self.popup.wp_ime_comp.clear();
                self.popup.wp_high_surrogate = None;
                crate::ui::ime::cancel_composition(self.popup_hwnd);
                self.on_wp_filter_changed();
            }
            HitAction::WpApply(item) => {
                self.popup.wp_active_path = Some(item.full_path.clone());
                self.note_manual_wallpaper(item.full_path.clone());
                self.svc
                    .actions
                    .send(SysAction::SetWallpaper(item.full_path));
                if self.popup.kind == Some(PopupKind::Wallpapers) {
                    self.render_popup();
                }
            }
            HitAction::WpLoadMore => {
                self.popup.wp_limit += crate::ui::popups::wallpapers::WP_PAGE_SIZE;
                self.render_popup();
            }
            HitAction::PaletteRun(idx) => {
                self.run_palette_entry(idx);
            }
            HitAction::PaletteTogglePin(idx) => {
                self.palette_toggle_pin(idx);
            }
            HitAction::PaletteDeleteClip(idx) => {
                self.palette_delete_clip(idx);
            }
            HitAction::ClipboardCopy(text) => {
                self.paste_clipboard_key(text);
            }
            HitAction::ClipboardPin(text) => {
                self.svc.state.toggle_clipboard_pin(&text);
                self.render_popup();
            }
            HitAction::ClipboardDelete(text) => {
                if self.svc.state.delete_clipboard_entry(&text) {
                    let new_len = self.clipboard_filtered_entries().len();
                    if new_len == 0 {
                        self.popup.clip_selected = 0;
                        self.popup.clip_scroll = 0;
                    } else {
                        self.popup.clip_selected = self.popup.clip_selected.min(new_len - 1);
                    }
                    self.render_popup();
                }
            }
            HitAction::ClipboardClearAll => {
                self.clipboard_clear_all();
            }
            HitAction::ToggleNoteCheck(line_idx) => {
                self.toggle_note_checkbox(line_idx);
            }
            HitAction::NotesCopy => {
                let text = crate::ui::ime::effective_query(
                    &self.popup.notes_text,
                    &self.popup.notes_ime_comp,
                );
                if !text.is_empty() {
                    self.svc.actions.send(SysAction::CopyText(text));
                    let msg = crate::core::i18n::strings(self.svc.state.lang()).toast_copied;
                    self.svc.state.set_toast(msg, false, 1600);
                }
            }
            HitAction::SetSettingsTab(tab) => {
                if self.popup.settings_tab != tab {
                    self.popup.settings_tab = tab;
                    self.popup.settings_scroll_y = 0.0;
                    self.popup.settings_max_scroll_y = 0.0;
                    self.render_popup();
                }
            }
            HitAction::SetSystemTab(tab) => {
                if self.popup.sys_tab != tab {
                    self.popup.sys_tab = tab;
                    self.render_popup();
                }
            }
            HitAction::ToggleConfigBool(path, value) => {
                self.patch_and_reload_config(path, serde_json::Value::Bool(value));
            }
            HitAction::SetConfigString(path, value) => {
                self.patch_and_reload_config(path, serde_json::Value::String(value.to_string()));
            }
            HitAction::OpenConfigFile => {
                self.svc.actions.send(SysAction::LaunchPath(
                    crate::core::config::Config::config_path(),
                ));
                self.close_popup();
            }
        }
    }

    fn window_process_name(&self, win_hwnd: isize) -> Option<String> {
        self.svc.state.wm.read().ok().and_then(|wm| {
            wm.monitors
                .iter()
                .flat_map(|m| &m.workspaces)
                .flat_map(|ws| &ws.windows)
                .find(|w| w.handle == win_hwnd)
                .map(|w| w.process_name.clone())
        })
    }

    pub fn launch_new_window_for_hwnd(&mut self, win_hwnd: isize) {
        let Some(exe) = crate::ui::popups::app_icon::query_window_exe_path(win_hwnd) else {
            return;
        };
        let proc_name = self.window_process_name(win_hwnd).unwrap_or_default();
        if is_uwp_host_or_package(&proc_name, Some(&exe)) {
            return;
        }
        self.svc
            .actions
            .send(SysAction::LaunchPath(std::path::PathBuf::from(exe)));
    }

    pub fn launch_pinned_app(&mut self, pin_idx: usize) {
        let Some(pin) = self
            .svc
            .state
            .config_snapshot()
            .pinned_apps
            .into_iter()
            .nth(pin_idx)
        else {
            return;
        };
        if !pin.command.trim().is_empty() {
            self.svc
                .actions
                .send(SysAction::LaunchPath(std::path::PathBuf::from(pin.command)));
        }
    }

    pub fn pin_window_to_bar(&mut self, win_hwnd: isize) {
        let Some(proc_name) = self
            .window_process_name(win_hwnd)
            .filter(|p| !p.trim().is_empty())
        else {
            return;
        };
        let exe_path = crate::ui::popups::app_icon::query_window_exe_path(win_hwnd);
        let pin = match resolve_pin_entry(&proc_name, exe_path.as_deref()) {
            Ok(pin) => pin,
            Err(PinRejectReason::UnsupportedUwp) => {
                self.svc.state.set_toast(
                    pin_uwp_unsupported_toast(self.svc.state.lang()),
                    true,
                    2400,
                );
                return;
            }
            Err(PinRejectReason::EmptyProcess) => return,
        };
        let mut pins = self.svc.state.config_snapshot().pinned_apps;
        if pins
            .iter()
            .any(|p| crate::core::config::process_stem_eq(&p.process, &pin.process))
            || pins.len() >= crate::core::config::MAX_PINNED_APPS
        {
            return;
        }
        let label = pin.label.clone();
        pins.push(pin);
        if let Ok(val) = serde_json::to_value(&pins) {
            self.pending_reload_toast = Some(crate::core::i18n::format_pinned_toast(
                self.svc.state.lang(),
                &label,
                true,
            ));
            self.patch_and_reload_config(&["pinned_apps"], val);
        }
    }

    pub fn unpin_bar_app(&mut self, pin_idx: usize) {
        let mut pins = self.svc.state.config_snapshot().pinned_apps;
        if pin_idx >= pins.len() {
            return;
        }
        let removed = pins.remove(pin_idx);
        let label = if removed.label.is_empty() {
            crate::core::config::normalize_process_stem(&removed.process)
        } else {
            removed.label
        };
        if let Ok(val) = serde_json::to_value(&pins) {
            self.pending_reload_toast = Some(crate::core::i18n::format_pinned_toast(
                self.svc.state.lang(),
                &label,
                false,
            ));
            self.patch_and_reload_config(&["pinned_apps"], val);
        }
    }

    pub fn reorder_pinned_app(&mut self, from: usize, to: usize) {
        let mut pins = self.svc.state.config_snapshot().pinned_apps;
        if from == to || from >= pins.len() || to >= pins.len() {
            return;
        }
        let item = pins.remove(from);
        pins.insert(to, item);
        if let Ok(val) = serde_json::to_value(&pins) {
            self.patch_and_reload_config(&["pinned_apps"], val);
        }
    }

    pub fn toggle_bar_autohide(&mut self) {
        let enabled = !self.svc.state.config_snapshot().bar_autohide;
        let msg = bar_autohide_toast(self.svc.state.lang(), enabled);
        self.pending_reload_toast = Some(msg.to_string());
        self.patch_and_reload_config(&["bar_autohide"], serde_json::Value::Bool(enabled));
    }

    pub fn patch_and_reload_config(&mut self, key_path: &[&str], value: serde_json::Value) {
        let cur = self.svc.state.config_snapshot();
        let path = crate::core::config::Config::config_path();
        match persist_config_patch(self.svc.state.is_try_mode(), &cur, &path, key_path, value) {
            PatchConfigOutcome::Memory(next) => {
                if key_path == ["theme"] {
                    self.pending_manual_theme = true;
                } else if key_path == ["glass_appearance"] {
                    self.pending_manual_appearance = true;
                }
                self.apply_loaded_config(*next);
            }
            PatchConfigOutcome::Disk => {
                if key_path == ["theme"] {
                    self.pending_manual_theme = true;
                } else if key_path == ["glass_appearance"] {
                    self.pending_manual_appearance = true;
                }
                let ipc = self
                    .svc
                    .state
                    .ipc_hwnd
                    .load(std::sync::atomic::Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = windows::Win32::UI::WindowsAndMessaging::PostMessageW(
                            HWND(ipc as _),
                            crate::core::state::WM_RELOAD_CONFIG,
                            windows::Win32::Foundation::WPARAM(0),
                            windows::Win32::Foundation::LPARAM(0),
                        );
                    }
                } else {
                    self.apply_config_reload();
                }
            }
            PatchConfigOutcome::Error(err) => {
                self.pending_reload_toast = None;
                self.svc.state.set_toast(err, true, 3000);
            }
        }
    }

    pub fn update_slider_at(&mut self, x: f32) {
        let Some((kind, rect)) = self.popup.dragging_slider.clone() else {
            return;
        };
        let w = (rect.right - rect.left).max(1.0);
        let pct = (((x - rect.left) / w) * 100.0).round().clamp(0.0, 100.0) as u8;
        match kind {
            SliderKind::Brightness => {
                if let Ok(mut c) = self.svc.state.control.write() {
                    c.brightness = Some(pct);
                }
                self.popup.pending_brightness =
                    Some((pct, Instant::now() + Duration::from_millis(80)));
                self.ensure_bright_timer();
                self.render_popup();
            }
            SliderKind::PlaybackVol => {
                let id = self.svc.state.audio.read().ok().and_then(|a| {
                    a.playback
                        .iter()
                        .find(|d| d.id == self.popup.selected_out_id)
                        .or_else(|| a.default_playback())
                        .map(|d| d.id.clone())
                });
                if let Some(id) = id {
                    if let Ok(mut a) = self.svc.state.audio.write() {
                        if let Some(d) = a.playback.iter_mut().find(|d| d.id == id) {
                            d.volume = pct;
                        }
                    }
                    self.svc.audio.set_volume(id, pct);
                    self.render_popup();
                }
            }
            SliderKind::RecordingVol => {
                let id = self.svc.state.audio.read().ok().and_then(|a| {
                    a.recording
                        .iter()
                        .find(|d| d.id == self.popup.selected_in_id)
                        .or_else(|| a.default_recording())
                        .map(|d| d.id.clone())
                });
                if let Some(id) = id {
                    if let Ok(mut a) = self.svc.state.audio.write() {
                        if let Some(d) = a.recording.iter_mut().find(|d| d.id == id) {
                            d.volume = pct;
                        }
                    }
                    self.svc.audio.set_volume(id, pct);
                    self.render_popup();
                }
            }
            SliderKind::MediaSeek => {
                let duration = self
                    .svc
                    .state
                    .media
                    .read()
                    .map(|m| m.duration_ms)
                    .unwrap_or(0);
                if duration > 0 {
                    let target_ms = ((pct as f64 / 100.0) * duration as f64).round() as u64;
                    let target_ms = target_ms.min(duration);
                    if let Ok(mut m) = self.svc.state.media.write() {
                        m.position_ms = target_ms;
                    }
                    self.svc.media.seek_ms(target_ms);
                    self.render_popup();
                }
            }
            SliderKind::AppSession(id) => {
                if let Ok(mut a) = self.svc.state.audio.write() {
                    if let Some(sess) = a.sessions.iter_mut().find(|s| s.id == id) {
                        sess.volume = pct;
                    }
                }
                self.svc.audio.set_session_volume(id, pct);
                self.render_popup();
            }
        }
    }

    pub fn adjust_app_session_volume(&mut self, id: &str, wheel_delta: i16) {
        let update = self.svc.state.audio.write().ok().and_then(|mut a| {
            crate::ui::popups::control::apply_session_wheel(&mut a, id, wheel_delta)
        });
        let Some((next, vol_changed, unmute)) = update else {
            return;
        };
        if vol_changed {
            self.svc.audio.set_session_volume(id.to_string(), next);
        }
        if unmute {
            self.svc.audio.set_session_mute(id.to_string(), false);
        }
        if vol_changed || unmute {
            self.render_popup();
        }
    }

    pub fn seek_media_delta(&mut self, delta_ms: i64) {
        if delta_ms == 0 {
            return;
        }
        let target = if let Ok(mut m) = self.svc.state.media.write() {
            if m.title.is_empty() || !m.can_seek {
                return;
            }
            let Some(next) = crate::ui::popups::media::step_media_position_ms(
                m.position_ms,
                m.duration_ms,
                delta_ms,
            ) else {
                return;
            };
            if next == m.position_ms {
                return;
            }
            m.position_ms = next;
            next
        } else {
            return;
        };
        self.svc.media.seek_ms(target);
        self.render_popup();
    }

    pub fn handle_media_key(&mut self, action: crate::ui::popups::media::MediaKeyAction) {
        use crate::ui::popups::media::MediaKeyAction;
        let Ok(guard) = self.svc.state.media.read() else {
            return;
        };
        if guard.title.is_empty() {
            return;
        }
        let (can_prev, can_next) = (guard.can_prev, guard.can_next);
        drop(guard);
        match action {
            MediaKeyAction::Toggle => self.svc.media.toggle(),
            MediaKeyAction::Prev => {
                if can_prev {
                    self.svc.media.prev();
                }
            }
            MediaKeyAction::Next => {
                if can_next {
                    self.svc.media.next();
                }
            }
            MediaKeyAction::SeekDelta(delta_ms) => self.seek_media_delta(delta_ms),
            MediaKeyAction::ToggleShuffle => self.svc.media.toggle_shuffle(),
            MediaKeyAction::CycleRepeat => self.svc.media.cycle_repeat(),
        }
    }
}

fn bar_autohide_toast(lang: crate::core::i18n::Lang, enabled: bool) -> &'static str {
    match (lang, enabled) {
        (crate::core::i18n::Lang::Vi, true) => "Tự ẩn thanh bar: Bật",
        (crate::core::i18n::Lang::Vi, false) => "Tự ẩn thanh bar: Tắt",
        (crate::core::i18n::Lang::En, true) => "Bar auto-hide: ON",
        (crate::core::i18n::Lang::En, false) => "Bar auto-hide: OFF",
    }
}

fn pin_uwp_unsupported_toast(lang: crate::core::i18n::Lang) -> &'static str {
    match lang {
        crate::core::i18n::Lang::Vi => "Không thể ghim ứng dụng UWP này",
        crate::core::i18n::Lang::En => "Cannot pin this UWP app",
    }
}

#[derive(Debug, PartialEq, Eq)]
enum PinRejectReason {
    EmptyProcess,
    UnsupportedUwp,
}

fn is_uwp_host_or_package(proc_name: &str, exe_path: Option<&str>) -> bool {
    if crate::core::config::normalize_process_stem(proc_name) == "applicationframehost" {
        return true;
    }
    exe_path.is_some_and(|exe| {
        crate::ui::popups::app_icon::is_application_frame_host_path(exe)
            || crate::ui::popups::app_icon::is_windows_apps_package_path(exe)
    })
}

fn resolve_pin_entry(
    proc_name: &str,
    exe_path: Option<&str>,
) -> Result<crate::core::config::PinnedAppConfig, PinRejectReason> {
    if proc_name.trim().is_empty() {
        return Err(PinRejectReason::EmptyProcess);
    }
    if is_uwp_host_or_package(proc_name, exe_path) {
        return Err(PinRejectReason::UnsupportedUwp);
    }
    let command = exe_path
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(proc_name)
        .to_string();
    let label = crate::core::config::normalize_process_stem(proc_name);
    Ok(crate::core::config::PinnedAppConfig {
        process: proc_name.to_string(),
        command,
        label,
    })
}

enum PatchConfigOutcome {
    Memory(Box<crate::core::config::Config>),
    Disk,
    Error(String),
}

fn persist_config_patch(
    try_mode: bool,
    current: &crate::core::config::Config,
    path: &std::path::Path,
    key_path: &[&str],
    value: serde_json::Value,
) -> PatchConfigOutcome {
    if try_mode {
        let Ok(raw) = serde_json::to_string(current) else {
            return PatchConfigOutcome::Error("serialize failed".into());
        };
        let patched = match crate::core::config::patch_config_json(&raw, key_path, value) {
            Ok(s) => s,
            Err(err) => return PatchConfigOutcome::Error(err),
        };
        let Ok(mut next) = serde_json::from_str::<crate::core::config::Config>(&patched) else {
            return PatchConfigOutcome::Error("parse failed".into());
        };
        next.normalize();
        next.hide_taskbar = false;
        return PatchConfigOutcome::Memory(Box::new(next));
    }
    match crate::core::config::Config::patch_file(path, key_path, value) {
        Ok(()) => PatchConfigOutcome::Disk,
        Err(err) => PatchConfigOutcome::Error(err),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::Config;
    use crate::core::i18n::Lang;

    #[test]
    fn bar_autohide_toast_en_and_vi() {
        assert_eq!(bar_autohide_toast(Lang::En, true), "Bar auto-hide: ON");
        assert_eq!(bar_autohide_toast(Lang::En, false), "Bar auto-hide: OFF");
        assert_eq!(bar_autohide_toast(Lang::Vi, true), "Tự ẩn thanh bar: Bật");
        assert_eq!(bar_autohide_toast(Lang::Vi, false), "Tự ẩn thanh bar: Tắt");
    }

    #[test]
    fn pin_uwp_unsupported_toast_en_and_vi() {
        assert_eq!(
            pin_uwp_unsupported_toast(Lang::En),
            "Cannot pin this UWP app"
        );
        assert_eq!(
            pin_uwp_unsupported_toast(Lang::Vi),
            "Không thể ghim ứng dụng UWP này"
        );
    }

    #[test]
    fn resolve_pin_entry_distinguishes_win32_alias_and_uwp() {
        // Normal Win32 window pins with resolved exe path and lowercase stem label.
        let win32 = resolve_pin_entry("Notepad.exe", Some(r"C:\Windows\System32\notepad.exe"))
            .expect("Win32 app should be pinnable");
        assert_eq!(win32.process, "Notepad.exe");
        assert_eq!(win32.command, r"C:\Windows\System32\notepad.exe");
        assert_eq!(win32.label, "notepad");

        // Win32 window without exe path (e.g. elevated/UIPI) falls back to process name.
        let no_exe = resolve_pin_entry("regedit", None).expect("fallback should pin");
        assert_eq!(no_exe.command, "regedit");
        assert_eq!(no_exe.label, "regedit");

        // App Execution Alias in %LOCALAPPDATA%\Microsoft\WindowsApps stays pinnable.
        let alias = resolve_pin_entry(
            "wt",
            Some(r"C:\Users\demo\AppData\Local\Microsoft\WindowsApps\wt.exe"),
        )
        .expect("App Execution Alias should be pinnable");
        assert_eq!(
            alias.command,
            r"C:\Users\demo\AppData\Local\Microsoft\WindowsApps\wt.exe"
        );

        // UWP / ApplicationFrameHost variants are rejected instead of colliding on host name.
        assert_eq!(
            resolve_pin_entry(
                "ApplicationFrameHost",
                Some(r"C:\Windows\System32\ApplicationFrameHost.exe")
            ),
            Err(PinRejectReason::UnsupportedUwp)
        );
        assert_eq!(
            resolve_pin_entry(
                "ApplicationFrameHost.exe",
                Some(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe")
            ),
            Err(PinRejectReason::UnsupportedUwp)
        );
        assert_eq!(
            resolve_pin_entry("ApplicationFrameHost", None),
            Err(PinRejectReason::UnsupportedUwp)
        );
        assert_eq!(
            resolve_pin_entry(
                "CalculatorApp",
                Some(
                    r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.0\CalculatorApp.exe"
                )
            ),
            Err(PinRejectReason::UnsupportedUwp)
        );
        assert_eq!(
            resolve_pin_entry(
                "OtherHost",
                Some(r"C:\WINDOWS\system32\ApplicationFrameHost.exe")
            ),
            Err(PinRejectReason::UnsupportedUwp)
        );
        assert_eq!(
            resolve_pin_entry("   ", None),
            Err(PinRejectReason::EmptyProcess)
        );

        // launch_new_window_for_hwnd shares the exact same predicate.
        assert!(is_uwp_host_or_package(
            "ApplicationFrameHost",
            Some(r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe")
        ));
        assert!(is_uwp_host_or_package(
            "CalculatorApp",
            Some(
                r"C:\Program Files\WindowsApps\Microsoft.WindowsCalculator_11.0\CalculatorApp.exe"
            )
        ));
        assert!(!is_uwp_host_or_package(
            "notepad",
            Some(r"C:\Windows\System32\notepad.exe")
        ));
    }

    #[test]
    fn bar_autohide_persists_on_disk_and_skips_disk_in_try_mode() {
        let dir =
            std::env::temp_dir().join(format!("frostbar-s05-autohide-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("config.json");
        let initial = r#"{"bar_autohide":false,"theme":"frost"}"#;
        std::fs::write(&cfg_path, initial).expect("seed config");

        let mut cur = Config {
            bar_autohide: false,
            hide_taskbar: true,
            ..Default::default()
        };

        // In --try mode, toggling bar_autohide stays in memory and never touches disk.
        match persist_config_patch(
            true,
            &cur,
            &cfg_path,
            &["bar_autohide"],
            serde_json::Value::Bool(true),
        ) {
            PatchConfigOutcome::Memory(next) => {
                assert!(next.bar_autohide);
                assert!(!next.hide_taskbar);
                cur = *next;
            }
            _ => panic!("expected Memory outcome in --try mode"),
        }
        assert_eq!(
            std::fs::read_to_string(&cfg_path).expect("read unchanged config"),
            initial
        );
        // Subsequent unrelated --try patch retains bar_autohide.
        match persist_config_patch(
            true,
            &cur,
            &cfg_path,
            &["theme"],
            serde_json::Value::String("liquid-glass".into()),
        ) {
            PatchConfigOutcome::Memory(next) => {
                assert!(next.bar_autohide);
                assert_eq!(next.theme, "liquid-glass");
            }
            _ => panic!("expected Memory outcome on second --try patch"),
        }

        // In normal mode, toggling bar_autohide writes disk so later reloads keep it.
        assert!(matches!(
            persist_config_patch(
                false,
                &Config::default(),
                &cfg_path,
                &["bar_autohide"],
                serde_json::Value::Bool(true),
            ),
            PatchConfigOutcome::Disk
        ));
        assert!(matches!(
            persist_config_patch(
                false,
                &Config::default(),
                &cfg_path,
                &["theme"],
                serde_json::Value::String("liquid-glass".into()),
            ),
            PatchConfigOutcome::Disk
        ));
        let saved: Config =
            serde_json::from_str(&std::fs::read_to_string(&cfg_path).expect("read saved config"))
                .expect("parse saved config");
        assert!(saved.bar_autohide);
        assert_eq!(saved.theme, "liquid-glass");

        // Corrupt JSON surfaces an error instead of overwriting silently.
        std::fs::write(&cfg_path, "{invalid").expect("write corrupt json");
        assert!(matches!(
            persist_config_patch(
                false,
                &Config::default(),
                &cfg_path,
                &["bar_autohide"],
                serde_json::Value::Bool(false),
            ),
            PatchConfigOutcome::Error(_)
        ));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
