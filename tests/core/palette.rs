use frostbar::core::apps::AppShortcut;
use frostbar::core::i18n::Lang;
use frostbar::core::palette::{
    build_entries, build_entries_with_extras, fuzzy_score, parse_query, PaletteAction, PaletteMode,
    MAX_PALETTE_ITEMS,
};
use frostbar::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};

fn sample_state() -> WmState {
    WmState {
        connected: true,
        monitors: vec![WmMonitor {
            id: "1".into(),
            device_name: "\\\\.\\DISPLAY1".into(),
            workspaces: vec![
                WmWorkspace {
                    name: "1".into(),
                    display_name: Some("Main".into()),
                    is_displayed: true,
                    windows: vec![
                        WmWindow {
                            handle: 11,
                            title: "Visual Studio Code".into(),
                            process_name: "Code.exe".into(),
                            ..Default::default()
                        },
                        WmWindow {
                            handle: 22,
                            title: "Spotify".into(),
                            process_name: "Spotify.exe".into(),
                            is_minimized: true,
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                WmWorkspace {
                    name: "2".into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }],
        ..Default::default()
    }
}

#[test]
fn prefix_parsing_selects_mode_and_strips_marker() {
    assert_eq!(parse_query(">term"), (PaletteMode::Commands, "term"));
    assert_eq!(parse_query(" # ws "), (PaletteMode::Workspaces, "ws"));
    assert_eq!(parse_query("!wt -v"), (PaletteMode::Shell, "wt -v"));
    assert_eq!(parse_query("note"), (PaletteMode::All, "note"));
}

#[test]
fn fuzzy_score_handles_unicode_prefix_consecutive_and_misses() {
    assert_eq!(fuzzy_score("", "Anything"), Some((0, Vec::new())));
    assert_eq!(fuzzy_score("abc", "abc"), Some((32, vec![0, 1, 2])));
    assert_eq!(fuzzy_score("hn", "Hà Nội"), Some((16, vec![0, 3])));
    assert_eq!(fuzzy_score("xyz", "terminal"), None);
    assert_eq!(
        fuzzy_score("WIN", "windows").map(|(s, _)| s > 0),
        Some(true)
    );
}

#[test]
fn prefix_match_ranks_above_scattered_match() {
    let (prefix, idx) = fuzzy_score("wa", "Wallpapers").unwrap();
    let (scattered, _) = fuzzy_score("wa", "Toggle Wallpapers").unwrap();
    assert_eq!(idx, vec![0, 1]);
    assert_eq!(prefix, 18);
    assert_eq!(scattered, 11);
    assert!(prefix > scattered);
}

#[test]
fn window_entries_carry_min_badge_and_focus_action() {
    let st = sample_state();

    let minimized = build_entries("spot", &st, Lang::En);
    assert_eq!(minimized.len(), 1);
    assert_eq!(minimized[0].title, "Spotify");
    assert_eq!(minimized[0].badge, "MIN");
    assert_eq!(minimized[0].action, PaletteAction::FocusWindow(22));

    let normal = build_entries("visual", &st, Lang::En);
    assert_eq!(normal.len(), 1);
    assert_eq!(normal[0].badge, "1");
    assert_eq!(normal[0].action, PaletteAction::FocusWindow(11));
}

#[test]
fn workspace_entries_focus_by_workspace_name() {
    let st = sample_state();
    let entries = build_entries("#main", &st, Lang::En);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "Main");
    assert_eq!(entries[0].badge, "WS");
    assert_eq!(entries[0].action, PaletteAction::FocusWorkspace("1".into()));
}

#[test]
fn command_mode_filters_and_localizes() {
    let st = sample_state();
    let en = build_entries(">full", &st, Lang::En);
    assert!(en.iter().all(|e| e.mode == PaletteMode::Commands));
    assert_eq!(en[0].title, "Toggle fullscreen");

    let vi = build_entries(">hình", &st, Lang::Vi);
    assert!(vi.iter().any(|e| e.title == "Mở hình nền"));
    assert!(vi.iter().all(|e| e.mode == PaletteMode::Commands));
}

#[test]
fn entries_are_capped_at_max_items() {
    let mut ws = WmWorkspace {
        name: "1".into(),
        ..Default::default()
    };
    for i in 0..60 {
        ws.windows.push(WmWindow {
            handle: i,
            title: format!("Window {i:02}"),
            process_name: "app.exe".into(),
            ..Default::default()
        });
    }
    let st = WmState {
        connected: true,
        monitors: vec![WmMonitor {
            id: "1".into(),
            workspaces: vec![ws],
            ..Default::default()
        }],
        ..Default::default()
    };
    let entries = build_entries("", &st, Lang::En);
    assert_eq!(entries.len(), MAX_PALETTE_ITEMS);
}

#[test]
fn shell_mode_returns_single_exec_entry() {
    let st = sample_state();
    let shell = build_entries("!wt", &st, Lang::En);
    assert_eq!(shell.len(), 1);
    assert_eq!(shell[0].mode, PaletteMode::Shell);
    assert_eq!(shell[0].title, "wt");
    assert_eq!(shell[0].action, PaletteAction::ShellExec("wt".into()));
    assert!(build_entries("!   ", &st, Lang::En).is_empty());
}

#[test]
fn clamp_palette_scroll_keeps_selection_in_window() {
    use frostbar::ui::popups::palette::clamp_palette_scroll;
    assert_eq!(clamp_palette_scroll(0, 0, 0, 8), 0);
    assert_eq!(clamp_palette_scroll(2, 3, 5, 8), 0);
    assert_eq!(clamp_palette_scroll(0, 2, 12, 0), 0);
    assert_eq!(clamp_palette_scroll(7, 0, 12, 8), 0);
    assert_eq!(clamp_palette_scroll(8, 0, 12, 8), 1);
    assert_eq!(clamp_palette_scroll(11, 0, 12, 8), 4);
    assert_eq!(clamp_palette_scroll(20, 0, 12, 8), 4);
    assert_eq!(clamp_palette_scroll(1, 4, 12, 8), 1);
    assert_eq!(clamp_palette_scroll(5, 99, 12, 8), 4);
}

#[test]
fn calc_mode_evaluates_expression_into_copy_action() {
    let st = sample_state();
    assert_eq!(parse_query("=2+3*4"), (PaletteMode::Calc, "2+3*4"));
    let entries = build_entries("=2+3*4", &st, Lang::En);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].title, "= 14");
    assert_eq!(
        entries[0].subtitle,
        "hex: 0xE · bin: 0b1110 · Enter to copy"
    );
    assert_eq!(entries[0].badge, "CALC");
    assert_eq!(entries[0].action, PaletteAction::CopyText("14".into()));

    let vi = build_entries("=2+3*4", &st, Lang::Vi);
    assert_eq!(vi.len(), 1);
    assert_eq!(vi[0].subtitle, "hex: 0xE · bin: 0b1110 · Enter để sao chép");
}

#[test]
fn clipboard_mode_filters_and_preserves_recency_order() {
    let st = sample_state();
    let clips = vec![
        "foo recent".to_string(),
        "bar foo older".to_string(),
        "unrelated note".to_string(),
    ];
    assert_eq!(parse_query("@foo"), (PaletteMode::Clipboard, "foo"));
    let filtered = build_entries_with_extras("@foo", &st, Lang::En, &[], &clips);
    assert_eq!(filtered.len(), 2);
    assert!(filtered.iter().all(|e| e.badge == "CLIP"));
    assert_eq!(
        filtered[0].action,
        PaletteAction::CopyText("foo recent".into())
    );
    assert_eq!(
        filtered[0].subtitle,
        format!("{} chars", "foo recent".chars().count())
    );

    let all = build_entries_with_extras("@", &st, Lang::En, &[], &clips);
    assert_eq!(all.len(), 3);
    assert_eq!(all[0].action, PaletteAction::CopyText("foo recent".into()));
    assert_eq!(
        all[1].action,
        PaletteAction::CopyText("bar foo older".into())
    );
    assert_eq!(
        all[2].action,
        PaletteAction::CopyText("unrelated note".into())
    );
}

#[test]
fn all_mode_ranks_start_menu_app_below_identical_open_window() {
    let mut st = sample_state();
    st.monitors[0].workspaces[0].windows.push(WmWindow {
        handle: 33,
        title: "Notepad".into(),
        process_name: "notepad.exe".into(),
        ..Default::default()
    });
    let apps = vec![AppShortcut {
        name: "Notepad".into(),
        path: std::path::PathBuf::from(r"C:\Start Menu\Notepad.lnk"),
    }];
    let entries = build_entries_with_extras("notepad", &st, Lang::En, &apps, &[]);
    let win_idx = entries
        .iter()
        .position(|e| e.action == PaletteAction::FocusWindow(33))
        .expect("window entry present");
    let app_idx = entries
        .iter()
        .position(|e| e.action == PaletteAction::LaunchApp(apps[0].path.clone()))
        .expect("app entry present");
    assert!(win_idx < app_idx);
    assert_eq!(entries[app_idx].badge, "APP");
    assert_eq!(entries[app_idx].subtitle, "Start Menu");
}

#[test]
fn theme_command_sets_theme_action() {
    let st = sample_state();
    let entries = build_entries("> theme nord", &st, Lang::En);
    assert!(
        entries
            .iter()
            .any(|e| e.action == PaletteAction::SetTheme("nord".into())),
        "missing Theme: Nord command"
    );
}

#[test]
fn v05_wm_commands_are_discoverable_in_en_and_vi() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    let cases = [
        (
            ">Toggle scratchpad",
            ">Ẩn hiện scratchpad",
            WmCommand::ToggleScratchpad,
        ),
        (
            ">Move to scratchpad",
            ">Đưa vào scratchpad",
            WmCommand::MoveToScratchpad,
        ),
        (">Cycle layout", ">Đổi kiểu bố cục", WmCommand::CycleLayout),
        (">Swap master", ">Đổi cửa sổ chính", WmCommand::SwapMaster),
        (">Balance tree", ">Cân bằng bố cục", WmCommand::BalanceTree),
    ];
    for (en_q, vi_q, expected) in cases {
        let en = build_entries(en_q, &st, Lang::En);
        assert!(
            en.iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing EN palette command for {en_q}"
        );
        let vi = build_entries(vi_q, &st, Lang::Vi);
        assert!(
            vi.iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing VI palette command for {vi_q}"
        );
    }
}

#[test]
fn vi_palette_matches_english_command_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    let sticky = build_entries("> sticky", &st, Lang::Vi);
    assert!(sticky
        .iter()
        .any(|e| e.action == PaletteAction::WmCmd(WmCommand::ToggleSticky)));
    let theme = build_entries("> theme nord", &st, Lang::Vi);
    assert!(theme
        .iter()
        .any(|e| e.action == PaletteAction::SetTheme("nord".into())));
}

#[test]
fn glass_presets_variants_and_tones_discoverable_en_and_vi() {
    let st = sample_state();
    for (en_q, vi_q, expected) in [
        (
            ">Liquid Glass (Apple)",
            ">Liquid Glass (Apple)",
            PaletteAction::SetTheme("liquid-glass".into()),
        ),
        (
            ">Glass: Clear",
            ">Kính: Clear",
            PaletteAction::SetGlassVariant("clear".into()),
        ),
        (
            ">Glass: Regular",
            ">Kính: Regular",
            PaletteAction::SetGlassVariant("regular".into()),
        ),
        (
            ">Glass: Tinted",
            ">Kính: Tinted",
            PaletteAction::SetGlassVariant("tinted".into()),
        ),
        (
            ">Glass Tone: Auto",
            ">Tông kính: Tự động",
            PaletteAction::SetGlassAppearance("auto".into()),
        ),
        (
            ">Glass Tone: Light",
            ">Tông kính: Sáng",
            PaletteAction::SetGlassAppearance("light".into()),
        ),
        (
            ">Glass Tone: Dark",
            ">Tông kính: Tối",
            PaletteAction::SetGlassAppearance("dark".into()),
        ),
    ] {
        assert!(
            build_entries(en_q, &st, Lang::En)
                .iter()
                .any(|e| e.action == expected),
            "missing EN palette item for {en_q}"
        );
        assert!(
            build_entries(vi_q, &st, Lang::Vi)
                .iter()
                .any(|e| e.action == expected),
            "missing VI palette item for {vi_q}"
        );
    }
}

#[test]
fn palette_pick_color_entries_match_en_and_vi_aliases() {
    let st = sample_state();
    let hex_act = PaletteAction::WmCmd(frostbar::wm::WmCommand::PickColor { rgb: false });
    let rgb_act = PaletteAction::WmCmd(frostbar::wm::WmCommand::PickColor { rgb: true });
    for (lang, q) in [
        (Lang::En, ">color"),
        (Lang::En, ">eyedropper"),
        (Lang::Vi, ">color"),
        (Lang::Vi, ">lay mau"),
        (Lang::Vi, ">màu"),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(|e| e.action == hex_act),
            "missing hex pick-color for {lang:?} {q}"
        );
        assert!(
            entries.iter().any(|e| e.action == rgb_act),
            "missing rgb pick-color for {lang:?} {q}"
        );
    }
    assert_eq!(
        frostbar::core::i18n::format_color_picked(Lang::En, "#123456"),
        "Copied color: #123456"
    );
    assert_eq!(
        frostbar::core::i18n::format_color_picked(Lang::Vi, "#123456"),
        "Đã chép màu: #123456"
    );
}

#[test]
fn palette_monitor_commands_match_en_and_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    let expected = [
        WmCommand::FocusMonitor { next: true },
        WmCommand::FocusMonitor { next: false },
        WmCommand::MoveToMonitor {
            next: true,
            follow: true,
        },
        WmCommand::MoveToMonitor {
            next: false,
            follow: true,
        },
    ];
    for (lang, q) in [
        (Lang::En, ">monitor"),
        (Lang::Vi, ">monitor"),
        (Lang::Vi, ">man hinh"),
    ] {
        let entries = build_entries(q, &st, lang);
        for cmd in &expected {
            assert!(
                entries
                    .iter()
                    .any(|e| e.action == PaletteAction::WmCmd(cmd.clone())),
                "missing {cmd:?} for {lang:?} {q}"
            );
        }
    }
}

#[test]
fn palette_audio_cycle_and_mute_match_en_and_vi_aliases() {
    use frostbar::core::i18n::{audio_mute_msg, audio_single_output_msg, format_audio_switched};
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected) in [
        (Lang::En, ">audio next", WmCommand::CycleAudioOutput),
        (Lang::Vi, ">audio next", WmCommand::CycleAudioOutput),
        (Lang::Vi, ">doi loa", WmCommand::CycleAudioOutput),
        (Lang::En, ">mute", WmCommand::ToggleMute),
        (Lang::Vi, ">mute", WmCommand::ToggleMute),
        (Lang::Vi, ">tat tieng", WmCommand::ToggleMute),
        (Lang::En, ">mic mute", WmCommand::ToggleMicMute),
        (Lang::Vi, ">tat mic", WmCommand::ToggleMicMute),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
    assert_eq!(
        format_audio_switched(Lang::En, "Headset"),
        "Audio output: Headset"
    );
    assert_eq!(
        format_audio_switched(Lang::Vi, "Headset"),
        "Đã chuyển loa: Headset"
    );
    assert_eq!(audio_mute_msg(Lang::En, true), "Audio muted");
    assert_eq!(audio_mute_msg(Lang::En, false), "Audio unmuted");
    assert_eq!(audio_mute_msg(Lang::Vi, true), "Đã tắt tiếng");
    assert_eq!(audio_mute_msg(Lang::Vi, false), "Đã bật tiếng");
    assert_eq!(audio_single_output_msg(Lang::En), "No other audio output");
    assert_eq!(
        audio_single_output_msg(Lang::Vi),
        "Không có thiết bị âm thanh khác"
    );
}

#[test]
fn palette_media_quick_commands_match_en_and_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected) in [
        (Lang::En, ">media", WmCommand::MediaToggle),
        (Lang::En, ">media", WmCommand::MediaNext),
        (Lang::En, ">media", WmCommand::MediaPrev),
        (Lang::En, ">play", WmCommand::MediaToggle),
        (Lang::En, ">pause", WmCommand::MediaToggle),
        (Lang::Vi, ">phat nhac", WmCommand::MediaToggle),
        (Lang::En, ">next track", WmCommand::MediaNext),
        (Lang::Vi, ">bai tiep", WmCommand::MediaNext),
        (Lang::En, ">prev track", WmCommand::MediaPrev),
        (Lang::Vi, ">bai truoc", WmCommand::MediaPrev),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
    let vi_entries = build_entries(">media", &st, Lang::Vi);
    assert!(vi_entries.iter().any(|e| e.title == "Nhạc: Phát/Tạm dừng"));
    assert!(vi_entries.iter().any(|e| e.title == "Nhạc: Bài tiếp"));
    assert!(vi_entries.iter().any(|e| e.title == "Nhạc: Bài trước"));
    let en_entries = build_entries(">media", &st, Lang::En);
    assert!(en_entries.iter().any(|e| e.title == "Media: Play/Pause"));
    assert!(en_entries.iter().any(|e| e.title == "Media: Next track"));
    assert!(en_entries
        .iter()
        .any(|e| e.title == "Media: Previous track"));
}

#[test]
fn palette_brightness_commands_match_dynamic_and_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected) in [
        (Lang::En, ">brightness 42", WmCommand::SetBrightness(42)),
        (Lang::Vi, ">brightness +15", WmCommand::AdjustBrightness(15)),
        (Lang::En, ">brightness", WmCommand::AdjustBrightness(10)),
        (Lang::En, ">brightness", WmCommand::AdjustBrightness(-10)),
        (Lang::En, ">brightness", WmCommand::SetBrightness(50)),
        (Lang::En, ">brightness", WmCommand::SetBrightness(100)),
        (Lang::Vi, ">do sang", WmCommand::AdjustBrightness(10)),
        (Lang::En, ">do sang", WmCommand::SetBrightness(50)),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
    let dyn_en = build_entries(">brightness 42", &st, Lang::En);
    assert_eq!(dyn_en[0].title, "Set display brightness: 42");
    let dyn_vi = build_entries(">brightness 42", &st, Lang::Vi);
    assert_eq!(dyn_vi[0].title, "Đặt độ sáng màn hình: 42");
    assert!(build_entries(">brightness 150", &st, Lang::En).iter().all(
        |e| !matches!(e.action, PaletteAction::WmCmd(WmCommand::SetBrightness(v)) if v == 150)
    ));
    assert!(build_entries(">do sang", &st, Lang::Vi)
        .iter()
        .any(|e| e.title == "Độ sáng +10%"));
}

#[test]
fn palette_system_toggle_commands_match_en_and_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected) in [
        (Lang::En, ">toggle-caffeine", WmCommand::ToggleCaffeine),
        (Lang::Vi, ">giu sang", WmCommand::ToggleCaffeine),
        (Lang::En, ">dnd", WmCommand::ToggleDnd),
        (Lang::Vi, ">khong lam phien", WmCommand::ToggleDnd),
        (Lang::En, ">toggle-bluetooth", WmCommand::ToggleBluetooth),
        (Lang::Vi, ">bluetooth", WmCommand::ToggleBluetooth),
        (Lang::En, ">dark mode", WmCommand::ToggleTheme),
        (Lang::Vi, ">sang toi", WmCommand::ToggleTheme),
        (Lang::En, ">screenshot", WmCommand::Screenshot),
        (Lang::Vi, ">chup man hinh", WmCommand::Screenshot),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
    assert!(build_entries(">screenshot", &st, Lang::Vi)
        .iter()
        .any(|e| e.title == "Hệ thống: Chụp màn hình"));
    assert!(build_entries(">toggle-theme", &st, Lang::En)
        .iter()
        .any(|e| e.title == "System: Toggle Dark/Light"));
}

#[test]
fn palette_system_utility_commands_match_en_and_vi_aliases() {
    use frostbar::ui::PowerOp;
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected) in [
        (
            Lang::En,
            ">open-notifications",
            WmCommand::OpenNotifications,
        ),
        (Lang::Vi, ">thong bao", WmCommand::OpenNotifications),
        (Lang::En, ">open-settings", WmCommand::OpenSettings),
        (Lang::Vi, ">cai dat", WmCommand::OpenSettings),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
    assert!(build_entries(">open-notifications", &st, Lang::Vi)
        .iter()
        .any(|e| e.title == "Hệ thống: Thông báo"));
    assert!(build_entries(">open-settings", &st, Lang::En)
        .iter()
        .any(|e| e.title == "System: Settings"));
    for (lang, q, title) in [
        (Lang::En, ">lock-workstation", "Power: Lock"),
        (Lang::Vi, ">khoa may", "Nguồn: Khóa máy"),
    ] {
        let locks: Vec<_> = build_entries(q, &st, lang)
            .into_iter()
            .filter(|e| e.action == PaletteAction::SysPower(PowerOp::Lock))
            .collect();
        assert_eq!(locks.len(), 1, "expected 1 lock entry for {lang:?} {q}");
        assert_eq!(locks[0].title, title);
    }
}

#[test]
fn palette_volume_commands_match_prefix_and_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    let en_dyn = build_entries(">volume 75%", &st, Lang::En);
    assert_eq!(en_dyn[0].title, "Set audio volume: 75%");
    assert_eq!(
        en_dyn[0].action,
        PaletteAction::WmCmd(WmCommand::SetVolume(75))
    );
    let vi_dyn = build_entries(">volume +10", &st, Lang::Vi);
    assert_eq!(vi_dyn[0].title, "Đặt âm lượng: +10");
    assert_eq!(
        vi_dyn[0].action,
        PaletteAction::WmCmd(WmCommand::AdjustVolume(10))
    );
    assert!(!build_entries(">volume 150", &st, Lang::En)
        .iter()
        .any(|e| matches!(e.action, PaletteAction::WmCmd(WmCommand::SetVolume(150)))));

    for (lang, q, expected) in [
        (Lang::En, ">volume +10%", WmCommand::AdjustVolume(10)),
        (Lang::Vi, ">am luong", WmCommand::AdjustVolume(10)),
        (Lang::Vi, ">am luong", WmCommand::AdjustVolume(-10)),
        (Lang::En, ">volume 50%", WmCommand::SetVolume(50)),
        (Lang::Vi, ">am luong", WmCommand::SetVolume(100)),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone())),
            "missing {expected:?} for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_power_plan_next_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">power-plan-next", "System: Next power plan"),
        (Lang::En, ">power next", "System: Next power plan"),
        (Lang::En, ">cycle power", "System: Next power plan"),
        (Lang::Vi, ">power-plan-next", "Hệ thống: Đổi chế độ pin"),
        (Lang::Vi, ">doi che do pin", "Hệ thống: Đổi chế độ pin"),
        (Lang::Vi, ">che do nguon", "Hệ thống: Đổi chế độ pin"),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(|e| {
                e.action == PaletteAction::WmCmd(WmCommand::CyclePowerPlan) && e.title == title
            }),
            "missing CyclePowerPlan ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_wallpaper_cycle_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title, cmd) in [
        (
            Lang::En,
            ">wallpaper-next",
            "Wallpaper: Next",
            WmCommand::NextWallpaper,
        ),
        (
            Lang::En,
            ">wallpaper next",
            "Wallpaper: Next",
            WmCommand::NextWallpaper,
        ),
        (
            Lang::Vi,
            ">wallpaper-next",
            "Hình nền: Kế tiếp",
            WmCommand::NextWallpaper,
        ),
        (
            Lang::Vi,
            ">doi hinh nen",
            "Hình nền: Kế tiếp",
            WmCommand::NextWallpaper,
        ),
        (
            Lang::En,
            ">wallpaper-random",
            "Wallpaper: Random",
            WmCommand::RandomWallpaper,
        ),
        (
            Lang::En,
            ">wallpaper random",
            "Wallpaper: Random",
            WmCommand::RandomWallpaper,
        ),
        (
            Lang::Vi,
            ">wallpaper-random",
            "Hình nền: Ngẫu nhiên",
            WmCommand::RandomWallpaper,
        ),
        (
            Lang::Vi,
            ">hinh nen ngau nhien",
            "Hình nền: Ngẫu nhiên",
            WmCommand::RandomWallpaper,
        ),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(cmd.clone()) && e.title == title),
            "missing {cmd:?} ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_glass_cycle_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title, cmd) in [
        (
            Lang::En,
            ">glass-variant-next",
            "Glass: Next variant",
            WmCommand::CycleGlassVariant,
        ),
        (
            Lang::En,
            ">glass next",
            "Glass: Next variant",
            WmCommand::CycleGlassVariant,
        ),
        (
            Lang::Vi,
            ">glass-variant-next",
            "Kính: Đổi kiểu kế",
            WmCommand::CycleGlassVariant,
        ),
        (
            Lang::Vi,
            ">doi kieu kinh",
            "Kính: Đổi kiểu kế",
            WmCommand::CycleGlassVariant,
        ),
        (
            Lang::En,
            ">glass-appearance-next",
            "Glass: Next appearance",
            WmCommand::CycleGlassAppearance,
        ),
        (
            Lang::En,
            ">appearance next",
            "Glass: Next appearance",
            WmCommand::CycleGlassAppearance,
        ),
        (
            Lang::Vi,
            ">glass-appearance-next",
            "Kính: Đổi tông sáng/tối",
            WmCommand::CycleGlassAppearance,
        ),
        (
            Lang::Vi,
            ">doi tong kinh",
            "Kính: Đổi tông sáng/tối",
            WmCommand::CycleGlassAppearance,
        ),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(cmd.clone()) && e.title == title),
            "missing {cmd:?} ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_theme_cycle_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">theme-next", "Theme: Next preset"),
        (Lang::En, ">theme next", "Theme: Next preset"),
        (Lang::En, ">cycle theme", "Theme: Next preset"),
        (Lang::Vi, ">theme-next", "Giao diện: Đổi preset kế"),
        (Lang::Vi, ">doi preset", "Giao diện: Đổi preset kế"),
        (Lang::Vi, ">doi theme", "Giao diện: Đổi preset kế"),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(|e| {
                e.action == PaletteAction::WmCmd(WmCommand::CycleTheme) && e.title == title
            }),
            "missing CycleTheme ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_lang_toggle_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">lang-toggle", "Language: Toggle EN/VI"),
        (Lang::En, ">toggle lang", "Language: Toggle EN/VI"),
        (Lang::En, ">switch language", "Language: Toggle EN/VI"),
        (Lang::Vi, ">lang-toggle", "Ngôn ngữ: Đổi EN/VI"),
        (Lang::Vi, ">doi ngon ngu", "Ngôn ngữ: Đổi EN/VI"),
        (Lang::Vi, ">ngon ngu", "Ngôn ngữ: Đổi EN/VI"),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(|e| {
                e.action == PaletteAction::WmCmd(WmCommand::ToggleLanguage) && e.title == title
            }),
            "missing ToggleLanguage ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_open_media_matches_en_vi_aliases() {
    use frostbar::ui::PopupKind;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">open-media", "Open Media"),
        (Lang::En, ">media player", "Open Media"),
        (Lang::Vi, ">open-media", "Mở Trình phát nhạc"),
        (Lang::Vi, ">trinh phat nhac", "Mở Trình phát nhạc"),
        (Lang::Vi, ">nhac", "Mở Trình phát nhạc"),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(|e| {
                e.action == PaletteAction::OpenPopup(PopupKind::Media) && e.title == title
            }),
            "missing OpenPopup(Media) ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_refresh_state_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">refresh-state", "System: Refresh state"),
        (Lang::En, ">refresh state", "System: Refresh state"),
        (Lang::Vi, ">refresh-state", "Hệ thống: Làm mới trạng thái"),
        (
            Lang::Vi,
            ">lam moi trang thai",
            "Hệ thống: Làm mới trạng thái",
        ),
        (
            Lang::Vi,
            ">cap nhat trang thai",
            "Hệ thống: Làm mới trạng thái",
        ),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(
                |e| e.action == PaletteAction::WmCmd(WmCommand::RefreshState) && e.title == title
            ),
            "missing RefreshState ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_switch_windows_and_open_config_match_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (
            Lang::En,
            ">switch-windows",
            "System: Switch to Windows mode",
        ),
        (Lang::En, ">windows mode", "System: Switch to Windows mode"),
        (
            Lang::Vi,
            ">switch-windows",
            "Hệ thống: Chuyển sang chế độ Windows",
        ),
        (
            Lang::Vi,
            ">che do windows",
            "Hệ thống: Chuyển sang chế độ Windows",
        ),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries.iter().any(
                |e| e.action == PaletteAction::WmCmd(WmCommand::SwitchWindows) && e.title == title
            ),
            "missing SwitchWindows ({title}) for {lang:?} {q}"
        );
    }
    for (lang, q, title) in [
        (Lang::En, ">open-config", "Open config.json"),
        (Lang::Vi, ">open-config", "Mở file cấu hình config.json"),
        (Lang::Vi, ">cau hinh", "Mở file cấu hình config.json"),
    ] {
        let entries = build_entries(q, &st, lang);
        let cfg_matches: Vec<_> = entries
            .iter()
            .filter(|e| e.action == PaletteAction::OpenConfig && e.title == title)
            .collect();
        assert_eq!(
            cfg_matches.len(),
            1,
            "expected single OpenConfig ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_snap_floating_presets_match_en_vi_and_exact_prefix() {
    use frostbar::wm::tree::SnapPreset;
    use frostbar::wm::WmCommand;
    let st = sample_state();
    let all_presets = [
        SnapPreset::Left,
        SnapPreset::Right,
        SnapPreset::TopLeft,
        SnapPreset::TopRight,
        SnapPreset::BottomLeft,
        SnapPreset::BottomRight,
        SnapPreset::Center,
        SnapPreset::Pip,
    ];

    for (lang, q) in [
        (Lang::En, ">snap"),
        (Lang::Vi, ">snap"),
        (Lang::En, ">can cua so"),
        (Lang::Vi, ">can cua so"),
    ] {
        let entries = build_entries(q, &st, lang);
        for preset in all_presets {
            assert!(
                entries
                    .iter()
                    .any(|e| e.action == PaletteAction::WmCmd(WmCommand::SnapFloating(preset))),
                "missing {preset:?} for {lang:?} {q}"
            );
        }
    }

    for preset in all_presets {
        let q = format!(">snap {}", preset.as_str());
        for lang in [Lang::En, Lang::Vi] {
            let entries = build_entries(&q, &st, lang);
            let matches: Vec<_> = entries
                .iter()
                .filter(|e| e.action == PaletteAction::WmCmd(WmCommand::SnapFloating(preset)))
                .collect();
            assert_eq!(
                matches.len(),
                1,
                "expected single exact match for {preset:?} ({lang:?})"
            );
            assert_eq!(matches[0].score, i32::MAX);
        }
    }

    for lang in [Lang::En, Lang::Vi] {
        let corners = build_entries(">goc", &st, lang);
        for preset in [
            SnapPreset::TopLeft,
            SnapPreset::TopRight,
            SnapPreset::BottomLeft,
            SnapPreset::BottomRight,
            SnapPreset::Pip,
        ] {
            assert!(
                corners
                    .iter()
                    .any(|e| e.action == PaletteAction::WmCmd(WmCommand::SnapFloating(preset))),
                "missing corner/pip {preset:?} for >goc ({lang:?})"
            );
        }
        let pip = build_entries(">pip", &st, lang);
        assert!(pip
            .iter()
            .any(|e| e.action == PaletteAction::WmCmd(WmCommand::SnapFloating(SnapPreset::Pip))));
    }
}

#[test]
fn palette_bar_autohide_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">toggle-bar-autohide", "Bar: Toggle auto-hide"),
        (Lang::En, ">autohide", "Bar: Toggle auto-hide"),
        (Lang::En, ">auto-hide", "Bar: Toggle auto-hide"),
        (Lang::Vi, ">toggle-bar-autohide", "Thanh bar: Bật/tắt tự ẩn"),
        (Lang::Vi, ">tu an thanh bar", "Thanh bar: Bật/tắt tự ẩn"),
        (Lang::Vi, ">an thanh bar", "Thanh bar: Bật/tắt tự ẩn"),
    ] {
        let entries = build_entries(q, &st, lang);
        let matches: Vec<_> = entries
            .iter()
            .filter(|e| {
                e.action == PaletteAction::WmCmd(WmCommand::ToggleBarAutohide) && e.title == title
            })
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "expected single ToggleBarAutohide ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_launch_startup_matches_en_vi_aliases() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, title) in [
        (Lang::En, ">launch-startup", "WM: Launch startup apps"),
        (Lang::En, ">launch startup", "WM: Launch startup apps"),
        (Lang::En, ">startup apps", "WM: Launch startup apps"),
        (Lang::Vi, ">launch-startup", "WM: Mở ứng dụng khởi động"),
        (
            Lang::Vi,
            ">mo ung dung khoi dong",
            "WM: Mở ứng dụng khởi động",
        ),
        (Lang::Vi, ">khoi dong", "WM: Mở ứng dụng khởi động"),
    ] {
        let entries = build_entries(q, &st, lang);
        let matches: Vec<_> = entries
            .iter()
            .filter(|e| {
                e.action == PaletteAction::WmCmd(WmCommand::LaunchStartupApps) && e.title == title
            })
            .collect();
        assert_eq!(
            matches.len(),
            1,
            "expected single LaunchStartupApps ({title}) for {lang:?} {q}"
        );
    }
}

#[test]
fn palette_f38_monitor_workspace_commands_match_en_vi_without_spot_collision() {
    use frostbar::wm::WmCommand;
    let st = sample_state();
    for (lang, q, expected, title) in [
        (
            Lang::En,
            ">swap-monitors",
            WmCommand::SwapMonitorWorkspaces { next: true },
            "Monitor: Swap active workspaces",
        ),
        (
            Lang::En,
            ">monitor",
            WmCommand::SwapMonitorWorkspaces { next: true },
            "Monitor: Swap active workspaces",
        ),
        (
            Lang::Vi,
            ">hoan doi man hinh",
            WmCommand::SwapMonitorWorkspaces { next: true },
            "Màn hình: Hoán đổi workspace đang mở",
        ),
        (
            Lang::En,
            ">move-workspace-to-monitor next",
            WmCommand::MoveWorkspaceToMonitor { next: true },
            "Monitor: Move workspace next",
        ),
        (
            Lang::Vi,
            ">chuyen workspace man ke",
            WmCommand::MoveWorkspaceToMonitor { next: true },
            "Màn hình: Chuyển workspace sang màn kế",
        ),
        (
            Lang::En,
            ">move-workspace-to-monitor prev",
            WmCommand::MoveWorkspaceToMonitor { next: false },
            "Monitor: Move workspace prev",
        ),
        (
            Lang::Vi,
            ">chuyen workspace man truoc",
            WmCommand::MoveWorkspaceToMonitor { next: false },
            "Màn hình: Chuyển workspace sang màn trước",
        ),
    ] {
        let entries = build_entries(q, &st, lang);
        assert!(
            entries
                .iter()
                .any(|e| e.action == PaletteAction::WmCmd(expected.clone()) && e.title == title),
            "missing {expected:?} ({title}) for {lang:?} {q}"
        );
    }

    // Ensure `spot` in All mode still matches only Spotify (no fuzzy regression).
    let spot = build_entries("spot", &st, Lang::En);
    assert_eq!(spot.len(), 1);
    assert_eq!(spot[0].title, "Spotify");
}

#[test]
fn palette_wave1_auto_calc_settings_web_custom_and_frecency() {
    use frostbar::core::config::{PaletteBookmark, PaletteCustomCommand};
    use frostbar::core::palette::{
        build_entries_full, frecency_key, PaletteContext, PaletteFrecency,
    };
    use std::collections::BTreeMap;

    let st = sample_state();
    let bms = [PaletteBookmark {
        name: "Rust Docs".into(),
        url: "https://doc.rust-lang.org".into(),
        keyword: "rs".into(),
    }];
    let ccs = [PaletteCustomCommand {
        name: "Flush DNS".into(),
        command: "ipconfig /flushdns".into(),
        subtitle: "network".into(),
        admin: true,
    }];
    let mut aliases = BTreeMap::new();
    aliases.insert("g".into(), "?".into());

    let mut frec = PaletteFrecency::default();
    let now = 1_700_000_000u64;
    let bm_action = PaletteAction::OpenTarget("https://doc.rust-lang.org".into());
    let key = frecency_key(&bm_action).expect("frecency key");
    frec.record_use(&key, now);
    frec.record_use(&key, now);

    let ctx = PaletteContext {
        bookmarks: &bms,
        aliases: Some(&aliases),
        custom_commands: &ccs,
        search_url: "https://www.google.com/search?q={query}",
        frecency: Some(&frec),
        now_unix: now,
        ..Default::default()
    };

    // Auto-calc in All mode without `=`
    let calc = build_entries_full("sqrt(144)+0xff", &st, Lang::En, &ctx);
    assert_eq!(calc[0].badge, "CALC");
    assert_eq!(calc[0].title, "= 267");

    // Plain number `1` must NOT trigger auto-calc
    let num = build_entries_full("1", &st, Lang::En, &ctx);
    assert!(!num.iter().any(|e| e.badge == "CALC"));

    // `$` Windows Settings mode
    assert_eq!(parse_query("$ display"), (PaletteMode::Settings, "display"));
    let set = build_entries_full("$ display", &st, Lang::En, &ctx);
    assert!(set
        .iter()
        .any(|e| e.action == PaletteAction::OpenTarget("ms-settings:display".into())));

    // Alias `g` -> `?` web search
    let web = build_entries_full("g rust lang", &st, Lang::En, &ctx);
    assert_eq!(web.len(), 1);
    assert_eq!(web[0].mode, PaletteMode::Web);
    assert_eq!(
        web[0].action,
        PaletteAction::OpenTarget("https://www.google.com/search?q=rust%20lang".into())
    );

    // Web search fallback when nothing matches in All mode
    let fb = build_entries_full("zzzzunmatchedquery", &st, Lang::En, &ctx);
    assert_eq!(fb.len(), 1);
    assert_eq!(fb[0].badge, "WEB");

    // Bookmark keyword match & custom command
    let bm = build_entries_full("rs", &st, Lang::En, &ctx);
    assert_eq!(bm[0].badge, "BMK");
    assert_eq!(bm[0].action, bm_action);

    let cc = build_entries_full("flush dns", &st, Lang::En, &ctx);
    assert!(cc.iter().any(|e| {
        e.badge == "USER"
            && e.action
                == PaletteAction::CustomExec {
                    command: "ipconfig /flushdns".into(),
                    admin: true,
                }
    }));

    // Empty Recycle Bin command
    let rb = build_entries_full("> recycle bin", &st, Lang::En, &ctx);
    assert!(rb
        .iter()
        .any(|e| e.action == PaletteAction::EmptyRecycleBin));
}

#[test]
fn palette_config_backward_compat_and_normalize() {
    use frostbar::core::config::{default_palette_search_url, Config};

    // Legacy config JSON with only `snippets` gets default Google search_url.
    let legacy: Config =
        serde_json::from_str(r#"{"palette": {"snippets": []}}"#).expect("parse legacy");
    assert_eq!(legacy.palette.search_url, default_palette_search_url());
    assert!(legacy.palette.bookmarks.is_empty());
    assert!(legacy.palette.aliases.is_empty());
    assert!(legacy.palette.custom_commands.is_empty());

    // Invalid search_url falls back to default, and normalize trims/filters entries.
    let mut cfg: Config = serde_json::from_str(
        r#"{
            "palette": {
                "search_url": "ftp://bad-url-without-placeholder",
                "bookmarks": [
                    {"name": " GitHub ", "url": " https://github.com ", "keyword": " GH "},
                    {"name": " ", "url": "https://ignored.example"}
                ],
                "aliases": {
                    " G ": " ? ",
                    " ": "ignored",
                    "empty": "   "
                },
                "custom_commands": [
                    {"name": " Hi ", "command": " cmd /c echo hi ", "subtitle": " demo ", "admin": true},
                    {"name": "Bad", "command": "   "}
                ]
            }
        }"#,
    )
    .expect("parse custom palette");
    cfg.palette.normalize();
    assert_eq!(cfg.palette.search_url, default_palette_search_url());
    assert_eq!(cfg.palette.bookmarks.len(), 1);
    assert_eq!(cfg.palette.bookmarks[0].name, "GitHub");
    assert_eq!(cfg.palette.bookmarks[0].url, "https://github.com");
    assert_eq!(cfg.palette.bookmarks[0].keyword, "gh");
    assert_eq!(cfg.palette.aliases.len(), 1);
    assert_eq!(cfg.palette.aliases.get("g").map(String::as_str), Some("?"));
    assert_eq!(cfg.palette.custom_commands.len(), 1);
    assert_eq!(cfg.palette.custom_commands[0].name, "Hi");
    assert_eq!(cfg.palette.custom_commands[0].command, "cmd /c echo hi");
    assert!(cfg.palette.custom_commands[0].admin);
}
