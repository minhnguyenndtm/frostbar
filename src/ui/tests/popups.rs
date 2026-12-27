use windows::Win32::Foundation::HWND;

use super::{populated_state, THEME_TEST_LOCK};
use crate::core::i18n::Lang;
use crate::core::state::AppAudioSession;
use crate::surface::{D2DContext, LayeredSurface};
use crate::ui::{ControlTab, HitAction, MonitorInfo, PopupKind, PopupState, SliderKind, UiShell};

#[test]
fn popup_dims_and_pos_clamps_high_dpi_and_negative_monitor_coords() {
    let kinds = [
        PopupKind::Calendar,
        PopupKind::Control,
        PopupKind::System,
        PopupKind::Wallpapers,
        PopupKind::Palette,
        PopupKind::Switcher,
        PopupKind::Media,
        PopupKind::Cheatsheet,
        PopupKind::Notes,
    ];
    let monitors = [
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 120.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 144.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY1".into(),
            left: 0,
            top: 0,
            right: 1280,
            bottom: 720,
            is_primary: true,
            dpi: 192.0,
        },
        MonitorInfo {
            device_name: r"\\.\DISPLAY2".into(),
            left: -1920,
            top: -200,
            right: 0,
            bottom: 880,
            is_primary: false,
            dpi: 192.0,
        },
    ];
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    for mon in &monitors {
        let scale = mon.scale();
        let edge_pad = (8.0 * scale).round() as i32;
        for &kind in &kinds {
            let (x, y, lw, lh, pw, ph) = UiShell::popup_dims_and_pos(kind, mon, 0, 32);
            assert!(lw > 0 && lh > 0 && pw > 0 && ph > 0);
            let max_lw = (mon.logical_width() - 24).max(200);
            let max_lh = (mon.logical_height() - (32 + 16)).max(180);
            match kind {
                PopupKind::Calendar => {
                    assert_eq!(lw, 300.min(max_lw));
                    assert_eq!(lh, 316.min(max_lh));
                }
                PopupKind::Control => {
                    assert_eq!(lw, 344.min(max_lw));
                    assert_eq!(lh, 540.min(max_lh));
                }
                PopupKind::System => {
                    assert_eq!(lw, 420.min(max_lw));
                    assert_eq!(lh, 460.min(max_lh));
                }
                _ => {}
            }
            assert!(x >= mon.left + edge_pad, "{:?} x clipped on {mon:?}", kind);
            assert!(
                x <= (mon.right - pw - edge_pad).max(mon.left),
                "{:?} x overflow on {mon:?}",
                kind
            );
            assert!(y >= mon.top + edge_pad, "{:?} y clipped on {mon:?}", kind);
            assert!(
                y <= (mon.bottom - ph - edge_pad).max(mon.top),
                "{:?} y overflow on {mon:?}",
                kind
            );
        }
    }
}

#[test]
fn popup_top_anchored_stays_below_bar_when_fitting() {
    let mon = MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left: -1920,
        top: -200,
        right: 0,
        bottom: 880,
        is_primary: false,
        dpi: 144.0,
    };
    let (x, y, _lw, _lh, _pw, _ph) = UiShell::popup_dims_and_pos(PopupKind::Calendar, &mon, 0, 32);
    let scale = mon.scale();
    let top_gap = ((32 + 6) as f32 * scale).round() as i32;
    assert_eq!(y, mon.top + top_gap);
    assert!(x >= mon.left);
    assert!(x <= mon.right);
}

#[test]
fn control_popup_mixer_renders_sessions_offscreen() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    if let Ok(mut audio) = state.audio.write() {
        audio.sessions = vec![
            AppAudioSession {
                id: "app-spotify".into(),
                pid: 1001,
                name: "Spotify".into(),
                volume: 70,
                is_muted: false,
            },
            AppAudioSession {
                id: "app-chrome".into(),
                pid: 1002,
                name: "Chrome".into(),
                volume: 25,
                is_muted: true,
            },
        ];
    }
    let mut popup = PopupState {
        surface: LayeredSurface::new(&ctx, 344, 540, 96.0).ok(),
        control_tab: ControlTab::Mixer,
        ..Default::default()
    };
    crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

    for id in ["app-spotify", "app-chrome"] {
        assert!(popup.hits.iter().any(|h| matches!(
            &h.action,
            HitAction::Slider(SliderKind::AppSession(sid), _) if sid == id
        )));
        assert!(popup.hits.iter().any(|h| matches!(
            &h.action,
            HitAction::ToggleAppSessionMute(sid) if sid == id
        )));
    }
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::SetControlTab(ControlTab::Controls))));
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::SetControlTab(ControlTab::Mixer))));
}

#[test]
fn notes_popup_renders_offscreen_en_vi_frost_and_liquid_glass() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);

    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let surf = LayeredSurface::new(&ctx, 480, 420, 96.0).expect("notes surface");
            let mut popup = PopupState {
                kind: Some(PopupKind::Notes),
                notes_text: "Ghi chú F7\n- Hỗ trợ Tiếng Việt ă â đ ê ô ơ ư\n- Dòng thứ 3 ".into(),
                notes_ime_comp: "tiếng".into(),
                notes_dirty: true,
                notes_saved_ok: Some(true),
                notes_follow_caret: true,
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::notes::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("notes EndDraw should succeed");
            }
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ClosePopup)),
                "notes popup ({preset}, {lang:?}) should register close hit rect"
            );
        }
    }
    crate::core::theme::apply_preset("frost");
}

#[test]
fn palette_matches_notes_command_in_en_and_vi() {
    let wm = crate::core::state::WmState::default();
    for lang in [Lang::En, Lang::Vi] {
        for q in ["> notes", "> ghi chu"] {
            let entries = crate::core::palette::build_entries(q, &wm, lang);
            assert!(
                entries.iter().any(|e| e.action
                    == crate::core::palette::PaletteAction::OpenPopup(PopupKind::Notes)),
                "palette query `{q}` ({lang:?}) should include OpenPopup(Notes)"
            );
        }
        // Empty command list should contain Quick Notes exactly once.
        let all_cmds = crate::core::palette::build_entries(">", &wm, lang);
        let count = all_cmds
            .iter()
            .filter(|e| {
                e.action == crate::core::palette::PaletteAction::OpenPopup(PopupKind::Notes)
            })
            .count();
        assert_eq!(count, 1, "notes command should not duplicate in {lang:?}");
    }
}
