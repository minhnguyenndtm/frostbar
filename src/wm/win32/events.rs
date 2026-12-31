// Win32 event dispatch and dead-window pruning for the built-in window manager.
use super::*;

impl super::WmRuntime {
    /// Applies rule-driven fullscreen / size / centering to a window that was just added.
    pub(super) fn apply_rule_match(&mut self, raw: isize, rule: &RuleMatch) {
        if rule.border.is_some() {
            if let Some(w) = self.tree.windows.get_mut(&raw) {
                w.border_override = rule.border;
            }
        }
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
                    if let Some((rule, pid, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        if !self.in_movesize {
                            let floating = rule.action == RuleAction::Floating;
                            let was_on_desk = self.tree.any_monitor_on_desk();
                            let target_ws = rule.workspace.clone().or_else(|| {
                                claim_pending_startup_workspace(
                                    &mut self.pending_startup_launches,
                                    &proc_name,
                                    Instant::now(),
                                )
                            });
                            if self.tree.add_window(
                                raw,
                                title.clone(),
                                proc_name.clone(),
                                rect,
                                floating,
                                target_ws.as_deref(),
                            ) {
                                self.tree.set_window_pid(raw, pid);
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
                    if let Some((rule, pid, title, proc_name, rect)) =
                        evaluate_window_eligibility(hwnd, &self.cfg, &self.ignored_uipi)
                    {
                        let floating = rule.action == RuleAction::Floating;
                        let was_on_desk = self.tree.any_monitor_on_desk();
                        let is_fg = unsafe { GetForegroundWindow() == hwnd };
                        let target_ws = rule.workspace.clone().or_else(|| {
                            claim_pending_startup_workspace(
                                &mut self.pending_startup_launches,
                                &proc_name,
                                Instant::now(),
                            )
                        });
                        // WM-05: background show/uncloak on `0 Desk` without an explicit rule
                        // or startup workspace must not involuntarily exit `0 Desk` or steal focus.
                        let added = if !is_fg && was_on_desk && target_ws.is_none() {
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
                                target_ws.as_deref(),
                            )
                        };
                        if added {
                            self.tree.set_window_pid(raw, pid);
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
                if self.alt_drag.as_ref().is_some_and(|d| d.hwnd == raw) {
                    self.clear_alt_drag(false);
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
                if self.alt_drag.as_ref().is_some_and(|d| d.hwnd == raw) {
                    self.clear_alt_drag(false);
                }
                if self.ffm_pending.is_some_and(|(h, _)| h == raw) {
                    self.ffm_pending = None;
                }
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
        prune_expired_startup_launches(&mut self.pending_startup_launches, Instant::now());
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

    pub(super) fn sync_pointer_timer(&mut self) {
        if self.wm_hwnd.0.is_null() {
            return;
        }
        let desired = if !self.cfg.focus_follows_mouse && !self.cfg.alt_drag_windows {
            0
        } else if self.alt_drag.is_some() {
            POINTER_DRAG_MS
        } else {
            POINTER_POLL_MS
        };
        if desired == self.pointer_timer_ms {
            return;
        }
        unsafe {
            if desired == 0 {
                let _ = KillTimer(self.wm_hwnd, TIMER_POINTER);
            } else {
                let _ = SetTimer(self.wm_hwnd, TIMER_POINTER, desired, None);
            }
        }
        self.pointer_timer_ms = desired;
        if desired == 0 {
            self.last_cursor = None;
            self.ffm_pending = None;
            self.prev_drag_button_down = false;
        }
    }

    pub(super) fn clear_alt_drag(&mut self, commit: bool) {
        let Some(drag) = self.alt_drag.take() else {
            return;
        };
        self.sync_pointer_timer();
        if commit && drag.activated {
            let hwnd = HWND(drag.hwnd as _);
            if unsafe { IsWindow(hwnd).as_bool() } {
                let final_rect = extended_frame_rect(hwnd)
                    .map(rect_to_wm)
                    .unwrap_or(drag.last_rect);
                let moved_mon = self
                    .tree
                    .relocate_window_to_drop_monitor(drag.hwnd, final_rect);
                if moved_mon {
                    self.apply_layout(false, false);
                } else {
                    self.tree.update_floating_rect(drag.hwnd, final_rect);
                    self.last_placed_rects.insert(drag.hwnd, final_rect);
                    self.publish_state();
                    self.publish_borders(true);
                }
            }
        }
    }

    fn is_window_displayed(&self, raw: isize) -> bool {
        let Some(win) = self.tree.windows.get(&raw) else {
            return false;
        };
        if matches!(win.mode, WindowMode::Minimized) || is_hidden_by_us(raw) {
            return false;
        }
        let Some(ws) = self.tree.workspaces.get(&win.workspace_id) else {
            return false;
        };
        let Some(disp) = self.tree.displayed_ws.get(&ws.monitor_id) else {
            return false;
        };
        disp == &win.workspace_id || (win.sticky && !crate::wm::tree::is_desk_name(disp))
    }

    fn any_displayed_fullscreen(&self) -> bool {
        for mon in &self.tree.monitors {
            if let Some(ws_name) = self.tree.displayed_ws.get(&mon.id) {
                if let Some(ws) = self.tree.workspaces.get(ws_name) {
                    if ws.all_hwnds().into_iter().any(|h| {
                        self.tree
                            .windows
                            .get(&h)
                            .is_some_and(|w| matches!(w.mode, WindowMode::Fullscreen))
                    }) {
                        return true;
                    }
                }
            }
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() || !unsafe { IsWindowVisible(fg).as_bool() } {
            return false;
        }
        let cls = get_window_class(fg);
        if is_shell_or_frostbar_class(&cls) {
            return false;
        }
        let Some(frame) = extended_frame_rect(fg) else {
            return false;
        };
        self.tree.monitors.iter().any(|m| {
            frame.left <= m.rect.left
                && frame.top <= m.rect.top
                && frame.right >= m.rect.right
                && frame.bottom >= m.rect.bottom
        })
    }

    pub(super) fn handle_pointer_tick(&mut self) {
        if !self.cfg.focus_follows_mouse && !self.cfg.alt_drag_windows {
            self.clear_alt_drag(false);
            self.sync_pointer_timer();
            return;
        }
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return;
        }
        let cursor = (pt.x, pt.y);
        let cursor_moved = match self.last_cursor {
            Some(prev) => {
                if prev != cursor {
                    self.last_cursor = Some(cursor);
                    true
                } else {
                    false
                }
            }
            None => {
                self.last_cursor = Some(cursor);
                false
            }
        };
        let popup_open = self.state.active_popup() != POPUP_NONE;
        let alt_down = is_alt_down();
        let left_down = is_left_button_down();
        let right_down = is_right_button_down();
        let drag_btn_down = left_down || right_down;
        let prev_btn_down = self.prev_drag_button_down;
        self.prev_drag_button_down = drag_btn_down;

        if self.handle_alt_drag_tick(
            cursor,
            popup_open,
            alt_down,
            left_down,
            right_down,
            prev_btn_down,
        ) {
            self.ffm_pending = None;
            return;
        }

        if !self.cfg.focus_follows_mouse {
            self.ffm_pending = None;
            return;
        }
        let hover_hwnd = window_under_cursor(cursor);
        let is_managed_hover = hover_hwnd.is_some_and(|h| self.tree.windows.contains_key(&h));
        let is_hover_displayed = hover_hwnd.is_some_and(|h| self.is_window_displayed(h));
        let step = ffm_step(
            FfmInputs {
                enabled: self.cfg.focus_follows_mouse,
                paused: self.tree.paused,
                popup_open,
                in_movesize: self.in_movesize,
                alt_drag_active: self.alt_drag.is_some(),
                mouse_button_down: drag_btn_down || any_mouse_button_down(),
                any_fullscreen: self.any_displayed_fullscreen(),
                cursor_moved,
                hover_hwnd,
                focused_hwnd: self.tree.focused_hwnd,
                is_managed_hover,
                is_hover_displayed,
            },
            self.ffm_pending,
            Instant::now(),
        );
        self.ffm_pending = step.next_pending;
        if let Some(target) = step.focus_hwnd {
            let hwnd = HWND(target as _);
            if unsafe { IsWindow(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() } {
                let prev_ws = self.tree.focused_workspace_name();
                if self.tree.set_focus(target) {
                    self.suppress_events = true;
                    focus_window_reliable(hwnd);
                    self.suppress_events = false;
                    let next_ws = self.tree.focused_workspace_name();
                    if prev_ws != next_ws {
                        self.apply_layout(false, false);
                    } else {
                        self.publish_state();
                        self.publish_borders(true);
                    }
                }
            }
        }
    }

    fn handle_alt_drag_tick(
        &mut self,
        cursor: (i32, i32),
        popup_open: bool,
        alt_down: bool,
        left_down: bool,
        right_down: bool,
        prev_btn_down: bool,
    ) -> bool {
        if let Some(mut drag) = self.alt_drag {
            let btn_down = match drag.kind {
                AltDragKind::Move => left_down,
                AltDragKind::Resize => right_down,
            };
            let hwnd = HWND(drag.hwnd as _);
            let alive = unsafe { IsWindow(hwnd).as_bool() };
            let fg = unsafe { GetForegroundWindow().0 as isize };
            // Latch once foreground actually lands so a delayed transition doesn't abort the drag.
            if !drag.focus_established && fg == drag.hwnd {
                drag.focus_established = true;
            }
            let focus_lost = drag.focus_established && fg != 0 && fg != drag.hwnd;
            if !alive
                || !alt_drag_should_continue(
                    self.cfg.alt_drag_windows,
                    self.tree.paused,
                    popup_open,
                    alt_down,
                    btn_down,
                    focus_lost,
                )
            {
                self.clear_alt_drag(alive && !focus_lost);
                return true;
            }
            if !drag.activated {
                if !alt_drag_exceeded_threshold(drag.start_cursor, cursor) {
                    self.alt_drag = Some(drag);
                    return true;
                }
                drag.activated = true;
                if matches!(drag.kind, AltDragKind::Move) {
                    let _ = self.tree.float_window_at(drag.hwnd, drag.start_rect);
                }
                let _ = self.tree.set_focus(drag.hwnd);
                self.suppress_events = true;
                focus_window_reliable(hwnd);
                self.suppress_events = false;
                drag.focus_established = unsafe { GetForegroundWindow().0 as isize == drag.hwnd };
                self.publish_state();
            }
            let next_rect = compute_alt_drag_rect(
                drag.kind,
                drag.start_cursor,
                drag.start_rect,
                drag.min_size,
                cursor,
            );
            if next_rect != drag.last_rect {
                let (li, ti, ri, bi) = invisible_frame_insets(hwnd);
                let x = next_rect.left - li;
                let y = next_rect.top - ti;
                let w = (next_rect.width() + li + ri).max(80);
                let h = (next_rect.height() + ti + bi).max(60);
                let flags = SWP_NOACTIVATE
                    | SWP_NOZORDER
                    | if matches!(drag.kind, AltDragKind::Move) {
                        SWP_NOSIZE
                    } else {
                        Default::default()
                    };
                let res = unsafe { SetWindowPos(hwnd, HWND::default(), x, y, w, h, flags) };
                if res.is_err() {
                    if unsafe { GetLastError() } == ERROR_ACCESS_DENIED {
                        self.ignored_uipi.insert(drag.hwnd);
                    }
                    self.clear_alt_drag(false);
                    return true;
                }
                drag.last_rect = next_rect;
                self.tree.update_floating_rect(drag.hwnd, next_rect);
                self.last_placed_rects.insert(drag.hwnd, next_rect);
                self.publish_borders(false);
            }
            self.alt_drag = Some(drag);
            return true;
        }

        if prev_btn_down || self.in_movesize {
            return false;
        }
        let Some(kind) = alt_drag_start_kind(
            self.cfg.alt_drag_windows,
            self.tree.paused,
            popup_open,
            alt_down,
            left_down,
            right_down,
        ) else {
            return false;
        };
        if self.any_displayed_fullscreen() {
            return false;
        }
        let Some(raw) = window_under_cursor(cursor) else {
            return false;
        };
        if self.ignored_uipi.contains(&raw) || !self.is_window_displayed(raw) {
            return false;
        }
        let Some(win) = self.tree.windows.get(&raw) else {
            return false;
        };
        if !alt_drag_can_start(kind, win.mode) {
            return false;
        }
        let hwnd = HWND(raw as _);
        let start_rect = extended_frame_rect(hwnd)
            .map(rect_to_wm)
            .or(match win.mode {
                WindowMode::Floating(r) => Some(r),
                _ => None,
            });
        let Some(start_rect) = start_rect else {
            return false;
        };
        self.alt_drag = Some(AltDragState {
            hwnd: raw,
            kind,
            start_cursor: cursor,
            start_rect,
            last_rect: start_rect,
            min_size: win.min_size,
            activated: false,
            focus_established: false,
        });
        self.sync_pointer_timer();
        true
    }
}
