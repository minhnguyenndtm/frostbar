use std::sync::Mutex;

use frostbar::core::config::Config;
use frostbar::core::i18n::{strings, Lang};
use frostbar::core::state::{AppState, DIRTY_TOAST};
use frostbar::core::theme::{apply_preset, set_glass_appearance, GlassAppearance};
use frostbar::surface::{D2DContext, LayeredSurface};
use frostbar::ui::osd::{compute_osd_rect_for_edge, draw_osd, OsdPayload};
use frostbar::ui::MonitorInfo;

static THEME_LOCK: Mutex<()> = Mutex::new(());

struct ThemeRestore;

impl Drop for ThemeRestore {
    fn drop(&mut self) {
        set_glass_appearance(GlassAppearance::Auto);
        let _ = apply_preset("frost");
    }
}

fn new_ctx() -> D2DContext {
    D2DContext::new("Segoe UI").expect("D2D context should be created")
}

fn mon(left: i32, top: i32, right: i32, bottom: i32, dpi: f32, is_primary: bool) -> MonitorInfo {
    MonitorInfo {
        device_name: r"\\.\DISPLAY1".into(),
        left,
        top,
        right,
        bottom,
        is_primary,
        dpi,
    }
}

#[test]
fn osd_toast_renders_offscreen_en_vi_frost_and_liquid_glass() {
    let _guard = THEME_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let _restore = ThemeRestore;
    let ctx = new_ctx();

    for (preset, appearance) in [
        ("frost", GlassAppearance::Auto),
        ("liquid-glass", GlassAppearance::Light),
        ("liquid-glass", GlassAppearance::Dark),
    ] {
        set_glass_appearance(appearance);
        let _ = apply_preset(preset);

        for lang in [Lang::En, Lang::Vi] {
            let s = strings(lang);
            let payloads = [
                OsdPayload::Toast {
                    text: s.toast_try_mode.to_string(),
                    is_error: false,
                },
                OsdPayload::Toast {
                    text: s.toast_cfg_err.to_string(),
                    is_error: true,
                },
                OsdPayload::Toast {
                    text: String::new(),
                    is_error: false,
                },
                OsdPayload::Toast {
                    text: "Đã lưu quy tắc cửa sổ rất dài: ứng dụng tiếng Việt kiểm tra cắt dòng"
                        .to_string(),
                    is_error: true,
                },
            ];
            for dpi in [96.0f32, 144.0f32] {
                for payload in &payloads {
                    let surf = LayeredSurface::new(&ctx, 340, 44, dpi).expect("toast osd surface");
                    surf.begin();
                    draw_osd(&ctx, &surf, payload, lang);
                    unsafe {
                        surf.target
                            .EndDraw(None, None)
                            .expect("toast osd EndDraw should succeed");
                    }
                }
            }
        }
    }
}

#[test]
fn osd_rect_for_edge_handles_top_bottom_and_signed_multi_dpi() {
    let primary = mon(0, 0, 1920, 1080, 96.0, true);
    let left_hidpi = mon(-2560, -300, 0, 1140, 144.0, false);

    for m in [primary, left_hidpi] {
        let scale = (m.dpi / 96.0).max(0.5);
        for (bar_h, off_y) in [(32, 6), (48, 20)] {
            let bar_band = ((bar_h + off_y) as f32 * scale).round() as i32;
            for pos in ["top_center", "bottom_center"] {
                for is_media in [false, true] {
                    let (xt, yt, wt, ht) =
                        compute_osd_rect_for_edge(&m, pos, off_y, bar_h, false, is_media);
                    let (xb, yb, wb, hb) =
                        compute_osd_rect_for_edge(&m, pos, off_y, bar_h, true, is_media);
                    assert_eq!((wt, ht), (wb, hb));
                    let pw = (wt as f32 * scale).round() as i32;
                    let ph = (ht as f32 * scale).round() as i32;

                    // OSD stays strictly inside signed monitor bounds in every configuration.
                    assert!(xt >= m.left && xt + pw <= m.right);
                    assert!(yt >= m.top && yt + ph <= m.bottom);
                    assert!(xb >= m.left && xb + pw <= m.right);
                    assert!(yb >= m.top && yb + ph <= m.bottom);

                    if pos == "top_center" {
                        // Top bar pushes the top_center OSD below the bar band.
                        assert!(yt >= m.top + bar_band);
                        assert!(yt > yb);
                    } else {
                        // Bottom bar keeps bottom_center OSD clear of the bottom bar band.
                        assert!(yb + ph <= m.bottom - bar_band);
                        if bar_h + off_y + 16 > 72 {
                            assert!(yb < yt, "tall bottom bar must lift bottom_center OSD");
                        } else {
                            assert_eq!(yb, yt);
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn try_mode_reload_config_and_toast_flag_coordinate_en_and_vi() {
    let state = AppState::new(Config::default());
    state.set_try_mode(true);

    for (lang_str, lang) in [("en", Lang::En), ("vi", Lang::Vi)] {
        let mut cfg = Config {
            language: lang_str.into(),
            bar_autohide: true,
            hide_taskbar: true,
            visualizer_enabled: true,
            ..Default::default()
        };
        cfg.bar_modules.visualizer = true;
        cfg.normalize();
        state.update_config(cfg);

        assert_eq!(state.lang(), lang);
        assert!(state.config_snapshot().bar_autohide);
        assert!(!state.hide_taskbar());
        assert!(state.viz_wanted());

        state.set_fullscreen_paused(true);
        assert!(!state.viz_wanted());
        state.set_fullscreen_paused(false);

        let _ = state.take_dirty();
        let expected = strings(lang).toast_try_mode;
        state.set_toast(expected, false, 2400);
        assert_ne!(state.take_dirty() & DIRTY_TOAST, 0);
        let toast = state
            .toast
            .read()
            .expect("toast lock")
            .clone()
            .expect("toast set");
        assert_eq!(toast.text, expected);
        assert!(!toast.is_error);
        assert!(std::time::Instant::now() < toast.expires_at);
    }
}
