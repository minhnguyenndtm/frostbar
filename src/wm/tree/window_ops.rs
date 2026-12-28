use super::*;

impl WmTree {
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

    /// Converts a tiled window to floating in-place at `rect` (preserving its current bounds).
    pub fn float_window_at(&mut self, hwnd: isize, rect: Rect) -> bool {
        if self.is_in_any_scratchpad(hwnd) {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if !matches!(win.mode, WindowMode::Tiling) {
            return false;
        }
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            if !ws.floating_order.contains(&hwnd) {
                ws.floating_order.push(hwnd);
            }
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Floating(rect);
        }
        true
    }

    /// Snaps the focused window to a floating preset rectangle on its monitor.
    /// Automatically converts a tiled window to floating; ignores desk, minimized, and fullscreen.
    pub fn snap_focused_floating(&mut self, preset: SnapPreset, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        if self
            .focused_monitor()
            .and_then(|m| self.displayed_ws.get(&m.id))
            .is_some_and(|wn| is_desk_name(wn))
        {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if matches!(win.mode, WindowMode::Minimized | WindowMode::Fullscreen) {
            return false;
        }
        let in_scratchpad = self.is_in_any_scratchpad(hwnd);
        if !in_scratchpad && is_desk_name(&win.workspace_id) {
            return false;
        }
        let mon = if in_scratchpad {
            self.focused_monitor().cloned()
        } else {
            self.workspaces
                .get(&win.workspace_id)
                .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
                .or_else(|| self.focused_monitor())
                .cloned()
        };
        let Some(mon) = mon else {
            return false;
        };
        let usable = self.usable_area(&mon, cfg);
        let gap = self.scaled_inner_gap(&mon, cfg);
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        let target = compute_snap_rect(usable, gap, scale, preset);
        if !in_scratchpad && matches!(win.mode, WindowMode::Tiling) {
            if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                BspNode::remove(&mut ws.root, hwnd);
                if !ws.floating_order.contains(&hwnd) {
                    ws.floating_order.push(hwnd);
                }
            }
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Floating(target);
            true
        } else {
            false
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

    pub fn set_window_opacity(&mut self, hwnd: isize, pct: u8) -> Option<u8> {
        let clamped = pct.clamp(MIN_OPACITY_PCT, MAX_OPACITY_PCT);
        let w = self.windows.get_mut(&hwnd)?;
        if w.opacity_pct == clamped {
            return None;
        }
        w.opacity_pct = clamped;
        Some(clamped)
    }

    pub fn set_opacity_focused(&mut self, pct: u8) -> Option<(isize, u8)> {
        let hwnd = self.focused_hwnd?;
        self.set_window_opacity(hwnd, pct).map(|v| (hwnd, v))
    }

    pub fn adjust_opacity_focused(&mut self, delta: i16) -> Option<(isize, u8)> {
        let hwnd = self.focused_hwnd?;
        let cur = self.windows.get(&hwnd)?.opacity_pct as i16;
        let next = (cur + delta).clamp(MIN_OPACITY_PCT as i16, MAX_OPACITY_PCT as i16) as u8;
        self.set_window_opacity(hwnd, next).map(|v| (hwnd, v))
    }

    pub fn toggle_opacity_focused(&mut self) -> Option<(isize, u8)> {
        let hwnd = self.focused_hwnd?;
        let cur = self.windows.get(&hwnd)?.opacity_pct;
        let target = if cur >= MAX_OPACITY_PCT {
            TOGGLE_OPACITY_PCT
        } else {
            MAX_OPACITY_PCT
        };
        self.set_window_opacity(hwnd, target).map(|v| (hwnd, v))
    }

    pub fn set_window_topmost(&mut self, hwnd: isize, topmost: bool) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        if w.topmost == topmost {
            return false;
        }
        w.topmost = topmost;
        true
    }

    pub fn toggle_topmost_focused(&mut self) -> Option<(isize, bool)> {
        let hwnd = self.focused_hwnd?;
        let next = !self.windows.get(&hwnd)?.topmost;
        self.set_window_topmost(hwnd, next).then_some((hwnd, next))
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

    /// Swaps the order/slot of two managed windows within the same non-desk workspace
    /// (either both tiled in `ws.root` or both floating in `ws.floating_order`).
    pub fn swap_windows(&mut self, a: isize, b: isize) -> bool {
        if a == b || self.is_in_any_scratchpad(a) || self.is_in_any_scratchpad(b) {
            return false;
        }
        let (Some(ws_a), Some(ws_b)) = (
            self.windows.get(&a).map(|w| w.workspace_id.as_str()),
            self.windows.get(&b).map(|w| w.workspace_id.as_str()),
        ) else {
            return false;
        };
        if ws_a != ws_b || is_desk_name(ws_a) {
            return false;
        }
        let ws_name = ws_a.to_string();
        let Some(ws) = self.workspaces.get_mut(&ws_name) else {
            return false;
        };
        if let Some(root) = ws.root.as_mut() {
            if root.contains(a) && root.contains(b) {
                root.swap_leaves(a, b);
                return true;
            }
        }
        if let (Some(ia), Some(ib)) = (
            ws.floating_order.iter().position(|&h| h == a),
            ws.floating_order.iter().position(|&h| h == b),
        ) {
            ws.floating_order.swap(ia, ib);
            return true;
        }
        false
    }
}
