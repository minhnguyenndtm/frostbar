use std::collections::{BTreeMap, HashSet};

use frostbar::core::config::{Config, ScratchpadConfig, WindowRule, WmConfig};
use frostbar::wm::hotkeys::{match_mark_mode_key, parse_key_combo, Modifiers};
use frostbar::wm::rules::{evaluate_rules, RuleAction, WindowMatchInfo};
use frostbar::wm::session::{apply_session, capture_session, WmSessionSnapshot, SESSION_VERSION};
use frostbar::wm::tree::{MonitorRect, Rect, WmTree};
use frostbar::wm::win32::is_owned_app_dialog;
use frostbar::wm::WmCommand;

fn single_monitor_tree() -> (WmTree, WmConfig) {
    let cfg = WmConfig::default();
    let mons = vec![MonitorRect {
        id: "DISPLAY1".into(),
        device_name: "DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    }];
    (WmTree::new(mons, &cfg), cfg)
}

#[test]
fn rules_ignore_extended_ime_and_localized_pip_and_uwp_vi() {
    let cfg = WmConfig::default();
    // WM-15: IME processes & classes
    for proc in [
        "OpenKey64.exe",
        "GoTiengViet.exe",
        "ctfmon.exe",
        "ChsIME.exe",
        "TabTip.exe",
    ] {
        assert_eq!(
            evaluate_rules(
                &WindowMatchInfo {
                    process: proc,
                    class: "SomeClass",
                    title: "",
                },
                &cfg
            ),
            RuleAction::Ignore,
            "expected IME process {proc} to be ignored"
        );
    }
    for cls in [
        "IME",
        "MSCTFIME UI",
        "CicMarshalWndClass",
        "MSIME_Popup",
        "Sogou_TSF_UI",
    ] {
        assert_eq!(
            evaluate_rules(
                &WindowMatchInfo {
                    process: "unknown_ime.exe",
                    class: cls,
                    title: "",
                },
                &cfg
            ),
            RuleAction::Ignore,
            "expected IME class {cls} to be ignored"
        );
    }

    // WM-19: multi-locale PiP
    for title in [
        "Picture-in-Picture",
        "Hình trong hình",
        "HÌNH TRONG HÌNH",
        "Bild-im-Bild",
        "画中画",
    ] {
        assert_eq!(
            evaluate_rules(
                &WindowMatchInfo {
                    process: "msedge.exe",
                    class: "Chrome_WidgetWin_1",
                    title,
                },
                &cfg
            ),
            RuleAction::Ignore,
            "expected localized PiP title '{title}' to be ignored"
        );
    }

    // WM-20: ApplicationFrameHost localized VI + user rule override
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "ApplicationFrameHost.exe",
                class: "ApplicationFrameWindow",
                title: "Máy tính",
            },
            &cfg
        ),
        RuleAction::Floating
    );
    let mut cfg_override = cfg.clone();
    cfg_override.rules.push(WindowRule {
        process: Some("ApplicationFrameHost.exe".into()),
        title: Some("*Máy tính*".into()),
        action: Some("tiling".into()),
        ..WindowRule::default()
    });
    assert_eq!(
        evaluate_rules(
            &WindowMatchInfo {
                process: "ApplicationFrameHost.exe",
                class: "ApplicationFrameWindow",
                title: "Máy tính",
            },
            &cfg_override
        ),
        RuleAction::Tiling
    );
}

#[test]
fn owned_app_dialog_classifier_distinguishes_dialogs_from_shadows() {
    let big = Rect {
        left: 0,
        top: 0,
        right: 420,
        bottom: 280,
    };
    let tiny = Rect {
        left: 0,
        top: 0,
        right: 80,
        bottom: 40,
    };
    // Standard Win32 dialog class `#32770`
    assert!(is_owned_app_dialog("#32770", 0x00C8_0000, 0, big));
    // Custom dialog with WS_CAPTION | WS_DLGFRAME
    assert!(is_owned_app_dialog("Qt6Dialog", 0x00C0_0000, 0, big));
    // Rejects shadows/tooltips (no caption, or toolwindow, or noactivate, or too small)
    assert!(!is_owned_app_dialog("WindowShadow", 0x8000_0000, 0, big));
    assert!(!is_owned_app_dialog(
        "#32770",
        0x00C8_0000,
        0x0000_0080,
        big
    )); // WS_EX_TOOLWINDOW
    assert!(!is_owned_app_dialog(
        "#32770",
        0x00C8_0000,
        0x0800_0000,
        big
    )); // WS_EX_NOACTIVATE
    assert!(!is_owned_app_dialog("#32770", 0x00C8_0000, 0, tiny));
}

#[test]
fn background_show_on_desk_does_not_exit_desk_or_steal_focus() {
    let (mut tree, _cfg) = single_monitor_tree();
    let r = Rect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    assert!(tree.add_window(10, "App1".into(), "app.exe".into(), r, false, Some("1")));
    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, None);

    // WM-05: background window arrives while on `0 Desk`
    assert!(tree.add_window_background(20, "Bg".into(), "bg.exe".into(), r, false));
    assert!(tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, None);
    assert_eq!(tree.windows[&20].workspace_id, "1");
}

#[test]
fn marks_commands_hotkeys_jump_prune_and_session_roundtrip() {
    assert_eq!(
        WmCommand::parse("mark-set"),
        Some(WmCommand::EnterMarkMode { jump: false })
    );
    assert_eq!(
        WmCommand::parse("mark-jump"),
        Some(WmCommand::EnterMarkMode { jump: true })
    );
    assert_eq!(
        WmCommand::parse("mark-set A"),
        Some(WmCommand::MarkSet('a'))
    );
    assert_eq!(
        WmCommand::parse("mark-jump z"),
        Some(WmCommand::MarkJump('z'))
    );
    assert_eq!(
        WmCommand::parse("mark-clear m"),
        Some(WmCommand::MarkClear('m'))
    );
    assert_eq!(WmCommand::parse("mark-set 1"), None);
    assert_eq!(WmCommand::parse("mark-set ab"), None);

    let c1 = parse_key_combo("Alt+Shift+Apostrophe").expect("parse Alt+Shift+Apostrophe");
    let c2 = parse_key_combo("Alt+'").expect("parse Alt+'");
    assert_eq!(c1.vk, 0xDE);
    assert!(c1.alt && c1.shift);
    assert_eq!(c2.vk, 0xDE);
    assert!(c2.alt && !c2.shift);

    assert_eq!(
        match_mark_mode_key(0x41, Modifiers::default(), false),
        Some(WmCommand::MarkSet('a'))
    );
    assert_eq!(
        match_mark_mode_key(0x42, Modifiers::default(), true),
        Some(WmCommand::MarkJump('b'))
    );
    assert_eq!(
        match_mark_mode_key(0x1B, Modifiers::default(), true),
        Some(WmCommand::DisableBindingMode("mark-jump".into()))
    );

    let (mut tree, _cfg) = single_monitor_tree();
    let r = Rect {
        left: 0,
        top: 46,
        right: 900,
        bottom: 700,
    };
    tree.add_window(101, "Code".into(), "code.exe".into(), r, false, Some("1"));
    tree.add_window(
        202,
        "Browser".into(),
        "msedge.exe".into(),
        r,
        false,
        Some("2"),
    );
    assert!(tree.set_mark('c', 101));
    assert!(tree.set_mark('b', 202));

    // Focus WS 2, jump to mark 'c' on WS 1
    tree.focus_workspace("2");
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("2"));
    assert!(tree.jump_mark('c'));
    assert_eq!(tree.focused_hwnd, Some(101));
    assert_eq!(tree.focused_workspace_name().as_deref(), Some("1"));

    // Jump from `0 Desk` exits desk cleanly
    assert!(tree.toggle_desktop());
    assert!(tree.any_monitor_on_desk());
    assert!(tree.jump_mark('b'));
    assert!(!tree.any_monitor_on_desk());
    assert_eq!(tree.focused_hwnd, Some(202));

    // Session roundtrip preserves live marks & skips dead marks
    let snap = capture_session(&tree);
    assert_eq!(snap.marks.get(&'c'), Some(&101));
    assert_eq!(snap.marks.get(&'b'), Some(&202));
    let json = serde_json::to_string(&snap).expect("serialize");
    let decoded: WmSessionSnapshot = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(decoded.marks, snap.marks);

    // Backward-compatibility with v0.8.0 session JSON missing `marks` and `named_scratchpads`
    let v08_json = r#"{"version":1,"workspaces":{},"windows":[],"scratchpad":[]}"#;
    let v08: WmSessionSnapshot = serde_json::from_str(v08_json).expect("parse v0.8 session");
    assert_eq!(v08.version, SESSION_VERSION);
    assert!(v08.marks.is_empty());
    assert!(v08.named_scratchpads.is_empty());

    // Removing a marked window auto-prunes the mark
    assert!(tree.remove_window(101));
    assert!(!tree.marks.contains_key(&'c'));
    assert!(!tree.jump_mark('c'));
}

#[test]
fn named_scratchpads_toggle_independently_detach_and_persist() {
    assert_eq!(
        WmCommand::parse("scratchpad-toggle terminal"),
        Some(WmCommand::ToggleNamedScratchpad("terminal".into()))
    );
    assert_eq!(WmCommand::parse("scratchpad-toggle"), None);

    let mut cfg: Config = serde_json::from_str(
        r#"{"wm":{"scratchpads":{"term":{"command":"wt.exe","process":"WindowsTerminal.exe","width":1000,"height":650},"bad":{"command":"","process":""}}}}"#,
    )
    .expect("parse scratchpads config");
    cfg.normalize();
    assert_eq!(cfg.wm.scratchpads.len(), 1);
    let term_cfg = &cfg.wm.scratchpads["term"];
    assert_eq!(term_cfg.width, Some(1000));
    assert_eq!(term_cfg.height, Some(650));

    let (mut tree, wm_cfg) = single_monitor_tree();
    let r = Rect {
        left: 0,
        top: 46,
        right: 900,
        bottom: 700,
    };
    tree.add_window(10, "Main".into(), "code.exe".into(), r, false, Some("1"));
    tree.add_window(20, "Term".into(), "wt.exe".into(), r, false, Some("1"));
    tree.add_window(
        30,
        "Notes".into(),
        "notepad.exe".into(),
        r,
        false,
        Some("1"),
    );

    // Assign two independent slots: "term" hidden, "notes" visible
    assert!(tree.assign_named_scratchpad("term", 20, Some((1000, 650)), false));
    assert!(tree.assign_named_scratchpad("notes", 30, Some((800, 500)), true));

    let plan1 = tree.compute_layout(&wm_cfg);
    assert!(plan1.hide_hwnds.contains(&20));
    assert!(plan1.show_hwnds.contains(&30));
    assert_eq!(plan1.focus_hwnd, Some(30));

    // Toggle "term" visible without hiding "notes"
    assert_eq!(
        tree.toggle_named_scratchpad("term", Some((1000, 650))),
        Some(true)
    );
    let plan2 = tree.compute_layout(&wm_cfg);
    assert!(plan2.show_hwnds.contains(&20));
    assert!(plan2.show_hwnds.contains(&30));
    assert_eq!(plan2.focus_hwnd, Some(20));

    // Session snapshot captures named scratchpads and restores them hidden on restart
    let snap = capture_session(&tree);
    assert_eq!(snap.named_scratchpads.get("term"), Some(&20));
    assert_eq!(snap.named_scratchpads.get("notes"), Some(&30));

    let (mut restored, _) = single_monitor_tree();
    restored.add_window(10, "Main".into(), "code.exe".into(), r, false, Some("1"));
    restored.add_window(20, "Term".into(), "wt.exe".into(), r, false, Some("1"));
    restored.add_window(
        30,
        "Notes".into(),
        "notepad.exe".into(),
        r,
        false,
        Some("1"),
    );
    let live: HashSet<isize> = [10, 20, 30].into_iter().collect();
    apply_session(&mut restored, &snap, &live);
    assert_eq!(restored.named_scratchpads["term"].hwnd, Some(20));
    assert!(!restored.named_scratchpads["term"].visible);

    // Moving a named scratchpad window to a workspace detaches it cleanly (cycle-005 invariant)
    assert!(tree.move_window_to_workspace(20, "2", false));
    assert_eq!(tree.named_scratchpads["term"].hwnd, None);
    assert!(!tree.is_in_any_scratchpad(20));

    // Removing a named scratchpad window clears its slot
    assert!(tree.remove_window(30));
    assert_eq!(tree.named_scratchpads["notes"].hwnd, None);

    // Also verify ScratchpadConfig default is valid
    assert_eq!(ScratchpadConfig::default().width, None);
    let _unused: BTreeMap<String, ScratchpadConfig> = cfg.wm.scratchpads;
}
