use frostbar::wm::hotkeys::{match_hotkey, Modifiers};
use frostbar::wm::tree::Direction;
use frostbar::wm::WmCommand;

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

fn lwin() -> Modifiers {
    Modifiers {
        lwin: true,
        ..Default::default()
    }
}

#[test]
fn focus_and_move_bindings_match_preset() {
    assert_eq!(
        match_hotkey(b'H' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusDirection(Direction::Left))
    );
    assert_eq!(
        match_hotkey(0x27, alt(), false, false, "wt"),
        Some(WmCommand::FocusDirection(Direction::Right))
    );
    assert_eq!(
        match_hotkey(b'K' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusDirection(Direction::Up))
    );
    assert_eq!(
        match_hotkey(b'J' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusDirection(Direction::Down))
    );

    assert_eq!(
        match_hotkey(b'H' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveDirection(Direction::Left))
    );
    assert_eq!(
        match_hotkey(b'L' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveDirection(Direction::Right))
    );
    assert_eq!(
        match_hotkey(0x26, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveDirection(Direction::Up))
    );
    assert_eq!(
        match_hotkey(0x28, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveDirection(Direction::Down))
    );
}

#[test]
fn workspace_and_utility_bindings_match_preset() {
    for n in 1u8..=6 {
        let vk = (b'0' + n) as u32;
        assert_eq!(
            match_hotkey(vk, alt(), false, false, "wt"),
            Some(WmCommand::FocusWorkspace(n.to_string()))
        );
        assert_eq!(
            match_hotkey(vk, alt_shift(), false, false, "wt"),
            Some(WmCommand::MoveToWorkspace {
                name: n.to_string(),
                follow: true
            })
        );
    }

    assert_eq!(
        match_hotkey(b'S' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusNextActiveWorkspace)
    );
    assert_eq!(
        match_hotkey(b'A' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusPrevActiveWorkspace)
    );
    assert_eq!(
        match_hotkey(b'D' as u32, alt(), false, false, "wt"),
        Some(WmCommand::FocusRecentWorkspace)
    );
    assert_eq!(
        match_hotkey(b'D' as u32, lwin(), false, false, "wt"),
        Some(WmCommand::ToggleDesktop)
    );
    let rwin = Modifiers {
        rwin: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey(b'D' as u32, rwin, false, false, "wt"),
        Some(WmCommand::ToggleDesktop)
    );
    assert_eq!(
        match_hotkey(b'W' as u32, alt(), false, false, "wt"),
        Some(WmCommand::OpenWallpapers)
    );
    assert_eq!(
        match_hotkey(0x0D, alt(), false, false, "wt"),
        Some(WmCommand::ShellExec("wt".into()))
    );
    assert_eq!(
        match_hotkey(b'R' as u32, alt(), false, false, "wt"),
        Some(WmCommand::EnableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey(b'V' as u32, alt(), false, false, "wt"),
        Some(WmCommand::ToggleTilingDir)
    );
    assert_eq!(
        match_hotkey(b'F' as u32, alt(), false, false, "wt"),
        Some(WmCommand::ToggleFullscreen)
    );
    assert_eq!(
        match_hotkey(0x20, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleFloating { centered: true })
    );
    assert_eq!(
        match_hotkey(b'T' as u32, alt(), false, false, "wt"),
        Some(WmCommand::SetTiling)
    );
    assert_eq!(
        match_hotkey(b'M' as u32, alt(), false, false, "wt"),
        Some(WmCommand::ToggleMinimized)
    );
    assert_eq!(
        match_hotkey(b'Q' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::CloseFocused)
    );
    assert_eq!(
        match_hotkey(b'E' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::WmExit)
    );
    assert_eq!(
        match_hotkey(b'R' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ReloadConfig)
    );
    assert_eq!(
        match_hotkey(b'W' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::Redraw)
    );
}

#[test]
fn resize_mode_and_paused_passthrough() {
    let none = Modifiers::default();
    assert_eq!(
        match_hotkey(b'H' as u32, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(b'K' as u32, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 2.0
        })
    );
    assert_eq!(
        match_hotkey(0x1B, none, true, false, "wt"),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey(0x0D, none, true, false, "wt"),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    // Unbound key stays None
    assert_eq!(match_hotkey(b'Z' as u32, none, true, false, "wt"), None);

    // While paused, only Alt+Shift+P and Alt+Shift+E pass through.
    assert_eq!(match_hotkey(b'H' as u32, alt(), false, true, "wt"), None);
    assert_eq!(match_hotkey(b'D' as u32, lwin(), false, true, "wt"), None);
    let rwin = Modifiers {
        rwin: true,
        ..Default::default()
    };
    assert_eq!(match_hotkey(b'D' as u32, rwin, false, true, "wt"), None);
    assert_eq!(
        match_hotkey(b'P' as u32, alt_shift(), false, true, "wt"),
        Some(WmCommand::TogglePause)
    );
    assert_eq!(
        match_hotkey(b'E' as u32, alt_shift(), false, true, "wt"),
        Some(WmCommand::WmExit)
    );

    // Alt+Tab or Ctrl+Alt combos must never be swallowed.
    assert_eq!(match_hotkey(0x09, alt(), false, false, "wt"), None);
    let ctrl_alt = Modifiers {
        alt: true,
        ctrl: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey(b'H' as u32, ctrl_alt, false, false, "wt"),
        None
    );
}

#[test]
fn all_remaining_preset_bindings_match() {
    assert_eq!(
        match_hotkey(b'T' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleFloating { centered: true })
    );
    assert_eq!(
        match_hotkey(b'C' as u32, alt(), false, false, "wt"),
        Some(WmCommand::CycleFocus)
    );
    assert_eq!(
        match_hotkey(b'U' as u32, alt(), false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(b'P' as u32, alt(), false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(b'O' as u32, alt(), false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 2.0
        })
    );
    assert_eq!(
        match_hotkey(b'I' as u32, alt(), false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: -2.0
        })
    );
    assert_eq!(
        match_hotkey(b'A' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Left))
    );
    assert_eq!(
        match_hotkey(b'F' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Right))
    );
    assert_eq!(
        match_hotkey(b'D' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Up))
    );
    assert_eq!(
        match_hotkey(b'S' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::MoveWorkspaceDirection(Direction::Down))
    );

    let none = Modifiers::default();
    assert_eq!(
        match_hotkey(0x25, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(0x27, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(0x26, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 2.0
        })
    );
    assert_eq!(
        match_hotkey(0x28, none, true, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: -2.0
        })
    );
}

#[test]
fn unbound_system_win_and_modifier_combos_never_swallowed() {
    let ctrl_shift = Modifiers {
        ctrl: true,
        shift: true,
        ..Default::default()
    };
    let ctrl_alt = Modifiers {
        ctrl: true,
        alt: true,
        ..Default::default()
    };
    let lwin_shift = Modifiers {
        lwin: true,
        shift: true,
        ..Default::default()
    };
    for vk in [b'E' as u32, b'L' as u32, b'R' as u32, 0x09] {
        assert_eq!(match_hotkey(vk, lwin(), false, false, "wt"), None);
    }
    assert_eq!(
        match_hotkey(b'S' as u32, lwin_shift, false, false, "wt"),
        None
    );
    assert_eq!(match_hotkey(0x1B, ctrl_shift, false, false, "wt"), None);
    assert_eq!(match_hotkey(0x73, alt(), false, false, "wt"), None); // Alt+F4
    assert_eq!(match_hotkey(0x2E, ctrl_alt, false, false, "wt"), None); // Ctrl+Alt+Del

    // Resize mode ignores modifier chords except Escape.
    let ctrl = Modifiers {
        ctrl: true,
        ..Default::default()
    };
    let shift = Modifiers {
        shift: true,
        ..Default::default()
    };
    assert_eq!(match_hotkey(b'H' as u32, alt(), true, false, "wt"), None);
    assert_eq!(match_hotkey(b'H' as u32, ctrl, true, false, "wt"), None);
    assert_eq!(match_hotkey(b'D' as u32, lwin(), true, false, "wt"), None);
    assert_eq!(
        match_hotkey(0x1B, alt(), true, false, "wt"),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
    assert_eq!(
        match_hotkey(0x1B, shift, true, false, "wt"),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );

    // Paused overrides resize mode.
    assert_eq!(
        match_hotkey(b'H' as u32, Modifiers::default(), true, true, "wt"),
        None
    );
}
