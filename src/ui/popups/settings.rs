use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_DOWN, VK_ESCAPE, VK_NEXT, VK_PRIOR, VK_TAB, VK_UP,
};

use crate::core::i18n::{strings, Lang};
use crate::core::state::AppState;
use crate::core::theme::{self, icons, PRESET_NAMES};
use crate::surface::{
    rect_contains, D2DContext, FontKind, GlassControlStyle, GlassKind, LayeredSurface, TextAlign,
};
use crate::ui::popups::common;
use crate::ui::{HitAction, PopupState, SettingsTab};

const HEADER_H: f32 = 46.0;
const TAB_TOP: f32 = 48.0;
const TAB_H: f32 = 30.0;
const DIVIDER_Y: f32 = 86.0;
const FOOTER_H: f32 = 28.0;
const SECTION_H: f32 = 24.0;
const SELECT_ROW_H: f32 = 52.0;
const TOGGLE_ROW_H: f32 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SettingsKeyAction {
    ClosePopup,
    SetTab(SettingsTab),
    Scroll(f32),
}

pub fn resolve_settings_key(
    vk: u16,
    ctrl_down: bool,
    alt_down: bool,
    shift_down: bool,
    cur_tab: SettingsTab,
) -> Option<SettingsKeyAction> {
    if vk == VK_ESCAPE.0 {
        return Some(SettingsKeyAction::ClosePopup);
    }
    if ctrl_down || alt_down {
        return None;
    }
    match vk {
        x if x == VK_TAB.0 => Some(SettingsKeyAction::SetTab(if shift_down {
            cur_tab.prev()
        } else {
            cur_tab.next()
        })),
        x if x == b'1' as u16 => Some(SettingsKeyAction::SetTab(SettingsTab::General)),
        x if x == b'2' as u16 => Some(SettingsKeyAction::SetTab(SettingsTab::Bar)),
        x if x == b'3' as u16 => Some(SettingsKeyAction::SetTab(SettingsTab::Wm)),
        x if x == VK_UP.0 => Some(SettingsKeyAction::Scroll(-44.0)),
        x if x == VK_DOWN.0 => Some(SettingsKeyAction::Scroll(44.0)),
        x if x == VK_PRIOR.0 => Some(SettingsKeyAction::Scroll(-220.0)),
        x if x == VK_NEXT.0 => Some(SettingsKeyAction::Scroll(220.0)),
        _ => None,
    }
}

struct ToggleItem {
    key_path: &'static [&'static str],
    label: &'static str,
    value: bool,
    dimmed: bool,
}

struct ChoiceOption {
    label: &'static str,
    value: &'static str,
}

struct ChoiceRow {
    key_path: &'static [&'static str],
    label: &'static str,
    current: &'static str,
    options: Vec<ChoiceOption>,
}

const LANG_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "EN",
        value: "en",
    },
    ChoiceOption {
        label: "VI",
        value: "vi",
    },
];

const GLASS_VARIANT_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Regular",
        value: "regular",
    },
    ChoiceOption {
        label: "Clear",
        value: "clear",
    },
    ChoiceOption {
        label: "Tinted",
        value: "tinted",
    },
];

const APPEARANCE_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Auto",
        value: "auto",
    },
    ChoiceOption {
        label: "Dark",
        value: "dark",
    },
    ChoiceOption {
        label: "Light",
        value: "light",
    },
];

const BAR_POSITION_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Top",
        value: "top",
    },
    ChoiceOption {
        label: "Bottom",
        value: "bottom",
    },
];

const BAR_MIDDLE_CLICK_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Close",
        value: "close",
    },
    ChoiceOption {
        label: "New window",
        value: "new_window",
    },
];

const BAR_AUTOHIDE_MODE_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Always",
        value: "always",
    },
    ChoiceOption {
        label: "Dodge",
        value: "dodge",
    },
];

const THEME_OPTS: &[ChoiceOption] = &[
    ChoiceOption {
        label: "Frost",
        value: PRESET_NAMES[0],
    },
    ChoiceOption {
        label: "Catppuccin",
        value: PRESET_NAMES[1],
    },
    ChoiceOption {
        label: "Nord",
        value: PRESET_NAMES[2],
    },
    ChoiceOption {
        label: "Gruvbox",
        value: PRESET_NAMES[3],
    },
    ChoiceOption {
        label: "Wallpaper",
        value: PRESET_NAMES[4],
    },
    ChoiceOption {
        label: "Glass",
        value: PRESET_NAMES[5],
    },
];

fn tr(lang: Lang, en: &'static str, vi: &'static str) -> &'static str {
    match lang {
        Lang::En => en,
        Lang::Vi => vi,
    }
}

fn draw_switch(surf: &LayeredSurface, r: D2D_RECT_F, on: bool, hovered: bool) {
    let th = theme::active();
    let rad = (r.bottom - r.top) * 0.5;
    let track = if on {
        th.accent_sky
    } else if hovered {
        th.card_hover
    } else {
        th.pill_bg
    };
    let border = if on {
        th.accent_cyan
    } else if th.is_light {
        theme::rgba(15, 20, 28, 0.34)
    } else {
        theme::rgba(255, 255, 255, 0.34)
    };
    surf.fill_rounded_rect(r, rad, track);
    surf.stroke_rounded_rect(r, rad, border, 1.0, None);
    let pad = 2.5;
    let d = (r.bottom - r.top - pad * 2.0).max(8.0);
    let kx = if on { r.right - pad - d } else { r.left + pad };
    let knob = D2D_RECT_F {
        left: kx,
        top: r.top + pad,
        right: kx + d,
        bottom: r.top + pad + d,
    };
    surf.fill_rounded_rect(
        knob,
        d * 0.5,
        if on {
            th.prominent_text
        } else {
            th.text_bright
        },
    );
}

fn draw_section_label(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    x0: f32,
    x1: f32,
    y: f32,
    lbl: &str,
) {
    let th = theme::active();
    surf.draw_text(
        ctx,
        lbl,
        D2D_RECT_F {
            left: x0,
            top: y + 4.0,
            right: x1,
            bottom: y + SECTION_H,
        },
        FontKind::Small10Semi,
        th.accent_cyan,
        TextAlign::Left,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_choice_row(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    popup: &mut PopupState,
    x0: f32,
    x1: f32,
    y: f32,
    body_top: f32,
    body_bottom: f32,
    row: &ChoiceRow,
) {
    if y + SELECT_ROW_H < body_top || y > body_bottom {
        return;
    }
    let th = theme::active();
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    surf.draw_text(
        ctx,
        row.label,
        D2D_RECT_F {
            left: x0,
            top: y,
            right: x1,
            bottom: y + 18.0,
        },
        FontKind::Small11,
        th.text_muted,
        TextAlign::Left,
    );

    let gap = 5.0;
    let count = row.options.len() as f32;
    let chip_w = (((x1 - x0) - gap * (count - 1.0)) / count).max(40.0);
    let chip_top = y + 20.0;
    let chip_bottom = chip_top + 26.0;
    let rad = if th.liquid_glass { 8.0 } else { 6.0 };

    for (i, opt) in row.options.iter().enumerate() {
        let cr = D2D_RECT_F {
            left: x0 + (i as f32) * (chip_w + gap),
            top: chip_top,
            right: x0 + (i as f32) * (chip_w + gap) + chip_w,
            bottom: chip_bottom,
        };
        let active = row.current.eq_ignore_ascii_case(opt.value);
        let hovered = cr.bottom > body_top
            && cr.top < body_bottom
            && is_hover(D2D_RECT_F {
                top: cr.top.max(body_top),
                bottom: cr.bottom.min(body_bottom),
                ..cr
            });
        if th.liquid_glass {
            surf.draw_glass_control(
                cr,
                rad,
                if active {
                    GlassControlStyle::Prominent
                } else if hovered {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            let (bg, border) = if active {
                (th.pill_focused_bg, th.pill_focused_border)
            } else if hovered {
                (th.card_hover, th.border_subtle)
            } else {
                (th.card_bg, th.border_subtle)
            };
            surf.fill_rounded_rect(cr, rad, bg);
            surf.stroke_rounded_rect(cr, rad, border, 1.0, None);
        }
        surf.draw_text(
            ctx,
            opt.label,
            cr,
            FontKind::Small10Semi,
            if active {
                if th.liquid_glass {
                    th.prominent_text
                } else {
                    th.text_bright
                }
            } else {
                th.text
            },
            TextAlign::Center,
        );
        if cr.bottom > body_top && cr.top < body_bottom {
            let clipped = D2D_RECT_F {
                top: cr.top.max(body_top),
                bottom: cr.bottom.min(body_bottom),
                ..cr
            };
            common::push_hit(
                &mut popup.hits,
                clipped,
                HitAction::SetConfigString(row.key_path, opt.value),
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_toggle_row(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    popup: &mut PopupState,
    x0: f32,
    x1: f32,
    y: f32,
    body_top: f32,
    body_bottom: f32,
    item: &ToggleItem,
) {
    let rr = D2D_RECT_F {
        left: x0,
        top: y,
        right: x1,
        bottom: y + TOGGLE_ROW_H - 4.0,
    };
    if rr.bottom < body_top || rr.top > body_bottom {
        return;
    }
    let th = theme::active();
    let hovered = {
        let top = rr.top.max(body_top);
        let bottom = rr.bottom.min(body_bottom);
        bottom > top
            && popup
                .hover_pt
                .is_some_and(|(hx, hy)| rect_contains(D2D_RECT_F { top, bottom, ..rr }, hx, hy))
    };
    let rad = if th.liquid_glass { 9.0 } else { 7.0 };
    if th.liquid_glass {
        surf.draw_glass_control(
            rr,
            rad,
            if hovered {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(rr, rad, if hovered { th.card_hover } else { th.card_bg });
        surf.stroke_rounded_rect(rr, rad, th.border_subtle, 1.0, None);
    }

    let sw_w = 36.0;
    let sw_h = 18.0;
    let sw_y = rr.top + ((rr.bottom - rr.top) - sw_h) * 0.5;
    let sw_r = D2D_RECT_F {
        left: rr.right - 10.0 - sw_w,
        top: sw_y,
        right: rr.right - 10.0,
        bottom: sw_y + sw_h,
    };
    surf.draw_text(
        ctx,
        item.label,
        D2D_RECT_F {
            left: rr.left + 12.0,
            top: rr.top,
            right: sw_r.left - 8.0,
            bottom: rr.bottom,
        },
        FontKind::Small11,
        if item.dimmed {
            th.text_muted
        } else if item.value {
            th.text_bright
        } else {
            th.text
        },
        TextAlign::Left,
    );
    draw_switch(surf, sw_r, item.value, hovered);

    let clipped = D2D_RECT_F {
        top: rr.top.max(body_top),
        bottom: rr.bottom.min(body_bottom),
        ..rr
    };
    if clipped.bottom > clipped.top {
        common::push_hit(
            &mut popup.hits,
            clipped,
            HitAction::ToggleConfigBool(item.key_path, !item.value),
        );
    }
}

pub fn draw_content(
    ctx: &D2DContext,
    surf: &LayeredSurface,
    state: &AppState,
    popup: &mut PopupState,
) {
    let th = theme::active();
    let cfg = state.config_snapshot();
    let lang = state.lang();
    let s = strings(lang);
    let w = surf.width as f32;
    let h = surf.height as f32;
    let hover = popup.hover_pt;
    let is_hover = |r: D2D_RECT_F| hover.is_some_and(|(hx, hy)| rect_contains(r, hx, hy));

    common::draw_panel_kind(surf, w, h, GlassKind::PopupText);

    // Header
    surf.draw_text(
        ctx,
        s.settings_title,
        D2D_RECT_F {
            left: 16.0,
            top: 8.0,
            right: w - 152.0,
            bottom: HEADER_H,
        },
        FontKind::Title13,
        th.text_bright,
        TextAlign::Left,
    );

    let open_cfg_r = D2D_RECT_F {
        left: w - 144.0,
        top: 11.0,
        right: w - 44.0,
        bottom: 37.0,
    };
    let open_hov = is_hover(open_cfg_r);
    let btn_rad = if th.liquid_glass { 12.0 } else { 7.0 };
    if th.liquid_glass {
        surf.draw_glass_control(
            open_cfg_r,
            btn_rad,
            if open_hov {
                GlassControlStyle::Hover
            } else {
                GlassControlStyle::Regular
            },
        );
    } else {
        surf.fill_rounded_rect(
            open_cfg_r,
            btn_rad,
            if open_hov { th.card_hover } else { th.card_bg },
        );
        surf.stroke_rounded_rect(open_cfg_r, btn_rad, th.border_subtle, 1.0, None);
    }
    surf.draw_text(
        ctx,
        &format!("{} config.json", icons::APP_FOLDER),
        open_cfg_r,
        FontKind::Small10Semi,
        th.text,
        TextAlign::Center,
    );
    common::push_hit(&mut popup.hits, open_cfg_r, HitAction::OpenConfigFile);

    let close_r = D2D_RECT_F {
        left: w - 38.0,
        top: 11.0,
        right: w - 12.0,
        bottom: 37.0,
    };
    common::draw_close_btn(ctx, surf, &mut popup.hits, w, is_hover(close_r));

    // Tabs
    let tabs = [
        (SettingsTab::General, s.settings_tab_general),
        (SettingsTab::Bar, s.settings_tab_bar),
        (SettingsTab::Wm, s.settings_tab_wm),
    ];
    let tab_gap = 6.0;
    let tab_w = ((w - 24.0 - tab_gap * 2.0) / 3.0).max(80.0);
    let tab_rad = if th.liquid_glass { 10.0 } else { 7.0 };
    for (i, (tab, lbl)) in tabs.iter().enumerate() {
        let tr_rect = D2D_RECT_F {
            left: 12.0 + (i as f32) * (tab_w + tab_gap),
            top: TAB_TOP,
            right: 12.0 + (i as f32) * (tab_w + tab_gap) + tab_w,
            bottom: TAB_TOP + TAB_H,
        };
        let active = popup.settings_tab == *tab;
        let hov = is_hover(tr_rect);
        if th.liquid_glass {
            surf.draw_glass_control(
                tr_rect,
                tab_rad,
                if active {
                    GlassControlStyle::Prominent
                } else if hov {
                    GlassControlStyle::Hover
                } else {
                    GlassControlStyle::Regular
                },
            );
        } else {
            let (bg, border) = if active {
                (th.pill_focused_bg, th.pill_focused_border)
            } else if hov {
                (th.card_hover, th.card_bg)
            } else {
                (th.pill_bg, th.border_subtle)
            };
            surf.fill_rounded_rect(tr_rect, tab_rad, bg);
            surf.stroke_rounded_rect(tr_rect, tab_rad, border, 1.0, None);
        }
        surf.draw_text(
            ctx,
            lbl,
            tr_rect,
            FontKind::Small11,
            if active {
                if th.liquid_glass {
                    th.prominent_text
                } else {
                    th.text_bright
                }
            } else {
                th.text_muted
            },
            TextAlign::Center,
        );
        common::push_hit(&mut popup.hits, tr_rect, HitAction::SetSettingsTab(*tab));
    }

    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: DIVIDER_Y,
            right: w - 12.0,
            bottom: DIVIDER_Y + 1.0,
        },
        th.divider,
    );

    let body_top = DIVIDER_Y + 8.0;
    let body_bottom = (h - FOOTER_H - 6.0).max(body_top + 40.0);
    let view_h = body_bottom - body_top;

    // Build rows for active tab
    let choice_rows: Vec<ChoiceRow> = match popup.settings_tab {
        SettingsTab::General => {
            let mut rows = vec![
                ChoiceRow {
                    key_path: &["language"],
                    label: tr(lang, "Language", "Ngôn ngữ"),
                    current: if lang == Lang::Vi { "vi" } else { "en" },
                    options: LANG_OPTS
                        .iter()
                        .map(|o| ChoiceOption {
                            label: o.label,
                            value: o.value,
                        })
                        .collect(),
                },
                ChoiceRow {
                    key_path: &["theme"],
                    label: tr(lang, "Theme preset", "Giao diện (Theme)"),
                    current: theme::ThemePreset::parse(&cfg.theme).as_str(),
                    options: THEME_OPTS
                        .iter()
                        .map(|o| ChoiceOption {
                            label: o.label,
                            value: o.value,
                        })
                        .collect(),
                },
            ];
            if theme::ThemePreset::parse(&cfg.theme) == theme::ThemePreset::LiquidGlass {
                rows.push(ChoiceRow {
                    key_path: &["glass_variant"],
                    label: tr(lang, "Glass variant", "Độ trong kính (Glass)"),
                    current: theme::GlassVariant::parse(&cfg.glass_variant).as_str(),
                    options: GLASS_VARIANT_OPTS
                        .iter()
                        .map(|o| ChoiceOption {
                            label: o.label,
                            value: o.value,
                        })
                        .collect(),
                });
                rows.push(ChoiceRow {
                    key_path: &["glass_appearance"],
                    label: tr(lang, "Appearance", "Chế độ sáng / tối"),
                    current: theme::GlassAppearance::parse(&cfg.glass_appearance).as_str(),
                    options: APPEARANCE_OPTS
                        .iter()
                        .map(|o| ChoiceOption {
                            label: match o.value {
                                "auto" => s.opt_auto,
                                "dark" => s.dark,
                                "light" => s.light,
                                _ => o.label,
                            },
                            value: o.value,
                        })
                        .collect(),
                });
            }
            rows
        }
        SettingsTab::Bar => vec![
            ChoiceRow {
                key_path: &["bar_position"],
                label: tr(lang, "Bar position", "Vị trí thanh bar"),
                current: if cfg.bar_is_bottom() { "bottom" } else { "top" },
                options: BAR_POSITION_OPTS
                    .iter()
                    .map(|o| ChoiceOption {
                        label: match o.value {
                            "top" => s.opt_top,
                            "bottom" => s.opt_bottom,
                            _ => o.label,
                        },
                        value: o.value,
                    })
                    .collect(),
            },
            ChoiceRow {
                key_path: &["bar_middle_click"],
                label: tr(lang, "Middle-click app", "Chuột giữa lên app"),
                current: if cfg.bar_middle_click_is_new_window() {
                    "new_window"
                } else {
                    "close"
                },
                options: BAR_MIDDLE_CLICK_OPTS
                    .iter()
                    .map(|o| ChoiceOption {
                        label: match (lang, o.value) {
                            (Lang::Vi, "close") => "Đóng",
                            (Lang::Vi, "new_window") => "Mở mới",
                            _ => o.label,
                        },
                        value: o.value,
                    })
                    .collect(),
            },
            ChoiceRow {
                key_path: &["bar_autohide_mode"],
                label: tr(lang, "Auto-hide mode", "Chế độ tự ẩn"),
                current: if cfg.bar_autohide_is_dodge() {
                    "dodge"
                } else {
                    "always"
                },
                options: BAR_AUTOHIDE_MODE_OPTS
                    .iter()
                    .map(|o| ChoiceOption {
                        label: match (lang, o.value) {
                            (Lang::Vi, "always") => "Luôn ẩn",
                            (Lang::Vi, "dodge") => "Né cửa sổ",
                            _ => o.label,
                        },
                        value: o.value,
                    })
                    .collect(),
            },
        ],
        SettingsTab::Wm => Vec::new(),
    };

    let toggles: Vec<ToggleItem> = match popup.settings_tab {
        SettingsTab::General => vec![
            ToggleItem {
                key_path: &["hide_taskbar"],
                label: tr(lang, "Hide Windows taskbar", "Ẩn taskbar Windows"),
                value: cfg.hide_taskbar,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_autohide"],
                label: tr(lang, "Auto-hide bar", "Tự ẩn thanh bar"),
                value: cfg.bar_autohide,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["context_rules", "battery_calm"],
                label: tr(
                    lang,
                    "Calm animations on battery",
                    "Giảm hiệu ứng khi dùng pin",
                ),
                value: cfg.context_rules.battery_calm,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["context_rules", "pause_on_fullscreen"],
                label: tr(
                    lang,
                    "Pause polling on fullscreen",
                    "Tạm dừng khi toàn màn hình",
                ),
                value: cfg.context_rules.pause_on_fullscreen,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["visualizer_enabled"],
                label: tr(lang, "Audio visualizer", "Sóng âm nhạc"),
                value: cfg.visualizer_enabled,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["show_workspace_window_count"],
                label: tr(
                    lang,
                    "Show workspace window count",
                    "Hiện số cửa sổ trên workspace",
                ),
                value: cfg.show_workspace_window_count,
                dimmed: !cfg.bar_modules.workspaces || cfg.workspace_app_icons,
            },
            ToggleItem {
                key_path: &["workspace_app_icons"],
                label: tr(
                    lang,
                    "Show app icons on workspaces",
                    "Hiện icon app trên workspace",
                ),
                value: cfg.workspace_app_icons,
                dimmed: !cfg.bar_modules.workspaces,
            },
            ToggleItem {
                key_path: &["osd", "enabled"],
                label: tr(lang, "On-screen display (OSD)", "Thông báo nổi (OSD)"),
                value: cfg.osd.enabled,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["clipboard_history"],
                label: tr(
                    lang,
                    "Clipboard history (in-memory)",
                    "Lịch sử clipboard (trong RAM)",
                ),
                value: cfg.clipboard_history,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["clipboard_win_v"],
                label: tr(
                    lang,
                    "Replace Win+V with Clipboard",
                    "Thay Win+V bằng lịch sử Clipboard",
                ),
                value: cfg.clipboard_win_v,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["theme_schedule", "enabled"],
                label: tr(lang, "Day/night theme schedule", "Tự đổi theme ngày / đêm"),
                value: cfg.theme_schedule.enabled,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["borders", "enabled"],
                label: tr(lang, "Active window borders", "Viền cửa sổ đang chọn"),
                value: cfg.borders_enabled(),
                dimmed: false,
            },
            ToggleItem {
                key_path: &["borders", "show_inactive"],
                label: tr(lang, "Inactive window borders", "Viền cửa sổ nền"),
                value: cfg.borders.show_inactive,
                dimmed: !cfg.borders_enabled(),
            },
            ToggleItem {
                key_path: &["borders", "auto_sync_theme"],
                label: tr(
                    lang,
                    "Sync border colors with theme",
                    "Đồng bộ màu viền theo theme",
                ),
                value: cfg.borders.auto_sync_theme,
                dimmed: !cfg.borders_enabled(),
            },
        ],
        SettingsTab::Bar => vec![
            ToggleItem {
                key_path: &["bar_modules", "workspaces"],
                label: tr(lang, "Workspaces", "Workspaces"),
                value: cfg.bar_modules.workspaces,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "tiling_dir"],
                label: tr(
                    lang,
                    "Tiling direction indicator",
                    "Chỉ báo hướng chia cửa sổ",
                ),
                value: cfg.bar_modules.tiling_dir,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "window_icons"],
                label: tr(lang, "Window icons strip", "Dãy icon cửa sổ đang mở"),
                value: cfg.bar_modules.window_icons,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_hover_preview"],
                label: tr(
                    lang,
                    "Live window preview on bar hover",
                    "Xem trước cửa sổ khi rê chuột trên bar",
                ),
                value: cfg.bar_hover_preview,
                dimmed: !cfg.bar_modules.window_icons && cfg.pinned_apps.is_empty(),
            },
            ToggleItem {
                key_path: &["bar_modules", "clock"],
                label: tr(lang, "Clock", "Đồng hồ"),
                value: cfg.bar_modules.clock,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "visualizer"],
                label: tr(lang, "Audio visualizer widget", "Widget sóng âm nhạc"),
                value: cfg.bar_modules.visualizer,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "media"],
                label: tr(lang, "Media now playing", "Trình phát nhạc"),
                value: cfg.bar_modules.media,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "volume"],
                label: tr(lang, "Volume indicator", "Âm lượng"),
                value: cfg.bar_modules.volume,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "network"],
                label: tr(lang, "Network indicator", "Mạng / Wi-Fi"),
                value: cfg.bar_modules.network,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "cpu"],
                label: tr(lang, "CPU usage", "Mức dùng CPU"),
                value: cfg.bar_modules.cpu,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "ram"],
                label: tr(lang, "RAM usage", "Mức dùng RAM"),
                value: cfg.bar_modules.ram,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "gpu"],
                label: tr(lang, "GPU usage", "Chỉ số GPU"),
                value: cfg.bar_modules.gpu,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "battery"],
                label: tr(lang, "Battery indicator", "Pin"),
                value: cfg.bar_modules.battery,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "bluetooth_battery"],
                label: tr(lang, "Bluetooth battery", "Pin thiết bị Bluetooth"),
                value: cfg.bar_modules.bluetooth_battery,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "tray"],
                label: tr(lang, "System tray icons", "Khay hệ thống (Tray)"),
                value: cfg.bar_modules.tray,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["bar_modules", "quick_actions"],
                label: tr(lang, "Quick actions buttons", "Nút thao tác nhanh"),
                value: cfg.bar_modules.quick_actions,
                dimmed: false,
            },
        ],
        SettingsTab::Wm => vec![
            ToggleItem {
                key_path: &["wm", "smart_gaps"],
                label: tr(
                    lang,
                    "Smart gaps (expand solo window)",
                    "Smart gaps (phóng kín khi 1 cửa sổ)",
                ),
                value: cfg.wm.smart_gaps,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "smart_borders"],
                label: tr(
                    lang,
                    "Smart borders (hide when solo)",
                    "Smart borders (ẩn viền khi 1 cửa sổ)",
                ),
                value: cfg.wm.smart_borders,
                dimmed: !cfg.borders_enabled(),
            },
            ToggleItem {
                key_path: &["wm", "scale_with_dpi"],
                label: tr(lang, "Scale gaps with DPI", "Tỷ lệ khoảng cách theo DPI"),
                value: cfg.wm.scale_with_dpi,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "cursor_jump"],
                label: tr(
                    lang,
                    "Jump cursor on focus change",
                    "Nhảy con trỏ khi đổi cửa sổ",
                ),
                value: cfg.wm.cursor_jump,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "follow_on_move"],
                label: tr(
                    lang,
                    "Follow window when moving workspace",
                    "Đi theo khi chuyển cửa sổ sang WS khác",
                ),
                value: cfg.wm.follow_on_move,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "focus_follows_mouse"],
                label: tr(lang, "Focus follows mouse", "Focus theo con trỏ chuột"),
                value: cfg.wm.focus_follows_mouse,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "alt_drag_windows"],
                label: tr(
                    lang,
                    "Alt + drag to move / resize windows",
                    "Giữ Alt + kéo để di chuyển / đổi cỡ",
                ),
                value: cfg.wm.alt_drag_windows,
                dimmed: false,
            },
            ToggleItem {
                key_path: &["wm", "workspace_alt_tab"],
                label: tr(
                    lang,
                    "Use FrostBar Alt+Tab on all workspaces",
                    "Dùng Alt+Tab của FrostBar trên mọi workspace",
                ),
                value: cfg.wm.workspace_alt_tab,
                dimmed: false,
            },
        ],
    };

    let mut content_h = 0.0_f32;
    if !choice_rows.is_empty() {
        content_h += SECTION_H + (choice_rows.len() as f32) * SELECT_ROW_H + 8.0;
    }
    content_h += SECTION_H + (toggles.len() as f32) * TOGGLE_ROW_H + 4.0;
    popup.settings_max_scroll_y = (content_h - view_h).max(0.0);
    popup.settings_scroll_y = popup
        .settings_scroll_y
        .clamp(0.0, popup.settings_max_scroll_y);

    let scroll_pad = if popup.settings_max_scroll_y > 0.0 {
        10.0
    } else {
        0.0
    };
    let x0 = 12.0;
    let x1 = w - 12.0 - scroll_pad;
    let body_rect = D2D_RECT_F {
        left: 0.0,
        top: body_top,
        right: w,
        bottom: body_bottom,
    };

    surf.push_clip(body_rect);
    let mut y = body_top - popup.settings_scroll_y;
    if !choice_rows.is_empty() {
        draw_section_label(
            ctx,
            surf,
            x0,
            x1,
            y,
            match popup.settings_tab {
                SettingsTab::Bar => tr(lang, "BAR LAYOUT", "BỐ CỤC THANH BAR"),
                _ => tr(lang, "APPEARANCE & LANGUAGE", "GIAO DIỆN & NGÔN NGỮ"),
            },
        );
        y += SECTION_H;
        for row in &choice_rows {
            draw_choice_row(ctx, surf, popup, x0, x1, y, body_top, body_bottom, row);
            y += SELECT_ROW_H;
        }
        y += 8.0;
    }

    let sec_lbl = match popup.settings_tab {
        SettingsTab::General => tr(lang, "FEATURES", "TÍNH NĂNG"),
        SettingsTab::Bar => tr(lang, "BAR MODULES", "CÁC MODULE TRÊN THANH BAR"),
        SettingsTab::Wm => tr(lang, "WINDOW MANAGEMENT", "QUẢN LÝ CỬA SỔ"),
    };
    draw_section_label(ctx, surf, x0, x1, y, sec_lbl);
    y += SECTION_H;
    for item in &toggles {
        draw_toggle_row(ctx, surf, popup, x0, x1, y, body_top, body_bottom, item);
        y += TOGGLE_ROW_H;
    }
    surf.pop_clip();

    if popup.settings_max_scroll_y > 0.0 {
        let thumb_h = (view_h * (view_h / content_h)).max(24.0);
        let ty =
            body_top + (popup.settings_scroll_y / popup.settings_max_scroll_y) * (view_h - thumb_h);
        surf.fill_rounded_rect(
            D2D_RECT_F {
                left: w - 9.0,
                top: ty,
                right: w - 5.0,
                bottom: ty + thumb_h,
            },
            2.0,
            common::scrollbar_color(&th),
        );
    }

    // Footer hint
    let footer_top = (h - FOOTER_H).max(body_bottom);
    surf.fill_rect(
        D2D_RECT_F {
            left: 12.0,
            top: footer_top,
            right: w - 12.0,
            bottom: footer_top + 1.0,
        },
        th.divider,
    );
    surf.draw_text(
        ctx,
        s.settings_hint,
        D2D_RECT_F {
            left: 12.0,
            top: footer_top + 1.0,
            right: w - 12.0,
            bottom: h,
        },
        FontKind::Small10,
        th.text_muted,
        TextAlign::Center,
    );
}

pub fn render(
    ctx: &D2DContext,
    hwnd: HWND,
    state: &AppState,
    popup: &mut PopupState,
    win_x: i32,
    win_y: i32,
) {
    let Some(surf) = popup.surface.take() else {
        return;
    };
    surf.begin();
    draw_content(ctx, &surf, state, popup);
    crate::ui::popups::common::draw_active_toast(ctx, &surf, state, &mut popup.hits);
    let _ = surf.end_and_present(hwnd, win_x, win_y);
    popup.surface = Some(surf);
}
