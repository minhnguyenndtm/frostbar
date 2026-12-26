use crate::core::i18n::strings;
use crate::core::palette::{self as core_palette, PaletteAction, PaletteContext, PaletteMode};
use crate::services::actions::SysAction;
use crate::ui::popups::palette;
use crate::ui::{MonitorInfo, PopupKind, UiShell};
use crate::wm::WmCommand;

impl UiShell {
    pub fn open_wallpapers_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Wallpapers, m);
        }
    }

    pub fn open_palette_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Palette, m);
        }
    }

    pub fn open_cheatsheet_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Cheatsheet, m);
        }
    }

    pub fn refresh_palette_entries(&mut self) {
        let lang = self.svc.state.lang();
        let apps = self
            .svc
            .state
            .start_apps
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let clips = self.svc.state.clipboard_entries_snapshot();
        let snippets = self.svc.state.config_snapshot().palette.snippets;
        let audio_outputs = self
            .svc
            .state
            .audio
            .read()
            .map(|a| a.playback.clone())
            .unwrap_or_default();
        let power_plans = self
            .svc
            .state
            .control
            .read()
            .map(|c| c.power_plans.clone())
            .unwrap_or_default();
        let full_query = crate::ui::ime::effective_query(
            &self.popup.palette_query,
            &self.popup.palette_ime_comp,
        );
        let ctx = PaletteContext {
            apps: &apps,
            clipboard: &clips,
            snippets: &snippets,
            audio_outputs: &audio_outputs,
            power_plans: &power_plans,
            inspect: self.popup.palette_inspect.as_ref(),
        };
        let entries = self
            .svc
            .state
            .wm
            .read()
            .map(|g| core_palette::build_entries_full(&full_query, &g, lang, &ctx))
            .unwrap_or_default();
        self.popup.palette_entries = entries;
        if self.popup.palette_entries.is_empty() {
            self.popup.palette_selected = 0;
            self.popup.palette_scroll = 0;
        } else {
            self.popup.palette_selected = self
                .popup
                .palette_selected
                .min(self.popup.palette_entries.len() - 1);
            self.popup.palette_scroll = palette::clamp_palette_scroll(
                self.popup.palette_selected,
                self.popup.palette_scroll,
                self.popup.palette_entries.len(),
                palette::VISIBLE_ROWS,
            );
        }
    }

    pub fn palette_toggle_pin(&mut self, idx: usize) {
        let Some(text) = self.popup.palette_entries.get(idx).and_then(|e| {
            if e.mode == PaletteMode::Clipboard && matches!(e.badge.as_str(), "CLIP" | "PIN") {
                if let PaletteAction::CopyText(ref t) = e.action {
                    return Some(t.clone());
                }
            }
            None
        }) else {
            return;
        };
        self.svc.state.toggle_clipboard_pin(&text);
        self.refresh_palette_entries();
        self.render_popup();
    }

    pub fn palette_delete_clip(&mut self, idx: usize) {
        let Some(text) = self.popup.palette_entries.get(idx).and_then(|e| {
            if e.mode == PaletteMode::Clipboard && matches!(e.badge.as_str(), "CLIP" | "PIN") {
                if let PaletteAction::CopyText(ref t) = e.action {
                    return Some(t.clone());
                }
            }
            None
        }) else {
            return;
        };
        if self.svc.state.delete_clipboard_entry(&text) {
            self.refresh_palette_entries();
            self.render_popup();
        }
    }

    pub fn run_palette_entry(&mut self, idx: usize) {
        let Some(action) = self
            .popup
            .palette_entries
            .get(idx)
            .map(|e| e.action.clone())
        else {
            return;
        };
        let mon = self.popup.monitor.clone();
        self.close_popup();
        match action {
            PaletteAction::FocusWindow(h) => {
                self.svc.wm.send_cmd(WmCommand::FocusContainerId(h));
            }
            PaletteAction::FocusWorkspace(name) => {
                self.svc.wm.send_cmd(WmCommand::FocusWorkspace(name));
            }
            PaletteAction::WmCmd(cmd) => {
                self.svc.wm.send_cmd(cmd);
            }
            PaletteAction::OpenPopup(kind) => {
                if let Some(m) = mon.or_else(|| self.focused_or_primary_monitor()) {
                    self.open_popup(kind, m);
                }
            }
            PaletteAction::ShellExec(cmd) => {
                self.svc.wm.send_cmd(WmCommand::ShellExec(cmd));
            }
            PaletteAction::RenameWorkspace(label) => {
                self.svc.wm.send_cmd(WmCommand::RenameWorkspace(label));
            }
            PaletteAction::CopyText(text) => {
                if !text.is_empty() {
                    self.svc.actions.send(SysAction::CopyText(text));
                }
            }
            PaletteAction::LaunchApp(path) => {
                self.svc.actions.send(SysAction::LaunchPath(path));
            }
            PaletteAction::SetTheme(name) => {
                if let Ok(mut cfg) = self.svc.state.config.write() {
                    cfg.theme = name.clone();
                }
                crate::core::theme::apply_preset(&name);
                if name == "wallpaper" {
                    self.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
                }
                let msg = strings(self.svc.state.lang()).toast_theme_applied;
                self.svc.state.set_toast(msg, false, 2000);
                self.sync_borders();
                self.render_all_bars();
            }
            PaletteAction::SetAudioOutput(id) => {
                self.svc.audio.set_default(id);
                let msg = strings(self.svc.state.lang()).toast_audio_switched;
                self.svc.state.set_toast(msg, false, 1800);
            }
            PaletteAction::SetPowerPlan(guid) => {
                self.svc.actions.send(SysAction::SetPowerPlan(guid));
            }
            PaletteAction::SysPower(op) => {
                self.svc.actions.send(op.to_sys_action());
            }
            PaletteAction::OpenConfig => {
                let path = crate::core::config::Config::config_path();
                self.svc.actions.send(SysAction::LaunchPath(path));
            }
            PaletteAction::ClearClipboard { include_pinned } => {
                self.svc.state.clear_clipboard_history(include_pinned);
                let msg = strings(self.svc.state.lang()).toast_clip_cleared;
                self.svc.state.set_toast(msg, false, 1800);
            }
        }
    }

    pub fn switcher_step(&mut self, reverse: bool, mon: MonitorInfo) {
        if self.popup.kind != Some(PopupKind::Switcher) {
            self.open_popup(PopupKind::Switcher, mon);
            if self.popup.kind != Some(PopupKind::Switcher) {
                return;
            }
        }
        let len = self.popup.switcher_entries.len();
        if len == 0 {
            self.close_popup();
            return;
        }
        let cur = self.popup.switcher_selected.min(len - 1);
        self.popup.switcher_selected = if len > 1 {
            if reverse {
                (cur + len - 1) % len
            } else {
                (cur + 1) % len
            }
        } else {
            0
        };
        self.render_popup();
    }

    pub fn switcher_commit(&mut self) {
        let Some(entry) = self
            .popup
            .switcher_entries
            .get(self.popup.switcher_selected)
            .cloned()
        else {
            self.close_popup();
            return;
        };
        self.close_popup();
        self.svc
            .wm
            .send(format!("focus --container-id {}", entry.win_id));
    }

    pub fn switcher_cancel(&mut self) {
        if self.popup.kind == Some(PopupKind::Switcher) {
            self.close_popup();
        }
    }
}
