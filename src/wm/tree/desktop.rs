//! `0 Desk` workspace guard and desktop toggle state.

use super::*;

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

impl WmTree {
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
