use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::core::config::WmConfig;
use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};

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
    DEFAULT_LAYOUT_CYCLE,
};
mod layout;
pub use layout::{LayoutPlan, WindowPlacement};
mod navigation;
mod window_ops;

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
    workspace_names: HashMap<String, String>,
    layout_cycle: Vec<LayoutMode>,
}

fn compile_layout_cycle(names: &[String]) -> Vec<LayoutMode> {
    let mut out = Vec::new();
    for raw in names {
        if let Some(mode) = LayoutMode::from_name(raw) {
            if !out.iter().any(|m: &LayoutMode| m.as_str() == mode.as_str()) {
                out.push(mode);
            }
        }
    }
    if out.is_empty() {
        DEFAULT_LAYOUT_CYCLE
            .iter()
            .filter_map(|s| LayoutMode::from_name(s))
            .collect()
    } else {
        out
    }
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
            workspace_names: cfg.workspace_names.clone(),
            layout_cycle: compile_layout_cycle(&cfg.layout_cycle),
        };
        tree.sync_monitors(monitors);
        tree.apply_configured_names();
        tree
    }

    pub fn update_config(&mut self, cfg: &WmConfig) {
        self.configured_workspaces = cfg.workspaces.clone();
        self.workspace_monitors = cfg.workspace_monitors.clone();
        self.workspace_names = cfg.workspace_names.clone();
        self.layout_cycle = compile_layout_cycle(&cfg.layout_cycle);
        let mons = self.monitors.clone();
        self.sync_monitors(mons);
        self.apply_configured_names();
    }

    fn apply_configured_names(&mut self) {
        for (name, ws) in self.workspaces.iter_mut() {
            if is_desk_name(name) {
                continue;
            }
            if let Some(label) = self.workspace_names.get(name) {
                ws.display_name = Some(label.clone());
            }
        }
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
            let label = self.workspace_names.get(&ws_name).cloned();
            self.workspaces.insert(
                ws_name.clone(),
                Workspace::new(ws_name.clone(), label, mid, true),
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
}
