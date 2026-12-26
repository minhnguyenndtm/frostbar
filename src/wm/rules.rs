use crate::core::config::{WindowRule, WmConfig};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RuleAction {
    #[default]
    Tiling,
    Floating,
    Ignore,
}

#[derive(Clone, Debug, Default)]
pub struct WindowMatchInfo<'a> {
    pub process: &'a str,
    pub class: &'a str,
    pub title: &'a str,
}

/// Full outcome of rule evaluation for one window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RuleMatch {
    pub action: RuleAction,
    pub workspace: Option<String>,
    pub centered: bool,
    pub size: Option<(i32, i32)>,
    pub fullscreen: bool,
    pub border: Option<bool>,
    pub sticky: bool,
}

/// Case-insensitive wildcard matcher supporting `*` (zero or more chars) in linear time
/// without pulling in an external regex dependency.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    let p = pattern.to_lowercase();
    let t = text.to_lowercase();
    let mut parts = p.split('*');
    let first = parts.next().unwrap_or("");
    let Some(last) = parts.next_back() else {
        // No `*` present in pattern.
        return t == first;
    };
    let Some(rest) = t.strip_prefix(first) else {
        return false;
    };
    let Some(mut mid) = rest.strip_suffix(last) else {
        return false;
    };
    for seg in parts {
        if seg.is_empty() {
            continue;
        }
        let Some(idx) = mid.find(seg) else {
            return false;
        };
        mid = &mid[idx + seg.len()..];
    }
    true
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack.to_lowercase().contains(&needle.to_lowercase())
}

fn equals_any_ci(value: &str, list: &[&str]) -> bool {
    list.iter().any(|item| value.eq_ignore_ascii_case(item))
}

fn strip_exe(name: &str) -> &str {
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
}

/// Returns the trimmed field value, or `None` when it is missing or blank.
fn trimmed_field(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|s| !s.is_empty())
}

/// `None` pattern means the field is unconstrained.
fn field_matches(pattern: Option<&str>, text: &str) -> bool {
    match pattern {
        Some(p) => matches_pattern(p, text),
        None => true,
    }
}

/// A user rule matches when every non-empty field matches (AND).
/// A rule with no match fields never matches.
pub fn rule_matches_window(rule: &WindowRule, info: &WindowMatchInfo<'_>) -> bool {
    let process = trimmed_field(&rule.process);
    let class = trimmed_field(&rule.class);
    let title = trimmed_field(&rule.title);
    if process.is_none() && class.is_none() && title.is_none() {
        return false;
    }
    let proc_base = strip_exe(info.process.trim());
    field_matches(process.map(strip_exe), proc_base)
        && field_matches(class, info.class.trim())
        && field_matches(title, info.title.trim())
}

fn user_rule_outcome(rule: &WindowRule) -> RuleMatch {
    let action_name = trimmed_field(&rule.action)
        .unwrap_or("")
        .to_ascii_lowercase();
    let (action, fullscreen) = match action_name.as_str() {
        "ignore" => (RuleAction::Ignore, false),
        "floating" => (RuleAction::Floating, false),
        "fullscreen" => (RuleAction::Tiling, true),
        _ => (RuleAction::Tiling, false),
    };
    let sticky = action != RuleAction::Ignore && rule.sticky == Some(true);
    let action = if sticky && action == RuleAction::Tiling {
        RuleAction::Floating
    } else {
        action
    };
    RuleMatch {
        action,
        workspace: trimmed_field(&rule.workspace).map(str::to_string),
        centered: rule.centered.unwrap_or(false),
        size: rule.width.zip(rule.height),
        fullscreen,
        border: rule.border,
        sticky,
    }
}

/// Evaluates user window rules first (first match wins), then built-in and legacy rules.
pub fn evaluate_rules_detail(info: &WindowMatchInfo<'_>, cfg: &WmConfig) -> RuleMatch {
    if let Some(rule) = cfg.rules.iter().find(|r| rule_matches_window(r, info)) {
        return user_rule_outcome(rule);
    }
    RuleMatch {
        action: legacy_action(info, cfg),
        ..RuleMatch::default()
    }
}

/// Evaluates user window rules and built-in rules, returning only the action.
pub fn evaluate_rules(info: &WindowMatchInfo<'_>, cfg: &WmConfig) -> RuleAction {
    evaluate_rules_detail(info, cfg).action
}

/// Evaluates built-in + legacy user window rules (`extra_ignore_processes`,
/// `extra_floating_processes`) plus common IME and shell overlays.
fn legacy_action(info: &WindowMatchInfo<'_>, cfg: &WmConfig) -> RuleAction {
    let proc_base = strip_exe(info.process.trim());
    let cls = info.class.trim();
    let title = info.title.trim();

    // User extra ignore rules take highest priority.
    if cfg
        .extra_ignore_processes
        .iter()
        .any(|p| matches_pattern(strip_exe(p.trim()), proc_base))
    {
        return RuleAction::Ignore;
    }

    // Core shell / self / companion / IME overlays.
    if equals_any_ci(
        proc_base,
        &[
            "frostbar",
            "glazewm",
            "tacky-borders",
            "zebar",
            "UniKey",
            "UniKeyNT",
            "EVKey64",
            "EVKey32",
            "OpenKey",
            "OpenKey64",
            "OpenKey32",
            "GoTiengViet",
            "ctfmon",
            "ChsIME",
            "ChtIME",
            "InputPersonalization",
            "TabTip",
            "ScreenClippingHost",
            "SnippingTool",
            "TextInputHost",
            "SearchApp",
            "SearchHost",
            "ShellExperienceHost",
            "StartMenuExperienceHost",
            "LockApp",
        ],
    ) {
        return RuleAction::Ignore;
    }

    if matches_pattern("PowerToys.*", proc_base)
        || matches_pattern("OpenKey*", proc_base)
        || matches_pattern("GoTiengViet*", proc_base)
    {
        return RuleAction::Ignore;
    }

    // Shell / system / IME candidate window classes that should never be tiled.
    if equals_any_ci(
        cls,
        &[
            "Progman",
            "WorkerW",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Windows.UI.Core.CoreWindow",
            "XamlExplorerHostIslandWindow",
            "NotifyIconOverflowWindow",
            "DV2ControlHost",
            "IME",
            "MSCTFIME UI",
            "CicMarshalWndClass",
            "CTF.TimListCache",
            "FrostBar",
            "FrostBarPopup",
            "FrostBarTooltip",
            "FrostBarBorder",
            "FrostBarIpc",
            "FrostBarWm",
            "FrostBarOsd",
        ],
    ) || matches_pattern("MSIME*", cls)
        || matches_pattern("Sogou_TSF_*", cls)
    {
        return RuleAction::Ignore;
    }

    // Picture-in-Picture windows in Chromium / Firefox (multi-locale).
    if equals_any_ci(cls, &["Chrome_WidgetWin_1", "MozillaDialogClass"])
        && [
            "picture-in-picture",
            "picture in picture",
            "hình trong hình",
            "bild-im-bild",
            "image dans l'image",
            "imagen en imagen",
            "ピクチャー イン ピクチャー",
            "画中画",
        ]
        .iter()
        .any(|needle| contains_ci(title, needle))
    {
        return RuleAction::Ignore;
    }

    // PowerToys Command Palette
    if title.eq_ignore_ascii_case("Command Palette")
        && cls.eq_ignore_ascii_case("WinUIDesktopWin32WindowClass")
    {
        return RuleAction::Ignore;
    }

    // Microsoft Office secondary / splash / popup windows.
    if proc_base.eq_ignore_ascii_case("EXCEL") && !cls.eq_ignore_ascii_case("XLMAIN") {
        return RuleAction::Ignore;
    }
    if proc_base.eq_ignore_ascii_case("WINWORD") && !cls.eq_ignore_ascii_case("OpusApp") {
        return RuleAction::Ignore;
    }
    if proc_base.eq_ignore_ascii_case("POWERPNT") && !cls.eq_ignore_ascii_case("PPTFrameClass") {
        return RuleAction::Ignore;
    }

    // Explorer progress & dialog windows.
    if proc_base.eq_ignore_ascii_case("explorer")
        && equals_any_ci(cls, &["OperationStatusWindow", "#32770"])
    {
        return RuleAction::Ignore;
    }

    // User extra floating rules.
    if cfg
        .extra_floating_processes
        .iter()
        .any(|p| matches_pattern(strip_exe(p.trim()), proc_base))
    {
        return RuleAction::Floating;
    }

    // Built-in floating utility windows.
    if equals_any_ci(proc_base, &["CalculatorApp", "Taskmgr", "WinRAR", "7zFM"]) {
        return RuleAction::Floating;
    }
    if proc_base.eq_ignore_ascii_case("ApplicationFrameHost")
        && (contains_ci(title, "Calculator")
            || contains_ci(title, "Settings")
            || contains_ci(title, "Máy tính")
            || contains_ci(title, "Cài đặt"))
    {
        return RuleAction::Floating;
    }

    RuleAction::Tiling
}
