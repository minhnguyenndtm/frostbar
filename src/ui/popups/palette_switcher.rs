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

    pub fn switcher_close_hwnd(&mut self, hwnd: isize) {
        if self.popup.kind != Some(PopupKind::Switcher) {
            return;
        }
        let Some(real_idx) = self
            .popup
            .switcher_entries
            .iter()
            .position(|e| e.hwnd == hwnd)
        else {
            return;
        };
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
        let pal_cfg = self.svc.state.config_snapshot().palette;
        let frecency = self
            .svc
            .state
            .palette_frecency
            .read()
            .map(|g| g.clone())
            .ok();
        let now_unix = core_palette::now_unix_secs();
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
            snippets: &pal_cfg.snippets,
            bookmarks: &pal_cfg.bookmarks,
            aliases: Some(&pal_cfg.aliases),
            custom_commands: &pal_cfg.custom_commands,
            search_url: &pal_cfg.search_url,
            frecency: frecency.as_ref(),
            now_unix,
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
        self.popup.palette_confirm = None;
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
            if e.mode == PaletteMode::Clipboard
                && matches!(e.badge.as_str(), "CLIP" | "PIN" | "IMG")
            {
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
            if e.mode == PaletteMode::Clipboard
                && matches!(e.badge.as_str(), "CLIP" | "PIN" | "IMG")
            {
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
        self.run_palette_entry_with_admin(idx, false);
    }

    pub fn run_palette_entry_with_admin(&mut self, idx: usize, as_admin: bool) {
        let Some((mode, action)) = self
            .popup
            .palette_entries
            .get(idx)
            .map(|e| (e.mode, e.action.clone()))
        else {
            return;
        };
        if core_palette::is_dangerous_palette_action(&action)
            && self.popup.palette_confirm.as_ref() != Some(&action)
        {
            self.popup.palette_confirm = Some(action);
            self.render_popup();
            return;
        }
        if let Some(key) = core_palette::frecency_key(&action) {
            let now = core_palette::now_unix_secs();
            let snapshot = self.svc.state.palette_frecency.write().ok().map(|mut g| {
                g.record_use(&key, now);
                g.clone()
            });
            if let Some(snap) = snapshot {
                self.svc.actions.send(SysAction::SavePaletteFrecency(snap));
            }
        }
        if mode == PaletteMode::Clipboard {
            if let PaletteAction::CopyText(text) = action {
                if !text.is_empty() {
                    self.paste_clipboard_key(text);
                } else {
                    let _ = self.close_popup_restore_focus();
                }
                return;
            }
        }
        let mon = self.popup.monitor.clone();
        let saved_fg = self.popup.prev_foreground;
        if palette_action_restores_focus(&action) {
            let _ = self.close_popup_restore_focus();
        } else {
            self.close_popup();
        }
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
                    self.popup.prev_foreground = saved_fg;
                    self.open_popup(kind, m);
                }
            }
            PaletteAction::ShellExec(cmd) => {
                if as_admin {
                    self.svc.actions.send(SysAction::ShellExecAdmin(cmd));
                } else {
                    self.svc.wm.send_cmd(WmCommand::ShellExec(cmd));
                }
            }
            PaletteAction::CustomExec { command, admin } => {
                if admin || as_admin {
                    self.svc.actions.send(SysAction::ShellExecAdmin(command));
                } else {
                    self.svc.wm.send_cmd(WmCommand::ShellExec(command));
                }
            }
            PaletteAction::OpenTarget(target) => {
                self.svc
                    .actions
                    .send(SysAction::OpenTarget { target, as_admin });
            }
            PaletteAction::RenameWorkspace(label) => {
                self.svc.wm.send_cmd(WmCommand::RenameWorkspace(label));
            }
            PaletteAction::CopyText(text) => {
                if !text.is_empty() {
                    self.copy_clipboard_key(text);
                }
            }
            PaletteAction::SaveWindowRule { rule, label } => {
                let lang = self.svc.state.lang();
                let path = crate::core::config::Config::config_path();
                match save_window_rule_if_allowed(
                    self.svc.state.is_try_mode(),
                    lang,
                    &path,
                    &rule,
                    &label,
                ) {
                    SaveWindowRuleOutcome::BlockedTryMode(msg) => {
                        self.svc.state.set_toast(msg, false, 2400);
                    }
                    SaveWindowRuleOutcome::Saved { msg } => {
                        self.pending_reload_toast = Some(msg.clone());
                        self.svc.state.set_toast(msg, false, 2400);
                        self.svc.wm.send_cmd(WmCommand::ReloadConfig);
                    }
                    SaveWindowRuleOutcome::Error { msg } => {
                        self.svc.state.set_toast(msg, true, 3200);
                    }
                }
            }
            PaletteAction::LaunchApp(path) => {
                if as_admin {
                    self.svc.actions.send(SysAction::OpenTarget {
                        target: path.to_string_lossy().into_owned(),
                        as_admin: true,
                    });
                } else {
                    self.svc.actions.send(SysAction::LaunchPath(path));
                }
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
            PaletteAction::EmptyRecycleBin => {
                self.svc.actions.send(SysAction::EmptyRecycleBin);
            }
            PaletteAction::OpenConfig => {
                let path = crate::core::config::Config::config_path();
                self.svc.actions.send(SysAction::LaunchPath(path));
            }
            PaletteAction::CopyDiagnostics => {
                let report = crate::core::diagnostics::collect_diagnostics(&self.svc.state);
                self.copy_clipboard_key(report);
                let msg = if self.svc.state.lang() == crate::core::i18n::Lang::Vi {
                    "Đã chép báo cáo chẩn đoán"
                } else {
                    "Diagnostics copied"
                };
                self.svc.state.set_toast(msg, false, 1800);
            }
            PaletteAction::ClearClipboard { include_pinned } => {
                self.svc.state.clear_clipboard_history(include_pinned);
                let msg = strings(self.svc.state.lang()).toast_clip_cleared;
                self.svc.state.set_toast(msg, false, 1800);
            }
        }
    }

    pub fn palette_open_location(&mut self, idx: usize) {
        let Some(entry) = self.popup.palette_entries.get(idx) else {
            return;
        };
        let path = match &entry.action {
            PaletteAction::LaunchApp(p) => Some(p.clone()),
            PaletteAction::OpenTarget(t) => {
                let p = std::path::PathBuf::from(t);
                p.exists().then_some(p)
            }
            PaletteAction::OpenConfig => Some(crate::core::config::Config::config_path()),
            _ => None,
        };
        let Some(target) = path else {
            return;
        };
        self.close_popup();
        self.svc.actions.send(SysAction::RevealInExplorer(target));
    }

    pub fn palette_copy_selected(&mut self, idx: usize) {
        let Some(entry) = self.popup.palette_entries.get(idx) else {
            return;
        };
        let text = match &entry.action {
            PaletteAction::LaunchApp(p) => p.to_string_lossy().into_owned(),
            PaletteAction::OpenTarget(t) => t.clone(),
            PaletteAction::CopyText(t) => t.clone(),
            PaletteAction::ShellExec(cmd) => cmd.clone(),
            PaletteAction::CustomExec { command, .. } => command.clone(),
            PaletteAction::FocusWorkspace(name) => name.clone(),
            PaletteAction::OpenConfig => crate::core::config::Config::config_path()
                .to_string_lossy()
                .into_owned(),
            _ => entry.title.clone(),
        };
        if text.is_empty() {
            return;
        }
        let _ = self.close_popup_restore_focus();
        self.copy_clipboard_key(text);
        let msg = strings(self.svc.state.lang()).toast_copied;
        self.svc.state.set_toast(msg, false, 1500);
    }

    pub fn palette_close_or_delete_selected(&mut self, idx: usize) {
        let Some(action) = self
            .popup
            .palette_entries
            .get(idx)
            .map(|e| (e.mode, e.action.clone()))
        else {
            return;
        };
        match action {
            (_, PaletteAction::FocusWindow(hwnd)) => {
                self.svc.actions.send(SysAction::CloseWindow(hwnd));
                if idx < self.popup.palette_entries.len() {
                    self.popup.palette_entries.remove(idx);
                }
                let len = self.popup.palette_entries.len();
                self.popup.palette_selected =
                    self.popup.palette_selected.min(len.saturating_sub(1));
                self.popup.palette_scroll = palette::clamp_palette_scroll(
                    self.popup.palette_selected,
                    self.popup.palette_scroll,
                    len,
                    palette::VISIBLE_ROWS,
                );
                self.render_popup();
            }
            (PaletteMode::Clipboard, _) => {
                self.palette_delete_clip(idx);
            }
            _ => {}
        }
    }

    pub fn apply_theme(&mut self, name: &str) {
        let preset = crate::core::theme::apply_preset(name);
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            preset.as_str()
        );
        self.pending_reload_toast = Some(msg);
        self.patch_and_reload_config(
            &["theme"],
            serde_json::Value::String(preset.as_str().to_string()),
        );
    }

    pub fn apply_glass_variant(&mut self, variant: crate::core::theme::GlassVariant) {
        crate::core::theme::set_glass_variant(variant);
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            variant.as_str()
        );
        self.pending_reload_toast = Some(msg);
        self.patch_and_reload_config(
            &["glass_variant"],
            serde_json::Value::String(variant.as_str().to_string()),
        );
    }

    pub fn apply_glass_appearance(&mut self, appearance: crate::core::theme::GlassAppearance) {
        crate::core::theme::set_glass_appearance(appearance);
        let msg = format!(
            "{} ({})",
            strings(self.svc.state.lang()).toast_theme_applied,
            appearance.as_str()
        );
        self.pending_reload_toast = Some(msg);
        self.patch_and_reload_config(
            &["glass_appearance"],
            serde_json::Value::String(appearance.as_str().to_string()),
        );
    }

    pub fn switcher_step(&mut self, reverse: bool, mon: MonitorInfo) {
        let just_opened = self.popup.kind != Some(PopupKind::Switcher);
        if just_opened {
            let ws_alt_tab = self.svc.state.config_snapshot().wm.workspace_alt_tab;
            let scope = self.svc.state.wm.read().ok().and_then(|g| {
                let entries = crate::core::state::build_switcher_entries(&g);
                let focused_ws = g.focused_workspace_name();
                alt_tab_switcher_scope(&entries, g.on_desk, ws_alt_tab, focused_ws.as_deref())
            });
            let Some(ws_only) = scope else {
                self.svc.state.set_switcher_active(false);
                return;
            };
            self.open_popup_inner(PopupKind::Switcher, mon, Some((reverse, ws_only)));
            if self.popup.kind != Some(PopupKind::Switcher) {
                self.svc.state.set_switcher_active(false);
                return;
            }
            let after_len = crate::ui::popups::switcher::filtered_indices(&self.popup).len();
            if after_len == 0 || (ws_only && after_len < 2) {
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
        let next =
            next_switcher_index_ext(self.popup.switcher_selected, len, reverse, false, !on_desk);
        let changed = self.popup.switcher_selected != next;
        self.popup.switcher_selected = next;
        if changed {
            self.render_popup();
        }
    }

    pub fn switcher_commit(&mut self) {
        if !should_commit_switcher(self.popup.kind) {
            return;
        }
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
            let _ = self.close_popup_restore_focus();
        }
    }
}

pub(crate) fn should_commit_switcher(kind: Option<PopupKind>) -> bool {
    kind == Some(PopupKind::Switcher)
}

/// Returns `Some(workspace_only)` when Alt+Tab should open the switcher, or `None`
/// to skip opening (0 windows on `0 Desk`, or <= 1 matching window on a normal workspace).
pub(crate) fn alt_tab_switcher_scope(
    entries: &[crate::core::state::SwitcherEntry],
    on_desk: bool,
    workspace_alt_tab: bool,
    focused_ws: Option<&str>,
) -> Option<bool> {
    if !on_desk && workspace_alt_tab {
        let ws = focused_ws?;
        let count =
            crate::ui::popups::switcher::filter_switcher_entries(entries, "", Some(ws)).len();
        (count >= 2).then_some(true)
    } else {
        (!entries.is_empty()).then_some(false)
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SaveWindowRuleOutcome {
    BlockedTryMode(String),
    Saved { msg: String },
    Error { msg: String },
}

fn save_window_rule_if_allowed(
    try_mode: bool,
    lang: crate::core::i18n::Lang,
    path: &std::path::Path,
    rule: &crate::core::config::WindowRule,
    label: &str,
) -> SaveWindowRuleOutcome {
    if try_mode {
        return SaveWindowRuleOutcome::BlockedTryMode(strings(lang).toast_try_mode.to_string());
    }
    match crate::core::config::Config::upsert_window_rule_file(path, rule) {
        Ok(updated) => SaveWindowRuleOutcome::Saved {
            msg: crate::core::i18n::format_rule_saved(lang, label, updated),
        },
        Err(err) => SaveWindowRuleOutcome::Error {
            msg: crate::core::i18n::format_rule_save_err(lang, &err),
        },
    }
}

pub(crate) fn palette_action_restores_focus(action: &PaletteAction) -> bool {
    matches!(
        action,
        PaletteAction::CopyText(_)
            | PaletteAction::CopyDiagnostics
            | PaletteAction::ClearClipboard { .. }
            | PaletteAction::SetTheme(_)
            | PaletteAction::SetGlassVariant(_)
            | PaletteAction::SetGlassAppearance(_)
            | PaletteAction::SetAudioOutput(_)
            | PaletteAction::SetPowerPlan(_)
            | PaletteAction::SaveWindowRule { .. }
            | PaletteAction::RenameWorkspace(_)
            | PaletteAction::EmptyRecycleBin
    )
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

    #[test]
    fn switcher_commit_guard_only_allows_switcher_popup() {
        assert!(should_commit_switcher(Some(PopupKind::Switcher)));
        assert!(!should_commit_switcher(None));
        for kind in [
            PopupKind::Calendar,
            PopupKind::Control,
            PopupKind::System,
            PopupKind::Wallpapers,
            PopupKind::Palette,
            PopupKind::Media,
            PopupKind::Cheatsheet,
            PopupKind::Notes,
            PopupKind::Overview,
            PopupKind::Clipboard,
            PopupKind::Settings,
        ] {
            assert!(
                !should_commit_switcher(Some(kind)),
                "stale switcher commit must not close {kind:?}"
            );
        }
    }

    #[test]
    fn save_window_rule_blocks_disk_write_in_try_mode() {
        use crate::core::config::WindowRule;
        use crate::core::i18n::Lang;

        let dir =
            std::env::temp_dir().join(format!("frostbar-s04-try-mode-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let cfg_path = dir.join("config.json");
        let initial = r#"{"theme":"frost"}"#;
        std::fs::write(&cfg_path, initial).expect("seed config");

        let rule = WindowRule {
            process: Some("notepad.exe".into()),
            action: Some("floating".into()),
            ..Default::default()
        };

        for lang in [Lang::En, Lang::Vi] {
            let out = save_window_rule_if_allowed(true, lang, &cfg_path, &rule, "Floating");
            assert_eq!(
                out,
                SaveWindowRuleOutcome::BlockedTryMode(strings(lang).toast_try_mode.to_string())
            );
            assert_eq!(
                std::fs::read_to_string(&cfg_path).expect("read config"),
                initial,
                "config.json must remain untouched in --try mode"
            );
        }

        let out = save_window_rule_if_allowed(false, Lang::En, &cfg_path, &rule, "Floating");
        assert!(matches!(out, SaveWindowRuleOutcome::Saved { .. }));
        let saved = std::fs::read_to_string(&cfg_path).expect("read saved config");
        assert!(saved.contains("notepad.exe"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn alt_tab_scope_filters_workspace_min_sticky_and_skips_single_window() {
        use crate::core::state::{
            build_switcher_entries, WmMonitor, WmState, WmWindow, WmWorkspace,
        };

        let win = |h: isize, title: &str, is_minimized: bool| WmWindow {
            id: h.to_string(),
            handle: h,
            title: title.into(),
            process_name: "app.exe".into(),
            is_minimized,
            ..Default::default()
        };

        let mut wm = WmState {
            mru_hwnds: vec![3, 1, 2, 4, 5],
            monitors: vec![
                WmMonitor {
                    id: "m1".into(),
                    has_focus: true,
                    workspaces: vec![
                        WmWorkspace {
                            name: "1".into(),
                            has_focus: true,
                            is_displayed: true,
                            windows: vec![win(1, "active", false)],
                            ..Default::default()
                        },
                        WmWorkspace {
                            name: "2".into(),
                            windows: vec![win(2, "ws2-hidden", false)],
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                WmMonitor {
                    id: "m2".into(),
                    workspaces: vec![WmWorkspace {
                        name: "3".into(),
                        is_displayed: true,
                        windows: vec![win(5, "other-mon-sticky", false)],
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        wm.sticky_hwnds.insert(5);

        // Only 1 window on focused WS 1 (plus hidden WS 2 and sticky on unfocused m2): do not open.
        let entries = build_switcher_entries(&wm);
        assert_eq!(
            alt_tab_switcher_scope(&entries, false, true, Some("1")),
            None
        );
        assert_eq!(alt_tab_switcher_scope(&entries, false, true, None), None);
        // 0 Desk still shows all windows across workspaces/monitors.
        assert_eq!(
            alt_tab_switcher_scope(&entries, true, true, None),
            Some(false)
        );
        assert_eq!(
            alt_tab_switcher_scope(&entries, true, false, None),
            Some(false)
        );
        assert_eq!(alt_tab_switcher_scope(&[], true, true, None), None);
        assert_eq!(alt_tab_switcher_scope(&[], true, false, None), None);

        // Adding a minimized window on WS 1 yields 2 entries (active + minimized) -> opens workspace-only.
        wm.monitors[0].workspaces[0]
            .windows
            .push(win(4, "ws1-min", true));
        let entries = build_switcher_entries(&wm);
        assert_eq!(
            alt_tab_switcher_scope(&entries, false, true, Some("1")),
            Some(true)
        );
        let idx = crate::ui::popups::switcher::filter_switcher_entries(&entries, "", Some("1"));
        assert_eq!(
            idx.iter().map(|&i| entries[i].hwnd).collect::<Vec<_>>(),
            vec![1, 4]
        );

        // Adding a sticky window owned by WS 2 on focused monitor m1 includes it in MRU order.
        wm.monitors[0].workspaces[1]
            .windows
            .push(win(3, "ws2-sticky-m1", false));
        wm.sticky_hwnds.insert(3);
        let entries = build_switcher_entries(&wm);
        assert_eq!(
            alt_tab_switcher_scope(&entries, false, true, Some("1")),
            Some(true)
        );
        let idx = crate::ui::popups::switcher::filter_switcher_entries(&entries, "", Some("1"));
        assert_eq!(
            idx.iter().map(|&i| entries[i].hwnd).collect::<Vec<_>>(),
            vec![3, 1, 4]
        );
        // 0 Desk returns every window across all workspaces/monitors in MRU order.
        let all_idx = crate::ui::popups::switcher::filter_switcher_entries(&entries, "", None);
        assert_eq!(
            all_idx.iter().map(|&i| entries[i].hwnd).collect::<Vec<_>>(),
            vec![3, 1, 2, 4, 5]
        );
    }
}
