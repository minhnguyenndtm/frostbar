use super::{parse_key_combo, KeyCombo};
use crate::core::config::WmConfig;
use crate::core::i18n::Lang;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeybindDisplayItem {
    pub category: &'static str,
    pub combo: String,
    pub label: String,
    pub unbound: bool,
    pub custom: bool,
}

pub fn format_key_combo(combo: &KeyCombo) -> String {
    let mut parts: Vec<String> = Vec::with_capacity(5);
    if combo.win {
        parts.push("Win".into());
    }
    if combo.ctrl {
        parts.push("Ctrl".into());
    }
    if combo.alt {
        parts.push("Alt".into());
    }
    if combo.shift {
        parts.push("Shift".into());
    }
    let key = match combo.vk {
        0x41..=0x5A => ((combo.vk as u8) as char).to_string(),
        0x30..=0x39 => ((combo.vk as u8) as char).to_string(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x0D => "Enter".into(),
        0x20 => "Space".into(),
        0x1B => "Esc".into(),
        0x09 => "Tab".into(),
        0x08 => "Backspace".into(),
        0x2E => "Del".into(),
        0x24 => "Home".into(),
        0x23 => "End".into(),
        0x21 => "PgUp".into(),
        0x22 => "PgDn".into(),
        0xBD => "-".into(),
        0xBB => "=".into(),
        0xDB => "[".into(),
        0xDD => "]".into(),
        0xBA => ";".into(),
        0xBC => ",".into(),
        0xBE => ".".into(),
        0xBF => "/".into(),
        0xC0 => "`".into(),
        0xDE => "'".into(),
        0x70..=0x7B => format!("F{}", combo.vk - 0x70 + 1),
        v => format!("0x{v:02X}"),
    };
    parts.push(key);
    parts.join("+")
}

/// Builds the live effective keybinding list for the Cheatsheet popup (`F06.7`),
/// reflecting default combos, user overrides, and explicit `""` unbinds.
pub fn effective_keybindings(cfg: &WmConfig, lang: Lang) -> Vec<KeybindDisplayItem> {
    let is_vi = lang == Lang::Vi;
    let cat_nav = if is_vi {
        "Điều hướng"
    } else {
        "Navigation"
    };
    let cat_win = if is_vi { "Cửa sổ" } else { "Windows" };
    let cat_ws = if is_vi { "Workspace" } else { "Workspaces" };
    let cat_layout = if is_vi {
        "Bố cục & Scratchpad"
    } else {
        "Layout & Scratchpads"
    };
    let cat_marks = if is_vi {
        "Đánh dấu (Marks)"
    } else {
        "Window Marks"
    };
    let cat_shell = if is_vi {
        "Shell & Tiện ích"
    } else {
        "Shell & Popups"
    };

    // (category, default_combo_str, label_en, label_vi)
    let defaults: &[(&'static str, &str, &str, &str)] = &[
        (
            cat_nav,
            "Alt+H",
            "Focus left (H / Left)",
            "Focus trái (H / Left)",
        ),
        (
            cat_nav,
            "Alt+J",
            "Focus down (J / Down)",
            "Focus xuống (J / Down)",
        ),
        (cat_nav, "Alt+K", "Focus up (K / Up)", "Focus lên (K / Up)"),
        (
            cat_nav,
            "Alt+L",
            "Focus right (L / Right)",
            "Focus phải (L / Right)",
        ),
        (cat_nav, "Alt+C", "Cycle focus", "Xoay focus"),
        (
            cat_win,
            "Alt+Shift+H",
            "Move window (H/J/K/L)",
            "Di chuyển cửa sổ (H/J/K/L)",
        ),
        (
            cat_win,
            "Alt+Shift+Space",
            "Toggle floating",
            "Bật/tắt cửa sổ nổi",
        ),
        (
            cat_win,
            "Alt+F",
            "Toggle fullscreen",
            "Bật/tắt toàn màn hình",
        ),
        (cat_win, "Alt+M", "Toggle minimize", "Thu nhỏ / khôi phục"),
        (
            cat_win,
            "Alt+Shift+Y",
            "Toggle sticky / pin",
            "Ghim xuyên workspace",
        ),
        (
            cat_win,
            "Alt+Shift+O",
            "Toggle opacity (85% / 100%)",
            "Đổi độ mờ cửa sổ (85% / 100%)",
        ),
        (
            cat_win,
            "Alt+Shift+I",
            "Toggle always-on-top",
            "Ghim cửa sổ lên trên cùng",
        ),
        (
            cat_win,
            "Alt+Shift+Q",
            "Close focused window",
            "Đóng cửa sổ đang focus",
        ),
        (
            cat_ws,
            "Alt+1",
            "Focus workspace 1..6",
            "Chuyển workspace 1..6",
        ),
        (
            cat_ws,
            "Alt+Shift+1",
            "Move to workspace 1..6",
            "Đưa sang workspace 1..6",
        ),
        (cat_ws, "Alt+D", "Recent workspace", "Workspace gần nhất"),
        (
            cat_ws,
            "Alt+Shift+U",
            "Jump urgent workspace",
            "Tới workspace khẩn cấp",
        ),
        (cat_ws, "Win+D", "Toggle 0 Desk", "Ẩn/hiện desktop (0 Desk)"),
        (
            cat_layout,
            "Alt+V",
            "Toggle split direction",
            "Đổi hướng chia BSP",
        ),
        (cat_layout, "Alt+R", "Resize mode", "Chế độ chỉnh cỡ"),
        (cat_layout, "Alt+G", "Merge mode", "Chế độ nhập nhánh"),
        (
            cat_layout,
            "Alt+Shift+G",
            "Cycle layout mode",
            "Đổi kiểu bố cục",
        ),
        (cat_layout, "Alt+Shift+M", "Swap master", "Đổi cửa sổ chính"),
        (cat_layout, "Alt+Shift+B", "Balance tree", "Cân bằng bố cục"),
        (
            cat_layout,
            "Alt+Minus",
            "Toggle scratchpad",
            "Bật/tắt scratchpad",
        ),
        (
            cat_layout,
            "Alt+Shift+Minus",
            "Move to scratchpad",
            "Đưa vào scratchpad",
        ),
        (
            cat_marks,
            "Alt+Shift+'",
            "Set window mark (a-z)",
            "Đánh dấu cửa sổ (a-z)",
        ),
        (
            cat_marks,
            "Alt+'",
            "Jump to mark (a-z)",
            "Nhảy tới dấu (a-z)",
        ),
        (
            cat_shell,
            "Alt+Space",
            "Command Palette",
            "Mở Command Palette",
        ),
        (cat_shell, "Alt+/", "Keybind Cheatsheet", "Mở bảng phím tắt"),
        (cat_shell, "Alt+,", "Quick Settings", "Cài đặt nhanh"),
        (cat_shell, "Alt+N", "Quick Notes", "Ghi chú nhanh"),
        (
            cat_shell,
            "Alt+Shift+Tab",
            "Workspace Overview",
            "Tổng quan workspace",
        ),
        (cat_shell, "Alt+W", "Wallpapers popup", "Mở chọn hình nền"),
        (cat_shell, "Alt+Enter", "Launch terminal", "Mở Terminal"),
        (
            cat_shell,
            "Alt+Shift+R",
            "Reload config.json",
            "Tải lại cấu hình",
        ),
        (
            cat_shell,
            "Alt+Shift+V",
            "Clipboard history",
            "Lịch sử clipboard",
        ),
        (
            cat_shell,
            "Alt+Shift+C",
            "Pick color at cursor (#HEX)",
            "Lấy màu tại con trỏ (#HEX)",
        ),
        (cat_shell, "Ctrl+Alt+M", "Toggle mic mute", "Tắt/bật micro"),
        (
            cat_shell,
            "Alt+Shift+P",
            "Pause / resume WM",
            "Tạm dừng / tiếp tục WM",
        ),
    ];

    let mut overrides: Vec<(KeyCombo, String)> = Vec::new();
    for (k, v) in &cfg.keybindings {
        if let Some(combo) = parse_key_combo(k) {
            overrides.push((combo, v.trim().to_string()));
        }
    }

    let mut consumed = vec![false; overrides.len()];
    let mut items: Vec<KeybindDisplayItem> = Vec::with_capacity(defaults.len() + overrides.len());

    for &(cat, combo_str, label_en, label_vi) in defaults {
        let parsed = parse_key_combo(combo_str);
        let mut label = if is_vi { label_vi } else { label_en }.to_string();
        let mut unbound = false;
        let mut custom = false;
        let display_combo = parsed
            .as_ref()
            .map(format_key_combo)
            .unwrap_or_else(|| combo_str.to_string());

        if let Some(def_c) = parsed {
            if let Some((idx, (_, cmd_str))) =
                overrides.iter().enumerate().find(|(_, (c, _))| *c == def_c)
            {
                consumed[idx] = true;
                if cmd_str.is_empty() {
                    unbound = true;
                } else {
                    label = cmd_str.clone();
                    custom = true;
                }
            }
        }
        items.push(KeybindDisplayItem {
            category: cat,
            combo: display_combo,
            label,
            unbound,
            custom,
        });
    }

    let cat_custom = if is_vi { "Tùy chỉnh" } else { "Custom" };
    for (idx, (combo, cmd_str)) in overrides.into_iter().enumerate() {
        if consumed[idx] || cmd_str.is_empty() {
            continue;
        }
        let cat = if cmd_str.starts_with("scratchpad-toggle") {
            cat_layout
        } else if cmd_str.starts_with("mark-") {
            cat_marks
        } else {
            cat_custom
        };
        items.push(KeybindDisplayItem {
            category: cat,
            combo: format_key_combo(&combo),
            label: cmd_str,
            unbound: false,
            custom: true,
        });
    }

    items
}
