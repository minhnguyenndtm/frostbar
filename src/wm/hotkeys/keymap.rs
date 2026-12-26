use std::collections::BTreeMap;

use windows::Win32::UI::Input::KeyboardAndMouse::{VK_RETURN, VK_SPACE};

use super::{CustomKeymap, KeyCombo, Modifiers};
use crate::wm::tree::Direction;
use crate::wm::WmCommand;

pub fn parse_key_combo(raw: &str) -> Option<KeyCombo> {
    let mut alt = false;
    let mut shift = false;
    let mut ctrl = false;
    let mut win = false;
    let mut vk: Option<u32> = None;

    for part in raw.split('+') {
        let tok = part.trim().to_ascii_lowercase();
        if tok.is_empty() {
            return None;
        }
        match tok.as_str() {
            "alt" => alt = true,
            "shift" => shift = true,
            "ctrl" | "control" => ctrl = true,
            "win" | "super" | "lwin" | "rwin" => win = true,
            _ => {
                if vk.is_some() {
                    return None;
                }
                vk = Some(parse_vk_token(&tok)?);
            }
        }
    }

    if !(alt || shift || ctrl || win) {
        return None;
    }
    Some(KeyCombo {
        alt,
        shift,
        ctrl,
        win,
        vk: vk?,
    })
}

fn parse_vk_token(tok: &str) -> Option<u32> {
    if tok.len() == 1 {
        let b = tok.as_bytes()[0];
        return match b {
            b'a'..=b'z' => Some((b - b'a' + b'A') as u32),
            b'0'..=b'9' => Some(b as u32),
            b'-' => Some(0xBD),
            b'=' => Some(0xBB),
            b'[' => Some(0xDB),
            b']' => Some(0xDD),
            b';' => Some(0xBA),
            b',' => Some(0xBC),
            b'.' => Some(0xBE),
            b'/' => Some(0xBF),
            b'`' => Some(0xC0),
            b'\'' => Some(0xDE),
            _ => None,
        };
    }
    match tok {
        "left" => Some(0x25),
        "up" => Some(0x26),
        "right" => Some(0x27),
        "down" => Some(0x28),
        "enter" | "return" => Some(0x0D),
        "space" => Some(0x20),
        "esc" | "escape" => Some(0x1B),
        "tab" => Some(0x09),
        "backspace" => Some(0x08),
        "del" | "delete" => Some(0x2E),
        "home" => Some(0x24),
        "end" => Some(0x23),
        "pgup" | "pageup" => Some(0x21),
        "pgdn" | "pagedown" => Some(0x22),
        "minus" => Some(0xBD),
        "plus" | "equal" => Some(0xBB),
        "apostrophe" | "quote" => Some(0xDE),
        _ => {
            if let Some(num) = tok.strip_prefix('f') {
                let n = num.parse::<u32>().ok()?;
                if (1..=12).contains(&n) {
                    return Some(0x70 + n - 1);
                }
            }
            None
        }
    }
}

pub fn compile_keybindings(map: &BTreeMap<String, String>) -> (CustomKeymap, Vec<String>) {
    let mut entries = Vec::with_capacity(map.len());
    let mut invalid = Vec::new();
    for (combo_str, cmd_str) in map {
        let Some(combo) = parse_key_combo(combo_str) else {
            invalid.push(combo_str.clone());
            continue;
        };
        let trimmed = cmd_str.trim();
        if trimmed.is_empty() {
            entries.push((combo, None));
            continue;
        }
        match WmCommand::parse(trimmed) {
            Some(cmd) => entries.push((combo, Some(cmd))),
            None => invalid.push(combo_str.clone()),
        }
    }
    (CustomKeymap { entries }, invalid)
}

/// Handles the second keystroke of interactive `mark-set` / `mark-jump` mode.
pub fn match_mark_mode_key(vk: u32, mods: Modifiers, jump: bool) -> Option<WmCommand> {
    let mode_name = if jump { "mark-jump" } else { "mark-set" };
    if vk == 0x1B || vk == 0x0D {
        return Some(WmCommand::DisableBindingMode(mode_name.into()));
    }
    if !mods.alt && !mods.ctrl && !mods.any_win() && (0x41..=0x5A).contains(&vk) {
        let ch = ((vk - 0x41) as u8 + b'a') as char;
        return Some(if jump {
            WmCommand::MarkJump(ch)
        } else {
            WmCommand::MarkSet(ch)
        });
    }
    Some(WmCommand::DisableBindingMode(mode_name.into()))
}

pub fn match_hotkey_with_map(
    vk: u32,
    mods: Modifiers,
    resize_mode: bool,
    paused: bool,
    terminal_cmd: &str,
    custom: Option<&CustomKeymap>,
) -> Option<WmCommand> {
    match_hotkey_ext(
        vk,
        mods,
        resize_mode,
        false,
        paused,
        5.0,
        terminal_cmd,
        custom,
    )
}

pub fn match_hotkey(
    vk: u32,
    mods: Modifiers,
    resize_mode: bool,
    paused: bool,
    terminal_cmd: &str,
) -> Option<WmCommand> {
    match_hotkey_ext(
        vk,
        mods,
        resize_mode,
        false,
        paused,
        5.0,
        terminal_cmd,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn match_hotkey_ext(
    vk: u32,
    mods: Modifiers,
    resize_mode: bool,
    merge_mode: bool,
    paused: bool,
    resize_step: f32,
    terminal_cmd: &str,
    custom: Option<&CustomKeymap>,
) -> Option<WmCommand> {
    let base = if resize_step.is_finite() {
        resize_step.clamp(1.0, 25.0)
    } else {
        5.0
    };
    if paused {
        if mods.alt && mods.shift && !mods.ctrl && !mods.any_win() {
            return match vk {
                0x50 => Some(WmCommand::TogglePause),
                0x45 => Some(WmCommand::WmExit),
                _ => None,
            };
        }
        return None;
    }
    if merge_mode {
        if (mods.alt && !mods.shift && !mods.ctrl && !mods.any_win() && vk == 0x47)
            || vk == 0x1B
            || vk == 0x0D
        {
            return Some(WmCommand::DisableBindingMode("merge".into()));
        }
        if !mods.alt && !mods.shift && !mods.ctrl && !mods.any_win() {
            return match vk {
                0x48 | 0x25 => Some(WmCommand::MergeDirection(Direction::Left)),
                0x4C | 0x27 => Some(WmCommand::MergeDirection(Direction::Right)),
                0x4B | 0x26 => Some(WmCommand::MergeDirection(Direction::Up)),
                0x4A | 0x28 => Some(WmCommand::MergeDirection(Direction::Down)),
                _ => None,
            };
        }
        return None;
    }
    if resize_mode {
        if (mods.alt && !mods.shift && !mods.ctrl && !mods.any_win() && vk == 0x52)
            || vk == 0x1B
            || vk == 0x0D
        {
            return Some(WmCommand::DisableBindingMode("resize".into()));
        }
        if !mods.alt && !mods.any_win() {
            let step = if mods.ctrl {
                1.0
            } else if mods.shift {
                (base * 2.0).min(25.0)
            } else {
                base
            };
            return match vk {
                0x48 | 0x25 => Some(WmCommand::ResizeEdge {
                    dx_pct: -step,
                    dy_pct: 0.0,
                }),
                0x4C | 0x27 => Some(WmCommand::ResizeEdge {
                    dx_pct: step,
                    dy_pct: 0.0,
                }),
                0x4B | 0x26 => Some(WmCommand::ResizeEdge {
                    dx_pct: 0.0,
                    dy_pct: -step,
                }),
                0x4A | 0x28 => Some(WmCommand::ResizeEdge {
                    dx_pct: 0.0,
                    dy_pct: step,
                }),
                _ => None,
            };
        }
        return None;
    }
    if let Some(km) = custom {
        for (combo, action) in &km.entries {
            if combo.vk == vk
                && combo.alt == mods.alt
                && combo.shift == mods.shift
                && combo.ctrl == mods.ctrl
                && combo.win == mods.any_win()
            {
                return match action {
                    Some(WmCommand::ShellExec(cmd)) if cmd == "__TERMINAL__" => {
                        Some(WmCommand::ShellExec(terminal_cmd.to_string()))
                    }
                    Some(cmd) => Some(cmd.clone()),
                    None => None,
                };
            }
        }
    }
    if mods.any_win() && !mods.alt && !mods.ctrl && !mods.shift && vk == 0x44 {
        return Some(WmCommand::ToggleDesktop);
    }
    if mods.alt && mods.ctrl && !mods.any_win() {
        let step = if mods.shift {
            (base * 2.0).min(25.0)
        } else {
            base
        };
        return match vk {
            0x48 | 0x25 => Some(WmCommand::ResizeEdge {
                dx_pct: -step,
                dy_pct: 0.0,
            }),
            0x4C | 0x27 => Some(WmCommand::ResizeEdge {
                dx_pct: step,
                dy_pct: 0.0,
            }),
            0x4B | 0x26 => Some(WmCommand::ResizeEdge {
                dx_pct: 0.0,
                dy_pct: -step,
            }),
            0x4A | 0x28 => Some(WmCommand::ResizeEdge {
                dx_pct: 0.0,
                dy_pct: step,
            }),
            _ => return None,
        };
    }
    if !mods.alt || mods.ctrl || mods.any_win() {
        return None;
    }
    if mods.shift {
        return match vk {
            0x48 | 0x25 => Some(WmCommand::MoveDirection(Direction::Left)),
            0x4C | 0x27 => Some(WmCommand::MoveDirection(Direction::Right)),
            0x4B | 0x26 => Some(WmCommand::MoveDirection(Direction::Up)),
            0x4A | 0x28 => Some(WmCommand::MoveDirection(Direction::Down)),
            0x50 => Some(WmCommand::TogglePause),
            0x59 => Some(WmCommand::ToggleSticky), // Alt+Shift+Y
            x if x == VK_SPACE.0 as u32 || x == 0x54 => {
                Some(WmCommand::ToggleFloating { centered: true })
            }
            0x51 => Some(WmCommand::CloseFocused),
            0x45 => Some(WmCommand::WmExit),
            0x52 => Some(WmCommand::ReloadConfig),
            0xBD => Some(WmCommand::MoveToScratchpad), // Alt+Shift+Minus
            0xDE => Some(WmCommand::EnterMarkMode { jump: false }), // Alt+Shift+'
            0x47 => Some(WmCommand::CycleLayout),      // Alt+Shift+G
            0x4D => Some(WmCommand::SwapMaster),       // Alt+Shift+M
            0x42 => Some(WmCommand::BalanceTree),      // Alt+Shift+B
            0x55 => Some(WmCommand::FocusUrgentWorkspace), // Alt+Shift+U
            0x57 => Some(WmCommand::Redraw),
            0x31..=0x36 => Some(WmCommand::MoveToWorkspace {
                name: ((vk - 0x30) as u8).to_string(),
                follow: true,
            }),
            0x41 => Some(WmCommand::MoveWorkspaceDirection(Direction::Left)),
            0x46 => Some(WmCommand::MoveWorkspaceDirection(Direction::Right)),
            0x44 => Some(WmCommand::MoveWorkspaceDirection(Direction::Up)),
            0x53 => Some(WmCommand::MoveWorkspaceDirection(Direction::Down)),
            _ => None,
        };
    }

    match vk {
        0x48 | 0x25 => Some(WmCommand::FocusDirection(Direction::Left)),
        0x4C | 0x27 => Some(WmCommand::FocusDirection(Direction::Right)),
        0x4B | 0x26 => Some(WmCommand::FocusDirection(Direction::Up)),
        0x4A | 0x28 => Some(WmCommand::FocusDirection(Direction::Down)),
        0x55 => Some(WmCommand::Resize {
            dw_pct: -2.0,
            dh_pct: 0.0,
        }),
        0x50 => Some(WmCommand::Resize {
            dw_pct: 2.0,
            dh_pct: 0.0,
        }),
        0x4F => Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: 2.0,
        }),
        0x49 => Some(WmCommand::Resize {
            dw_pct: 0.0,
            dh_pct: -2.0,
        }),
        0x52 => Some(WmCommand::EnableBindingMode("resize".into())), // Alt+R
        0x47 => Some(WmCommand::EnableBindingMode("merge".into())),  // Alt+G
        0x56 => Some(WmCommand::ToggleTilingDir),
        0x43 => Some(WmCommand::CycleFocus),
        0x54 => Some(WmCommand::SetTiling),
        0x46 => Some(WmCommand::ToggleFullscreen),
        0x4D => Some(WmCommand::ToggleMinimized),
        x if x == VK_RETURN.0 as u32 => Some(WmCommand::ShellExec(terminal_cmd.to_string())),
        0x53 => Some(WmCommand::FocusNextActiveWorkspace),
        0x41 => Some(WmCommand::FocusPrevActiveWorkspace),
        0x44 => Some(WmCommand::FocusRecentWorkspace),
        0x31..=0x36 => Some(WmCommand::FocusWorkspace(((vk - 0x30) as u8).to_string())),
        0x57 => Some(WmCommand::OpenWallpapers),
        0xBD => Some(WmCommand::ToggleScratchpad), // Alt+Minus
        0xDE => Some(WmCommand::EnterMarkMode { jump: true }), // Alt+'
        0xBF => Some(WmCommand::OpenCheatsheet),   // Alt+/
        x if x == VK_SPACE.0 as u32 => Some(WmCommand::OpenPalette), // Alt+Space (overridable/unbindable)
        _ => None,
    }
}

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
pub fn effective_keybindings(
    cfg: &crate::core::config::WmConfig,
    lang: crate::core::i18n::Lang,
) -> Vec<KeybindDisplayItem> {
    use crate::core::i18n::Lang;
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
