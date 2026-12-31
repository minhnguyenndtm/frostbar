use std::collections::BTreeMap;

use frostbar::wm::hotkeys::{
    compile_keybindings, is_injected_key_event, match_hotkey_ext, match_hotkey_with_map,
    parse_key_combo, CustomKeymap, KeyCombo, Modifiers, FROSTBAR_INJECTED_TAG,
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

fn combo(alt: bool, shift: bool, ctrl: bool, win: bool, vk: u32) -> KeyCombo {
    KeyCombo {
        alt,
        shift,
        ctrl,
        win,
        vk,
    }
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
            b'M' as u32,
            mods(true, false, true),
            false,
            false,
            false,
            5.0,
            "wt",
            None
        ),
        Some(WmCommand::ToggleMicMute)
    );
    let keys = frostbar::wm::hotkeys::effective_keybindings(
        &frostbar::core::config::WmConfig::default(),
        frostbar::core::i18n::Lang::En,
    );
    assert!(keys.iter().any(|k| k.combo == "Ctrl+Alt+M"));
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
