use crate::config::WmConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuleAction {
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

/// Case-insensitive wildcard matcher supporting `*` (zero or more chars)
/// without pulling in an external regex dependency.
pub fn matches_pattern(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_ascii_lowercase().chars().collect();
    let t: Vec<char> = text.to_ascii_lowercase().chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let mut star_pi: Option<usize> = None;
    let mut star_ti = 0usize;

    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

fn contains_ci(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

fn equals_any_ci(value: &str, list: &[&str]) -> bool {
    list.iter().any(|item| value.eq_ignore_ascii_case(item))
}

fn strip_exe(name: &str) -> &str {
    name.strip_suffix(".exe")
        .or_else(|| name.strip_suffix(".EXE"))
        .unwrap_or(name)
}

/// Evaluates built-in + user window rules matching `presets/glazewm/config.yaml`
/// plus common IME and shell overlays.
pub fn evaluate_rules(info: &WindowMatchInfo<'_>, cfg: &WmConfig) -> RuleAction {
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

    if matches_pattern("PowerToys.*", proc_base) {
        return RuleAction::Ignore;
    }

    // Shell / system window classes that should never be tiled.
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
            "FrostBar",
            "FrostBarPopup",
            "FrostBarTooltip",
            "FrostBarBorder",
            "FrostBarIpc",
            "FrostBarWm",
        ],
    ) {
        return RuleAction::Ignore;
    }

    // Picture-in-Picture windows in Chromium / Firefox.
    if (equals_any_ci(cls, &["Chrome_WidgetWin_1", "MozillaDialogClass"]))
        && (contains_ci(title, "picture-in-picture") || contains_ci(title, "picture in picture"))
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
        && (contains_ci(title, "Calculator") || contains_ci(title, "Settings"))
    {
        return RuleAction::Floating;
    }

    RuleAction::Tiling
}
