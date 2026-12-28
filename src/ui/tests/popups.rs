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
        PopupKind::Overview,
        PopupKind::Clipboard,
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
                    assert_eq!(lw, 312.min(max_lw));
                    assert_eq!(lh, 468.min(max_lh));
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
                is_active: true,
            },
            AppAudioSession {
                id: "app-chrome".into(),
                pid: 1002,
                name: "Chrome".into(),
                volume: 25,
                is_muted: true,
                is_active: false,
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

#[test]
fn overview_collects_workspaces_skips_empty_desk_and_computes_grid() {
    use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::ui::popups::overview::{collect_overview_workspaces, compute_grid_layout};

    let wm = WmState {
        monitors: vec![
            WmMonitor {
                id: "m1".into(),
                device_name: "DISPLAY1".into(),
                has_focus: true,
                workspaces: vec![
                    WmWorkspace {
                        name: "0".into(),
                        ..Default::default()
                    },
                    WmWorkspace {
                        name: "1".into(),
                        display_name: Some("Code".into()),
                        has_focus: true,
                        is_displayed: true,
                        layout_mode: "master-stack".into(),
                        windows: vec![WmWindow {
                            id: "101".into(),
                            handle: 101,
                            title: "editor".into(),
                            process_name: "code.exe".into(),
                            has_focus: true,
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            WmMonitor {
                id: "m2".into(),
                device_name: "DISPLAY2".into(),
                workspaces: vec![
                    WmWorkspace {
                        name: "0-2".into(),
                        ..Default::default()
                    },
                    WmWorkspace {
                        name: "2".into(),
                        is_displayed: true,
                        has_notification: true,
                        layout_mode: "monocle".into(),
                        windows: vec![WmWindow {
                            id: "202".into(),
                            handle: 202,
                            title: "chat".into(),
                            process_name: "discord.exe".into(),
                            is_minimized: true,
                            has_notification: true,
                            ..Default::default()
                        }],
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let items = collect_overview_workspaces(&wm);
    assert_eq!(
        items.len(),
        2,
        "empty desk workspaces 0 and 0-2 should be skipped"
    );
    assert_eq!(items[0].name, "1");
    assert_eq!(items[0].label, "Code");
    assert_eq!(items[0].monitor_tag.as_deref(), Some("M1"));
    assert_eq!(items[0].layout_tag, "MST");
    assert_eq!(items[0].windows.len(), 1);
    assert_eq!(items[1].name, "2");
    assert_eq!(items[1].monitor_tag.as_deref(), Some("M2"));
    assert_eq!(items[1].layout_tag, "MON");
    assert!(items[1].has_notification);
    assert!(items[1].windows[0].is_minimized);
    assert!(items[1].windows[0].has_notification);

    assert_eq!(compute_grid_layout(696.0, 1).0, 1);
    assert_eq!(compute_grid_layout(696.0, 2).0, 2);
    assert_eq!(compute_grid_layout(696.0, 4).0, 2);
    assert_eq!(compute_grid_layout(696.0, 5).0, 3);
    assert_eq!(compute_grid_layout(500.0, 6).0, 2);
}

#[test]
fn overview_popup_renders_offscreen_en_vi_frost_and_liquid_glass() {
    use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};

    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);

    // First verify empty state renders cleanly without panicking.
    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            if let Ok(mut wm) = state.wm.write() {
                *wm = WmState::default();
            }
            let surf = LayeredSurface::new(&ctx, 720, 480, 96.0).expect("overview surface");
            let mut popup = PopupState {
                kind: Some(PopupKind::Overview),
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::overview::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("overview empty EndDraw should succeed");
            }
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
        }
    }

    // Now verify populated multi-workspace, multi-monitor overview.
    let rich_wm = WmState {
        monitors: vec![
            WmMonitor {
                id: "m1".into(),
                device_name: "DISPLAY1".into(),
                has_focus: true,
                workspaces: (1..=6)
                    .map(|idx| WmWorkspace {
                        name: idx.to_string(),
                        display_name: (idx == 1).then(|| "Dev".into()),
                        has_focus: idx == 1,
                        is_displayed: idx == 1,
                        has_notification: idx == 3,
                        layout_mode: match idx % 4 {
                            0 => "grid",
                            1 => "bsp",
                            2 => "master-stack",
                            _ => "monocle",
                        }
                        .into(),
                        windows: (0..(idx % 3 + 1))
                            .map(|w| WmWindow {
                                id: format!("{idx}0{w}"),
                                handle: (idx * 100 + w) as isize,
                                pid: 0,
                                title: format!("Window {idx}-{w}"),
                                process_name: if w == 0 {
                                    "code.exe".into()
                                } else {
                                    "firefox.exe".into()
                                },
                                has_focus: idx == 1 && w == 0,
                                is_minimized: idx == 2 && w == 0,
                                has_notification: idx == 3 && w == 0,
                            })
                            .collect(),
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            },
            WmMonitor {
                id: "m2".into(),
                device_name: "DISPLAY2".into(),
                workspaces: vec![WmWorkspace {
                    name: "0-2".into(),
                    ..Default::default()
                }],
                ..Default::default()
            },
        ],
        ..Default::default()
    };
    if let Ok(mut wm) = state.wm.write() {
        *wm = rich_wm;
    }

    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let surf = LayeredSurface::new(&ctx, 720, 480, 96.0).expect("overview surface");
            let mut popup = PopupState {
                kind: Some(PopupKind::Overview),
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::overview::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("overview populated EndDraw should succeed");
            }
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(&h.action, HitAction::FocusWorkspace(n) if n == "1")),
                "overview ({preset}, {lang:?}) should expose FocusWorkspace(1)"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::OverviewWindow { hwnd: 100 })),
                "overview ({preset}, {lang:?}) should expose OverviewWindow(100)"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ClosePopup)),
                "overview ({preset}, {lang:?}) should expose ClosePopup"
            );
        }
    }
    crate::core::theme::apply_preset("frost");
}

#[test]
fn palette_matches_overview_command_and_hotkey_in_en_and_vi() {
    use crate::wm::hotkeys::{effective_keybindings, match_hotkey_with_map, Modifiers};
    use crate::wm::WmCommand;

    let wm = crate::core::state::WmState::default();
    for lang in [Lang::En, Lang::Vi] {
        for q in ["> overview", "> tong quan"] {
            let entries = crate::core::palette::build_entries(q, &wm, lang);
            assert!(
                entries.iter().any(|e| e.action
                    == crate::core::palette::PaletteAction::OpenPopup(PopupKind::Overview)),
                "palette query `{q}` ({lang:?}) should include OpenPopup(Overview)"
            );
        }
        let all_cmds = crate::core::palette::build_entries(">", &wm, lang);
        let count = all_cmds
            .iter()
            .filter(|e| {
                e.action == crate::core::palette::PaletteAction::OpenPopup(PopupKind::Overview)
            })
            .count();
        assert_eq!(
            count, 1,
            "overview command should not duplicate in {lang:?}"
        );
        let items = effective_keybindings(&crate::core::config::WmConfig::default(), lang);
        assert!(
            items.iter().any(|i| i.combo == "Alt+Shift+Tab"),
            "cheatsheet ({lang:?}) should list Alt+Shift+Tab"
        );
    }

    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey_with_map(0x09, alt, false, false, "wt", None),
        None
    );
    assert_eq!(
        match_hotkey_with_map(0x09, alt_shift, false, false, "wt", None),
        Some(WmCommand::OpenOverview)
    );
    assert_eq!(
        WmCommand::parse("open-overview"),
        Some(WmCommand::OpenOverview)
    );
}

#[test]
fn overview_recomputes_rows_when_scrollbar_flips_columns() {
    use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::ui::popups::overview::{
        collect_overview_workspaces, compute_grid_layout, compute_overview_rows,
    };

    // 6 workspaces at width 624px start at 3 cols (2 rows), then narrow to 616px -> 2 cols (3 rows).
    let (base_cols, _) = compute_grid_layout(624.0, 6);
    let (narrow_cols, _) = compute_grid_layout(616.0, 6);
    assert_eq!((base_cols, narrow_cols), (3, 2));

    let wm = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            workspaces: (1..=6)
                .map(|i| WmWorkspace {
                    name: i.to_string(),
                    windows: (0..if i == 1 { 4 } else { 1 })
                        .map(|j| WmWindow {
                            id: format!("w{i}_{j}"),
                            handle: i * 100 + j,
                            title: format!("App {i}-{j}"),
                            process_name: "notepad.exe".into(),
                            ..Default::default()
                        })
                        .collect(),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let items = collect_overview_workspaces(&wm);
    let (rows3, h3) = compute_overview_rows(&items, base_cols);
    let (rows2, h2) = compute_overview_rows(&items, narrow_cols);
    assert_eq!(rows3.len(), 2);
    assert_eq!(rows2.len(), 3);
    assert!(
        h2 > h3,
        "2-col layout ({h2}) must be taller than 3-col layout ({h3})"
    );
    let (rows_zero, h_zero) = compute_overview_rows(&items, 0);
    assert_eq!(rows_zero.len(), items.len());
    assert!(h_zero > h2);
}

#[test]
fn clipboard_popup_filter_format_and_hotkey_wiring() {
    use crate::core::palette::{build_entries, PaletteAction};
    use crate::core::state::{ClipboardEntry, WmState};
    use crate::ui::popups::clipboard::{filtered_clipboard_entries, format_bytes_short};
    use crate::wm::hotkeys::{match_hotkey_with_map, Modifiers};
    use crate::wm::WmCommand;

    let entries = vec![
        ClipboardEntry {
            text: "Hello World".into(),
            pinned: true,
        },
        ClipboardEntry {
            text: "Ghi chú tiếng Việt".into(),
            pinned: false,
        },
        ClipboardEntry {
            text: "cargo test -j 1".into(),
            pinned: false,
        },
    ];
    assert_eq!(filtered_clipboard_entries(&entries, "").len(), 3);
    let filt = filtered_clipboard_entries(&entries, "tiếng việt");
    assert_eq!(filt.len(), 1);
    assert_eq!(filt[0].text, "Ghi chú tiếng Việt");
    assert_eq!(format_bytes_short(42), "42 B");
    assert_eq!(format_bytes_short(2048), "2.0 KB");

    let wm = WmState::default();
    for lang in [Lang::En, Lang::Vi] {
        let res = build_entries("> clipboard", &wm, lang);
        assert!(res
            .iter()
            .any(|e| e.action == PaletteAction::OpenPopup(PopupKind::Clipboard)));
    }
    let vi_alias = build_entries("> bo nho tam", &wm, Lang::Vi);
    assert!(vi_alias
        .iter()
        .any(|e| e.action == PaletteAction::OpenPopup(PopupKind::Clipboard)));

    let alt_shift = Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey_with_map(0x56, alt_shift, false, false, "wt", None),
        Some(WmCommand::OpenClipboard)
    );
    assert_eq!(
        WmCommand::parse("open-clipboard"),
        Some(WmCommand::OpenClipboard)
    );
}

#[test]
fn clipboard_popup_renders_empty_disabled_and_populated_in_en_vi() {
    use crate::core::config::Config;
    use crate::core::state::AppState;
    use crate::core::theme;
    use crate::ui::popups::clipboard;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let mut cfg = Config {
                language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
                clipboard_history: false,
                ..Default::default()
            };
            let state = AppState::new(cfg.clone());

            // Disabled + empty state renders cleanly without row copy hits
            let mut popup = PopupState {
                kind: Some(PopupKind::Clipboard),
                surface: Some(LayeredSurface::new(&ctx, 480, 440, 96.0).expect("surf")),
                ..Default::default()
            };
            clipboard::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClipboardCopy(_))));

            // Enabled + populated state registers copy, pin, delete, and clear hits
            cfg.clipboard_history = true;
            state.update_config(cfg);
            assert!(state.record_clipboard_entry("first snippet".into()));
            assert!(state.record_clipboard_entry("đoạn tiếng Việt\ndòng 2".into()));
            state.toggle_clipboard_pin("first snippet");

            popup.hits.clear();
            clipboard::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClipboardClearAll)));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClipboardCopy(_))));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClipboardPin(_))));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClipboardDelete(_))));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn calendar_popup_daily_notes_renders_en_vi_frost_and_liquid_glass() {
    use crate::ui::popups::calendar::{self, add_calendar_note, CalendarNotes};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");

    let mut notes = CalendarNotes::new();
    add_calendar_note(&mut notes, "2026-12-28", "Standup 09:00");
    add_calendar_note(&mut notes, "2026-12-28", "Kiểm thử Tiếng Việt ă â đ");
    add_calendar_note(&mut notes, "2026-12-15", "Dentist");

    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let surf = LayeredSurface::new(&ctx, 312, 468, 96.0).expect("calendar surface");
            let mut popup = PopupState {
                kind: Some(PopupKind::Calendar),
                cal_year: 2026,
                cal_month: 12,
                cal_selected: (2026, 12, 28),
                cal_notes: notes.clone(),
                cal_note_input: "Ghi chú ".into(),
                cal_note_ime_comp: "mới".into(),
                ..Default::default()
            };
            surf.begin();
            calendar::draw_content(&ctx, &surf, lang, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("calendar EndDraw should succeed");
            }
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::CalSelectDate(2026, 12, 28))),
                "calendar ({preset}, {lang:?}) should expose day selection hit"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::CalAddNote)),
                "calendar ({preset}, {lang:?}) should expose add note hit"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::CalDeleteNote(0))),
                "calendar ({preset}, {lang:?}) should expose delete note hit"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::CalDeleteNote(1))),
                "calendar ({preset}, {lang:?}) should expose second delete note hit"
            );
        }
    }

    // Compact height fallback (< 370px) should render grid cleanly without panicking.
    let compact = LayeredSurface::new(&ctx, 300, 316, 96.0).expect("compact surface");
    let mut popup = PopupState {
        kind: Some(PopupKind::Calendar),
        cal_year: 2026,
        cal_month: 12,
        cal_selected: (2026, 12, 28),
        cal_notes: notes,
        ..Default::default()
    };
    compact.begin();
    calendar::draw_content(&ctx, &compact, Lang::En, &mut popup);
    unsafe {
        compact
            .target
            .EndDraw(None, None)
            .expect("compact calendar EndDraw should succeed");
    }
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::CalSelectDate(2026, 12, 28))));

    crate::core::theme::apply_preset("frost");
}
