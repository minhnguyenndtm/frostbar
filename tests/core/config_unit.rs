use frostbar::core::config::{expand_path, Config};
use frostbar::core::i18n::Lang;

#[test]
fn parses_partial_json_and_expands_paths() {
    let mut cfg: Config =
        serde_json::from_str(r#"{"language":"vi","bar_height":99,"glazewm_port":0}"#)
            .expect("parse partial config");
    cfg.normalize();
    assert_eq!(cfg.lang(), Lang::Vi);
    assert_eq!(cfg.bar_height, 48);
    assert_eq!(cfg.font_family, "JetBrainsMono NF");
    assert!(cfg.hide_taskbar);
    assert!(cfg.visualizer_enabled);

    let missing_flags: Config = serde_json::from_str(r#"{"language":"en"}"#)
        .expect("parse config without smart gaps/borders");
    assert!(!missing_flags.wm.smart_gaps);
    assert!(!missing_flags.wm.smart_borders);
    assert!(!missing_flags.workspace_app_icons);

    let def = Config::default();
    assert_eq!(def.lang(), Lang::En);
    assert_eq!(def.theme, "frost");

    let mut unknown_theme = Config {
        theme: "does-not-exist".into(),
        ..Config::default()
    };
    unknown_theme.normalize();
    assert_eq!(unknown_theme.theme, "frost");

    let mut nord_theme = Config {
        theme: "Nord".into(),
        ..Config::default()
    };
    nord_theme.normalize();
    assert_eq!(nord_theme.theme, "nord");

    let expanded = expand_path("~/Pictures/Wallpapers");
    if let Ok(profile) = std::env::var("USERPROFILE") {
        assert!(expanded.starts_with(&profile));
        assert!(expand_path("%userprofile%\\Walls").starts_with(&profile));
    }
}
