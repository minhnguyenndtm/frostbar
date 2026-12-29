use crate::core::i18n::strings;
use crate::core::palette::{self as core_palette, PaletteAction, PaletteContext, PaletteMode};
use crate::services::actions::SysAction;
use crate::ui::popups::palette;
use crate::ui::{HitAction, MonitorInfo, PopupKind, UiShell};
use crate::wm::WmCommand;

/// Computes the next selected row in the `0 Desk` Alt+Tab switcher.
/// On first open (`just_opened == true`), keep entry `0` (MRU #0) on forward `Alt+Tab`
/// because no window is active on `0 Desk`, or jump to `len - 1` on `Alt+Shift+Tab`.
pub fn next_switcher_index(cur: usize, len: usize, reverse: bool, just_opened: bool) -> usize {
    if len <= 1 {
        return 0;
    }
    if just_opened {
        if reverse {
            len - 1
        } else {
            0
        }
    } else {
        let cur = cur.min(len - 1);
        if reverse {
            (cur + len - 1) % len
        } else {
            (cur + 1) % len
        }
    }
}

/// Extends `next_switcher_index` for `wm.workspace_alt_tab`: on a normal workspace
/// (where window #0 is already focused), start forward `Alt+Tab` on MRU #1.
pub fn next_switcher_index_ext(
    cur: usize,
    len: usize,
    reverse: bool,
    just_opened: bool,
    start_at_second: bool,
) -> usize {
    if just_opened && !reverse && start_at_second && len > 1 {
        1
    } else {
        next_switcher_index(cur, len, reverse, just_opened)
    }
}

/// Drops the entry at `selected` and returns the new selection (clamped to the last row).
pub fn remove_switcher_entry(
    entries: &mut Vec<crate::core::state::SwitcherEntry>,
    selected: usize,
) -> usize {
    if selected < entries.len() {
        entries.remove(selected);
    }
    selected.min(entries.len().saturating_sub(1))
}

impl UiShell {
    pub fn open_switcher_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Switcher, m);
        }
    }

    pub fn switcher_close_selected(&mut self) {
        if self.popup.kind != Some(PopupKind::Switcher) {
            return;
        }
        let indices = crate::ui::popups::switcher::filtered_indices(&self.popup);
        let Some(&real_idx) = indices.get(
            self.popup
                .switcher_selected
                .min(indices.len().saturating_sub(1)),
        ) else {
            return;
        };
        let Some(hwnd) = self.popup.switcher_entries.get(real_idx).map(|e| e.hwnd) else {
            return;
        };
        self.svc.actions.send(SysAction::CloseWindow(hwnd));
        let _ = remove_switcher_entry(&mut self.popup.switcher_entries, real_idx);
        let new_len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
        self.popup.switcher_selected = self.popup.switcher_selected.min(new_len.saturating_sub(1));
        self.render_popup();
    }

    pub fn switcher_close_window_id(&mut self, win_id: &str) {
        if self.popup.kind != Some(PopupKind::Switcher) {
            return;
        }
        let Some(real_idx) = self
            .popup
            .switcher_entries
            .iter()
            .position(|e| e.win_id == win_id)
        else {
            return;
        };
        let hwnd = self.popup.switcher_entries[real_idx].hwnd;
        self.svc.actions.send(SysAction::CloseWindow(hwnd));
        let _ = remove_switcher_entry(&mut self.popup.switcher_entries, real_idx);
        let new_len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
        self.popup.switcher_selected = self.popup.switcher_selected.min(new_len.saturating_sub(1));
        self.render_popup();
    }

    pub fn on_switcher_filter_changed(&mut self) {
        self.popup.switcher_selected = 0;
        self.render_popup();
    }

    pub fn switcher_toggle_scope(&mut self) {
        if self.popup.switcher_focused_ws.is_some() {
            self.popup.switcher_workspace_only = !self.popup.switcher_workspace_only;
            self.popup.switcher_selected = 0;
            self.render_popup();
        }
    }

    pub fn switcher_move_selection(&mut self, delta: isize) {
        let len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
        if len == 0 {
            return;
        }
        let cur = self.popup.switcher_selected.min(len - 1) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        if next != self.popup.switcher_selected {
            self.popup.switcher_selected = next;
            self.render_popup();
        }
    }

    pub fn switcher_sync_hover(&mut self, x: f32, y: f32) -> bool {
        let Some(HitAction::FocusWindow(win_id)) =
            UiShell::hit_test(&self.popup.hits, x, y).map(|h| h.action.clone())
        else {
            return false;
        };
        let indices = crate::ui::popups::switcher::filtered_indices(&self.popup);
        let Some(pos) = indices
            .iter()
            .position(|&idx| self.popup.switcher_entries[idx].win_id == win_id)
        else {
            return false;
        };
        if pos != self.popup.switcher_selected {
            self.popup.switcher_selected = pos;
            true
        } else {
            false
        }
    }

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

    pub fn open_settings_on_focused_monitor(&mut self) {
        if let Some(m) = self.focused_or_primary_monitor() {
            self.open_popup(PopupKind::Settings, m);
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
        let focused_ws = self
            .svc
            .state
            .wm
            .read()
            .ok()
            .and_then(|g| g.focused_workspace_name());
        let ctx = PaletteContext {
            apps: &apps,
            clipboard: &clips,
            snippets: &snippets,
            audio_outputs: &audio_outputs,
            power_plans: &power_plans,
            inspect: self.popup.palette_inspect.as_ref(),
            focused_workspace: focused_ws.as_deref(),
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
            PaletteAction::SaveWindowRule { rule, label } => {
                let lang = self.svc.state.lang();
                let path = crate::core::config::Config::config_path();
                match crate::core::config::Config::upsert_window_rule_file(&path, &rule) {
                    Ok(updated) => {
                        let msg = crate::core::i18n::format_rule_saved(lang, &label, updated);
                        self.pending_reload_toast = Some(msg.clone());
                        self.svc.state.set_toast(msg, false, 2400);
                        self.svc.wm.send_cmd(WmCommand::ReloadConfig);
                    }
                    Err(err) => {
                        let msg = crate::core::i18n::format_rule_save_err(lang, &err);
                        self.svc.state.set_toast(msg, true, 3200);
                    }
                }
            }
            PaletteAction::LaunchApp(path) => {
                self.svc.actions.send(SysAction::LaunchPath(path));
            }
            PaletteAction::SetTheme(name) => {
                self.apply_theme(&name);
            }
            PaletteAction::SetGlassVariant(name) => {
                self.apply_glass_variant(crate::core::theme::GlassVariant::parse(&name));
            }
            PaletteAction::SetGlassAppearance(name) => {
                self.apply_glass_appearance(crate::core::theme::GlassAppearance::parse(&name));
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

    pub fn apply_theme(&mut self, name: &str) {
        let preset = crate::core::theme::apply_preset(name);
        if let Ok(mut cfg) = self.svc.state.config.write() {
            cfg.theme = preset.as_str().to_string();
        }
        match preset {
            crate::core::theme::ThemePreset::Wallpaper => {
                self.svc.actions.send(SysAction::ApplyWallpaperTheme(None));
            }
            crate::core::theme::ThemePreset::LiquidGlass => {
                self.svc.actions.send(SysAction::RefreshGlassBackdrop(None));
            }
            _ => {}
        }
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            preset.as_str()
        );
        self.svc.state.set_toast(msg, false, 2000);
        self.sync_borders();
        self.render_all_bars();
        if self.popup.kind.is_some() {
            self.render_popup();
        }
    }

    pub fn apply_glass_variant(&mut self, variant: crate::core::theme::GlassVariant) {
        crate::core::theme::set_glass_variant(variant);
        if let Ok(mut cfg) = self.svc.state.config.write() {
            cfg.glass_variant = variant.as_str().to_string();
        }
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            variant.as_str()
        );
        self.svc.state.set_toast(msg, false, 1800);
        self.sync_borders();
        self.render_all_bars();
        if self.popup.kind.is_some() {
            self.render_popup();
        }
    }

    pub fn apply_glass_appearance(&mut self, appearance: crate::core::theme::GlassAppearance) {
        crate::core::theme::set_glass_appearance(appearance);
        if let Ok(mut cfg) = self.svc.state.config.write() {
            cfg.glass_appearance = appearance.as_str().to_string();
        }
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            appearance.as_str()
        );
        self.svc.state.set_toast(msg, false, 1800);
        self.sync_borders();
        self.render_all_bars();
        if self.popup.kind.is_some() {
            self.render_popup();
        }
    }

    pub fn switcher_step(&mut self, reverse: bool, mon: MonitorInfo) {
        let just_opened = self.popup.kind != Some(PopupKind::Switcher);
        if just_opened {
            let has_windows = self
                .svc
                .state
                .wm
                .read()
                .map(|g| g.total_windows() > 0)
                .unwrap_or(false);
            if !has_windows {
                return;
            }
            self.open_popup_inner(PopupKind::Switcher, mon, Some(reverse));
            if self.popup.kind != Some(PopupKind::Switcher) {
                return;
            }
            if crate::ui::popups::switcher::filtered_indices(&self.popup).is_empty() {
                self.close_popup();
            }
            return;
        }
        let len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
        if len == 0 {
            self.close_popup();
            return;
        }
        let on_desk = self.svc.state.wm.read().map(|g| g.on_desk).unwrap_or(true);
        let next = next_switcher_index_ext(
            self.popup.switcher_selected,
            len,
            reverse,
            false,
            !on_desk,
        );
        let changed = self.popup.switcher_selected != next;
        self.popup.switcher_selected = next;
        if changed {
            self.render_popup();
        }
    }

    pub fn switcher_commit(&mut self) {
        let Some(entry) =
            crate::ui::popups::switcher::selected_filtered_entry(&self.popup).cloned()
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::state::SwitcherEntry;

    fn e(h: isize) -> SwitcherEntry {
        SwitcherEntry {
            hwnd: h,
            win_id: h.to_string(),
            ..Default::default()
        }
    }

    #[test]
    fn remove_entry_clamps_selection() {
        let mut v = vec![e(1), e(2), e(3)];
        assert_eq!(remove_switcher_entry(&mut v, 2), 1);
        assert_eq!(v.iter().map(|x| x.hwnd).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(remove_switcher_entry(&mut v, 0), 0);
        assert_eq!(remove_switcher_entry(&mut v, 0), 0);
        assert!(v.is_empty());
        assert_eq!(remove_switcher_entry(&mut v, 0), 0);
    }
}
