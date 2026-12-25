use super::detect_clamped_min_size;
use super::helpers::should_track_owned_companion;
use crate::wm::tree::Rect;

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
        vec![1, 2, 3]
    );
    super::ledger::write_file_atomic(&path, br#"[4,5]"#).expect("overwrite");
    assert_eq!(
        super::ledger::parse_hidden_state(&std::fs::read_to_string(&path).unwrap()),
        vec![4, 5]
    );
    assert!(super::ledger::parse_hidden_state("{corrupt").is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
