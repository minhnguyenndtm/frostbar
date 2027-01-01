use super::detect_clamped_min_size;
use super::frame_inset_limit;
use super::helpers::should_track_owned_companion;
use crate::wm::tree::Rect;

#[test]
fn frame_inset_limit_scales_with_window_dpi() {
    assert_eq!(frame_inset_limit(0), 24);
    assert_eq!(frame_inset_limit(96), 24);
    assert_eq!(frame_inset_limit(144), 36);
    assert_eq!(frame_inset_limit(192), 48);
}

#[test]
fn owned_companion_filter_excludes_unsafe_classes_and_invalid_windows() {
    let rect = |width, height| Rect {
        left: 0,
        top: 0,
        right: width,
        bottom: height,
    };
    assert!(should_track_owned_companion(
        "WindowShadow",
        rect(10, 1046),
        true,
        false
    ));
    assert!(should_track_owned_companion(
        "WinUI3Host",
        rect(800, 480),
        true,
        false
    ));
    for class in [
        "PseudoConsoleWindow",
        "FrostBar",
        "FrostBarBorder",
        "FrostBarTooltip",
        "IME",
        "MSCTFIME UI",
        "Shell_TrayWnd",
        "Progman",
        "WorkerW",
    ] {
        assert!(!should_track_owned_companion(
            class,
            rect(100, 50),
            true,
            false
        ));
    }
    assert!(!should_track_owned_companion(
        "PseudoConsoleWindow",
        rect(0, 0),
        true,
        false
    ));
    assert!(!should_track_owned_companion(
        "WindowShadow",
        rect(0, 100),
        true,
        false
    ));
    assert!(!should_track_owned_companion(
        "WindowShadow",
        rect(100, 0),
        true,
        false
    ));
    assert!(!should_track_owned_companion(
        "WindowShadow",
        rect(100, 50),
        true,
        true
    ));
    assert!(!should_track_owned_companion(
        "WindowShadow",
        rect(100, 50),
        false,
        false
    ));
}

#[test]
fn clamped_min_size_updates_when_timeout_but_position_accepted() {
    let req = Rect {
        left: -435,
        top: -1034,
        right: 194,
        bottom: -8,
    };
    let actual = Rect {
        left: -435,
        top: -1034,
        right: 287,
        bottom: -8,
    };
    assert_eq!(
        detect_clamped_min_size(req, actual, (0, 0), None),
        Some((722, 0))
    );
}

#[test]
fn clamped_min_size_ignores_unmoved_hung_window_without_mmi() {
    let req = Rect {
        left: -435,
        top: -1034,
        right: 194,
        bottom: -8,
    };
    let old_unmoved = Rect {
        left: -1072,
        top: -1034,
        right: -124,
        bottom: -8,
    };
    assert_eq!(
        detect_clamped_min_size(req, old_unmoved, (0, 0), None),
        None
    );
}

#[test]
fn clamped_min_size_uses_queried_mmi_and_max_with_actual() {
    let req = Rect {
        left: 0,
        top: 0,
        right: 629,
        bottom: 1026,
    };
    let actual = Rect {
        left: 0,
        top: 0,
        right: 722,
        bottom: 1026,
    };
    assert_eq!(
        detect_clamped_min_size(req, actual, (0, 0), Some((700, 481))),
        Some((722, 481))
    );
}

#[test]
fn atomic_write_preserves_prior_file_and_parses_corrupt_json() {
    let dir = std::env::temp_dir().join(format!("frostbar-ledger-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("hidden.json");
    super::ledger::write_file_atomic(&path, br#"[1,2,3]"#).expect("first write");
    assert_eq!(
        super::ledger::parse_hidden_state(&std::fs::read_to_string(&path).unwrap()),
        vec![(1, 0, 0), (2, 0, 0), (3, 0, 0)]
    );
    super::ledger::write_file_atomic(&path, br#"[4,5]"#).expect("overwrite");
    assert_eq!(
        super::ledger::parse_hidden_state(&std::fs::read_to_string(&path).unwrap()),
        vec![(4, 0, 0), (5, 0, 0)]
    );
    assert!(super::ledger::parse_hidden_state("{corrupt").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn parse_hidden_state_accepts_tagged_and_legacy_entries() {
    assert_eq!(
        super::ledger::parse_hidden_state(
            r#"[{"hwnd":10,"pid":20},{"hwnd":15,"pid":25,"creation_time":999},30]"#
        ),
        vec![(10, 20, 0), (15, 25, 999), (30, 0, 0)]
    );
}

#[test]
fn unhide_persisted_ignores_non_window_value() {
    super::ledger::unhide_persisted(0x7FFF_FFFC_isize, 12345, 999);
}

static LEDGER_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn unmark_hidden_reports_whether_entry_was_removed() {
    let _guard = LEDGER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let raw = 0x7FFF_FFFE_isize;
    super::ledger::mark_hidden(raw);
    assert!(super::ledger::unmark_hidden(raw));
    assert!(!super::ledger::unmark_hidden(raw));
}

#[test]
fn unhide_all_tracked_reads_and_removes_leftover_persisted_entries() {
    let _guard = LEDGER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("frostbar-unhide-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("hidden.json");
    let orphan = 0x7FFF_FFFE_isize;
    super::ledger::write_file_atomic(&path, format!("[{orphan}]").as_bytes())
        .expect("write leftover ledger");
    super::ledger::mark_hidden(orphan);
    super::ledger::unhide_all_tracked_at(&path);
    assert!(!path.exists());
    assert!(!super::ledger::is_hidden_by_us(orphan));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn startup_unhide_recovers_disk_only_ledger_entries_with_empty_ram_set() {
    let _guard = LEDGER_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("frostbar-startup-unhide-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("hidden.json");
    let orphan = 0x7FFF_FFFD_isize;
    super::ledger::unmark_hidden(orphan);
    super::ledger::write_file_atomic(&path, format!("[{orphan}]").as_bytes())
        .expect("write leftover ledger");
    assert!(!super::ledger::is_hidden_by_us(orphan));
    super::ledger::unhide_all_tracked_at(&path);
    assert!(!path.exists());
    assert!(!super::ledger::is_hidden_by_us(orphan));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn split_command_line_handles_unquoted_paths_with_spaces() {
    assert_eq!(
        super::helpers::split_command_line(r"C:\Program Files\My App\app.exe --flag 1"),
        (
            r"C:\Program Files\My App\app.exe".to_string(),
            "--flag 1".to_string()
        )
    );
    assert_eq!(
        super::helpers::split_command_line(r#""C:\Program Files\My App\app.exe" --flag"#),
        (
            r"C:\Program Files\My App\app.exe".to_string(),
            "--flag".to_string()
        )
    );
    assert_eq!(
        super::helpers::split_command_line("notepad.exe foo.txt"),
        ("notepad.exe".to_string(), "foo.txt".to_string())
    );
    assert_eq!(
        super::helpers::split_command_line(r"\\server\share\tool.exe /q"),
        (r"\\server\share\tool.exe".to_string(), "/q".to_string())
    );
}
