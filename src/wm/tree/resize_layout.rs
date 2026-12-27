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
