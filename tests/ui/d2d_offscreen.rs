use std::sync::Arc;

use frostbar::core::config::Config;
use frostbar::core::i18n::Lang;
use frostbar::core::state::AppState;
use frostbar::services::wallpapers::WallpaperManager;
use frostbar::surface::{D2DContext, FontKind, LayeredSurface, TextAlign};
use frostbar::ui::osd::{compute_osd_rect, draw_osd, OsdPayload};
use frostbar::ui::popups::{
    calendar as popup_calendar, cheatsheet as popup_cheatsheet, control as popup_control,
    palette as popup_palette, switcher as popup_switcher, system as popup_system,
    wallpapers as popup_wallpapers,
};
use frostbar::ui::{MonitorInfo, PopupKind, PopupState};
use frostbar::wm::hotkeys::{
    compile_keybindings, effective_keybindings, match_hotkey_with_map, Modifiers,
};
use frostbar::wm::WmCommand;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F {
        left,
        top,
        right,
        bottom,
    }
}

fn new_ctx() -> D2DContext {
    D2DContext::new("Segoe UI").expect("D2D context should be created")
}

/// Exercises every drawing primitive of `LayeredSurface` inside one begin/end pair.
/// Ends the draw with `EndDraw` directly; `end_and_present` is never called because
/// it would call `UpdateLayeredWindow` on a fake HWND.
fn draw_all_primitives(ctx: &D2DContext, surf: &LayeredSurface) {
    let w = surf.width as f32;
    let h = surf.height as f32;
    let full = rect(0.0, 0.0, w, h);
    let inner = rect(4.0, 4.0, w - 4.0, h - 4.0);
    let white = color(1.0, 1.0, 1.0, 1.0);
    let red = color(1.0, 0.2, 0.2, 1.0);
    let blue = color(0.2, 0.4, 1.0, 0.8);

    surf.begin();
    surf.fill_rect(full, color(0.0, 0.0, 0.0, 0.2));
    surf.fill_rounded_rect(inner, 6.0, white);
    surf.stroke_rounded_rect(inner, 6.0, red, 1.0, None);
    surf.stroke_rounded_rect(inner, 6.0, red, 2.0, Some(&ctx.dashed_stroke));
    surf.stroke_rounded_rect_gradient(inner, 6.0, &[red, blue, white], 45.0, 2.0);
    surf.stroke_rounded_rect_gradient(inner, 6.0, &[red], 0.0, 1.0);
    surf.stroke_rounded_rect_gradient(inner, 6.0, &[], 0.0, 1.0);
    surf.fill_gradient_rounded_rect(inner, 6.0, red, blue, true);
    surf.fill_gradient_rounded_rect(inner, 6.0, red, blue, false);
    surf.fill_circle(w * 0.5, h * 0.5, 4.0, blue);
    surf.stroke_circle(w * 0.5, h * 0.5, 6.0, red, 1.0);
    surf.draw_line((0.0, 0.0), (w, h), white, 1.0, None);
    surf.draw_line((0.0, h), (w, 0.0), white, 1.0, Some(&ctx.round_stroke));
    surf.draw_text(
        ctx,
        "Hello",
        full,
        FontKind::Regular12,
        white,
        TextAlign::Left,
    );
    surf.draw_text(ctx, "", full, FontKind::Regular12, white, TextAlign::Center);

    if let Some(bmp) = surf.create_bitmap_bgra(4, 4, &[0xFFu8; 4 * 4 * 4]) {
        surf.draw_bitmap(&bmp, rect(0.0, 0.0, 4.0, 4.0));
    }

    surf.push_clip(inner);
    surf.fill_rect(full, red);
    surf.pop_clip();

    surf.draw_sparkline(ctx, full, &[], red, blue, white);
    surf.draw_sparkline(ctx, full, &[50], red, blue, white);
    surf.draw_sparkline(ctx, full, &[40, 40, 40, 40], red, blue, white);
    surf.draw_sparkline(ctx, full, &[0, 100, 20, 80, 55], red, blue, white);

    unsafe {
        surf.target
            .EndDraw(None, None)
            .expect("EndDraw should succeed");
    }
}

// ---- D2DContext: text measurement and font reload ----

#[test]
fn d2d_context_measures_empty_ascii_and_unicode_text() {
    let ctx = new_ctx();
    assert_eq!(ctx.measure_text("", FontKind::Regular12), 0.0);
    assert!(ctx.measure_text("Frost", FontKind::Regular12) > 0.0);
    assert!(ctx.measure_text("Trạng thái 你好 🙂", FontKind::Small11) > 0.0);
}

#[test]
fn d2d_context_measure_grows_with_longer_text() {
    let ctx = new_ctx();
    let short = ctx.measure_text("Wi", FontKind::Regular12);
    let long = ctx.measure_text("Wi-Fi network status", FontKind::Regular12);
    assert!(long > short);
}

#[test]
fn d2d_context_reload_font_keeps_context_usable() {
    let mut ctx = new_ctx();
    assert!(!ctx.resolved_font.is_empty());

    ctx.reload_font("Segoe UI")
        .expect("reloading Segoe UI should succeed");
    assert!(!ctx.resolved_font.is_empty());
    assert!(ctx.measure_text("Reloaded", FontKind::Bold12) > 0.0);

    // Unknown family falls back through the probe list instead of failing.
    ctx.reload_font("Definitely Not A Real Font 0xF01")
        .expect("unknown font family should fall back");
    assert!(!ctx.resolved_font.is_empty());
    assert!(ctx.measure_text("Fallback", FontKind::Icon13) > 0.0);
}

// ---- LayeredSurface: construction, resize, and drawing at 96 / 144 DPI ----

#[test]
fn layered_surface_scales_physical_size_at_96_and_144_dpi() {
    let ctx = new_ctx();

    let surf96 = LayeredSurface::new(&ctx, 320, 200, 96.0).expect("96 DPI surface");
    assert_eq!((surf96.width, surf96.height), (320, 200));
    assert_eq!((surf96.phys_width, surf96.phys_height), (320, 200));

    let surf144 = LayeredSurface::new(&ctx, 320, 200, 144.0).expect("144 DPI surface");
    assert_eq!((surf144.width, surf144.height), (320, 200));
    assert_eq!((surf144.phys_width, surf144.phys_height), (480, 300));
}

#[test]
fn layered_surface_clamps_non_positive_dimensions_to_one() {
    let ctx = new_ctx();
    let surf = LayeredSurface::new(&ctx, 0, -5, 96.0).expect("degenerate surface");
    assert_eq!((surf.width, surf.height), (1, 1));
    assert_eq!((surf.phys_width, surf.phys_height), (1, 1));
}

#[test]
fn layered_surface_resize_updates_logical_and_physical_size() {
    let ctx = new_ctx();
    let mut surf = LayeredSurface::new(&ctx, 320, 200, 96.0).expect("initial surface");

    surf.resize(200, 100, 96.0).expect("resize at 96 DPI");
    assert_eq!((surf.width, surf.height), (200, 100));
    assert_eq!((surf.phys_width, surf.phys_height), (200, 100));

    surf.resize(200, 100, 144.0).expect("resize at 144 DPI");
    assert_eq!((surf.width, surf.height), (200, 100));
    assert_eq!((surf.phys_width, surf.phys_height), (300, 150));
    assert!((surf.dpi - 144.0).abs() < 0.01);

    // Resizing to identical parameters is a no-op that still succeeds.
    surf.resize(200, 100, 144.0).expect("no-op resize");
    assert_eq!((surf.phys_width, surf.phys_height), (300, 150));
}

#[test]
fn layered_surface_draws_all_primitives_at_96_dpi() {
    let ctx = new_ctx();
    let surf = LayeredSurface::new(&ctx, 240, 96, 96.0).expect("96 DPI surface");
    draw_all_primitives(&ctx, &surf);
}

#[test]
fn layered_surface_draws_all_primitives_at_144_dpi() {
    let ctx = new_ctx();
    let mut surf = LayeredSurface::new(&ctx, 240, 96, 96.0).expect("initial surface");
    surf.resize(240, 96, 144.0).expect("resize to 144 DPI");
    draw_all_primitives(&ctx, &surf);
}

#[test]
fn layered_surface_clip_and_sparkline_handle_degenerate_rects() {
    let ctx = new_ctx();
    let surf = LayeredSurface::new(&ctx, 64, 32, 96.0).expect("surface");
    let tiny = rect(0.0, 0.0, 3.0, 3.0);
    let color_a = color(1.0, 0.0, 0.0, 1.0);

    surf.begin();
    // Sparkline below the 4px minimum returns early without drawing.
    surf.draw_sparkline(&ctx, tiny, &[1, 2, 3], color_a, color_a, color_a);
    surf.push_clip(tiny);
    surf.pop_clip();
    unsafe {
        surf.target
            .EndDraw(None, None)
            .expect("EndDraw should succeed");
    }
}

// ---- Offscreen popup render smoke tests (HWND::default, no present to screen) ----

fn make_state(lang: Lang, wallpaper_dir: &str) -> Arc<AppState> {
    let cfg = Config {
        wallpaper_dir: wallpaper_dir.to_string(),
        ..Config::default()
    };
    let state = Arc::new(AppState::new(cfg));
    state.set_lang(lang);
    state
}

fn popup_surface(ctx: &D2DContext, kind: PopupKind) -> PopupState {
    let (lw, lh) = match kind {
        PopupKind::Calendar => (312, 468),
        PopupKind::Control => (344, 540),
        PopupKind::System => (420, 460),
        PopupKind::Wallpapers => (780, 540),
        PopupKind::Palette => (560, 400),
        PopupKind::Switcher => (760, 440),
        PopupKind::Media => (380, 480),
        PopupKind::Cheatsheet => (680, 480),
        PopupKind::Notes => (480, 420),
        PopupKind::Overview => (720, 480),
        PopupKind::Clipboard => (480, 440),
        PopupKind::Settings => (520, 540),
    };
    let mut popup = PopupState {
        kind: Some(kind),
        ..PopupState::default()
    };
    popup.surface = Some(LayeredSurface::new(ctx, lw, lh, 96.0).expect("popup surface"));
    popup
}

#[test]
fn popup_calendar_renders_hits_in_en_and_vi() {
    let ctx = new_ctx();
    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, "");
        let mut popup = popup_surface(&ctx, PopupKind::Calendar);
        popup_calendar::render(&ctx, HWND::default(), lang, &state, &mut popup, 0, 0);
        assert!(!popup.hits.is_empty(), "calendar should register hit rects");
    }
}

#[test]
fn popup_control_renders_hits_in_en_and_vi() {
    let ctx = new_ctx();
    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, "");
        let mut popup = popup_surface(&ctx, PopupKind::Control);
        popup_control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(!popup.hits.is_empty(), "control should register hit rects");
    }
}

#[test]
fn popup_system_renders_hits_in_en_and_vi() {
    let ctx = new_ctx();
    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, "");
        let mut popup = popup_surface(&ctx, PopupKind::System);
        popup_system::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(!popup.hits.is_empty(), "system should register hit rects");
    }
}

#[test]
fn popup_wallpapers_renders_hits_with_temp_dir_in_en_and_vi() {
    let ctx = new_ctx();
    let dir = std::env::temp_dir().join(format!("frostbar_f01_wp_{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp wallpaper dir");
    let dir_str = dir.display().to_string();

    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, &dir_str);
        let wp = WallpaperManager::new(state.clone());
        let mut popup = popup_surface(&ctx, PopupKind::Wallpapers);
        popup_wallpapers::render(&ctx, HWND::default(), &state, &wp, &mut popup, 0, 0);
        assert!(
            !popup.hits.is_empty(),
            "wallpapers should register hit rects"
        );
    }

    let _ = std::fs::remove_dir(&dir);
}

#[test]
fn popup_palette_renders_hits_in_en_and_vi() {
    let ctx = new_ctx();
    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, "");
        let mut popup = popup_surface(&ctx, PopupKind::Palette);
        // The shell normally populates entries via refresh_palette_entries.
        popup.palette_entries =
            frostbar::core::palette::build_entries("", &Default::default(), state.lang());
        popup_palette::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(!popup.hits.is_empty(), "palette should register hit rects");
    }
}

#[test]
fn popup_switcher_renders_hits_in_en_and_vi() {
    let ctx = new_ctx();
    for lang in [Lang::En, Lang::Vi] {
        let state = make_state(lang, "");
        let mut popup = popup_surface(&ctx, PopupKind::Switcher);
        popup.switcher_entries = vec![
            frostbar::core::state::SwitcherEntry {
                hwnd: 1,
                win_id: "win-1".into(),
                process_name: "firefox.exe".into(),
                title: "Example page title".into(),
                workspace_label: "1".into(),
                workspace_name: "1".into(),
                is_displayed: true,
                is_minimized: false,
                ..Default::default()
            },
            frostbar::core::state::SwitcherEntry {
                hwnd: 2,
                win_id: "win-2".into(),
                process_name: String::new(),
                title: "Terminal".into(),
                workspace_label: "2".into(),
                workspace_name: "2".into(),
                is_displayed: false,
                is_minimized: true,
                ..Default::default()
            },
        ];
        popup.switcher_selected = 1;
        popup_switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(!popup.hits.is_empty(), "switcher should register hit rects");

        // Also exercise filtered + workspace scope pill rendering.
        popup.switcher_focused_ws = Some("1".into());
        popup.switcher_workspace_only = true;
        popup.switcher_query = "fire".into();
        popup.switcher_selected = 0;
        popup.hits.clear();
        popup_switcher::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
        assert!(popup
            .hits
            .iter()
            .any(|h| matches!(h.action, frostbar::ui::HitAction::SwitcherToggleScope)));
    }
}

#[test]
fn popup_cheatsheet_renders_offscreen_en_vi_at_100_and_125_dpi() {
    let ctx = new_ctx();
    let mut cfg = Config::default();
    cfg.wm.keybindings.insert("alt+w".into(), String::new()); // explicit unbind
    cfg.wm
        .keybindings
        .insert("alt+t".into(), "scratchpad-toggle terminal".into());
    cfg.wm
        .keybindings
        .insert("alt+/".into(), "open-cheatsheet".into());
    cfg.normalize();

    // Verify effective_keybindings reflects unbind + custom + marks
    let items_en = effective_keybindings(&cfg.wm, Lang::En);
    assert!(items_en.iter().any(|i| i.combo == "Alt+W" && i.unbound));
    assert!(items_en
        .iter()
        .any(|i| i.combo == "Alt+T" && i.custom && i.label.contains("scratchpad-toggle")));
    assert!(items_en.iter().any(|i| i.combo == "Alt+/"));
    assert!(items_en.iter().any(|i| i.combo == "Alt+N"));

    // Verify Alt+/ and Alt+N hotkey match and unbind override
    let alt = Modifiers {
        alt: true,
        ..Default::default()
    };
    assert_eq!(
        match_hotkey_with_map(0xBF, alt, false, false, "wt", None),
        Some(WmCommand::OpenCheatsheet)
    );
    assert_eq!(
        match_hotkey_with_map(0x4E, alt, false, false, "wt", None),
        Some(WmCommand::OpenNotes)
    );
    assert_eq!(WmCommand::parse("open-notes"), Some(WmCommand::OpenNotes));
    let mut unbind_map = std::collections::BTreeMap::new();
    unbind_map.insert("alt+/".into(), String::new());
    let (km, bad) = compile_keybindings(&unbind_map);
    assert!(bad.is_empty());
    assert_eq!(
        match_hotkey_with_map(0xBF, alt, false, false, "wt", Some(&km)),
        None
    );

    let state = Arc::new(AppState::new(cfg));
    for lang in [Lang::En, Lang::Vi] {
        state.set_lang(lang);
        for dpi in [96.0f32, 120.0f32] {
            let surf = LayeredSurface::new(&ctx, 680, 480, dpi).expect("cheatsheet surface");
            let mut popup = PopupState {
                kind: Some(PopupKind::Cheatsheet),
                ..PopupState::default()
            };
            surf.begin();
            popup_cheatsheet::draw_content(&ctx, &surf, &state, &mut popup);
            unsafe {
                surf.target
                    .EndDraw(None, None)
                    .expect("cheatsheet EndDraw should succeed");
            }
            assert!(
                !popup.hits.is_empty(),
                "cheatsheet should register close hit rect"
            );
        }
    }
}

#[test]
fn osd_pill_renders_offscreen_all_variants_and_clamps_signed_monitors() {
    let ctx = new_ctx();
    let payloads = [
        OsdPayload::Volume {
            pct: 0,
            muted: false,
        },
        OsdPayload::Volume {
            pct: 50,
            muted: false,
        },
        OsdPayload::Volume {
            pct: 100,
            muted: false,
        },
        OsdPayload::Volume {
            pct: 40,
            muted: true,
        },
        OsdPayload::Brightness { pct: 65 },
        OsdPayload::MicMute { muted: true },
        OsdPayload::MicMute { muted: false },
        OsdPayload::Media {
            title: "Midnight City".into(),
            artist: "M83".into(),
            is_playing: true,
        },
        OsdPayload::Media {
            title: "Paused Track".into(),
            artist: String::new(),
            is_playing: false,
        },
    ];

    for lang in [Lang::En, Lang::Vi] {
        for dpi in [96.0f32, 120.0f32] {
            for payload in &payloads {
                let is_media = matches!(payload, OsdPayload::Media { .. });
                let (lw, lh) = if is_media { (288, 52) } else { (228, 46) };
                let surf = LayeredSurface::new(&ctx, lw, lh, dpi).expect("osd surface");
                surf.begin();
                draw_osd(&ctx, &surf, payload, lang);
                unsafe {
                    surf.target
                        .EndDraw(None, None)
                        .expect("osd EndDraw should succeed");
                }
            }
        }
    }

    // Signed negative monitor clamping + OsdConfig normalization
    let neg_mon = MonitorInfo {
        device_name: r"\\.\DISPLAY2".into(),
        left: -1920,
        top: -200,
        right: 0,
        bottom: 880,
        is_primary: false,
        dpi: 120.0,
    };
    for pos in ["bottom_center", "top_center"] {
        let (x, y, lw, lh) = compute_osd_rect(&neg_mon, pos, 6, 32, false);
        assert!(lw > 0 && lh > 0);
        assert!(x >= neg_mon.left && x < neg_mon.right);
        assert!(y >= neg_mon.top && y < neg_mon.bottom);
    }

    let mut cfg: Config = serde_json::from_str(
        r#"{"osd":{"enabled":true,"position":"top_center","duration_ms":99999}}"#,
    )
    .expect("parse osd config");
    cfg.normalize();
    assert!(cfg.osd.enabled);
    assert_eq!(cfg.osd.position, "top_center");
    assert_eq!(cfg.osd.duration_ms, 5000);
}

#[test]
fn app_icon_recover_premul_bgra_handles_opaque_transparent_and_translucent() {
    use frostbar::ui::popups::app_icon::{extract_window_icon_bgra, recover_premul_bgra};

    // Pixel 0: transparent (black over black, white over white)
    // Pixel 1: opaque black (black over black, black over white)
    // Pixel 2: opaque white (white over black, white over white)
    // Pixel 3: ~50% red (premul (0,0,128) over black, (127,127,255) over white)
    let on_black = [
        0, 0, 0, 0, // transparent
        0, 0, 0, 0, // opaque black
        255, 255, 255, 0, // opaque white
        0, 0, 128, 0, // 50% red
    ];
    let on_white = [
        255, 255, 255, 0, // transparent
        0, 0, 0, 0, // opaque black
        255, 255, 255, 0, // opaque white
        127, 127, 255, 0, // 50% red over white
    ];
    let out = recover_premul_bgra(&on_black, &on_white).expect("visible pixels");
    assert_eq!(&out[0..4], &[0, 0, 0, 0]);
    assert_eq!(&out[4..8], &[0, 0, 0, 255]);
    assert_eq!(&out[8..12], &[255, 255, 255, 255]);
    assert_eq!(out[15], 128);
    assert_eq!(out[14], 128);
    assert!(out[12] <= out[15] && out[13] <= out[15]);

    // Fully transparent or invalid inputs yield None.
    assert!(recover_premul_bgra(&[0, 0, 0, 0], &[255, 255, 255, 0]).is_none());
    assert!(recover_premul_bgra(&[0, 0, 0], &[0, 0, 0]).is_none());
    assert!(extract_window_icon_bgra(0, 32).is_none());
    assert!(extract_window_icon_bgra(12345, 32).is_none());
}

#[test]
fn popup_system_renders_app_icons_minimized_badge_and_caches_handles() {
    use frostbar::core::state::{WmMonitor, WmWindow, WmWorkspace};

    let ctx = new_ctx();
    let state = make_state(Lang::Vi, "");
    if let Ok(mut wm) = state.wm.write() {
        wm.monitors.push(WmMonitor {
            id: "M1".into(),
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
                        title: "Editor".into(),
                        process_name: "code.exe".into(),
                        has_focus: true,
                        is_minimized: false,
                        has_notification: false,
                    },
                    WmWindow {
                        id: "102".into(),
                        handle: 102,
                        pid: 0,
                        title: "Minimized App".into(),
                        process_name: "notepad.exe".into(),
                        has_focus: false,
                        is_minimized: true,
                        has_notification: false,
                    },
                ],
                ..Default::default()
            }],
            ..Default::default()
        });
    }
    let mut popup = popup_surface(&ctx, PopupKind::System);
    popup_system::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);
    assert!(popup.app_icon_bmps.contains_key(&101));
    assert!(popup.app_icon_bmps.contains_key(&102));
    assert!(popup
        .hits
        .iter()
        .any(|h| matches!(h.action, frostbar::ui::HitAction::FocusWindow(ref id) if id == "102")));
}

#[test]
fn mixer_scroll_clips_hit_rects_inside_card_bounds() {
    use frostbar::core::state::AppAudioSession;
    use frostbar::ui::{ControlTab, HitAction, SliderKind};

    let ctx = new_ctx();
    let state = make_state(Lang::En, "");
    if let Ok(mut audio) = state.audio.write() {
        audio.sessions = (0..12)
            .map(|i| AppAudioSession {
                id: format!("sess-{i}"),
                pid: 1000 + i,
                name: format!("App {i}"),
                volume: 50,
                is_muted: false,
                is_active: true,
            })
            .collect();
    }
    let mut popup = popup_surface(&ctx, PopupKind::Control);
    popup.control_tab = ControlTab::Mixer;
    popup.mixer_scroll_y = 35.0; // partially scrolls first row above card top (y = 52.0)
    popup_control::render(&ctx, HWND::default(), &state, &mut popup, 0, 0);

    let card_top = 52.0f32;
    let card_bottom = 540.0f32 - 14.0;
    let mut mixer_hits = 0usize;
    for hit in &popup.hits {
        if matches!(
            hit.action,
            HitAction::ToggleAppSessionMute(_) | HitAction::Slider(SliderKind::AppSession(_), _)
        ) {
            mixer_hits += 1;
            assert!(
                hit.rect.top >= card_top,
                "mixer hit escaped above card: top={}",
                hit.rect.top
            );
            assert!(
                hit.rect.bottom <= card_bottom,
                "mixer hit escaped below card: bottom={}",
                hit.rect.bottom
            );
        }
    }
    assert!(mixer_hits > 0, "expected mixer hits to be registered");
}
