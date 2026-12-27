use super::*;

fn adjust_weight_pair(weights: &mut [f32], first_idx: usize, delta_pct: f32, min_w: f32) -> bool {
    if !delta_pct.is_finite() || delta_pct.abs() <= f32::EPSILON || first_idx + 1 >= weights.len() {
        return false;
    }
    let sum = weights[first_idx] + weights[first_idx + 1];
    let delta = (delta_pct / 100.0) * (weights.len() as f32);
    let max_first = (sum - min_w).max(min_w);
    let next_first = (weights[first_idx] + delta).clamp(min_w, max_first);
    let next_second = (sum - next_first).max(min_w);
    if (next_first - weights[first_idx]).abs() <= f32::EPSILON {
        return false;
    }
    weights[first_idx] = next_first;
    weights[first_idx + 1] = next_second;
    true
}

impl WmTree {
    /// Moves a window out of its workspace into the hidden scratchpad (floating).
    pub fn move_to_scratchpad(&mut self, hwnd: isize) -> bool {
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) else {
            return false;
        };
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
        }
        if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .workspaces
                .get(&win.workspace_id)
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if !matches!(w.mode, WindowMode::Floating(_)) {
                w.mode = WindowMode::Floating(scratchpad_rect(mon_rect));
            }
            w.sticky = false;
        }
        self.detach_from_named_scratchpad(hwnd);
        if !self.scratchpad.contains(&hwnd) {
            self.scratchpad.push(hwnd);
        }
        self.scratchpad_visible = false;
        true
    }

    /// Assigns a live window to a named scratchpad slot (`F11.14`), removing it from any
    /// workspace or prior scratchpad slot.
    pub fn assign_named_scratchpad(
        &mut self,
        name: &str,
        hwnd: isize,
        size: Option<(i32, i32)>,
        show: bool,
    ) -> bool {
        let key = name.trim();
        if key.is_empty() {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) else {
            return false;
        };

        // Detach from workspace, unnamed scratchpad, and any other named slot.
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
        }
        self.scratchpad.retain(|&h| h != hwnd);
        if self.scratchpad.is_empty() {
            self.scratchpad_visible = false;
        }
        self.detach_from_named_scratchpad(hwnd);

        let rect = match size {
            Some((w, h)) => mon_rect.centered(w, h),
            None => match win.mode {
                WindowMode::Floating(r) => mon_rect.centered(r.width(), r.height()),
                _ => scratchpad_rect(mon_rect),
            },
        };
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Floating(rect);
            w.sticky = false;
        }
        self.named_scratchpads.insert(
            key.to_string(),
            NamedScratchpadSlot {
                hwnd: Some(hwnd),
                visible: show,
            },
        );
        if show {
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        true
    }

    /// Toggles visibility of a named scratchpad slot (`F11.14`).
    /// Returns `Some(now_visible)` when the slot holds a live window, or `None` when empty/stale.
    pub fn toggle_named_scratchpad(
        &mut self,
        name: &str,
        size: Option<(i32, i32)>,
    ) -> Option<bool> {
        let key = name.trim();
        let hwnd = self.named_scratchpads.get(key).and_then(|s| s.hwnd)?;
        if !self.windows.contains_key(&hwnd) {
            if let Some(slot) = self.named_scratchpads.get_mut(key) {
                slot.hwnd = None;
                slot.visible = false;
            }
            return None;
        }
        let next_visible = !self.named_scratchpads[key].visible;
        if let Some(slot) = self.named_scratchpads.get_mut(key) {
            slot.visible = next_visible;
        }
        if next_visible {
            if let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) {
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    let rect = match size {
                        Some((rw, rh)) => mon_rect.centered(rw, rh),
                        None => match w.mode {
                            WindowMode::Floating(r) => mon_rect.centered(r.width(), r.height()),
                            _ => scratchpad_rect(mon_rect),
                        },
                    };
                    w.mode = WindowMode::Floating(rect);
                }
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        Some(next_visible)
    }

    /// Marks `hwnd` with an ASCII letter `a-z` (`F11.13`).
    pub fn set_mark(&mut self, key: char, hwnd: isize) -> bool {
        if !key.is_ascii_alphabetic() || !self.windows.contains_key(&hwnd) {
            return false;
        }
        self.marks.insert(key.to_ascii_lowercase(), hwnd);
        true
    }

    pub fn set_mark_focused(&mut self, key: char) -> bool {
        self.focused_hwnd.is_some_and(|h| self.set_mark(key, h))
    }

    pub fn clear_mark(&mut self, key: char) -> bool {
        if !key.is_ascii_alphabetic() {
            return false;
        }
        self.marks.remove(&key.to_ascii_lowercase()).is_some()
    }

    /// Jumps focus to the window marked with `key`, pruning stale marks automatically (`F11.13`).
    pub fn jump_mark(&mut self, key: char) -> bool {
        if !key.is_ascii_alphabetic() {
            return false;
        }
        let k = key.to_ascii_lowercase();
        let Some(&hwnd) = self.marks.get(&k) else {
            return false;
        };
        if !self.windows.contains_key(&hwnd) {
            self.marks.remove(&k);
            return false;
        }
        if self.scratchpad.contains(&hwnd) {
            if matches!(
                self.windows.get(&hwnd).map(|w| w.mode),
                Some(WindowMode::Minimized)
            ) {
                self.set_minimized(hwnd, false);
            }
            if !self.scratchpad_visible {
                self.toggle_scratchpad();
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        let named_slot = self
            .named_scratchpads
            .iter()
            .find(|(_, s)| s.hwnd == Some(hwnd))
            .map(|(n, s)| (n.clone(), s.visible));
        if let Some((slot_name, vis)) = named_slot {
            if matches!(
                self.windows.get(&hwnd).map(|w| w.mode),
                Some(WindowMode::Minimized)
            ) {
                self.set_minimized(hwnd, false);
            }
            if !vis {
                let _ = self.toggle_named_scratchpad(&slot_name, None);
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        self.focus_or_restore(hwnd).is_some()
    }

    /// Shows or hides the scratchpad. Returns `false` when the scratchpad is empty.
    pub fn toggle_scratchpad(&mut self) -> bool {
        if self.scratchpad.is_empty() {
            return false;
        }
        self.scratchpad_visible = !self.scratchpad_visible;
        if self.scratchpad_visible {
            let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) else {
                return false;
            };
            for h in self.scratchpad.clone() {
                let Some(w) = self.windows.get_mut(&h) else {
                    continue;
                };
                if let WindowMode::Floating(r) = w.mode {
                    let (cw, ch) = (r.width(), r.height());
                    w.mode = WindowMode::Floating(mon_rect.centered(cw, ch));
                }
            }
            let last_visible = self.scratchpad.iter().rev().copied().find(|h| {
                !matches!(
                    self.windows.get(h).map(|w| w.mode),
                    None | Some(WindowMode::Minimized)
                )
            });
            if let Some(h) = last_visible {
                self.focused_hwnd = Some(h);
            }
        } else {
            let hidden_focus = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
            self.focused_hwnd = hidden_focus;
        }
        true
    }

    pub fn toggle_floating(&mut self, centered: bool, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        if self.is_in_any_scratchpad(hwnd) {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let mon_rect = self
            .workspaces
            .get(&win.workspace_id)
            .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
            .map(|m| self.usable_area(m, cfg))
            .unwrap_or(Rect {
                left: 0,
                top: 46,
                right: 1280,
                bottom: 720,
            });

        match win.mode {
            WindowMode::Tiling => {
                let float_rect = if centered {
                    mon_rect.centered(
                        (mon_rect.width() as f32 * 0.65).round() as i32,
                        (mon_rect.height() as f32 * 0.7).round() as i32,
                    )
                } else {
                    mon_rect.centered(
                        (mon_rect.width() as f32 * 0.6).round() as i32,
                        (mon_rect.height() as f32 * 0.6).round() as i32,
                    )
                };
                if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                    BspNode::remove(&mut ws.root, hwnd);
                    if !ws.floating_order.contains(&hwnd) {
                        ws.floating_order.push(hwnd);
                    }
                }
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.mode = WindowMode::Floating(float_rect);
                }
                true
            }
            WindowMode::Floating(_) => {
                if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                    ws.floating_order.retain(|&h| h != hwnd);
                    if let Some(ref mut root) = ws.root {
                        root.insert_rightmost(hwnd, self.tiling_direction);
                    } else {
                        ws.root = Some(BspNode::Leaf(hwnd));
                    }
                }
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.mode = WindowMode::Tiling;
                }
                true
            }
            _ => false,
        }
    }

    /// Re-sizes and/or re-centers a floating window according to a window rule.
    /// Returns `false` when the window is not floating or no geometry was requested.
    pub fn apply_rule_geometry(
        &mut self,
        hwnd: isize,
        size: Option<(i32, i32)>,
        centered: bool,
        cfg: &WmConfig,
    ) -> bool {
        if size.is_none() && !centered {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let WindowMode::Floating(current) = win.mode else {
            return false;
        };
        let Some(mon_rect) = self
            .workspaces
            .get(&win.workspace_id)
            .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
            .map(|m| self.usable_area(m, cfg))
        else {
            return false;
        };
        let (w, h) = size.unwrap_or((current.width(), current.height()));
        let rect = if centered {
            mon_rect.centered(w, h)
        } else {
            Rect {
                left: current.left,
                top: current.top,
                right: current.left + w,
                bottom: current.top + h,
            }
        };
        if let Some(entry) = self.windows.get_mut(&hwnd) {
            entry.mode = WindowMode::Floating(rect);
        }
        true
    }

    pub fn set_tiling(&mut self) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        if self.is_in_any_scratchpad(hwnd) {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if matches!(win.mode, WindowMode::Tiling) {
            return false;
        }
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            ws.floating_order.retain(|&h| h != hwnd);
            if !ws.root.as_ref().is_some_and(|r| r.contains(hwnd)) {
                if let Some(ref mut root) = ws.root {
                    root.insert_rightmost(hwnd, self.tiling_direction);
                } else {
                    ws.root = Some(BspNode::Leaf(hwnd));
                }
            }
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Tiling;
            w.prev_non_fs_mode = None;
            w.prev_non_min_mode = None;
            w.sticky = false;
        }
        true
    }

    pub fn set_window_sticky(&mut self, hwnd: isize, sticky: bool, cfg: &WmConfig) -> bool {
        if self.is_in_any_scratchpad(hwnd) {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if sticky {
            if matches!(win.mode, WindowMode::Minimized | WindowMode::Fullscreen) {
                return false;
            }
            if matches!(win.mode, WindowMode::Tiling) {
                let rect = self
                    .current_tiled_rects(&win.workspace_id, cfg)
                    .into_iter()
                    .find(|&(h, _)| h == hwnd)
                    .map(|(_, r)| r)
                    .or_else(|| {
                        self.workspaces
                            .get(&win.workspace_id)
                            .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
                            .map(|m| scratchpad_rect(m.rect))
                    });
                let Some(rect) = rect else {
                    return false;
                };
                if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                    BspNode::remove(&mut ws.root, hwnd);
                    if !ws.floating_order.contains(&hwnd) {
                        ws.floating_order.push(hwnd);
                    }
                }
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.mode = WindowMode::Floating(rect);
                }
            }
            if let Some(w) = self.windows.get_mut(&hwnd) {
                w.sticky = true;
            }
            return true;
        }
        if !win.sticky {
            return false;
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.sticky = false;
        }
        let displayed = self
            .workspaces
            .get(&win.workspace_id)
            .map(|ws| ws.monitor_id.clone())
            .and_then(|mid| self.displayed_ws.get(&mid).cloned());
        if let Some(disp_ws) = displayed {
            if !is_desk_name(&disp_ws) && disp_ws != win.workspace_id {
                let floating_rect = match self.windows.get(&hwnd).map(|w| w.mode) {
                    Some(WindowMode::Floating(r)) => Some(r),
                    _ => None,
                };
                self.move_window_to_workspace(hwnd, &disp_ws, false);
                if let Some(rect) = floating_rect {
                    self.update_floating_rect(hwnd, rect);
                }
            }
        }
        true
    }

    pub fn toggle_sticky(&mut self, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(sticky) = self.windows.get(&hwnd).map(|w| w.sticky) else {
            return false;
        };
        self.set_window_sticky(hwnd, !sticky, cfg)
    }

    pub fn toggle_fullscreen(&mut self) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        if matches!(w.mode, WindowMode::Minimized) {
            return false;
        }
        if matches!(w.mode, WindowMode::Fullscreen) {
            let restore = w.prev_non_fs_mode.take().unwrap_or(WindowMode::Tiling);
            w.mode = restore;
        } else {
            w.prev_non_fs_mode = Some(w.mode);
            w.mode = WindowMode::Fullscreen;
        }
        true
    }

    pub fn set_minimized(&mut self, hwnd: isize, minimized: bool) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        if minimized && !matches!(w.mode, WindowMode::Minimized) {
            let ws_name = w.workspace_id.clone();
            w.prev_non_min_mode = Some(w.mode);
            w.mode = WindowMode::Minimized;
            if self.focused_hwnd == Some(hwnd)
                || self
                    .workspaces
                    .get(&ws_name)
                    .is_some_and(|ws| ws.last_focused == Some(hwnd))
            {
                let next = self.workspaces.get(&ws_name).and_then(|ws| {
                    ws.all_hwnds().into_iter().find(|&h| {
                        h != hwnd
                            && !matches!(
                                self.windows.get(&h).map(|m| m.mode),
                                Some(WindowMode::Minimized)
                            )
                    })
                });
                if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                    ws.last_focused = next;
                }
                if self.focused_hwnd == Some(hwnd) {
                    self.focused_hwnd = next;
                }
            }
            return true;
        }
        if !minimized && matches!(w.mode, WindowMode::Minimized) {
            let restore = w.prev_non_min_mode.take().unwrap_or(WindowMode::Tiling);
            w.mode = restore;
            return true;
        }
        false
    }

    pub fn toggle_minimized_focused(&mut self) -> Option<(isize, bool)> {
        if let Some(hwnd) = self.focused_hwnd {
            let currently_min = matches!(self.windows.get(&hwnd)?.mode, WindowMode::Minimized);
            self.set_minimized(hwnd, !currently_min);
            if currently_min {
                self.set_focus(hwnd);
            }
            return Some((hwnd, !currently_min));
        }
        let ws_name = self.focused_workspace_name()?;
        let target = self.workspaces.get(&ws_name).and_then(|ws| {
            ws.all_hwnds().into_iter().rev().find(|&h| {
                matches!(
                    self.windows.get(&h).map(|w| w.mode),
                    Some(WindowMode::Minimized)
                )
            })
        })?;
        self.set_minimized(target, false);
        self.set_focus(target);
        Some((target, false))
    }

    pub fn resize_focused(&mut self, dw_pct: f32, dh_pct: f32) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let Some(mode) = self.workspaces.get(&ws_name).map(|ws| ws.layout_mode) else {
            return false;
        };
        match mode {
            LayoutMode::Bsp => {
                let Some(ws) = self.workspaces.get_mut(&ws_name) else {
                    return false;
                };
                let Some(root) = ws.root.as_mut() else {
                    return false;
                };
                let mut changed = false;
                if dw_pct.is_finite() && dw_pct.abs() > f32::EPSILON {
                    changed |= root.resize_ancestor(hwnd, SplitDir::Horizontal, dw_pct / 100.0);
                }
                if dh_pct.is_finite() && dh_pct.abs() > f32::EPSILON {
                    changed |= root.resize_ancestor(hwnd, SplitDir::Vertical, dh_pct / 100.0);
                }
                changed
            }
            LayoutMode::MasterStack { master_ratio } => {
                if !dw_pct.is_finite() || dw_pct.abs() <= f32::EPSILON {
                    return false;
                }
                let mut leaves = Vec::new();
                if let Some(root) = self
                    .workspaces
                    .get(&ws_name)
                    .and_then(|ws| ws.root.as_ref())
                {
                    let is_visible = |h: isize| {
                        !matches!(
                            self.windows.get(&h).map(|w| w.mode),
                            Some(WindowMode::Minimized)
                        )
                    };
                    root.collect_visible_leaves(&is_visible, &mut leaves);
                }
                if leaves.len() < 2 || !leaves.contains(&hwnd) {
                    return false;
                }
                let sign = if leaves[0] == hwnd { 1.0 } else { -1.0 };
                let next = (master_ratio + (dw_pct / 100.0) * sign).clamp(0.25, 0.80);
                if (next - master_ratio).abs() <= f32::EPSILON {
                    return false;
                }
                if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                    ws.layout_mode = LayoutMode::MasterStack { master_ratio: next };
                    true
                } else {
                    false
                }
            }
            LayoutMode::Grid | LayoutMode::Monocle => false,
        }
    }

    pub fn resize_edge(&mut self, dx_pct: f32, dy_pct: f32, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if matches!(win.mode, WindowMode::Minimized | WindowMode::Fullscreen) {
            return false;
        }
        if let WindowMode::Floating(r) = win.mode {
            let mon = self
                .workspaces
                .get(&win.workspace_id)
                .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
                .or_else(|| self.focused_monitor());
            let Some(mon) = mon else {
                return false;
            };
            let mon = mon.rect;
            let dw = if dx_pct.is_finite() {
                (mon.width() as f32 * dx_pct / 100.0).round() as i32
            } else {
                0
            };
            let dh = if dy_pct.is_finite() {
                (mon.height() as f32 * dy_pct / 100.0).round() as i32
            } else {
                0
            };
            let nw = (r.width() + dw).clamp(win.min_size.0.max(160), mon.width());
            let nh = (r.height() + dh).clamp(win.min_size.1.max(120), mon.height());
            let (cx, cy) = r.center();
            let left = (cx - nw / 2).clamp(mon.left, (mon.right - nw).max(mon.left));
            let top = (cy - nh / 2).clamp(mon.top, (mon.bottom - nh).max(mon.top));
            let next = Rect {
                left,
                top,
                right: left + nw,
                bottom: top + nh,
            };
            if let Some(entry) = self.windows.get_mut(&hwnd) {
                entry.mode = WindowMode::Floating(next);
            }
            return next != r;
        }
        if !matches!(win.mode, WindowMode::Tiling) {
            return false;
        }
        let ws_name = win.workspace_id.clone();
        let Some(mode) = self.workspaces.get(&ws_name).map(|ws| ws.layout_mode) else {
            return false;
        };
        match mode {
            LayoutMode::Bsp => {
                let Some(root) = self
                    .workspaces
                    .get_mut(&ws_name)
                    .and_then(|ws| ws.root.as_mut())
                else {
                    return false;
                };
                let mut changed = false;
                if dx_pct.is_finite() && dx_pct.abs() > f32::EPSILON {
                    changed |=
                        root.resize_ancestor_edge(hwnd, SplitDir::Horizontal, dx_pct / 100.0);
                }
                if dy_pct.is_finite() && dy_pct.abs() > f32::EPSILON {
                    changed |= root.resize_ancestor_edge(hwnd, SplitDir::Vertical, dy_pct / 100.0);
                }
                changed
            }
            LayoutMode::MasterStack { master_ratio } => {
                let mut leaves = Vec::new();
                let is_visible = |h: isize| {
                    !matches!(
                        self.windows.get(&h).map(|w| w.mode),
                        Some(WindowMode::Minimized)
                    )
                };
                if let Some(root) = self
                    .workspaces
                    .get(&ws_name)
                    .and_then(|ws| ws.root.as_ref())
                {
                    root.collect_visible_leaves(&is_visible, &mut leaves);
                }
                if leaves.len() < 2 {
                    return false;
                }
                let mut changed = false;
                if dx_pct.is_finite() && dx_pct.abs() > f32::EPSILON {
                    let next = (master_ratio + dx_pct / 100.0).clamp(0.25, 0.80);
                    if (next - master_ratio).abs() > f32::EPSILON {
                        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                            ws.layout_mode = LayoutMode::MasterStack { master_ratio: next };
                        }
                        changed = true;
                    }
                }
                if dy_pct.is_finite() && dy_pct.abs() > f32::EPSILON {
                    if let Some(s_idx) = leaves[1..].iter().position(|&h| h == hwnd) {
                        let k = leaves.len() - 1;
                        if k >= 2 {
                            let ws = self.workspaces.get_mut(&ws_name).unwrap();
                            if ws.stack_weights.len() != k {
                                ws.stack_weights = vec![1.0; k];
                            }
                            let first_idx = if s_idx + 1 < k { s_idx } else { s_idx - 1 };
                            changed |=
                                adjust_weight_pair(&mut ws.stack_weights, first_idx, dy_pct, 0.2);
                        }
                    }
                }
                changed
            }
            LayoutMode::Grid => {
                let mut leaves = Vec::new();
                let is_visible = |h: isize| {
                    !matches!(
                        self.windows.get(&h).map(|w| w.mode),
                        Some(WindowMode::Minimized)
                    )
                };
                if let Some(root) = self
                    .workspaces
                    .get(&ws_name)
                    .and_then(|ws| ws.root.as_ref())
                {
                    root.collect_visible_leaves(&is_visible, &mut leaves);
                }
                let n = leaves.len();
                if n < 2 {
                    return false;
                }
                let Some(pos) = leaves.iter().position(|&h| h == hwnd) else {
                    return false;
                };
                let Some(mon) = self
                    .workspaces
                    .get(&ws_name)
                    .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
                else {
                    return false;
                };
                let usable = self.usable_area(mon, cfg);
                let row_counts = super::grid::grid_row_counts(n, usable);
                let mut rem = pos;
                let mut row_i = 0;
                while rem >= row_counts[row_i] {
                    rem -= row_counts[row_i];
                    row_i += 1;
                }
                let col_i = rem;
                let rows = row_counts.len();
                let mut changed = false;
                if dy_pct.is_finite() && dy_pct.abs() > f32::EPSILON && rows >= 2 {
                    let ws = self.workspaces.get_mut(&ws_name).unwrap();
                    if ws.grid_row_weights.len() != rows {
                        ws.grid_row_weights = vec![1.0; rows];
                    }
                    let first_r = if row_i + 1 < rows { row_i } else { row_i - 1 };
                    changed |= adjust_weight_pair(&mut ws.grid_row_weights, first_r, dy_pct, 0.2);
                }
                let rc = row_counts[row_i];
                if dx_pct.is_finite() && dx_pct.abs() > f32::EPSILON && rc >= 2 {
                    let ws = self.workspaces.get_mut(&ws_name).unwrap();
                    if ws.grid_col_weights.len() != rows
                        || ws
                            .grid_col_weights
                            .iter()
                            .zip(&row_counts)
                            .any(|(w, &c)| w.len() != c)
                    {
                        ws.grid_col_weights = row_counts.iter().map(|&c| vec![1.0; c]).collect();
                    }
                    let first_c = if col_i + 1 < rc { col_i } else { col_i - 1 };
                    if row_counts.iter().all(|&c| c == rc) {
                        for weights in &mut ws.grid_col_weights {
                            changed |= adjust_weight_pair(weights, first_c, dx_pct, 0.2);
                        }
                    } else {
                        changed |= adjust_weight_pair(
                            &mut ws.grid_col_weights[row_i],
                            first_c,
                            dx_pct,
                            0.2,
                        );
                    }
                }
                changed
            }
            LayoutMode::Monocle => false,
        }
    }

    pub fn cycle_layout(&mut self) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        let cycle = self.layout_cycle.clone();
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        let next = ws.layout_mode.next_in(&cycle);
        if next.as_str() == ws.layout_mode.as_str() {
            return false;
        }
        ws.layout_mode = next;
        true
    }

    pub fn set_layout(&mut self, mode: LayoutMode) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        if ws.layout_mode == mode {
            return false;
        }
        ws.layout_mode = mode;
        true
    }

    pub fn swap_master(&mut self) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        let Some(root) = ws.root.as_mut() else {
            return false;
        };
        root.swap_with_first(self.focused_hwnd.unwrap_or(isize::MIN))
    }

    pub fn balance_tree(&mut self) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        match ws.layout_mode {
            LayoutMode::Bsp => {
                let Some(root) = ws.root.as_mut() else {
                    return false;
                };
                root.balance_ratios();
                true
            }
            LayoutMode::MasterStack { master_ratio } => {
                let ratio_changed = (master_ratio - 0.55).abs() > f32::EPSILON;
                let weights_changed = !ws.stack_weights.is_empty();
                if !ratio_changed && !weights_changed {
                    return false;
                }
                ws.layout_mode = LayoutMode::MasterStack { master_ratio: 0.55 };
                ws.stack_weights.clear();
                true
            }
            LayoutMode::Grid => {
                if ws.grid_row_weights.is_empty() && ws.grid_col_weights.is_empty() {
                    return false;
                }
                ws.grid_row_weights.clear();
                ws.grid_col_weights.clear();
                true
            }
            LayoutMode::Monocle => false,
        }
    }
}
