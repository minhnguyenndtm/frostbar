use super::grid::try_layout_grid;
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

impl super::WmTree {
    pub fn usable_area(&self, mon: &MonitorRect, cfg: &WmConfig) -> Rect {
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        let (top_raw, bottom_raw) = if cfg.bar_at_bottom {
            (cfg.outer_bottom, cfg.outer_top)
        } else {
            (cfg.outer_top, cfg.outer_bottom)
        };
        let top = ((top_raw as f32) * scale).round() as i32;
        let right = ((cfg.outer_right as f32) * scale).round() as i32;
        let bottom = ((bottom_raw as f32) * scale).round() as i32;
        let left = ((cfg.outer_left as f32) * scale).round() as i32;
        Rect {
            left: mon.rect.left + left,
            top: mon.rect.top + top,
            right: (mon.rect.right - right).max(mon.rect.left + left + 100),
            bottom: (mon.rect.bottom - bottom).max(mon.rect.top + top + 80),
        }
    }

    pub fn is_solo_workspace(&self, ws: &Workspace) -> bool {
        if ws.layout_mode == LayoutMode::Monocle {
            return true;
        }
        let Some(root) = &ws.root else {
            return true;
        };
        let is_visible = |h: isize| {
            !matches!(
                self.windows.get(&h).map(|w| w.mode),
                Some(WindowMode::Minimized)
            )
        };
        let mut leaves = Vec::new();
        root.collect_visible_leaves(&is_visible, &mut leaves);
        leaves.len() <= 1
    }

    fn workspace_area(&self, ws: &Workspace, mon: &MonitorRect, cfg: &WmConfig) -> Rect {
        let mut area = self.usable_area(mon, cfg);
        if cfg.smart_gaps && self.is_solo_workspace(ws) {
            area.left = mon.rect.left;
            area.right = mon.rect.right;
            if cfg.bar_at_bottom {
                area.top = mon.rect.top;
            } else {
                area.bottom = mon.rect.bottom;
            }
        }
        area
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
                            let default_stack_w = vec![1.0f32; k];
                            let stack_w = if ws.stack_weights.len() == k {
                                ws.stack_weights.as_slice()
                            } else {
                                &default_stack_w
                            };
                            let heights = bsp::allocate_1d(
                                (uh - g * (k as i32 - 1)).max(0),
                                stack_w,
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
                            if let Some(rects) = try_layout_grid(
                                usable,
                                g,
                                &leaves[..k],
                                &min_of,
                                &ws.grid_row_weights,
                                &ws.grid_col_weights,
                            ) {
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
        let area = self.workspace_area(ws, mon, cfg);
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
                let area = self.workspace_area(ws, mon, cfg);
                let tiled_rects = self.layout_workspace_tiled(ws, area, gap);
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
                if !is_desk_name(displayed) {
                    for other in self.workspaces.values() {
                        if other.monitor_id != mon.id || other.name == *displayed {
                            continue;
                        }
                        for &hwnd in &other.floating_order {
                            let Some(w) = self.windows.get(&hwnd) else {
                                continue;
                            };
                            if !w.sticky || plan.show_hwnds.contains(&hwnd) {
                                continue;
                            }
                            match w.mode {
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
                                _ => {}
                            }
                        }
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

        // Named scratchpads: independent slots reusing the same SWP_HIDEWINDOW + ledger flow.
        for slot in self.named_scratchpads.values() {
            let Some(hwnd) = slot.hwnd else {
                continue;
            };
            let Some(w) = self.windows.get(&hwnd) else {
                continue;
            };
            if matches!(w.mode, WindowMode::Minimized) {
                continue;
            }
            if !slot.visible {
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
                let mon_non_desk = self
                    .displayed_ws
                    .get(&ws.monitor_id)
                    .is_some_and(|d| !is_desk_name(d));
                for hwnd in ws.all_hwnds() {
                    if matches!(
                        self.windows.get(&hwnd).map(|w| w.mode),
                        Some(WindowMode::Minimized)
                    ) {
                        continue;
                    }
                    let sticky = self.windows.get(&hwnd).is_some_and(|w| w.sticky);
                    if sticky && mon_non_desk {
                        continue;
                    }
                    plan.hide_hwnds.push(hwnd);
                }
            }
        }

        plan.focus_hwnd = self.focused_hwnd.filter(|h| plan.show_hwnds.contains(h));
        plan
    }
}
