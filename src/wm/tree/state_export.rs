use super::*;

impl WmTree {
    pub fn to_wm_state(&self) -> WmState {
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
                        .map(|w| WmWindow {
                            id: w.hwnd.to_string(),
                            handle: w.hwnd,
                            pid: w.pid,
                            title: w.title.clone(),
                            process_name: w.process_name.clone(),
                            has_focus: self.focused_hwnd == Some(w.hwnd),
                            is_minimized: matches!(w.mode, WindowMode::Minimized),
                            has_notification: w.has_notification,
                        })
                        .collect();
                    WmWorkspace {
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

            monitors_out.push(WmMonitor {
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

        let named_scratchpads = self
            .named_scratchpads
            .iter()
            .map(|(k, v)| (k.clone(), (v.hwnd, v.visible)))
            .collect();

        let sticky_hwnds = self
            .windows
            .iter()
            .filter(|(_, w)| w.sticky)
            .map(|(&h, _)| h)
            .collect();

        WmState {
            connected: true,
            paused: self.paused,
            tiling_direction: self.tiling_direction.as_str().to_string(),
            binding_modes,
            monitors: monitors_out,
            prev_workspace: self.prev_workspace.clone(),
            mru_hwnds: self.mru_hwnds.clone(),
            on_desk: self.is_focused_monitor_on_desk(),
            marks: self.marks.clone(),
            named_scratchpads,
            sticky_hwnds,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_wm_state_exports_window_pid() {
        let mut tree = WmTree::new(
            vec![MonitorRect {
                id: "m1".into(),
                device_name: r"\\.\DISPLAY1".into(),
                rect: Rect {
                    left: 0,
                    top: 0,
                    right: 1920,
                    bottom: 1080,
                },
                dpi: 96.0,
                is_primary: true,
            }],
            &WmConfig::default(),
        );
        assert!(tree.add_window(
            101,
            "Spotify".into(),
            "spotify.exe".into(),
            Rect {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
            false,
            None,
        ));
        tree.set_window_pid(101, 4321);
        let exported = tree.to_wm_state();
        let win = &exported.monitors[0].workspaces[0].windows[0];
        assert_eq!(win.handle, 101);
        assert_eq!(win.pid, 4321);
        assert!(exported.sticky_hwnds.is_empty());

        assert!(tree.set_window_sticky(101, true, &WmConfig::default()));
        let exported = tree.to_wm_state();
        assert!(exported.sticky_hwnds.contains(&101));
    }
}
