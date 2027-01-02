use windows::Win32::Foundation::HWND;

use super::{populated_state, THEME_TEST_LOCK};
use crate::core::i18n::Lang;
use crate::core::state::AppAudioSession;
use crate::surface::{D2DContext, LayeredSurface};
use crate::ui::{
    ControlTab, HitAction, MonitorInfo, PopupKind, PopupState, SliderKind, SystemTab, UiShell,
};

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
        PopupKind::Settings,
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
                notes_text:
                    "Ghi chú F41\n- [ ] Hỗ trợ Tiếng Việt ă â đ ê ô ơ ư\n  - [x] Mục đã xong\n- [ ] "
                        .into(),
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
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(1))),
                "notes popup ({preset}, {lang:?}) should register checklist hit for line 1"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(2))),
                "notes popup ({preset}, {lang:?}) should register checklist hit for indented line 2"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(3))),
                "notes popup ({preset}, {lang:?}) should register checklist hit for active IME line 3"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::NotesCopy)),
                "notes popup ({preset}, {lang:?}) should register Copy button hit rect"
            );
        }
    }

    // Verify scrolled-out checkboxes are clipped and never leak hits outside the editor body.
    crate::core::theme::apply_preset("frost");
    state.set_lang(Lang::En);
    let surf = LayeredSurface::new(&ctx, 480, 420, 96.0).expect("notes scroll surface");
    let many_items: String = (0..40)
        .map(|i| format!("- [ ] Task item {i}"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut scrolled = PopupState {
        kind: Some(PopupKind::Notes),
        notes_text: many_items,
        notes_follow_caret: true,
        ..Default::default()
    };
    surf.begin();
    crate::ui::popups::notes::draw_content(&ctx, &surf, &state, &mut scrolled);
    unsafe {
        surf.target
            .EndDraw(None, None)
            .expect("notes scrolled EndDraw should succeed");
    }
    assert!(scrolled.notes_scroll_y > 0.0);
    assert!(
        !scrolled
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(0))),
        "scrolled-out line 0 checkbox must not register a hit rect"
    );
    assert!(
        scrolled
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(39))),
        "visible last line 39 checkbox should register a hit rect"
    );
    for hit in scrolled
        .hits
        .iter()
        .filter(|h| matches!(h.action, HitAction::ToggleNoteCheck(_)))
    {
        assert!(hit.rect.top >= 50.0 && hit.rect.bottom <= 386.0);
    }

    // Empty notes should not register Copy hit rect.
    let surf_empty = LayeredSurface::new(&ctx, 480, 420, 96.0).expect("notes empty surface");
    let mut empty_popup = PopupState {
        kind: Some(PopupKind::Notes),
        ..Default::default()
    };
    surf_empty.begin();
    crate::ui::popups::notes::draw_content(&ctx, &surf_empty, &state, &mut empty_popup);
    unsafe {
        surf_empty
            .target
            .EndDraw(None, None)
            .expect("notes empty EndDraw should succeed");
    }
    assert!(
        !empty_popup
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::NotesCopy)),
        "empty notes popup should disable Copy button hit"
    );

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
    use crate::core::state::{ClipboardEntry, ClipboardKind, WmState};
    use crate::ui::popups::clipboard::{filtered_clipboard_entries, format_bytes_short};
    use crate::wm::hotkeys::{match_hotkey_with_map, Modifiers};
    use crate::wm::WmCommand;

    let entries = vec![
        ClipboardEntry {
            text: "Hello World".into(),
            pinned: true,
            kind: ClipboardKind::Text,
            image: None,
        },
        ClipboardEntry {
            text: "Ghi chú tiếng Việt".into(),
            pinned: false,
            kind: ClipboardKind::Text,
            image: None,
        },
        ClipboardEntry {
            text: "cargo test -j 1".into(),
            pinned: false,
            kind: ClipboardKind::Text,
            image: None,
        },
    ];
    assert_eq!(filtered_clipboard_entries(&entries, "").len(), 3);
    let filt = filtered_clipboard_entries(&entries, "tiếng việt");
    assert_eq!(filt.len(), 1);
    assert_eq!(filt[0].text, "Ghi chú tiếng Việt");
    assert_eq!(format_bytes_short(42), "42 B");
    assert_eq!(format_bytes_short(2048), "2.0 KB");
    assert_eq!(format_bytes_short(2 * 1024 * 1024), "2.0 MB");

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
            assert!(state.record_clipboard_entry("#38BDF8".into()));
            assert!(state.record_clipboard_entry_kind(
                "C:\\demo\\a.txt\nC:\\demo\\b.png".into(),
                crate::core::state::ClipboardKind::Files,
            ));
            assert!(state.record_clipboard_image(std::sync::Arc::new(
                crate::core::state::ClipboardImage {
                    hash: 0x1122_3344_5566_7788,
                    width: 4,
                    height: 2,
                    png: vec![0x89, b'P', b'N', b'G', 1, 2, 3, 4].into(),
                    thumb_w: 4,
                    thumb_h: 2,
                    thumb_bgra: vec![255u8; 4 * 2 * 4].into(),
                }
            )));
            assert!(state.record_clipboard_entry("đoạn tiếng Việt\ndòng 2".into()));
            state.toggle_clipboard_pin("first snippet");

            popup.hits.clear();
            clipboard::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup.clip_img_bmps.contains_key(&0x1122_3344_5566_7788));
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

    // Keyboard date navigation across month/year boundary renders cleanly in en/vi & both themes
    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let surf = LayeredSurface::new(&ctx, 312, 468, 96.0).expect("calendar nav surface");
            let mut nav_popup = PopupState {
                kind: Some(PopupKind::Calendar),
                cal_year: 2026,
                cal_month: 12,
                cal_selected: (2026, 12, 31),
                ..Default::default()
            };
            assert!(calendar::apply_calendar_nav(
                &mut nav_popup,
                calendar::CalendarKeyNav::ShiftDays(1),
                (2026, 12, 28)
            ));
            assert_eq!(nav_popup.cal_selected, (2027, 1, 1));
            surf.begin();
            calendar::draw_content(&ctx, &surf, lang, &mut nav_popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("calendar nav EndDraw should succeed");
            }
            assert!(nav_popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::CalSelectDate(2027, 1, 1))));
            assert!(nav_popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::CalToday) && h.tooltip.is_some()));
        }
    }

    crate::core::theme::apply_preset("frost");
}

#[test]
fn overview_keyboard_navigation_empty_single_and_multi_workspace_wrap_around() {
    use crate::ui::popups::overview::{
        build_overview_nav_items, clamp_overview_selection, initial_overview_selection,
        step_overview_selection, OverviewNavDir, OverviewTarget, OverviewWindowItem,
        OverviewWorkspaceItem,
    };

    let make_win = |hwnd: isize, focused: bool| OverviewWindowItem {
        hwnd,
        process_name: "app.exe".into(),
        title: format!("Win {hwnd}"),
        has_focus: focused,
        is_minimized: false,
        has_notification: false,
    };
    let make_ws =
        |name: &str, focused: bool, wins: Vec<OverviewWindowItem>| OverviewWorkspaceItem {
            name: name.into(),
            label: name.into(),
            monitor_tag: None,
            layout_tag: "BSP",
            has_focus: focused,
            is_displayed: focused,
            has_notification: false,
            windows: wins,
        };

    // Empty workspaces
    let empty: Vec<OverviewWorkspaceItem> = Vec::new();
    assert_eq!(initial_overview_selection(&empty), None);
    assert_eq!(clamp_overview_selection(Some(0), 0), None);
    for dir in [
        OverviewNavDir::Next,
        OverviewNavDir::Prev,
        OverviewNavDir::Left,
        OverviewNavDir::Right,
        OverviewNavDir::Up,
        OverviewNavDir::Down,
    ] {
        assert_eq!(step_overview_selection(&empty, 1, None, dir), None);
    }

    // Single workspace with 2 windows
    let single = vec![make_ws(
        "1",
        true,
        vec![make_win(10, false), make_win(11, true)],
    )];
    assert_eq!(initial_overview_selection(&single), Some(1));
    assert_eq!(
        step_overview_selection(&single, 1, Some(1), OverviewNavDir::Next),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&single, 1, Some(0), OverviewNavDir::Prev),
        Some(1)
    );
    assert_eq!(
        step_overview_selection(&single, 1, Some(1), OverviewNavDir::Right),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&single, 1, Some(0), OverviewNavDir::Left),
        Some(1)
    );
    assert_eq!(
        step_overview_selection(&single, 1, Some(1), OverviewNavDir::Down),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&single, 1, Some(0), OverviewNavDir::Up),
        Some(1)
    );

    // 2x2 grid: [WS1(101, 102), WS2(201)] / [WS3(empty), WS4(401, 402)]
    let grid = vec![
        make_ws("1", false, vec![make_win(101, false), make_win(102, false)]),
        make_ws("2", true, vec![make_win(201, true)]),
        make_ws("3", false, vec![]),
        make_ws("4", false, vec![make_win(401, false), make_win(402, false)]),
    ];
    let items = build_overview_nav_items(&grid);
    assert_eq!(items.len(), 6);
    assert_eq!(
        items[3].target,
        OverviewTarget::Workspace("3".into()),
        "empty workspace should be selectable as Workspace target"
    );
    assert_eq!(initial_overview_selection(&grid), Some(2));

    // Tab / Shift+Tab linear wrap-around
    assert_eq!(
        step_overview_selection(&grid, 2, Some(5), OverviewNavDir::Next),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, Some(0), OverviewNavDir::Prev),
        Some(5)
    );

    // Down (J) full cycle across 2 columns: 0 -> 1 -> 3 (WS3) -> 2 (WS2) -> 4 -> 5 -> 0
    let expected_down = [0, 1, 3, 2, 4, 5, 0];
    let mut cur = Some(0);
    for &exp in &expected_down[1..] {
        cur = step_overview_selection(&grid, 2, cur, OverviewNavDir::Down);
        assert_eq!(cur, Some(exp));
    }
    // Up (K) is the exact inverse of Down
    for &exp in expected_down[..expected_down.len() - 1].iter().rev() {
        cur = step_overview_selection(&grid, 2, cur, OverviewNavDir::Up);
        assert_eq!(cur, Some(exp));
    }

    // Right (L) / Left (H) across cards preserving clamped row index
    // From WS1 row 1 (idx 1) -> Right -> WS2 row 0 (idx 2, clamped) -> Right -> WS3 (idx 3) -> Right -> WS4 row 0 (idx 4) -> Right -> WS1 row 0 (idx 0)
    assert_eq!(
        step_overview_selection(&grid, 2, Some(1), OverviewNavDir::Right),
        Some(2)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, Some(2), OverviewNavDir::Right),
        Some(3)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, Some(3), OverviewNavDir::Right),
        Some(4)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, Some(4), OverviewNavDir::Right),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, Some(1), OverviewNavDir::Left),
        Some(5)
    );

    // None initialization and out-of-bounds clamp (e.g. after Delete removes last window)
    assert_eq!(
        step_overview_selection(&grid, 2, None, OverviewNavDir::Next),
        Some(0)
    );
    assert_eq!(
        step_overview_selection(&grid, 2, None, OverviewNavDir::Prev),
        Some(5)
    );
    assert_eq!(clamp_overview_selection(Some(9), items.len()), Some(5));
    assert_eq!(clamp_overview_selection(None, items.len()), None);
}

#[test]
fn overview_hover_sync_digit_jump_and_target_actions() {
    use crate::ui::popups::overview::{
        build_overview_nav_items, initial_overview_selection, overview_digit_workspace,
        overview_selection_for_hit, OverviewTarget, OverviewWindowItem, OverviewWorkspaceItem,
    };

    let workspaces = vec![
        OverviewWorkspaceItem {
            name: "1".into(),
            label: "1".into(),
            monitor_tag: None,
            layout_tag: "BSP",
            has_focus: false,
            is_displayed: true,
            has_notification: false,
            windows: vec![OverviewWindowItem {
                hwnd: 501,
                process_name: "code.exe".into(),
                title: "VS Code".into(),
                has_focus: false,
                is_minimized: false,
                has_notification: false,
            }],
        },
        OverviewWorkspaceItem {
            name: "2".into(),
            label: "2".into(),
            monitor_tag: None,
            layout_tag: "BSP",
            has_focus: true,
            is_displayed: true,
            has_notification: false,
            windows: vec![],
        },
    ];

    // Focused empty workspace becomes default selection when no window has focus
    assert_eq!(initial_overview_selection(&workspaces), Some(1));
    let items = build_overview_nav_items(&workspaces);
    assert!(matches!(
        items[0].target,
        OverviewTarget::Window { hwnd: 501, .. }
    ));
    assert!(matches!(items[1].target, OverviewTarget::Workspace(ref n) if n == "2"));

    // Hover sync maps window rows and empty workspace cards, ignores non-empty headers & close btn
    assert_eq!(
        overview_selection_for_hit(&workspaces, &HitAction::OverviewWindow { hwnd: 501 }),
        Some(0)
    );
    assert_eq!(
        overview_selection_for_hit(&workspaces, &HitAction::FocusWorkspace("2".into())),
        Some(1)
    );
    assert_eq!(
        overview_selection_for_hit(&workspaces, &HitAction::FocusWorkspace("1".into())),
        None
    );
    assert_eq!(
        overview_selection_for_hit(&workspaces, &HitAction::ClosePopup),
        None
    );

    // Quick-jump digits 1..=9 work and 0 (desk) / >=10 are rejected
    assert_eq!(overview_digit_workspace(0), None);
    for d in 1..=9 {
        assert_eq!(overview_digit_workspace(d), Some(d.to_string()));
    }
    assert_eq!(overview_digit_workspace(10), None);
}

#[test]
fn overview_popup_keyboard_selection_renders_and_auto_scrolls_in_en_vi() {
    use crate::core::config::Config;
    use crate::core::state::{AppState, WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::core::theme;
    use crate::ui::popups::overview;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    // 8 workspaces so grid overflows 480px height and requires vertical scrolling
    let mut workspaces = Vec::new();
    for i in 1..=8 {
        let windows = if i == 2 {
            vec![]
        } else {
            (0..3)
                .map(|j| WmWindow {
                    id: format!("w{i}_{j}"),
                    handle: i * 100 + j,
                    title: format!("App {i}-{j}"),
                    process_name: "notepad.exe".into(),
                    has_focus: i == 8 && j == 2,
                    is_minimized: j == 1,
                    has_notification: j == 2,
                    ..Default::default()
                })
                .collect()
        };
        workspaces.push(WmWorkspace {
            name: i.to_string(),
            has_focus: i == 8,
            is_displayed: i == 8,
            windows,
            ..Default::default()
        });
    }
    let wm = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            workspaces,
            ..Default::default()
        }],
        ..Default::default()
    };

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let cfg = Config {
                language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
                ..Default::default()
            };
            let state = AppState::new(cfg);
            if let Ok(mut g) = state.wm.write() {
                *g = wm.clone();
            }

            let items = overview::collect_overview_workspaces(&wm);
            let nav_items = overview::build_overview_nav_items(&items);
            let init_sel = overview::initial_overview_selection(&items);
            assert_eq!(init_sel, Some(nav_items.len() - 1));

            // Render with last window selected + follow_selected => auto-scrolls down cleanly
            let mut popup = PopupState {
                kind: Some(PopupKind::Overview),
                surface: Some(LayeredSurface::new(&ctx, 720, 480, 96.0).expect("surf")),
                overview_selected: init_sel,
                overview_follow_selected: true,
                ..Default::default()
            };
            overview::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(
                popup.overview_cols >= 2,
                "overview ({preset}, {lang:?}) should record active grid columns"
            );
            assert!(
                popup.overview_max_scroll_y > 0.0 && popup.overview_scroll_y > 0.0,
                "overview ({preset}, {lang:?}) should auto-scroll to selected bottom item"
            );
            assert!(!popup.overview_follow_selected);

            // Render with empty workspace (WS 2, nav idx 3) selected + follow_selected => scrolls back up
            popup.hits.clear();
            popup.overview_selected = Some(3);
            popup.overview_follow_selected = true;
            overview::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(popup.overview_scroll_y, 0.0);
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(&h.action, HitAction::FocusWorkspace(n) if n == "2")),
                "overview ({preset}, {lang:?}) should expose FocusWorkspace hit for empty workspace"
            );
        }
    }

    // Default state has clean cleared overview navigation fields
    let fresh = PopupState::default();
    assert_eq!(fresh.overview_selected, None);
    assert_eq!(fresh.overview_cols, 1);
    assert!(!fresh.overview_follow_selected);

    crate::core::theme::apply_preset("frost");
}

#[test]
fn system_popup_storage_renders_en_vi_frost_and_liquid_glass() {
    use crate::core::i18n::format_storage_header;
    use crate::core::state::DiskInfo;
    use crate::ui::popups::system::{disk_severity, DiskSeverity};

    assert_eq!(disk_severity(0), DiskSeverity::Normal);
    assert_eq!(disk_severity(79), DiskSeverity::Normal);
    assert_eq!(disk_severity(80), DiskSeverity::Warn);
    assert_eq!(disk_severity(91), DiskSeverity::Warn);
    assert_eq!(disk_severity(92), DiskSeverity::Danger);
    assert_eq!(disk_severity(100), DiskSeverity::Danger);

    assert_eq!(format_storage_header(Lang::En, 2), "STORAGE (2)");
    assert_eq!(format_storage_header(Lang::Vi, 2), "Ổ ĐĨA (2)");

    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    const GIB: u64 = 1024 * 1024 * 1024;
    const TIB: u64 = 1024 * 1024 * 1024 * 1024;
    let sample_disks = vec![
        DiskInfo {
            mount: "C:\\".into(),
            used_bytes: 182 * GIB,
            total_bytes: 476 * GIB,
        },
        DiskInfo {
            mount: "D:\\".into(),
            used_bytes: 850 * GIB,
            total_bytes: 1000 * GIB,
        },
        DiskInfo {
            mount: "E:\\".into(),
            used_bytes: 19 * TIB / 10,
            total_bytes: 2 * TIB,
        },
        DiskInfo {
            mount: "F:\\".into(),
            used_bytes: 40 * GIB,
            total_bytes: 256 * GIB,
        },
    ];

    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);

            // Default tab (CPU & RAM) renders cleanly without exposing disk scroll rect
            let mut popup_empty = PopupState {
                kind: Some(PopupKind::System),
                surface: LayeredSurface::new(&ctx, 420, 460, 96.0).ok(),
                ..Default::default()
            };
            crate::ui::popups::system::render(
                &ctx,
                HWND::default(),
                &state,
                &mut popup_empty,
                0,
                0,
            );
            assert!(popup_empty
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
            assert!(popup_empty
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::SetSystemTab(SystemTab::Storage))));
            assert!(popup_empty.sys_disk_rect.is_none());
            let perf_max_scroll = popup_empty.sys_max_scroll_y;

            // Storage tab keeps open-windows scroll range identical and scrolls disks internally
            if let Ok(mut sys) = state.sysinfo.write() {
                sys.disks = sample_disks.clone();
            }
            let mut popup_disks = PopupState {
                kind: Some(PopupKind::System),
                sys_tab: SystemTab::Storage,
                surface: LayeredSurface::new(&ctx, 420, 460, 96.0).ok(),
                ..Default::default()
            };
            crate::ui::popups::system::render(
                &ctx,
                HWND::default(),
                &state,
                &mut popup_disks,
                0,
                0,
            );
            assert!(
                (popup_disks.sys_max_scroll_y - perf_max_scroll).abs() < 0.01,
                "system popup ({preset}, {lang:?}) should keep open-windows scroll range fixed across tabs"
            );
            assert!(popup_disks.sys_disk_rect.is_some());
            assert!(popup_disks
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));

            // Scrolled view exposes window focus & close hit rects cleanly
            popup_disks.hits.clear();
            popup_disks.sys_scroll_y = popup_disks.sys_max_scroll_y;
            crate::ui::popups::system::render(
                &ctx,
                HWND::default(),
                &state,
                &mut popup_disks,
                0,
                0,
            );
            assert!(popup_disks
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::FocusWindow(_))));
            assert!(popup_disks
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::CloseWindow(_))));
        }
    }
    crate::core::theme::apply_preset("frost");
}

#[test]
fn cheatsheet_filter_matches_combo_label_category_custom_and_multi_term() {
    use crate::core::config::WmConfig;
    use crate::ui::popups::cheatsheet::filter_cheatsheet_items;
    use crate::wm::hotkeys::effective_keybindings;

    let mut wm_cfg = WmConfig::default();
    wm_cfg
        .keybindings
        .insert("alt+shift+k".into(), "swap-monitors".into());

    let items_en = effective_keybindings(&wm_cfg, Lang::En);
    assert_eq!(filter_cheatsheet_items(&items_en, "").len(), items_en.len());
    assert_eq!(
        filter_cheatsheet_items(&items_en, "   \t  ").len(),
        items_en.len()
    );

    let alt_hits = filter_cheatsheet_items(&items_en, "ALT+/");
    assert_eq!(alt_hits.len(), 1);
    assert_eq!(alt_hits[0].combo, "Alt+/");

    let custom_hits = filter_cheatsheet_items(&items_en, "swap-monitors");
    assert_eq!(custom_hits.len(), 1);
    assert_eq!(custom_hits[0].combo, "Alt+Shift+K");

    let multi_en = filter_cheatsheet_items(&items_en, "alt+shift overview");
    assert_eq!(multi_en.len(), 1);
    assert_eq!(multi_en[0].combo, "Alt+Shift+Tab");

    let cat_en = filter_cheatsheet_items(&items_en, "navigation");
    assert!(!cat_en.is_empty());
    assert!(cat_en.iter().all(|i| i.category == "Navigation"));

    assert!(filter_cheatsheet_items(&items_en, "zzz_no_such_shortcut").is_empty());

    let items_vi = effective_keybindings(&wm_cfg, Lang::Vi);
    let vi_desc = filter_cheatsheet_items(&items_vi, "bảng phím tắt");
    assert_eq!(vi_desc.len(), 1);
    assert_eq!(vi_desc[0].combo, "Alt+/");

    let vi_multi = filter_cheatsheet_items(&items_vi, "điều hướng trái");
    assert!(!vi_multi.is_empty());
    assert!(vi_multi
        .iter()
        .all(|i| i.category == "Điều hướng" && i.label.to_lowercase().contains("trái")));
}

#[test]
fn cheatsheet_popup_live_search_renders_en_vi_frost_and_liquid_glass_and_clears_state() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);

    // Verify clear_cheatsheet_filter resets query, IME, surrogate, and scroll state.
    let mut dirty = PopupState {
        cheatsheet_query: "alt+shift".into(),
        cheatsheet_ime_comp: "tiếng".into(),
        cheatsheet_high_surrogate: Some(0xD83D),
        cheatsheet_scroll_y: 48.0,
        cheatsheet_max_scroll_y: 120.0,
        ..Default::default()
    };
    dirty.clear_cheatsheet_filter();
    assert!(dirty.cheatsheet_query.is_empty());
    assert!(dirty.cheatsheet_ime_comp.is_empty());
    assert_eq!(dirty.cheatsheet_high_surrogate, None);
    assert_eq!(dirty.cheatsheet_scroll_y, 0.0);
    assert_eq!(dirty.cheatsheet_max_scroll_y, 0.0);

    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let surf = LayeredSurface::new(&ctx, 680, 480, 96.0).expect("cheatsheet surface");

            // 1. Unfiltered (empty query)
            let mut popup_all = PopupState {
                kind: Some(PopupKind::Cheatsheet),
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::cheatsheet::draw_content(&ctx, &surf, &state, &mut popup_all);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("cheatsheet unfiltered EndDraw should succeed");
            }
            assert!(popup_all
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));

            // 2. Filtered with active IMM32 Telex composition
            let mut popup_filt = PopupState {
                kind: Some(PopupKind::Cheatsheet),
                cheatsheet_query: if lang == Lang::Vi {
                    "phím ".into()
                } else {
                    "alt+shift ".into()
                },
                cheatsheet_ime_comp: if lang == Lang::Vi {
                    "tắt".into()
                } else {
                    "v".into()
                },
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::cheatsheet::draw_content(&ctx, &surf, &state, &mut popup_filt);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("cheatsheet filtered EndDraw should succeed");
            }
            assert!(popup_filt.cheatsheet_max_scroll_y <= popup_all.cheatsheet_max_scroll_y);
            assert!(popup_filt
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));

            // 3. No matching shortcuts
            let mut popup_empty = PopupState {
                kind: Some(PopupKind::Cheatsheet),
                cheatsheet_query: "zzz_nonexistent_keybind".into(),
                cheatsheet_scroll_y: 40.0,
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::cheatsheet::draw_content(&ctx, &surf, &state, &mut popup_empty);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("cheatsheet empty EndDraw should succeed");
            }
            assert_eq!(popup_empty.cheatsheet_max_scroll_y, 0.0);
            assert_eq!(popup_empty.cheatsheet_scroll_y, 0.0);
            assert!(popup_empty
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
        }
    }

    crate::core::theme::apply_preset("frost");
}

#[test]
fn overview_live_filter_matches_title_process_workspace_monitor_vietnamese_and_preserves_desk_guard(
) {
    use crate::ui::popups::overview::{
        build_overview_nav_items, filter_overview_workspaces, initial_overview_selection,
        step_overview_selection, OverviewNavDir, OverviewTarget, OverviewWindowItem,
        OverviewWorkspaceItem,
    };

    let make_win = |hwnd: isize, proc_name: &str, title: &str, focused: bool| OverviewWindowItem {
        hwnd,
        process_name: proc_name.into(),
        title: title.into(),
        has_focus: focused,
        is_minimized: false,
        has_notification: false,
    };

    let workspaces = vec![
        OverviewWorkspaceItem {
            name: "0".into(),
            label: "Desk".into(),
            monitor_tag: Some("M1".into()),
            layout_tag: "BSP",
            has_focus: false,
            is_displayed: false,
            has_notification: false,
            windows: vec![],
        },
        OverviewWorkspaceItem {
            name: "1".into(),
            label: "Dev".into(),
            monitor_tag: Some("M1".into()),
            layout_tag: "BSP",
            has_focus: true,
            is_displayed: true,
            has_notification: false,
            windows: vec![
                make_win(101, "code.exe", "frostbar — main.rs", true),
                make_win(102, "wt.exe", "PowerShell Terminal", false),
            ],
        },
        OverviewWorkspaceItem {
            name: "2".into(),
            label: "Công việc".into(),
            monitor_tag: Some("M2".into()),
            layout_tag: "MST",
            has_focus: false,
            is_displayed: true,
            has_notification: false,
            windows: vec![
                make_win(201, "chrome.exe", "Báo cáo tuần — Docs", false),
                make_win(202, "notepad.exe", "Ghi chú nhanh", false),
            ],
        },
        OverviewWorkspaceItem {
            name: "3".into(),
            label: "Notes".into(),
            monitor_tag: Some("M2".into()),
            layout_tag: "GRD",
            has_focus: false,
            is_displayed: false,
            has_notification: false,
            windows: vec![],
        },
    ];

    // Empty / whitespace query preserves all non-desk workspaces and enforces 0 Desk guard.
    let all = filter_overview_workspaces(&workspaces, "   ");
    assert_eq!(all.len(), 3);
    assert!(all.iter().all(|ws| ws.name != "0"));

    // Match by window title narrows to matching window only.
    let by_title = filter_overview_workspaces(&workspaces, "POWERSHELL");
    assert_eq!(by_title.len(), 1);
    assert_eq!(by_title[0].name, "1");
    assert_eq!(by_title[0].windows.len(), 1);
    assert_eq!(by_title[0].windows[0].hwnd, 102);

    // Match by process name narrows to matching window only.
    let by_proc = filter_overview_workspaces(&workspaces, "code.exe");
    assert_eq!(by_proc.len(), 1);
    assert_eq!(by_proc[0].windows.len(), 1);
    assert_eq!(by_proc[0].windows[0].hwnd, 101);

    // Match by workspace label (including Vietnamese) keeps ALL windows of that workspace.
    let by_ws_vi = filter_overview_workspaces(&workspaces, "công việc");
    assert_eq!(by_ws_vi.len(), 1);
    assert_eq!(by_ws_vi[0].name, "2");
    assert_eq!(by_ws_vi[0].windows.len(), 2);

    // Empty workspace matched by label stays visible.
    let by_empty_ws = filter_overview_workspaces(&workspaces, "notes");
    assert_eq!(by_empty_ws.len(), 1);
    assert_eq!(by_empty_ws[0].name, "3");
    assert!(by_empty_ws[0].windows.is_empty());

    // Match by monitor tag keeps all workspaces on that monitor with all their windows.
    let by_mon = filter_overview_workspaces(&workspaces, "m2");
    assert_eq!(by_mon.len(), 2);
    assert_eq!(by_mon[0].windows.len(), 2);

    // Cross-field multi-term (monitor + Vietnamese window title).
    let multi = filter_overview_workspaces(&workspaces, "m2 báo cáo");
    assert_eq!(multi.len(), 1);
    assert_eq!(multi[0].windows.len(), 1);
    assert_eq!(multi[0].windows[0].hwnd, 201);

    // Navigation over filtered results selects and steps cleanly.
    let filtered_two = filter_overview_workspaces(&workspaces, "m1");
    let nav = build_overview_nav_items(&filtered_two);
    assert_eq!(nav.len(), 2);
    let init = initial_overview_selection(&filtered_two);
    assert_eq!(init, Some(0));
    let next = step_overview_selection(&filtered_two, 1, init, OverviewNavDir::Down);
    assert_eq!(next, Some(1));
    assert_eq!(
        nav[1].target,
        OverviewTarget::Window {
            ws_name: "1".into(),
            hwnd: 102
        }
    );

    // Unmatched query returns empty list.
    assert!(filter_overview_workspaces(&workspaces, "zzz_no_match").is_empty());
    // Querying "desk" or "0" still never revives empty 0 Desk workspace.
    assert!(filter_overview_workspaces(&workspaces, "desk").is_empty());
}

#[test]
fn overview_key_resolution_preserves_f39_nav_and_handles_search_mode_and_esc() {
    use crate::ui::popups::overview::{resolve_overview_key, OverviewKeyAction, OverviewNavDir};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NUMPAD3, VK_RETURN, VK_RIGHT, VK_SPACE,
        VK_TAB, VK_UP,
    };

    // Normal mode (no filter): F39 keys stay intact, Ctrl+F enters search, Esc closes.
    assert_eq!(
        resolve_overview_key(VK_ESCAPE.0, false, false, false, false, false),
        Some(OverviewKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_overview_key(b'F' as u16, true, false, false, false, false),
        Some(OverviewKeyAction::EnterSearch)
    );
    assert_eq!(
        resolve_overview_key(b'H' as u16, false, false, false, false, false),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Left))
    );
    assert_eq!(
        resolve_overview_key(b'J' as u16, false, false, false, false, false),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Down))
    );
    assert_eq!(
        resolve_overview_key(b'K' as u16, false, false, false, false, false),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Up))
    );
    assert_eq!(
        resolve_overview_key(b'L' as u16, false, false, false, false, false),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Right))
    );
    assert_eq!(
        resolve_overview_key(VK_SPACE.0, false, false, false, false, false),
        Some(OverviewKeyAction::ActivateSelected)
    );
    assert_eq!(
        resolve_overview_key(VK_DELETE.0, false, false, false, false, false),
        Some(OverviewKeyAction::CloseSelected)
    );
    assert_eq!(
        resolve_overview_key(b'4' as u16, false, false, false, false, false),
        Some(OverviewKeyAction::JumpDigit(4))
    );
    assert_eq!(
        resolve_overview_key(VK_NUMPAD3.0, false, false, false, false, false),
        Some(OverviewKeyAction::JumpDigit(3))
    );
    assert_eq!(
        resolve_overview_key(b'0' as u16, false, false, false, false, false),
        None,
        "digit 0 must never jump to 0 Desk"
    );

    // Search mode: HJKL, Space, digits, Delete are NOT hijacked; Arrows/Tab/Enter/Back/Ctrl+Back/Ctrl+V work.
    for vk in [
        b'H' as u16,
        b'J' as u16,
        b'K' as u16,
        b'L' as u16,
        VK_SPACE.0,
        b'1' as u16,
        VK_DELETE.0,
    ] {
        assert_eq!(
            resolve_overview_key(vk, false, false, false, true, false),
            None,
            "search mode should not hijack typing key {vk}"
        );
    }
    assert_eq!(
        resolve_overview_key(VK_UP.0, false, false, false, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Up))
    );
    assert_eq!(
        resolve_overview_key(VK_DOWN.0, false, false, false, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Down))
    );
    assert_eq!(
        resolve_overview_key(VK_LEFT.0, false, false, false, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Left))
    );
    assert_eq!(
        resolve_overview_key(VK_RIGHT.0, false, false, false, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Right))
    );
    assert_eq!(
        resolve_overview_key(VK_TAB.0, false, false, false, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Next))
    );
    assert_eq!(
        resolve_overview_key(VK_TAB.0, false, false, true, true, true),
        Some(OverviewKeyAction::Navigate(OverviewNavDir::Prev))
    );
    assert_eq!(
        resolve_overview_key(VK_RETURN.0, false, false, false, true, true),
        Some(OverviewKeyAction::ActivateSelected)
    );
    assert_eq!(
        resolve_overview_key(VK_BACK.0, false, false, false, true, true),
        Some(OverviewKeyAction::Backspace)
    );
    assert_eq!(
        resolve_overview_key(VK_BACK.0, true, false, false, true, true),
        Some(OverviewKeyAction::ClearQuery)
    );
    assert_eq!(
        resolve_overview_key(b'V' as u16, true, false, false, true, false),
        Some(OverviewKeyAction::PasteQuery)
    );
    // First Esc exits & clears when searching or when query exists even if blurred.
    assert_eq!(
        resolve_overview_key(VK_ESCAPE.0, false, false, false, true, false),
        Some(OverviewKeyAction::ExitAndClearFilter)
    );
    assert_eq!(
        resolve_overview_key(VK_ESCAPE.0, false, false, false, false, true),
        Some(OverviewKeyAction::ExitAndClearFilter)
    );
    // Alt combos are ignored.
    assert_eq!(
        resolve_overview_key(b'F' as u16, true, true, false, false, false),
        None
    );
}

#[test]
fn overview_popup_live_filter_renders_en_vi_frost_and_liquid_glass_and_clears_state() {
    use crate::core::config::Config;
    use crate::core::state::{AppState, WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::core::theme;
    use crate::ui::popups::overview;

    let mut dirty = PopupState {
        overview_query: "code".into(),
        overview_ime_comp: "việt".into(),
        overview_high_surrogate: Some(0xD83D),
        overview_search_active: true,
        overview_scroll_y: 42.0,
        overview_max_scroll_y: 120.0,
        ..Default::default()
    };
    dirty.clear_overview_filter();
    assert!(dirty.overview_query.is_empty());
    assert!(dirty.overview_ime_comp.is_empty());
    assert_eq!(dirty.overview_high_surrogate, None);
    assert!(!dirty.overview_search_active);
    assert_eq!(dirty.overview_scroll_y, 0.0);
    assert_eq!(dirty.overview_max_scroll_y, 0.0);

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    let wm = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            workspaces: vec![
                WmWorkspace {
                    name: "1".into(),
                    display_name: Some("Dev".into()),
                    has_focus: true,
                    is_displayed: true,
                    windows: vec![
                        WmWindow {
                            id: "w1".into(),
                            handle: 1001,
                            title: "VS Code — main.rs".into(),
                            process_name: "code.exe".into(),
                            has_focus: true,
                            ..Default::default()
                        },
                        WmWindow {
                            id: "w2".into(),
                            handle: 1002,
                            title: "Tài liệu dự án".into(),
                            process_name: "chrome.exe".into(),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                WmWorkspace {
                    name: "2".into(),
                    has_focus: false,
                    is_displayed: false,
                    windows: vec![WmWindow {
                        id: "w3".into(),
                        handle: 2001,
                        title: "Spotify".into(),
                        process_name: "spotify.exe".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    };

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let cfg = Config {
                language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
                ..Default::default()
            };
            let state = AppState::new(cfg);
            if let Ok(mut g) = state.wm.write() {
                *g = wm.clone();
            }

            // 1. Active filter with IMM32 Telex composition narrows hits to matching window only.
            let mut popup_filt = PopupState {
                kind: Some(PopupKind::Overview),
                surface: Some(LayeredSurface::new(&ctx, 720, 480, 96.0).expect("surf")),
                overview_search_active: true,
                overview_query: if lang == Lang::Vi {
                    "tài ".into()
                } else {
                    "co".into()
                },
                overview_ime_comp: if lang == Lang::Vi {
                    "liệu".into()
                } else {
                    "de".into()
                },
                overview_selected: Some(0),
                ..Default::default()
            };
            overview::render(&ctx, HWND::default(), &state, &mut popup_filt, 0, 0);
            let expected_hwnd = if lang == Lang::Vi { 1002 } else { 1001 };
            assert!(popup_filt
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::OverviewFocusSearch)));
            assert!(popup_filt.hits.iter().any(
                |h| matches!(h.action, HitAction::OverviewWindow { hwnd } if hwnd == expected_hwnd)
            ));
            assert!(!popup_filt
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::OverviewWindow { hwnd: 2001 })));

            // 2. No matching results renders cleanly, clears selection, preserves search & close hits.
            let mut popup_empty = PopupState {
                kind: Some(PopupKind::Overview),
                surface: Some(LayeredSurface::new(&ctx, 720, 480, 96.0).expect("surf")),
                overview_search_active: true,
                overview_query: "zzz_nonexistent_window".into(),
                overview_selected: Some(0),
                overview_scroll_y: 20.0,
                ..Default::default()
            };
            overview::render(&ctx, HWND::default(), &state, &mut popup_empty, 0, 0);
            assert_eq!(popup_empty.overview_selected, None);
            assert_eq!(popup_empty.overview_scroll_y, 0.0);
            assert_eq!(popup_empty.overview_max_scroll_y, 0.0);
            assert!(popup_empty
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::OverviewFocusSearch)));
            assert!(popup_empty
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
        }
    }

    crate::core::theme::apply_preset("frost");
}

#[test]
fn mixer_step_session_volume_and_wheel_mutation() {
    use crate::core::state::AudioState;
    use crate::ui::popups::control::{apply_session_wheel, step_session_volume};

    assert_eq!(step_session_volume(50, 120), 55);
    assert_eq!(step_session_volume(50, -120), 45);
    assert_eq!(step_session_volume(50, 30), 55);
    assert_eq!(step_session_volume(50, -30), 45);
    assert_eq!(step_session_volume(50, 0), 50);
    assert_eq!(step_session_volume(98, 120), 100);
    assert_eq!(step_session_volume(100, 120), 100);
    assert_eq!(step_session_volume(3, -120), 0);
    assert_eq!(step_session_volume(0, -120), 0);
    assert_eq!(step_session_volume(120, 0), 100);

    let mut audio = AudioState {
        sessions: vec![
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
            AppAudioSession {
                id: "app-max-muted".into(),
                pid: 1003,
                name: "Discord".into(),
                volume: 100,
                is_muted: true,
                is_active: true,
            },
        ],
        ..Default::default()
    };

    // Zero delta and unknown session ID are no-ops.
    assert_eq!(apply_session_wheel(&mut audio, "app-spotify", 0), None);
    assert_eq!(apply_session_wheel(&mut audio, "missing", 120), None);

    // Normal unmuted +/- 5%.
    assert_eq!(
        apply_session_wheel(&mut audio, "app-spotify", 120),
        Some((75, true, false))
    );
    assert_eq!(audio.sessions[0].volume, 75);
    assert!(!audio.sessions[0].is_muted);
    assert_eq!(
        apply_session_wheel(&mut audio, "app-spotify", -120),
        Some((70, true, false))
    );
    assert_eq!(audio.sessions[0].volume, 70);

    // Muted session: scrolling down keeps muted; scrolling up unmutes and raises volume.
    assert_eq!(
        apply_session_wheel(&mut audio, "app-chrome", -120),
        Some((20, true, false))
    );
    assert_eq!(audio.sessions[1].volume, 20);
    assert!(audio.sessions[1].is_muted);
    assert_eq!(
        apply_session_wheel(&mut audio, "app-chrome", 120),
        Some((25, true, true))
    );
    assert_eq!(audio.sessions[1].volume, 25);
    assert!(!audio.sessions[1].is_muted);

    // Muted at 100%: scroll up unmutes without redundant volume change.
    assert_eq!(
        apply_session_wheel(&mut audio, "app-max-muted", 120),
        Some((100, false, true))
    );
    assert!(!audio.sessions[2].is_muted);

    // Already at 100% and unmuted: scroll up reports no change.
    assert_eq!(
        apply_session_wheel(&mut audio, "app-max-muted", 120),
        Some((100, false, false))
    );

    // Already at 0%: scroll down reports no change.
    audio.sessions[0].volume = 0;
    assert_eq!(
        apply_session_wheel(&mut audio, "app-spotify", -120),
        Some((0, false, false))
    );
}

#[test]
fn mixer_wheel_and_middle_click_hits_and_render_en_vi_frost_and_liquid_glass() {
    use crate::core::i18n::strings;
    use crate::core::theme;
    use crate::ui::popups::control::{hit_app_session_for_middle_click, hit_app_session_slider};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        let is_apple = theme::active().liquid_glass;
        let card_bottom = 540.0f32 - if is_apple { 6.0 } else { 14.0 };
        let list_bottom = card_bottom - 22.0;

        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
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
                kind: Some(PopupKind::Control),
                surface: LayeredSurface::new(&ctx, 344, 540, 96.0).ok(),
                control_tab: ControlTab::Mixer,
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

            let expected_tip = strings(lang).mixer_hint;
            for id in ["app-spotify", "app-chrome"] {
                let slider_hit = popup
                    .hits
                    .iter()
                    .find(|h| {
                        matches!(&h.action, HitAction::Slider(SliderKind::AppSession(sid), _) if sid == id)
                    })
                    .expect("slider hit should exist");
                let icon_hit = popup
                    .hits
                    .iter()
                    .find(
                        |h| matches!(&h.action, HitAction::ToggleAppSessionMute(sid) if sid == id),
                    )
                    .expect("mute icon hit should exist");
                let row_hit = popup
                    .hits
                    .iter()
                    .find(|h| matches!(&h.action, HitAction::MixerAppRow(sid) if sid == id))
                    .expect("row hit should exist");

                assert_eq!(slider_hit.tooltip.as_deref(), Some(expected_tip));
                assert_eq!(row_hit.tooltip.as_deref(), Some(expected_tip));
                assert!(slider_hit.rect.bottom <= list_bottom);
                assert!(row_hit.rect.bottom <= list_bottom);

                // Pointer on slider: wheel adjusts session volume, middle-click mutes.
                let sx = (slider_hit.rect.left + slider_hit.rect.right) * 0.5;
                let sy = (slider_hit.rect.top + slider_hit.rect.bottom) * 0.5;
                assert_eq!(hit_app_session_slider(&popup.hits, sx, sy), Some(id));
                assert_eq!(
                    hit_app_session_for_middle_click(&popup.hits, sx, sy),
                    Some(id)
                );

                // Pointer on app title inside row: wheel scrolls list (None), middle-click mutes.
                let tx = row_hit.rect.left + 8.0;
                let ty = row_hit.rect.top + 8.0;
                assert_eq!(hit_app_session_slider(&popup.hits, tx, ty), None);
                assert_eq!(
                    hit_app_session_for_middle_click(&popup.hits, tx, ty),
                    Some(id)
                );

                // Pointer on mute icon: wheel scrolls list (None), middle-click mutes.
                let ix = (icon_hit.rect.left + icon_hit.rect.right) * 0.5;
                let iy = (icon_hit.rect.top + icon_hit.rect.bottom) * 0.5;
                assert_eq!(hit_app_session_slider(&popup.hits, ix, iy), None);
                assert_eq!(
                    hit_app_session_for_middle_click(&popup.hits, ix, iy),
                    Some(id)
                );
            }

            // Pointer over footer hint region hits neither slider nor middle-click mute.
            let fx = 172.0;
            let fy = list_bottom + 10.0;
            assert_eq!(hit_app_session_slider(&popup.hits, fx, fy), None);
            assert_eq!(hit_app_session_for_middle_click(&popup.hits, fx, fy), None);

            // Overflowing session list clips every hit strictly above the footer divider.
            if let Ok(mut audio) = state.audio.write() {
                audio.sessions = (0..12)
                    .map(|i| AppAudioSession {
                        id: format!("app-{i}"),
                        pid: 2000 + i,
                        name: format!("App {i}"),
                        volume: 50,
                        is_muted: false,
                        is_active: true,
                    })
                    .collect();
            }
            popup.hits.clear();
            popup.mixer_scroll_y = 40.0;
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup.mixer_max_scroll_y > 0.0);
            for h in &popup.hits {
                if matches!(
                    h.action,
                    HitAction::MixerAppRow(_)
                        | HitAction::ToggleAppSessionMute(_)
                        | HitAction::Slider(SliderKind::AppSession(_), _)
                ) {
                    assert!(
                        h.rect.bottom <= list_bottom,
                        "mixer hit overflowed into footer on {preset}/{lang:?}: {}",
                        h.rect.bottom
                    );
                }
            }

            // Empty mixer renders cleanly with zero row/slider hits.
            if let Ok(mut audio) = state.audio.write() {
                audio.sessions.clear();
            }
            popup.hits.clear();
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(popup.mixer_scroll_y, 0.0);
            assert_eq!(popup.mixer_max_scroll_y, 0.0);
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::MixerAppRow(_))));
        }
    }

    theme::apply_preset("frost");
}

#[test]
fn wallpapers_grid_navigation_keys_and_auto_scroll() {
    use std::path::PathBuf;

    use crate::services::wallpapers::WallpaperItem;
    use crate::ui::popups::wallpapers::{
        compute_wp_auto_scroll, filter_wallpapers, resolve_wallpaper_key,
        step_wallpaper_grid_selection, wallpaper_selection_for_hit, WpGridDir, WpKeyAction,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_UP,
    };

    // Empty and single-item grids.
    assert_eq!(
        step_wallpaper_grid_selection(None, 0, 3, WpGridDir::Right),
        None
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 0, 3, WpGridDir::Down),
        None
    );
    for dir in [
        WpGridDir::Left,
        WpGridDir::Right,
        WpGridDir::Up,
        WpGridDir::Down,
        WpGridDir::Home,
        WpGridDir::End,
    ] {
        assert_eq!(step_wallpaper_grid_selection(Some(0), 1, 3, dir), Some(0));
    }

    // Initial selection when cur == None.
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::Right),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::Down),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::Home),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::Left),
        Some(4)
    );
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::Up),
        Some(4)
    );
    assert_eq!(
        step_wallpaper_grid_selection(None, 5, 3, WpGridDir::End),
        Some(4)
    );

    // Single row with 2 items in a 3-col grid.
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 2, 3, WpGridDir::Up),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(1), 2, 3, WpGridDir::Down),
        Some(1)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 2, 3, WpGridDir::Left),
        Some(1)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(1), 2, 3, WpGridDir::Right),
        Some(0)
    );

    // 2 rows with incomplete last row: [0, 1, 2], [3, 4].
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 5, 3, WpGridDir::Down),
        Some(3)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(3), 5, 3, WpGridDir::Down),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(2), 5, 3, WpGridDir::Down),
        Some(4)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 5, 3, WpGridDir::Up),
        Some(3)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(1), 5, 3, WpGridDir::Up),
        Some(4)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(2), 5, 3, WpGridDir::Up),
        Some(4)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(4), 5, 3, WpGridDir::Up),
        Some(1)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(99), 5, 3, WpGridDir::Home),
        Some(0)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 5, 3, WpGridDir::End),
        Some(4)
    );

    // 3 rows with incomplete last row: [0,1,2], [3,4,5], [6,7].
    assert_eq!(
        step_wallpaper_grid_selection(Some(2), 8, 3, WpGridDir::Up),
        Some(5)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(5), 8, 3, WpGridDir::Down),
        Some(7)
    );

    // Zero-cols guard must not panic.
    assert_eq!(
        step_wallpaper_grid_selection(Some(1), 4, 0, WpGridDir::Down),
        Some(2)
    );
    assert_eq!(
        step_wallpaper_grid_selection(Some(0), 4, 0, WpGridDir::Up),
        Some(3)
    );

    // Auto-scroll math: card_h = 140, gap = 8 -> stride = 148, view_h = 300, max = 500.
    assert_eq!(
        compute_wp_auto_scroll(0, 3, 140.0, 8.0, 300.0, 0.0, 0.0),
        0.0
    );
    assert_eq!(
        compute_wp_auto_scroll(3, 3, 140.0, 8.0, 300.0, 0.0, 500.0),
        0.0
    );
    // Row 2: top=296, bottom=436 -> scroll down to 436 - 300 = 136.
    assert_eq!(
        compute_wp_auto_scroll(6, 3, 140.0, 8.0, 300.0, 0.0, 500.0),
        136.0
    );
    // Row 0 while scrolled at 200 -> scroll up to 0.
    assert_eq!(
        compute_wp_auto_scroll(1, 3, 140.0, 8.0, 300.0, 200.0, 500.0),
        0.0
    );
    // Clamps to max_scroll_y.
    assert_eq!(
        compute_wp_auto_scroll(15, 3, 140.0, 8.0, 300.0, 0.0, 400.0),
        400.0
    );

    // Key resolution: 2-step Esc, Ctrl+F, arrows, search mode editing, alt guard.
    assert_eq!(
        resolve_wallpaper_key(VK_ESCAPE.0, false, false, false, false, false),
        Some(WpKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_ESCAPE.0, false, false, false, true, false),
        Some(WpKeyAction::ExitAndClearSearch)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_ESCAPE.0, false, false, false, false, true),
        Some(WpKeyAction::ExitAndClearSearch)
    );
    assert_eq!(
        resolve_wallpaper_key(b'F' as u16, true, false, false, false, false),
        Some(WpKeyAction::FocusSearch)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_RIGHT.0, false, true, false, false, false),
        None
    );
    assert_eq!(
        resolve_wallpaper_key(VK_HOME.0, false, false, false, false, false),
        Some(WpKeyAction::Navigate(WpGridDir::Home))
    );
    assert_eq!(
        resolve_wallpaper_key(VK_END.0, false, false, false, false, false),
        Some(WpKeyAction::Navigate(WpGridDir::End))
    );
    assert_eq!(
        resolve_wallpaper_key(VK_RETURN.0, false, false, false, false, false),
        Some(WpKeyAction::ApplySelected)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_DOWN.0, false, false, false, true, true),
        Some(WpKeyAction::Navigate(WpGridDir::Down))
    );
    assert_eq!(
        resolve_wallpaper_key(VK_BACK.0, false, false, false, true, true),
        Some(WpKeyAction::Backspace)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_BACK.0, true, false, false, true, true),
        Some(WpKeyAction::ClearQuery)
    );
    assert_eq!(
        resolve_wallpaper_key(b'V' as u16, true, false, false, true, false),
        Some(WpKeyAction::PasteQuery)
    );
    assert_eq!(
        resolve_wallpaper_key(VK_LEFT.0, false, false, false, false, false),
        Some(WpKeyAction::Navigate(WpGridDir::Left))
    );
    assert_eq!(
        resolve_wallpaper_key(VK_UP.0, false, false, false, false, false),
        Some(WpKeyAction::Navigate(WpGridDir::Up))
    );

    // Filtering + hover hit index sync + state cleanup.
    let items = vec![
        WallpaperItem {
            rel: "nature/forest.png".into(),
            folder: "nature".into(),
            name: "forest.png".into(),
            ext: "png".into(),
            full_path: PathBuf::from("C:/wp/nature/forest.png"),
            cache_key: 101,
        },
        WallpaperItem {
            rel: "city/tokyo.webp".into(),
            folder: "city".into(),
            name: "tokyo.webp".into(),
            ext: "webp".into(),
            full_path: PathBuf::from("C:/wp/city/tokyo.webp"),
            cache_key: 202,
        },
    ];
    let filtered = filter_wallpapers(&items, "__ALL__", "TOKYO");
    assert_eq!(filtered.len(), 1);
    assert_eq!(
        wallpaper_selection_for_hit(&filtered, &HitAction::WpApply(items[1].clone())),
        Some(0)
    );
    assert_eq!(
        wallpaper_selection_for_hit(&filtered, &HitAction::WpRefresh),
        None
    );

    let mut popup = PopupState {
        wp_query: "tokyo".into(),
        wp_ime_comp: "ô".into(),
        wp_search_focused: true,
        wp_high_surrogate: Some(0xD83D),
        wp_selected_idx: Some(3),
        wp_follow_selected: true,
        wp_scroll_y: 120.0,
        wp_max_scroll_y: 400.0,
        wp_active_path: Some(PathBuf::from("C:/wp/city/tokyo.webp")),
        ..Default::default()
    };
    popup.clear_wp_state();
    assert!(popup.wp_query.is_empty());
    assert!(popup.wp_ime_comp.is_empty());
    assert!(!popup.wp_search_focused);
    assert_eq!(popup.wp_high_surrogate, None);
    assert_eq!(popup.wp_selected_idx, None);
    assert!(!popup.wp_follow_selected);
    assert_eq!(popup.wp_scroll_y, 0.0);
    assert_eq!(popup.wp_max_scroll_y, 0.0);
    assert_eq!(popup.wp_active_path, None);
}

#[test]
fn wallpapers_popup_renders_keyboard_selection_and_auto_scroll_en_vi_frost_and_liquid_glass() {
    use std::sync::Arc;

    use crate::core::config::Config;
    use crate::core::state::AppState;
    use crate::core::theme;
    use crate::services::wallpapers::WallpaperManager;
    use crate::ui::popups::wallpapers::{self, WP_FOOTER_H};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    let dir = std::env::temp_dir().join(format!("frostbar_f49_wp_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let sub = dir.join("nature");
    std::fs::create_dir_all(&sub).expect("temp wp dir");
    for i in 0..15 {
        let path = if i % 3 == 0 {
            sub.join(format!("wall_{i:02}.webp"))
        } else {
            dir.join(format!("wall_{i:02}.png"))
        };
        std::fs::write(&path, []).expect("create dummy wallpaper file");
    }

    let cfg = Config {
        wallpaper_dir: dir.display().to_string(),
        ..Default::default()
    };
    let state = Arc::new(AppState::new(cfg));
    let wp_mgr = WallpaperManager::new(state.clone());
    let catalog = wp_mgr.scan(true);
    assert_eq!(catalog.items.len(), 15);
    let active_path = catalog.items[12].full_path.clone();

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let surf = LayeredSurface::new(&ctx, 780, 540, 96.0).expect("wp surface");
            let dummy_bgra = [0u8; 4];
            let mut wp_bmps = std::collections::HashMap::new();
            for it in &catalog.items {
                if let Some(bmp) = surf.create_bitmap_bgra(1, 1, &dummy_bgra) {
                    wp_bmps.insert(it.cache_key, bmp);
                }
            }
            let mut popup = PopupState {
                kind: Some(PopupKind::Wallpapers),
                surface: Some(surf),
                wp_bmps,
                wp_selected_idx: Some(12),
                wp_follow_selected: true,
                wp_active_path: Some(active_path.clone()),
                ..Default::default()
            };

            wallpapers::render(&ctx, HWND::default(), &state, &wp_mgr, &mut popup, 0, 0);
            assert!(
                popup.wp_max_scroll_y > 0.0,
                "15 items should overflow viewport on {preset}/{lang:?}"
            );
            assert!(
                popup.wp_scroll_y > 0.0,
                "selecting row 4 item 12 should auto-scroll on {preset}/{lang:?}"
            );
            assert!(!popup.wp_follow_selected);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::WpFocusSearch)));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::WpUpload)));
            assert!(popup.hits.iter().any(|h| matches!(
                &h.action,
                HitAction::WpSelectFolder(f) if f == crate::services::wallpapers::UPLOADS_FOLDER
            )));
            let grid_bottom = 540.0 - WP_FOOTER_H - 4.0;
            for h in &popup.hits {
                if matches!(h.action, HitAction::WpApply(_)) {
                    assert!(
                        h.rect.bottom <= grid_bottom + 0.01,
                        "wallpaper hit overflowed footer on {preset}/{lang:?}: {}",
                        h.rect.bottom
                    );
                }
            }

            // Search-focused with Vietnamese IME composition + toast banner active.
            popup.hits.clear();
            popup.wp_search_focused = true;
            popup.wp_query = "wall_0".into();
            popup.wp_ime_comp = "1".into();
            popup.wp_selected_idx = Some(0);
            popup.wp_follow_selected = true;
            state.set_toast("Applied", false, 5000);
            wallpapers::render(&ctx, HWND::default(), &state, &wp_mgr, &mut popup, 0, 0);
            for h in &popup.hits {
                if matches!(h.action, HitAction::WpApply(_)) {
                    assert!(
                        h.rect.bottom <= 540.0 - 44.0 + 0.01,
                        "wallpaper hit overflowed toast on {preset}/{lang:?}: {}",
                        h.rect.bottom
                    );
                }
            }
            if let Ok(mut t) = state.toast.write() {
                *t = None;
            }
        }
    }

    theme::apply_preset("frost");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn system_popup_live_filter_key_nav_and_cleanup() {
    use crate::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::ui::popups::system::{
        compute_sys_auto_scroll, filter_system_windows, filtered_window_count, resolve_system_key,
        step_system_selection, system_selection_for_hit, SystemKeyAction,
    };
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_BACK, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
    };

    let wm = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            workspaces: vec![
                WmWorkspace {
                    name: "0".into(),
                    display_name: Some("Desk".into()),
                    windows: vec![],
                    ..Default::default()
                },
                WmWorkspace {
                    name: "1".into(),
                    display_name: Some("Dev".into()),
                    windows: vec![
                        WmWindow {
                            id: "w1".into(),
                            handle: 101,
                            title: "frostbar — system.rs".into(),
                            process_name: "code.exe".into(),
                            has_focus: true,
                            ..Default::default()
                        },
                        WmWindow {
                            id: "w2".into(),
                            handle: 102,
                            title: "PowerShell Terminal".into(),
                            process_name: "wt.exe".into(),
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                WmWorkspace {
                    name: "2".into(),
                    display_name: Some("Công việc".into()),
                    windows: vec![WmWindow {
                        id: "w3".into(),
                        handle: 201,
                        title: "Báo cáo tuần — Tài liệu".into(),
                        process_name: "chrome.exe".into(),
                        ..Default::default()
                    }],
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    };

    // Empty / whitespace query keeps all non-empty workspaces and skips empty 0 Desk.
    let all = filter_system_windows(&wm, "   ");
    assert_eq!(all.len(), 2);
    assert_eq!(filtered_window_count(&all), 3);

    // Match by title, process, workspace name, workspace label, Vietnamese, and multi-term.
    let by_title = filter_system_windows(&wm, "POWERSHELL");
    assert_eq!(filtered_window_count(&by_title), 1);
    assert_eq!(by_title[0].windows[0].id, "w2");

    let by_proc = filter_system_windows(&wm, "code.exe");
    assert_eq!(filtered_window_count(&by_proc), 1);
    assert_eq!(by_proc[0].windows[0].id, "w1");

    let by_ws_and_proc = filter_system_windows(&wm, "dev wt");
    assert_eq!(filtered_window_count(&by_ws_and_proc), 1);
    assert_eq!(by_ws_and_proc[0].windows[0].id, "w2");

    let by_vi = filter_system_windows(&wm, "công việc báo cáo");
    assert_eq!(filtered_window_count(&by_vi), 1);
    assert_eq!(by_vi[0].windows[0].id, "w3");

    assert!(filter_system_windows(&wm, "zzz_no_match").is_empty());

    // Hover hit to flat index mapping.
    assert_eq!(
        system_selection_for_hit(&all, &HitAction::FocusWindow("w1".into())),
        Some(0)
    );
    assert_eq!(
        system_selection_for_hit(&all, &HitAction::FocusWindow("w3".into())),
        Some(2)
    );
    assert_eq!(system_selection_for_hit(&all, &HitAction::ClosePopup), None);

    // Selection stepping & wrap-around.
    assert_eq!(step_system_selection(None, 0, 1), None);
    assert_eq!(step_system_selection(None, 3, 1), Some(0));
    assert_eq!(step_system_selection(None, 3, -1), Some(2));
    assert_eq!(step_system_selection(Some(0), 3, 1), Some(1));
    assert_eq!(step_system_selection(Some(2), 3, 1), Some(0));
    assert_eq!(step_system_selection(Some(0), 3, -1), Some(2));
    assert_eq!(step_system_selection(Some(99), 3, 0), Some(2));

    // Auto-scroll bounds.
    assert_eq!(compute_sys_auto_scroll(10.0, 49.0, 200.0, 0.0, 0.0), 0.0);
    assert_eq!(
        compute_sys_auto_scroll(260.0, 299.0, 200.0, 0.0, 300.0),
        99.0
    );
    assert_eq!(
        compute_sys_auto_scroll(40.0, 79.0, 200.0, 120.0, 300.0),
        40.0
    );
    assert_eq!(
        compute_sys_auto_scroll(120.0, 159.0, 200.0, 100.0, 300.0),
        100.0
    );

    // Key resolution: 2-step Esc, Up/Down/Ctrl+P/Ctrl+N, Enter, Backspace, Ctrl+Back, Ctrl+V, Alt guard.
    assert_eq!(
        resolve_system_key(VK_ESCAPE.0, false, false, false),
        Some(SystemKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_system_key(VK_ESCAPE.0, false, false, true),
        Some(SystemKeyAction::ClearFilter)
    );
    assert_eq!(
        resolve_system_key(VK_UP.0, false, false, false),
        Some(SystemKeyAction::MoveSelection(-1))
    );
    assert_eq!(
        resolve_system_key(b'P' as u16, true, false, true),
        Some(SystemKeyAction::MoveSelection(-1))
    );
    assert_eq!(
        resolve_system_key(VK_DOWN.0, false, false, false),
        Some(SystemKeyAction::MoveSelection(1))
    );
    assert_eq!(
        resolve_system_key(b'N' as u16, true, false, true),
        Some(SystemKeyAction::MoveSelection(1))
    );
    assert_eq!(
        resolve_system_key(VK_RETURN.0, false, false, true),
        Some(SystemKeyAction::ActivateSelected)
    );
    assert_eq!(
        resolve_system_key(VK_BACK.0, false, false, true),
        Some(SystemKeyAction::Backspace)
    );
    assert_eq!(
        resolve_system_key(VK_BACK.0, true, false, true),
        Some(SystemKeyAction::ClearQuery)
    );
    assert_eq!(
        resolve_system_key(b'V' as u16, true, false, false),
        Some(SystemKeyAction::PasteQuery)
    );
    assert_eq!(resolve_system_key(VK_DOWN.0, false, true, false), None);
    assert_eq!(resolve_system_key(b'A' as u16, false, false, false), None);
    assert_eq!(
        resolve_system_key(
            windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB.0,
            false,
            false,
            false
        ),
        Some(SystemKeyAction::ToggleTab)
    );
    assert_eq!(
        resolve_system_key(
            windows::Win32::UI::Input::KeyboardAndMouse::VK_TAB.0,
            true,
            false,
            false
        ),
        None
    );

    // State cleanup on close.
    let mut popup = PopupState {
        sys_tab: SystemTab::Storage,
        sys_disk_scroll_y: 42.0,
        sys_disk_max_scroll_y: 90.0,
        sys_query: "chrome".into(),
        sys_ime_comp: "ô".into(),
        sys_high_surrogate: Some(0xD83D),
        sys_selected_win: Some(2),
        sys_follow_selected: true,
        sys_scroll_y: 84.0,
        sys_max_scroll_y: 200.0,
        ..Default::default()
    };
    popup.clear_sys_state();
    assert_eq!(popup.sys_tab, SystemTab::Performance);
    assert_eq!(popup.sys_disk_scroll_y, 0.0);
    assert_eq!(popup.sys_disk_max_scroll_y, 0.0);
    assert!(popup.sys_disk_rect.is_none());
    assert!(popup.sys_query.is_empty());
    assert!(popup.sys_ime_comp.is_empty());
    assert_eq!(popup.sys_high_surrogate, None);
    assert_eq!(popup.sys_selected_win, None);
    assert!(!popup.sys_follow_selected);
    assert_eq!(popup.sys_scroll_y, 0.0);
    assert_eq!(popup.sys_max_scroll_y, 0.0);
}

#[test]
fn system_popup_live_filter_renders_en_vi_frost_and_liquid_glass() {
    use crate::core::state::{DiskInfo, WmMonitor, WmState, WmWindow, WmWorkspace};
    use crate::core::theme;
    use crate::ui::popups::system::{self, SYS_FOOTER_H};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");
    const GIB: u64 = 1024 * 1024 * 1024;

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            if let Ok(mut sys) = state.sysinfo.write() {
                sys.disks = vec![
                    DiskInfo {
                        mount: "C:\\".into(),
                        used_bytes: 200 * GIB,
                        total_bytes: 500 * GIB,
                    },
                    DiskInfo {
                        mount: "D:\\".into(),
                        used_bytes: 850 * GIB,
                        total_bytes: 1000 * GIB,
                    },
                    DiskInfo {
                        mount: "E:\\".into(),
                        used_bytes: 950 * GIB,
                        total_bytes: 1000 * GIB,
                    },
                ];
            }
            if let Ok(mut wm) = state.wm.write() {
                *wm = WmState {
                    monitors: vec![WmMonitor {
                        id: "m1".into(),
                        device_name: "DISPLAY1".into(),
                        workspaces: vec![
                            WmWorkspace {
                                name: "1".into(),
                                display_name: Some("Dev".into()),
                                windows: vec![
                                    WmWindow {
                                        id: "w_code".into(),
                                        handle: 101,
                                        title: "frostbar — main.rs".into(),
                                        process_name: "code.exe".into(),
                                        has_focus: true,
                                        ..Default::default()
                                    },
                                    WmWindow {
                                        id: "w_term".into(),
                                        handle: 102,
                                        title: "Windows Terminal".into(),
                                        process_name: "wt.exe".into(),
                                        ..Default::default()
                                    },
                                ],
                                ..Default::default()
                            },
                            WmWorkspace {
                                name: "2".into(),
                                display_name: Some("Ghi chú".into()),
                                windows: vec![WmWindow {
                                    id: "w_note".into(),
                                    handle: 201,
                                    title: "Báo cáo tiếng Việt".into(),
                                    process_name: "notepad.exe".into(),
                                    is_minimized: true,
                                    ..Default::default()
                                }],
                                ..Default::default()
                            },
                        ],
                        ..Default::default()
                    }],
                    ..Default::default()
                };
            }

            let list_bottom = 460.0 - SYS_FOOTER_H - 4.0;

            // 1. Filtered with active IMM32 Telex composition + auto-scroll into view.
            let mut popup = PopupState {
                kind: Some(PopupKind::System),
                surface: Some(LayeredSurface::new(&ctx, 420, 460, 96.0).expect("sys surf")),
                sys_query: "tiếng ".into(),
                sys_ime_comp: "Việt".into(),
                sys_selected_win: Some(0),
                sys_follow_selected: true,
                ..Default::default()
            };
            system::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(
                !popup.sys_follow_selected,
                "follow flag should clear after auto-scroll"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(&h.action, HitAction::FocusWindow(id) if id == "w_note")),
                "filtered window w_note should be visible & clickable on {preset}/{lang:?}"
            );
            assert!(
                !popup
                    .hits
                    .iter()
                    .any(|h| matches!(&h.action, HitAction::FocusWindow(id) if id == "w_code")),
                "non-matching window w_code must be filtered out on {preset}/{lang:?}"
            );
            for h in &popup.hits {
                if matches!(
                    h.action,
                    HitAction::FocusWindow(_) | HitAction::CloseWindow(_)
                ) {
                    assert!(
                        h.rect.bottom <= list_bottom + 0.01,
                        "window hit rect overflowed footer on {preset}/{lang:?}: {}",
                        h.rect.bottom
                    );
                }
            }

            // 2. No matching windows renders empty-match state cleanly with ClosePopup intact.
            popup.hits.clear();
            popup.sys_query = "zzz_no_window_match".into();
            popup.sys_ime_comp.clear();
            popup.sys_selected_win = Some(0);
            popup.sys_follow_selected = true;
            system::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(popup.sys_selected_win, None);
            assert!(!popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::FocusWindow(_))));
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn control_keyboard_tab_switch_resolver_and_esc_two_step() {
    use crate::ui::popups::control::{resolve_control_key, ControlKeyAction};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        VK_ESCAPE, VK_LEFT, VK_NUMPAD1, VK_NUMPAD2, VK_RETURN, VK_RIGHT, VK_SPACE, VK_TAB,
    };

    // Two-step Escape: dismiss dropdown/power confirm before closing popup.
    assert_eq!(
        resolve_control_key(VK_ESCAPE.0, false, false, ControlTab::Controls, true, false),
        Some(ControlKeyAction::DismissOverlay)
    );
    assert_eq!(
        resolve_control_key(VK_ESCAPE.0, false, false, ControlTab::Controls, false, true),
        Some(ControlKeyAction::DismissOverlay)
    );
    assert_eq!(
        resolve_control_key(
            VK_ESCAPE.0,
            false,
            false,
            ControlTab::Controls,
            false,
            false
        ),
        Some(ControlKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_control_key(VK_ESCAPE.0, false, false, ControlTab::Mixer, false, false),
        Some(ControlKeyAction::ClosePopup)
    );

    // Tab and Ctrl+Tab toggle between Controls and Mixer.
    for ctrl in [false, true] {
        assert_eq!(
            resolve_control_key(VK_TAB.0, ctrl, false, ControlTab::Controls, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Mixer))
        );
        assert_eq!(
            resolve_control_key(VK_TAB.0, ctrl, false, ControlTab::Mixer, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Controls))
        );
    }

    // Left/Right toggle tabs only when Ctrl and Alt are not held.
    for vk in [VK_LEFT.0, VK_RIGHT.0] {
        assert_eq!(
            resolve_control_key(vk, false, false, ControlTab::Controls, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Mixer))
        );
        assert_eq!(
            resolve_control_key(vk, false, false, ControlTab::Mixer, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Controls))
        );
        assert_eq!(
            resolve_control_key(vk, true, false, ControlTab::Controls, false, false),
            None
        );
    }

    // Direct tab selection via 1/2 and Numpad1/Numpad2 without modifiers.
    for vk in [b'1' as u16, VK_NUMPAD1.0] {
        assert_eq!(
            resolve_control_key(vk, false, false, ControlTab::Mixer, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Controls))
        );
        assert_eq!(
            resolve_control_key(vk, true, false, ControlTab::Mixer, false, false),
            None
        );
    }
    for vk in [b'2' as u16, VK_NUMPAD2.0] {
        assert_eq!(
            resolve_control_key(vk, false, false, ControlTab::Controls, false, false),
            Some(ControlKeyAction::SetTab(ControlTab::Mixer))
        );
        assert_eq!(
            resolve_control_key(vk, true, false, ControlTab::Controls, false, false),
            None
        );
    }

    // Alt guard: never swallow Alt+Tab or other Alt chords.
    for vk in [
        VK_ESCAPE.0,
        VK_TAB.0,
        VK_LEFT.0,
        VK_RIGHT.0,
        b'1' as u16,
        b'2' as u16,
    ] {
        assert_eq!(
            resolve_control_key(vk, false, true, ControlTab::Controls, false, false),
            None
        );
    }

    // Unbound keys are ignored.
    for vk in [b'A' as u16, VK_SPACE.0, VK_RETURN.0] {
        assert_eq!(
            resolve_control_key(vk, false, false, ControlTab::Controls, false, false),
            None
        );
    }
}

#[test]
fn control_popup_both_tabs_render_en_vi_frost_and_liquid_glass() {
    use crate::core::i18n::strings;
    use crate::core::state::PowerPlan;
    use crate::core::theme;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    for (preset, lw, lh) in [("frost", 344, 540), ("liquid-glass", 356, 564)] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let s = strings(lang);
            assert!(!s.control_tab_hint.is_empty());
            assert!(!s.mixer_hint.is_empty());

            let state = populated_state(lang);
            if let Ok(mut ctrl) = state.control.write() {
                ctrl.brightness = Some(75);
                ctrl.power_plans = vec![PowerPlan {
                    guid: "balanced".into(),
                    name: "Balanced".into(),
                    active: true,
                }];
            }

            // 1. Controls tab (with overlay dropdown & confirm power active).
            let mut popup = PopupState {
                kind: Some(PopupKind::Control),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("ctrl surf")),
                control_tab: ControlTab::Controls,
                show_out_menu: true,
                confirm_power: Some((crate::ui::PowerOp::Lock, std::time::Instant::now())),
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            for tab in [ControlTab::Controls, ControlTab::Mixer] {
                let hit = popup
                    .hits
                    .iter()
                    .find(|h| matches!(h.action, HitAction::SetControlTab(t) if t == tab))
                    .expect("tab hit rect should exist");
                assert_eq!(hit.tooltip.as_deref(), Some(s.control_tab_hint));
            }
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));

            // 2. Mixer tab (empty sessions) renders hint footer cleanly.
            popup.hits.clear();
            popup.control_tab = ControlTab::Mixer;
            popup.show_out_menu = false;
            popup.confirm_power = None;
            if let Ok(mut audio) = state.audio.write() {
                audio.sessions.clear();
            }
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::SetControlTab(ControlTab::Controls))));

            // 3. Mixer tab (populated sessions) renders sliders & hint cleanly.
            popup.hits.clear();
            if let Ok(mut audio) = state.audio.write() {
                audio.sessions = vec![AppAudioSession {
                    id: "app-music".into(),
                    pid: 2026,
                    name: "Music".into(),
                    volume: 60,
                    is_muted: false,
                    is_active: true,
                }];
            }
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup.hits.iter().any(|h| matches!(
                &h.action,
                HitAction::Slider(SliderKind::AppSession(id), _) if id == "app-music"
            )));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn notes_popup_live_search_renders_and_auto_scrolls_en_vi_frost_and_liquid_glass() {
    use crate::core::i18n::strings;
    use crate::core::theme;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");
    let state = populated_state(Lang::En);

    let mut lines: Vec<String> = (0..32)
        .map(|i| format!("- [ ] Mục ghi chú số {i}"))
        .collect();
    lines[2] = "- [ ] Kiểm tra Tiếng Việt sớm".into();
    lines[28] = "- [x] Kiểm tra Tiếng Việt cuối danh sách".into();
    let doc = lines.join("\n");

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let s = strings(lang);
            assert!(!s.notes_search_placeholder.is_empty());
            assert!(!s.notes_search_hint.is_empty());

            // 1. Active search with IMM32 Telex composition jumping to match #1 (line 28).
            let surf = LayeredSurface::new(&ctx, 480, 420, 96.0).expect("notes search surf");
            let mut popup = PopupState {
                kind: Some(PopupKind::Notes),
                notes_text: doc.clone(),
                notes_search_active: true,
                notes_search_query: "tiếng ".into(),
                notes_search_ime_comp: "Việt".into(),
                notes_match_idx: 1,
                notes_follow_match: true,
                ..Default::default()
            };
            surf.begin();
            crate::ui::popups::notes::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("notes search EndDraw should succeed");
            }
            assert!(
                !popup.notes_follow_match,
                "follow_match should clear after auto-scroll on {preset}/{lang:?}"
            );
            assert!(
                popup.notes_scroll_y > 0.0,
                "jumping to line 28 should auto-scroll down on {preset}/{lang:?}"
            );
            assert!(
                popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ToggleNoteCheck(28))),
                "matched line 28 checkbox should be scrolled into view on {preset}/{lang:?}"
            );
            // Checkbox hit rects must respect the lowered editor top (below search bar).
            for h in popup
                .hits
                .iter()
                .filter(|h| matches!(h.action, HitAction::ToggleNoteCheck(_)))
            {
                assert!(
                    h.rect.top >= 88.0,
                    "checkbox hit rect must stay below search bar: {}",
                    h.rect.top
                );
            }

            // 2. Active search with 0/0 matches renders cleanly and resets match_idx.
            popup.hits.clear();
            popup.notes_search_query = "zzz_no_match".into();
            popup.notes_search_ime_comp.clear();
            popup.notes_match_idx = 5;
            popup.notes_follow_match = true;
            surf.begin();
            crate::ui::popups::notes::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("notes zero-match EndDraw should succeed");
            }
            assert_eq!(popup.notes_match_idx, 0);
            assert!(popup
                .hits
                .iter()
                .any(|h| matches!(h.action, HitAction::ClosePopup)));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn switcher_popup_footer_hint_renders_en_vi_frost_and_liquid_glass() {
    use crate::core::i18n::strings;
    use crate::core::state::SwitcherEntry;
    use crate::core::theme;
    use crate::surface::FontKind;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");
    let state = populated_state(Lang::En);

    let en_hint = strings(Lang::En).switcher_hint;
    let vi_hint = strings(Lang::Vi).switcher_hint;
    assert_ne!(en_hint, vi_hint);
    for hint in [en_hint, vi_hint] {
        assert!(
            hint.contains("Del/W"),
            "switcher hint missing Del/W: {hint}"
        );
        assert!(
            ctx.measure_text(hint, FontKind::Small10) < 760.0 - 24.0,
            "switcher hint overflows 760px popup: {hint}"
        );
    }

    let entries: Vec<SwitcherEntry> = (0..12)
        .map(|i| SwitcherEntry {
            win_id: format!("w{i}"),
            hwnd: 0x1000 + i as isize,
            title: format!("Window {i}"),
            process_name: if i == 0 {
                String::new()
            } else {
                format!("app{i}")
            },
            workspace_label: format!("WS {}", (i % 3) + 1),
            workspace_name: format!("{}", (i % 3) + 1),
            is_displayed: i % 2 == 0,
            is_minimized: i % 4 == 0,
            ..Default::default()
        })
        .collect();

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            state.set_lang(lang);
            let mut popup = PopupState {
                kind: Some(PopupKind::Switcher),
                surface: LayeredSurface::new(&ctx, 760, 440, 96.0).ok(),
                switcher_entries: entries.clone(),
                switcher_selected: 10,
                ..Default::default()
            };
            crate::ui::popups::switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(
                popup.hits.len(),
                8,
                "440px switcher with search bar and 28px footer should fit 8 rows ({preset}, {lang:?})"
            );
            for h in &popup.hits {
                assert!(matches!(h.action, HitAction::FocusWindow(_)));
                assert!(h.rect.top >= 47.0);
                assert!(
                    h.rect.bottom <= 420.0 - 28.0 - 1.0,
                    "row hit rect overlapped footer: {}",
                    h.rect.bottom
                );
            }

            // Empty state after closing the last entry renders cleanly and clears droplet.
            popup.hits.clear();
            popup.switcher_entries.clear();
            popup.switcher_selected = 0;
            crate::ui::popups::switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert!(popup.hits.is_empty());
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn settings_hotkey_keys_and_tabs_render_cleanly() {
    use crate::ui::popups::settings::{resolve_settings_key, SettingsKeyAction};
    use crate::ui::SettingsTab;
    use crate::wm::hotkeys::{match_hotkey, Modifiers};
    use crate::wm::WmCommand;
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_TAB, VK_UP};

    assert_eq!(
        match_hotkey(
            0xBC,
            Modifiers {
                alt: true,
                ..Default::default()
            },
            false,
            false,
            "wt"
        ),
        Some(WmCommand::OpenQuickSettings)
    );
    assert_eq!(
        WmCommand::parse("open-quick-settings"),
        Some(WmCommand::OpenQuickSettings)
    );

    assert_eq!(
        resolve_settings_key(VK_ESCAPE.0, false, false, false, SettingsTab::Bar),
        Some(SettingsKeyAction::ClosePopup)
    );
    assert_eq!(
        resolve_settings_key(VK_TAB.0, false, false, false, SettingsTab::General),
        Some(SettingsKeyAction::SetTab(SettingsTab::Bar))
    );
    assert_eq!(
        resolve_settings_key(VK_TAB.0, false, false, true, SettingsTab::General),
        Some(SettingsKeyAction::SetTab(SettingsTab::Wm))
    );
    assert_eq!(
        resolve_settings_key(b'2' as u16, false, false, false, SettingsTab::General),
        Some(SettingsKeyAction::SetTab(SettingsTab::Bar))
    );
    assert_eq!(
        resolve_settings_key(VK_DOWN.0, false, false, false, SettingsTab::General),
        Some(SettingsKeyAction::Scroll(44.0))
    );
    assert_eq!(
        resolve_settings_key(VK_UP.0, false, false, false, SettingsTab::General),
        Some(SettingsKeyAction::Scroll(-44.0))
    );

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(crate::core::theme::FONT_FAMILY).expect("D2D context");
    for preset in ["frost", "liquid-glass"] {
        crate::core::theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            let mut cfg = state.config_snapshot();
            cfg.language = lang.as_str().into();
            cfg.theme = preset.into();
            state.update_config(cfg);

            for (tab, expected_toggles) in [
                (SettingsTab::General, 11usize),
                (SettingsTab::Bar, 13usize),
                (SettingsTab::Wm, 8usize),
            ] {
                let surf = LayeredSurface::new(&ctx, 520, 540, 96.0).expect("surface");
                let mut popup = PopupState {
                    kind: Some(PopupKind::Settings),
                    surface: Some(surf),
                    settings_tab: tab,
                    ..Default::default()
                };
                crate::ui::popups::settings::render(
                    &ctx,
                    HWND::default(),
                    &state,
                    &mut popup,
                    0,
                    0,
                );
                assert!(popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::OpenConfigFile)));
                assert!(popup
                    .hits
                    .iter()
                    .any(|h| matches!(h.action, HitAction::ClosePopup)));
                let tab_hits = popup
                    .hits
                    .iter()
                    .filter(|h| matches!(h.action, HitAction::SetSettingsTab(_)))
                    .count();
                assert_eq!(tab_hits, 3);
                if tab != SettingsTab::General {
                    let toggle_hits = popup
                        .hits
                        .iter()
                        .filter(|h| matches!(h.action, HitAction::ToggleConfigBool(_, _)))
                        .count();
                    assert!(
                        toggle_hits > 0 && toggle_hits <= expected_toggles,
                        "tab {tab:?} ({preset}, {lang:?}): got {toggle_hits}"
                    );
                } else {
                    let choice_hits = popup
                        .hits
                        .iter()
                        .filter(|h| matches!(h.action, HitAction::SetConfigString(_, _)))
                        .count();
                    let expected_choices = if preset == "liquid-glass" { 14 } else { 8 };
                    assert_eq!(
                        choice_hits, expected_choices,
                        "preset {preset}: expected {expected_choices} choice hits"
                    );
                }
            }
        }
    }
    crate::core::theme::apply_preset("frost");
}

#[test]
fn calendar_error_toast_shifts_add_button_above_toast() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let surf = LayeredSurface::new(&ctx, 320, 468, 96.0).expect("calendar surface");
    let mut popup = PopupState::default();
    let toast = crate::core::state::ToastMessage {
        text: "Failed to save note".into(),
        is_error: true,
        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(2),
    };
    surf.begin();
    crate::ui::popups::calendar::draw_content_with_toast(
        &ctx,
        &surf,
        Lang::En,
        &mut popup,
        Some(&toast),
    );
    let _ = surf.end_and_present(HWND::default(), 0, 0);
    let add_hit = popup
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::CalAddNote))
        .expect("CalAddNote hit");
    assert!(
        add_hit.rect.bottom <= 468.0 - 38.0,
        "add button bottom {} overlaps toast top {}",
        add_hit.rect.bottom,
        468.0 - 38.0
    );
}

#[test]
fn control_required_height_expands_and_keeps_power_buttons_inside_bounds() {
    use crate::core::config::Config;
    use crate::core::state::{AppState, AudioDevice, AudioState, ControlState};
    use crate::ui::popups::control;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");

    let empty_ctrl = ControlState::default();
    let empty_audio = AudioState::default();
    assert_eq!(
        control::required_height(&empty_ctrl, &empty_audio, false, false),
        540
    );
    assert_eq!(
        control::required_height(&empty_ctrl, &empty_audio, true, false),
        564
    );

    let state = AppState::new(Config::default());
    if let Ok(mut c) = state.control.write() {
        c.brightness = Some(75);
        c.power_plans = (0..3)
            .map(|i| crate::core::state::PowerPlan {
                guid: format!("g{i}"),
                name: format!("Plan {i}"),
                active: i == 0,
            })
            .collect();
    }
    if let Ok(mut a) = state.audio.write() {
        a.default_playback_id = "o1".into();
        a.default_recording_id = "i1".into();
        for i in 1..=2 {
            a.playback.push(AudioDevice {
                id: format!("o{i}"),
                name: format!("Out {i}"),
                volume: 50,
                is_muted: false,
                is_default: i == 1,
            });
            a.recording.push(AudioDevice {
                id: format!("i{i}"),
                name: format!("In {i}"),
                volume: 80,
                is_muted: false,
                is_default: i == 1,
            });
        }
    }
    if let Ok(mut t) = state.toast.write() {
        *t = Some(crate::core::state::ToastMessage {
            text: "Test toast".into(),
            is_error: false,
            expires_at: std::time::Instant::now() + std::time::Duration::from_secs(2),
        });
    }

    for (preset, w, base_h) in [("frost", 344, 540), ("liquid-glass", 356, 564)] {
        crate::core::theme::apply_preset(preset);
        let is_apple = preset == "liquid-glass";
        let ctrl = state.control.read().unwrap().clone();
        let audio = state.audio.read().unwrap().clone();
        let req_h = control::required_height(&ctrl, &audio, is_apple, false);
        assert!(
            req_h > base_h,
            "{preset}: expected dynamic height > {base_h}, got {req_h}"
        );
        let mut popup = PopupState {
            surface: Some(LayeredSurface::new(&ctx, w, req_h, 96.0).expect("control surf")),
            ..Default::default()
        };
        control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        let power_hits: Vec<_> = popup
            .hits
            .iter()
            .filter(|h| matches!(h.action, HitAction::PowerConfirm(_)))
            .collect();
        assert_eq!(power_hits.len(), 4, "{preset}: all 4 power buttons present");
        for ph in power_hits {
            assert!(
                ph.rect.bottom <= req_h as f32,
                "{preset}: power button clipped ({} > {req_h})",
                ph.rect.bottom
            );
        }
        // Toast click-blocker must be pushed after power buttons so reverse hit-test hits ConsumeClick.
        let top_hit = crate::ui::hit_test(&popup.hits, (w as f32) * 0.5, (req_h as f32) - 20.0);
        assert!(matches!(
            top_hit.map(|h| &h.action),
            Some(HitAction::ConsumeClick)
        ));
    }
    crate::core::theme::apply_preset("frost");
}

#[test]
fn control_mic_dropdown_flips_upward_and_has_dismiss_backdrop() {
    use crate::core::config::Config;
    use crate::core::state::{AppState, AudioDevice};
    use crate::ui::popups::control;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = AppState::new(Config::default());
    if let Ok(mut c) = state.control.write() {
        c.brightness = Some(80);
    }
    if let Ok(mut a) = state.audio.write() {
        a.default_playback_id = "o1".into();
        a.default_recording_id = "i1".into();
        for i in 1..=3 {
            a.playback.push(AudioDevice {
                id: format!("o{i}"),
                name: format!("Out {i}"),
                volume: 50,
                is_muted: false,
                is_default: i == 1,
            });
            a.recording.push(AudioDevice {
                id: format!("i{i}"),
                name: format!("Mic {i}"),
                volume: 80,
                is_muted: false,
                is_default: i == 1,
            });
        }
    }
    let mut popup = PopupState {
        surface: Some(LayeredSurface::new(&ctx, 344, 430, 96.0).expect("short control surf")),
        show_in_menu: true,
        ..Default::default()
    };
    control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::DismissControlMenus)));
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, HitAction::ConsumeClick)));
    let mic_item_hits = popup
        .hits
        .iter()
        .filter(|h| matches!(h.action, HitAction::SelectRecordingDevice(_)))
        .count();
    assert_eq!(mic_item_hits, 3, "flipped dropdown should show all 3 mics");
}

#[test]
fn calendar_note_drawer_threshold_is_407_and_media_transport_centers() {
    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");

    let surf_short = LayeredSurface::new(&ctx, 312, 385, 96.0).expect("cal short");
    let mut p_short = PopupState::default();
    surf_short.begin();
    crate::ui::popups::calendar::draw_content(&ctx, &surf_short, Lang::En, &mut p_short);
    let _ = surf_short.end_and_present(HWND::default(), 0, 0);
    assert!(
        !p_short
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::CalAddNote)),
        "notes drawer should be skipped at h=385"
    );

    let surf_ok = LayeredSurface::new(&ctx, 312, 410, 96.0).expect("cal 410");
    let mut p_ok = PopupState::default();
    surf_ok.begin();
    crate::ui::popups::calendar::draw_content(&ctx, &surf_ok, Lang::En, &mut p_ok);
    let _ = surf_ok.end_and_present(HWND::default(), 0, 0);
    let add_hit = p_ok
        .hits
        .iter()
        .find(|h| matches!(h.action, HitAction::CalAddNote))
        .expect("CalAddNote at h=410");
    assert!((add_hit.rect.bottom - add_hit.rect.top) >= 27.5);

    let state = crate::core::state::AppState::new(crate::core::config::Config::default());
    if let Ok(mut m) = state.media.write() {
        m.title = "Song".into();
        m.can_prev = true;
        m.can_next = true;
        m.shuffle = Some(false);
        m.repeat = Some(crate::core::state::MediaRepeatMode::Off);
    }
    for mw in [280, 210] {
        let mut mp = PopupState {
            surface: Some(LayeredSurface::new(&ctx, mw, 224, 96.0).expect("media surf")),
            ..Default::default()
        };
        crate::ui::popups::media::render(&ctx, HWND::default(), &state, &mut mp, 0, 0);
        for h in &mp.hits {
            assert!(
                h.rect.left >= 0.0 && h.rect.right <= mw as f32,
                "w={mw}: media hit {:?} out of bounds",
                h.rect
            );
        }
    }
}

#[test]
fn layered_surface_resize_invalidates_captured_backdrop() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let mut surf = LayeredSurface::new(&ctx, 200, 120, 96.0).expect("surf");
    let cap = std::sync::Arc::new(crate::surface::CapturedBackdrop {
        rev: 1,
        width: 4,
        height: 4,
        bgra: vec![0; 4 * 4 * 4],
        luma: 0.5,
        suspected_drm_black: false,
    });
    surf.set_captured_backdrop(Some(cap));
    assert!(surf.captured_backdrop().is_some());
    // Same size & DPI is a no-op and preserves backdrop.
    surf.resize(200, 120, 96.0).unwrap();
    assert!(surf.captured_backdrop().is_some());
    // Actual resize invalidates cached backdrop.
    surf.resize(240, 150, 96.0).unwrap();
    assert!(surf.captured_backdrop().is_none());
}

#[test]
fn palette_clipboard_switcher_preserve_manual_scroll_when_unfollowed() {
    use crate::core::config::Config;
    use crate::core::palette::{PaletteAction, PaletteEntry};
    use crate::core::state::{AppState, SwitcherEntry};

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    crate::core::theme::apply_preset("frost");
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = AppState::new(Config::default());

    let mut pal = PopupState {
        surface: Some(LayeredSurface::new(&ctx, 560, 400, 96.0).expect("pal surf")),
        palette_entries: (0..16)
            .map(|i| PaletteEntry {
                mode: crate::core::palette::PaletteMode::All,
                badge: "APP".into(),
                title: format!("Item {i}"),
                subtitle: String::new(),
                score: 0,
                match_indices: Vec::new(),
                action: PaletteAction::CopyText(String::new()),
            })
            .collect(),
        palette_selected: 0,
        palette_scroll: 4,
        palette_follow_selected: false,
        ..Default::default()
    };
    crate::ui::popups::palette::render(&ctx, HWND::default(), &state, &mut pal, 0, 0);
    assert_eq!(
        pal.palette_scroll, 4,
        "manual palette scroll must not snap back"
    );

    let mut sw = PopupState {
        surface: Some(LayeredSurface::new(&ctx, 760, 440, 96.0).expect("sw surf")),
        switcher_entries: (0..16)
            .map(|i| SwitcherEntry {
                hwnd: i + 1,
                win_id: format!("w{i}"),
                title: format!("Win {i}"),
                process_name: "app.exe".into(),
                workspace_label: "1".into(),
                workspace_name: "1".into(),
                is_displayed: true,
                is_minimized: false,
                ..Default::default()
            })
            .collect(),
        switcher_selected: 0,
        switcher_scroll: 3,
        switcher_follow_selected: false,
        ..Default::default()
    };
    crate::ui::popups::switcher::render(&ctx, HWND::default(), &state, &mut sw, 0, 0);
    assert_eq!(
        sw.switcher_scroll, 3,
        "manual switcher scroll must not snap back"
    );
}

#[test]
fn osd_rect_for_bottom_bar_avoids_overlap() {
    let mon = crate::ui::MonitorInfo {
        left: 0,
        top: 0,
        right: 1920,
        bottom: 1080,
        dpi: 96.0,
        is_primary: true,
        device_name: "DISPLAY1".into(),
    };
    let (_, y_bot, _, lh) =
        crate::ui::osd::compute_osd_rect_for_edge(&mon, "bottom_center", 8, 72, true, false);
    assert!(
        y_bot + lh <= mon.bottom - 80,
        "bottom OSD overlaps tall bottom bar: {} + {} > {}",
        y_bot,
        lh,
        mon.bottom - 80
    );
    let (_, y_top, _, _) =
        crate::ui::osd::compute_osd_rect_for_edge(&mon, "top_center", 8, 72, true, false);
    assert_eq!(
        y_top, 16,
        "top_center with bottom bar avoids unused bar gap"
    );
}

#[test]
fn drm_black_live_capture_uses_neutral_dark_glass_and_clear_cache_preserves_backdrop() {
    use std::sync::Arc;

    use crate::core::theme::{self, GlassVariant};
    use crate::surface::{CapturedBackdrop, GlassKind, ScreenRegion};
    use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let prev_variant = theme::glass_variant();

    // Install a vivid bright-blue wallpaper backdrop so any fallback bleed is unmistakable.
    let mut blue_bgra = vec![0u8; 64 * 64 * 4];
    for px in blue_bgra.as_chunks_mut::<4>().0 {
        px[0] = 240; // B
        px[1] = 60; // G
        px[2] = 10; // R
        px[3] = 255;
    }
    theme::set_glass_backdrop(64, 64, blue_bgra, 0.25, 0.25);
    theme::set_glass_variant(GlassVariant::Regular);
    theme::apply_preset("liquid-glass");

    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");
    let surf = LayeredSurface::new(&ctx, 120, 120, 96.0).expect("surf");
    surf.set_backdrop_region(ScreenRegion::from_phys_rect(0, 0, 120, 120, 0, 0, 120, 120));
    surf.set_captured_backdrop(Some(Arc::new(CapturedBackdrop {
        rev: 1u64 << 42,
        width: 32,
        height: 32,
        bgra: vec![0u8; 32 * 32 * 4],
        luma: 0.0,
        suspected_drm_black: true,
    })));
    surf.clear_lens_cache();
    assert!(
        surf.captured_backdrop().is_some(),
        "clear_lens_cache must preserve live captured backdrop"
    );

    surf.begin();
    surf.draw_apple_glass_panel(
        D2D_RECT_F {
            left: 8.0,
            top: 8.0,
            right: 112.0,
            bottom: 112.0,
        },
        16.0,
        GlassKind::Popup,
        None,
        false,
    );
    let _ = surf.end_and_present(HWND::default(), 0, 0);
    let px = surf.pixel_bgra(60, 60);
    assert!(
        (px[0] as i32 - px[2] as i32) <= 16,
        "expected neutral dark glass fallback without blue wallpaper bleed, got BGRA={px:?}"
    );

    theme::set_glass_variant(prev_variant);
    theme::apply_preset("frost");
}

#[test]
fn palette_wave1_renders_highlight_icons_and_confirm_footer_offscreen() {
    use crate::core::config::Config;
    use crate::core::palette::{PaletteAction, PaletteEntry, PaletteMode};
    use crate::core::state::AppState;
    use crate::core::theme;
    use crate::ui::popups::palette;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = AppState::new(Config {
                language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
                ..Default::default()
            });
            let entries = vec![
                PaletteEntry {
                    mode: PaletteMode::Windows,
                    title: "Cài đặt · Notepad".into(),
                    subtitle: "notepad.exe".into(),
                    badge: "1".into(),
                    action: PaletteAction::FocusWindow(0xDEAD),
                    score: 10,
                    match_indices: vec![0, 1, 2, 4],
                },
                PaletteEntry {
                    mode: PaletteMode::All,
                    title: "MissingApp".into(),
                    subtitle: "Start Menu".into(),
                    badge: "APP".into(),
                    action: PaletteAction::LaunchApp(std::path::PathBuf::from(
                        "C:\\__nonexistent__\\MissingApp.lnk",
                    )),
                    score: 5,
                    match_indices: vec![0, 7],
                },
                PaletteEntry {
                    mode: PaletteMode::Commands,
                    title: "System: Empty Recycle Bin".into(),
                    subtitle: "empty recycle bin".into(),
                    badge: "CMD".into(),
                    action: PaletteAction::EmptyRecycleBin,
                    score: 1,
                    match_indices: vec![8, 9, 10],
                },
            ];
            let mut popup = PopupState {
                kind: Some(PopupKind::Palette),
                surface: Some(LayeredSurface::new(&ctx, 560, 400, 96.0).expect("surf")),
                palette_query: "cài".into(),
                palette_entries: entries,
                palette_selected: 2,
                palette_confirm: Some(PaletteAction::EmptyRecycleBin),
                ..Default::default()
            };
            palette::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            assert_eq!(popup.hits.len(), 3);
            assert!(popup
                .hits
                .iter()
                .all(|h| h.rect.left >= 0.0 && h.rect.right <= 560.0));
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn select_prev_foreground_preserves_external_window() {
    use crate::ui::popups::select_prev_foreground;
    // Fresh external foreground is captured.
    assert_eq!(
        select_prev_foreground(None, 0x1234, false, false),
        Some(0x1234)
    );
    // Own-process window or zero HWND is ignored when empty.
    assert_eq!(select_prev_foreground(None, 0x5678, true, false), None);
    assert_eq!(select_prev_foreground(None, 0, false, false), None);
    // Switching from one popup to another preserves the original external window.
    assert_eq!(
        select_prev_foreground(Some(0x1234), 0x9999, false, true),
        Some(0x1234)
    );
    // Even if foreground briefly flips to our own process, existing external target stays.
    assert_eq!(
        select_prev_foreground(Some(0x1234), 0x5678, true, false),
        Some(0x1234)
    );
    // Fresh open from a different external window replaces old value.
    assert_eq!(
        select_prev_foreground(Some(0x1234), 0x2222, false, false),
        Some(0x2222)
    );
}

#[test]
fn palette_action_focus_restore_classification() {
    use crate::core::palette::PaletteAction;
    use crate::ui::popups::palette_action_restores_focus;
    assert!(palette_action_restores_focus(&PaletteAction::CopyText(
        "hi".into()
    )));
    assert!(palette_action_restores_focus(
        &PaletteAction::CopyDiagnostics
    ));
    assert!(palette_action_restores_focus(
        &PaletteAction::ClearClipboard {
            include_pinned: false
        }
    ));
    assert!(palette_action_restores_focus(&PaletteAction::SetTheme(
        "frost".into()
    )));
    assert!(!palette_action_restores_focus(&PaletteAction::FocusWindow(
        123
    )));
    assert!(!palette_action_restores_focus(&PaletteAction::OpenPopup(
        PopupKind::Clipboard
    )));
    assert!(!palette_action_restores_focus(&PaletteAction::LaunchApp(
        std::path::PathBuf::from("notepad.exe")
    )));
    assert!(!palette_action_restores_focus(&PaletteAction::ShellExec(
        "dir".into()
    )));
}

#[test]
fn control_clear_audio_selection_resets_to_default_en_vi_frost_and_liquid_glass() {
    use crate::core::state::AudioDevice;
    use crate::core::theme;
    use crate::ui::HitRect;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    let sample_slider_row = |surf: &LayeredSurface, hit: &HitRect| -> Vec<[u8; 4]> {
        let cy = ((hit.rect.top + hit.rect.bottom) * 0.5).round() as i32;
        let x0 = hit.rect.left.round() as i32 + 4;
        let x1 = (hit.rect.right.round() as i32).saturating_sub(4);
        (x0..x1)
            .step_by(6)
            .map(|x| surf.pixel_bgra(x, cy))
            .collect()
    };

    for (preset, lw, lh) in [("frost", 344, 540), ("liquid-glass", 356, 564)] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            if let Ok(mut audio) = state.audio.write() {
                audio.playback = vec![
                    AudioDevice {
                        id: "out-a".into(),
                        name: "Old Speakers".into(),
                        volume: 10,
                        is_muted: true,
                        is_default: false,
                    },
                    AudioDevice {
                        id: "out-b".into(),
                        name: "New Headphones".into(),
                        volume: 90,
                        is_muted: false,
                        is_default: true,
                    },
                ];
                audio.recording = vec![
                    AudioDevice {
                        id: "in-a".into(),
                        name: "Old Mic".into(),
                        volume: 15,
                        is_muted: true,
                        is_default: false,
                    },
                    AudioDevice {
                        id: "in-b".into(),
                        name: "New USB Mic".into(),
                        volume: 85,
                        is_muted: false,
                        is_default: true,
                    },
                ];
            }

            let mut popup = PopupState {
                kind: Some(PopupKind::Control),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("ctrl surf")),
                control_tab: ControlTab::Controls,
                selected_out_id: "out-a".into(),
                selected_in_id: "in-a".into(),
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            let out_hit_stale = popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::Slider(SliderKind::PlaybackVol, _)))
                .cloned()
                .expect("playback slider hit");
            let stale_out_px =
                sample_slider_row(popup.surface.as_ref().expect("surf"), &out_hit_stale);

            popup.clear_control_audio_selection();
            assert!(popup.selected_out_id.is_empty());
            assert!(popup.selected_in_id.is_empty());

            popup.hits.clear();
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            let out_hit_reset = popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::Slider(SliderKind::PlaybackVol, _)))
                .cloned()
                .expect("playback slider hit after reset");
            let reset_out_px =
                sample_slider_row(popup.surface.as_ref().expect("surf"), &out_hit_reset);

            assert_ne!(
                stale_out_px, reset_out_px,
                "preset={preset} lang={lang:?}: playback slider must switch from old device A to default B after clear"
            );

            let mut fresh = PopupState {
                kind: Some(PopupKind::Control),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("fresh surf")),
                control_tab: ControlTab::Controls,
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut fresh, 0, 0);
            let fresh_out_px =
                sample_slider_row(fresh.surface.as_ref().expect("surf"), &out_hit_reset);
            assert_eq!(
                reset_out_px, fresh_out_px,
                "preset={preset} lang={lang:?}: reset Control Center must match fresh default rendering"
            );
        }
    }
}

#[test]
fn popup_toast_renders_and_consumes_clicks_across_missing_popups() {
    use crate::core::config::Config;
    use crate::core::state::AppState;
    use crate::ui::popups::{
        cheatsheet, clipboard, common, media, notes, overview, palette, settings, system,
    };

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let cases = [
        ("frost", Lang::En, false, "Copied"),
        ("frost", Lang::Vi, true, "Không tìm thấy micro"),
        (
            "liquid-glass",
            Lang::En,
            true,
            "Failed to parse config.json",
        ),
        ("liquid-glass", Lang::Vi, false, "Pomodoro: Nghỉ giải lao!"),
    ];

    for (preset, lang, is_error, text) in cases {
        crate::core::theme::apply_preset(preset);
        let cfg = Config {
            language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
            ..Default::default()
        };
        let state = AppState::new(cfg);
        state.set_toast(text, is_error, 5000);

        let popups: &[(PopupKind, i32, i32)] = &[
            (PopupKind::Notes, 420, 440),
            (PopupKind::Palette, 520, 440),
            (PopupKind::Settings, 420, 460),
            (PopupKind::Clipboard, 380, 420),
            (PopupKind::System, 420, 440),
            (PopupKind::Media, 340, 220),
            (PopupKind::Overview, 640, 420),
            (PopupKind::Cheatsheet, 520, 440),
        ];
        for &(kind, lw, lh) in popups {
            let mut popup = PopupState {
                kind: Some(kind),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("surf")),
                ..Default::default()
            };
            match kind {
                PopupKind::Notes => notes::render(&ctx, HWND::default(), &state, &mut popup, 0, 0),
                PopupKind::Palette => {
                    palette::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                PopupKind::Settings => {
                    settings::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                PopupKind::Clipboard => {
                    clipboard::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                PopupKind::System => {
                    system::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                PopupKind::Media => media::render(&ctx, HWND::default(), &state, &mut popup, 0, 0),
                PopupKind::Overview => {
                    overview::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                PopupKind::Cheatsheet => {
                    cheatsheet::render(&ctx, HWND::default(), &state, &mut popup, 0, 0)
                }
                _ => unreachable!(),
            }
            let tr = common::toast_rect(lw as f32, lh as f32);
            let last = popup.hits.last().expect("toast hit must be last");
            assert!(
                matches!(last.action, HitAction::ConsumeClick)
                    && (last.rect.left - tr.left).abs() < 0.01
                    && (last.rect.top - tr.top).abs() < 0.01
                    && (last.rect.right - tr.right).abs() < 0.01
                    && (last.rect.bottom - tr.bottom).abs() < 0.01,
                "{kind:?} ({preset}/{lang:?}) missing ConsumeClick toast hit"
            );
        }

        let osd_surf = LayeredSurface::new(&ctx, 340, 44, 96.0).expect("osd surf");
        osd_surf.begin();
        crate::ui::osd::draw_osd(
            &ctx,
            &osd_surf,
            &crate::ui::osd::OsdPayload::Toast {
                text: text.into(),
                is_error,
            },
            lang,
        );
        let _ = osd_surf.end_and_present(HWND::default(), 0, 0);
    }

    // Expired toast must not emit a ConsumeClick overlay hit.
    crate::core::theme::apply_preset("frost");
    let state = AppState::new(Config::default());
    if let Ok(mut t) = state.toast.write() {
        *t = Some(crate::core::state::ToastMessage {
            text: "Expired".into(),
            is_error: false,
            expires_at: std::time::Instant::now() - std::time::Duration::from_millis(10),
        });
    }
    let mut notes_popup = PopupState {
        kind: Some(PopupKind::Notes),
        surface: Some(LayeredSurface::new(&ctx, 420, 440, 96.0).expect("surf")),
        ..Default::default()
    };
    notes::render(&ctx, HWND::default(), &state, &mut notes_popup, 0, 0);
    assert!(
        !notes_popup
            .hits
            .iter()
            .any(|h| matches!(h.action, HitAction::ConsumeClick)),
        "expired toast must not push ConsumeClick"
    );
}

#[test]
fn should_show_toast_osd_filters_popups_grace_and_audio_duplicates() {
    use crate::core::i18n::{audio_mic_mute_msg, audio_mute_msg, strings};
    use crate::core::state::ToastMessage;
    use crate::ui::should_show_toast_osd;

    let mk = |text: &str, is_error: bool| ToastMessage {
        text: text.into(),
        is_error,
        expires_at: std::time::Instant::now() + std::time::Duration::from_secs(2),
    };

    for lang in [Lang::En, Lang::Vi] {
        let s = strings(lang);
        assert!(should_show_toast_osd(
            lang,
            &mk(s.no_mic_device, true),
            false,
            true,
            false
        ));
        assert!(should_show_toast_osd(
            lang,
            &mk(s.toast_cfg_err, true),
            false,
            true,
            true
        ));
        assert!(!should_show_toast_osd(
            lang,
            &mk(s.no_mic_device, true),
            true,
            true,
            false
        ));
        assert!(!should_show_toast_osd(
            lang,
            &mk(s.no_mic_device, true),
            false,
            false,
            false
        ));
        assert!(should_show_toast_osd(
            lang,
            &mk("Pomodoro: Break time!", false),
            false,
            true,
            false
        ));
        assert!(!should_show_toast_osd(
            lang,
            &mk("Pomodoro: Break time!", false),
            false,
            true,
            true
        ));
        for muted in [false, true] {
            assert!(!should_show_toast_osd(
                lang,
                &mk(audio_mute_msg(lang, muted), false),
                false,
                true,
                false
            ));
            assert!(!should_show_toast_osd(
                lang,
                &mk(audio_mic_mute_msg(lang, muted), false),
                false,
                true,
                false
            ));
        }
    }
}

#[test]
fn popup_toast_pixel_bounds_no_bleed_and_accent_en_vi_frost_and_liquid_glass() {
    use crate::core::config::Config;
    use crate::core::palette::{PaletteAction, PaletteEntry, PaletteMode};
    use crate::core::state::{AppState, MediaSessionSummary, MediaState};
    use crate::services::wallpapers::WallpaperManager;
    use crate::ui::popups::{
        calendar, cheatsheet, clipboard, common, control, media, notes, overview, palette,
        settings, system, wallpapers,
    };

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");

    let diff_count_outside = |base: &LayeredSurface,
                              with_toast: &LayeredSurface,
                              safe_top: i32,
                              safe_bot: i32,
                              tr: (i32, i32)|
     -> usize {
        let mut diffs = 0usize;
        for y in 0..base.phys_height {
            for x in 0..base.phys_width {
                let outside_y = y <= safe_top || y >= safe_bot;
                let outside_x = x <= tr.0 || x >= tr.1;
                if (outside_y || outside_x) && base.pixel_bgra(x, y) != with_toast.pixel_bgra(x, y)
                {
                    diffs += 1;
                }
            }
        }
        diffs
    };

    let diff_count_inside = |base: &LayeredSurface,
                             with_toast: &LayeredSurface,
                             tr_l: i32,
                             tr_t: i32,
                             tr_r: i32,
                             tr_b: i32|
     -> usize {
        let mut diffs = 0usize;
        for y in tr_t.max(0)..tr_b.min(base.phys_height) {
            for x in tr_l.max(0)..tr_r.min(base.phys_width) {
                if base.pixel_bgra(x, y) != with_toast.pixel_bgra(x, y) {
                    diffs += 1;
                }
            }
        }
        diffs
    };

    let cases = [
        ("frost", Lang::En, false, "Settings saved & schedule synced"),
        (
            "frost",
            Lang::Vi,
            true,
            "Lỗi config.json: không tìm thấy micro mặc định — vui lòng kiểm tra",
        ),
        (
            "liquid-glass",
            Lang::En,
            true,
            "Configuration reload failed: invalid hotkey mapping detected",
        ),
        (
            "liquid-glass",
            Lang::Vi,
            false,
            "Đã lưu ghi chú tiếng Việt ă â đ ê ô ơ ư thành công",
        ),
    ];

    let empty_wp_dir = std::env::temp_dir()
        .join("frostbar-t03-no-wallpapers")
        .to_string_lossy()
        .into_owned();

    // (label, kind, lw, lh, populated, safe_top_override, safe_bot_override)
    let specs = &[
        ("notes", PopupKind::Notes, 480, 420, true, None, None),
        ("palette", PopupKind::Palette, 560, 400, true, None, None),
        ("settings", PopupKind::Settings, 520, 540, false, None, None),
        (
            "clipboard",
            PopupKind::Clipboard,
            480,
            440,
            false,
            None,
            None,
        ),
        ("system", PopupKind::System, 420, 460, false, None, None),
        ("media_empty", PopupKind::Media, 348, 224, false, None, None),
        ("media_active", PopupKind::Media, 348, 270, true, None, None),
        ("overview", PopupKind::Overview, 720, 480, false, None, None),
        (
            "cheatsheet",
            PopupKind::Cheatsheet,
            680,
            480,
            false,
            None,
            None,
        ),
        // Calendar full reflows its notes input box bottom when toast is shown (calendar.rs:766).
        (
            "calendar_full",
            PopupKind::Calendar,
            312,
            468,
            false,
            Some(295),
            None,
        ),
        (
            "calendar_compact",
            PopupKind::Calendar,
            312,
            360,
            false,
            None,
            None,
        ),
        ("control", PopupKind::Control, 344, 540, false, None, None),
        // Wallpapers shortens grid_bottom and hides its bottom hint strip (h - WP_FOOTER_H..h) when toast is shown.
        (
            "wallpapers",
            PopupKind::Wallpapers,
            780,
            540,
            false,
            Some(494),
            Some(540),
        ),
    ];

    for (preset, lang, is_error, text) in cases {
        crate::core::theme::apply_preset(preset);
        let cfg = Config {
            language: if lang == Lang::Vi { "vi" } else { "en" }.into(),
            wallpaper_dir: empty_wp_dir.clone(),
            ..Default::default()
        };
        let state = std::sync::Arc::new(AppState::new(cfg));
        let wp_mgr = WallpaperManager::new(state.clone());

        for &(label, kind, lw, lh, populated, safe_top_override, safe_bot_override) in specs {
            let eff_lw = if kind == PopupKind::Control && preset == "liquid-glass" {
                356
            } else {
                lw
            };
            let eff_lh = if kind == PopupKind::Control && preset == "liquid-glass" {
                564
            } else {
                lh
            };

            let make_popup = |surf: LayeredSurface| -> PopupState {
                let mut popup = PopupState {
                    kind: Some(kind),
                    surface: Some(surf),
                    ..Default::default()
                };
                if populated {
                    match kind {
                        PopupKind::Notes => {
                            popup.notes_text =
                                "Tiêu đề\n- [ ] Mục 1 ă â đ ê ô ơ ư\n- [x] Hoàn tất".into();
                            popup.notes_ime_comp = "việt".into();
                        }
                        PopupKind::Palette => {
                            popup.palette_query = "ghi chú".into();
                            popup.palette_entries = vec![PaletteEntry {
                                mode: PaletteMode::Commands,
                                title: "System: Empty Recycle Bin".into(),
                                subtitle: "empty recycle bin".into(),
                                badge: "CMD".into(),
                                action: PaletteAction::EmptyRecycleBin,
                                score: 10,
                                match_indices: vec![0, 1],
                            }];
                            popup.palette_selected = 0;
                            popup.palette_confirm = Some(PaletteAction::EmptyRecycleBin);
                        }
                        PopupKind::Media => {
                            if let Ok(mut m) = state.media.write() {
                                *m = MediaState {
                                    title: "Bản nhạc thử nghiệm dài tiếng Việt".into(),
                                    artist: "Nghệ sĩ Demo".into(),
                                    is_playing: true,
                                    can_prev: true,
                                    can_next: true,
                                    active_session_id: "s1".into(),
                                    sessions: vec![
                                        MediaSessionSummary {
                                            id: "s1".into(),
                                            label: "Spotify".into(),
                                            title: "Track 1".into(),
                                            is_playing: true,
                                        },
                                        MediaSessionSummary {
                                            id: "s2".into(),
                                            label: "Chrome".into(),
                                            title: "Track 2".into(),
                                            is_playing: false,
                                        },
                                    ],
                                    ..Default::default()
                                };
                            }
                        }
                        _ => {}
                    }
                } else if kind == PopupKind::Media {
                    if let Ok(mut m) = state.media.write() {
                        *m = MediaState::default();
                    }
                }
                popup
            };

            let render_popup = |popup: &mut PopupState| match kind {
                PopupKind::Notes => notes::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Palette => palette::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Settings => settings::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Clipboard => {
                    clipboard::render(&ctx, HWND::default(), &state, popup, 0, 0)
                }
                PopupKind::System => system::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Media => media::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Overview => overview::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Cheatsheet => {
                    cheatsheet::render(&ctx, HWND::default(), &state, popup, 0, 0)
                }
                PopupKind::Calendar => {
                    calendar::render(&ctx, HWND::default(), lang, &state, popup, 0, 0)
                }
                PopupKind::Control => control::render(&ctx, HWND::default(), &state, popup, 0, 0),
                PopupKind::Wallpapers => {
                    wallpapers::render(&ctx, HWND::default(), &state, &wp_mgr, popup, 0, 0)
                }
                PopupKind::Switcher => unreachable!(),
            };

            let fixed_now = crate::ui::local_systemtime();
            let (base_popup, toast_popup) = crate::ui::with_fixed_local_time(fixed_now, || {
                if let Ok(mut t) = state.toast.write() {
                    *t = None;
                }
                let mut base_popup =
                    make_popup(LayeredSurface::new(&ctx, eff_lw, eff_lh, 96.0).expect("base surf"));
                render_popup(&mut base_popup);

                state.set_toast(text, is_error, 5000);
                let mut toast_popup = make_popup(
                    LayeredSurface::new(&ctx, eff_lw, eff_lh, 96.0).expect("toast surf"),
                );
                render_popup(&mut toast_popup);
                (base_popup, toast_popup)
            });

            let tr = common::toast_rect(eff_lw as f32, eff_lh as f32);
            assert!(
                tr.left >= 0.0
                    && tr.top > 48.0
                    && tr.right <= eff_lw as f32
                    && tr.bottom <= eff_lh as f32,
                "{label} ({preset}/{lang:?}) toast_rect out of safe bounds: {tr:?}"
            );
            if let Some(close_hit) = toast_popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::ClosePopup))
            {
                let overlaps_close = tr.left < close_hit.rect.right
                    && tr.right > close_hit.rect.left
                    && tr.top < close_hit.rect.bottom
                    && tr.bottom > close_hit.rect.top;
                assert!(
                    !overlaps_close,
                    "{label} ({preset}/{lang:?}) toast_rect {tr:?} overlaps ClosePopup {:?}",
                    close_hit.rect
                );
            }
            let last = toast_popup.hits.last().expect("toast hit must be last");
            assert!(
                matches!(last.action, HitAction::ConsumeClick)
                    && (last.rect.left - tr.left).abs() < 0.01
                    && (last.rect.top - tr.top).abs() < 0.01
                    && (last.rect.right - tr.right).abs() < 0.01
                    && (last.rect.bottom - tr.bottom).abs() < 0.01,
                "{label} ({preset}/{lang:?}) missing trailing ConsumeClick hit"
            );

            let base_surf = base_popup.surface.as_ref().expect("base surf");
            let toast_surf = toast_popup.surface.as_ref().expect("toast surf");
            let tr_l = tr.left.floor() as i32;
            let tr_t = tr.top.floor() as i32;
            let tr_r = tr.right.ceil() as i32;
            let tr_b = tr.bottom.ceil() as i32;
            let safe_top = safe_top_override.unwrap_or(tr_t - 2);
            let safe_bot = safe_bot_override.unwrap_or(tr_b + 2);
            let outside_diffs = diff_count_outside(
                base_surf,
                toast_surf,
                safe_top,
                safe_bot,
                (tr_l - 2, tr_r + 2),
            );
            assert_eq!(
                outside_diffs, 0,
                "{label} ({preset}/{lang:?}) toast bled {outside_diffs}px outside safe region"
            );
            let inside_diffs = diff_count_inside(base_surf, toast_surf, tr_l, tr_t, tr_r, tr_b);
            assert!(
                inside_diffs > 50,
                "{label} ({preset}/{lang:?}) toast did not paint visibly ({inside_diffs}px diff)"
            );

            let accent_px = toast_surf.pixel_bgra(tr_l + 5, (tr_t + tr_b) / 2);
            if is_error {
                assert!(
                    accent_px[2] as i32 > accent_px[0] as i32 + 20,
                    "{label} ({preset}/{lang:?}) error accent bar expected redder, got BGRA={accent_px:?}"
                );
            } else {
                assert!(
                    accent_px[1] as i32 > accent_px[2] as i32 + 10
                        || accent_px[0] as i32 > accent_px[2] as i32 + 10,
                    "{label} ({preset}/{lang:?}) ok accent bar expected teal, got BGRA={accent_px:?}"
                );
            }
        }
    }

    crate::core::theme::apply_preset("frost");
}

#[test]
fn control_clear_audio_selection_resets_recording_en_vi_frost_and_liquid_glass() {
    use crate::core::state::AudioDevice;
    use crate::core::theme;
    use crate::ui::HitRect;

    let _guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new(theme::FONT_FAMILY).expect("d2d ctx");

    let sample_slider_row = |surf: &LayeredSurface, hit: &HitRect| -> Vec<[u8; 4]> {
        let cy = ((hit.rect.top + hit.rect.bottom) * 0.5).round() as i32;
        let x0 = hit.rect.left.round() as i32 + 4;
        let x1 = (hit.rect.right.round() as i32).saturating_sub(4);
        (x0..x1)
            .step_by(6)
            .map(|x| surf.pixel_bgra(x, cy))
            .collect()
    };

    for (preset, lw, lh) in [("frost", 344, 540), ("liquid-glass", 356, 564)] {
        theme::apply_preset(preset);
        for lang in [Lang::En, Lang::Vi] {
            let state = populated_state(lang);
            if let Ok(mut audio) = state.audio.write() {
                audio.playback = vec![AudioDevice {
                    id: "out-default".into(),
                    name: "Speakers".into(),
                    volume: 55,
                    is_muted: false,
                    is_default: true,
                }];
                audio.recording = vec![
                    AudioDevice {
                        id: "in-a".into(),
                        name: "Old Mic".into(),
                        volume: 10,
                        is_muted: true,
                        is_default: false,
                    },
                    AudioDevice {
                        id: "in-b".into(),
                        name: "New USB Mic".into(),
                        volume: 92,
                        is_muted: false,
                        is_default: true,
                    },
                ];
            }

            let mut popup = PopupState {
                kind: Some(PopupKind::Control),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("ctrl surf")),
                control_tab: ControlTab::Controls,
                selected_out_id: "out-stale".into(),
                selected_in_id: "in-a".into(),
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            let in_hit_stale = popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::Slider(SliderKind::RecordingVol, _)))
                .cloned()
                .expect("recording slider hit");
            let stale_in_px =
                sample_slider_row(popup.surface.as_ref().expect("surf"), &in_hit_stale);

            // Switch to Mixer and reset — stale IDs must still clear cleanly.
            popup.control_tab = ControlTab::Mixer;
            popup.clear_control_audio_selection();
            assert!(popup.selected_out_id.is_empty());
            assert!(popup.selected_in_id.is_empty());
            popup.hits.clear();
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

            // Switch back to Controls and confirm recording slider now tracks default `in-b`.
            popup.control_tab = ControlTab::Controls;
            popup.hits.clear();
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
            let in_hit_reset = popup
                .hits
                .iter()
                .find(|h| matches!(h.action, HitAction::Slider(SliderKind::RecordingVol, _)))
                .cloned()
                .expect("recording slider hit after reset");
            let reset_in_px =
                sample_slider_row(popup.surface.as_ref().expect("surf"), &in_hit_reset);
            assert_ne!(
                stale_in_px, reset_in_px,
                "preset={preset} lang={lang:?}: recording slider must reset from old mic A to default B"
            );

            let mut fresh = PopupState {
                kind: Some(PopupKind::Control),
                surface: Some(LayeredSurface::new(&ctx, lw, lh, 96.0).expect("fresh surf")),
                control_tab: ControlTab::Controls,
                ..Default::default()
            };
            crate::ui::popups::control::render(&ctx, HWND::default(), &state, &mut fresh, 0, 0);
            let fresh_in_px =
                sample_slider_row(fresh.surface.as_ref().expect("surf"), &in_hit_reset);
            assert_eq!(
                reset_in_px, fresh_in_px,
                "preset={preset} lang={lang:?}: reset Control Center recording slider must match fresh default"
            );
        }
    }

    theme::apply_preset("frost");
}
