use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use frostbar::core::config::WmConfig;
use frostbar::core::i18n::{
    format_layout_loaded, format_layout_missing, format_layout_save_err, format_layout_saved, Lang,
};
use frostbar::core::palette::{build_entries, PaletteAction};
use frostbar::wm::session::{
    apply_layout_snapshot, capture_layout_snapshot, load_layouts_store, load_named_layout,
    save_named_layout, validate_layout_name, WorkspaceLayoutSnapshot, WorkspaceSnapshot,
    LAYOUTS_VERSION, MAX_LAYOUT_SNAPSHOTS,
};
use frostbar::wm::tree::{LayoutMode, MonitorRect, Rect, WmTree};
use frostbar::wm::WmCommand;

static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

fn temp_layouts_file(tag: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir()
        .join(format!("frostbar-f9-{tag}-{}-{id}", std::process::id()))
        .join("layouts.json")
}

fn two_monitors() -> Vec<MonitorRect> {
    vec![
        MonitorRect {
            id: r"\\.\DISPLAY1".into(),
            device_name: r"\\.\DISPLAY1".into(),
            rect: Rect {
                left: 0,
                top: 0,
                right: 1920,
                bottom: 1080,
            },
            dpi: 1.0,
            is_primary: true,
        },
        MonitorRect {
            id: r"\\.\DISPLAY2".into(),
            device_name: r"\\.\DISPLAY2".into(),
            rect: Rect {
                left: 1920,
                top: 0,
                right: 3840,
                bottom: 1080,
            },
            dpi: 1.0,
            is_primary: false,
        },
    ]
}

#[test]
fn validate_layout_name_accepts_safe_and_rejects_unsafe() {
    assert_eq!(validate_layout_name("default").as_deref(), Some("default"));
    assert_eq!(
        validate_layout_name("  work-2  ").as_deref(),
        Some("work-2")
    );
    assert_eq!(
        validate_layout_name("coding_dual_01").as_deref(),
        Some("coding_dual_01")
    );
    assert_eq!(validate_layout_name(""), None);
    assert_eq!(validate_layout_name("   "), None);
    assert_eq!(validate_layout_name("../evil"), None);
    assert_eq!(validate_layout_name("a/b"), None);
    assert_eq!(validate_layout_name(r"a\b"), None);
    assert_eq!(validate_layout_name("foo bar"), None);
    assert_eq!(validate_layout_name("hi!"), None);
    assert_eq!(validate_layout_name(&"a".repeat(33)), None);
}

#[test]
fn wm_command_parse_save_and_load_layout() {
    assert_eq!(
        WmCommand::parse("save-layout work-1"),
        Some(WmCommand::SaveLayout("work-1".into()))
    );
    assert_eq!(
        WmCommand::parse("load-layout coding_2"),
        Some(WmCommand::LoadLayout("coding_2".into()))
    );
    assert_eq!(WmCommand::parse("save-layout"), None);
    assert_eq!(WmCommand::parse("load-layout"), None);
    assert_eq!(WmCommand::parse("save-layout a b"), None);
    assert_eq!(WmCommand::parse("save-layout ../bad"), None);
    assert_eq!(WmCommand::parse("load-layout a/b"), None);
}

#[test]
fn save_load_round_trip_missing_corrupt_and_limit() {
    let path = temp_layouts_file("store");
    let dir = path.parent().unwrap().to_path_buf();
    let _ = std::fs::remove_dir_all(&dir);

    assert_eq!(load_layouts_store(&path), None);
    assert_eq!(load_named_layout(&path, "work"), None);

    let mut snap = WorkspaceLayoutSnapshot::default();
    snap.workspaces.insert(
        "1".into(),
        WorkspaceSnapshot {
            layout_mode: LayoutMode::MasterStack { master_ratio: 0.6 },
            display_name: Some("Code".into()),
        },
    );
    snap.workspace_monitors
        .insert("1".into(), r"\\.\DISPLAY2".into());

    assert_eq!(
        save_named_layout(&path, "work", snap.clone()).unwrap(),
        "work"
    );
    assert_eq!(load_named_layout(&path, "work"), Some(snap.clone()));
    assert_eq!(load_named_layout(&path, "missing"), None);

    // No leftover atomic temp files.
    let entries: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(entries, vec!["layouts.json".to_string()]);

    // Corrupt JSON and wrong version both return None cleanly.
    std::fs::write(&path, "{not valid json").unwrap();
    assert_eq!(load_layouts_store(&path), None);
    std::fs::write(
        &path,
        serde_json::json!({ "version": LAYOUTS_VERSION + 1, "snapshots": {} }).to_string(),
    )
    .unwrap();
    assert_eq!(load_layouts_store(&path), None);

    // Start fresh after bad file and enforce snapshot count limit.
    for i in 0..MAX_LAYOUT_SNAPSHOTS {
        save_named_layout(&path, &format!("s{i}"), snap.clone()).unwrap();
    }
    assert!(save_named_layout(&path, "overflow", snap.clone()).is_err());
    // Overwriting an existing snapshot still works at the cap.
    assert_eq!(save_named_layout(&path, "s0", snap).unwrap(), "s0");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn capture_and_apply_layout_skips_desk_and_moves_monitors() {
    let cfg = WmConfig {
        workspaces: vec!["1".into(), "2".into()],
        ..WmConfig::default()
    };
    let mut tree = WmTree::new(two_monitors(), &cfg);
    tree.focus_workspace("1");
    tree.rename_focused_workspace(Some("Code".into()));
    tree.set_layout(LayoutMode::Grid);
    tree.focus_workspace("2");
    tree.rename_focused_workspace(Some("Docs".into()));
    tree.set_layout(LayoutMode::Monocle);

    // Add a desk workspace and ensure capture skips it.
    tree.toggle_desktop();
    let captured = capture_layout_snapshot(&tree);
    assert!(!captured.workspaces.contains_key("0"));
    assert!(!captured.workspaces.contains_key("0-2"));
    assert!(!captured.workspace_monitors.contains_key("0"));
    assert_eq!(captured.workspaces["1"].layout_mode, LayoutMode::Grid);
    assert_eq!(
        captured.workspaces["1"].display_name.as_deref(),
        Some("Code")
    );

    // Exit desk and mutate state + add a floating window on workspace "1".
    tree.toggle_desktop();
    tree.add_window(
        101,
        "Pad".into(),
        "notepad.exe".into(),
        Rect {
            left: 100,
            top: 100,
            right: 500,
            bottom: 400,
        },
        true,
        Some("1"),
    );
    tree.focus_workspace("1");
    tree.rename_focused_workspace(None);
    tree.set_layout(LayoutMode::Bsp);

    // Inject desk & non-existent workspace into snapshot to ensure both are ignored.
    let mut snap = WorkspaceLayoutSnapshot {
        workspaces: BTreeMap::new(),
        workspace_monitors: BTreeMap::new(),
    };
    snap.workspaces.insert(
        "0".into(),
        WorkspaceSnapshot {
            layout_mode: LayoutMode::Monocle,
            display_name: Some("Hacked".into()),
        },
    );
    snap.workspaces.insert(
        "ghost".into(),
        WorkspaceSnapshot {
            layout_mode: LayoutMode::Grid,
            display_name: Some("Ghost".into()),
        },
    );
    snap.workspaces.insert(
        "1".into(),
        WorkspaceSnapshot {
            layout_mode: LayoutMode::MasterStack { master_ratio: 0.6 },
            display_name: Some("Main".into()),
        },
    );
    snap.workspace_monitors
        .insert("1".into(), r"\\.\DISPLAY2".into());
    snap.workspace_monitors
        .insert("0".into(), r"\\.\DISPLAY2".into());
    snap.workspace_monitors
        .insert("2".into(), "UNKNOWN_MONITOR".into());

    let touched = apply_layout_snapshot(&mut tree, &snap);
    assert_eq!(touched, 2);
    assert!(!tree.workspaces.contains_key("ghost"));
    assert_eq!(
        tree.workspaces["1"].layout_mode,
        LayoutMode::MasterStack { master_ratio: 0.6 }
    );
    assert_eq!(tree.workspaces["1"].display_name.as_deref(), Some("Main"));
    assert_eq!(tree.workspaces["1"].monitor_id, r"\\.\DISPLAY2");
    // Unknown monitor falls back safely to primary monitor.
    assert_eq!(tree.workspaces["2"].monitor_id, r"\\.\DISPLAY1");

    // Floating window on moved workspace was recentered onto DISPLAY2.
    if let frostbar::wm::tree::WindowMode::Floating(r) = tree.windows[&101].mode {
        assert!(r.left >= 1920 && r.right <= 3840);
    } else {
        panic!("expected floating window");
    }
}

#[test]
fn palette_and_i18n_layout_commands_en_and_vi() {
    let cfg = WmConfig::default();
    let tree = WmTree::new(two_monitors(), &cfg);
    let wm = tree.to_wm_state();

    for lang in [Lang::En, Lang::Vi] {
        let save = build_entries("> save-layout studio", &wm, lang);
        assert_eq!(
            save[0].action,
            PaletteAction::WmCmd(WmCommand::SaveLayout("studio".into()))
        );
        let load = build_entries("> load-layout studio", &wm, lang);
        assert_eq!(
            load[0].action,
            PaletteAction::WmCmd(WmCommand::LoadLayout("studio".into()))
        );
        let bad = build_entries("> save-layout ../bad", &wm, lang);
        assert!(!bad.iter().any(|e| matches!(
            &e.action,
            PaletteAction::WmCmd(WmCommand::SaveLayout(n)) if n.contains("..")
        )));
        let discover = build_entries("> layout", &wm, lang);
        assert!(discover.iter().any(|e| matches!(
            &e.action,
            PaletteAction::WmCmd(WmCommand::SaveLayout(n)) if n == "default"
        )));
        assert!(discover.iter().any(|e| matches!(
            &e.action,
            PaletteAction::WmCmd(WmCommand::LoadLayout(n)) if n == "default"
        )));

        assert!(format_layout_saved(lang, "studio").contains("studio"));
        assert!(format_layout_loaded(lang, "studio").contains("studio"));
        assert!(format_layout_missing(lang, "studio").contains("studio"));
        assert!(format_layout_save_err(lang, "studio").contains("studio"));
    }
}
