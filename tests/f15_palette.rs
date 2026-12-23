use frostbar::i18n::Lang;
use frostbar::palette::{
    build_entries, fuzzy_score, parse_query, PaletteAction, PaletteMode, MAX_PALETTE_ITEMS,
};
use frostbar::state::{GlazeMonitor, GlazeState, GlazeWindow, GlazeWorkspace};

fn sample_state() -> GlazeState {
    GlazeState {
        connected: true,
        monitors: vec![GlazeMonitor {
            id: "1".into(),
            device_name: "\\\\.\\DISPLAY1".into(),
            workspaces: vec![
                GlazeWorkspace {
                    name: "1".into(),
                    display_name: Some("Main".into()),
                    is_displayed: true,
                    windows: vec![
                        GlazeWindow {
                            handle: 11,
                            title: "Visual Studio Code".into(),
                            process_name: "Code.exe".into(),
                            ..Default::default()
                        },
                        GlazeWindow {
                            handle: 22,
                            title: "Spotify".into(),
                            process_name: "Spotify.exe".into(),
                            is_minimized: true,
                            ..Default::default()
                        },
                    ],
                    ..Default::default()
                },
                GlazeWorkspace {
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
    let mut ws = GlazeWorkspace {
        name: "1".into(),
        ..Default::default()
    };
    for i in 0..60 {
        ws.windows.push(GlazeWindow {
            handle: i,
            title: format!("Window {i:02}"),
            process_name: "app.exe".into(),
            ..Default::default()
        });
    }
    let st = GlazeState {
        connected: true,
        monitors: vec![GlazeMonitor {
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
    use frostbar::ui::popup_palette::clamp_palette_scroll;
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
