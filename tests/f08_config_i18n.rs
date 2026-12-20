use frostbar::config::Config;
use frostbar::i18n::{strings, Lang};

#[test]
fn config_preserves_custom_port_and_clamps_bounds() {
    let mut cfg: Config =
        serde_json::from_str(r#"{"glazewm_port":7001,"bar_height":10,"bar_offset_y":99}"#)
            .expect("parse custom config");
    cfg.normalize();
    assert_eq!(cfg.glazewm_port, 7001);
    assert_eq!(cfg.bar_height, 24);
    assert_eq!(cfg.bar_offset_y, 32);

    assert!(strings(Lang::En).toast_font_missing.contains("Nerd Font"));
    assert!(strings(Lang::Vi).toast_font_missing.contains("Nerd Font"));
}
