use std::collections::BTreeMap;

use frostbar::wm::hotkeys::{compile_keybindings, parse_key_combo};
use frostbar::wm::tree::Direction;
use frostbar::wm::WmCommand;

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
        WmCommand::parse("audio-toggle-mic-mute"),
        Some(WmCommand::ToggleMicMute)
    );
    assert_eq!(WmCommand::parse("audio-toggle-mic-mute extra"), None);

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
