use frostbar::core::state::{
    DIRTY_AUDIO, DIRTY_BORDERS, DIRTY_CLIPBOARD, DIRTY_MEDIA, DIRTY_SYSINFO, DIRTY_SYSSTATE,
    DIRTY_SYSTRAY, DIRTY_THEME, DIRTY_TOAST, DIRTY_VIZ, DIRTY_WALLPAPERS, DIRTY_WM,
};
use frostbar::ui::PopupKind;

use super::with_shell;

fn popup_needs_render(kind: PopupKind, flags: usize) -> bool {
    (flags & DIRTY_THEME) != 0
        || match kind {
            PopupKind::Calendar => (flags & DIRTY_TOAST) != 0,
            PopupKind::Control => (flags & (DIRTY_SYSSTATE | DIRTY_AUDIO | DIRTY_TOAST)) != 0,
            PopupKind::System => (flags & (DIRTY_SYSINFO | DIRTY_WM | DIRTY_TOAST)) != 0,
            PopupKind::Wallpapers => (flags & (DIRTY_WALLPAPERS | DIRTY_TOAST)) != 0,
            PopupKind::Palette => (flags & (DIRTY_WM | DIRTY_TOAST | DIRTY_CLIPBOARD)) != 0,
            PopupKind::Switcher => false,
            PopupKind::Media => (flags & (DIRTY_MEDIA | DIRTY_TOAST)) != 0,
            PopupKind::Cheatsheet => (flags & DIRTY_TOAST) != 0,
            PopupKind::Notes => (flags & DIRTY_TOAST) != 0,
            PopupKind::Overview => (flags & (DIRTY_WM | DIRTY_TOAST)) != 0,
            PopupKind::Clipboard => (flags & (DIRTY_CLIPBOARD | DIRTY_TOAST)) != 0,
            PopupKind::Settings => (flags & DIRTY_TOAST) != 0,
        }
}

pub fn handle_dirty(flags: usize) {
    with_shell(|sh| {
        if flags & DIRTY_WM != 0 {
            sh.tooltip.hide();
            sh.hide_hover_preview();
            sh.invalidate_dodge_cache();
            if sh.svc.state.config_snapshot().bar_autohide {
                sh.tick_bar_autohide();
            }
        }
        if flags & (DIRTY_BORDERS | DIRTY_THEME) != 0 {
            sh.sync_borders();
        }
        let bar_flags = DIRTY_WM
            | DIRTY_SYSINFO
            | DIRTY_AUDIO
            | DIRTY_MEDIA
            | DIRTY_SYSTRAY
            | DIRTY_SYSSTATE
            | DIRTY_VIZ
            | DIRTY_THEME;
        if flags == DIRTY_VIZ {
            if sh.has_active_ws_droplet() {
                // Yield dual-monitor GPU budget to the active workspace droplet (~220ms) and
                // pump animations directly so posted DIRTY_VIZ messages never starve WM_TIMER.
                if sh.is_anim_tick_due() {
                    let _ = sh.tick_animations();
                }
                return;
            }
            let mut all_bars_redrawn = false;
            if sh.is_anim_tick_due() {
                all_bars_redrawn |= sh.tick_animations();
            }
            if sh.is_bright_tick_due() {
                all_bars_redrawn |= sh.tick_bright_timer();
            }
            if !all_bars_redrawn {
                sh.render_all_bars_viz_only();
            }
            return;
        }
        if flags & bar_flags != 0 {
            sh.render_all_bars();
        }
        if let Some(kind) = sh.popup.kind {
            if flags & DIRTY_THEME != 0 {
                if let Some(s) = sh.popup.surface.as_ref() {
                    s.clear_lens_cache();
                }
            }
            let need_popup = popup_needs_render(kind, flags);
            if kind == PopupKind::Palette && need_popup && (flags & DIRTY_THEME) == 0 {
                sh.refresh_palette_entries();
            }
            if kind == PopupKind::Wallpapers && sh.svc.wallpapers.take_upload_switch_tab() {
                sh.popup.wp_bmps.clear();
                sh.popup.wp_query.clear();
                sh.popup.wp_ime_comp.clear();
                sh.popup.wp_high_surrogate = None;
                sh.popup.wp_search_focused = false;
                sh.popup.wp_folder = frostbar::services::wallpapers::UPLOADS_FOLDER.to_string();
                sh.on_wp_filter_changed();
            } else if need_popup {
                sh.render_popup();
            }
        }
        sh.maybe_show_osd_for_dirty(flags);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_toast_rerenders_every_toast_enabled_popup() {
        let all = [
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
        ];
        for kind in all {
            assert!(
                popup_needs_render(kind, DIRTY_TOAST),
                "{kind:?} must re-render on DIRTY_TOAST"
            );
        }
        assert!(!popup_needs_render(PopupKind::Switcher, DIRTY_TOAST));
    }
}
