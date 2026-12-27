use windows::Foundation::Numerics::Matrix3x2;

use super::{offscreen_bar, offscreen_bar_at_dpi, populated_state, THEME_TEST_LOCK};
use crate::core::config::Config;
use crate::core::i18n::Lang;
use crate::core::theme;
use crate::surface::D2DContext;
use crate::ui::bar;

#[test]
fn bar_render_offscreen_populates_hits_and_scroll_rects_in_en_and_vi() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    for lang in [Lang::En, Lang::Vi] {
        let state = populated_state(lang);
        let mut bw = offscreen_bar(&ctx);
        bar::render(&ctx, &state, &mut bw);
        assert!(!bw.hits.is_empty(), "bar should register hit rects");
        assert!(bw.ws_scroll_rect.is_some(), "workspace scroll rect missing");
        assert!(bw.vol_scroll_rect.is_some(), "volume scroll rect missing");
    }
}

#[test]
fn bar_render_handles_prev_ws_and_notification_dot_and_marquee_edges() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    if let Ok(mut g) = state.wm.write() {
        g.prev_workspace = Some("2".into());
        g.monitors[0].workspaces[1].has_notification = true;
        g.monitors[0].workspaces[0].has_notification = true;
    }
    let mut bw = offscreen_bar(&ctx);

    // Short title should not overflow.
    if let Ok(mut m) = state.media.write() {
        m.artist.clear();
        m.title = "Hi".into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(!bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, "Hi");

    // Artist and title combine into the display label.
    if let Ok(mut m) = state.media.write() {
        m.artist = "Artist".into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_title, "Artist – Hi");
    if let Ok(mut m) = state.media.write() {
        m.artist.clear();
    }

    // Long title should overflow and keep positive offset.
    let long_a = "Very Long Track Title One That Definitely Overflows The Center Media Width";
    if let Ok(mut m) = state.media.write() {
        m.title = long_a.into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert!(bw.media_full_w > 155.0);
    assert_eq!(bw.media_marquee_px, 0.0);

    bw.media_marquee_px = 42.0;
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 42.0);

    // Track change resets marquee offset even when both tracks overflow.
    let long_b = "Another Very Long Track Title Two That Also Overflows The Center Island";
    if let Ok(mut m) = state.media.write() {
        m.title = long_b.into();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, long_b);

    // Offset past wrap resets to 0.
    bw.media_marquee_px = bw.media_full_w + 40.0;
    bar::render(&ctx, &state, &mut bw);
    assert_eq!(bw.media_marquee_px, 0.0);

    // Clearing media clears overflow state and offset.
    bw.media_marquee_px = 18.0;
    if let Ok(mut m) = state.media.write() {
        m.title.clear();
    }
    bar::render(&ctx, &state, &mut bw);
    assert!(!bw.media_marquee_overflows);
    assert_eq!(bw.media_marquee_px, 0.0);
    assert_eq!(bw.media_marquee_title, "");
}

#[test]
fn bar_render_offscreen_at_125_percent_dpi_with_window_counts_and_custom_names() {
    let ctx = D2DContext::new("Segoe UI").expect("D2D context should be created");
    let state = populated_state(Lang::En);
    let cfg = Config {
        show_workspace_window_count: true,
        ..Config::default()
    };
    state.update_config(cfg);
    if let Ok(mut g) = state.wm.write() {
        let ws = &mut g.monitors[0].workspaces[1];
        ws.display_name = Some("Dev".into());
        ws.has_notification = true;
    }
    let mut bw = offscreen_bar_at_dpi(&ctx, 120.0);
    bar::render(&ctx, &state, &mut bw);
    assert!(
        !bw.hits.is_empty(),
        "125% DPI bar should register hit rects"
    );
}

#[test]
fn render_bar_dock_hover_across_three_islands_and_themes() {
    let _theme_guard = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let ctx = D2DContext::new("Segoe UI").expect("D2D context");
    let state = populated_state(Lang::En);
    let pad_top = bar::bleed_top(6);
    let surf_h = 32 + pad_top + bar::BAR_BLEED_BOTTOM;

    for preset in ["frost", "liquid-glass"] {
        theme::apply_preset(preset);
        let mut bw = offscreen_bar(&ctx);
        bw.surface
            .resize(1920, surf_h, 96.0)
            .expect("resize bar surface with bleed");
        bw.bleed_top = pad_top as f32;

        // Baseline render populates island_rects & hits
        bar::render(&ctx, &state, &mut bw);
        let baseline_hits: Vec<(f32, f32, f32, f32)> = bw
            .hits
            .iter()
            .map(|h| (h.rect.left, h.rect.top, h.rect.right, h.rect.bottom))
            .collect();
        assert!(!baseline_hits.is_empty());
        assert!(bw.island_rects[0].right < bw.island_rects[1].left);
        assert!(bw.island_rects[1].right < bw.island_rects[2].left);

        // Hover across each of the 3 islands and verify transform resets & hit rects stay stable
        for isl_idx in 0..3 {
            let r = bw.island_rects[isl_idx];
            let cx = (r.left + r.right) * 0.5;
            let cy = (r.top + r.bottom) * 0.5;
            bw.hover_pt = Some((cx, cy));
            bw.dock_hover.set_target(isl_idx, cx);
            for _ in 0..30 {
                bw.dock_hover.step(0.016);
            }
            bar::render(&ctx, &state, &mut bw);

            let cur_hits: Vec<(f32, f32, f32, f32)> = bw
                .hits
                .iter()
                .map(|h| (h.rect.left, h.rect.top, h.rect.right, h.rect.bottom))
                .collect();
            assert_eq!(
                cur_hits, baseline_hits,
                "dock lift must not shift hit rects ({preset}, island {isl_idx})"
            );
            assert_eq!(
                bw.surface.get_transform(),
                Matrix3x2::identity(),
                "render must restore identity transform"
            );
        }
    }
    theme::apply_preset("frost");
}

#[test]
fn bar_viz_only_fast_path_runs_in_classic_and_falls_back_on_hover_or_glass() {
    let _g = THEME_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    theme::apply_preset("frost");
    let Ok(ctx) = D2DContext::new("Segoe UI") else {
        return;
    };
    let state = populated_state(Lang::En);
    let mut bw = offscreen_bar(&ctx);
    assert!(!bar::render_viz_only(&state, &mut bw));
    bar::render(&ctx, &state, &mut bw);
    assert!(bw.viz_rect.is_some());
    assert!(bar::render_viz_only(&state, &mut bw));

    bw.hover_pt = Some((100.0, 16.0));
    assert!(!bar::render_viz_only(&state, &mut bw));
    bw.hover_pt = None;

    theme::apply_preset("liquid-glass");
    assert!(!bar::render_viz_only(&state, &mut bw));
    theme::apply_preset("frost");
}
