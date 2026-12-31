use frostbar::core::i18n::Lang;
use frostbar::core::palette::{
    build_entries, fuzzy_score, parse_query, PaletteAction, PaletteMode, MAX_PALETTE_ITEMS,
};
use frostbar::core::state::{WmMonitor, WmState, WmWindow, WmWorkspace};
use frostbar::ui::borders::{compute_border_overlay_rect, parse_hex_color, resolve_border_radius};

fn assert_color(input: &str, expected: [u8; 4]) {
    let c = parse_hex_color(input).unwrap_or_else(|| panic!("failed to parse {input:?}"));
    let actual = [c.r, c.g, c.b, c.a];
    let expected: Vec<f32> = expected.iter().map(|v| *v as f32 / 255.0).collect();
    for (a, e) in actual.iter().zip(expected) {
        assert!((a - e).abs() < 0.002, "{input:?}: {a} != {e}");
    }
}

#[test]
fn hex_color_formats_whitespace_and_rejections() {
    assert_color("#112233", [0x11, 0x22, 0x33, 0xff]);
    assert_color("11223344", [0x11, 0x22, 0x33, 0x44]);
    assert_color("  7dcfff  ", [0x7d, 0xcf, 0xff, 0xff]);
    assert_color("#1e293b88", [0x1e, 0x29, 0x3b, 0x88]);
    // 3/4-digit shorthand is not supported by parse_hex_color.
    for invalid in [
        "",
        "#12",
        "#abc",
        "#abcd",
        "#12345",
        "#1234567",
        "#GGGGGG",
        "#12x456",
        "#123456789",
        "#aééa",
        "#aéééa",
        "#+a0000",
        "#+a000000",
    ] {
        assert!(parse_hex_color(invalid).is_none(), "accepted {invalid:?}");
    }
}

#[test]
fn radius_resolution_covers_platform_modes_overrides_and_fallbacks() {
    for win11 in [false, true] {
        let fallback = if win11 { 8.0 } else { 0.0 };
        assert_eq!(resolve_border_radius("auto", None, win11), fallback);
        assert_eq!(resolve_border_radius("square", None, win11), fallback);
        assert_eq!(resolve_border_radius("round", None, win11), fallback);
        assert_eq!(resolve_border_radius("small", None, win11), fallback);
        assert_eq!(resolve_border_radius("broken", None, win11), fallback);
        assert_eq!(resolve_border_radius("-1", None, win11), fallback);
        assert_eq!(resolve_border_radius(" 12.5px ", None, win11), 12.5);
        assert_eq!(resolve_border_radius("auto", Some(3.5), win11), 3.5);
        assert_eq!(resolve_border_radius("12", Some(3.5), win11), 12.0);
    }
}

#[test]
fn overlay_rect_handles_negative_zero_and_large_width() {
    assert_eq!(
        compute_border_overlay_rect([-100, -50, 100, 50], 0, 0),
        (-101, -51, 202, 102)
    );
    assert_eq!(
        compute_border_overlay_rect([-1200, -800, -100, 0], 4, 2),
        (-1206, -806, 1112, 812)
    );
    assert_eq!(
        compute_border_overlay_rect([0, 0, 10, 10], 1_000_000, 0),
        (-1_000_000, -1_000_000, 2_000_010, 2_000_010)
    );
}

#[test]
fn query_parsing_handles_prefixes_whitespace_and_unicode() {
    assert_eq!(
        parse_query("  >  terminal  "),
        (PaletteMode::Commands, "terminal")
    );
    assert_eq!(parse_query(" # nhà "), (PaletteMode::Workspaces, "nhà"));
    assert_eq!(
        parse_query("!echo xin chào"),
        (PaletteMode::Shell, "echo xin chào")
    );
    assert_eq!(parse_query("  café  "), (PaletteMode::All, "café"));
    assert_eq!(parse_query(""), (PaletteMode::All, ""));
}

#[test]
fn fuzzy_matching_scores_and_indices_are_sound() {
    assert_eq!(fuzzy_score("abc", "abc"), Some((32, vec![0, 1, 2])));
    assert!(
        fuzzy_score("wa", "Wallpapers").unwrap().0
            > fuzzy_score("wa", "Toggle Wallpapers").unwrap().0
    );
    assert_eq!(fuzzy_score("hn", "Hà Nội").unwrap().1, vec![0, 3]);
    assert_eq!(fuzzy_score("xyz", "terminal"), None);
    for (query, candidate) in [
        ("abc", "a_b-c"),
        ("hn", "Hà Nội"),
        ("vi", "Xin chào Việt Nam"),
    ] {
        if let Some((_, indices)) = fuzzy_score(query, candidate) {
            assert!(indices.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(indices
                .iter()
                .all(|&index| index < candidate.to_lowercase().chars().count()));
        }
    }
}

#[test]
fn palette_modes_localization_cap_and_empty_multimonitor_states() {
    let mut state = WmState::default();
    let windows: Vec<_> = (0..60)
        .map(|i| WmWindow {
            handle: i,
            title: format!("Window {i:02}"),
            process_name: "app.exe".into(),
            ..Default::default()
        })
        .collect();
    state.monitors = vec![
        WmMonitor {
            id: "A".into(),
            workspaces: vec![WmWorkspace {
                name: "1".into(),
                display_name: Some("Main".into()),
                windows,
                ..Default::default()
            }],
            ..Default::default()
        },
        WmMonitor {
            id: "B".into(),
            workspaces: vec![WmWorkspace {
                name: "2".into(),
                display_name: Some("Second".into()),
                ..Default::default()
            }],
            ..Default::default()
        },
    ];

    // Empty query scores every item 0; the stable sort keeps the 60 windows first, so the cap is hit by windows.
    let all = build_entries("", &state, Lang::En);
    assert_eq!(all.len(), MAX_PALETTE_ITEMS);
    assert!(all.iter().all(|entry| entry.mode == PaletteMode::Windows));

    let mut mixed = state.clone();
    mixed.monitors[0].workspaces[0].windows.truncate(1);
    let mixed_all = build_entries("", &mixed, Lang::En);
    assert!(mixed_all
        .iter()
        .any(|entry| entry.mode == PaletteMode::Windows));
    assert!(mixed_all
        .iter()
        .any(|entry| entry.mode == PaletteMode::Workspaces));
    assert!(mixed_all
        .iter()
        .any(|entry| entry.mode == PaletteMode::Commands));
    assert!(mixed_all.len() <= MAX_PALETTE_ITEMS);

    assert_eq!(
        build_entries("window", &state, Lang::En)[0].mode,
        PaletteMode::Windows
    );
    assert!(build_entries("#main", &state, Lang::En)
        .iter()
        .all(|entry| entry.mode == PaletteMode::Workspaces));
    assert!(build_entries(">full", &state, Lang::En)
        .iter()
        .all(|entry| entry.mode == PaletteMode::Commands));
    let shell = build_entries("!echo hi", &state, Lang::Vi);
    assert_eq!(shell[0].action, PaletteAction::ShellExec("echo hi".into()));
    assert!(build_entries(">hình", &state, Lang::Vi)
        .iter()
        .any(|entry| entry.title == "Mở hình nền"));

    let empty = WmState::default();
    // With no windows or workspaces, an empty query only yields the built-in commands.
    let empty_all = build_entries("", &empty, Lang::En);
    assert!(!empty_all.is_empty());
    assert!(empty_all
        .iter()
        .all(|entry| entry.mode == PaletteMode::Commands));
    assert_eq!(build_entries("!echo", &empty, Lang::En).len(), 1);
}
