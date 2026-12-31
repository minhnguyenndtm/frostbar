use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use frostbar::wm::hotkeys::{
    compile_keybindings, is_injected_key_event, match_hotkey, match_hotkey_with_map,
    parse_key_combo, spawn as spawn_hotkeys, CustomKeymap, HotkeyHandle, Modifiers,
    FROSTBAR_INJECTED_TAG,
};
use frostbar::wm::tree::Direction;
use frostbar::wm::win32::BuiltinWmSender;
use frostbar::wm::{WmCommand, WmSender};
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
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(b'K' as u32, none, true, false, "wt"),
        Some(WmCommand::ResizeEdge {
            dx_pct: 0.0,
            dy_pct: -5.0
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
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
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
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(0x27, none, true, false, "wt"),
        Some(WmCommand::ResizeEdge {
            dx_pct: 5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey(0x26, none, true, false, "wt"),
        Some(WmCommand::ResizeEdge {
            dx_pct: 0.0,
            dy_pct: -5.0
        })
    );
    assert_eq!(
        match_hotkey(0x28, none, true, false, "wt"),
        Some(WmCommand::ResizeEdge {
            dx_pct: 0.0,
            dy_pct: 5.0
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
    assert_eq!(
        match_hotkey(b'H' as u32, ctrl, true, false, "wt"),
        Some(WmCommand::ResizeEdge {
            dx_pct: -1.0,
            dy_pct: 0.0
        })
    );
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

#[test]
fn hotkey_handle_reinstall_and_system_resumed_channel() {
    let detached = HotkeyHandle::default();
    assert_eq!(detached.thread_id(), 0);
    assert!(!detached.reinstall());

    let (sender, rx) = BuiltinWmSender::channel_for_test();
    let wm_sender = WmSender::from_builtin(sender.clone());
    wm_sender.send_cmd(WmCommand::SystemResumed);
    assert_eq!(rx.try_recv(), Ok(WmCommand::SystemResumed));

    let hk = spawn_hotkeys(
        sender,
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
        Arc::new(std::sync::atomic::AtomicU8::new(
            frostbar::core::state::POPUP_NONE,
        )),
        Arc::new(AtomicBool::new(false)),
        CustomKeymap::default(),
    );
    let deadline = Instant::now() + Duration::from_millis(500);
    while hk.thread_id() == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    let tid = hk.thread_id();
    if tid != 0 {
        assert!(hk.reinstall());
        thread::sleep(Duration::from_millis(40));
        assert_eq!(hk.thread_id(), tid);
        hk.stop();
        let stop_deadline = Instant::now() + Duration::from_millis(500);
        while hk.thread_id() != 0 && Instant::now() < stop_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(hk.thread_id(), 0);
        assert!(!hk.reinstall());
    }
}

#[test]
fn custom_keybindings_parse_override_unbind_and_keep_safety_branches() {
    assert!(parse_key_combo("alt+shift+x").is_some());
    assert!(parse_key_combo("ctrl+win+f1").is_some());
    assert!(parse_key_combo("x").is_none());
    assert!(parse_key_combo("alt+unknownkey").is_none());
    assert!(parse_key_combo("alt+a+b").is_none());

    assert_eq!(
        WmCommand::parse("toggle-desktop"),
        Some(WmCommand::ToggleDesktop)
    );
    assert_eq!(
        WmCommand::parse("open-wallpapers"),
        Some(WmCommand::OpenWallpapers)
    );
    assert_eq!(
        WmCommand::parse("terminal"),
        Some(WmCommand::ShellExec("__TERMINAL__".into()))
    );

    let mut map = BTreeMap::new();
    map.insert("alt+shift+x".into(), "open-wallpapers".into());
    map.insert("alt+c".into(), "terminal".into());
    map.insert("alt+w".into(), "".into());
    map.insert("alt+bad".into(), "not-a-command".into());
    map.insert("bare".into(), "close".into());

    let (km, invalid) = compile_keybindings(&map);
    assert_eq!(invalid.len(), 2);

    // Override maps to custom command
    assert_eq!(
        match_hotkey_with_map(b'X' as u32, alt_shift(), false, false, "pwsh", Some(&km)),
        Some(WmCommand::OpenWallpapers)
    );
    // Terminal sentinel resolves to configured terminal
    assert_eq!(
        match_hotkey_with_map(b'C' as u32, alt(), false, false, "pwsh", Some(&km)),
        Some(WmCommand::ShellExec("pwsh".into()))
    );
    // Explicit empty string unbinds default combo
    assert_eq!(
        match_hotkey_with_map(b'W' as u32, alt(), false, false, "pwsh", Some(&km)),
        None
    );
    // Unmentioned combo still falls back to default
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, false, "pwsh", Some(&km)),
        Some(WmCommand::FocusDirection(Direction::Left))
    );
    // Safety branches (paused / resize_mode) ignore custom overrides
    assert_eq!(
        match_hotkey_with_map(b'P' as u32, alt_shift(), false, true, "pwsh", Some(&km)),
        Some(WmCommand::TogglePause)
    );
    assert_eq!(
        match_hotkey_with_map(b'X' as u32, alt_shift(), false, true, "pwsh", Some(&km)),
        None
    );
    assert_eq!(
        match_hotkey_with_map(0x1B, Modifiers::default(), true, false, "pwsh", Some(&km)),
        Some(WmCommand::DisableBindingMode("resize".into()))
    );
}

#[test]
fn injected_key_filter_blocks_llkhf_injected_own_tag_and_vk_packet() {
    assert!(is_injected_key_event(LLKHF_INJECTED, 0, b'H' as u32));
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        FROSTBAR_INJECTED_TAG,
        b'H' as u32
    ));
    assert!(is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        0,
        VK_PACKET.0 as u32
    ));
    assert!(!is_injected_key_event(
        KBDLLHOOKSTRUCT_FLAGS(0),
        0,
        b'H' as u32
    ));
}

#[test]
fn toggle_sticky_command_parse_and_hotkey() {
    assert_eq!(
        WmCommand::parse("toggle-sticky"),
        Some(WmCommand::ToggleSticky)
    );
    assert_eq!(
        match_hotkey(b'Y' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::ToggleSticky)
    );
    assert_eq!(
        match_hotkey(b'P' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::TogglePause)
    );
}

#[test]
fn alt_space_opens_palette_and_respects_override_unbind() {
    // Default: Alt+Space -> OpenPalette; Alt+P resize stays untouched.
    assert_eq!(
        match_hotkey(0x20, alt(), false, false, "wt"),
        Some(WmCommand::OpenPalette)
    );
    assert_eq!(
        match_hotkey(b'P' as u32, alt(), false, false, "wt"),
        Some(WmCommand::Resize {
            dw_pct: 2.0,
            dh_pct: 0.0
        })
    );
    assert_eq!(
        WmCommand::parse("open-palette"),
        Some(WmCommand::OpenPalette)
    );

    let mut map = BTreeMap::new();
    map.insert("alt+x".into(), "open-palette".into());
    map.insert("alt+space".into(), "".into()); // explicit unbind of the default
    let (km, invalid) = compile_keybindings(&map);
    assert!(invalid.is_empty());
    assert_eq!(
        match_hotkey_with_map(b'X' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::OpenPalette)
    );
    assert_eq!(
        match_hotkey_with_map(0x20, alt(), false, false, "wt", Some(&km)),
        None
    );
    // Unmentioned combos still fall back to built-in defaults.
    assert_eq!(
        match_hotkey_with_map(b'H' as u32, alt(), false, false, "wt", Some(&km)),
        Some(WmCommand::FocusDirection(Direction::Left))
    );
}

#[test]
fn pick_color_command_hotkey_and_cheatsheet_wired() {
    assert_eq!(
        WmCommand::parse("pick-color"),
        Some(WmCommand::PickColor { rgb: false })
    );
    assert_eq!(
        WmCommand::parse("pick-color --rgb"),
        Some(WmCommand::PickColor { rgb: true })
    );
    assert_eq!(WmCommand::parse("pick-color --hsl"), None);
    assert_eq!(WmCommand::parse("pick-color --rgb extra"), None);
    assert_eq!(
        match_hotkey(b'C' as u32, alt_shift(), false, false, "wt"),
        Some(WmCommand::PickColor { rgb: false })
    );
    // Ensure Alt+C stays mapped to CycleFocus.
    assert_eq!(
        match_hotkey(b'C' as u32, alt(), false, false, "wt"),
        Some(WmCommand::CycleFocus)
    );
    let cfg = frostbar::core::config::WmConfig::default();
    let en = frostbar::wm::hotkeys::effective_keybindings(&cfg, frostbar::core::i18n::Lang::En);
    let vi = frostbar::wm::hotkeys::effective_keybindings(&cfg, frostbar::core::i18n::Lang::Vi);
    assert!(en.iter().any(|i| i.combo == "Alt+Shift+C"));
    assert!(vi.iter().any(|i| i.combo == "Alt+Shift+C"));
}

#[test]
fn audio_quick_commands_parse_strictly() {
    assert_eq!(
        WmCommand::parse("audio-next-output"),
        Some(WmCommand::CycleAudioOutput)
    );
    assert_eq!(
        WmCommand::parse("audio-toggle-mute"),
        Some(WmCommand::ToggleMute)
    );
    assert_eq!(WmCommand::parse("audio-next-output extra"), None);
    assert_eq!(WmCommand::parse("audio-toggle-mute extra"), None);
}

#[test]
fn media_quick_commands_parse_strictly() {
    assert_eq!(
        WmCommand::parse("media-toggle"),
        Some(WmCommand::MediaToggle)
    );
    assert_eq!(WmCommand::parse("media-next"), Some(WmCommand::MediaNext));
    assert_eq!(WmCommand::parse("media-prev"), Some(WmCommand::MediaPrev));
    assert_eq!(WmCommand::parse("media-toggle extra"), None);
    assert_eq!(WmCommand::parse("media-next 1"), None);
    assert_eq!(WmCommand::parse("media-prev foo"), None);
}

#[test]
fn brightness_commands_parse_and_resolve_strictly() {
    use frostbar::wm::resolve_brightness_target;
    assert_eq!(
        WmCommand::parse("brightness 0"),
        Some(WmCommand::SetBrightness(0))
    );
    assert_eq!(
        WmCommand::parse("brightness 75%"),
        Some(WmCommand::SetBrightness(75))
    );
    assert_eq!(
        WmCommand::parse("brightness 100"),
        Some(WmCommand::SetBrightness(100))
    );
    assert_eq!(
        WmCommand::parse("brightness +10"),
        Some(WmCommand::AdjustBrightness(10))
    );
    assert_eq!(
        WmCommand::parse("brightness -15%"),
        Some(WmCommand::AdjustBrightness(-15))
    );
    for invalid in [
        "brightness",
        "brightness 101",
        "brightness +0",
        "brightness -0",
        "brightness +101",
        "brightness -101",
        "brightness abc",
        "brightness 50 extra",
    ] {
        assert_eq!(WmCommand::parse(invalid), None, "expected None: {invalid}");
    }
    assert_eq!(
        resolve_brightness_target(None, &WmCommand::SetBrightness(40)),
        Some(40)
    );
    assert_eq!(
        resolve_brightness_target(Some(60), &WmCommand::SetBrightness(120)),
        Some(100)
    );
    assert_eq!(
        resolve_brightness_target(None, &WmCommand::AdjustBrightness(10)),
        None
    );
    assert_eq!(
        resolve_brightness_target(Some(95), &WmCommand::AdjustBrightness(10)),
        Some(100)
    );
    assert_eq!(
        resolve_brightness_target(Some(5), &WmCommand::AdjustBrightness(-10)),
        Some(0)
    );
}

#[test]
fn system_toggle_commands_parse_strictly() {
    for (raw, expected) in [
        ("toggle-caffeine", WmCommand::ToggleCaffeine),
        ("toggle-dnd", WmCommand::ToggleDnd),
        ("toggle-bluetooth", WmCommand::ToggleBluetooth),
        ("toggle-theme", WmCommand::ToggleTheme),
        ("screenshot", WmCommand::Screenshot),
    ] {
        assert_eq!(WmCommand::parse(raw), Some(expected), "failed: {raw}");
        assert_eq!(
            WmCommand::parse(&format!("{raw} extra")),
            None,
            "should reject extra arg: {raw}"
        );
    }
}

#[test]
fn system_utility_commands_parse_strictly() {
    for (raw, expected) in [
        ("open-notifications", WmCommand::OpenNotifications),
        ("open-settings", WmCommand::OpenSettings),
        ("lock-workstation", WmCommand::LockWorkstation),
        ("power-plan-next", WmCommand::CyclePowerPlan),
        ("wallpaper-next", WmCommand::NextWallpaper),
        ("wallpaper-random", WmCommand::RandomWallpaper),
        ("glass-variant-next", WmCommand::CycleGlassVariant),
        ("glass-appearance-next", WmCommand::CycleGlassAppearance),
        ("theme-next", WmCommand::CycleTheme),
        ("lang-toggle", WmCommand::ToggleLanguage),
        ("open-calendar", WmCommand::OpenCalendar),
        ("open-control", WmCommand::OpenControl),
        ("open-system", WmCommand::OpenSystem),
        ("open-media", WmCommand::OpenMedia),
        ("close-popup", WmCommand::ClosePopup),
        ("refresh-state", WmCommand::RefreshState),
        ("switch-windows", WmCommand::SwitchWindows),
        ("open-config", WmCommand::OpenConfig),
        ("toggle-bar-autohide", WmCommand::ToggleBarAutohide),
    ] {
        assert_eq!(WmCommand::parse(raw), Some(expected), "failed: {raw}");
        assert_eq!(
            WmCommand::parse(&format!("{raw} extra")),
            None,
            "should reject extra arg: {raw}"
        );
    }
}

#[test]
fn volume_commands_parse_and_clamp_strictly() {
    use frostbar::wm::resolve_volume_target;
    assert_eq!(WmCommand::parse("volume 0"), Some(WmCommand::SetVolume(0)));
    assert_eq!(
        WmCommand::parse("volume 65%"),
        Some(WmCommand::SetVolume(65))
    );
    assert_eq!(
        WmCommand::parse("volume 100"),
        Some(WmCommand::SetVolume(100))
    );
    assert_eq!(
        WmCommand::parse("volume +10"),
        Some(WmCommand::AdjustVolume(10))
    );
    assert_eq!(
        WmCommand::parse("volume -15%"),
        Some(WmCommand::AdjustVolume(-15))
    );
    for invalid in [
        "volume",
        "volume 101",
        "volume +0",
        "volume -0",
        "volume +101",
        "volume -101",
        "volume abc",
        "volume 50 extra",
    ] {
        assert_eq!(WmCommand::parse(invalid), None, "expected None: {invalid}");
    }
    assert_eq!(
        resolve_volume_target(None, &WmCommand::SetVolume(40)),
        Some(40)
    );
    assert_eq!(
        resolve_volume_target(Some(60), &WmCommand::SetVolume(120)),
        Some(100)
    );
    assert_eq!(
        resolve_volume_target(None, &WmCommand::AdjustVolume(10)),
        None
    );
    assert_eq!(
        resolve_volume_target(Some(95), &WmCommand::AdjustVolume(10)),
        Some(100)
    );
    assert_eq!(
        resolve_volume_target(Some(5), &WmCommand::AdjustVolume(-10)),
        Some(0)
    );
}
