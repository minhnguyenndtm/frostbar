// Win32 event dispatch and dead-window pruning for the built-in window manager.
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
        if rule.sticky {
            self.tree.set_window_sticky(raw, true, &self.cfg);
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
                        let moved = self.tree.relocate_window_to_drop_monitor(raw, r);
                        if matches!(win.mode, WindowMode::Floating(_)) {
                            if moved {
                                self.apply_layout(false, false);
                            } else {
                                self.tree.update_floating_rect(raw, r);
                                self.publish_borders(true);
                            }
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
                            let cursor_in = cursor_inside_window(hwnd);
                            let mouse_down = any_mouse_button_down();
                            // WM-04: cancel switch guard immediately on verified user click/hover.
                            if cursor_in && mouse_down {
                                self.empty_ws_guard_until = None;
                            } else if should_ignore_empty_ws_fallback(
                                focused_empty_or_dying,
                                win_in_focused_ws,
                                in_switch_guard,
                                self.overlay_over_empty_ws,
                                cursor_in,
                                mouse_down,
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
                            self.restore_owned_companions_for(raw);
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
                    let managed: HashSet<isize> = self.tree.windows.keys().copied().collect();
                    if let Some(owner_raw) = owner_chain_match(hwnd, &managed) {
                        self.empty_ws_guard_until = None;
                        self.overlay_over_empty_ws = false;
                        if is_hidden_by_us(owner_raw) {
                            unmark_hidden(owner_raw);
                            self.restore_owned_companions_for(owner_raw);
                            persist_hidden_windows();
                            self.tree.set_focus(owner_raw);
                            self.apply_layout(false, false);
                        }
                        return;
                    }
                    let mut added = false;
                    if let Some((rule, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        if !self.in_movesize {
                            let floating = rule.action == RuleAction::Floating;
                            let was_on_desk = self.tree.any_monitor_on_desk();
                            if self.tree.add_window(
                                raw,
                                title.clone(),
                                proc_name.clone(),
                                rect,
                                floating,
                                rule.workspace.as_deref(),
                            ) {
                                self.apply_rule_match(raw, &rule);
                                let cls = get_window_class(hwnd);
                                let _ = self
                                    .try_claim_pending_scratchpad(raw, &proc_name, &cls, &title);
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
                        let is_fg = unsafe { GetForegroundWindow() == hwnd };
                        // WM-05: background show/uncloak on `0 Desk` without an explicit rule
                        // workspace must not involuntarily exit `0 Desk` or steal focus.
                        let added = if !is_fg && was_on_desk && rule.workspace.is_none() {
                            self.tree.add_window_background(
                                raw,
                                title.clone(),
                                proc_name.clone(),
                                rect,
                                floating,
                            )
                        } else {
                            self.tree.add_window(
                                raw,
                                title.clone(),
                                proc_name.clone(),
                                rect,
                                floating,
                                rule.workspace.as_deref(),
                            )
                        };
                        if added {
                            self.apply_rule_match(raw, &rule);
                            let cls = get_window_class(hwnd);
                            let claimed =
                                self.try_claim_pending_scratchpad(raw, &proc_name, &cls, &title);
                            if claimed || is_fg || !was_on_desk {
                                self.empty_ws_guard_until = None;
                                self.overlay_over_empty_ws = false;
                            }
                            self.apply_layout(claimed || (was_on_desk && is_fg), false);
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
                    } else if unsafe { IsWindowVisible(hwnd).as_bool() } {
                        let hidden_managed_owners: HashSet<isize> = self
                            .tree
                            .windows
                            .keys()
                            .copied()
                            .filter(|raw| is_hidden_by_us(*raw))
                            .collect();
                        if !hidden_managed_owners.is_empty() {
                            let cls = get_window_class(hwnd);
                            let rect = extended_frame_rect(hwnd)
                                .map(rect_to_wm)
                                .unwrap_or_default();
                            if should_track_owned_companion(&cls, rect, true, false) {
                                if let Some(owner) = owner_chain_match(hwnd, &hidden_managed_owners)
                                {
                                    if is_hidden_by_us(owner) {
                                        mark_hidden(raw);
                                        let res = unsafe {
                                            SetWindowPos(
                                                hwnd,
                                                HWND::default(),
                                                0,
                                                0,
                                                0,
                                                0,
                                                SWP_HIDEWINDOW
                                                    | SWP_NOACTIVATE
                                                    | SWP_NOMOVE
                                                    | SWP_NOSIZE
                                                    | SWP_NOZORDER,
                                            )
                                        };
                                        if res.is_err() {
                                            unmark_hidden(raw);
                                            if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                                                self.ignored_uipi.insert(raw);
                                            }
                                        } else {
                                            self.hidden_companions
                                                .entry(owner)
                                                .or_default()
                                                .push(raw);
                                            persist_hidden_windows();
                                            return;
                                        }
                                    }
                                }
                            }
                        }
                        self.publish_borders(false);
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
                    if let Some(comps) = self.hidden_companions.remove(&raw) {
                        for comp in comps {
                            unmark_hidden(comp);
                        }
                    }
                    self.last_placed_rects.remove(&raw);
                    self.apply_layout(false, false);
                    self.arm_empty_ws_guard_if_needed();
                }
            }
            EVENT_OBJECT_DESTROY => {
                let mut unmarked = unmark_hidden(raw);
                if let Some(comps) = self.hidden_companions.remove(&raw) {
                    for comp in comps {
                        unmarked |= unmark_hidden(comp);
                    }
                }
                self.last_placed_rects.remove(&raw);
                self.opacity_modified.remove(&raw);
                self.topmost_by_us.remove(&raw);
                let removed_from_tree = self.tree.remove_window(raw);
                if unmarked || removed_from_tree {
                    persist_hidden_windows();
                }
                if removed_from_tree {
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
                self.restore_owned_companions_for(raw);
                persist_hidden_windows();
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
        let mut hidden_changed = false;
        for raw in stale {
            hidden_changed |= unmark_hidden(raw);
            self.last_placed_rects.remove(&raw);
            changed |= self.tree.remove_window(raw);
        }
        if let Ok(mut s) = hidden_set().lock() {
            let before = s.len();
            s.retain(|&raw| unsafe { IsWindow(HWND(raw as _)).as_bool() });
            hidden_changed |= s.len() != before;
        }
        let mut companions_changed = false;
        self.hidden_companions.retain(|_, comps| {
            let before = comps.len();
            comps.retain(|raw| {
                let alive = unsafe { IsWindow(HWND(*raw as _)).as_bool() };
                if !alive {
                    unmark_hidden(*raw);
                }
                alive
            });
            companions_changed |= before != comps.len();
            !comps.is_empty()
        });
        self.opacity_modified
            .retain(|&raw, _| unsafe { IsWindow(HWND(raw as _)).as_bool() });
        self.topmost_by_us
            .retain(|&raw| unsafe { IsWindow(HWND(raw as _)).as_bool() });
        let hidden_managed_owners: Vec<isize> = self
            .tree
            .windows
            .keys()
            .copied()
            .filter(|raw| is_hidden_by_us(*raw))
            .collect();
        self.hide_owned_companions_for(&hidden_managed_owners);
        if changed || companions_changed || hidden_changed {
            persist_hidden_windows();
        }
        if changed {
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
}
