use frostbar::core::config::WmConfig;
use frostbar::core::i18n::Lang;
use frostbar::core::palette::{build_entries, PaletteAction};
use frostbar::core::state::WmState;
use frostbar::wm::hotkeys::{effective_keybindings, match_hotkey, Modifiers};
use frostbar::wm::tree::{
    opacity_pct_to_alpha, Rect, WmTree, MAX_OPACITY_PCT, MIN_OPACITY_PCT, TOGGLE_OPACITY_PCT,
};
use frostbar::wm::WmCommand;

use super::mon_1080;

fn alt_shift() -> Modifiers {
    Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    }
}

#[test]
fn parse_opacity_and_topmost_commands() {
    assert_eq!(
        WmCommand::parse("opacity 85"),
        Some(WmCommand::SetOpacity(85))
    );
    assert_eq!(
        WmCommand::parse("opacity 85%"),
        Some(WmCommand::SetOpacity(85))
    );
    assert_eq!(
        WmCommand::parse("opacity 30"),
        Some(WmCommand::SetOpacity(30))
    );
    assert_eq!(
        WmCommand::parse("opacity 100"),
        Some(WmCommand::SetOpacity(100))
    );
    assert_eq!(
        WmCommand::parse("opacity +10"),
        Some(WmCommand::AdjustOpacity(10))
    );
    assert_eq!(
        WmCommand::parse("opacity -10%"),
        Some(WmCommand::AdjustOpacity(-10))
    );
    assert_eq!(
        WmCommand::parse("opacity +99"),
        Some(WmCommand::AdjustOpacity(70))
    );
    assert_eq!(
        WmCommand::parse("opacity toggle"),
        Some(WmCommand::ToggleOpacity)
    );
    assert_eq!(
        WmCommand::parse("opacity TOGGLE"),
        Some(WmCommand::ToggleOpacity)
    );
    assert_eq!(
        WmCommand::parse("toggle-topmost"),
        Some(WmCommand::ToggleTopmost)
    );

    for invalid in [
        "opacity",
        "opacity 0",
        "opacity 29",
        "opacity 101",
        "opacity +0",
        "opacity -0",
        "opacity abc",
        "opacity 80 extra",
    ] {
        assert_eq!(
            WmCommand::parse(invalid),
            None,
            "expected None for {invalid}"
        );
    }
}

#[test]
fn opacity_alpha_math_clamps_and_rounds() {
    assert_eq!(opacity_pct_to_alpha(0), 77);
    assert_eq!(opacity_pct_to_alpha(30), 77);
    assert_eq!(opacity_pct_to_alpha(50), 128);
    assert_eq!(opacity_pct_to_alpha(85), 217);
    assert_eq!(opacity_pct_to_alpha(100), 255);
    assert_eq!(opacity_pct_to_alpha(200), 255);
}

#[test]
fn tree_opacity_and_topmost_state_transitions() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon_1080()], &cfg);
    assert_eq!(tree.set_opacity_focused(80), None);
    assert_eq!(tree.adjust_opacity_focused(-10), None);
    assert_eq!(tree.toggle_opacity_focused(), None);
    assert_eq!(tree.toggle_topmost_focused(), None);

    tree.add_window(
        10,
        "Note".into(),
        "notepad".into(),
        Rect::default(),
        false,
        None,
    );
    assert_eq!(tree.windows[&10].opacity_pct, MAX_OPACITY_PCT);
    assert!(!tree.windows[&10].topmost);

    // Toggle cycles 100 -> 85 -> 100.
    assert_eq!(
        tree.toggle_opacity_focused(),
        Some((10, TOGGLE_OPACITY_PCT))
    );
    assert_eq!(tree.toggle_opacity_focused(), Some((10, MAX_OPACITY_PCT)));

    // Set clamps and deduplicates unchanged values.
    assert_eq!(tree.set_opacity_focused(10), Some((10, MIN_OPACITY_PCT)));
    assert_eq!(tree.set_opacity_focused(MIN_OPACITY_PCT), None);
    assert_eq!(tree.adjust_opacity_focused(-10), None);
    assert_eq!(tree.adjust_opacity_focused(25), Some((10, 55)));
    assert_eq!(tree.toggle_opacity_focused(), Some((10, MAX_OPACITY_PCT)));
    assert_eq!(tree.adjust_opacity_focused(10), None);

    // Topmost toggles cleanly.
    assert_eq!(tree.toggle_topmost_focused(), Some((10, true)));
    assert!(tree.windows[&10].topmost);
    assert_eq!(tree.toggle_topmost_focused(), Some((10, false)));
    assert!(!tree.windows[&10].topmost);
}

#[test]
fn hotkeys_and_cheatsheet_include_opacity_and_topmost_without_conflict() {
    assert_eq!(
        match_hotkey(b'O' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleOpacity)
    );
    assert_eq!(
        match_hotkey(b'I' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleTopmost)
    );
    // Existing Alt+Shift+T must remain ToggleFloating.
    assert_eq!(
        match_hotkey(b'T' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleFloating { centered: true })
    );

    let cfg = WmConfig::default();
    let en = effective_keybindings(&cfg, Lang::En);
    let vi = effective_keybindings(&cfg, Lang::Vi);
    for combo in ["Alt+Shift+O", "Alt+Shift+I"] {
        let e = en.iter().find(|i| i.combo == combo).unwrap();
        let v = vi.iter().find(|i| i.combo == combo).unwrap();
        assert!(!e.unbound && !v.unbound);
        assert_ne!(e.label, v.label);
    }
}

#[test]
fn palette_opacity_and_topmost_entries_en_and_vi() {
    let wm = WmState::default();

    for lang in [Lang::En, Lang::Vi] {
        let dyn_set = build_entries("> opacity 70", &wm, lang);
        assert_eq!(
            dyn_set[0].action,
            PaletteAction::WmCmd(WmCommand::SetOpacity(70))
        );
        let dyn_inc = build_entries("> opacity +15", &wm, lang);
        assert_eq!(
            dyn_inc[0].action,
            PaletteAction::WmCmd(WmCommand::AdjustOpacity(15))
        );
        let dyn_dec = build_entries("> opacity -15", &wm, lang);
        assert_eq!(
            dyn_dec[0].action,
            PaletteAction::WmCmd(WmCommand::AdjustOpacity(-15))
        );
        let dyn_tog = build_entries("> opacity toggle", &wm, lang);
        assert_eq!(
            dyn_tog[0].action,
            PaletteAction::WmCmd(WmCommand::ToggleOpacity)
        );
        let presets = build_entries("> opacity", &wm, lang);
        assert!(presets
            .iter()
            .any(|e| e.action == PaletteAction::WmCmd(WmCommand::ToggleOpacity)));
        let top = build_entries("> topmost", &wm, lang);
        assert!(top
            .iter()
            .any(|e| e.action == PaletteAction::WmCmd(WmCommand::ToggleTopmost)));
    }

    let vi_op = build_entries("> độ mờ", &wm, Lang::Vi);
    assert!(vi_op
        .iter()
        .any(|e| e.action == PaletteAction::WmCmd(WmCommand::ToggleOpacity)));
    let vi_top = build_entries("> trên cùng", &wm, Lang::Vi);
    assert!(vi_top
        .iter()
        .any(|e| e.action == PaletteAction::WmCmd(WmCommand::ToggleTopmost)));
}
