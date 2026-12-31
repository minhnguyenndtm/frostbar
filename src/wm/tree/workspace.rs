//! Workspace model and workspace navigation helpers.

use super::*;

pub const DEFAULT_LAYOUT_CYCLE: [&str; 4] = ["bsp", "master", "grid", "monocle"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum LayoutMode {
    #[default]
    Bsp,
    MasterStack {
        master_ratio: f32,
    },
    Grid,
    Monocle,
}

impl LayoutMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Bsp => "bsp",
            Self::MasterStack { .. } => "master",
            Self::Grid => "grid",
            Self::Monocle => "monocle",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Bsp => Self::MasterStack { master_ratio: 0.55 },
            Self::MasterStack { .. } => Self::Grid,
            Self::Grid => Self::Monocle,
            Self::Monocle => Self::Bsp,
        }
    }
    pub fn next_in(self, cycle: &[LayoutMode]) -> Self {
        if cycle.is_empty() {
            return self.next();
        }
        let cur = self.as_str();
        if let Some(i) = cycle.iter().position(|m| m.as_str() == cur) {
            cycle[(i + 1) % cycle.len()]
        } else {
            cycle[0]
        }
    }
    pub fn from_name(s: &str) -> Option<Self> {
        match s.trim().to_ascii_lowercase().as_str() {
            "bsp" => Some(Self::Bsp),
            "master" => Some(Self::MasterStack { master_ratio: 0.55 }),
            "grid" => Some(Self::Grid),
            "monocle" => Some(Self::Monocle),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Workspace {
    pub name: String,
    pub display_name: Option<String>,
    pub monitor_id: String,
    pub keep_alive: bool,
    pub root: Option<BspNode>,
    pub floating_order: Vec<isize>,
    pub last_focused: Option<isize>,
    pub layout_mode: LayoutMode,
    pub stack_weights: Vec<f32>,
    pub grid_row_weights: Vec<f32>,
    pub grid_col_weights: Vec<Vec<f32>>,
    pub has_notification: bool,
}

impl Workspace {
    pub fn new(
        name: String,
        display_name: Option<String>,
        monitor_id: String,
        keep_alive: bool,
    ) -> Self {
        Self {
            name,
            display_name,
            monitor_id,
            keep_alive,
            root: None,
            floating_order: Vec::new(),
            last_focused: None,
            layout_mode: LayoutMode::Bsp,
            stack_weights: Vec::new(),
            grid_row_weights: Vec::new(),
            grid_col_weights: Vec::new(),
            has_notification: false,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none() && self.floating_order.is_empty()
    }

    pub fn all_hwnds(&self) -> Vec<isize> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_leaves(&mut out);
        }
        out.extend(self.floating_order.iter().copied());
        out
    }

    pub fn contains_hwnd(&self, hwnd: isize) -> bool {
        self.root.as_ref().is_some_and(|r| r.contains(hwnd)) || self.floating_order.contains(&hwnd)
    }
}

pub(super) fn natural_ws_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<u32>(), b.parse::<u32>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    }
}

/// Resolves a monitor selector (`"primary"`, `"secondary"`, `"0"`, `"DISPLAY2"`, `"\\\\.\\DISPLAY2"`)
/// against the currently attached monitors. Falls back to the primary monitor when unmatched.
pub fn resolve_monitor_target(target: &str, monitors: &[MonitorRect]) -> Option<String> {
    if monitors.is_empty() {
        return None;
    }
    let primary = monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())?;
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("primary") {
        return Some(primary.id.clone());
    }
    if trimmed.eq_ignore_ascii_case("secondary") {
        return Some(
            monitors
                .iter()
                .find(|m| !m.is_primary)
                .unwrap_or(primary)
                .id
                .clone(),
        );
    }
    if let Ok(idx) = trimmed.parse::<usize>() {
        return Some(monitors.get(idx).unwrap_or(primary).id.clone());
    }
    if let Some(m) = monitors.iter().find(|m| {
        m.id.eq_ignore_ascii_case(trimmed)
            || m.device_name.eq_ignore_ascii_case(trimmed)
            || m.device_name
                .rsplit('\\')
                .next()
                .is_some_and(|tail| tail.eq_ignore_ascii_case(trimmed))
            || m.id
                .rsplit('\\')
                .next()
                .is_some_and(|tail| tail.eq_ignore_ascii_case(trimmed))
    }) {
        return Some(m.id.clone());
    }
    Some(primary.id.clone())
}

impl WmTree {
    pub fn focus_workspace(&mut self, target_name: &str) -> bool {
        let cur_ws = self.focused_workspace_name();
        let target_name = target_name.trim();
        if target_name.is_empty() {
            return false;
        }
        if !self.workspaces.contains_key(target_name) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let display = if is_desk_name(target_name) {
                Some("0 Desk".to_string())
            } else {
                self.workspace_names.get(target_name).cloned()
            };
            self.workspaces.insert(
                target_name.to_string(),
                Workspace::new(
                    target_name.to_string(),
                    display,
                    mid,
                    !is_desk_name(target_name),
                ),
            );
        }

        let target_mon_id = self.workspaces[target_name].monitor_id.clone();
        let prev_displayed = self.displayed_ws.get(&target_mon_id).cloned();

        // Update prev workspace tracking before switching.
        if let Some(cur) = cur_ws {
            if cur != target_name {
                self.prev_workspace = Some(cur);
            }
        }

        self.displayed_ws
            .insert(target_mon_id.clone(), target_name.to_string());
        if let Some(midx) = self.monitors.iter().position(|m| m.id == target_mon_id) {
            self.focused_monitor_idx = midx;
        }

        // Remove empty non-keep-alive workspace that just became hidden.
        if let Some(prev) = prev_displayed {
            if prev != target_name {
                let drop_prev = self
                    .workspaces
                    .get(&prev)
                    .is_some_and(|w| !w.keep_alive && w.is_empty());
                if drop_prev {
                    self.workspaces.remove(&prev);
                }
            }
        }

        if let Some(ws) = self.workspaces.get_mut(target_name) {
            ws.has_notification = false;
        }
        self.focused_hwnd = self
            .workspaces
            .get(target_name)
            .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        if let Some(fh) = self.focused_hwnd {
            if let Some(w) = self.windows.get_mut(&fh) {
                w.has_notification = false;
            }
        }
        true
    }

    pub fn mark_window_notification(&mut self, hwnd: isize) -> bool {
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let focused_ws = self.focused_workspace_name();
        let on_focused_ws = focused_ws.as_deref() == Some(ws_name.as_str());
        if on_focused_ws && self.focused_hwnd == Some(hwnd) {
            return false;
        }
        let mut changed = false;
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if !w.has_notification {
                w.has_notification = true;
                changed = true;
            }
        }
        if !on_focused_ws {
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                if !ws.has_notification {
                    ws.has_notification = true;
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn active_workspace_names_sorted(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .workspaces
            .values()
            .filter(|w| w.keep_alive || !w.is_empty())
            .map(|w| w.name.clone())
            .collect();
        names.sort_by(|a, b| natural_ws_cmp(a, b));
        names
    }

    pub fn focus_relative_active_workspace(&mut self, step: isize) -> bool {
        let names = self.active_workspace_names_sorted();
        if names.is_empty() {
            return false;
        }
        let cur = self.focused_workspace_name().unwrap_or_default();
        let idx = names.iter().position(|n| n == &cur).unwrap_or(0) as isize;
        let next = (idx + step).rem_euclid(names.len() as isize) as usize;
        self.focus_workspace(&names[next])
    }

    pub fn focus_recent_workspace(&mut self) -> bool {
        if let Some(prev) = self.prev_workspace.clone() {
            return self.focus_workspace(&prev);
        }
        false
    }

    pub fn focus_urgent_workspace(&mut self) -> bool {
        let focused = self.focused_workspace_name();
        let mut candidates: Vec<&Workspace> = self
            .workspaces
            .values()
            .filter(|ws| {
                !is_desk_name(&ws.name)
                    && ws.has_notification
                    && focused.as_deref() != Some(ws.name.as_str())
            })
            .collect();
        candidates.sort_by(|a, b| natural_ws_cmp(&a.name, &b.name));
        let Some(target) = candidates.first().map(|ws| ws.name.clone()) else {
            return false;
        };
        if self.any_monitor_on_desk() {
            self.exit_desktop_all();
        }
        self.focus_workspace(&target)
    }

    fn recenter_floating_to_monitor(&mut self, hwnd: isize, mon_id: &str) {
        let Some(mon_rect) = self
            .monitors
            .iter()
            .find(|m| m.id == mon_id)
            .map(|m| m.rect)
        else {
            return;
        };
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return;
        };
        if let WindowMode::Floating(r) = w.mode {
            w.mode = WindowMode::Floating(mon_rect.centered(r.width(), r.height()));
        }
        if let Some(WindowMode::Floating(r)) = w.prev_non_fs_mode {
            w.prev_non_fs_mode = Some(WindowMode::Floating(
                mon_rect.centered(r.width(), r.height()),
            ));
        }
        if let Some(WindowMode::Floating(r)) = w.prev_non_min_mode {
            w.prev_non_min_mode = Some(WindowMode::Floating(
                mon_rect.centered(r.width(), r.height()),
            ));
        }
    }

    pub fn relocate_window_to_drop_monitor(&mut self, hwnd: isize, rect: Rect) -> bool {
        if self.is_in_any_scratchpad(hwnd) {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd) else {
            return false;
        };
        let mode = win.mode;
        let cur_ws = win.workspace_id.clone();
        if matches!(mode, WindowMode::Fullscreen | WindowMode::Minimized) {
            return false;
        }
        let Some(idx) = self.monitor_idx_for_drop(rect) else {
            return false;
        };
        let Some(target_ws) = self.displayed_ws.get(&self.monitors[idx].id).cloned() else {
            return false;
        };
        if is_desk_name(&target_ws) || target_ws == cur_ws {
            return false;
        }
        let was_floating = matches!(mode, WindowMode::Floating(_));
        let follow = self.focused_hwnd == Some(hwnd);
        if !self.move_window_to_workspace(hwnd, &target_ws, follow) {
            return false;
        }
        if was_floating {
            self.update_floating_rect(hwnd, rect);
        }
        true
    }

    pub fn move_window_to_workspace(&mut self, hwnd: isize, target_ws: &str, follow: bool) -> bool {
        let target_ws = target_ws.trim();
        if target_ws.is_empty() || is_desk_name(target_ws) {
            return false;
        }
        let Some(old_ws) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let in_scratchpad = self.is_in_any_scratchpad(hwnd);
        if old_ws == target_ws && !in_scratchpad {
            return false;
        }
        let in_floating = in_scratchpad
            || self
                .workspaces
                .get(&old_ws)
                .is_some_and(|ws| ws.floating_order.contains(&hwnd));
        let old_mon_id = self
            .workspaces
            .get(&old_ws)
            .map(|ws| ws.monitor_id.clone())
            .unwrap_or_default();

        if !self.workspaces.contains_key(target_ws) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let label = self.workspace_names.get(target_ws).cloned();
            self.workspaces.insert(
                target_ws.to_string(),
                Workspace::new(target_ws.to_string(), label, mid, !is_desk_name(target_ws)),
            );
        }
        let target_mon_id = self
            .workspaces
            .get(target_ws)
            .map(|ws| ws.monitor_id.clone())
            .unwrap_or_default();

        if in_scratchpad {
            self.scratchpad.retain(|&h| h != hwnd);
            if self.scratchpad.is_empty() {
                self.scratchpad_visible = false;
            }
            self.detach_from_named_scratchpad(hwnd);
        }
        if let Some(ws) = self.workspaces.get_mut(&old_ws) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
        }
        let is_minimized = matches!(
            self.windows.get(&hwnd).map(|w| w.mode),
            Some(WindowMode::Minimized)
        );
        if let Some(ws) = self.workspaces.get_mut(target_ws) {
            if in_floating {
                ws.floating_order.push(hwnd);
            } else if let Some(ref mut root) = ws.root {
                if !ws
                    .last_focused
                    .is_some_and(|anchor| root.insert_after(anchor, hwnd, self.tiling_direction))
                {
                    root.insert_rightmost(hwnd, self.tiling_direction);
                }
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
            if !is_minimized {
                ws.last_focused = Some(hwnd);
            }
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.workspace_id = target_ws.to_string();
        }
        if in_scratchpad || old_mon_id != target_mon_id {
            self.recenter_floating_to_monitor(hwnd, &target_mon_id);
        }
        if follow {
            self.focus_workspace(target_ws);
            if !is_minimized {
                self.focused_hwnd = Some(hwnd);
            }
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .workspaces
                .get(&old_ws)
                .and_then(|w| Self::best_focus_in_ws(w, &self.windows));
        }
        true
    }

    pub fn move_workspace_direction(&mut self, dir: Direction) -> bool {
        let Some(target_mon_idx) = self.find_monitor_neighbor(dir) else {
            return false;
        };
        let Some(ws_name) = self.focused_workspace_name() else {
            return false;
        };
        let cur_mon_id = self.monitors[self.focused_monitor_idx].id.clone();
        let target_mon_id = self.monitors[target_mon_idx].id.clone();
        let other_displayed = self.displayed_ws.get(&target_mon_id).cloned();
        if is_desk_name(&ws_name)
            || !self.workspaces.contains_key(&ws_name)
            || other_displayed.as_deref().is_some_and(is_desk_name)
        {
            return false;
        }

        let moved_floats = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.floating_order.clone())
            .unwrap_or_default();
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.monitor_id = target_mon_id.clone();
        }
        self.displayed_ws
            .insert(target_mon_id.clone(), ws_name.clone());
        for fh in moved_floats {
            self.recenter_floating_to_monitor(fh, &target_mon_id);
        }

        if let Some(other) = other_displayed {
            let other_floats = self
                .workspaces
                .get(&other)
                .map(|ws| ws.floating_order.clone())
                .unwrap_or_default();
            if let Some(ws) = self.workspaces.get_mut(&other) {
                ws.monitor_id = cur_mon_id.clone();
            }
            self.displayed_ws.insert(cur_mon_id.clone(), other);
            for fh in other_floats {
                self.recenter_floating_to_monitor(fh, &cur_mon_id);
            }
        }
        self.focused_monitor_idx = target_mon_idx;
        true
    }

    pub fn rename_focused_workspace(&mut self, label: Option<String>) -> bool {
        let Some(name) = self.focused_workspace_name() else {
            return false;
        };
        if is_desk_name(&name) {
            return false;
        }
        let label = label.and_then(|raw| {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.chars().take(24).collect::<String>())
            }
        });
        let Some(ws) = self.workspaces.get_mut(&name) else {
            return false;
        };
        if ws.display_name == label {
            return false;
        }
        ws.display_name = label;
        true
    }

    /// Applies saved layout modes, display names, and monitor assignments to existing non-desk workspaces.
    pub fn apply_workspace_layouts(
        &mut self,
        layouts: &BTreeMap<String, (LayoutMode, Option<String>)>,
        monitors: &BTreeMap<String, String>,
    ) -> usize {
        let mut touched = std::collections::HashSet::new();
        for (name, (mode, display_name)) in layouts {
            if is_desk_name(name) {
                continue;
            }
            if let Some(ws) = self.workspaces.get_mut(name) {
                ws.layout_mode = *mode;
                ws.display_name = display_name.clone();
                touched.insert(name.as_str());
            }
        }

        let mut monitors_changed = false;
        for (name, target_sel) in monitors {
            if is_desk_name(name) || !self.workspaces.contains_key(name) {
                continue;
            }
            let Some(target_mon) = resolve_monitor_target(target_sel, &self.monitors) else {
                continue;
            };
            self.workspace_monitors
                .insert(name.clone(), target_mon.clone());
            let moved = self
                .workspaces
                .get(name)
                .is_some_and(|ws| ws.monitor_id != target_mon);
            if moved {
                let floats = self
                    .workspaces
                    .get(name)
                    .map(|ws| ws.floating_order.clone())
                    .unwrap_or_default();
                if let Some(ws) = self.workspaces.get_mut(name) {
                    ws.monitor_id = target_mon.clone();
                }
                for fh in floats {
                    self.recenter_floating_to_monitor(fh, &target_mon);
                }
                monitors_changed = true;
            }
            touched.insert(name.as_str());
        }

        if monitors_changed {
            let mons = self.monitors.clone();
            self.sync_monitors(mons);
        }
        touched.len()
    }
}
