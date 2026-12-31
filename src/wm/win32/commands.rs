// Command queue draining, session persistence, and WmCommand dispatch.
use super::*;

impl super::WmRuntime {
    pub(super) fn drain_commands(&mut self) -> bool {
        let mut quit = false;
        while let Ok(cmd) = self.rx.try_recv() {
            if self.handle_command(cmd) {
                quit = true;
            }
        }
        quit
    }

    fn persist_session(&self) {
        if self.state.is_try_mode() {
            return;
        }
        let snap = crate::wm::session::capture_session(&self.tree);
        let path = crate::wm::session::session_path();
        let _ = crate::wm::session::save_session(&path, &snap);
    }

    fn restore_minimized_hwnd(&mut self, raw: isize) {
        unmark_hidden(raw);
        self.restore_owned_companions_for(raw);
        self.last_placed_rects.remove(&raw);
        unsafe {
            let _ = ShowWindow(HWND(raw as _), SW_RESTORE);
        }
    }

    fn is_frostbar_window(hwnd: HWND) -> bool {
        let cls = get_window_class(hwnd);
        cls.as_bytes()
            .get(..8)
            .is_some_and(|p| p.eq_ignore_ascii_case(b"frostbar"))
    }

    pub(super) fn apply_window_opacity(&mut self, raw: isize, pct: u8) {
        if raw == 0 || self.ignored_uipi.contains(&raw) {
            return;
        }
        let hwnd = HWND(raw as _);
        if !unsafe { IsWindow(hwnd).as_bool() } || Self::is_frostbar_window(hwnd) {
            self.opacity_modified.remove(&raw);
            return;
        }
        let clamped = pct.clamp(
            crate::wm::tree::MIN_OPACITY_PCT,
            crate::wm::tree::MAX_OPACITY_PCT,
        );
        if clamped >= crate::wm::tree::MAX_OPACITY_PCT {
            if let Some(added_layered) = self.opacity_modified.remove(&raw) {
                unsafe {
                    if added_layered {
                        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                        let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as i32);
                    } else {
                        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                    }
                }
            }
            return;
        }
        let alpha = crate::wm::tree::opacity_pct_to_alpha(clamped);
        let added_layered = match self.opacity_modified.get(&raw).copied() {
            Some(prev) => prev,
            None => unsafe {
                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                if (ex & WS_EX_LAYERED.0) == 0 {
                    let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, (ex | WS_EX_LAYERED.0) as i32);
                    true
                } else {
                    false
                }
            },
        };
        let res = unsafe { SetLayeredWindowAttributes(hwnd, COLORREF(0), alpha, LWA_ALPHA) };
        if res.is_ok() {
            self.opacity_modified.insert(raw, added_layered);
        } else if !self.opacity_modified.contains_key(&raw) && added_layered {
            // Roll back WS_EX_LAYERED if setting alpha failed (e.g. UIPI).
            unsafe {
                let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
                let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, (ex & !WS_EX_LAYERED.0) as i32);
            }
        }
    }

    pub(super) fn apply_window_topmost(&mut self, raw: isize, topmost: bool) {
        if raw == 0 || self.ignored_uipi.contains(&raw) {
            return;
        }
        let hwnd = HWND(raw as _);
        if !unsafe { IsWindow(hwnd).as_bool() } || Self::is_frostbar_window(hwnd) {
            self.topmost_by_us.remove(&raw);
            return;
        }
        let insert_after = if topmost {
            HWND_TOPMOST
        } else {
            HWND_NOTOPMOST
        };
        let res = unsafe {
            SetWindowPos(
                hwnd,
                insert_after,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            )
        };
        if res.is_ok() {
            if topmost {
                self.topmost_by_us.insert(raw);
            } else {
                self.topmost_by_us.remove(&raw);
            }
        }
    }

    pub(super) fn restore_window_effects(&mut self) {
        let opacity_hwnds: Vec<isize> = self.opacity_modified.keys().copied().collect();
        for raw in opacity_hwnds {
            self.apply_window_opacity(raw, crate::wm::tree::MAX_OPACITY_PCT);
        }
        let topmost_hwnds: Vec<isize> = self.topmost_by_us.iter().copied().collect();
        for raw in topmost_hwnds {
            self.apply_window_topmost(raw, false);
        }
    }

    pub(super) fn handle_command(&mut self, cmd: WmCommand) -> bool {
        match cmd {
            WmCommand::Shutdown => {
                self.clear_alt_drag(false);
                self.persist_session();
                self.restore_window_effects();
                unhide_all_tracked();
                return true;
            }
            WmCommand::WmExit => {
                self.clear_alt_drag(false);
                self.persist_session();
                self.restore_window_effects();
                unhide_all_tracked();
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                return true;
            }
            WmCommand::OpenWallpapers => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_WALLPAPERS, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenPalette => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_OPEN_PALETTE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenCheatsheet => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_CHEATSHEET, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenNotes => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_OPEN_NOTES, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenOverview => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_OVERVIEW, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenClipboard => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_CLIPBOARD, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenQuickSettings => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenSwitcher => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_SWITCHER, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::PickColor { rgb } => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_PICK_COLOR,
                            WPARAM(rgb as usize),
                            LPARAM(0),
                        );
                    }
                }
            }
            WmCommand::CycleAudioOutput => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_AUDIO_NEXT_OUTPUT,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            WmCommand::ToggleMute => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_AUDIO_TOGGLE_MUTE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            WmCommand::ToggleMicMute => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_AUDIO_TOGGLE_MIC_MUTE,
                            WPARAM(0),
                            LPARAM(0),
                        );
                    }
                }
            }
            WmCommand::MediaToggle | WmCommand::MediaNext | WmCommand::MediaPrev => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    let code = match cmd {
                        WmCommand::MediaToggle => 0,
                        WmCommand::MediaNext => 1,
                        WmCommand::MediaPrev => 2,
                        _ => unreachable!(),
                    };
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_MEDIA_CMD, WPARAM(code), LPARAM(0));
                    }
                }
            }
            WmCommand::SetBrightness(_) | WmCommand::AdjustBrightness(_) => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    let (mode, val) = match cmd {
                        WmCommand::SetBrightness(v) => (0, v as isize),
                        WmCommand::AdjustBrightness(d) => (1, d as isize),
                        _ => unreachable!(),
                    };
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_BRIGHTNESS_CMD,
                            WPARAM(mode),
                            LPARAM(val),
                        );
                    }
                }
            }
            WmCommand::SetVolume(_) | WmCommand::AdjustVolume(_) => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    let (mode, val) = match cmd {
                        WmCommand::SetVolume(v) => (0, v as isize),
                        WmCommand::AdjustVolume(d) => (1, d as isize),
                        _ => unreachable!(),
                    };
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_VOLUME_CMD, WPARAM(mode), LPARAM(val));
                    }
                }
            }
            WmCommand::ToggleCaffeine
            | WmCommand::ToggleDnd
            | WmCommand::ToggleBluetooth
            | WmCommand::ToggleTheme
            | WmCommand::Screenshot
            | WmCommand::OpenNotifications
            | WmCommand::OpenSettings
            | WmCommand::LockWorkstation
            | WmCommand::CyclePowerPlan
            | WmCommand::NextWallpaper
            | WmCommand::RandomWallpaper
            | WmCommand::CycleGlassVariant
            | WmCommand::CycleGlassAppearance
            | WmCommand::CycleTheme
            | WmCommand::ToggleLanguage
            | WmCommand::OpenCalendar
            | WmCommand::OpenControl
            | WmCommand::OpenSystem
            | WmCommand::OpenMedia
            | WmCommand::ClosePopup
            | WmCommand::RefreshState
            | WmCommand::SwitchWindows
            | WmCommand::OpenConfig
            | WmCommand::ToggleBarAutohide => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    let code = match cmd {
                        WmCommand::ToggleCaffeine => 0,
                        WmCommand::ToggleDnd => 1,
                        WmCommand::ToggleBluetooth => 2,
                        WmCommand::ToggleTheme => 3,
                        WmCommand::Screenshot => 4,
                        WmCommand::OpenNotifications => 5,
                        WmCommand::OpenSettings => 6,
                        WmCommand::LockWorkstation => 7,
                        WmCommand::CyclePowerPlan => 8,
                        WmCommand::NextWallpaper => 9,
                        WmCommand::RandomWallpaper => 10,
                        WmCommand::CycleGlassVariant => 11,
                        WmCommand::CycleGlassAppearance => 12,
                        WmCommand::CycleTheme => 13,
                        WmCommand::ToggleLanguage => 14,
                        WmCommand::OpenCalendar => 15,
                        WmCommand::OpenControl => 16,
                        WmCommand::OpenSystem => 17,
                        WmCommand::OpenMedia => 18,
                        WmCommand::ClosePopup => 19,
                        WmCommand::RefreshState => 20,
                        WmCommand::SwitchWindows => 21,
                        WmCommand::OpenConfig => 22,
                        WmCommand::ToggleBarAutohide => 23,
                        _ => unreachable!(),
                    };
                    unsafe {
                        let _ = PostMessageW(
                            HWND(ipc as _),
                            WM_SYS_TOGGLE_CMD,
                            WPARAM(code),
                            LPARAM(0),
                        );
                    }
                }
            }
            WmCommand::ShellExec(command) => {
                let resolved = if command == "__TERMINAL__" {
                    self.cfg.terminal.clone()
                } else {
                    command
                };
                spawn_shell_exec(resolved);
            }
            WmCommand::LaunchStartupApps => {
                let lang = self.state.lang();
                if self.cfg.startup_apps.is_empty() {
                    let msg = if lang == crate::core::i18n::Lang::Vi {
                        "Chưa cấu hình ứng dụng khởi động"
                    } else {
                        "No startup apps configured"
                    };
                    self.state.set_toast(msg, false, 2200);
                } else {
                    let launched = self.launch_startup_apps(false);
                    let msg = if launched == 0 {
                        if lang == crate::core::i18n::Lang::Vi {
                            "Ứng dụng khởi động đã mở sẵn".to_string()
                        } else {
                            "Startup apps already running".to_string()
                        }
                    } else if lang == crate::core::i18n::Lang::Vi {
                        format!("Đã mở {launched} ứng dụng khởi động")
                    } else {
                        format!("Launched {launched} startup app(s)")
                    };
                    self.state.set_toast(msg, false, 2200);
                }
            }
            WmCommand::ReloadConfig => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_RELOAD_CONFIG, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::ApplyReloadedConfig => {
                self.cfg = self.state.config_snapshot().wm;
                if !self.cfg.alt_drag_windows {
                    self.clear_alt_drag(false);
                }
                if !self.cfg.focus_follows_mouse {
                    self.ffm_pending = None;
                }
                self.sync_pointer_timer();
                self.tree.update_config(&self.cfg);
                let (km, _) = crate::wm::hotkeys::compile_keybindings(&self.cfg.keybindings);
                self.hk_handle.update_keymap(km);
                self.hk_handle.set_resize_step(self.cfg.resize_step);
                self.hk_handle
                    .set_workspace_alt_tab(self.cfg.workspace_alt_tab);
                // Re-evaluate window rules so border_override updates live without restart.
                let hwnds: Vec<isize> = self.tree.windows.keys().copied().collect();
                for raw in hwnds {
                    let cls = get_window_class(HWND(raw as _));
                    if let Some(w) = self.tree.windows.get_mut(&raw) {
                        let info = crate::wm::rules::WindowMatchInfo {
                            process: &w.process_name,
                            class: &cls,
                            title: &w.title,
                        };
                        let m = crate::wm::rules::evaluate_rules_detail(&info, &self.cfg);
                        w.border_override = m.border;
                    }
                }
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
                self.publish_borders(true);
            }
            WmCommand::DisplayChanged | WmCommand::SystemResumed => {
                if matches!(cmd, WmCommand::SystemResumed) {
                    self.hk_handle.reinstall();
                }
                // WM-14: retry briefly when a dock/display transition emits an empty snapshot.
                let mut mons = current_monitors();
                for _ in 0..3 {
                    if !mons.is_empty() {
                        break;
                    }
                    thread::sleep(Duration::from_millis(50));
                    mons = current_monitors();
                }
                if !mons.is_empty() {
                    self.tree.sync_monitors(mons);
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::Redraw => {
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::FocusDirection(dir) => {
                if self.tree.focus_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveDirection(dir) => {
                if self.tree.move_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::Resize { dw_pct, dh_pct } => {
                if self.tree.resize_focused(dw_pct, dh_pct) {
                    self.apply_layout(false, false);
                }
            }
            WmCommand::ResizeEdge { dx_pct, dy_pct } => {
                if self.tree.resize_edge(dx_pct, dy_pct, &self.cfg) {
                    self.apply_layout(false, false);
                }
            }
            WmCommand::FocusWorkspace(name) => {
                if self.tree.focus_workspace(&name) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveToWorkspace { name, follow } => {
                let effective_follow = follow && self.cfg.follow_on_move;
                if let Some(fh) = self.tree.focused_hwnd {
                    if self
                        .tree
                        .move_window_to_workspace(fh, &name, effective_follow)
                    {
                        self.apply_layout(true, true);
                    }
                }
            }
            WmCommand::MoveWindowToWorkspace { hwnd, name, follow } => {
                let effective_follow = follow && self.cfg.follow_on_move;
                if self
                    .tree
                    .move_window_to_workspace(hwnd, &name, effective_follow)
                {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                }
            }
            WmCommand::SwapWindows(a, b) => {
                if self.tree.swap_windows(a, b) {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::FocusNextActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusPrevActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(-1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusRecentWorkspace => {
                if self.tree.focus_recent_workspace() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusUrgentWorkspace => {
                if self.tree.focus_urgent_workspace() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveWorkspaceDirection(dir) => {
                if self.tree.move_workspace_direction(dir) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusMonitor { next } => {
                let delta = if next { 1 } else { -1 };
                if self.tree.focus_relative_monitor(delta) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveToMonitor { next, follow } => {
                let delta = if next { 1 } else { -1 };
                let effective_follow = follow && self.cfg.follow_on_move;
                if self
                    .tree
                    .move_focused_to_relative_monitor(delta, effective_follow)
                {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::SwapMonitorWorkspaces { next } => {
                let delta = if next { 1 } else { -1 };
                if self.tree.swap_active_workspaces(delta) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveWorkspaceToMonitor { next } => {
                let delta = if next { 1 } else { -1 };
                if self.tree.move_workspace_to_relative_monitor(delta) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusContainerId(raw) => {
                let iconic = unsafe { IsIconic(HWND(raw as _)).as_bool() };
                if let Some(was_min) = self.tree.focus_or_restore(raw) {
                    if was_min || iconic {
                        self.restore_minimized_hwnd(raw);
                    }
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusOrToggleContainerId(raw) => {
                let hwnd = HWND(raw as _);
                let iconic = unsafe { IsIconic(hwnd).as_bool() };
                let is_fg = unsafe { GetForegroundWindow() == hwnd };
                if let Some(outcome) = self.tree.focus_or_toggle_minimize(raw, is_fg, iconic) {
                    match outcome {
                        crate::wm::tree::WindowClickOutcome::Restored => {
                            self.restore_minimized_hwnd(raw);
                            self.apply_layout(true, true);
                        }
                        crate::wm::tree::WindowClickOutcome::Focused => {
                            self.apply_layout(true, true);
                        }
                        crate::wm::tree::WindowClickOutcome::Minimized => {
                            self.last_placed_rects.remove(&raw);
                            unsafe {
                                let _ = ShowWindow(hwnd, SW_MINIMIZE);
                            }
                            self.apply_layout(true, false);
                            self.arm_empty_ws_guard_if_needed();
                        }
                    }
                }
            }
            WmCommand::ToggleTilingDir => {
                self.tree.toggle_tiling_dir();
                self.publish_state();
            }
            WmCommand::ToggleFloating { centered } => {
                if self.tree.toggle_floating(centered, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::SnapFloating(preset) => {
                if self.tree.snap_focused_floating(preset, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::SetTiling => {
                if self.tree.set_tiling() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleFullscreen => {
                if self.tree.toggle_fullscreen() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleMinimized => {
                if let Some((raw, minimize)) = self.tree.toggle_minimized_focused() {
                    if !minimize {
                        unmark_hidden(raw);
                        self.last_placed_rects.remove(&raw);
                    }
                    unsafe {
                        let _ = ShowWindow(
                            HWND(raw as _),
                            if minimize { SW_MINIMIZE } else { SW_RESTORE },
                        );
                    }
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleSticky => {
                if self.tree.toggle_sticky(&self.cfg) {
                    self.apply_layout(false, true);
                }
            }
            WmCommand::SetOpacity(pct) => {
                if let Some((raw, next)) = self.tree.set_opacity_focused(pct) {
                    self.apply_window_opacity(raw, next);
                    self.publish_state();
                }
            }
            WmCommand::AdjustOpacity(delta) => {
                if let Some((raw, next)) = self.tree.adjust_opacity_focused(delta) {
                    self.apply_window_opacity(raw, next);
                    self.publish_state();
                }
            }
            WmCommand::ToggleOpacity => {
                if let Some((raw, next)) = self.tree.toggle_opacity_focused() {
                    self.apply_window_opacity(raw, next);
                    self.publish_state();
                }
            }
            WmCommand::ToggleTopmost => {
                if let Some((raw, topmost)) = self.tree.toggle_topmost_focused() {
                    self.apply_window_topmost(raw, topmost);
                    self.publish_state();
                    self.publish_borders(true);
                }
            }
            WmCommand::CloseFocused => {
                if let Some(fh) = self.tree.focused_hwnd {
                    unsafe {
                        let _ = PostMessageW(HWND(fh as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::CycleFocus => {
                if self.tree.cycle_focus() {
                    self.apply_layout(true, false);
                }
            }
            WmCommand::TogglePause => {
                self.tree.toggle_pause();
                self.publish_state();
                self.publish_borders(true);
                if !self.tree.paused {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::EnableBindingMode(name) => {
                self.tree.set_binding_mode(Some(name));
                self.publish_state();
            }
            WmCommand::DisableBindingMode(name) => {
                if self.tree.binding_mode.as_deref() == Some(name.as_str()) {
                    self.tree.set_binding_mode(None);
                    self.publish_state();
                }
            }
            WmCommand::ToggleDesktop => {
                if self.tree.toggle_desktop() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::ToggleScratchpad => {
                if self.tree.toggle_scratchpad() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::MoveToScratchpad => {
                if let Some(fh) = self.tree.focused_hwnd {
                    if self.tree.move_to_scratchpad(fh) {
                        self.last_placed_rects.clear();
                        self.apply_layout(true, false);
                    }
                }
            }
            WmCommand::ToggleNamedScratchpad(name) => {
                let sp_cfg = self.cfg.scratchpads.get(&name).cloned();
                let size = sp_cfg.as_ref().and_then(|c| c.width.zip(c.height));
                if self.tree.toggle_named_scratchpad(&name, size).is_some() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                } else if let Some(cfg) = sp_cfg {
                    // Try claiming an already-open managed window matching the slot's config.
                    let matched_hwnd = self.find_matching_scratchpad_hwnd(&cfg);
                    if let Some(hwnd) = matched_hwnd {
                        if self.tree.assign_named_scratchpad(&name, hwnd, size, true) {
                            self.last_placed_rects.clear();
                            self.apply_layout(true, false);
                        }
                    } else if !cfg.command.is_empty() {
                        self.pending_scratchpad_spawn = Some((name, Instant::now()));
                        spawn_shell_exec(cfg.command);
                    }
                } else if let Some(fh) = self.tree.focused_hwnd {
                    // Ad-hoc named scratchpad: stash currently focused window into `<name>`.
                    if self.tree.assign_named_scratchpad(&name, fh, None, false) {
                        self.last_placed_rects.clear();
                        self.apply_layout(true, false);
                    }
                }
            }
            WmCommand::EnterMarkMode { jump } => {
                let mode = if jump { "mark-jump" } else { "mark-set" };
                self.tree.set_binding_mode(Some(mode.into()));
                self.sync_flags();
                self.publish_state();
            }
            WmCommand::MarkSet(ch) => {
                if self.tree.binding_mode.as_deref() == Some("mark-set") {
                    self.tree.set_binding_mode(None);
                }
                let _ = self.tree.set_mark_focused(ch);
                self.sync_flags();
                self.publish_state();
            }
            WmCommand::MarkJump(ch) => {
                if self.tree.binding_mode.as_deref() == Some("mark-jump") {
                    self.tree.set_binding_mode(None);
                }
                let marked_min_hwnd = self
                    .tree
                    .marks
                    .get(&ch.to_ascii_lowercase())
                    .copied()
                    .filter(|h| {
                        matches!(
                            self.tree.windows.get(h).map(|w| w.mode),
                            Some(WindowMode::Minimized)
                        )
                    });
                if self.tree.jump_mark(ch) {
                    if let Some(raw) = marked_min_hwnd {
                        self.restore_minimized_hwnd(raw);
                    }
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                } else {
                    self.sync_flags();
                    self.publish_state();
                }
            }
            WmCommand::MarkClear(ch) => {
                if self.tree.clear_mark(ch) {
                    self.publish_state();
                }
            }
            WmCommand::CycleLayout => {
                if self.tree.cycle_layout() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::SetLayout(name) => {
                if crate::wm::tree::LayoutMode::from_name(&name)
                    .is_some_and(|m| self.tree.set_layout(m))
                {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::MergeDirection(dir) => {
                if self.tree.binding_mode.as_deref() == Some("merge") {
                    self.tree.set_binding_mode(None);
                }
                if self.tree.merge_direction(dir, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                } else {
                    self.publish_state();
                }
            }
            WmCommand::SwapMaster => {
                if self.tree.swap_master() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::BalanceTree => {
                if self.tree.balance_tree() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::RenameWorkspace(label) => {
                if self.tree.rename_focused_workspace(label) {
                    self.publish_state();
                }
            }
            WmCommand::SaveLayout(name) => {
                let snap = crate::wm::session::capture_layout_snapshot(&self.tree);
                let path = crate::wm::session::layouts_path();
                let lang = self.state.lang();
                match crate::wm::session::save_named_layout(&path, &name, snap) {
                    Ok(saved) => self.state.set_toast(
                        crate::core::i18n::format_layout_saved(lang, &saved),
                        false,
                        2200,
                    ),
                    Err(_) => self.state.set_toast(
                        crate::core::i18n::format_layout_save_err(lang, &name),
                        true,
                        2800,
                    ),
                }
            }
            WmCommand::LoadLayout(name) => {
                let path = crate::wm::session::layouts_path();
                let lang = self.state.lang();
                if let Some(snap) = crate::wm::session::load_named_layout(&path, &name) {
                    crate::wm::session::apply_layout_snapshot(&mut self.tree, &snap);
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                    self.state.set_toast(
                        crate::core::i18n::format_layout_loaded(lang, &name),
                        false,
                        2200,
                    );
                } else {
                    self.state.set_toast(
                        crate::core::i18n::format_layout_missing(lang, &name),
                        true,
                        2600,
                    );
                }
            }
        }
        false
    }

    pub(super) fn scratchpad_matches_window(
        sp: &crate::core::config::ScratchpadConfig,
        process: &str,
        class: &str,
        title: &str,
    ) -> bool {
        fn strip_exe(s: &str) -> &str {
            crate::core::config::strip_exe_suffix(s.trim())
        }
        if !sp.process.trim().is_empty()
            && !crate::wm::rules::matches_pattern(strip_exe(&sp.process), strip_exe(process))
        {
            return false;
        }
        if let Some(ref cls_pat) = sp.class {
            if !crate::wm::rules::matches_pattern(cls_pat, class.trim()) {
                return false;
            }
        }
        if let Some(ref title_pat) = sp.title {
            if !crate::wm::rules::matches_pattern(title_pat, title.trim()) {
                return false;
            }
        }
        !sp.process.trim().is_empty() || sp.class.is_some() || sp.title.is_some()
    }

    pub(super) fn find_matching_scratchpad_hwnd(
        &self,
        sp: &crate::core::config::ScratchpadConfig,
    ) -> Option<isize> {
        for (&hwnd, win) in &self.tree.windows {
            if self.tree.is_in_any_scratchpad(hwnd) {
                continue;
            }
            let cls = get_window_class(HWND(hwnd as _));
            if Self::scratchpad_matches_window(sp, &win.process_name, &cls, &win.title) {
                return Some(hwnd);
            }
        }
        None
    }

    pub(super) fn launch_startup_apps(&mut self, only_auto: bool) -> usize {
        let cmds = plan_startup_launches(
            &self.tree,
            &self.cfg.startup_apps,
            &mut self.pending_startup_launches,
            only_auto,
            Instant::now(),
        );
        let count = cmds.len();
        for cmd in cmds {
            spawn_shell_exec(cmd);
        }
        count
    }

    pub(super) fn try_claim_pending_scratchpad(
        &mut self,
        hwnd: isize,
        process: &str,
        class: &str,
        title: &str,
    ) -> bool {
        let Some((name, started_at)) = self.pending_scratchpad_spawn.clone() else {
            return false;
        };
        if started_at.elapsed() > Duration::from_secs(8) {
            self.pending_scratchpad_spawn = None;
            return false;
        }
        let Some(sp_cfg) = self.cfg.scratchpads.get(&name).cloned() else {
            self.pending_scratchpad_spawn = None;
            return false;
        };
        if Self::scratchpad_matches_window(&sp_cfg, process, class, title) {
            self.pending_scratchpad_spawn = None;
            let size = sp_cfg.width.zip(sp_cfg.height);
            return self.tree.assign_named_scratchpad(&name, hwnd, size, true);
        }
        false
    }
}
