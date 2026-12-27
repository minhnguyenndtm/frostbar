use super::*;

impl WmTree {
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
            w.sticky = false;
        }
        self.detach_from_named_scratchpad(hwnd);
        if !self.scratchpad.contains(&hwnd) {
            self.scratchpad.push(hwnd);
        }
        self.scratchpad_visible = false;
        true
    }

    /// Assigns a live window to a named scratchpad slot (`F11.14`), removing it from any
    /// workspace or prior scratchpad slot.
    pub fn assign_named_scratchpad(
        &mut self,
        name: &str,
        hwnd: isize,
        size: Option<(i32, i32)>,
        show: bool,
    ) -> bool {
        let key = name.trim();
        if key.is_empty() {
            return false;
        }
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) else {
            return false;
        };

        // Detach from workspace, unnamed scratchpad, and any other named slot.
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
        }
        self.scratchpad.retain(|&h| h != hwnd);
        if self.scratchpad.is_empty() {
            self.scratchpad_visible = false;
        }
        self.detach_from_named_scratchpad(hwnd);

        let rect = match size {
            Some((w, h)) => mon_rect.centered(w, h),
            None => match win.mode {
                WindowMode::Floating(r) => mon_rect.centered(r.width(), r.height()),
                _ => scratchpad_rect(mon_rect),
            },
        };
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Floating(rect);
            w.sticky = false;
        }
        self.named_scratchpads.insert(
            key.to_string(),
            NamedScratchpadSlot {
                hwnd: Some(hwnd),
                visible: show,
            },
        );
        if show {
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        true
    }

    /// Toggles visibility of a named scratchpad slot (`F11.14`).
    /// Returns `Some(now_visible)` when the slot holds a live window, or `None` when empty/stale.
    pub fn toggle_named_scratchpad(
        &mut self,
        name: &str,
        size: Option<(i32, i32)>,
    ) -> Option<bool> {
        let key = name.trim();
        let hwnd = self.named_scratchpads.get(key).and_then(|s| s.hwnd)?;
        if !self.windows.contains_key(&hwnd) {
            if let Some(slot) = self.named_scratchpads.get_mut(key) {
                slot.hwnd = None;
                slot.visible = false;
            }
            return None;
        }
        let next_visible = !self.named_scratchpads[key].visible;
        if let Some(slot) = self.named_scratchpads.get_mut(key) {
            slot.visible = next_visible;
        }
        if next_visible {
            if let Some(mon_rect) = self.focused_monitor().map(|m| m.rect) {
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    let rect = match size {
                        Some((rw, rh)) => mon_rect.centered(rw, rh),
                        None => match w.mode {
                            WindowMode::Floating(r) => mon_rect.centered(r.width(), r.height()),
                            _ => scratchpad_rect(mon_rect),
                        },
                    };
                    w.mode = WindowMode::Floating(rect);
                }
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self
                .focused_workspace_name()
                .and_then(|wn| self.workspaces.get(&wn))
                .and_then(|ws| Self::best_focus_in_ws(ws, &self.windows));
        }
        Some(next_visible)
    }

    /// Marks `hwnd` with an ASCII letter `a-z` (`F11.13`).
    pub fn set_mark(&mut self, key: char, hwnd: isize) -> bool {
        if !key.is_ascii_alphabetic() || !self.windows.contains_key(&hwnd) {
            return false;
        }
        self.marks.insert(key.to_ascii_lowercase(), hwnd);
        true
    }

    pub fn set_mark_focused(&mut self, key: char) -> bool {
        self.focused_hwnd.is_some_and(|h| self.set_mark(key, h))
    }

    pub fn clear_mark(&mut self, key: char) -> bool {
        if !key.is_ascii_alphabetic() {
            return false;
        }
        self.marks.remove(&key.to_ascii_lowercase()).is_some()
    }

    /// Jumps focus to the window marked with `key`, pruning stale marks automatically (`F11.13`).
    pub fn jump_mark(&mut self, key: char) -> bool {
        if !key.is_ascii_alphabetic() {
            return false;
        }
        let k = key.to_ascii_lowercase();
        let Some(&hwnd) = self.marks.get(&k) else {
            return false;
        };
        if !self.windows.contains_key(&hwnd) {
            self.marks.remove(&k);
            return false;
        }
        if self.scratchpad.contains(&hwnd) {
            if matches!(
                self.windows.get(&hwnd).map(|w| w.mode),
                Some(WindowMode::Minimized)
            ) {
                self.set_minimized(hwnd, false);
            }
            if !self.scratchpad_visible {
                self.toggle_scratchpad();
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        let named_slot = self
            .named_scratchpads
            .iter()
            .find(|(_, s)| s.hwnd == Some(hwnd))
            .map(|(n, s)| (n.clone(), s.visible));
        if let Some((slot_name, vis)) = named_slot {
            if matches!(
                self.windows.get(&hwnd).map(|w| w.mode),
                Some(WindowMode::Minimized)
            ) {
                self.set_minimized(hwnd, false);
            }
            if !vis {
                let _ = self.toggle_named_scratchpad(&slot_name, None);
            }
            self.focused_hwnd = Some(hwnd);
            self.touch_mru(hwnd);
            return true;
        }
        self.focus_or_restore(hwnd).is_some()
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
}
