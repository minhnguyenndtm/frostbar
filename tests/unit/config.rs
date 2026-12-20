use frostbar::config::{expand_path, Config};
use frostbar::i18n::Lang;

#[test]
fn parses_partial_json_and_expands_paths() {
    let mut cfg: Config =
        serde_json::from_str(r#"{"language":"vi","bar_height":99,"glazewm_port":0}"#)
            .expect("parse partial config");
    cfg.normalize();
    assert_eq!(cfg.lang(), Lang::Vi);
    assert_eq!(cfg.bar_height, 48);
    assert_eq!(cfg.glazewm_port, 6123);
    assert_eq!(cfg.font_family, "JetBrainsMono NF");
    assert!(cfg.hide_taskbar);
    assert!(cfg.visualizer_enabled);

    let def = Config::default();
    assert_eq!(def.lang(), Lang::En);

    let expanded = expand_path("~/Pictures/Wallpapers");
    if let Ok(profile) = std::env::var("USERPROFILE") {
        assert!(expanded.starts_with(&profile));
        assert!(expand_path("%userprofile%\\Walls").starts_with(&profile));
    }
}
