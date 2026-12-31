use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::core::config::WmConfig;
use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};

mod types;
pub use types::*;

mod bsp;
pub use bsp::BspNode;
mod desktop;
pub use desktop::{desk_name, is_desk_name, DesktopToggleState};
mod grid;
mod layout;
pub use layout::{LayoutPlan, WindowPlacement};
mod monitors;
mod navigation;
mod resize_layout;
mod scratchpad;
mod state_export;
mod window_ops;
mod workspace;
use workspace::natural_ws_cmp;
pub use workspace::{resolve_monitor_target, LayoutMode, Workspace, DEFAULT_LAYOUT_CYCLE};

/// Default geometry for a scratchpad window: 60% of the monitor, centered.
fn scratchpad_rect(mon: Rect) -> Rect {
    mon.centered(
        (mon.width() as f32 * 0.6).round() as i32,
        (mon.height() as f32 * 0.6).round() as i32,
    )
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NamedScratchpadSlot {
    pub hwnd: Option<isize>,
    pub visible: bool,
}

pub struct WmTree {
    pub monitors: Vec<MonitorRect>,
    pub displayed_ws: HashMap<String, String>, // monitor_id -> workspace_name
    pub workspaces: HashMap<String, Workspace>,
    pub windows: HashMap<isize, ManagedWindow>,
    pub scratchpad: Vec<isize>,
    pub scratchpad_visible: bool,
    pub named_scratchpads: BTreeMap<String, NamedScratchpadSlot>,
    pub marks: BTreeMap<char, isize>,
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
            named_scratchpads: BTreeMap::new(),
            marks: BTreeMap::new(),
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

    /// Moves `hwnd` to the front of the MRU list.
    fn touch_mru(&mut self, hwnd: isize) {
        self.mru_hwnds.retain(|&h| h != hwnd);
        self.mru_hwnds.insert(0, hwnd);
    }

    pub fn is_focused_monitor_on_desk(&self) -> bool {
        self.focused_workspace_name()
            .is_some_and(|ws| is_desk_name(&ws))
    }

    pub fn is_in_any_scratchpad(&self, hwnd: isize) -> bool {
        self.scratchpad.contains(&hwnd)
            || self
                .named_scratchpads
                .values()
                .any(|slot| slot.hwnd == Some(hwnd))
    }

    pub(super) fn detach_from_named_scratchpad(&mut self, hwnd: isize) -> bool {
        let mut detached = false;
        for slot in self.named_scratchpads.values_mut() {
            if slot.hwnd == Some(hwnd) {
                slot.hwnd = None;
                slot.visible = false;
                detached = true;
            }
        }
        detached
    }

    fn floating_rect_on_workspace(&self, current_rect: Rect, ws_name: &str) -> Rect {
        if current_rect.width() <= 0 || current_rect.height() <= 0 {
            return current_rect;
        }
        let Some(target_mon) = self
            .workspaces
            .get(ws_name)
            .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
        else {
            return current_rect;
        };
        let (cx, cy) = current_rect.center();
        let Some(src_mon) = self.monitors.iter().find(|m| m.rect.contains_point(cx, cy)) else {
            return current_rect;
        };
        if src_mon.id == target_mon.id {
            return current_rect;
        }
        monitors::remap_floating_rect(current_rect, src_mon, target_mon)
    }

    /// Adds a window that became visible in the background while `0 Desk` is active,
    /// placing it on the focused monitor's saved workspace without exiting `0 Desk`
    /// or stealing focus (`WM-05`).
    pub fn add_window_background(
        &mut self,
        hwnd: isize,
        title: String,
        process_name: String,
        current_rect: Rect,
        floating: bool,
    ) -> bool {
        if self.windows.contains_key(&hwnd) {
            return false;
        }
        let mid = self
            .desktop_toggle
            .focused_monitor_id
            .clone()
            .filter(|id| self.monitors.iter().any(|m| &m.id == id))
            .or_else(|| self.focused_monitor().map(|m| m.id.clone()))
            .unwrap_or_default();
        let ws_name = self
            .desktop_toggle
            .workspaces
            .get(&mid)
            .filter(|n| !is_desk_name(n))
            .cloned()
            .or_else(|| {
                self.workspaces
                    .values()
                    .find(|ws| ws.monitor_id == mid && !is_desk_name(&ws.name))
                    .map(|ws| ws.name.clone())
            })
            .unwrap_or_else(|| "1".into());
        if !self.workspaces.contains_key(&ws_name) {
            let label = self.workspace_names.get(&ws_name).cloned();
            self.workspaces.insert(
                ws_name.clone(),
                Workspace::new(ws_name.clone(), label, mid, true),
            );
        }
        let mode = if floating {
            WindowMode::Floating(self.floating_rect_on_workspace(current_rect, &ws_name))
        } else {
            WindowMode::Tiling
        };
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            if floating {
                ws.floating_order.push(hwnd);
            } else if let Some(ref mut root) = ws.root {
                root.insert_rightmost(hwnd, self.tiling_direction);
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
        }
        self.windows.insert(
            hwnd,
            ManagedWindow {
                hwnd,
                pid: 0,
                title,
                process_name,
                workspace_id: ws_name,
                mode,
                prev_non_fs_mode: None,
                prev_non_min_mode: None,
                min_size: (0, 0),
                sticky: false,
                opacity_pct: 100,
                topmost: false,
                has_notification: false,
                border_override: None,
            },
        );
        true
    }

    pub fn set_window_pid(&mut self, hwnd: isize, pid: u32) {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.pid = pid;
        }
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
            self.focused_workspace_name()
                .filter(|n| !is_desk_name(n))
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
            let r = if override_ws.is_none() {
                self.floating_rect_on_workspace(current_rect, &ws_name)
            } else {
                current_rect
            };
            WindowMode::Floating(r)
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
                pid: 0,
                title,
                process_name,
                workspace_id: ws_name.clone(),
                mode,
                prev_non_fs_mode: None,
                prev_non_min_mode: None,
                min_size: (0, 0),
                sticky: false,
                opacity_pct: 100,
                topmost: false,
                has_notification: false,
                border_override: None,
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

    pub(super) fn first_non_minimized(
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
        self.marks.retain(|_, &mut h| h != hwnd);
        let was_scratch = self.is_in_any_scratchpad(hwnd);
        self.scratchpad.retain(|&h| h != hwnd);
        if self.scratchpad.is_empty() {
            self.scratchpad_visible = false;
        }
        self.detach_from_named_scratchpad(hwnd);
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
            if let Some(w) = self.windows.get_mut(&hwnd) {
                w.has_notification = false;
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        if let Some(slot) = self
            .named_scratchpads
            .values()
            .find(|s| s.hwnd == Some(hwnd))
        {
            if !slot.visible || !self.windows.contains_key(&hwnd) {
                return false;
            }
            if let Some(w) = self.windows.get_mut(&hwnd) {
                w.has_notification = false;
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        let Some((ws_name, is_sticky)) = self.windows.get(&hwnd).and_then(|w| {
            (!matches!(w.mode, WindowMode::Minimized)).then(|| (w.workspace_id.clone(), w.sticky))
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
        let stay_on_displayed = is_sticky
            && self
                .displayed_ws
                .get(&mon_id)
                .is_some_and(|d| !is_desk_name(d));
        if !stay_on_displayed {
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                ws.last_focused = Some(hwnd);
                ws.has_notification = false;
            }
        }
        if let Some(midx) = self.monitors.iter().position(|m| m.id == mon_id) {
            self.focused_monitor_idx = midx;
        }
        if !stay_on_displayed
            && self.displayed_ws.get(&mon_id).map(String::as_str) != Some(ws_name.as_str())
        {
            self.focus_workspace(&ws_name);
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.has_notification = false;
        }
        self.focused_hwnd = Some(hwnd);
        self.touch_mru(hwnd);
        true
    }

    /// Restores a minimized window if needed and focuses it.
    /// Returns `Some(was_minimized)` when focus succeeded.
    pub fn focus_or_restore(&mut self, hwnd: isize) -> Option<bool> {
        let was_min = matches!(
            self.windows.get(&hwnd).map(|w| w.mode),
            Some(WindowMode::Minimized)
        );
        if was_min {
            self.set_minimized(hwnd, false);
        }
        if self.set_focus(hwnd) {
            Some(was_min)
        } else {
            if was_min {
                self.set_minimized(hwnd, true);
            }
            None
        }
    }

    /// Taskbar-style click behavior for bar app icons:
    /// - Minimized (in tree or Win32 `IsIconic`) -> restore and focus.
    /// - Already focused and truly foreground -> minimize.
    /// - Otherwise -> focus (bringing covered or unfocused windows to front).
    pub fn focus_or_toggle_minimize(
        &mut self,
        hwnd: isize,
        is_actually_foreground: bool,
        is_actually_iconic: bool,
    ) -> Option<WindowClickOutcome> {
        let tracked_min = matches!(self.windows.get(&hwnd)?.mode, WindowMode::Minimized);
        if tracked_min || is_actually_iconic {
            if tracked_min {
                self.set_minimized(hwnd, false);
            }
            if self.set_focus(hwnd) {
                return Some(WindowClickOutcome::Restored);
            }
            if tracked_min {
                self.set_minimized(hwnd, true);
            }
            return None;
        }
        if self.focused_hwnd == Some(hwnd) && is_actually_foreground {
            if self.set_minimized(hwnd, true) {
                return Some(WindowClickOutcome::Minimized);
            }
            return None;
        }
        self.set_focus(hwnd).then_some(WindowClickOutcome::Focused)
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
