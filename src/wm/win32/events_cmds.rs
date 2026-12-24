// Win32 event dispatch, dead-window pruning and command handling for the built-in window manager.
use super::*;

impl super::WmRuntime {
    /// Applies rule-driven fullscreen / size / centering to a window that was just added.
    pub(super) fn apply_rule_match(&mut self, raw: isize, rule: &RuleMatch) {
        if rule.fullscreen {
            if self.tree.set_focus(raw) {
                self.tree.toggle_fullscreen();
            }
            return;
        }
        if rule.size.is_some() || rule.centered {
            self.tree
                .apply_rule_geometry(raw, rule.size, rule.centered, &self.cfg);
        }
    }

    pub(super) fn handle_shell_flash(&mut self, raw: isize) {
        if self.tree.windows.contains_key(&raw) && self.tree.mark_window_notification(raw) {
            self.publish_state();
        }
    }

    pub(super) fn handle_win_event(&mut self, event: u32, hwnd: HWND) {
        if self.suppress_events {
            return;
        }
        let raw = hwnd.0 as isize;
        if raw == 0 {
            return;
        }
        match event {
            EVENT_SYSTEM_MOVESIZESTART => {
                self.in_movesize = true;
            }
            EVENT_SYSTEM_MOVESIZEEND => {
                self.in_movesize = false;
                if let Some(win) = self.tree.windows.get(&raw).cloned() {
                    if let Some(frame) = extended_frame_rect(hwnd) {
                        let r = rect_to_wm(frame);
                        if matches!(win.mode, WindowMode::Floating(_)) {
                            self.tree.update_floating_rect(raw, r);
                            self.publish_borders(true);
                        } else {
                            // Re-snap tiled window back into its BSP cell.
                            self.last_placed_rects.remove(&raw);
                            self.apply_layout(false, false);
                        }
                    }
                }
            }
            EVENT_OBJECT_LOCATIONCHANGE => {
                if self.tree.windows.contains_key(&raw) {
                    self.publish_borders(false);
                }
            }
            EVENT_OBJECT_NAMECHANGE => {
                if let Some(old_title) = self.tree.windows.get(&raw).map(|w| w.title.clone()) {
                    let title = get_window_title(hwnd);
                    let changed = self.tree.update_title(raw, title.clone());
                    if changed {
                        if is_unread_title_change(&old_title, &title) {
                            self.tree.mark_window_notification(raw);
                        }
                        self.publish_state();
                    }
                }
            }
            EVENT_SYSTEM_FOREGROUND => {
                let focused_dying = self.tree.focused_hwnd.is_some_and(|fh| {
                    let fhwnd = HWND(fh as _);
                    unsafe {
                        !IsWindow(fhwnd).as_bool()
                            || !IsWindowVisible(fhwnd).as_bool()
                            || IsIconic(fhwnd).as_bool()
                    }
                });
                let focused_empty_or_dying = self.tree.focused_hwnd.is_none() || focused_dying;
                if self.tree.windows.contains_key(&raw) {
                    let was_hidden = is_hidden_by_us(raw);
                    let is_vis = unsafe { IsWindowVisible(hwnd).as_bool() };
                    if !was_hidden || is_vis {
                        if !was_hidden {
                            let focused_ws = self.tree.focused_workspace_name();
                            let win_ws =
                                self.tree.windows.get(&raw).map(|w| w.workspace_id.as_str());
                            let win_in_focused_ws = win_ws == focused_ws.as_deref();
                            let in_switch_guard = focused_dying
                                || self
                                    .empty_ws_guard_until
                                    .is_some_and(|u| Instant::now() < u);
                            if should_ignore_empty_ws_fallback(
                                focused_empty_or_dying,
                                win_in_focused_ws,
                                in_switch_guard,
                                self.overlay_over_empty_ws,
                                cursor_inside_window(hwnd),
                                any_mouse_button_down(),
                            ) {
                                self.empty_ws_guard_until =
                                    Some(Instant::now() + Duration::from_millis(500));
                                self.overlay_over_empty_ws = false;
                                let shell = unsafe { GetShellWindow() };
                                if !shell.0.is_null() {
                                    self.suppress_events = true;
                                    focus_window_reliable(shell);
                                    self.suppress_events = false;
                                }
                                return;
                            }
                            self.empty_ws_guard_until = None;
                            self.overlay_over_empty_ws = false;
                        }
                        if was_hidden {
                            unmark_hidden(raw);
                            persist_hidden_windows();
                        }
                        let unminimized = !unsafe { IsIconic(hwnd).as_bool() }
                            && self.tree.set_minimized(raw, false);
                        if unminimized {
                            self.last_placed_rects.remove(&raw);
                        }
                        let prev_ws = self.tree.focused_workspace_name();
                        if self.tree.set_focus(raw) || unminimized {
                            let next_ws = self.tree.focused_workspace_name();
                            if prev_ws != next_ws || unminimized {
                                self.apply_layout(false, false);
                            } else {
                                self.publish_state();
                                self.publish_borders(true);
                            }
                        }
                    }
                } else {
                    let mut added = false;
                    if let Some((rule, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        if !self.in_movesize {
                            let floating = rule.action == RuleAction::Floating;
                            let was_on_desk = self.tree.any_monitor_on_desk();
                            if self.tree.add_window(
                                raw,
                                title,
                                proc_name,
                                rect,
                                floating,
                                rule.workspace.as_deref(),
                            ) {
                                self.apply_rule_match(raw, &rule);
                                self.empty_ws_guard_until = None;
                                self.overlay_over_empty_ws = false;
                                added = true;
                                self.apply_layout(was_on_desk, false);
                            }
                        }
                    }
                    if !added {
                        if focused_empty_or_dying {
                            let cls = get_window_class(hwnd);
                            if is_task_switcher_class(&cls) {
                                self.overlay_over_empty_ws = false;
                                self.empty_ws_guard_until = None;
                            } else if !cls.eq_ignore_ascii_case("Progman")
                                && !cls.eq_ignore_ascii_case("WorkerW")
                            {
                                self.overlay_over_empty_ws = true;
                            }
                        }
                        self.publish_borders(true);
                    }
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => {
                if is_hidden_by_us(raw) {
                    return;
                }
                if !self.tree.windows.contains_key(&raw) {
                    if let Some((rule, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        let floating = rule.action == RuleAction::Floating;
                        let was_on_desk = self.tree.any_monitor_on_desk();
                        if self.tree.add_window(
                            raw,
                            title,
                            proc_name,
                            rect,
                            floating,
                            rule.workspace.as_deref(),
                        ) {
                            self.apply_rule_match(raw, &rule);
                            self.empty_ws_guard_until = None;
                            self.overlay_over_empty_ws = false;
                            self.apply_layout(was_on_desk, false);
                        }
                    } else if self.tree.focused_hwnd.is_none()
                        && unsafe { IsWindowVisible(hwnd).as_bool() }
                        && !is_cloaked(hwnd)
                    {
                        let cls = get_window_class(hwnd);
                        if !is_task_switcher_class(&cls)
                            && !cls.eq_ignore_ascii_case("Progman")
                            && !cls.eq_ignore_ascii_case("WorkerW")
                            && !cls.eq_ignore_ascii_case("FrostBar")
                            && !cls.eq_ignore_ascii_case("FrostBarBorder")
                            && !cls.eq_ignore_ascii_case("FrostBarTooltip")
                        {
                            self.overlay_over_empty_ws = true;
                        }
                    }
                } else {
                    self.publish_borders(false);
                }
            }
            EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if is_hidden_by_us(raw) {
                    return;
                }
                if self.tree.remove_window(raw) {
                    self.last_placed_rects.remove(&raw);
                    self.apply_layout(false, false);
                    self.arm_empty_ws_guard_if_needed();
                }
            }
            EVENT_OBJECT_DESTROY => {
                unmark_hidden(raw);
                self.last_placed_rects.remove(&raw);
                if self.tree.remove_window(raw) {
                    persist_hidden_windows();
                    self.apply_layout(false, false);
                    self.arm_empty_ws_guard_if_needed();
                }
            }
            EVENT_SYSTEM_MINIMIZESTART if self.tree.set_minimized(raw, true) => {
                self.last_placed_rects.remove(&raw);
                self.apply_layout(false, false);
                self.arm_empty_ws_guard_if_needed();
            }
            EVENT_SYSTEM_MINIMIZEEND if self.tree.set_minimized(raw, false) => {
                unmark_hidden(raw);
                self.empty_ws_guard_until = None;
                self.overlay_over_empty_ws = false;
                self.tree.set_focus(raw);
                self.last_placed_rects.remove(&raw);
                self.apply_layout(false, false);
            }
            _ => {}
        }
    }

    pub(super) fn prune_dead_windows(&mut self) {
        let stale: Vec<isize> = self
            .tree
            .windows
            .iter()
            .filter_map(|(&raw, win)| {
                let hwnd = HWND(raw as _);
                if !unsafe { IsWindow(hwnd).as_bool() } {
                    return Some(raw);
                }
                let is_displayed = self
                    .tree
                    .workspaces
                    .get(&win.workspace_id)
                    .is_some_and(|ws| {
                        self.tree
                            .displayed_ws
                            .get(&ws.monitor_id)
                            .is_some_and(|d| d == &win.workspace_id)
                    });
                if is_displayed
                    && !matches!(win.mode, WindowMode::Minimized)
                    && !is_hidden_by_us(raw)
                {
                    let vis = unsafe { IsWindowVisible(hwnd).as_bool() };
                    if !vis || is_cloaked(hwnd) {
                        return Some(raw);
                    }
                }
                None
            })
            .collect();
        let mut changed = false;
        for raw in stale {
            unmark_hidden(raw);
            self.last_placed_rects.remove(&raw);
            changed |= self.tree.remove_window(raw);
        }
        if let Ok(mut s) = hidden_set().lock() {
            s.retain(|&raw| unsafe { IsWindow(HWND(raw as _)).as_bool() });
        }
        if changed {
            persist_hidden_windows();
            self.apply_layout(false, false);
            return;
        }
        // Self-heal displayed tiled windows that grew past their cell after initial launch.
        let mut min_changed = false;
        if !self.tree.paused && !self.in_movesize {
            let candidates: Vec<(isize, Rect, (i32, i32))> = self
                .tree
                .windows
                .iter()
                .filter_map(|(&raw, win)| {
                    if !matches!(win.mode, WindowMode::Tiling) || self.ignored_uipi.contains(&raw) {
                        return None;
                    }
                    let is_displayed =
                        self.tree
                            .workspaces
                            .get(&win.workspace_id)
                            .is_some_and(|ws| {
                                self.tree
                                    .displayed_ws
                                    .get(&ws.monitor_id)
                                    .is_some_and(|d| d == &win.workspace_id)
                            });
                    if !is_displayed {
                        return None;
                    }
                    let placed = self.last_placed_rects.get(&raw).copied()?;
                    Some((raw, placed, win.min_size))
                })
                .collect();
            for (raw, placed, cur_min) in candidates {
                let hwnd = HWND(raw as _);
                let checkable = unsafe {
                    IsWindow(hwnd).as_bool()
                        && IsWindowVisible(hwnd).as_bool()
                        && !IsIconic(hwnd).as_bool()
                        && !IsZoomed(hwnd).as_bool()
                };
                if !checkable {
                    continue;
                }
                let Some(frame) = extended_frame_rect(hwnd) else {
                    continue;
                };
                let actual = rect_to_wm(frame);
                if actual.width() > placed.width() + 2 || actual.height() > placed.height() + 2 {
                    let queried = query_min_track_size(hwnd);
                    if let Some((mw, mh)) =
                        detect_clamped_min_size(placed, actual, cur_min, queried)
                    {
                        min_changed |= self.tree.set_min_size(raw, mw, mh);
                    }
                }
            }
        }
        if min_changed {
            self.apply_layout(false, false);
        } else {
            self.publish_borders(false);
        }
    }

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
        let snap = crate::wm::session::capture_session(&self.tree);
        let path = crate::wm::session::session_path();
        let _ = crate::wm::session::save_session(&path, &snap);
    }

    pub(super) fn handle_command(&mut self, cmd: WmCommand) -> bool {
        match cmd {
            WmCommand::Shutdown => {
                self.persist_session();
                unhide_all_tracked();
                return true;
            }
            WmCommand::WmExit => {
                self.persist_session();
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
            WmCommand::ShellExec(command) => {
                let resolved = if command == "__TERMINAL__" {
                    self.cfg.terminal.clone()
                } else {
                    command
                };
                spawn_shell_exec(resolved);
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
                self.tree.update_config(&self.cfg);
                let (km, _) = crate::wm::hotkeys::compile_keybindings(&self.cfg.keybindings);
                self.hk_handle.update_keymap(km);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::DisplayChanged | WmCommand::SystemResumed => {
                if matches!(cmd, WmCommand::SystemResumed) {
                    self.hk_handle.reinstall();
                }
                let mons = current_monitors();
                self.tree.sync_monitors(mons);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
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
            WmCommand::FocusContainerId(raw) => {
                if self.tree.set_focus(raw) {
                    self.apply_layout(true, true);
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
        }
        false
    }
}
