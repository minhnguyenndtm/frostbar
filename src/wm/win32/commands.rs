// Command queue draining, session persistence, and WmCommand dispatch.
use super::*;

impl super::WmRuntime {
    pub(super) fn drain_commands(&mut self) -> bool {
        let mut quit = false;
        while let Ok(cmd) = self.rx.try_recv() {
            if self.handle_command(cmd) {
                quit = true;
            }
        }
        quit
    }

    fn persist_session(&self) {
        let snap = crate::wm::session::capture_session(&self.tree);
        let path = crate::wm::session::session_path();
        let _ = crate::wm::session::save_session(&path, &snap);
    }

    pub(super) fn handle_command(&mut self, cmd: WmCommand) -> bool {
        match cmd {
            WmCommand::Shutdown => {
                self.persist_session();
                unhide_all_tracked();
                return true;
            }
            WmCommand::WmExit => {
                self.persist_session();
                unhide_all_tracked();
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
                return true;
            }
            WmCommand::OpenWallpapers => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_OPEN_WALLPAPERS, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::OpenPalette => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ = PostMessageW(HWND(ipc as _), WM_OPEN_PALETTE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::ShellExec(command) => {
                let resolved = if command == "__TERMINAL__" {
                    self.cfg.terminal.clone()
                } else {
                    command
                };
                spawn_shell_exec(resolved);
            }
            WmCommand::ReloadConfig => {
                let ipc = self.state.ipc_hwnd.load(Ordering::Acquire) as usize;
                if ipc != 0 {
                    unsafe {
                        let _ =
                            PostMessageW(HWND(ipc as _), WM_RELOAD_CONFIG, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::ApplyReloadedConfig => {
                self.cfg = self.state.config_snapshot().wm;
                self.tree.update_config(&self.cfg);
                let (km, _) = crate::wm::hotkeys::compile_keybindings(&self.cfg.keybindings);
                self.hk_handle.update_keymap(km);
                self.hk_handle.set_resize_step(self.cfg.resize_step);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::DisplayChanged | WmCommand::SystemResumed => {
                if matches!(cmd, WmCommand::SystemResumed) {
                    self.hk_handle.reinstall();
                }
                let mons = current_monitors();
                self.tree.sync_monitors(mons);
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::Redraw => {
                self.last_placed_rects.clear();
                self.apply_layout(false, false);
            }
            WmCommand::FocusDirection(dir) => {
                if self.tree.focus_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveDirection(dir) => {
                if self.tree.move_direction(dir, &self.cfg) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::Resize { dw_pct, dh_pct } => {
                if self.tree.resize_focused(dw_pct, dh_pct) {
                    self.apply_layout(false, false);
                }
            }
            WmCommand::ResizeEdge { dx_pct, dy_pct } => {
                if self.tree.resize_edge(dx_pct, dy_pct, &self.cfg) {
                    self.apply_layout(false, false);
                }
            }
            WmCommand::FocusWorkspace(name) => {
                if self.tree.focus_workspace(&name) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveToWorkspace { name, follow } => {
                let effective_follow = follow && self.cfg.follow_on_move;
                if let Some(fh) = self.tree.focused_hwnd {
                    if self
                        .tree
                        .move_window_to_workspace(fh, &name, effective_follow)
                    {
                        self.apply_layout(true, true);
                    }
                }
            }
            WmCommand::FocusNextActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusPrevActiveWorkspace => {
                if self.tree.focus_relative_active_workspace(-1) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusRecentWorkspace => {
                if self.tree.focus_recent_workspace() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusUrgentWorkspace => {
                if self.tree.focus_urgent_workspace() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::MoveWorkspaceDirection(dir) => {
                if self.tree.move_workspace_direction(dir) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::FocusContainerId(raw) => {
                if self.tree.set_focus(raw) {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::ToggleTilingDir => {
                self.tree.toggle_tiling_dir();
                self.publish_state();
            }
            WmCommand::ToggleFloating { centered } => {
                if self.tree.toggle_floating(centered, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::SetTiling => {
                if self.tree.set_tiling() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleFullscreen => {
                if self.tree.toggle_fullscreen() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleMinimized => {
                if let Some((raw, minimize)) = self.tree.toggle_minimized_focused() {
                    if !minimize {
                        unmark_hidden(raw);
                        self.last_placed_rects.remove(&raw);
                    }
                    unsafe {
                        let _ = ShowWindow(
                            HWND(raw as _),
                            if minimize { SW_MINIMIZE } else { SW_RESTORE },
                        );
                    }
                    self.apply_layout(true, false);
                }
            }
            WmCommand::ToggleSticky => {
                if self.tree.toggle_sticky(&self.cfg) {
                    self.apply_layout(false, true);
                }
            }
            WmCommand::CloseFocused => {
                if let Some(fh) = self.tree.focused_hwnd {
                    unsafe {
                        let _ = PostMessageW(HWND(fh as _), WM_CLOSE, WPARAM(0), LPARAM(0));
                    }
                }
            }
            WmCommand::CycleFocus => {
                if self.tree.cycle_focus() {
                    self.apply_layout(true, false);
                }
            }
            WmCommand::TogglePause => {
                self.tree.toggle_pause();
                self.publish_state();
                self.publish_borders(true);
                if !self.tree.paused {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::EnableBindingMode(name) => {
                self.tree.set_binding_mode(Some(name));
                self.publish_state();
            }
            WmCommand::DisableBindingMode(name) => {
                if self.tree.binding_mode.as_deref() == Some(name.as_str()) {
                    self.tree.set_binding_mode(None);
                    self.publish_state();
                }
            }
            WmCommand::ToggleDesktop => {
                if self.tree.toggle_desktop() {
                    self.apply_layout(true, true);
                }
            }
            WmCommand::ToggleScratchpad => {
                if self.tree.toggle_scratchpad() {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, false);
                }
            }
            WmCommand::MoveToScratchpad => {
                if let Some(fh) = self.tree.focused_hwnd {
                    if self.tree.move_to_scratchpad(fh) {
                        self.last_placed_rects.clear();
                        self.apply_layout(true, false);
                    }
                }
            }
            WmCommand::CycleLayout => {
                if self.tree.cycle_layout() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::SetLayout(name) => {
                if crate::wm::tree::LayoutMode::from_name(&name)
                    .is_some_and(|m| self.tree.set_layout(m))
                {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::MergeDirection(dir) => {
                if self.tree.binding_mode.as_deref() == Some("merge") {
                    self.tree.set_binding_mode(None);
                }
                if self.tree.merge_direction(dir, &self.cfg) {
                    self.last_placed_rects.clear();
                    self.apply_layout(true, true);
                } else {
                    self.publish_state();
                }
            }
            WmCommand::SwapMaster => {
                if self.tree.swap_master() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::BalanceTree => {
                if self.tree.balance_tree() {
                    self.last_placed_rects.clear();
                    self.apply_layout(false, false);
                }
            }
            WmCommand::RenameWorkspace(label) => {
                if self.tree.rename_focused_workspace(label) {
                    self.publish_state();
                }
            }
        }
        false
    }
}
