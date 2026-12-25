use super::*;

#[derive(Clone, Debug)]
pub struct WindowPlacement {
    pub hwnd: isize,
    pub rect: Rect,
    pub visible: bool,
    pub is_floating: bool,
    pub is_fullscreen: bool,
    pub is_minimized: bool,
    pub monitor_dpi: f32,
}

#[derive(Clone, Debug, Default)]
pub struct LayoutPlan {
    pub placements: Vec<WindowPlacement>,
    pub show_hwnds: Vec<isize>,
    pub hide_hwnds: Vec<isize>,
    pub focus_hwnd: Option<isize>,
}

fn try_layout_grid<M: Fn(isize) -> (i32, i32)>(
    usable: Rect,
    g: i32,
    leaves: &[isize],
    min_of: &M,
) -> Option<Vec<(isize, Rect, bool)>> {
    let n = leaves.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let portrait = usable.height() > usable.width();
    let rows = if portrait {
        (n as f32).sqrt().ceil() as usize
    } else {
        let cols = (n as f32).sqrt().ceil() as usize;
        n.div_ceil(cols)
    };
    let base = n / rows;
    let extra = n % rows;
    let mut row_slices: Vec<&[isize]> = Vec::with_capacity(rows);
    let mut start = 0usize;
    for r in 0..rows {
        let rc = base + usize::from(r < extra);
        row_slices.push(&leaves[start..start + rc]);
        start += rc;
    }

    let uw = usable.width();
    let uh = usable.height();
    let row_min_hs: Vec<i32> = row_slices
        .iter()
        .map(|row| row.iter().map(|&h| min_of(h).1).max().unwrap_or(0))
        .collect();
    let total_min_h = row_min_hs
        .iter()
        .copied()
        .fold(0i32, i32::saturating_add)
        .saturating_add(g.saturating_mul(rows as i32 - 1));
    if total_min_h > uh {
        return None;
    }
    for row in &row_slices {
        let total_min_w = row
            .iter()
            .map(|&h| min_of(h).0)
            .fold(0i32, i32::saturating_add)
            .saturating_add(g.saturating_mul(row.len() as i32 - 1));
        if total_min_w > uw {
            return None;
        }
    }

    let row_heights = bsp::allocate_1d(
        (uh - g * (rows as i32 - 1)).max(0),
        &vec![1.0f32; rows],
        &row_min_hs,
    );
    let mut out = Vec::with_capacity(n);
    let mut y = usable.top;
    for (ri, (row, rh)) in row_slices.into_iter().zip(row_heights).enumerate() {
        let bottom = if ri + 1 == rows {
            usable.bottom
        } else {
            (y + rh).min(usable.bottom)
        };
        let rc = row.len();
        let col_min_ws: Vec<i32> = row.iter().map(|&h| min_of(h).0).collect();
        let col_widths = bsp::allocate_1d(
            (uw - g * (rc as i32 - 1)).max(0),
            &vec![1.0f32; rc],
            &col_min_ws,
        );
        let mut x = usable.left;
        for (ci, (&h, cw)) in row.iter().zip(col_widths).enumerate() {
            let right = if ci + 1 == rc {
                usable.right
            } else {
                (x + cw).min(usable.right)
            };
            out.push((
                h,
                Rect {
                    left: x,
                    top: y,
                    right,
                    bottom,
                },
                false,
            ));
            x = right + g;
        }
        y = bottom + g;
    }
    Some(out)
}

impl super::WmTree {
    pub fn usable_area(&self, mon: &MonitorRect, cfg: &WmConfig) -> Rect {
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        let top = ((cfg.outer_top as f32) * scale).round() as i32;
        let right = ((cfg.outer_right as f32) * scale).round() as i32;
        let bottom = ((cfg.outer_bottom as f32) * scale).round() as i32;
        let left = ((cfg.outer_left as f32) * scale).round() as i32;
        Rect {
            left: mon.rect.left + left,
            top: mon.rect.top + top,
            right: (mon.rect.right - right).max(mon.rect.left + left + 100),
            bottom: (mon.rect.bottom - bottom).max(mon.rect.top + top + 80),
        }
    }

    pub fn scaled_inner_gap(&self, mon: &MonitorRect, cfg: &WmConfig) -> i32 {
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        ((cfg.inner_gap as f32) * scale).round() as i32
    }

    fn layout_workspace_tiled(
        &self,
        ws: &Workspace,
        usable: Rect,
        gap: i32,
    ) -> Vec<(isize, Rect, bool)> {
        let mut out = Vec::new();
        let Some(root) = &ws.root else {
            return out;
        };
        let is_visible = |h: isize| {
            !matches!(
                self.windows.get(&h).map(|w| w.mode),
                Some(WindowMode::Minimized)
            )
        };
        let min_of = |h: isize| self.windows.get(&h).map(|w| w.min_size).unwrap_or((0, 0));
        match ws.layout_mode {
            LayoutMode::Bsp => {
                root.layout_with_mins(usable, gap, &is_visible, &min_of, &mut out);
            }
            LayoutMode::MasterStack { master_ratio } => {
                let mut leaves = Vec::new();
                root.collect_visible_leaves(&is_visible, &mut leaves);
                match leaves.len() {
                    0 => {}
                    1 => out.push((leaves[0], usable, false)),
                    n => {
                        let clamped = master_ratio.clamp(0.25, 0.80);
                        let g = gap.max(0);
                        let master = leaves[0];
                        let m_min = min_of(master);
                        let uw = usable.width();
                        let uh = usable.height();
                        let mut fit_k = None;
                        for k in (1..n).rev() {
                            let stack = &leaves[1..=k];
                            let s_max_min_w = stack.iter().map(|&h| min_of(h).0).max().unwrap_or(0);
                            let s_sum_min_h = stack
                                .iter()
                                .map(|&h| min_of(h).1)
                                .fold(0i32, i32::saturating_add)
                                .saturating_add(g.saturating_mul(k as i32 - 1));
                            if m_min.0.saturating_add(g).saturating_add(s_max_min_w) <= uw
                                && m_min.1 <= uh
                                && s_sum_min_h <= uh
                            {
                                fit_k = Some((k, s_max_min_w));
                                break;
                            }
                        }
                        if let Some((k, s_max_min_w)) = fit_k {
                            let widths = bsp::allocate_1d(
                                (uw - g).max(0),
                                &[clamped, 1.0 - clamped],
                                &[m_min.0, s_max_min_w],
                            );
                            let master_right = (usable.left + widths[0]).min(usable.right);
                            out.push((
                                master,
                                Rect {
                                    left: usable.left,
                                    top: usable.top,
                                    right: master_right,
                                    bottom: usable.bottom,
                                },
                                false,
                            ));
                            let stack_left = master_right + g;
                            let stack = &leaves[1..=k];
                            let stack_min_hs: Vec<i32> =
                                stack.iter().map(|&h| min_of(h).1).collect();
                            let heights = bsp::allocate_1d(
                                (uh - g * (k as i32 - 1)).max(0),
                                &vec![1.0f32; k],
                                &stack_min_hs,
                            );
                            let mut y = usable.top;
                            for (i, (&h, sh)) in stack.iter().zip(heights).enumerate() {
                                let bottom = if i + 1 == k {
                                    usable.bottom
                                } else {
                                    (y + sh).min(usable.bottom)
                                };
                                out.push((
                                    h,
                                    Rect {
                                        left: stack_left,
                                        top: y,
                                        right: usable.right,
                                        bottom,
                                    },
                                    false,
                                ));
                                y = bottom + g;
                            }
                            if 1 + k < n {
                                bsp::push_overflow_cascade(
                                    usable,
                                    leaves[1 + k..].to_vec(),
                                    &min_of,
                                    &mut out,
                                );
                            }
                        } else {
                            out.push((master, usable, false));
                            bsp::push_overflow_cascade(
                                usable,
                                leaves[1..].to_vec(),
                                &min_of,
                                &mut out,
                            );
                        }
                    }
                }
            }
            LayoutMode::Grid => {
                let mut leaves = Vec::new();
                root.collect_visible_leaves(&is_visible, &mut leaves);
                match leaves.len() {
                    0 => {}
                    1 => out.push((leaves[0], usable, false)),
                    n => {
                        let g = gap.max(0);
                        let mut placed = false;
                        for k in (2..=n).rev() {
                            if let Some(rects) = try_layout_grid(usable, g, &leaves[..k], &min_of) {
                                out.extend(rects);
                                if k < n {
                                    bsp::push_overflow_cascade(
                                        usable,
                                        leaves[k..].to_vec(),
                                        &min_of,
                                        &mut out,
                                    );
                                }
                                placed = true;
                                break;
                            }
                        }
                        if !placed {
                            out.push((leaves[0], usable, false));
                            bsp::push_overflow_cascade(
                                usable,
                                leaves[1..].to_vec(),
                                &min_of,
                                &mut out,
                            );
                        }
                    }
                }
            }
            LayoutMode::Monocle => {
                let mut leaves = Vec::new();
                root.collect_visible_leaves(&is_visible, &mut leaves);
                let active = self
                    .focused_hwnd
                    .filter(|h| leaves.contains(h))
                    .or_else(|| ws.last_focused.filter(|h| leaves.contains(h)))
                    .or_else(|| leaves.first().copied());
                if let Some(h) = active {
                    out.push((h, usable, false));
                }
            }
        }
        out
    }

    pub fn current_tiled_rects(&self, ws_name: &str, cfg: &WmConfig) -> Vec<(isize, Rect)> {
        let Some(ws) = self.workspaces.get(ws_name) else {
            return Vec::new();
        };
        let Some(mon) = self.monitors.iter().find(|m| m.id == ws.monitor_id) else {
            return Vec::new();
        };
        let area = self.usable_area(mon, cfg);
        let gap = self.scaled_inner_gap(mon, cfg);
        self.layout_workspace_tiled(ws, area, gap)
            .into_iter()
            .map(|(h, r, _)| (h, r))
            .collect()
    }

    pub fn compute_layout(&self, cfg: &WmConfig) -> LayoutPlan {
        let mut plan = LayoutPlan::default();
        for mon in &self.monitors {
            let Some(displayed) = self.displayed_ws.get(&mon.id) else {
                continue;
            };
            let usable = self.usable_area(mon, cfg);
            let gap = self.scaled_inner_gap(mon, cfg);
            if let Some(ws) = self.workspaces.get(displayed) {
                let tiled_rects = self.layout_workspace_tiled(ws, usable, gap);
                let mut all_leaves = Vec::new();
                if let Some(root) = &ws.root {
                    root.collect_leaves(&mut all_leaves);
                }
                for hwnd in all_leaves {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    if matches!(w.mode, WindowMode::Minimized) {
                        plan.placements.push(WindowPlacement {
                            hwnd,
                            rect: usable,
                            visible: false,
                            is_floating: false,
                            is_fullscreen: false,
                            is_minimized: true,
                            monitor_dpi: mon.dpi,
                        });
                    }
                }
                if ws.layout_mode == LayoutMode::Monocle {
                    if let Some(root) = &ws.root {
                        let mut leaves = Vec::new();
                        root.collect_leaves(&mut leaves);
                        for hwnd in leaves {
                            if !tiled_rects.iter().any(|(h, _, _)| *h == hwnd)
                                && !matches!(
                                    self.windows.get(&hwnd).map(|w| w.mode),
                                    Some(WindowMode::Minimized)
                                )
                            {
                                plan.hide_hwnds.push(hwnd);
                            }
                        }
                    }
                }
                for (hwnd, rect, temp_floating) in tiled_rects {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    match w.mode {
                        WindowMode::Minimized => {}
                        WindowMode::Fullscreen => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: mon.rect,
                                visible: true,
                                is_floating: false,
                                is_fullscreen: true,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        _ => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect,
                                visible: true,
                                is_floating: temp_floating,
                                is_fullscreen: false,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                    }
                }
                for &hwnd in &ws.floating_order {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    match w.mode {
                        WindowMode::Minimized => {
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: usable,
                                visible: false,
                                is_floating: true,
                                is_fullscreen: false,
                                is_minimized: true,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Fullscreen => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: mon.rect,
                                visible: true,
                                is_floating: true,
                                is_fullscreen: true,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Floating(r) => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: r,
                                visible: true,
                                is_floating: true,
                                is_fullscreen: false,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Tiling => {}
                    }
                }
            }
        }

        // Scratchpad: shown as floating while toggled on, otherwise hidden (never cloaked).
        let scratch_mon = self.focused_monitor().map(|m| (m.rect, m.dpi));
        for &hwnd in &self.scratchpad {
            let Some(w) = self.windows.get(&hwnd) else {
                continue;
            };
            if matches!(w.mode, WindowMode::Minimized) {
                continue;
            }
            if !self.scratchpad_visible {
                plan.hide_hwnds.push(hwnd);
                continue;
            }
            let Some((mon_rect, dpi)) = scratch_mon else {
                continue;
            };
            let rect = match w.mode {
                WindowMode::Floating(r) => r,
                _ => scratchpad_rect(mon_rect),
            };
            plan.show_hwnds.push(hwnd);
            plan.placements.push(WindowPlacement {
                hwnd,
                rect,
                visible: true,
                is_floating: true,
                is_fullscreen: false,
                is_minimized: false,
                monitor_dpi: dpi,
            });
        }

        // Hide every managed window on non-displayed workspaces.
        for (name, ws) in &self.workspaces {
            let is_displayed = self
                .displayed_ws
                .get(&ws.monitor_id)
                .is_some_and(|d| d == name);
            if !is_displayed {
                for hwnd in ws.all_hwnds() {
                    if !matches!(
                        self.windows.get(&hwnd).map(|w| w.mode),
                        Some(WindowMode::Minimized)
                    ) {
                        plan.hide_hwnds.push(hwnd);
                    }
                }
            }
        }

        plan.focus_hwnd = self.focused_hwnd.filter(|h| plan.show_hwnds.contains(h));
        plan
    }

    pub fn to_glaze_state(&self) -> GlazeState {
        let mut monitors_out = Vec::with_capacity(self.monitors.len());
        let focused_mon_id = self.focused_monitor().map(|m| m.id.as_str());
        for mon in &self.monitors {
            let displayed = self.displayed_ws.get(&mon.id).map(String::as_str);
            let mon_focus = focused_mon_id == Some(mon.id.as_str());
            let mut ws_list: Vec<&Workspace> = self
                .workspaces
                .values()
                .filter(|w| w.monitor_id == mon.id)
                .collect();
            ws_list.sort_by(|a, b| natural_ws_cmp(&a.name, &b.name));

            let workspaces_out = ws_list
                .into_iter()
                .map(|ws| {
                    let is_displayed = displayed == Some(ws.name.as_str());
                    let ws_focus = mon_focus && is_displayed;
                    let monocle_indicator = if ws.layout_mode == LayoutMode::Monocle {
                        ws.root.as_ref().and_then(|root| {
                            let mut leaves = Vec::new();
                            root.collect_visible_leaves(
                                &|h: isize| {
                                    !matches!(
                                        self.windows.get(&h).map(|w| w.mode),
                                        Some(WindowMode::Minimized)
                                    )
                                },
                                &mut leaves,
                            );
                            if leaves.len() >= 2 {
                                let active_idx = self
                                    .focused_hwnd
                                    .and_then(|h| leaves.iter().position(|&x| x == h))
                                    .or_else(|| {
                                        ws.last_focused
                                            .and_then(|h| leaves.iter().position(|&x| x == h))
                                    })
                                    .unwrap_or(0);
                                Some(format!("[{}/{}]", active_idx + 1, leaves.len()))
                            } else {
                                None
                            }
                        })
                    } else {
                        None
                    };
                    let windows = ws
                        .all_hwnds()
                        .into_iter()
                        .filter_map(|hwnd| self.windows.get(&hwnd))
                        .map(|w| GlazeWindow {
                            id: w.hwnd.to_string(),
                            handle: w.hwnd,
                            title: w.title.clone(),
                            process_name: w.process_name.clone(),
                            has_focus: self.focused_hwnd == Some(w.hwnd),
                            is_minimized: matches!(w.mode, WindowMode::Minimized),
                        })
                        .collect();
                    GlazeWorkspace {
                        name: ws.name.clone(),
                        display_name: ws.display_name.clone(),
                        has_focus: ws_focus,
                        is_displayed,
                        has_notification: ws.has_notification,
                        windows,
                        layout_mode: ws.layout_mode.as_str().to_string(),
                        monocle_indicator,
                    }
                })
                .collect();

            monitors_out.push(GlazeMonitor {
                id: mon.id.clone(),
                device_name: mon.device_name.clone(),
                x: mon.rect.left,
                y: mon.rect.top,
                has_focus: mon_focus,
                workspaces: workspaces_out,
            });
        }

        let binding_modes = self
            .binding_mode
            .iter()
            .map(|m| (m.clone(), Some(m.clone())))
            .collect();

        GlazeState {
            connected: true,
            paused: self.paused,
            tiling_direction: self.tiling_direction.as_str().to_string(),
            binding_modes,
            monitors: monitors_out,
            prev_workspace: self.prev_workspace.clone(),
            last_focused_ws: self.focused_workspace_name(),
            mru_hwnds: self.mru_hwnds.clone(),
            on_desk: self.is_focused_monitor_on_desk(),
        }
    }
}
