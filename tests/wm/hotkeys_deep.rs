use std::collections::BTreeMap;

use frostbar::wm::hotkeys::{
    compile_keybindings, is_injected_key_event, match_hotkey_ext, match_hotkey_with_map,
    parse_key_combo, CustomKeymap, Modifiers, FROSTBAR_INJECTED_TAG,
};
use frostbar::wm::tree::Direction;
use frostbar::wm::WmCommand;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_PACKET;
use windows::Win32::UI::WindowsAndMessaging::{KBDLLHOOKSTRUCT_FLAGS, LLKHF_INJECTED};

fn alt() -> Modifiers {
    Modifiers {
        alt: true,
        ..Default::default()
    }
}

fn alt_shift() -> Modifiers {
    Modifiers {
        alt: true,
        shift: true,
        ..Default::default()
    }
}

fn combo(
    alt: bool,
    shift: bool,
    ctrl: bool,
    win: bool,
    vk: u32,
) -> frostbar::wm::hotkeys::KeyCombo {
    frostbar::wm::hotkeys::KeyCombo {
        alt,
        shift,
        ctrl,
        win,
        vk,
    }
}

#[test]
fn parse_key_combo_all_modifiers_and_case_insensitivity() {
    let parsed = parse_key_combo("Alt+Shift+Ctrl+Win+H").unwrap();
    assert!(parsed.alt && parsed.shift && parsed.ctrl && parsed.win);
    assert_eq!(parsed.vk, b'H' as u32);

    let lower = parse_key_combo("alt+shift+ctrl+win+h").unwrap();
    assert_eq!(parsed, lower);

    let upper = parse_key_combo("ALT+CTRL+H").unwrap();
    assert!(upper.alt && upper.ctrl && !upper.shift && !upper.win);
    assert_eq!(upper.vk, b'H' as u32);

    // Whitespace around tokens is trimmed.
    let spaced = parse_key_combo(" alt + shift + A ").unwrap();
    assert!(spaced.alt && spaced.shift && !spaced.ctrl && !spaced.win);
    assert_eq!(spaced.vk, b'A' as u32);
}

#[test]
fn parse_key_combo_modifier_aliases() {
    let control = parse_key_combo("Control+A").unwrap();
    assert!(control.ctrl && !control.alt);
    assert_eq!(control.vk, b'A' as u32);

    for alias in ["Win", "Super", "LWin", "RWin", "super", "lwin", "rwin"] {
        let parsed = parse_key_combo(&format!("{alias}+D")).unwrap();
        assert!(parsed.win, "alias {alias} must map to win");
        assert!(!parsed.alt && !parsed.ctrl && !parsed.shift);
        assert_eq!(parsed.vk, b'D' as u32);
    }
}

#[test]
fn parse_key_combo_letters_digits_and_function_keys() {
    for ch in b'A'..=b'Z' {
        let raw = format!("Alt+{}", (ch as char).to_ascii_lowercase());
        let parsed = parse_key_combo(&raw).unwrap();
        assert_eq!(parsed.vk, ch as u32, "letter {raw}");
    }
    for ch in b'0'..=b'9' {
        let raw = format!("Alt+{}", ch as char);
        let parsed = parse_key_combo(&raw).unwrap();
        assert_eq!(parsed.vk, ch as u32, "digit {raw}");
    }
    for n in 1u32..=12 {
        let parsed = parse_key_combo(&format!("Alt+F{n}")).unwrap();
        assert_eq!(parsed.vk, 0x70 + n - 1, "F{n}");
    }
    assert_eq!(parse_key_combo("Alt+F0"), None);
    assert_eq!(parse_key_combo("Alt+F13"), None);
    // Single-letter "F" parses as the letter F, not a function key.
    assert_eq!(parse_key_combo("Alt+F").unwrap().vk, b'F' as u32);
}

#[test]
fn parse_key_combo_named_keys_and_aliases() {
    let cases: &[(&str, u32)] = &[
        ("Alt+Left", 0x25),
        ("Alt+Up", 0x26),
        ("Alt+Right", 0x27),
        ("Alt+Down", 0x28),
        ("Alt+Minus", 0xBD),
        ("Alt+-", 0xBD),
        ("Alt+Plus", 0xBB),
        ("Alt+Equal", 0xBB),
        ("Alt+=", 0xBB),
        ("Alt+Space", 0x20),
        ("Alt+Enter", 0x0D),
        ("Alt+Return", 0x0D),
        ("Alt+Esc", 0x1B),
        ("Alt+Escape", 0x1B),
        ("Alt+Tab", 0x09),
        ("Alt+Backspace", 0x08),
        ("Alt+Del", 0x2E),
        ("Alt+Delete", 0x2E),
        ("Alt+Home", 0x24),
        ("Alt+End", 0x23),
        ("Alt+PgUp", 0x21),
        ("Alt+PageUp", 0x21),
        ("Alt+PgDn", 0x22),
        ("Alt+PageDown", 0x22),
        ("Alt+[", 0xDB),
        ("Alt+]", 0xDD),
        ("Alt+;", 0xBA),
        ("Alt+,", 0xBC),
        ("Alt+.", 0xBE),
        ("Alt+/", 0xBF),
        ("Alt+`", 0xC0),
    ];
    for (raw, vk) in cases {
        let parsed = parse_key_combo(raw).unwrap_or_else(|| panic!("failed to parse {raw}"));
        assert!(parsed.alt, "{raw}");
        assert_eq!(parsed.vk, *vk, "{raw}");
    }
}

#[test]
fn parse_key_combo_rejects_empty_invalid_and_duplicate_tokens() {
    assert_eq!(parse_key_combo(""), None);
    assert_eq!(parse_key_combo("   "), None);
    assert_eq!(parse_key_combo("Alt"), None);
    assert_eq!(parse_key_combo("H"), None);
    assert_eq!(parse_key_combo("Alt+Shift"), None);
    assert_eq!(parse_key_combo("Alt+"), None);
    assert_eq!(parse_key_combo("+A"), None);
    assert_eq!(parse_key_combo("Alt++A"), None);
    assert_eq!(parse_key_combo("Alt+A+B"), None);
    assert_eq!(parse_key_combo("Alt+A+Left"), None);
    assert_eq!(parse_key_combo("Alt+UnknownKey"), None);
    assert_eq!(parse_key_combo("Alt+F13"), None);
    assert_eq!(parse_key_combo("Alt+??"), None);
}

#[test]
fn compile_keybindings_override_unbind_and_warnings() {
    let mut map = BTreeMap::new();
    map.insert("Alt+H".to_string(), "close".to_string());
    map.insert("Alt+Minus".to_string(), "".to_string());
    map.insert("Alt+Space".to_string(), "   ".to_string());
    map.insert("Alt+Enter".to_string(), "terminal".to_string());
    map.insert("BadCombo".to_string(), "close".to_string());
    map.insert("Alt+J".to_string(), "not-a-command".to_string());

    let (km, invalid) = compile_keybindings(&map);

    assert_eq!(invalid.len(), 2);
    assert!(invalid.contains(&"BadCombo".to_string()));
    assert!(invalid.contains(&"Alt+J".to_string()));
    assert_eq!(km.entries.len(), 4);

    assert!(km.entries.contains(&(
        parse_key_combo("Alt+H").unwrap(),
        Some(WmCommand::CloseFocused)
    )));
    assert!(km
        .entries
        .contains(&(parse_key_combo("Alt+Minus").unwrap(), None)));
    assert!(km
        .entries
        .contains(&(parse_key_combo("Alt+Space").unwrap(), None)));
    assert!(km.entries.contains(&(
        parse_key_combo("Alt+Enter").unwrap(),
        Some(WmCommand::ShellExec("__TERMINAL__".to_string()))
    )));
}

#[test]
fn compile_keybindings_empty_map_yields_no_entries_or_warnings() {
    let map = BTreeMap::new();
    let (km, invalid) = compile_keybindings(&map);
    assert!(km.entries.is_empty());
    assert!(invalid.is_empty());
}

#[test]
fn match_hotkey_with_map_paused_passthrough_and_unpause() {
    let mut map = BTreeMap::new();
    // Deliberately try to override the unpause combo while paused.
    map.insert("Alt+Shift+P".to_string(), "close".to_string());
    map.insert("Alt+H".to_string(), "close".to_string());
    let (km, invalid) = compile_keybindings(&map);
    assert!(invalid.is_empty());

    // While paused only Alt+Shift+P / Alt+Shift+E are honored, defaults take precedence.
    assert_eq!(
        match_hotkey_with_map(b'P' as u32, alt_shift(), false, true, "wt", Some(&km)),
        Some(WmCommand::TogglePause)
    );
    assert_eq!(
        match_hotkey_with_map(b'E' as u32, alt_shift(), false, true, "wt", Some(&km)),
        Some(WmCommand::WmExit)
    );
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, true, "wt", Some(&km)),
        None
    );

    // Once unpaused, the custom override is active again.
    assert_eq!(
        match_hotkey_with_map(b'P' as u32, alt_shift(), false, false, "wt", Some(&km)),
        Some(WmCommand::CloseFocused)
    );
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::CloseFocused)
    );
}

#[test]
fn match_hotkey_with_map_resize_mode_uses_defaults() {
    let mut map = BTreeMap::new();
    map.insert("H".to_string(), "close".to_string());
    map.insert("Alt+Esc".to_string(), "terminal".to_string());
    let (km, _) = compile_keybindings(&map);

    // Plain H in resize mode resizes left instead of any custom command.
    assert_eq!(
        match_hotkey_with_map(
            b'H' as u32,
            Modifiers::default(),
            true,
            false,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey_with_map(
            b'L' as u32,
            Modifiers::default(),
            true,
            false,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::ResizeEdge {
            dx_pct: 5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey_with_map(
            b'K' as u32,
            Modifiers::default(),
            true,
            false,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::ResizeEdge {
            dx_pct: 0.0,
            dy_pct: -5.0
        })
    );
    assert_eq!(
        match_hotkey_with_map(
            b'J' as u32,
            Modifiers::default(),
            true,
            false,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::ResizeEdge {
            dx_pct: 0.0,
            dy_pct: 5.0
        })
    );
    assert_eq!(
        match_hotkey_with_map(0x1B, Modifiers::default(), true, false, "wt", Some(&km)),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey_with_map(0x0D, Modifiers::default(), true, false, "wt", Some(&km)),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey_with_map(0x25, Modifiers::default(), true, false, "wt", Some(&km)),
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey_with_map(0x1B, alt(), true, false, "wt", Some(&km)),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    // In resize mode with modifiers other than Escape, nothing matches.
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), true, false, "wt", Some(&km)),
        None
    );
}

#[test]
fn match_hotkey_with_map_custom_override_and_unbind_defaults() {
    let mut map = BTreeMap::new();
    map.insert("Alt+H".to_string(), "close".to_string());
    map.insert("Alt+J".to_string(), "".to_string());
    map.insert("Alt+Enter".to_string(), "terminal".to_string());
    map.insert("Ctrl+Alt+Z".to_string(), "cycle-layout".to_string());
    let (km, invalid) = compile_keybindings(&map);
    assert!(invalid.is_empty());

    // Override Alt+H (default focus left).
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::CloseFocused)
    );
    // Unbind Alt+J (default focus down) -> None, no fallback.
    assert_eq!(
        match_hotkey_with_map(b'J' as u32, alt(), false, false, "wt", Some(&km)),
        None
    );
    // Untouched default still works.
    assert_eq!(
        match_hotkey_with_map(b'L' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::FocusDirection(Direction::Right))
    );
    // Terminal placeholder expands to provided terminal command.
    assert_eq!(
        match_hotkey_with_map(0x0D, alt(), false, false, "pwsh", Some(&km)),
        Some(WmCommand::ShellExec("pwsh".to_string()))
    );
    // New custom combo with ctrl+alt modifiers.
    let ctrl_alt = Modifiers {
        alt: true,
        ctrl: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey_with_map(b'Z' as u32, ctrl_alt, false, false, "wt", Some(&km)),
        Some(WmCommand::CycleLayout)
    );
}

#[test]
fn match_hotkey_with_map_win_combos_match_both_lwin_and_rwin() {
    let mut map = BTreeMap::new();
    map.insert("Win+D".to_string(), "cycle-layout".to_string());
    map.insert("Win+E".to_string(), "".to_string());
    let (km, invalid) = compile_keybindings(&map);
    assert!(invalid.is_empty());

    for mods in [
        Modifiers {
            lwin: true,
            ..Default::default()
        },
        Modifiers {
            rwin: true,
            ..Default::default()
        },
    ] {
        // Custom Win+D overrides default ToggleDesktop for both Win keys.
        assert_eq!(
            match_hotkey_with_map(b'D' as u32, mods, false, false, "wt", Some(&km)),
            Some(WmCommand::CycleLayout)
        );
        // Win+E has no default, unbind yields None either way.
        assert_eq!(
            match_hotkey_with_map(b'E' as u32, mods, false, false, "wt", Some(&km)),
            None
        );
    }

    // Empty custom map falls back to default ToggleDesktop for both Win keys.
    let empty = CustomKeymap::default();
    assert_eq!(
        match_hotkey_with_map(b'D' as u32, alt(), false, false, "wt", Some(&empty)),
        Some(WmCommand::FocusRecentWorkspace)
    );
    let lwin = Modifiers {
        lwin: true,
        ..Default::default()
    };
    let rwin = Modifiers {
        rwin: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey_with_map(b'D' as u32, lwin, false, false, "wt", Some(&empty)),
        Some(WmCommand::ToggleDesktop)
    );
    assert_eq!(
        match_hotkey_with_map(b'D' as u32, rwin, false, false, "wt", Some(&empty)),
        Some(WmCommand::ToggleDesktop)
    );
}

#[test]
fn is_injected_key_event_detects_injected_flags() {
    assert!(!is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        0,
        b'A' as u32
    ));
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(LLKHF_INJECTED.0),
        0,
        b'A' as u32
    ));
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        FROSTBAR_INJECTED_TAG,
        b'A' as u32
    ));
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        0,
        VK_PACKET.0 as u32
    ));
    // Combined values still return true.
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(LLKHF_INJECTED.0),
        FROSTBAR_INJECTED_TAG,
        VK_PACKET.0 as u32
    ));
}

#[test]
fn wm_command_parse_focus_and_move_variants() {
    assert_eq!(
        WmCommand::parse("focus --direction left"),
        Some(WmCommand::FocusDirection(Direction::Left))
    );
    assert_eq!(
        WmCommand::parse("focus --direction right"),
        Some(WmCommand::FocusDirection(Direction::Right))
    );
    assert_eq!(
        WmCommand::parse("focus --direction up"),
        Some(WmCommand::FocusDirection(Direction::Up))
    );
    assert_eq!(
        WmCommand::parse("focus --direction down"),
        Some(WmCommand::FocusDirection(Direction::Down))
    );
    assert_eq!(
        WmCommand::parse("focus --workspace 3"),
        Some(WmCommand::FocusWorkspace("3".to_string()))
    );
    assert_eq!(
        WmCommand::parse("focus --container-id 42"),
        Some(WmCommand::FocusContainerId(42))
    );
    assert_eq!(
        WmCommand::parse("focus --container-id -7"),
        Some(WmCommand::FocusContainerId(-7))
    );
    assert_eq!(
        WmCommand::parse("focus --next-active-workspace"),
        Some(WmCommand::FocusNextActiveWorkspace)
    );
    assert_eq!(
        WmCommand::parse("focus --prev-active-workspace"),
        Some(WmCommand::FocusPrevActiveWorkspace)
    );
    assert_eq!(
        WmCommand::parse("focus --recent-workspace"),
        Some(WmCommand::FocusRecentWorkspace)
    );

    assert_eq!(
        WmCommand::parse("move --direction left"),
        Some(WmCommand::MoveDirection(Direction::Left))
    );
    assert_eq!(
        WmCommand::parse("move --direction down"),
        Some(WmCommand::MoveDirection(Direction::Down))
    );
    assert_eq!(
        WmCommand::parse("move --workspace dev"),
        Some(WmCommand::MoveToWorkspace {
            name: "dev".to_string(),
            follow: true
        })
    );
    assert_eq!(
        WmCommand::parse("move-workspace --direction right"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Right))
    );
    assert_eq!(
        WmCommand::parse("move-workspace --direction up"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Up))
    );

    // Invalid/missing args.
    assert_eq!(WmCommand::parse("focus"), None);
    assert_eq!(WmCommand::parse("focus --workspace"), None);
    assert_eq!(WmCommand::parse("focus --direction"), None);
    assert_eq!(WmCommand::parse("focus --direction diagonal"), None);
    assert_eq!(WmCommand::parse("focus --container-id"), None);
    assert_eq!(WmCommand::parse("focus --container-id abc"), None);
    assert_eq!(WmCommand::parse("focus --bogus"), None);
    assert_eq!(WmCommand::parse("move"), None);
    assert_eq!(WmCommand::parse("move --direction"), None);
    assert_eq!(WmCommand::parse("move --direction sideways"), None);
    assert_eq!(WmCommand::parse("move --workspace"), None);
    assert_eq!(WmCommand::parse("move --bogus x"), None);
    assert_eq!(WmCommand::parse("move-workspace"), None);
    assert_eq!(WmCommand::parse("move-workspace --direction"), None);
    assert_eq!(WmCommand::parse("move-workspace --direction nowhere"), None);
}

#[test]
fn wm_command_parse_resize_variants() {
    assert_eq!(
        WmCommand::parse("resize-edge --x -5% --y 10%"),
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 10.0
        })
    );
    assert_eq!(
        WmCommand::parse("resize --width 5 --height -3%"),
        Some(WmCommand::Resize {
            dw_pct: 5.0,
            dh_pct: -3.0
        })
    );
    assert_eq!(
        WmCommand::parse("resize --width 2.5%"),
        Some(WmCommand::Resize {
            dw_pct: 2.5,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        WmCommand::parse("resize --height 4"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 4.0
        })
    );

    // Missing/zero/invalid values.
    assert_eq!(WmCommand::parse("resize"), None);
    assert_eq!(WmCommand::parse("resize --width 0 --height 0"), None);
    assert_eq!(WmCommand::parse("resize --width abc"), None);
    assert_eq!(WmCommand::parse("resize --height"), None);
}

#[test]
fn wm_command_parse_toggle_and_utility_variants() {
    assert_eq!(
        WmCommand::parse("toggle-tiling-direction"),
        Some(WmCommand::ToggleTilingDir)
    );
    assert_eq!(
        WmCommand::parse("toggle-floating"),
        Some(WmCommand::ToggleFloating { centered: false })
    );
    assert_eq!(
        WmCommand::parse("toggle-floating --centered"),
        Some(WmCommand::ToggleFloating { centered: true })
    );
    assert_eq!(
        WmCommand::parse("toggle-tiling"),
        Some(WmCommand::SetTiling)
    );
    assert_eq!(
        WmCommand::parse("toggle-fullscreen"),
        Some(WmCommand::ToggleFullscreen)
    );
    assert_eq!(
        WmCommand::parse("toggle-minimized"),
        Some(WmCommand::ToggleMinimized)
    );
    assert_eq!(WmCommand::parse("close"), Some(WmCommand::CloseFocused));
    assert_eq!(
        WmCommand::parse("wm-cycle-focus"),
        Some(WmCommand::CycleFocus)
    );
    assert_eq!(
        WmCommand::parse("wm-toggle-pause"),
        Some(WmCommand::TogglePause)
    );
    assert_eq!(
        WmCommand::parse("wm-enable-binding-mode --name resize"),
        Some(WmCommand::EnableBindingMode("resize".to_string()))
    );
    assert_eq!(
        WmCommand::parse("wm-disable-binding-mode --name resize"),
        Some(WmCommand::DisableBindingMode("resize".to_string()))
    );
    assert_eq!(
        WmCommand::parse("wm-reload-config"),
        Some(WmCommand::ReloadConfig)
    );
    assert_eq!(WmCommand::parse("wm-redraw"), Some(WmCommand::Redraw));
    assert_eq!(WmCommand::parse("wm-exit"), Some(WmCommand::WmExit));

    assert_eq!(WmCommand::parse("wm-enable-binding-mode"), None);
    assert_eq!(WmCommand::parse("wm-enable-binding-mode --name"), None);
    assert_eq!(WmCommand::parse("wm-enable-binding-mode resize"), None);
    assert_eq!(WmCommand::parse("wm-disable-binding-mode"), None);
    assert_eq!(WmCommand::parse("wm-disable-binding-mode --name"), None);
    assert_eq!(WmCommand::parse("wm-disable-binding-mode resize"), None);
}

#[test]
fn wm_command_parse_layout_scratchpad_and_launch_variants() {
    assert_eq!(
        WmCommand::parse("toggle-desktop"),
        Some(WmCommand::ToggleDesktop)
    );
    assert_eq!(
        WmCommand::parse("toggle-scratchpad"),
        Some(WmCommand::ToggleScratchpad)
    );
    assert_eq!(
        WmCommand::parse("move-to-scratchpad"),
        Some(WmCommand::MoveToScratchpad)
    );
    assert_eq!(
        WmCommand::parse("cycle-layout"),
        Some(WmCommand::CycleLayout)
    );
    assert_eq!(
        WmCommand::parse("set-layout spiral"),
        Some(WmCommand::SetLayout("spiral".to_string()))
    );
    assert_eq!(WmCommand::parse("swap-master"), Some(WmCommand::SwapMaster));
    assert_eq!(
        WmCommand::parse("balance-tree"),
        Some(WmCommand::BalanceTree)
    );
    assert_eq!(
        WmCommand::parse("open-wallpapers"),
        Some(WmCommand::OpenWallpapers)
    );
    assert_eq!(
        WmCommand::parse("open-palette"),
        Some(WmCommand::OpenPalette)
    );
    assert_eq!(
        WmCommand::parse("terminal"),
        Some(WmCommand::ShellExec("__TERMINAL__".to_string()))
    );
    assert_eq!(
        WmCommand::parse("shell-exec echo hello world"),
        Some(WmCommand::ShellExec("echo hello world".to_string()))
    );

    // Missing/invalid args and unknown commands.
    assert_eq!(WmCommand::parse("set-layout"), None);
    assert_eq!(WmCommand::parse("shell-exec"), None);
    assert_eq!(WmCommand::parse("shell-exec   "), None);
    assert_eq!(WmCommand::parse("shell-execx"), None);
    assert_eq!(WmCommand::parse(""), None);
    assert_eq!(WmCommand::parse("   "), None);
    assert_eq!(WmCommand::parse("not-a-command"), None);
    assert_eq!(
        WmCommand::parse("close extra"),
        Some(WmCommand::CloseFocused)
    );
}

#[test]
fn scheme_a_resize_and_merge_hotkeys_cover_modes() {
    let mods = |alt, shift, ctrl| Modifiers {
        alt,
        shift,
        ctrl,
        ..Default::default()
    };
    for (vk, dx, dy) in [
        (0x25, -5.0, 0.0),
        (0x27, 5.0, 0.0),
        (0x26, 0.0, -5.0),
        (0x28, 0.0, 5.0),
    ] {
        assert_eq!(
            match_hotkey_ext(
                vk,
                mods(true, false, true),
                false,
                false,
                false,
                5.0,
                "wt",
                None
            ),
            Some(WmCommand::ResizeEdge {
                dx_pct: dx,
                dy_pct: dy
            })
        );
        assert_eq!(
            match_hotkey_ext(
                vk,
                mods(true, true, true),
                false,
                false,
                false,
                5.0,
                "wt",
                None
            ),
            Some(WmCommand::ResizeEdge {
                dx_pct: dx * 2.0,
                dy_pct: dy * 2.0
            })
        );
        assert_eq!(
            match_hotkey_ext(
                vk,
                mods(false, false, false),
                true,
                false,
                false,
                5.0,
                "wt",
                None
            ),
            Some(WmCommand::ResizeEdge {
                dx_pct: dx,
                dy_pct: dy
            })
        );
        assert_eq!(
            match_hotkey_ext(
                vk,
                mods(false, true, false),
                true,
                false,
                false,
                4.0,
                "wt",
                None
            ),
            Some(WmCommand::ResizeEdge {
                dx_pct: dx * 1.6,
                dy_pct: dy * 1.6
            })
        );
        assert_eq!(
            match_hotkey_ext(
                vk,
                mods(false, false, true),
                true,
                false,
                false,
                4.0,
                "wt",
                None
            ),
            Some(WmCommand::ResizeEdge {
                dx_pct: dx * 0.2,
                dy_pct: dy * 0.2
            })
        );
    }
    assert_eq!(
        match_hotkey_ext(
            b'R' as u32,
            mods(true, false, false),
            false,
            false,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::EnableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey_ext(
            b'R' as u32,
            mods(true, false, false),
            true,
            false,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey_ext(
            b'G' as u32,
            mods(true, false, false),
            false,
            false,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::EnableBindingMode("merge".into()))
    );
    assert_eq!(
        match_hotkey_ext(
            b'G' as u32,
            mods(true, false, false),
            false,
            true,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::DisableBindingMode("merge".into()))
    );
    assert_eq!(
        match_hotkey_ext(
            0x25,
            mods(false, false, false),
            false,
            true,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::MergeDirection(Direction::Left))
    );
}

#[test]
fn custom_keymap_round_trip_with_parse_key_combo() {
    assert_eq!(
        parse_key_combo("Alt+H"),
        Some(combo(true, false, false, false, b'H' as u32))
    );
    let km = CustomKeymap {
        entries: vec![(
            parse_key_combo("Alt+H").unwrap(),
            Some(WmCommand::CloseFocused),
        )],
    };
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::CloseFocused)
    );
}
