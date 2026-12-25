//! Workspace model, desktop toggling, and workspace navigation helpers.
//! Split out of `tree/mod.rs` as a pure structural move.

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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DesktopToggleState {
    pub focused_monitor_id: Option<String>,
    #[serde(default)]
    pub workspaces: HashMap<String, String>,
}

pub fn desk_name(i: usize) -> String {
    if i == 0 {
        "0".to_string()
    } else {
        format!("0-{}", i + 1)
    }
}

pub fn is_desk_name(name: &str) -> bool {
    name == "0"
        || name
            .strip_prefix("0-")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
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
        true
    }

    pub fn mark_window_notification(&mut self, hwnd: isize) -> bool {
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let focused_ws = self.focused_workspace_name();
        if focused_ws.as_deref() == Some(ws_name.as_str()) {
            return false;
        }
        let Some(ws) = self.workspaces.get_mut(&ws_name) else {
            return false;
        };
        if ws.has_notification {
            return false;
        }
        ws.has_notification = true;
        true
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

    pub fn any_monitor_on_desk(&self) -> bool {
        self.monitors.iter().any(|m| {
            self.displayed_ws
                .get(&m.id)
                .is_some_and(|wn| is_desk_name(wn))
        })
    }

    pub fn exit_desktop_all(&mut self) -> bool {
        if !self.any_monitor_on_desk() {
            return false;
        }
        let restore_idx = self
            .desktop_toggle
            .focused_monitor_id
            .as_ref()
            .and_then(|id| self.monitors.iter().position(|m| &m.id == id))
            .unwrap_or(self.focused_monitor_idx);
        let mon_list = self.monitors.clone();
        for mon in &mon_list {
            let on_desk = self
                .displayed_ws
                .get(&mon.id)
                .is_some_and(|wn| is_desk_name(wn));
            if !on_desk {
                continue;
            }
            let target = self
                .desktop_toggle
                .workspaces
                .get(&mon.id)
                .filter(|n| {
                    !is_desk_name(n)
                        && self.workspaces.contains_key(*n)
                        && !self.displayed_ws.values().any(|d| d == *n)
                })
                .cloned()
                .or_else(|| {
                    self.workspaces
                        .values()
                        .filter(|w| w.monitor_id == mon.id && !is_desk_name(&w.name))
                        .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                        .map(|w| w.name.clone())
                })
                .or_else(|| {
                    self.workspaces
                        .values()
                        .filter(|w| {
                            !is_desk_name(&w.name)
                                && !self.displayed_ws.values().any(|d| d == &w.name)
                        })
                        .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                        .map(|w| w.name.clone())
                });
            if let Some(name) = target {
                // sync_monitors can re-home a saved workspace to another monitor while
                // the desk is shown; re-home it here so a displayed workspace always
                // belongs to the monitor showing it.
                if let Some(ws) = self.workspaces.get_mut(&name) {
                    ws.monitor_id = mon.id.clone();
                }
                self.displayed_ws.insert(mon.id.clone(), name);
            }
        }
        // Drop empty desk workspaces.
        self.workspaces.retain(|name, ws| {
            if is_desk_name(name) && ws.is_empty() {
                self.displayed_ws.values().any(|d| d == name)
            } else {
                true
            }
        });
        self.focused_monitor_idx = restore_idx;
        let mid = self.monitors[restore_idx].id.clone();
        self.focused_hwnd = self
            .displayed_ws
            .get(&mid)
            .and_then(|wn| self.workspaces.get(wn))
            .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        true
    }

    pub fn move_window_to_workspace(&mut self, hwnd: isize, target_ws: &str, follow: bool) -> bool {
        if is_desk_name(target_ws.trim()) {
            return false;
        }
        let Some(old_ws) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let in_scratchpad = self.scratchpad.contains(&hwnd);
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
                root.insert_rightmost(hwnd, self.tiling_direction);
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

    pub fn toggle_desktop(&mut self) -> bool {
        if self.monitors.is_empty() {
            return false;
        }
        let all_on_desk = self.monitors.iter().all(|m| {
            self.displayed_ws
                .get(&m.id)
                .is_some_and(|wn| is_desk_name(wn))
        });

        if !all_on_desk {
            let mut saved_ws = self.desktop_toggle.workspaces.clone();
            for mon in &self.monitors {
                if let Some(cur) = self.displayed_ws.get(&mon.id) {
                    if !is_desk_name(cur) {
                        saved_ws.insert(mon.id.clone(), cur.clone());
                    }
                }
            }
            self.desktop_toggle = DesktopToggleState {
                focused_monitor_id: Some(self.monitors[self.focused_monitor_idx].id.clone()),
                workspaces: saved_ws,
            };
            let focused_idx = self.focused_monitor_idx;
            for (i, mon) in self.monitors.clone().iter().enumerate() {
                let target = desk_name(i);
                self.workspaces
                    .entry(target.clone())
                    .or_insert_with(|| {
                        Workspace::new(target.clone(), Some("0 Desk".into()), mon.id.clone(), false)
                    })
                    .monitor_id = mon.id.clone();
                self.displayed_ws.insert(mon.id.clone(), target);
            }
            self.focused_monitor_idx = focused_idx;
            self.focused_hwnd = None;
        } else {
            self.exit_desktop_all();
        }
        true
    }
}
