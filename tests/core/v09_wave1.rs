use frostbar::core::config::{BorderConfig, Config, PaletteSnippet};
use frostbar::core::i18n::Lang;
use frostbar::core::palette::{build_entries_full, PaletteAction, PaletteContext};
use frostbar::core::state::{
    AppState, AudioDevice, PowerPlan, WmMonitor, WmState, WmWindow, WmWorkspace,
    MAX_CLIPBOARD_HISTORY,
};
use frostbar::core::theme::ThemePalette;
use frostbar::ui::borders::{border_config_hash, resolve_border_colors};
use frostbar::ui::PowerOp;
use frostbar::wm::win32::WindowInspectInfo;

fn sample_wm_state() -> WmState {
    WmState {
        connected: true,
        monitors: vec![WmMonitor {
            id: "DISPLAY1".into(),
            device_name: "DISPLAY1".into(),
            x: 0,
            y: 0,
            has_focus: true,
            workspaces: vec![WmWorkspace {
                name: "1".into(),
                has_focus: true,
                is_displayed: true,
                windows: vec![
                    WmWindow {
                        id: "101".into(),
                        handle: 101,
                        pid: 0,
                        title: "Notes".into(),
                        process_name: "notepad.exe".into(),
                        has_focus: true,
                        is_minimized: false,
                        has_notification: false,
                    },
                    WmWindow {
                        id: "202".into(),
                        handle: 202,
                        pid: 0,
                        title: "Browser".into(),
                        process_name: "msedge.exe".into(),
                        has_focus: false,
                        is_minimized: false,
                        has_notification: false,
                    },
                ],
                ..Default::default()
            }],
        }],
        mru_hwnds: vec![202, 101],
        ..Default::default()
    }
}

#[test]
fn border_auto_sync_respects_opt_in_and_tracks_theme_palette() {
    let mut cfg = BorderConfig::default();
    assert!(!cfg.auto_sync_theme);

    let nord = ThemePalette::nord();
    let gruvbox = ThemePalette::gruvbox();

    // Opt-in disabled -> keeps manual colors regardless of palette.
    let (manual_a, manual_inact) = resolve_border_colors(&cfg, &nord);
    let (manual_b, manual_inact_b) = resolve_border_colors(&cfg, &gruvbox);
    assert_eq!(manual_a.len(), 3);
    assert_eq!(manual_a[0].r.to_bits(), manual_b[0].r.to_bits());
    assert_eq!(manual_inact.r.to_bits(), manual_inact_b.r.to_bits());
    assert_eq!(
        border_config_hash(&cfg, &manual_a, manual_inact),
        border_config_hash(&cfg, &manual_b, manual_inact_b)
    );

    // Opt-in enabled -> follows active ThemePalette and invalidates hash on switch.
    cfg.auto_sync_theme = true;
    let (nord_a, nord_inact) = resolve_border_colors(&cfg, &nord);
    let (gruv_a, gruv_inact) = resolve_border_colors(&cfg, &gruvbox);
    assert_eq!(nord_a[0].r.to_bits(), nord.accent_cyan.r.to_bits());
    assert_eq!(gruv_a[0].r.to_bits(), gruvbox.accent_cyan.r.to_bits());
    assert_ne!(
        border_config_hash(&cfg, &nord_a, nord_inact),
        border_config_hash(&cfg, &gruv_a, gruv_inact)
    );
}

#[test]
fn window_inspect_rule_json_escapes_and_handles_empty_fields() {
    let json_str = WindowInspectInfo::build_rule_json("my\"app.exe", "Class\\Name");
    let parsed: serde_json::Value = serde_json::from_str(&json_str).expect("valid json");
    assert_eq!(parsed["process"], "my\"app.exe");
    assert_eq!(parsed["class"], "Class\\Name");
    assert_eq!(parsed["action"], "floating");

    let minimal = WindowInspectInfo::build_rule_json("notepad.exe", "");
    let parsed_min: serde_json::Value = serde_json::from_str(&minimal).expect("valid json");
    assert_eq!(parsed_min["process"], "notepad.exe");
    assert!(parsed_min.get("class").is_none());
}

#[test]
fn focused_window_handle_prefers_focused_window_and_falls_back_to_mru() {
    let wm = sample_wm_state();
    assert_eq!(wm.focused_window_handle(), Some(101));

    let fallback = WmState {
        mru_hwnds: vec![999, 888],
        ..Default::default()
    };
    assert_eq!(fallback.focused_window_handle(), Some(999));
}

#[test]
fn palette_inspect_command_shows_rows_and_copy_rule_json() {
    let wm = sample_wm_state();
    let info = WindowInspectInfo {
        hwnd: 0x1234,
        pid: 4242,
        process: "notepad.exe".into(),
        class: "Notepad".into(),
        title: "Untitled - Notepad".into(),
        style: 0x14CF0000,
        ex_style: 0x00000100,
        owner_hwnd: 0,
        rect: [10, 46, 800, 600],
        min_size: Some((200, 120)),
        rule_json: WindowInspectInfo::build_rule_json("notepad.exe", "Notepad"),
    };
    let ctx = PaletteContext {
        inspect: Some(&info),
        focused_workspace: Some("2"),
        ..Default::default()
    };
    let entries = build_entries_full("> inspect", &wm, Lang::En, &ctx);
    assert_eq!(entries.len(), 7);
    assert_eq!(entries[0].badge, "RULE");
    assert_eq!(
        entries[0].action,
        PaletteAction::CopyText(info.rule_json.clone())
    );
    assert_eq!(entries[1].badge, "ADD");
    assert!(entries[1].title.contains("Floating"));
    assert_eq!(entries[2].badge, "ADD");
    assert!(entries[2].title.contains("Ignore"));
    assert_eq!(entries[3].badge, "ADD");
    assert!(entries[3].title.contains("Workspace 2"));
    assert!(entries[4].title.contains("notepad.exe"));
    assert!(entries[4].subtitle.contains("Notepad"));

    let vi_entries = build_entries_full("> inspect", &wm, Lang::Vi, &ctx);
    assert_eq!(vi_entries[1].title, "Thêm rule: Floating");
    assert_eq!(vi_entries[2].title, "Thêm rule: Ignore");
    assert_eq!(vi_entries[3].title, "Thêm rule: Gán workspace 2");

    // Desk workspace must not emit a workspace rule action.
    let desk_ctx = PaletteContext {
        inspect: Some(&info),
        focused_workspace: Some("0-1"),
        ..Default::default()
    };
    let desk_entries = build_entries_full("> inspect", &wm, Lang::En, &desk_ctx);
    assert_eq!(desk_entries.len(), 6);
    assert!(desk_entries
        .iter()
        .all(|e| !e.title.contains("Workspace 0")));

    // Empty process & class omits ADD actions.
    let blank_info = WindowInspectInfo {
        process: "   ".into(),
        class: "".into(),
        ..info.clone()
    };
    let blank_ctx = PaletteContext {
        inspect: Some(&blank_info),
        focused_workspace: Some("2"),
        ..Default::default()
    };
    let blank_entries = build_entries_full("> inspect", &wm, Lang::En, &blank_ctx);
    assert_eq!(blank_entries.len(), 4);
    assert!(blank_entries.iter().all(|e| e.badge != "ADD"));

    // Empty inspect state should not panic.
    let empty_entries = build_entries_full("> inspect", &wm, Lang::Vi, &PaletteContext::default());
    assert_eq!(empty_entries.len(), 1);
    assert_eq!(empty_entries[0].badge, "INFO");
}

#[test]
fn upsert_window_rule_json_preserves_keys_dedups_and_validates() {
    use frostbar::core::config::{upsert_window_rule_json, WindowRule};

    let base = r#"{
        "language": "vi",
        "custom_flag": 42,
        "wm": {
            "inner_gap": 10,
            "rules": [
                { "process": "calc.exe", "action": "floating", "centered": true }
            ]
        }
    }"#;

    // Adding a new rule preserves unrelated keys and existing rules.
    let add_notepad = WindowRule {
        process: Some("notepad.exe".into()),
        class: Some("Notepad".into()),
        action: Some("floating".into()),
        ..Default::default()
    };
    let (after_add, updated) = upsert_window_rule_json(base, &add_notepad).expect("add rule");
    assert!(!updated);
    let v: serde_json::Value = serde_json::from_str(&after_add).unwrap();
    assert_eq!(v["language"], "vi");
    assert_eq!(v["custom_flag"], 42);
    assert_eq!(v["wm"]["inner_gap"], 10);
    assert_eq!(v["wm"]["rules"].as_array().unwrap().len(), 2);

    // Updating the same process (case-insensitive, .exe stripped) preserves centered: true.
    let update_calc = WindowRule {
        process: Some("CALC".into()),
        workspace: Some("3".into()),
        ..Default::default()
    };
    let (after_upd, updated2) =
        upsert_window_rule_json(&after_add, &update_calc).expect("update rule");
    assert!(updated2);
    let v2: serde_json::Value = serde_json::from_str(&after_upd).unwrap();
    assert_eq!(v2["wm"]["rules"].as_array().unwrap().len(), 2);
    assert_eq!(v2["wm"]["rules"][0]["action"], "floating");
    assert_eq!(v2["wm"]["rules"][0]["workspace"], "3");
    assert_eq!(v2["wm"]["rules"][0]["centered"], true);

    // Switching action overwrites action without dropping workspace.
    let ignore_calc = WindowRule {
        process: Some("calc.exe".into()),
        action: Some("ignore".into()),
        ..Default::default()
    };
    let (after_ign, updated3) =
        upsert_window_rule_json(&after_upd, &ignore_calc).expect("ignore calc");
    assert!(updated3);
    let v3: serde_json::Value = serde_json::from_str(&after_ign).unwrap();
    assert_eq!(v3["wm"]["rules"].as_array().unwrap().len(), 2);
    assert_eq!(v3["wm"]["rules"][0]["action"], "ignore");
    assert_eq!(v3["wm"]["rules"][0]["workspace"], "3");

    // Empty config creates wm.rules cleanly.
    let (from_empty, u_empty) = upsert_window_rule_json("", &add_notepad).expect("empty json");
    assert!(!u_empty);
    let ve: serde_json::Value = serde_json::from_str(&from_empty).unwrap();
    assert_eq!(ve["wm"]["rules"].as_array().unwrap().len(), 1);

    // Rejects blank matchers, blank effects, and malformed schema.
    let empty_matcher = WindowRule {
        process: Some("  ".into()),
        action: Some("floating".into()),
        ..Default::default()
    };
    assert!(upsert_window_rule_json("{}", &empty_matcher).is_err());

    let empty_effect = WindowRule {
        process: Some("foo.exe".into()),
        ..Default::default()
    };
    assert!(upsert_window_rule_json("{}", &empty_effect).is_err());
    assert!(upsert_window_rule_json("[]", &add_notepad).is_err());
    assert!(upsert_window_rule_json(r#"{"wm": 123}"#, &add_notepad).is_err());
    assert!(upsert_window_rule_json(r#"{"wm": {"rules": "bad"}}"#, &add_notepad).is_err());
    assert!(upsert_window_rule_json("{bad json", &add_notepad).is_err());
}

#[test]
fn upsert_window_rule_file_writes_atomically_and_formats_toasts() {
    use frostbar::core::config::WindowRule;
    use frostbar::core::i18n::{format_rule_save_err, format_rule_saved};

    let dir = std::env::temp_dir().join(format!("frostbar-f10-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let cfg_path = dir.join("config.json");

    let rule = WindowRule {
        process: Some("code.exe".into()),
        action: Some("floating".into()),
        ..Default::default()
    };
    assert!(!Config::upsert_window_rule_file(&cfg_path, &rule).expect("create rule"));
    assert!(Config::upsert_window_rule_file(&cfg_path, &rule).expect("dedup rule"));

    let loaded = Config::try_load_from(&cfg_path).expect("reload config");
    assert_eq!(loaded.wm.rules.len(), 1);
    assert_eq!(loaded.wm.rules[0].process.as_deref(), Some("code.exe"));
    assert_eq!(loaded.wm.rules[0].action.as_deref(), Some("floating"));

    assert_eq!(
        format_rule_saved(Lang::En, "code.exe → floating", false),
        "Rule added: code.exe → floating"
    );
    assert_eq!(
        format_rule_saved(Lang::En, "code.exe → floating", true),
        "Rule updated: code.exe → floating"
    );
    assert_eq!(
        format_rule_saved(Lang::Vi, "code.exe → floating", false),
        "Đã thêm rule: code.exe → floating"
    );
    assert_eq!(
        format_rule_saved(Lang::Vi, "code.exe → floating", true),
        "Đã cập nhật rule: code.exe → floating"
    );
    assert!(format_rule_save_err(Lang::En, "bad").contains("bad"));
    assert!(format_rule_save_err(Lang::Vi, "bad").contains("bad"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn focused_workspace_name_skips_desk_workspaces() {
    use frostbar::core::state::{WmMonitor, WmWorkspace};

    let wm = sample_wm_state();
    assert_eq!(wm.focused_workspace_name().as_deref(), Some("1"));

    let desk_wm = WmState {
        monitors: vec![WmMonitor {
            id: "m1".into(),
            has_focus: true,
            workspaces: vec![WmWorkspace {
                name: "0-1".into(),
                has_focus: true,
                is_displayed: true,
                ..Default::default()
            }],
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(desk_wm.focused_workspace_name(), None);
}

#[test]
fn clipboard_pin_survives_overflow_and_delete_clear_behave_correctly() {
    let state = AppState::new(Config::default());
    state.push_clipboard_entry("keep-me".into());
    assert!(state.toggle_clipboard_pin("keep-me"));

    for i in 0..(MAX_CLIPBOARD_HISTORY + 10) {
        state.push_clipboard_entry(format!("item-{i}"));
    }
    let snap = state.clipboard_entries_snapshot();
    assert_eq!(snap[0].text, "keep-me");
    assert!(snap[0].pinned);
    assert_eq!(snap.len(), MAX_CLIPBOARD_HISTORY + 1);

    assert!(state.delete_clipboard_entry("item-34"));
    assert!(!state.clipboard_snapshot().contains(&"item-34".to_string()));

    let removed = state.clear_clipboard_history(false);
    assert!(removed > 0);
    let after_soft = state.clipboard_entries_snapshot();
    assert_eq!(after_soft.len(), 1);
    assert_eq!(after_soft[0].text, "keep-me");

    let removed_all = state.clear_clipboard_history(true);
    assert_eq!(removed_all, 1);
    assert!(state.clipboard_entries_snapshot().is_empty());
}

#[test]
fn palette_quick_actions_and_snippets_work() {
    let wm = sample_wm_state();
    let audio = vec![
        AudioDevice {
            id: "dev-1".into(),
            name: "Speakers (Realtek)".into(),
            volume: 65,
            is_muted: false,
            is_default: true,
        },
        AudioDevice {
            id: "dev-2".into(),
            name: "Headphones (USB)".into(),
            volume: 40,
            is_muted: false,
            is_default: false,
        },
    ];
    let plans = vec![PowerPlan {
        guid: "plan-1".into(),
        name: "Balanced".into(),
        active: true,
    }];
    let snippets = vec![PaletteSnippet {
        name: "Email".into(),
        text: "user@example.com".into(),
    }];
    let state = AppState::new(Config::default());
    state.push_clipboard_entry("plain clip".into());
    state.push_clipboard_entry("pinned clip".into());
    state.toggle_clipboard_pin("pinned clip");
    let clips = state.clipboard_entries_snapshot();

    let ctx = PaletteContext {
        clipboard: &clips,
        snippets: &snippets,
        audio_outputs: &audio,
        power_plans: &plans,
        ..Default::default()
    };

    // `@` order: PIN -> SNIP -> CLIP
    let at_entries = build_entries_full("@", &wm, Lang::En, &ctx);
    assert_eq!(at_entries[0].badge, "PIN");
    assert_eq!(at_entries[1].badge, "SNIP");
    assert_eq!(
        at_entries[1].action,
        PaletteAction::CopyText("user@example.com".into())
    );
    assert_eq!(at_entries[2].badge, "CLIP");

    // `> audio headphones`
    let audio_entries = build_entries_full("> audio head", &wm, Lang::En, &ctx);
    assert!(audio_entries
        .iter()
        .any(|e| e.action == PaletteAction::SetAudioOutput("dev-2".into())));

    // `> power` includes plans + Lock/Sleep + Restart/Shutdown (2-step confirmed in UI)
    let power_entries = build_entries_full("> power", &wm, Lang::En, &ctx);
    assert!(power_entries
        .iter()
        .any(|e| e.action == PaletteAction::SetPowerPlan("plan-1".into())));
    assert!(power_entries
        .iter()
        .any(|e| e.action == PaletteAction::SysPower(PowerOp::Lock)));
    assert!(power_entries
        .iter()
        .any(|e| e.action == PaletteAction::SysPower(PowerOp::Sleep)));
    assert!(power_entries
        .iter()
        .any(|e| e.action == PaletteAction::SysPower(PowerOp::Restart)));
    assert!(power_entries
        .iter()
        .any(|e| e.action == PaletteAction::SysPower(PowerOp::Shutdown)));
    assert!(frostbar::core::palette::is_dangerous_palette_action(
        &PaletteAction::SysPower(PowerOp::Restart)
    ));
    assert!(frostbar::core::palette::is_dangerous_palette_action(
        &PaletteAction::SysPower(PowerOp::Shutdown)
    ));
    assert!(frostbar::core::palette::is_dangerous_palette_action(
        &PaletteAction::EmptyRecycleBin
    ));

    // `> config`
    let cfg_entries = build_entries_full("> config", &wm, Lang::En, &ctx);
    assert!(cfg_entries
        .iter()
        .any(|e| e.action == PaletteAction::OpenConfig));

    // `> clipboard clear`
    let clear_entries = build_entries_full("> clipboard clear", &wm, Lang::En, &ctx);
    assert!(clear_entries.iter().any(|e| e.action
        == PaletteAction::ClearClipboard {
            include_pinned: false
        }));

    // Config normalization drops blank snippets and keeps backward compatibility.
    let mut cfg: Config = serde_json::from_str(
        r#"{"borders":{"auto_sync_theme":true},"palette":{"snippets":[{"name":"  A ","text":" B "},{"name":"","text":"x"}]}}"#,
    )
    .expect("parse v0.9 config");
    cfg.normalize();
    assert!(cfg.borders.auto_sync_theme);
    assert_eq!(cfg.palette.snippets.len(), 1);
    assert_eq!(cfg.palette.snippets[0].name, "A");
    assert_eq!(cfg.palette.snippets[0].text, "B");
}
