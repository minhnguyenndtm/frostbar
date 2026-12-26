use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use frostbar::core::config::{WindowRule, WmConfig};
use frostbar::wm::rules::{
    evaluate_rules_detail, matches_pattern, RuleAction, RuleMatch, WindowMatchInfo,
};
use frostbar::wm::session::{
    apply_session, capture_session, load_session, save_session, WindowSnapshot, WmSessionSnapshot,
    WorkspaceSnapshot, SESSION_VERSION,
};
use frostbar::wm::tree::{LayoutMode, MonitorRect, Rect, WindowMode, WmTree};
use frostbar::wm::win32::{should_ignore_empty_ws_fallback, BuiltinWmSender};
use frostbar::wm::{WmCommand, WmSender};

fn info<'a>(process: &'a str, class: &'a str, title: &'a str) -> WindowMatchInfo<'a> {
    WindowMatchInfo {
        process,
        class,
        title,
    }
}

fn monitors() -> Vec<MonitorRect> {
    vec![
        MonitorRect {
            id: "m0".into(),
            device_name: r"\\.\DISPLAY1".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 96.0,
            is_primary: true,
        },
        MonitorRect {
            id: "m1".into(),
            device_name: r"\\.\DISPLAY2".into(),
            rect: Rect {
                left: -1080,
                top: 0,
                right: 0,
                bottom: 1920,
            },
            dpi: 144.0,
            is_primary: false,
        },
    ]
}

struct TempDir(PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("frostbar-t15-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[allow(clippy::permissions_set_readonly_false)]
fn make_writable(path: &Path) {
    if let Ok(meta) = std::fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(path, perms);
    }
}

#[test]
fn matches_pattern_handles_wildcards_unicode_and_edge_cases() {
    assert!(matches_pattern("foo*bar", "fooXYZbar"));
    assert!(matches_pattern("*a*b*c*", "xxAyyBzzCww"));
    assert!(matches_pattern("a*b*c", "abc"));
    assert!(!matches_pattern("a*b*c", "abx"));

    // Consecutive wildcards collapse to a single wildcard.
    assert!(matches_pattern("a**b", "ab"));
    assert!(matches_pattern("a***b", "axxxb"));
    assert!(matches_pattern("***", "anything"));
    assert!(matches_pattern("**", ""));
    assert!(matches_pattern("*", ""));
    assert!(matches_pattern("*", "text"));

    // Unicode and case-insensitive matching.
    assert!(matches_pattern("ÄPFEL*", "äpfel korb"));
    assert!(matches_pattern("*ÜBER*", "ein über test"));
    assert!(matches_pattern("CAFÉ", "café"));

    // Empty pattern and empty text.
    assert!(matches_pattern("", ""));
    assert!(!matches_pattern("", "x"));
    assert!(!matches_pattern("a*", ""));
    assert!(!matches_pattern("*a", ""));
    assert!(!matches_pattern("abc", "ab"));

    // Long non-matching pattern completes in linear time without backtracking blowup.
    let pattern = format!("*{}b*", "a*".repeat(2000));
    let text = "a".repeat(5000);
    let started = Instant::now();
    assert!(!matches_pattern(&pattern, &text));
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn evaluate_rules_detail_covers_and_exe_stripping_border_geometry() {
    let cfg = WmConfig {
        rules: vec![WindowRule {
            process: Some("  code.exe  ".into()),
            class: Some("*Win_1".into()),
            title: Some("*Docs*".into()),
            action: Some("floating".into()),
            workspace: Some(" 2 ".into()),
            centered: Some(true),
            width: Some(800),
            height: Some(600),
            border: Some(false),
            sticky: None,
        }],
        ..WmConfig::default()
    };
    let detail = evaluate_rules_detail(
        &info("CODE.EXE", "Chrome_WidgetWin_1", "My Docs - Editor"),
        &cfg,
    );
    assert_eq!(
        detail,
        RuleMatch {
            action: RuleAction::Floating,
            workspace: Some("2".into()),
            centered: true,
            size: Some((800, 600)),
            fullscreen: false,
            border: Some(false),
            sticky: false,
        }
    );

    // Missing one AND field or class mismatch falls through to the default.
    assert_eq!(
        evaluate_rules_detail(&info("code.exe", "Chrome_WidgetWin_1", "Settings"), &cfg),
        RuleMatch::default()
    );
    assert_eq!(
        evaluate_rules_detail(&info("code.exe", "OtherClass", "Docs"), &cfg),
        RuleMatch::default()
    );

    // Rule process without ".exe" also matches the executable name.
    let cfg_no_ext = WmConfig {
        rules: vec![WindowRule {
            process: Some("notepad".into()),
            action: Some("ignore".into()),
            ..Default::default()
        }],
        ..WmConfig::default()
    };
    assert_eq!(
        evaluate_rules_detail(&info("Notepad.EXE", "Edit", "x"), &cfg_no_ext).action,
        RuleAction::Ignore
    );
}

#[test]
fn evaluate_rules_detail_first_match_and_empty_rule() {
    let cfg = WmConfig {
        rules: vec![
            // No match fields never matches.
            WindowRule {
                action: Some("ignore".into()),
                ..Default::default()
            },
            WindowRule {
                process: Some("tool".into()),
                action: Some("floating".into()),
                ..Default::default()
            },
            WindowRule {
                process: Some("tool*".into()),
                action: Some("ignore".into()),
                ..Default::default()
            },
        ],
        ..WmConfig::default()
    };
    assert_eq!(
        evaluate_rules_detail(&info("tool.exe", "Cls", "Title"), &cfg).action,
        RuleAction::Floating
    );

    // Only a partial size set yields no size; centered defaults to false.
    let partial = WmConfig {
        rules: vec![WindowRule {
            process: Some("tool".into()),
            width: Some(500),
            action: Some("fullscreen".into()),
            ..Default::default()
        }],
        ..WmConfig::default()
    };
    let detail = evaluate_rules_detail(&info("tool.exe", "Cls", "Title"), &partial);
    assert_eq!(detail.action, RuleAction::Tiling);
    assert!(detail.fullscreen);
    assert_eq!(detail.size, None);
    assert!(!detail.centered);
    assert_eq!(detail.border, None);
}

#[test]
fn evaluate_rules_detail_legacy_and_builtin_rules() {
    let cfg = WmConfig {
        extra_ignore_processes: vec!["  Spotify.exe ".into()],
        extra_floating_processes: vec!["mytool".into()],
        ..WmConfig::default()
    };
    assert_eq!(
        evaluate_rules_detail(&info("spotify.exe", "Cls", "Title"), &cfg),
        RuleMatch {
            action: RuleAction::Ignore,
            ..RuleMatch::default()
        }
    );
    assert_eq!(
        evaluate_rules_detail(&info("MyTool.EXE", "Cls", "Title"), &cfg),
        RuleMatch {
            action: RuleAction::Floating,
            ..RuleMatch::default()
        }
    );

    // Built-in process and class ignore lists.
    for proc_name in [
        "frostbar.exe",
        "zebar.exe",
        "TextInputHost.exe",
        "PowerToys.Runner.exe",
    ] {
        assert_eq!(
            evaluate_rules_detail(&info(proc_name, "Cls", "Title"), &cfg).action,
            RuleAction::Ignore,
            "{proc_name} should be ignored"
        );
    }
    for class in ["Progman", "Shell_TrayWnd", "FrostBarWm"] {
        assert_eq!(
            evaluate_rules_detail(&info("app.exe", class, "Title"), &cfg).action,
            RuleAction::Ignore,
            "{class} should be ignored"
        );
    }

    // Picture-in-picture detection is class + title based.
    assert_eq!(
        evaluate_rules_detail(
            &info("chrome.exe", "Chrome_WidgetWin_1", "Picture-in-Picture"),
            &cfg
        )
        .action,
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules_detail(&info("chrome.exe", "Chrome_WidgetWin_1", "YouTube"), &cfg).action,
        RuleAction::Tiling
    );

    // Office secondary windows are ignored, main windows are tiled.
    assert_eq!(
        evaluate_rules_detail(&info("EXCEL.EXE", "XLMAIN", "Book1"), &cfg).action,
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules_detail(&info("EXCEL.EXE", "#32770", "Dialog"), &cfg).action,
        RuleAction::Ignore
    );

    // Built-in floating utilities.
    assert_eq!(
        evaluate_rules_detail(&info("CalculatorApp.exe", "Cls", "Calc"), &cfg).action,
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules_detail(
            &info("ApplicationFrameHost.exe", "Cls", "Windows Settings"),
            &cfg
        )
        .action,
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules_detail(&info("notepad.exe", "Edit", "Text"), &cfg).action,
        RuleAction::Tiling
    );
}

#[test]
fn session_roundtrip_restores_layout_floating_scratchpad_and_filters_dead_hwnds() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(monitors(), &cfg);
    let rect = Rect {
        left: 100,
        top: 100,
        right: 500,
        bottom: 400,
    };
    assert!(tree.add_window(10, "A".into(), "app.exe".into(), rect, false, Some("1")));
    assert!(tree.add_window(11, "B".into(), "app.exe".into(), rect, false, Some("1")));
    assert!(tree.add_window(12, "C".into(), "app.exe".into(), rect, true, Some("2")));
    assert!(tree.add_window(13, "D".into(), "app.exe".into(), rect, false, Some("1")));
    assert!(tree.move_to_scratchpad(13));

    tree.workspaces.get_mut("1").unwrap().layout_mode =
        LayoutMode::MasterStack { master_ratio: 0.6 };
    tree.workspaces.get_mut("1").unwrap().display_name = Some("Main".into());
    tree.workspaces.get_mut("2").unwrap().layout_mode = LayoutMode::Monocle;
    tree.workspaces.get_mut("2").unwrap().display_name = Some("Chat".into());
    tree.workspaces.get_mut("3").unwrap().layout_mode = LayoutMode::Bsp;
    tree.workspaces.get_mut("3").unwrap().display_name = None;

    let captured = capture_session(&tree);
    assert_eq!(captured.version, SESSION_VERSION);
    assert_eq!(captured.scratchpad, vec![13]);
    assert_eq!(captured.windows.len(), 4);

    let temp = TempDir::new("roundtrip");
    let path = temp.path().join("nested").join("session.json");
    save_session(&path, &captured).expect("save creates parent dirs");
    let loaded = load_session(&path).expect("load saved session");
    assert_eq!(loaded, captured);

    let mut restored = WmTree::new(monitors(), &cfg);
    for hwnd in [10, 11, 12, 13] {
        assert!(restored.add_window(
            hwnd,
            format!("W{hwnd}"),
            "app.exe".into(),
            rect,
            false,
            Some("1")
        ));
    }
    let live: HashSet<isize> = [10, 11, 12, 13, 999].into_iter().collect();
    apply_session(&mut restored, &loaded, &live);

    let ws1 = restored.workspaces.get("1").unwrap();
    assert_eq!(
        ws1.layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.6 }
    );
    assert_eq!(ws1.display_name.as_deref(), Some("Main"));
    let ws2 = restored.workspaces.get("2").unwrap();
    assert_eq!(ws2.layout_mode, LayoutMode::Monocle);
    assert_eq!(ws2.display_name.as_deref(), Some("Chat"));
    let ws3 = restored.workspaces.get("3").unwrap();
    assert_eq!(ws3.layout_mode, LayoutMode::Bsp);
    assert_eq!(ws3.display_name, None);

    assert_eq!(restored.windows[&10].workspace_id, "1");
    assert_eq!(restored.windows[&11].workspace_id, "1");
    assert_eq!(restored.windows[&12].workspace_id, "2");
    assert!(matches!(
        restored.windows[&12].mode,
        WindowMode::Floating(_)
    ));
    assert!(restored.workspaces["2"].floating_order.contains(&12));
    assert!(restored.scratchpad.contains(&13));
    assert!(matches!(
        restored.windows[&13].mode,
        WindowMode::Floating(_)
    ));

    // Dead or unknown HWNDs in the snapshot are ignored.
    let snap_with_dead = WmSessionSnapshot {
        version: SESSION_VERSION,
        workspaces: BTreeMap::new(),
        windows: vec![
            WindowSnapshot {
                hwnd: 999,
                process_name: "dead.exe".into(),
                workspace_id: "1".into(),
                is_floating: true,
            },
            WindowSnapshot {
                hwnd: 777,
                process_name: "never-added.exe".into(),
                workspace_id: "1".into(),
                is_floating: false,
            },
        ],
        scratchpad: vec![888],
        ..WmSessionSnapshot::default()
    };
    let live_with_dead: HashSet<isize> = [999, 888].into_iter().collect();
    let before = capture_session(&restored);
    apply_session(&mut restored, &snap_with_dead, &live_with_dead);
    assert_eq!(capture_session(&restored), before);
    assert!(!restored.windows.contains_key(&999));
    assert!(!restored.windows.contains_key(&777));
    assert!(!restored.scratchpad.contains(&888));
}

#[test]
fn session_load_rejects_missing_corrupt_and_wrong_version() {
    let temp = TempDir::new("bad-load");
    assert_eq!(load_session(&temp.path().join("missing.json")), None);

    let corrupt = temp.path().join("corrupt.json");
    std::fs::write(&corrupt, "{ not valid json").unwrap();
    assert_eq!(load_session(&corrupt), None);

    // Valid JSON but wrong shape.
    let wrong_shape = temp.path().join("shape.json");
    std::fs::write(&wrong_shape, "{\"version\":1}").unwrap();
    assert_eq!(load_session(&wrong_shape), None);

    let stale = temp.path().join("stale.json");
    let snap = WmSessionSnapshot {
        version: SESSION_VERSION + 1,
        ..WmSessionSnapshot::default()
    };
    save_session(&stale, &snap).unwrap();
    assert_eq!(load_session(&stale), None);
}

#[test]
fn session_atomic_save_preserves_prior_valid_file_on_failure() {
    let temp = TempDir::new("atomic");
    let path = temp.path().join("session.json");
    let mut workspaces = BTreeMap::new();
    workspaces.insert(
        "1".to_string(),
        WorkspaceSnapshot {
            layout_mode: LayoutMode::Monocle,
            display_name: Some("Keep".into()),
        },
    );
    let original = WmSessionSnapshot {
        version: SESSION_VERSION,
        workspaces,
        windows: Vec::new(),
        scratchpad: Vec::new(),
        ..WmSessionSnapshot::default()
    };
    save_session(&path, &original).unwrap();
    assert_eq!(load_session(&path), Some(original.clone()));

    // Make the destination read-only so the atomic rename fails.
    let mut perms = std::fs::metadata(&path).unwrap().permissions();
    perms.set_readonly(true);
    std::fs::set_permissions(&path, perms).unwrap();

    let replacement = WmSessionSnapshot {
        version: SESSION_VERSION,
        workspaces: BTreeMap::new(),
        windows: Vec::new(),
        scratchpad: vec![42],
        ..WmSessionSnapshot::default()
    };
    let result = save_session(&path, &replacement);
    make_writable(&path);

    assert!(result.is_err(), "overwriting a read-only file must fail");
    assert_eq!(
        load_session(&path),
        Some(original),
        "prior valid session must survive failed atomic write"
    );
    let leftovers: Vec<String> = std::fs::read_dir(temp.path())
        .unwrap()
        .filter_map(|e| e.ok())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "no temp files left behind: {leftovers:?}"
    );
}

#[test]
fn should_ignore_empty_ws_fallback_covers_all_branches() {
    // focused_hwnd_is_none == false always returns false.
    for win_in_ws in [false, true] {
        for guard in [false, true] {
            for overlay in [false, true] {
                for cursor in [false, true] {
                    for down in [false, true] {
                        assert!(!should_ignore_empty_ws_fallback(
                            false, win_in_ws, guard, overlay, cursor, down
                        ));
                    }
                }
            }
        }
    }

    // Window already in the focused workspace always returns false.
    for guard in [false, true] {
        for overlay in [false, true] {
            for cursor in [false, true] {
                for down in [false, true] {
                    assert!(!should_ignore_empty_ws_fallback(
                        true, true, guard, overlay, cursor, down
                    ));
                }
            }
        }
    }

    // Switch guard blocks fallback unless cursor is inside and button is down.
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, false, false, false
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, false, false, true
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, false, true, false
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, true, false, false
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, true, false, true
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, true, true, true, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, true, true, true, true
    ));

    // After-overlay branch only applies when cursor is outside the window.
    assert!(should_ignore_empty_ws_fallback(
        true, false, false, true, false, false
    ));
    assert!(should_ignore_empty_ws_fallback(
        true, false, false, true, false, true
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, true, true, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, true, true, true
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, false, false, false
    ));
    assert!(!should_ignore_empty_ws_fallback(
        true, false, false, false, true, false
    ));
}

#[test]
fn builtin_wm_sender_channel_delivers_commands_and_shutdown() {
    let (sender, rx) = BuiltinWmSender::channel_for_test();
    let wm_sender = WmSender::from_builtin(sender.clone());

    wm_sender.send("focus --workspace 2");
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(500)),
        Ok(WmCommand::FocusWorkspace("2".into()))
    );

    wm_sender.send("not-a-valid-command");
    assert_eq!(rx.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));

    wm_sender.send_cmd(WmCommand::ReloadConfig);
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(500)),
        Ok(WmCommand::ReloadConfig)
    );

    sender.send(WmCommand::Redraw);
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(500)),
        Ok(WmCommand::Redraw)
    );

    wm_sender.shutdown();
    assert_eq!(
        rx.recv_timeout(Duration::from_millis(500)),
        Ok(WmCommand::Shutdown)
    );
}
