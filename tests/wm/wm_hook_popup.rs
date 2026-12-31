use std::collections::BTreeMap;
use std::sync::atomic::Ordering;

use frostbar::core::config::{Config, WmConfig};
use frostbar::core::i18n::Lang;
use frostbar::core::state::{
    AppState, POPUP_CONTROL, POPUP_MEDIA, POPUP_NONE, POPUP_OTHER, POPUP_SYSTEM,
};
use frostbar::wm::hotkeys::{
    compile_keybindings, effective_keybindings, match_hotkey_ext, match_mark_mode_key, Modifiers,
};
use frostbar::wm::tree::{is_desk_name, Direction, MonitorRect, Rect, WmTree};
use frostbar::wm::WmCommand;

fn mon_rect(idx: usize, rect: Rect, dpi: f32, is_primary: bool) -> MonitorRect {
    MonitorRect {
        id: format!(r"\\.\DISPLAY{}", idx + 1),
        device_name: format!(r"\\.\DISPLAY{}", idx + 1),
        rect,
        dpi,
        is_primary,
    }
}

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

#[test]
fn kb22_modal_modes_and_popup_flags_coordinate_cleanly() {
    let state = AppState::new(Config::default());
    let popup_flag = state.active_popup_flag();
    assert_eq!(popup_flag.load(Ordering::Acquire), POPUP_NONE);

    for (code, expected_ctrl, expected_sys, expected_media) in [
        (POPUP_CONTROL, true, false, false),
        (POPUP_SYSTEM, false, true, false),
        (POPUP_MEDIA, false, false, true),
        (POPUP_OTHER, false, false, false),
    ] {
        state.set_active_popup(code);
        assert_eq!(popup_flag.load(Ordering::Acquire), code);
        assert_eq!(state.is_control_popup_open(), expected_ctrl);
        assert_eq!(state.is_system_popup_open(), expected_sys);
        assert_eq!(state.is_media_popup_open(), expected_media);
    }
    state.set_active_popup(POPUP_NONE);
    assert_eq!(popup_flag.load(Ordering::Acquire), POPUP_NONE);

    let cfg = WmConfig::default();
    let mut tree = WmTree::new(
        vec![mon_rect(
            0,
            Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            96.0,
            true,
        )],
        &cfg,
    );
    for mode in ["resize", "merge", "mark-set", "mark-jump"] {
        tree.set_binding_mode(Some(mode.to_string()));
        let exported = tree.to_wm_state();
        assert_eq!(
            exported.binding_modes,
            vec![(mode.to_string(), Some(mode.to_string()))]
        );
        tree.set_binding_mode(None);
        assert!(tree.to_wm_state().binding_modes.is_empty());
    }

    // While resize/merge are active, plain navigation keys are swallowed; once cleared they pass through.
    let none = Modifiers::default();
    assert_eq!(
        match_hotkey_ext(b'H' as u32, none, true, false, false, 5.0, "wt", None),
        Some(WmCommand::ResizeEdge {
            dx_pct: -5.0,
            dy_pct: 0.0
        })
    );
    assert_eq!(
        match_hotkey_ext(b'L' as u32, none, false, true, false, 5.0, "wt", None),
        Some(WmCommand::MergeDirection(Direction::Right))
    );
    for vk in [
        b'H' as u32,
        b'J' as u32,
        b'K' as u32,
        b'L' as u32,
        0x25,
        0x26,
        0x27,
        0x28,
        0x0D,
        0x1B,
    ] {
        assert_eq!(
            match_hotkey_ext(vk, none, false, false, false, 5.0, "wt", None),
            None
        );
    }

    // Verify EN and VI keybinding cheat sheets expose Overview, Palette, and Resize consistently.
    for lang in [Lang::En, Lang::Vi] {
        let items = effective_keybindings(&cfg, lang);
        assert!(
            items.iter().any(|i| i.combo == "Alt+Shift+Tab"),
            "missing Alt+Shift+Tab in {lang:?}"
        );
        assert!(
            items.iter().any(|i| i.combo == "Alt+Space"),
            "missing Alt+Space in {lang:?}"
        );
        assert!(
            items.iter().any(|i| i.combo == "Alt+R"),
            "missing Alt+R in {lang:?}"
        );
    }
}

#[test]
fn kb22_mark_mode_letters_and_exit_keys() {
    let none = Modifiers::default();
    for vk in 0x41u32..=0x5A {
        let ch = ((vk - 0x41) as u8 + b'a') as char;
        assert_eq!(
            match_mark_mode_key(vk, none, false),
            Some(WmCommand::MarkSet(ch))
        );
        assert_eq!(
            match_mark_mode_key(vk, none, true),
            Some(WmCommand::MarkJump(ch))
        );
    }
    for (vk, mods) in [
        (0x1B, none),
        (0x0D, none),
        (b'A' as u32, alt()),
        (
            b'A' as u32,
            Modifiers {
                ctrl: true,
                ..Default::default()
            },
        ),
    ] {
        assert_eq!(
            match_mark_mode_key(vk, mods, false),
            Some(WmCommand::DisableBindingMode("mark-set".into()))
        );
        assert_eq!(
            match_mark_mode_key(vk, mods, true),
            Some(WmCommand::DisableBindingMode("mark-jump".into()))
        );
    }
}

#[test]
fn kb23_switcher_active_flag_and_popup_hotkeys_with_custom_keymap() {
    let state = AppState::new(Config::default());
    let flag = state.switcher_active_flag();
    assert!(!state.switcher_active());
    state.set_switcher_active(true);
    assert!(flag.load(Ordering::Acquire));
    state.set_switcher_active(false);
    assert!(!state.switcher_active());

    for (vk, mods, expected) in [
        (0x20, alt(), WmCommand::OpenPalette),
        (b'N' as u32, alt(), WmCommand::OpenNotes),
        (0xBC, alt(), WmCommand::OpenQuickSettings),
        (b'W' as u32, alt(), WmCommand::OpenWallpapers),
        (b'V' as u32, alt_shift(), WmCommand::OpenClipboard),
        (0x09, alt_shift(), WmCommand::OpenOverview),
    ] {
        assert_eq!(
            match_hotkey_ext(vk, mods, false, false, false, 5.0, "wt", None),
            Some(expected)
        );
    }

    // Custom keymap can override or unbind popup hotkeys, while paused still overrides everything.
    let mut map = BTreeMap::new();
    map.insert("alt+shift+tab".into(), "open-settings".into());
    map.insert("alt+n".into(), "".into());
    let (km, invalid) = compile_keybindings(&map);
    assert!(invalid.is_empty());
    assert_eq!(
        match_hotkey_ext(0x09, alt_shift(), false, false, false, 5.0, "wt", Some(&km)),
        Some(WmCommand::OpenSettings)
    );
    assert_eq!(
        match_hotkey_ext(
            b'N' as u32,
            alt(),
            false,
            false,
            false,
            5.0,
            "wt",
            Some(&km)
        ),
        None
    );
    assert_eq!(
        match_hotkey_ext(0x09, alt_shift(), false, false, true, 5.0, "wt", Some(&km)),
        None
    );
    assert_eq!(
        match_hotkey_ext(
            b'P' as u32,
            alt_shift(),
            false,
            false,
            true,
            5.0,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::TogglePause)
    );
    assert_eq!(
        match_hotkey_ext(
            b'E' as u32,
            alt_shift(),
            false,
            false,
            true,
            5.0,
            "wt",
            Some(&km)
        ),
        Some(WmCommand::WmExit)
    );
}

#[test]
fn kb21_desk_hides_sticky_scratchpad_isolated_and_mark_jump_exits_desk() {
    let cfg = WmConfig::default();
    let m0 = mon_rect(
        0,
        Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        96.0,
        true,
    );
    let mut tree = WmTree::new(vec![m0], &cfg);
    let ws1 = tree.focused_workspace_name().unwrap();

    tree.add_window(
        10,
        "Marked".into(),
        "a.exe".into(),
        Rect {
            left: 50,
            top: 50,
            right: 650,
            bottom: 450,
        },
        false,
        Some(&ws1),
    );
    tree.add_window(
        20,
        "Sticky".into(),
        "s.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        },
        false,
        Some(&ws1),
    );
    tree.add_window(
        30,
        "Scratch".into(),
        "sp.exe".into(),
        Rect {
            left: 200,
            top: 200,
            right: 800,
            bottom: 600,
        },
        false,
        Some(&ws1),
    );

    assert!(tree.set_focus(10));
    assert!(tree.set_mark_focused('a'));
    assert!(tree.set_focus(20));
    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.move_to_scratchpad(30));
    assert!(!tree.scratchpad_visible);

    // Enter 0 Desk: both normal and sticky windows are hidden; exported state reports on_desk & sticky_hwnds.
    assert!(tree.toggle_desktop());
    let exported = tree.to_wm_state();
    assert!(exported.on_desk);
    assert!(exported.sticky_hwnds.contains(&20));
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));
    let desk_plan = tree.compute_layout(&cfg);
    assert!(desk_plan.hide_hwnds.contains(&10));
    assert!(desk_plan.hide_hwnds.contains(&20));
    assert!(desk_plan.hide_hwnds.contains(&30));

    // Toggle scratchpad on 0 Desk: only scratchpad appears; WS 1 and sticky stay hidden.
    assert!(tree.toggle_scratchpad());
    let sp_plan = tree.compute_layout(&cfg);
    assert!(sp_plan.show_hwnds.contains(&30));
    assert!(!sp_plan.show_hwnds.contains(&10));
    assert!(!sp_plan.show_hwnds.contains(&20));
    assert!(tree.toggle_scratchpad());

    // Jump mark 'a' from 0 Desk: exits desk, restores WS 1, focuses 'a', and shows sticky again.
    assert!(tree.jump_mark('a'));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_workspace_name().as_deref(), Some(ws1.as_str()));
    assert_eq!(tree.focused_hwnd, Some(10));
    let after_plan = tree.compute_layout(&cfg);
    assert!(after_plan.show_hwnds.contains(&10));
    assert!(after_plan.show_hwnds.contains(&20));
}

#[test]
fn desk_and_new_window_signed_i32_multi_dpi_monitors() {
    let cfg = WmConfig::default();
    let m0 = mon_rect(
        0,
        Rect {
            left: -1920,
            top: -1080,
            right: 0,
            bottom: 0,
        },
        96.0,
        true,
    );
    let m1 = mon_rect(
        1,
        Rect {
            left: 0,
            top: 0,
            right: 2560,
            bottom: 1440,
        },
        144.0,
        false,
    );
    let mut tree = WmTree::new(vec![m0.clone(), m1.clone()], &cfg);
    let ws0 = tree.displayed_ws[&m0.id].clone();
    assert_eq!(tree.focused_monitor_idx, 0);

    // New window whose initial rect sits on the secondary positive-coord monitor still lands on focused ws0.
    assert!(tree.add_window(
        101,
        "CrossMon".into(),
        "app.exe".into(),
        Rect {
            left: 200,
            top: 200,
            right: 1000,
            bottom: 800,
        },
        true,
        None,
    ));
    assert_eq!(tree.windows[&101].workspace_id, ws0);

    // Sticky window on negative-coordinate monitor hides on 0 Desk, 0 Desk refuses move_workspace_direction,
    // and exit_desktop_all restores negative monitor coords cleanly.
    assert!(tree.set_focus(101));
    assert!(tree.toggle_sticky(&cfg));
    assert!(tree.toggle_desktop());
    assert!(tree.displayed_ws.values().all(|w| is_desk_name(w)));
    assert!(tree
        .workspaces
        .iter()
        .filter(|(name, _)| is_desk_name(name))
        .all(|(_, ws)| ws.is_empty()));
    assert!(!tree.move_workspace_direction(Direction::Right));

    assert!(tree.exit_desktop_all());
    assert_eq!(tree.focused_monitor_idx, 0);
    assert_eq!(tree.displayed_ws[&m0.id], ws0);
    let exported = tree.to_wm_state();
    assert!(!exported.on_desk);
    assert_eq!(exported.monitors[0].x, -1920);
    assert_eq!(exported.monitors[0].y, -1080);
    assert_eq!(exported.monitors[1].x, 0);
    assert_eq!(exported.monitors[1].y, 0);
}
