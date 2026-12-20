pub mod hotkeys;
pub mod rules;
pub mod tree;
pub mod win32;

use std::sync::Arc;

use crate::config::WmMode;
use crate::glazewm::GlazeSender;
use crate::state::AppState;
use crate::wm::tree::Direction;

#[derive(Clone, Debug, PartialEq)]
pub enum WmCommand {
    FocusDirection(Direction),
    MoveDirection(Direction),
    Resize { dw_pct: f32, dh_pct: f32 },
    FocusWorkspace(String),
    MoveToWorkspace { name: String, follow: bool },
    FocusNextActiveWorkspace,
    FocusPrevActiveWorkspace,
    FocusRecentWorkspace,
    MoveWorkspaceDirection(Direction),
    FocusContainerId(isize),
    ToggleTilingDir,
    ToggleFloating { centered: bool },
    SetTiling,
    ToggleFullscreen,
    ToggleMinimized,
    CloseFocused,
    CycleFocus,
    TogglePause,
    EnableBindingMode(String),
    DisableBindingMode(String),
    ToggleDesktop,
    DisplayChanged,
    Redraw,
    ReloadConfig,
    ShellExec(String),
    OpenWallpapers,
    WmExit,
    Shutdown,
}

impl WmCommand {
    pub fn parse(raw: &str) -> Option<Self> {
        let tokens: Vec<&str> = raw.split_whitespace().collect();
        let first = *tokens.first()?;
        match first {
            "focus" => {
                if tokens.get(1) == Some(&"--workspace") {
                    Some(Self::FocusWorkspace(tokens.get(2)?.to_string()))
                } else if tokens.get(1) == Some(&"--direction") {
                    Some(Self::FocusDirection(parse_dir(tokens.get(2)?)?))
                } else if tokens.get(1) == Some(&"--container-id") {
                    Some(Self::FocusContainerId(
                        tokens.get(2)?.parse::<isize>().ok()?,
                    ))
                } else if tokens.get(1) == Some(&"--next-active-workspace") {
                    Some(Self::FocusNextActiveWorkspace)
                } else if tokens.get(1) == Some(&"--prev-active-workspace") {
                    Some(Self::FocusPrevActiveWorkspace)
                } else if tokens.get(1) == Some(&"--recent-workspace") {
                    Some(Self::FocusRecentWorkspace)
                } else {
                    None
                }
            }
            "move" => {
                if tokens.get(1) == Some(&"--direction") {
                    Some(Self::MoveDirection(parse_dir(tokens.get(2)?)?))
                } else if tokens.get(1) == Some(&"--workspace") {
                    Some(Self::MoveToWorkspace {
                        name: tokens.get(2)?.to_string(),
                        follow: true,
                    })
                } else {
                    None
                }
            }
            "move-workspace" => {
                if tokens.get(1) == Some(&"--direction") {
                    Some(Self::MoveWorkspaceDirection(parse_dir(tokens.get(2)?)?))
                } else {
                    None
                }
            }
            "resize" => {
                let mut dw = 0.0f32;
                let mut dh = 0.0f32;
                let mut i = 1;
                while i + 1 < tokens.len() {
                    let val_str = tokens[i + 1].trim_end_matches('%');
                    let val = val_str.parse::<f32>().ok()?;
                    match tokens[i] {
                        "--width" => dw = val,
                        "--height" => dh = val,
                        _ => {}
                    }
                    i += 2;
                }
                if dw.abs() > f32::EPSILON || dh.abs() > f32::EPSILON {
                    Some(Self::Resize {
                        dw_pct: dw,
                        dh_pct: dh,
                    })
                } else {
                    None
                }
            }
            "toggle-tiling-direction" => Some(Self::ToggleTilingDir),
            "toggle-floating" => Some(Self::ToggleFloating {
                centered: tokens.contains(&"--centered"),
            }),
            "toggle-tiling" => Some(Self::SetTiling),
            "toggle-fullscreen" => Some(Self::ToggleFullscreen),
            "toggle-minimized" => Some(Self::ToggleMinimized),
            "close" => Some(Self::CloseFocused),
            "wm-cycle-focus" => Some(Self::CycleFocus),
            "wm-toggle-pause" => Some(Self::TogglePause),
            "wm-enable-binding-mode" => {
                if tokens.get(1) == Some(&"--name") {
                    Some(Self::EnableBindingMode(tokens.get(2)?.to_string()))
                } else {
                    None
                }
            }
            "wm-disable-binding-mode" => {
                if tokens.get(1) == Some(&"--name") {
                    Some(Self::DisableBindingMode(tokens.get(2)?.to_string()))
                } else {
                    None
                }
            }
            "wm-reload-config" => Some(Self::ReloadConfig),
            "wm-redraw" => Some(Self::Redraw),
            "wm-exit" => Some(Self::WmExit),
            "shell-exec" => {
                let rest = raw.strip_prefix("shell-exec")?.trim();
                if rest.is_empty() {
                    None
                } else {
                    Some(Self::ShellExec(rest.to_string()))
                }
            }
            _ => None,
        }
    }
}

fn parse_dir(s: &str) -> Option<Direction> {
    match s {
        "left" => Some(Direction::Left),
        "right" => Some(Direction::Right),
        "up" => Some(Direction::Up),
        "down" => Some(Direction::Down),
        _ => None,
    }
}

#[derive(Clone)]
pub enum WmSender {
    Glazewm(GlazeSender),
    Builtin(win32::BuiltinWmSender),
}

impl WmSender {
    pub fn spawn(state: Arc<AppState>) -> Self {
        match state.config.wm_mode {
            WmMode::Glazewm => Self::Glazewm(crate::glazewm::spawn(state)),
            WmMode::Builtin => Self::Builtin(win32::spawn(state)),
        }
    }

    pub fn send(&self, subcommand: impl Into<String>) {
        let s = subcommand.into();
        match self {
            WmSender::Glazewm(g) => g.send(s),
            WmSender::Builtin(b) => {
                if let Some(cmd) = WmCommand::parse(&s) {
                    b.send(cmd);
                }
            }
        }
    }

    pub fn send_cmd(&self, cmd: WmCommand) {
        match self {
            WmSender::Glazewm(g) => match cmd {
                WmCommand::FocusWorkspace(n) => g.send(format!("focus --workspace {n}")),
                WmCommand::FocusNextActiveWorkspace => g.send("focus --next-active-workspace"),
                WmCommand::FocusPrevActiveWorkspace => g.send("focus --prev-active-workspace"),
                WmCommand::ToggleTilingDir => g.send("toggle-tiling-direction"),
                WmCommand::TogglePause => g.send("wm-toggle-pause"),
                WmCommand::DisableBindingMode(n) => {
                    g.send(format!("wm-disable-binding-mode --name {n}"))
                }
                WmCommand::FocusContainerId(id) => g.send(format!("focus --container-id {id}")),
                _ => {}
            },
            WmSender::Builtin(b) => b.send(cmd),
        }
    }

    pub fn shutdown(&self) {
        if let WmSender::Builtin(b) = self {
            b.shutdown();
        }
    }
}
