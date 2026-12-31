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
        if !mods.shift && vk == 0x4D {
            return Some(WmCommand::ToggleMicMute);
        }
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
            0x4F => Some(WmCommand::ToggleOpacity), // Alt+Shift+O
            0x49 => Some(WmCommand::ToggleTopmost), // Alt+Shift+I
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
            0x09 => Some(WmCommand::OpenOverview),     // Alt+Shift+Tab
            0x56 => Some(WmCommand::OpenClipboard),    // Alt+Shift+V
            0x43 => Some(WmCommand::PickColor { rgb: false }), // Alt+Shift+C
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
        0xBC => Some(WmCommand::OpenQuickSettings), // Alt+,
        0x4E => Some(WmCommand::OpenNotes),        // Alt+N
        x if x == VK_SPACE.0 as u32 => Some(WmCommand::OpenPalette), // Alt+Space (overridable/unbindable)
        _ => None,
    }
}
