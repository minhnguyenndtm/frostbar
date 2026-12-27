use std::time::{Duration, Instant};

use frostbar::core::config::{Config, StartupAppConfig, WmConfig, MAX_STARTUP_APPS};
use frostbar::wm::tree::{MonitorRect, Rect, WmTree};
use frostbar::wm::win32::{
    claim_pending_startup_workspace, normalize_process_stem, plan_startup_launches,
    prune_expired_startup_launches, startup_app_already_running, startup_app_process_name,
    PendingStartupLaunch, STARTUP_LAUNCH_TTL,
};
use frostbar::wm::WmCommand;

fn mon() -> MonitorRect {
    MonitorRect {
        id: r"\\.\DISPLAY1".into(),
        device_name: r"\\.\DISPLAY1".into(),
        rect: Rect {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        },
        dpi: 96.0,
        is_primary: true,
    }
}

#[test]
fn startup_apps_default_empty_and_normalize_filters_and_caps() {
    let default_cfg = Config::default();
    assert!(default_cfg.wm.startup_apps.is_empty());

    let raw = r#"{
        "wm": {
            "startup_apps": [
                { "command": "  wt  ", "process": "  WindowsTerminal.exe ", "workspace": " 1 " },
                { "command": "notepad.exe", "workspace": "2", "launch_on_startup": false },
                { "command": "   ", "workspace": "2" },
                { "command": "code", "workspace": "   " },
                { "command": "code", "workspace": "0" },
                { "command": "code", "workspace": "0-1" },
                { "command": "calc.exe", "process": "   ", "workspace": "3" }
            ]
        }
    }"#;
    let mut cfg: Config = serde_json::from_str(raw).expect("valid config json");
    cfg.normalize();

    assert_eq!(cfg.wm.startup_apps.len(), 3);
    assert_eq!(
        cfg.wm.startup_apps[0],
        StartupAppConfig {
            command: "wt".into(),
            process: Some("WindowsTerminal.exe".into()),
            workspace: "1".into(),
            launch_on_startup: true,
        }
    );
    assert_eq!(
        cfg.wm.startup_apps[1],
        StartupAppConfig {
            command: "notepad.exe".into(),
            process: None,
            workspace: "2".into(),
            launch_on_startup: false,
        }
    );
    assert_eq!(
        cfg.wm.startup_apps[2],
        StartupAppConfig {
            command: "calc.exe".into(),
            process: None,
            workspace: "3".into(),
            launch_on_startup: true,
        }
    );

    // Cap at MAX_STARTUP_APPS (32).
    let mut wm = WmConfig::default();
    for i in 0..(MAX_STARTUP_APPS + 10) {
        wm.startup_apps.push(StartupAppConfig {
            command: format!("app{i}.exe"),
            process: None,
            workspace: "1".into(),
            launch_on_startup: true,
        });
    }
    wm.normalize();
    assert_eq!(wm.startup_apps.len(), MAX_STARTUP_APPS);
    assert_eq!(wm.startup_apps[0].command, "app0.exe");
    assert_eq!(
        wm.startup_apps[MAX_STARTUP_APPS - 1].command,
        format!("app{}.exe", MAX_STARTUP_APPS - 1)
    );
}

#[test]
fn startup_process_resolution_and_dedupe_respect_workspace_and_scratchpad() {
    assert_eq!(normalize_process_stem("Code.EXE"), "code");
    assert_eq!(
        normalize_process_stem(r#""C:\Program Files\VS Code\Code.exe""#),
        "code"
    );
    assert_eq!(normalize_process_stem("foo/bar/Notepad.Exe"), "notepad");

    let explicit = StartupAppConfig {
        command: "wt -p PowerShell".into(),
        process: Some("WindowsTerminal.EXE".into()),
        workspace: "1".into(),
        launch_on_startup: true,
    };
    assert_eq!(
        startup_app_process_name(&explicit).as_deref(),
        Some("windowsterminal")
    );

    let inferred_quoted = StartupAppConfig {
        command: r#""C:\Program Files\App\MyApp.exe" --new-window"#.into(),
        process: None,
        workspace: "2".into(),
        launch_on_startup: true,
    };
    assert_eq!(
        startup_app_process_name(&inferred_quoted).as_deref(),
        Some("myapp")
    );

    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon()], &cfg);
    let r = Rect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    assert!(tree.add_window(
        101,
        "PowerShell".into(),
        "WindowsTerminal.exe".into(),
        r,
        false,
        Some("1"),
    ));
    assert!(tree.add_window(102, "Editor".into(), "myapp".into(), r, false, Some("1"),));

    // Matches WindowsTerminal on workspace "1" regardless of .exe casing.
    assert!(startup_app_already_running(&tree, &explicit));
    // MyApp is on workspace "1", NOT workspace "2" -> not yet running in target workspace.
    assert!(!startup_app_already_running(&tree, &inferred_quoted));

    // A window stashed in a scratchpad does not count as running on its old workspace.
    assert!(tree.move_to_scratchpad(101));
    assert!(!startup_app_already_running(&tree, &explicit));

    // Desk target is never considered running.
    let desk_entry = StartupAppConfig {
        command: "myapp.exe".into(),
        process: None,
        workspace: "0".into(),
        launch_on_startup: true,
    };
    assert!(!startup_app_already_running(&tree, &desk_entry));
}

#[test]
fn pending_startup_workspace_matches_fifo_and_expires_after_ttl() {
    let t0 = Instant::now();
    let mut pending = vec![
        PendingStartupLaunch {
            process: "code".into(),
            workspace: "2".into(),
            launched_at: t0,
        },
        PendingStartupLaunch {
            process: "code".into(),
            workspace: "4".into(),
            launched_at: t0 + Duration::from_secs(2),
        },
        PendingStartupLaunch {
            process: "notepad".into(),
            workspace: "3".into(),
            launched_at: t0,
        },
    ];

    // Unrelated process leaves queue untouched.
    assert_eq!(
        claim_pending_startup_workspace(&mut pending, "firefox.exe", t0 + Duration::from_secs(1)),
        None
    );
    assert_eq!(pending.len(), 3);

    // FIFO match for "Code.EXE" -> workspace "2" first.
    assert_eq!(
        claim_pending_startup_workspace(&mut pending, "Code.EXE", t0 + Duration::from_secs(3)),
        Some("2".into())
    );
    assert_eq!(pending.len(), 2);

    // After TTL from t0 (11s), notepad (at t0) expires while second code (at t0+2s, age 9s) survives.
    let t_after_t0 = t0 + STARTUP_LAUNCH_TTL + Duration::from_secs(1);
    assert_eq!(
        claim_pending_startup_workspace(&mut pending, "notepad.exe", t_after_t0),
        None
    );
    assert_eq!(pending.len(), 1);
    assert_eq!(
        claim_pending_startup_workspace(&mut pending, "code", t_after_t0),
        Some("4".into())
    );
    assert!(pending.is_empty());

    // Direct prune drops expired entries cleanly.
    pending.push(PendingStartupLaunch {
        process: "wt".into(),
        workspace: "1".into(),
        launched_at: t0,
    });
    prune_expired_startup_launches(
        &mut pending,
        t0 + STARTUP_LAUNCH_TTL + Duration::from_secs(1),
    );
    assert!(pending.is_empty());
}

#[test]
fn plan_startup_launches_filters_auto_dedupes_running_and_pending() {
    let cfg = WmConfig::default();
    let mut tree = WmTree::new(vec![mon()], &cfg);
    let r = Rect {
        left: 100,
        top: 100,
        right: 900,
        bottom: 700,
    };
    assert!(tree.add_window(
        201,
        "Already Open".into(),
        "WindowsTerminal.exe".into(),
        r,
        false,
        Some("1"),
    ));

    let entries = vec![
        StartupAppConfig {
            command: "wt".into(),
            process: Some("WindowsTerminal".into()),
            workspace: "1".into(),
            launch_on_startup: true,
        },
        StartupAppConfig {
            command: "code".into(),
            process: None,
            workspace: "2".into(),
            launch_on_startup: true,
        },
        StartupAppConfig {
            command: "code --new-window".into(),
            process: None,
            workspace: "3".into(),
            launch_on_startup: false,
        },
        StartupAppConfig {
            command: "ignored.exe".into(),
            process: None,
            workspace: "0".into(),
            launch_on_startup: true,
        },
    ];

    let t0 = Instant::now();
    let mut pending = Vec::new();

    // Auto startup: skips already-running wt@1, launch_on_startup=false code@3, and desk@0.
    let auto_cmds = plan_startup_launches(&tree, &entries, &mut pending, true, t0);
    assert_eq!(auto_cmds, vec!["code".to_string()]);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].process, "code");
    assert_eq!(pending[0].workspace, "2");

    // Manual trigger right away: code@2 is still pending so not double-launched,
    // while code@3 (launch_on_startup=false) IS launched for workspace "3".
    let manual_cmds = plan_startup_launches(
        &tree,
        &entries,
        &mut pending,
        false,
        t0 + Duration::from_secs(1),
    );
    assert_eq!(manual_cmds, vec!["code --new-window".to_string()]);
    assert_eq!(pending.len(), 2);
    assert_eq!(pending[1].workspace, "3");
}

#[test]
fn launch_startup_command_parses_strictly() {
    assert_eq!(
        WmCommand::parse("launch-startup"),
        Some(WmCommand::LaunchStartupApps)
    );
    assert_eq!(
        WmCommand::parse("  launch-startup  "),
        Some(WmCommand::LaunchStartupApps)
    );
    assert_eq!(WmCommand::parse("launch-startup extra"), None);
    assert_eq!(WmCommand::parse("launch-startup --all"), None);
}
