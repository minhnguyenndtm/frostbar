use super::*;

impl WmTree {
    fn find_neighbor_from_rect(
        rects: &[(isize, Rect)],
        cur: Rect,
        exclude: Option<isize>,
        dir: Direction,
    ) -> Option<isize> {
        let (cx, cy) = cur.center();
        let mut best: Option<(i64, isize)> = None;
        for &(h, r) in rects {
            if exclude == Some(h) {
                continue;
            }
            let (nx, ny) = r.center();
            let dx = nx - cx;
            let dy = ny - cy;
            let valid = match dir {
                Direction::Left => dx < -2,
                Direction::Right => dx > 2,
                Direction::Up => dy < -2,
                Direction::Down => dy > 2,
            };
            if !valid {
                continue;
            }
            let (primary, secondary) = match dir {
                Direction::Left | Direction::Right => (dx.abs() as i64, dy.abs() as i64),
                Direction::Up | Direction::Down => (dy.abs() as i64, dx.abs() as i64),
            };
            let score = primary * 4 + secondary * 6;
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, h));
            }
        }
        best.map(|(_, h)| h)
    }

    fn find_neighbor(rects: &[(isize, Rect)], focused: isize, dir: Direction) -> Option<isize> {
        let &(_, cur) = rects.iter().find(|(h, _)| *h == focused)?;
        Self::find_neighbor_from_rect(rects, cur, Some(focused), dir)
    }

    pub(super) fn find_monitor_neighbor(&self, dir: Direction) -> Option<usize> {
        let cur = self.monitors.get(self.focused_monitor_idx)?;
        let (cx, cy) = cur.rect.center();
        let mut best: Option<(i64, usize)> = None;
        for (i, m) in self.monitors.iter().enumerate() {
            if i == self.focused_monitor_idx {
                continue;
            }
            let (nx, ny) = m.rect.center();
            let dx = nx - cx;
            let dy = ny - cy;
            let valid = match dir {
                Direction::Left => dx < -10,
                Direction::Right => dx > 10,
                Direction::Up => dy < -10,
                Direction::Down => dy > 10,
            };
            if !valid {
                continue;
            }
            let score = (dx.abs() as i64) + (dy.abs() as i64);
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, i));
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn focus_direction(&mut self, dir: Direction, cfg: &WmConfig) -> bool {
        let mut floating_fallback: Option<(String, isize)> = None;
        if let Some(hwnd) = self.focused_hwnd {
            if let Some(win) = self.windows.get(&hwnd) {
                let ws_name = win.workspace_id.clone();
                let mode = win.mode;
                let rects = self.current_tiled_rects(&ws_name, cfg);
                let target = match mode {
                    WindowMode::Floating(float_rect) => {
                        let found =
                            Self::find_neighbor_from_rect(&rects, float_rect, Some(hwnd), dir);
                        if found.is_none() {
                            let (cx, cy) = float_rect.center();
                            floating_fallback = rects
                                .iter()
                                .min_by_key(|(_, r)| {
                                    let (nx, ny) = r.center();
                                    (nx - cx).abs() as i64 + (ny - cy).abs() as i64
                                })
                                .map(|&(h, _)| (ws_name.clone(), h));
                        }
                        found
                    }
                    _ => Self::find_neighbor(&rects, hwnd, dir),
                };
                if let Some(target) = target {
                    self.focused_hwnd = Some(target);
                    if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                        ws.last_focused = Some(target);
                    }
                    return true;
                }
            }
        }
        if let Some(next_mon) = self.find_monitor_neighbor(dir) {
            self.focused_monitor_idx = next_mon;
            let mid = self.monitors[next_mon].id.clone();
            if let Some(ws_name) = self.displayed_ws.get(&mid).cloned() {
                self.focused_hwnd = self
                    .workspaces
                    .get(&ws_name)
                    .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
            }
            return true;
        }
        if let Some((ws_name, target)) = floating_fallback {
            self.focused_hwnd = Some(target);
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                ws.last_focused = Some(target);
            }
            return true;
        }
        false
    }

    pub fn move_direction(&mut self, dir: Direction, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let rects = self.current_tiled_rects(&ws_name, cfg);
        if let Some(target) = Self::find_neighbor(&rects, hwnd, dir) {
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                if let Some(root) = ws.root.as_mut() {
                    root.swap_leaves(hwnd, target);
                    return true;
                }
            }
        }
        if let Some(next_mon) = self.find_monitor_neighbor(dir) {
            let mid = self.monitors[next_mon].id.clone();
            if let Some(target_ws) = self.displayed_ws.get(&mid).cloned() {
                return self.move_window_to_workspace(hwnd, &target_ws, true);
            }
        }
        false
    }

    pub fn merge_direction(&mut self, dir: Direction, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(win) = self.windows.get(&hwnd) else {
            return false;
        };
        if !matches!(win.mode, WindowMode::Tiling) {
            return false;
        }
        let ws_name = win.workspace_id.clone();
        let layout_mode = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.layout_mode)
            .unwrap_or(LayoutMode::Bsp);
        let rects = self.current_tiled_rects(&ws_name, cfg);
        if layout_mode != LayoutMode::Bsp {
            let Some(target) = Self::find_neighbor(&rects, hwnd, dir) else {
                return false;
            };
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                if let Some(root) = ws.root.as_mut() {
                    root.swap_leaves(hwnd, target);
                    return true;
                }
            }
            return false;
        }
        if let Some(target) = Self::find_neighbor(&rects, hwnd, dir) {
            let (Some(cur_rect), Some(target_rect)) = (
                rects.iter().find(|(h, _)| *h == hwnd).map(|(_, r)| *r),
                rects.iter().find(|(h, _)| *h == target).map(|(_, r)| *r),
            ) else {
                return false;
            };
            let split_dir = match dir {
                Direction::Left | Direction::Right => SplitDir::Vertical,
                Direction::Up | Direction::Down => SplitDir::Horizontal,
            };
            let place_before = match split_dir {
                SplitDir::Vertical => cur_rect.center().1 < target_rect.center().1,
                SplitDir::Horizontal => cur_rect.center().0 < target_rect.center().0,
            };
            let Some(ws) = self.workspaces.get_mut(&ws_name) else {
                return false;
            };
            BspNode::remove(&mut ws.root, hwnd);
            if let Some(ref mut root) = ws.root {
                let inserted = if place_before {
                    root.insert_before(target, hwnd, split_dir)
                } else {
                    root.insert_after(target, hwnd, split_dir)
                };
                if !inserted {
                    root.insert_rightmost(hwnd, split_dir);
                }
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
            true
        } else {
            self.workspaces
                .get_mut(&ws_name)
                .is_some_and(|ws| BspNode::promote_to_edge(&mut ws.root, hwnd, dir))
        }
    }

    pub fn cycle_focus(&mut self) -> bool {
        let Some(ws_name) = self.focused_workspace_name() else {
            return false;
        };
        let list: Vec<isize> = self
            .workspaces
            .get(&ws_name)
            .map(|ws| {
                ws.all_hwnds()
                    .into_iter()
                    .filter(|h| {
                        !matches!(
                            self.windows.get(h).map(|w| w.mode),
                            Some(WindowMode::Minimized)
                        )
                    })
                    .collect()
            })
            .unwrap_or_default();
        if list.len() < 2 {
            return false;
        }
        let next = match self
            .focused_hwnd
            .and_then(|h| list.iter().position(|&x| x == h))
        {
            Some(i) => list[(i + 1) % list.len()],
            None => list[0],
        };
        self.focused_hwnd = Some(next);
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.last_focused = Some(next);
        }
        true
    }
}
