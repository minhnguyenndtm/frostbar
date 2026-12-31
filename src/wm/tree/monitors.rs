use super::*;

/// Remaps a floating window rect proportionally from `from` monitor into `to` monitor,
/// scaling size by relative DPI and clamping safely inside `to.rect` (supports signed `i32`).
pub(super) fn remap_floating_rect(rect: Rect, from: &MonitorRect, to: &MonitorRect) -> Rect {
    let from_w = from.rect.width().max(1);
    let from_h = from.rect.height().max(1);
    let to_w = to.rect.width().max(1);
    let to_h = to.rect.height().max(1);
    let dpi_ratio = if from.dpi > 0.0 && to.dpi > 0.0 {
        (to.dpi / from.dpi).clamp(0.25, 4.0) as f64
    } else {
        1.0
    };
    let min_w = 120.min(to_w);
    let min_h = 80.min(to_h);
    let new_w = ((rect.width() as f64 * dpi_ratio).round() as i32).clamp(min_w, to_w);
    let new_h = ((rect.height() as f64 * dpi_ratio).round() as i32).clamp(min_h, to_h);
    let rel_x = (rect.left as f64 - from.rect.left as f64) / from_w as f64;
    let rel_y = (rect.top as f64 - from.rect.top as f64) / from_h as f64;
    let left = (to.rect.left + (rel_x * to_w as f64).round() as i32)
        .clamp(to.rect.left, (to.rect.right - new_w).max(to.rect.left));
    let top = (to.rect.top + (rel_y * to_h as f64).round() as i32)
        .clamp(to.rect.top, (to.rect.bottom - new_h).max(to.rect.top));
    Rect {
        left,
        top,
        right: left + new_w,
        bottom: top + new_h,
    }
}

impl WmTree {
    pub(super) fn primary_monitor_id(&self) -> Option<&str> {
        self.monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.monitors.first())
            .map(|m| m.id.as_str())
    }

    pub fn sync_monitors(&mut self, monitors: Vec<MonitorRect>) {
        if monitors.is_empty() {
            return;
        }
        let prev_focused_id = self
            .monitors
            .get(self.focused_monitor_idx)
            .map(|m| m.id.clone());

        self.monitors = monitors;
        let primary_id = self
            .primary_monitor_id()
            .expect("non-empty monitors")
            .to_string();

        // Ensure configured keep-alive workspaces exist and honour pinned monitor rules.
        for name in &self.configured_workspaces {
            let target_mon = self
                .workspace_monitors
                .get(name)
                .and_then(|sel| resolve_monitor_target(sel, &self.monitors))
                .unwrap_or_else(|| primary_id.clone());
            let configured_label = self.workspace_names.get(name).cloned();
            self.workspaces.entry(name.clone()).or_insert_with(|| {
                Workspace::new(name.clone(), configured_label, target_mon, true)
            });
        }

        let valid_ids: Vec<String> = self.monitors.iter().map(|m| m.id.clone()).collect();
        for (name, ws) in self.workspaces.iter_mut() {
            if let Some(sel) = self.workspace_monitors.get(name) {
                if let Some(target_mon) = resolve_monitor_target(sel, &self.monitors) {
                    ws.monitor_id = target_mon;
                    continue;
                }
            }
            if !valid_ids.contains(&ws.monitor_id) {
                ws.monitor_id = primary_id.clone();
            }
        }
        self.displayed_ws.retain(|mid, _| valid_ids.contains(mid));

        // Drop displayed assignments that no longer belong to the monitor.
        let mismatched: Vec<String> = self
            .displayed_ws
            .iter()
            .filter_map(|(mid, wn)| {
                let ok = self
                    .workspaces
                    .get(wn)
                    .is_some_and(|w| w.monitor_id == *mid);
                if ok {
                    None
                } else {
                    Some(mid.clone())
                }
            })
            .collect();
        for mid in mismatched {
            self.displayed_ws.remove(&mid);
        }

        // Ensure every monitor has a displayed workspace belonging to that monitor.
        for mon in &self.monitors {
            let needs_ws = self.displayed_ws.get(&mon.id).is_none_or(|wn| {
                !self
                    .workspaces
                    .get(wn)
                    .is_some_and(|w| w.monitor_id == mon.id)
            });
            if needs_ws {
                let existing = self
                    .workspaces
                    .values()
                    .filter(|w| {
                        w.monitor_id == mon.id
                            && !self.displayed_ws.values().any(|dw| dw == &w.name)
                    })
                    .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                    .map(|w| w.name.clone());
                let chosen = existing
                    .or_else(|| {
                        // Reuse an unpinned, undisplayed keep-alive workspace before synthesizing a new number.
                        let movable = self
                            .workspaces
                            .values()
                            .filter(|w| {
                                w.keep_alive
                                    && !self.workspace_monitors.contains_key(&w.name)
                                    && !self.displayed_ws.values().any(|dw| dw == &w.name)
                            })
                            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                            .map(|w| w.name.clone());
                        if let Some(name) = movable {
                            if let Some(ws) = self.workspaces.get_mut(&name) {
                                ws.monitor_id = mon.id.clone();
                            }
                            return Some(name);
                        }
                        None
                    })
                    .unwrap_or_else(|| {
                        let mut n = 1usize;
                        loop {
                            let cand = n.to_string();
                            if !self.workspaces.contains_key(&cand) {
                                let label = self.workspace_names.get(&cand).cloned();
                                self.workspaces.insert(
                                    cand.clone(),
                                    Workspace::new(cand.clone(), label, mon.id.clone(), true),
                                );
                                break cand;
                            }
                            n += 1;
                        }
                    });
                self.displayed_ws.insert(mon.id.clone(), chosen);
            }
        }

        self.focused_monitor_idx = prev_focused_id
            .and_then(|id| self.monitors.iter().position(|m| m.id == id))
            .or_else(|| self.monitors.iter().position(|m| m.is_primary))
            .unwrap_or(0);

        let focus_still_valid = self.focused_hwnd.is_some_and(|fh| {
            self.windows.get(&fh).is_some_and(|w| {
                !matches!(w.mode, WindowMode::Minimized)
                    && self.workspaces.get(&w.workspace_id).is_some_and(|ws| {
                        self.displayed_ws
                            .get(&ws.monitor_id)
                            .is_some_and(|d| d == &ws.name)
                    })
            })
        });
        if !focus_still_valid {
            self.focused_hwnd = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
    }

    pub fn focused_monitor(&self) -> Option<&MonitorRect> {
        self.monitors.get(self.focused_monitor_idx)
    }

    pub fn focused_workspace_name(&self) -> Option<String> {
        let mid = &self.focused_monitor()?.id;
        self.displayed_ws.get(mid).cloned()
    }

    fn real_workspace_for_monitor(&self, mon_id: &str) -> Option<String> {
        if let Some(ws) = self.displayed_ws.get(mon_id) {
            if !is_desk_name(ws) {
                return Some(ws.clone());
            }
        }
        self.desktop_toggle
            .workspaces
            .get(mon_id)
            .filter(|n| {
                !is_desk_name(n)
                    && self.workspaces.contains_key(*n)
                    && !self.displayed_ws.values().any(|d| d == *n)
            })
            .cloned()
            .or_else(|| {
                self.workspaces
                    .values()
                    .filter(|w| w.monitor_id == mon_id && !is_desk_name(&w.name))
                    .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                    .map(|w| w.name.clone())
            })
    }

    /// Focuses the monitor at `focused_monitor_idx + delta` (wrapping around),
    /// exiting `0 Desk` safely if the target monitor is currently showing a desk.
    pub fn focus_relative_monitor(&mut self, delta: i32) -> bool {
        let len = self.monitors.len();
        if len < 2 || delta == 0 {
            return false;
        }
        let target_idx =
            (self.focused_monitor_idx as i64 + delta as i64).rem_euclid(len as i64) as usize;
        if target_idx == self.focused_monitor_idx {
            return false;
        }
        let target_mon_id = self.monitors[target_idx].id.clone();
        let target_on_desk = self
            .displayed_ws
            .get(&target_mon_id)
            .is_some_and(|wn| is_desk_name(wn));
        if target_on_desk {
            self.exit_desktop_all();
        }
        let Some(target_ws) = self.real_workspace_for_monitor(&target_mon_id) else {
            return false;
        };
        if self.displayed_ws.get(&target_mon_id).map(String::as_str) != Some(target_ws.as_str()) {
            self.focus_workspace(&target_ws)
        } else {
            self.focused_monitor_idx = target_idx;
            self.focused_hwnd = self
                .workspaces
                .get(&target_ws)
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
            true
        }
    }

    /// Moves the focused window to a real workspace on the monitor at
    /// `focused_monitor_idx + delta` (wrapping around), never placing windows on `0 Desk`.
    pub fn move_focused_to_relative_monitor(&mut self, delta: i32, follow: bool) -> bool {
        let len = self.monitors.len();
        if len < 2 || delta == 0 {
            return false;
        }
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let target_idx =
            (self.focused_monitor_idx as i64 + delta as i64).rem_euclid(len as i64) as usize;
        if target_idx == self.focused_monitor_idx {
            return false;
        }
        let target_mon_id = self.monitors[target_idx].id.clone();
        let target_on_desk = self
            .displayed_ws
            .get(&target_mon_id)
            .is_some_and(|wn| is_desk_name(wn));
        let Some(target_ws) = self.real_workspace_for_monitor(&target_mon_id) else {
            return false;
        };
        if target_on_desk && follow {
            self.exit_desktop_all();
        }
        self.move_window_to_workspace(hwnd, &target_ws, follow)
    }

    fn remap_workspace_floating_windows(
        &mut self,
        ws_name: &str,
        from: &MonitorRect,
        to: &MonitorRect,
    ) {
        let hwnds = self
            .workspaces
            .get(ws_name)
            .map(Workspace::all_hwnds)
            .unwrap_or_default();
        for hwnd in hwnds {
            let Some(w) = self.windows.get_mut(&hwnd) else {
                continue;
            };
            if let WindowMode::Floating(r) = w.mode {
                w.mode = WindowMode::Floating(remap_floating_rect(r, from, to));
            }
            if let Some(WindowMode::Floating(r)) = w.prev_non_fs_mode {
                w.prev_non_fs_mode = Some(WindowMode::Floating(remap_floating_rect(r, from, to)));
            }
            if let Some(WindowMode::Floating(r)) = w.prev_non_min_mode {
                w.prev_non_min_mode = Some(WindowMode::Floating(remap_floating_rect(r, from, to)));
            }
        }
    }

    fn pick_fallback_workspace_for_monitor(
        &mut self,
        mon_id: &str,
        exclude_ws: &str,
        displaced_ws: Option<&str>,
    ) -> String {
        let existing = self
            .workspaces
            .values()
            .filter(|w| {
                w.monitor_id == mon_id
                    && w.name != exclude_ws
                    && !is_desk_name(&w.name)
                    && !self.displayed_ws.values().any(|dw| dw == &w.name)
            })
            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
            .map(|w| w.name.clone());
        if let Some(name) = existing {
            return name;
        }
        let reusable = self
            .workspaces
            .values()
            .filter(|w| {
                w.keep_alive
                    && w.is_empty()
                    && !is_desk_name(&w.name)
                    && w.name != exclude_ws
                    && displaced_ws != Some(w.name.as_str())
                    && !self.workspace_monitors.contains_key(&w.name)
                    && !self.displayed_ws.values().any(|dw| dw == &w.name)
            })
            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
            .map(|w| w.name.clone());
        if let Some(name) = reusable {
            if let Some(ws) = self.workspaces.get_mut(&name) {
                ws.monitor_id = mon_id.to_string();
            }
            return name;
        }
        let mut n = 1usize;
        loop {
            let cand = n.to_string();
            if !self.workspaces.contains_key(&cand) {
                let label = self.workspace_names.get(&cand).cloned();
                self.workspaces.insert(
                    cand.clone(),
                    Workspace::new(cand.clone(), label, mon_id.to_string(), true),
                );
                return cand;
            }
            n += 1;
        }
    }

    /// Swaps the active workspaces between the focused monitor and the monitor at
    /// `focused_monitor_idx + delta` (wrapping around), preserving tiled/floating state
    /// and refusing to swap when either monitor is on `0 Desk`.
    pub fn swap_active_workspaces(&mut self, delta: i32) -> bool {
        let len = self.monitors.len();
        if len < 2 || delta == 0 {
            return false;
        }
        let cur_idx = self.focused_monitor_idx;
        let target_idx = (cur_idx as i64 + delta as i64).rem_euclid(len as i64) as usize;
        if target_idx == cur_idx {
            return false;
        }
        let cur_mon = self.monitors[cur_idx].clone();
        let target_mon = self.monitors[target_idx].clone();
        let (Some(cur_ws), Some(target_ws)) = (
            self.displayed_ws.get(&cur_mon.id).cloned(),
            self.displayed_ws.get(&target_mon.id).cloned(),
        ) else {
            return false;
        };
        if is_desk_name(&cur_ws)
            || is_desk_name(&target_ws)
            || cur_ws == target_ws
            || !self.workspaces.contains_key(&cur_ws)
            || !self.workspaces.contains_key(&target_ws)
        {
            return false;
        }

        if let Some(ws) = self.workspaces.get_mut(&cur_ws) {
            ws.monitor_id = target_mon.id.clone();
        }
        if let Some(ws) = self.workspaces.get_mut(&target_ws) {
            ws.monitor_id = cur_mon.id.clone();
            ws.has_notification = false;
        }
        self.workspace_monitors
            .insert(cur_ws.clone(), target_mon.id.clone());
        self.workspace_monitors
            .insert(target_ws.clone(), cur_mon.id.clone());
        self.displayed_ws
            .insert(cur_mon.id.clone(), target_ws.clone());
        self.displayed_ws
            .insert(target_mon.id.clone(), cur_ws.clone());

        self.remap_workspace_floating_windows(&cur_ws, &cur_mon, &target_mon);
        self.remap_workspace_floating_windows(&target_ws, &target_mon, &cur_mon);

        self.focused_hwnd = self
            .workspaces
            .get(&target_ws)
            .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        if let Some(fh) = self.focused_hwnd {
            if let Some(w) = self.windows.get_mut(&fh) {
                w.has_notification = false;
            }
        }
        true
    }

    /// Moves the focused monitor's active workspace to the monitor at
    /// `focused_monitor_idx + delta` (wrapping around), choosing a valid fallback real
    /// workspace for the vacated monitor and preserving `0 Desk` guards.
    pub fn move_workspace_to_relative_monitor(&mut self, delta: i32) -> bool {
        let len = self.monitors.len();
        if len < 2 || delta == 0 {
            return false;
        }
        let cur_idx = self.focused_monitor_idx;
        let target_idx = (cur_idx as i64 + delta as i64).rem_euclid(len as i64) as usize;
        if target_idx == cur_idx {
            return false;
        }
        let cur_mon = self.monitors[cur_idx].clone();
        let target_mon = self.monitors[target_idx].clone();
        let Some(ws_name) = self.displayed_ws.get(&cur_mon.id).cloned() else {
            return false;
        };
        if is_desk_name(&ws_name) || !self.workspaces.contains_key(&ws_name) {
            return false;
        }

        let prev_target_ws = self.displayed_ws.get(&target_mon.id).cloned();
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.monitor_id = target_mon.id.clone();
            ws.has_notification = false;
        }
        self.workspace_monitors
            .insert(ws_name.clone(), target_mon.id.clone());
        self.displayed_ws.remove(&cur_mon.id);
        self.displayed_ws
            .insert(target_mon.id.clone(), ws_name.clone());

        let fallback_ws = self.pick_fallback_workspace_for_monitor(
            &cur_mon.id,
            &ws_name,
            prev_target_ws.as_deref(),
        );
        self.displayed_ws.insert(cur_mon.id.clone(), fallback_ws);

        // Drop an empty non-keep-alive workspace (such as `0 Desk`) displaced on the target monitor.
        if let Some(prev) = prev_target_ws {
            if prev != ws_name
                && !self.displayed_ws.values().any(|d| d == &prev)
                && self
                    .workspaces
                    .get(&prev)
                    .is_some_and(|w| !w.keep_alive && w.is_empty())
            {
                self.workspaces.remove(&prev);
            }
        }

        self.remap_workspace_floating_windows(&ws_name, &cur_mon, &target_mon);
        self.focused_monitor_idx = target_idx;

        let keep_focus = self.focused_hwnd.is_some_and(|fh| {
            self.windows.get(&fh).is_some_and(|w| {
                w.workspace_id == ws_name && !matches!(w.mode, WindowMode::Minimized)
            })
        });
        if !keep_focus {
            self.focused_hwnd = self
                .workspaces
                .get(&ws_name)
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        if let Some(fh) = self.focused_hwnd {
            if let Some(w) = self.windows.get_mut(&fh) {
                w.has_notification = false;
            }
        }
        true
    }

    pub fn monitor_idx_for_rect(&self, rect: Rect) -> usize {
        let (cx, cy) = rect.center();
        if let Some(i) = self
            .monitors
            .iter()
            .position(|m| m.rect.contains_point(cx, cy))
        {
            return i;
        }
        self.focused_monitor_idx
            .min(self.monitors.len().saturating_sub(1))
    }

    pub fn monitor_idx_for_drop(&self, rect: Rect) -> Option<usize> {
        if self.monitors.is_empty() {
            return None;
        }
        let (cx, cy) = rect.center();
        if let Some(i) = self
            .monitors
            .iter()
            .position(|m| m.rect.contains_point(cx, cy))
        {
            return Some(i);
        }
        let mut best_overlap: Option<(usize, i64)> = None;
        for (i, m) in self.monitors.iter().enumerate() {
            let x1 = rect.left.max(m.rect.left) as i64;
            let y1 = rect.top.max(m.rect.top) as i64;
            let x2 = rect.right.min(m.rect.right) as i64;
            let y2 = rect.bottom.min(m.rect.bottom) as i64;
            let area = (x2 - x1).max(0) * (y2 - y1).max(0);
            if area > 0 && best_overlap.is_none_or(|(_, best)| area > best) {
                best_overlap = Some((i, area));
            }
        }
        if let Some((i, _)) = best_overlap {
            return Some(i);
        }
        let mut nearest: Option<(usize, i64)> = None;
        for (i, m) in self.monitors.iter().enumerate() {
            let mx = (cx as i64).clamp(m.rect.left as i64, m.rect.right as i64);
            let my = (cy as i64).clamp(m.rect.top as i64, m.rect.bottom as i64);
            let dx = cx as i64 - mx;
            let dy = cy as i64 - my;
            let dist = dx * dx + dy * dy;
            if nearest.is_none_or(|(_, best)| dist < best) {
                nearest = Some((i, dist));
            }
        }
        nearest.map(|(i, _)| i)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remap_floating_rect_survives_degenerate_target_monitor() {
        let from = MonitorRect {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96.0,
            is_primary: true,
        };
        let degenerate = MonitorRect {
            id: "m2".into(),
            device_name: "DISPLAY2".into(),
            rect: Rect {
                left: -100,
                top: -50,
                right: -100,
                bottom: -50,
            },
            dpi: 144.0,
            is_primary: false,
        };
        let r = remap_floating_rect(
            Rect {
                left: 100,
                top: 100,
                right: 900,
                bottom: 700,
            },
            &from,
            &degenerate,
        );
        assert_eq!(r.left, -100);
        assert_eq!(r.top, -50);
    }
}
