use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::config::WmConfig;
use crate::state::{GlazeMonitor, GlazeState, GlazeWindow, GlazeWorkspace};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }
    pub fn center(self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }
    pub fn contains_point(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn centered(self, w: i32, h: i32) -> Self {
        let cw = w.min(self.width()).max(120);
        let ch = h.min(self.height()).max(80);
        let left = self.left + (self.width() - cw) / 2;
        let top = self.top + (self.height() - ch) / 2;
        Self {
            left,
            top,
            right: left + cw,
            bottom: top + ch,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorRect {
    pub id: String,
    pub device_name: String,
    pub rect: Rect,
    pub dpi: f32,
    pub is_primary: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitDir {
    #[default]
    Horizontal,
    Vertical,
}

impl SplitDir {
    pub fn as_str(self) -> &'static str {
        match self {
            SplitDir::Horizontal => "horizontal",
            SplitDir::Vertical => "vertical",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            SplitDir::Horizontal => SplitDir::Vertical,
            SplitDir::Vertical => SplitDir::Horizontal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Tiling,
    Floating(Rect),
    Fullscreen,
    Minimized,
}

#[derive(Clone, Debug)]
pub struct ManagedWindow {
    pub hwnd: isize,
    pub title: String,
    pub process_name: String,
    pub workspace_id: String,
    pub mode: WindowMode,
    pub prev_non_fs_mode: Option<WindowMode>,
    pub prev_non_min_mode: Option<WindowMode>,
    /// Minimum visible frame size `(width, height)` derived from `WM_GETMINMAXINFO`.
    pub min_size: (i32, i32),
}

mod bsp;
pub use bsp::BspNode;
mod workspace;
use workspace::natural_ws_cmp;
pub use workspace::{
    desk_name, is_desk_name, resolve_monitor_target, DesktopToggleState, LayoutMode, Workspace,
};
mod layout;
pub use layout::{LayoutPlan, WindowPlacement};

/// Default geometry for a scratchpad window: 60% of the monitor, centered.
fn scratchpad_rect(mon: Rect) -> Rect {
    mon.centered(
        (mon.width() as f32 * 0.6).round() as i32,
        (mon.height() as f32 * 0.6).round() as i32,
    )
}

pub struct WmTree {
    pub monitors: Vec<MonitorRect>,
    pub displayed_ws: HashMap<String, String>, // monitor_id -> workspace_name
    pub workspaces: HashMap<String, Workspace>,
    pub windows: HashMap<isize, ManagedWindow>,
    pub scratchpad: Vec<isize>,
    pub scratchpad_visible: bool,
    pub focused_monitor_idx: usize,
    pub focused_hwnd: Option<isize>,
    pub tiling_direction: SplitDir,
    pub paused: bool,
    pub binding_mode: Option<String>,
    pub prev_workspace: Option<String>,
    pub desktop_toggle: DesktopToggleState,
    /// Window handles, most recently used first.
    pub mru_hwnds: Vec<isize>,
    configured_workspaces: Vec<String>,
    workspace_monitors: BTreeMap<String, String>,
}

impl WmTree {
    pub fn new(monitors: Vec<MonitorRect>, cfg: &WmConfig) -> Self {
        let mut tree = Self {
            monitors: Vec::new(),
            displayed_ws: HashMap::new(),
            workspaces: HashMap::new(),
            windows: HashMap::new(),
            scratchpad: Vec::new(),
            scratchpad_visible: false,
            focused_monitor_idx: 0,
            focused_hwnd: None,
            tiling_direction: SplitDir::Horizontal,
            paused: false,
            binding_mode: None,
            prev_workspace: None,
            desktop_toggle: DesktopToggleState::default(),
            mru_hwnds: Vec::new(),
            configured_workspaces: cfg.workspaces.clone(),
            workspace_monitors: cfg.workspace_monitors.clone(),
        };
        tree.sync_monitors(monitors);
        tree
    }

    pub fn update_config(&mut self, cfg: &WmConfig) {
        self.configured_workspaces = cfg.workspaces.clone();
        self.workspace_monitors = cfg.workspace_monitors.clone();
        let mons = self.monitors.clone();
        self.sync_monitors(mons);
    }

    fn primary_monitor_id(&self) -> Option<&str> {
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
            self.workspaces
                .entry(name.clone())
                .or_insert_with(|| Workspace::new(name.clone(), None, target_mon, true));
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
                                self.workspaces.insert(
                                    cand.clone(),
                                    Workspace::new(cand.clone(), None, mon.id.clone(), true),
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

    /// Moves `hwnd` to the front of the MRU list.
    fn touch_mru(&mut self, hwnd: isize) {
        self.mru_hwnds.retain(|&h| h != hwnd);
        self.mru_hwnds.insert(0, hwnd);
    }

    pub fn is_focused_monitor_on_desk(&self) -> bool {
        self.focused_workspace_name()
            .is_some_and(|ws| is_desk_name(&ws))
    }

    pub fn add_window(
        &mut self,
        hwnd: isize,
        title: String,
        process_name: String,
        current_rect: Rect,
        floating: bool,
        workspace_override: Option<&str>,
    ) -> bool {
        if self.windows.contains_key(&hwnd) {
            return false;
        }
        let override_ws = workspace_override
            .map(str::trim)
            .filter(|n| !n.is_empty() && !is_desk_name(n));
        let exited_desk = self.exit_desktop_all();
        let ws_name = if let Some(name) = override_ws {
            name.to_string()
        } else {
            let midx = self.monitor_idx_for_rect(current_rect);
            let mid = self
                .monitors
                .get(midx)
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.displayed_ws
                .get(&mid)
                .filter(|n| !is_desk_name(n))
                .cloned()
                .or_else(|| self.focused_workspace_name().filter(|n| !is_desk_name(n)))
                .unwrap_or_else(|| "1".into())
        };

        if !self.workspaces.contains_key(&ws_name) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.workspaces.insert(
                ws_name.clone(),
                Workspace::new(ws_name.clone(), None, mid, true),
            );
        }

        let mode = if floating {
            WindowMode::Floating(current_rect)
        } else {
            WindowMode::Tiling
        };

        let insert_target = self.focused_hwnd.filter(|fh| {
            self.workspaces
                .get(&ws_name)
                .is_some_and(|ws| ws.root.as_ref().is_some_and(|r| r.contains(*fh)))
        });

        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            if floating {
                ws.floating_order.push(hwnd);
            } else if let Some(ref mut root) = ws.root {
                let inserted = insert_target
                    .is_some_and(|t| root.insert_after(t, hwnd, self.tiling_direction));
                if !inserted {
                    root.insert_rightmost(hwnd, self.tiling_direction);
                }
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
            ws.last_focused = Some(hwnd);
        }

        let ws_displayed = self.workspaces.get(&ws_name).is_some_and(|ws| {
            self.displayed_ws
                .get(&ws.monitor_id)
                .is_some_and(|d| d == &ws_name)
        });
        self.windows.insert(
            hwnd,
            ManagedWindow {
                hwnd,
                title,
                process_name,
                workspace_id: ws_name.clone(),
                mode,
                prev_non_fs_mode: None,
                prev_non_min_mode: None,
                min_size: (0, 0),
            },
        );
        if ws_displayed {
            self.focused_hwnd = Some(hwnd);
        }
        if exited_desk && override_ws.is_some() {
            self.focus_workspace(&ws_name);
            self.focused_hwnd = Some(hwnd);
        }
        self.touch_mru(hwnd);
        true
    }

    fn first_non_minimized(
        ws: &Workspace,
        windows: &HashMap<isize, ManagedWindow>,
    ) -> Option<isize> {
        ws.all_hwnds()
            .into_iter()
            .find(|&h| !matches!(windows.get(&h).map(|m| m.mode), Some(WindowMode::Minimized)))
    }

    pub(super) fn best_focus_in_ws(
        ws: &Workspace,
        windows: &HashMap<isize, ManagedWindow>,
    ) -> Option<isize> {
        ws.last_focused
            .filter(|&h| {
                !matches!(
                    windows.get(&h).map(|m| m.mode),
                    None | Some(WindowMode::Minimized)
                )
            })
            .or_else(|| Self::first_non_minimized(ws, windows))
    }

    pub fn remove_window(&mut self, hwnd: isize) -> bool {
        let Some(win) = self.windows.remove(&hwnd) else {
            return false;
        };
        self.mru_hwnds.retain(|&h| h != hwnd);
        let was_scratch = self.scratchpad.contains(&hwnd);
        self.scratchpad.retain(|&h| h != hwnd);
        if self.scratchpad.is_empty() {
            self.scratchpad_visible = false;
        }
        let mut prune_ws = false;
        let mut fallback_focus = None;
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
            fallback_focus = Self::best_focus_in_ws(ws, &self.windows);
            let is_displayed = self.displayed_ws.values().any(|d| d == &win.workspace_id);
            prune_ws = !ws.keep_alive && ws.is_empty() && !is_displayed;
        }
        if prune_ws {
            self.workspaces.remove(&win.workspace_id);
        }
        if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = if was_scratch {
                self.focused_workspace_name()
                    .and_then(|wn| self.workspaces.get(&wn))
                    .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows))
            } else {
                fallback_focus
            };
        }
        true
    }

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
        }
        if !self.scratchpad.contains(&hwnd) {
            self.scratchpad.push(hwnd);
        }
        self.scratchpad_visible = false;
        true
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

    pub fn update_title(&mut self, hwnd: isize, title: String) -> bool {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if w.title != title {
                w.title = title;
                return true;
            }
        }
        false
    }

    pub fn set_min_size(&mut self, hwnd: isize, min_w: i32, min_h: i32) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        let next = (min_w.max(0), min_h.max(0));
        if w.min_size != next {
            w.min_size = next;
            true
        } else {
            false
        }
    }

    pub fn update_floating_rect(&mut self, hwnd: isize, rect: Rect) {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if matches!(w.mode, WindowMode::Floating(_)) {
                w.mode = WindowMode::Floating(rect);
            }
        }
    }

    pub fn set_focus(&mut self, hwnd: isize) -> bool {
        // Scratchpad windows are not in any workspace: only focusable while shown.
        if self.scratchpad.contains(&hwnd) {
            if !self.scratchpad_visible || !self.windows.contains_key(&hwnd) {
                return false;
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        let Some(ws_name) = self.windows.get(&hwnd).and_then(|w| {
            (!matches!(w.mode, WindowMode::Minimized)).then(|| w.workspace_id.clone())
        }) else {
            return false;
        };
        if !is_desk_name(&ws_name) && self.any_monitor_on_desk() {
            self.exit_desktop_all();
        }
        let Some(mon_id) = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.monitor_id.clone())
        else {
            return false;
        };
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.last_focused = Some(hwnd);
            ws.has_notification = false;
        }
        if let Some(midx) = self.monitors.iter().position(|m| m.id == mon_id) {
            self.focused_monitor_idx = midx;
        }
        if self.displayed_ws.get(&mon_id).map(String::as_str) != Some(ws_name.as_str()) {
            self.focus_workspace(&ws_name);
        }
        self.focused_hwnd = Some(hwnd);
        self.touch_mru(hwnd);
        true
    }

    pub fn toggle_tiling_dir(&mut self) {
        self.tiling_direction = self.tiling_direction.toggled();
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    pub fn set_binding_mode(&mut self, mode: Option<String>) {
        self.binding_mode = mode;
    }

    pub fn toggle_floating(&mut self, centered: bool, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        if self.scratchpad.contains(&hwnd) {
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
        if self.scratchpad.contains(&hwnd) {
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
        }
        true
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

    fn find_monitor_neighbor(&self, dir: Direction) -> Option<usize> {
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

    pub fn cycle_layout(&mut self) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        ws.layout_mode = ws.layout_mode.next();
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
        let Some(root) = ws.root.as_mut() else {
            return false;
        };
        root.balance_ratios();
        true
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
