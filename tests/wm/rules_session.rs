use frostbar::core::config::{WindowRule, WmConfig};
use frostbar::wm::rules::{
    evaluate_rules, evaluate_rules_detail, RuleAction, RuleMatch, WindowMatchInfo,
};

fn info<'a>(process: &'a str, class: &'a str, title: &'a str) -> WindowMatchInfo<'a> {
    WindowMatchInfo {
        process,
        class,
        title,
    }
}

fn cfg_with(rules: Vec<WindowRule>) -> WmConfig {
    WmConfig {
        rules,
        ..WmConfig::default()
    }
}

#[test]
fn multi_field_rule_requires_all_non_empty_fields() {
    let cfg = cfg_with(vec![WindowRule {
        process: Some("code.exe".into()),
        class: Some("Chrome_WidgetWin_1".into()),
        title: Some("*Docs*".into()),
        action: Some("floating".into()),
        ..Default::default()
    }]);
    assert_eq!(
        evaluate_rules(
            &info("Code.exe", "Chrome_WidgetWin_1", "My Docs - Editor"),
            &cfg
        ),
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules(&info("Code.exe", "Chrome_WidgetWin_1", "Settings"), &cfg),
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules(&info("Code.exe", "OtherClass", "My Docs"), &cfg),
        RuleAction::Tiling
    );
    assert_eq!(
        evaluate_rules(&info("notepad.exe", "Chrome_WidgetWin_1", "My Docs"), &cfg),
        RuleAction::Tiling
    );
}

#[test]
fn first_matching_rule_wins() {
    let cfg = cfg_with(vec![
        WindowRule {
            process: Some("notepad".into()),
            action: Some("floating".into()),
            ..Default::default()
        },
        WindowRule {
            process: Some("notepad*".into()),
            action: Some("ignore".into()),
            ..Default::default()
        },
    ]);
    assert_eq!(
        evaluate_rules(&info("notepad.exe", "Edit", "x"), &cfg),
        RuleAction::Floating
    );
}

#[test]
fn detail_carries_workspace_geometry_and_fullscreen() {
    let cfg = cfg_with(vec![WindowRule {
        process: Some("mpv".into()),
        action: Some("fullscreen".into()),
        workspace: Some("3".into()),
        centered: Some(true),
        width: Some(1280),
        height: Some(720),
        ..Default::default()
    }]);
    let detail = evaluate_rules_detail(&info("mpv.exe", "mpv", ""), &cfg);
    assert_eq!(
        detail,
        RuleMatch {
            action: RuleAction::Tiling,
            workspace: Some("3".into()),
            centered: true,
            size: Some((1280, 720)),
            fullscreen: true,
            border: None,
            sticky: false,
        }
    );
}

#[test]
fn size_requires_both_width_and_height_and_border_false_is_kept() {
    let cfg = cfg_with(vec![WindowRule {
        class: Some("Foo".into()),
        action: Some("floating".into()),
        width: Some(800),
        border: Some(false),
        ..Default::default()
    }]);
    let detail = evaluate_rules_detail(&info("app.exe", "Foo", "t"), &cfg);
    assert_eq!(detail.action, RuleAction::Floating);
    assert_eq!(detail.size, None);
    assert!(!detail.fullscreen);
    assert_eq!(detail.border, Some(false));
}

#[test]
fn normalize_prunes_empty_rules_and_clamps_size() {
    let mut cfg = WmConfig {
        rules: vec![
            WindowRule {
                process: Some("  code  ".into()),
                ..Default::default()
            },
            WindowRule {
                process: Some("   ".into()),
                class: Some(String::new()),
                ..Default::default()
            },
            WindowRule {
                workspace: Some("2".into()),
                ..Default::default()
            },
            WindowRule {
                title: Some("Calc".into()),
                width: Some(50),
                height: Some(9000),
                ..Default::default()
            },
        ],
        ..WmConfig::default()
    };
    cfg.normalize();
    assert_eq!(cfg.rules.len(), 2);
    assert_eq!(cfg.rules[0].process.as_deref(), Some("code"));
    assert_eq!(cfg.rules[1].width, Some(120));
    assert_eq!(cfg.rules[1].height, Some(4320));
}

#[test]
fn user_rule_overrides_legacy_ignore_list() {
    let cfg = WmConfig {
        rules: vec![WindowRule {
            process: Some("spotify".into()),
            action: Some("tiling".into()),
            ..Default::default()
        }],
        extra_ignore_processes: vec!["spotify".into()],
        ..WmConfig::default()
    };
    assert_eq!(
        evaluate_rules(&info("Spotify.exe", "Chrome_WidgetWin_1", "Spotify"), &cfg),
        RuleAction::Tiling
    );
}

#[test]
fn legacy_extra_lists_remain_backward_compatible() {
    let cfg = WmConfig {
        extra_ignore_processes: vec!["spotify".into()],
        extra_floating_processes: vec!["mytool.exe".into()],
        ..WmConfig::default()
    };
    assert_eq!(
        evaluate_rules(&info("Spotify.exe", "Chrome_WidgetWin_1", "Spotify"), &cfg),
        RuleAction::Ignore
    );
    assert_eq!(
        evaluate_rules(&info("MyTool.exe", "X", "Y"), &cfg),
        RuleAction::Floating
    );
    assert_eq!(
        evaluate_rules_detail(&info("MyTool.exe", "X", "Y"), &cfg),
        RuleMatch {
            action: RuleAction::Floating,
            ..RuleMatch::default()
        }
    );
}
