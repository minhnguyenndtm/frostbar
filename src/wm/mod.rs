pub mod hotkeys;
pub mod rules;
pub mod session;
pub mod tree;
pub mod win32;

use std::sync::Arc;

use crate::core::state::AppState;
use crate::wm::tree::{Direction, SnapPreset};

#[derive(Clone, Debug, PartialEq)]
pub enum WmCommand {
    FocusDirection(Direction),
    MoveDirection(Direction),
    Resize {
        dw_pct: f32,
        dh_pct: f32,
    },
    ResizeEdge {
        dx_pct: f32,
        dy_pct: f32,
    },
    FocusWorkspace(String),
    MoveToWorkspace {
        name: String,
        follow: bool,
    },
    MoveWindowToWorkspace {
        hwnd: isize,
        name: String,
        follow: bool,
    },
    SwapWindows(isize, isize),
    FocusMonitor {
        next: bool,
    },
    MoveToMonitor {
        next: bool,
        follow: bool,
    },
    SwapMonitorWorkspaces {
        next: bool,
    },
    MoveWorkspaceToMonitor {
        next: bool,
    },
    FocusNextActiveWorkspace,
    FocusPrevActiveWorkspace,
    FocusRecentWorkspace,
    FocusUrgentWorkspace,
    MoveWorkspaceDirection(Direction),
    FocusContainerId(isize),
    FocusOrToggleContainerId(isize),
    ToggleTilingDir,
    ToggleFloating {
        centered: bool,
    },
    SnapFloating(SnapPreset),
    SetTiling,
    ToggleFullscreen,
    ToggleMinimized,
    ToggleSticky,
    SetOpacity(u8),
    AdjustOpacity(i16),
    ToggleOpacity,
    ToggleTopmost,
    CloseFocused,
    CycleFocus,
    TogglePause,
    EnableBindingMode(String),
    DisableBindingMode(String),
    ToggleDesktop,
    ToggleScratchpad,
    MoveToScratchpad,
    ToggleNamedScratchpad(String),
    MarkSet(char),
    MarkJump(char),
    MarkClear(char),
    EnterMarkMode {
        jump: bool,
    },
    CycleLayout,
    SetLayout(String),
    SwapMaster,
    MergeDirection(Direction),
    BalanceTree,
    RenameWorkspace(Option<String>),
    SaveLayout(String),
    LoadLayout(String),
    DisplayChanged,
    SystemResumed,
    Redraw,
    ReloadConfig,
    ApplyReloadedConfig,
    ShellExec(String),
    OpenWallpapers,
    OpenPalette,
    OpenCheatsheet,
    OpenNotes,
    OpenOverview,
    OpenClipboard,
    OpenQuickSettings,
    OpenSwitcher,
    PickColor {
        rgb: bool,
    },
    CycleAudioOutput,
    ToggleMute,
    ToggleMicMute,
    MediaToggle,
    MediaNext,
    MediaPrev,
    SetBrightness(u8),
    AdjustBrightness(i16),
    SetVolume(u8),
    AdjustVolume(i16),
    ToggleCaffeine,
    ToggleDnd,
    ToggleBluetooth,
    ToggleTheme,
    Screenshot,
    OpenNotifications,
    OpenSettings,
    LockWorkstation,
    CyclePowerPlan,
    NextWallpaper,
    RandomWallpaper,
    CycleGlassVariant,
    CycleGlassAppearance,
    CycleTheme,
    ToggleLanguage,
    OpenCalendar,
    OpenControl,
    OpenSystem,
    OpenMedia,
    ClosePopup,
    RefreshState,
    SwitchWindows,
    OpenConfig,
    ToggleBarAutohide,
    LaunchStartupApps,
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
                } else if tokens.get(1) == Some(&"--toggle-container-id") {
                    Some(Self::FocusOrToggleContainerId(
                        tokens.get(2)?.parse::<isize>().ok()?,
                    ))
                } else if tokens.get(1) == Some(&"--next-active-workspace") {
                    Some(Self::FocusNextActiveWorkspace)
                } else if tokens.get(1) == Some(&"--prev-active-workspace") {
                    Some(Self::FocusPrevActiveWorkspace)
                } else if tokens.get(1) == Some(&"--recent-workspace") {
                    Some(Self::FocusRecentWorkspace)
                } else if tokens.get(1) == Some(&"--urgent-workspace") {
                    Some(Self::FocusUrgentWorkspace)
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
                        follow: !tokens.contains(&"--no-follow"),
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
            "focus-monitor" => match (tokens.len(), tokens.get(1).copied()) {
                (2, Some("next")) => Some(Self::FocusMonitor { next: true }),
                (2, Some("prev")) => Some(Self::FocusMonitor { next: false }),
                _ => None,
            },
            "move-to-monitor" => {
                let next = match tokens.get(1).copied() {
                    Some("next") => true,
                    Some("prev") => false,
                    _ => return None,
                };
                let mut follow = true;
                for tok in &tokens[2..] {
                    if *tok == "--no-follow" {
                        follow = false;
                    } else {
                        return None;
                    }
                }
                Some(Self::MoveToMonitor { next, follow })
            }
            "swap-monitors" => match (tokens.len(), tokens.get(1).copied()) {
                (1, None) | (2, Some("next")) => Some(Self::SwapMonitorWorkspaces { next: true }),
                (2, Some("prev")) => Some(Self::SwapMonitorWorkspaces { next: false }),
                _ => None,
            },
            "move-workspace-to-monitor" => match (tokens.len(), tokens.get(1).copied()) {
                (2, Some("next")) => Some(Self::MoveWorkspaceToMonitor { next: true }),
                (2, Some("prev")) => Some(Self::MoveWorkspaceToMonitor { next: false }),
                _ => None,
            },
            "resize" => {
                let mut dw = 0.0f32;
                let mut dh = 0.0f32;
                let mut i = 1;
                while i + 1 < tokens.len() {
                    let val_str = tokens[i + 1].trim_end_matches('%');
                    let val = val_str.parse::<f32>().ok()?;
                    if !val.is_finite() {
                        return None;
                    }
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
            "resize-edge" => {
                let mut dx = 0.0f32;
                let mut dy = 0.0f32;
                let mut i = 1;
                while i + 1 < tokens.len() {
                    let val_str = tokens[i + 1].trim_end_matches('%');
                    let val = val_str.parse::<f32>().ok()?;
                    match tokens[i] {
                        "--x" => dx = val,
                        "--y" => dy = val,
                        _ => {}
                    }
                    i += 2;
                }
                if (dx.is_finite() && dx.abs() > f32::EPSILON)
                    || (dy.is_finite() && dy.abs() > f32::EPSILON)
                {
                    Some(Self::ResizeEdge {
                        dx_pct: dx,
                        dy_pct: dy,
                    })
                } else {
                    None
                }
            }
            "toggle-tiling-direction" => Some(Self::ToggleTilingDir),
            "toggle-floating" => Some(Self::ToggleFloating {
                centered: tokens.contains(&"--centered"),
            }),
            "snap" => (tokens.len() == 2)
                .then(|| SnapPreset::parse(tokens[1]))
                .flatten()
                .map(Self::SnapFloating),
            "toggle-tiling" => Some(Self::SetTiling),
            "toggle-fullscreen" => Some(Self::ToggleFullscreen),
            "toggle-minimized" => Some(Self::ToggleMinimized),
            "toggle-sticky" => Some(Self::ToggleSticky),
            "opacity" => parse_opacity_cmd(tokens.get(1).copied(), tokens.len()),
            "toggle-topmost" => Some(Self::ToggleTopmost),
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
            "toggle-desktop" => Some(Self::ToggleDesktop),
            "toggle-scratchpad" => Some(Self::ToggleScratchpad),
            "move-to-scratchpad" => Some(Self::MoveToScratchpad),
            "scratchpad-toggle" => {
                let name = tokens.get(1)?.trim();
                (!name.is_empty()).then(|| Self::ToggleNamedScratchpad(name.to_string()))
            }
            "mark-set" => match tokens.get(1) {
                Some(tok) => parse_mark_char(tok).map(Self::MarkSet),
                None => Some(Self::EnterMarkMode { jump: false }),
            },
            "mark-jump" => match tokens.get(1) {
                Some(tok) => parse_mark_char(tok).map(Self::MarkJump),
                None => Some(Self::EnterMarkMode { jump: true }),
            },
            "mark-clear" => parse_mark_char(tokens.get(1)?).map(Self::MarkClear),
            "cycle-layout" => Some(Self::CycleLayout),
            "set-layout" => Some(Self::SetLayout(tokens.get(1)?.to_string())),
            "swap-master" => Some(Self::SwapMaster),
            "merge" => {
                if tokens.get(1) == Some(&"--direction") {
                    Some(Self::MergeDirection(parse_dir(tokens.get(2)?)?))
                } else {
                    None
                }
            }
            "balance-tree" => Some(Self::BalanceTree),
            "save-layout" => (tokens.len() == 2)
                .then(|| session::validate_layout_name(tokens[1]))
                .flatten()
                .map(Self::SaveLayout),
            "load-layout" => (tokens.len() == 2)
                .then(|| session::validate_layout_name(tokens[1]))
                .flatten()
                .map(Self::LoadLayout),
            "rename-workspace" => {
                if tokens.get(1) == Some(&"--clear") {
                    Some(Self::RenameWorkspace(None))
                } else {
                    let label: String = tokens[1..]
                        .iter()
                        .map(|t| t.trim())
                        .filter(|t| !t.is_empty())
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(24)
                        .collect();
                    if label.is_empty() {
                        None
                    } else {
                        Some(Self::RenameWorkspace(Some(label)))
                    }
                }
            }
            "open-wallpapers" => Some(Self::OpenWallpapers),
            "open-palette" => Some(Self::OpenPalette),
            "open-cheatsheet" => Some(Self::OpenCheatsheet),
            "open-notes" => Some(Self::OpenNotes),
            "open-overview" => Some(Self::OpenOverview),
            "open-clipboard" => Some(Self::OpenClipboard),
            "open-quick-settings" => Some(Self::OpenQuickSettings),
            "open-switcher" => Some(Self::OpenSwitcher),
            "pick-color" => match tokens.len() {
                1 => Some(Self::PickColor { rgb: false }),
                2 if tokens[1] == "--rgb" => Some(Self::PickColor { rgb: true }),
                _ => None,
            },
            "audio-next-output" => (tokens.len() == 1).then_some(Self::CycleAudioOutput),
            "audio-toggle-mute" => (tokens.len() == 1).then_some(Self::ToggleMute),
            "audio-toggle-mic-mute" => (tokens.len() == 1).then_some(Self::ToggleMicMute),
            "media-toggle" => (tokens.len() == 1).then_some(Self::MediaToggle),
            "media-next" => (tokens.len() == 1).then_some(Self::MediaNext),
            "media-prev" => (tokens.len() == 1).then_some(Self::MediaPrev),
            "brightness" => {
                parse_percent_arg(tokens.get(1).copied(), tokens.len()).map(|(rel, v)| {
                    if rel {
                        Self::AdjustBrightness(v)
                    } else {
                        Self::SetBrightness(v as u8)
                    }
                })
            }
            "volume" => parse_percent_arg(tokens.get(1).copied(), tokens.len()).map(|(rel, v)| {
                if rel {
                    Self::AdjustVolume(v)
                } else {
                    Self::SetVolume(v as u8)
                }
            }),
            "toggle-caffeine" => (tokens.len() == 1).then_some(Self::ToggleCaffeine),
            "toggle-dnd" => (tokens.len() == 1).then_some(Self::ToggleDnd),
            "toggle-bluetooth" => (tokens.len() == 1).then_some(Self::ToggleBluetooth),
            "toggle-theme" => (tokens.len() == 1).then_some(Self::ToggleTheme),
            "screenshot" => (tokens.len() == 1).then_some(Self::Screenshot),
            "open-notifications" => (tokens.len() == 1).then_some(Self::OpenNotifications),
            "open-settings" => (tokens.len() == 1).then_some(Self::OpenSettings),
            "lock-workstation" => (tokens.len() == 1).then_some(Self::LockWorkstation),
            "power-plan-next" => (tokens.len() == 1).then_some(Self::CyclePowerPlan),
            "wallpaper-next" => (tokens.len() == 1).then_some(Self::NextWallpaper),
            "wallpaper-random" => (tokens.len() == 1).then_some(Self::RandomWallpaper),
            "glass-variant-next" => (tokens.len() == 1).then_some(Self::CycleGlassVariant),
            "glass-appearance-next" => (tokens.len() == 1).then_some(Self::CycleGlassAppearance),
            "theme-next" => (tokens.len() == 1).then_some(Self::CycleTheme),
            "lang-toggle" => (tokens.len() == 1).then_some(Self::ToggleLanguage),
            "open-calendar" => (tokens.len() == 1).then_some(Self::OpenCalendar),
            "open-control" => (tokens.len() == 1).then_some(Self::OpenControl),
            "open-system" => (tokens.len() == 1).then_some(Self::OpenSystem),
            "open-media" => (tokens.len() == 1).then_some(Self::OpenMedia),
            "close-popup" => (tokens.len() == 1).then_some(Self::ClosePopup),
            "refresh-state" => (tokens.len() == 1).then_some(Self::RefreshState),
            "switch-windows" => (tokens.len() == 1).then_some(Self::SwitchWindows),
            "open-config" => (tokens.len() == 1).then_some(Self::OpenConfig),
            "toggle-bar-autohide" => (tokens.len() == 1).then_some(Self::ToggleBarAutohide),
            "launch-startup" => (tokens.len() == 1).then_some(Self::LaunchStartupApps),
            "terminal" => Some(Self::ShellExec("__TERMINAL__".into())),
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

fn parse_opacity_cmd(arg: Option<&str>, token_count: usize) -> Option<WmCommand> {
    if token_count != 2 {
        return None;
    }
    let raw = arg?.trim();
    if raw.eq_ignore_ascii_case("toggle") {
        return Some(WmCommand::ToggleOpacity);
    }
    let cleaned = raw.strip_suffix('%').unwrap_or(raw);
    if cleaned.starts_with('+') || cleaned.starts_with('-') {
        let delta = cleaned.parse::<i16>().ok()?;
        if delta == 0 {
            return None;
        }
        return Some(WmCommand::AdjustOpacity(delta.clamp(-70, 70)));
    }
    let pct = cleaned.parse::<u16>().ok()?;
    (30..=100)
        .contains(&pct)
        .then_some(WmCommand::SetOpacity(pct as u8))
}

/// Parses `<0..=100>` or `<+N|-N>` (with optional trailing `%`), returning `(is_relative, value)`.
fn parse_percent_arg(arg: Option<&str>, token_count: usize) -> Option<(bool, i16)> {
    if token_count != 2 {
        return None;
    }
    let raw = arg?.trim();
    let cleaned = raw.strip_suffix('%').unwrap_or(raw);
    if cleaned.starts_with('+') || cleaned.starts_with('-') {
        let delta = cleaned.parse::<i16>().ok()?;
        return (delta != 0 && (-100..=100).contains(&delta)).then_some((true, delta));
    }
    let pct = cleaned.parse::<u16>().ok()?;
    (pct <= 100).then_some((false, pct as i16))
}

/// Computes the target display brightness (`0..=100`), returning `None` if a relative
/// adjustment cannot be applied because the current brightness is unknown.
pub fn resolve_brightness_target(current: Option<u8>, cmd: &WmCommand) -> Option<u8> {
    match *cmd {
        WmCommand::SetBrightness(v) => Some(v.min(100)),
        WmCommand::AdjustBrightness(delta) => resolve_percent_delta(current?, delta),
        _ => None,
    }
}

/// Computes the target master audio volume (`0..=100`), returning `None` if a relative
/// adjustment cannot be applied because the current volume is unknown.
pub fn resolve_volume_target(current: Option<u8>, cmd: &WmCommand) -> Option<u8> {
    match *cmd {
        WmCommand::SetVolume(v) => Some(v.min(100)),
        WmCommand::AdjustVolume(delta) => resolve_percent_delta(current?, delta),
        _ => None,
    }
}

fn resolve_percent_delta(current: u8, delta: i16) -> Option<u8> {
    let base = i16::from(current);
    Some((base + delta.clamp(-100, 100)).clamp(0, 100) as u8)
}

fn parse_mark_char(s: &str) -> Option<char> {
    let mut chars = s.trim().chars();
    let ch = chars.next()?;
    if chars.next().is_some() || !ch.is_ascii_alphabetic() {
        return None;
    }
    Some(ch.to_ascii_lowercase())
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
pub struct WmSender(win32::BuiltinWmSender);

impl WmSender {
    pub fn spawn(state: Arc<AppState>) -> Self {
        Self(win32::spawn(state))
    }

    pub fn from_builtin(b: win32::BuiltinWmSender) -> Self {
        Self(b)
    }

    pub fn send(&self, subcommand: impl Into<String>) {
        let s = subcommand.into();
        if let Some(cmd) = WmCommand::parse(&s) {
            self.0.send(cmd);
        }
    }

    pub fn send_cmd(&self, cmd: WmCommand) {
        self.0.send(cmd);
    }

    pub fn shutdown(&self) {
        self.0.shutdown();
    }
}
