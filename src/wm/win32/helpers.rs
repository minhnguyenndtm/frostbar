use super::*;

pub fn should_track_owned_companion(
    class_name: &str,
    rect: Rect,
    is_visible: bool,
    is_managed: bool,
) -> bool {
    is_visible
        && !is_managed
        && rect.width() > 0
        && rect.height() > 0
        && ![
            "PseudoConsoleWindow",
            "IME",
            "MSCTFIME UI",
            "Shell_TrayWnd",
            "Shell_SecondaryTrayWnd",
            "Progman",
            "WorkerW",
        ]
        .iter()
        .any(|name| class_name.eq_ignore_ascii_case(name))
        && !class_name.to_ascii_lowercase().starts_with("frostbar")
}

const WS_CAPTION_MASK: u32 = 0x00C0_0000;
const WS_DLGFRAME_MASK: u32 = 0x0040_0000;
const WS_SYSMENU_MASK: u32 = 0x0008_0000;

/// Classifies interactive owned app dialogs (e.g. file pickers, confirm modals)
/// separately from non-interactive shadows/tooltips (`WM-16`).
pub fn is_owned_app_dialog(class_name: &str, style: u32, ex_style: u32, rect: Rect) -> bool {
    if (ex_style & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0)) != 0 {
        return false;
    }
    if rect.width() < 120 || rect.height() < 80 {
        return false;
    }
    if class_name.eq_ignore_ascii_case("#32770") {
        return true;
    }
    (style & WS_CAPTION_MASK) == WS_CAPTION_MASK
        && ((style & WS_DLGFRAME_MASK) != 0 || (style & WS_SYSMENU_MASK) != 0)
}

pub(super) fn evaluate_window_eligibility(
    hwnd: HWND,
    cfg: &WmConfig,
    ignored_uipi: &HashSet<isize>,
) -> Option<(RuleMatch, String, String, Rect)> {
    let raw = hwnd.0 as isize;
    if raw == 0 || ignored_uipi.contains(&raw) {
        return None;
    }
    let style;
    let ex_style;
    let owned_non_app;
    let owner_hwnd;
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if (style & WS_CHILD.0) != 0 {
            return None;
        }
        ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & (WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return None;
        }
        let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
        if is_tool && !is_app {
            return None;
        }
        owner_hwnd = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        owned_non_app = !owner_hwnd.0.is_null() && !is_app;
    }

    if is_cloaked(hwnd) {
        return None;
    }

    let (pid, proc_name) = get_process_name(hwnd);
    if pid == 0 || pid == std::process::id() {
        return None;
    }
    let cls = get_window_class(hwnd);
    let title = get_window_title(hwnd);
    let rect = extended_frame_rect(hwnd)
        .map(rect_to_wm)
        .unwrap_or_default();

    if owned_non_app {
        // Owned app dialogs only enter tree as Floating when explicitly matched by a user rule;
        // otherwise they stay owner-coordinated in `events.rs` (never tiled).
        let (owner_pid, _) = get_process_name(owner_hwnd);
        if owner_pid != pid || !is_owned_app_dialog(&cls, style, ex_style, rect) {
            return None;
        }
        let has_user_rule = cfg.rules.iter().any(|r| {
            crate::wm::rules::rule_matches_window(
                r,
                &WindowMatchInfo {
                    process: &proc_name,
                    class: &cls,
                    title: &title,
                },
            )
        });
        if !has_user_rule {
            return None;
        }
    }

    let mut rule = evaluate_rules_detail(
        &WindowMatchInfo {
            process: &proc_name,
            class: &cls,
            title: &title,
        },
        cfg,
    );
    if rule.action == RuleAction::Ignore {
        return None;
    }
    if owned_non_app && rule.action == RuleAction::Tiling {
        rule.action = RuleAction::Floating;
    }
    if rule.action == RuleAction::Tiling && !rule.fullscreen && (style & WS_THICKFRAME.0) == 0 {
        rule.action = RuleAction::Floating;
    }

    if !unsafe { IsIconic(hwnd).as_bool() } && (rect.width() < 40 || rect.height() < 40) {
        return None;
    }

    Some((rule, title, proc_name, rect))
}

pub(super) fn spawn_shell_exec(command: String) {
    let _ = thread::Builder::new()
        .name("frostbar-exec".into())
        .spawn(move || unsafe {
            let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let trimmed = command.trim();
            let (file, args) = split_command_line(trimmed);
            let file_w: Vec<u16> = file.encode_utf16().chain(std::iter::once(0)).collect();
            let args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
            let params = if args.is_empty() {
                PCWSTR::null()
            } else {
                PCWSTR(args_w.as_ptr())
            };
            let _ = ShellExecuteW(
                HWND::default(),
                w!("open"),
                PCWSTR(file_w.as_ptr()),
                params,
                PCWSTR::null(),
                SW_SHOWNORMAL,
            );
            if com_ok {
                CoUninitialize();
            }
        });
}

pub(super) fn split_command_line(cmd: &str) -> (String, String) {
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    match cmd.split_once(char::is_whitespace) {
        Some((exe, args)) => (exe.to_string(), args.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

/// Returns `true` when Windows auto-activates an off-workspace window as a fallback
/// right after switching to an empty workspace or dismissing an ignored overlay.
pub fn should_ignore_empty_ws_fallback(
    focused_hwnd_is_none: bool,
    win_in_focused_ws: bool,
    in_switch_guard: bool,
    after_overlay: bool,
    cursor_in_window: bool,
    mouse_button_down: bool,
) -> bool {
    if !focused_hwnd_is_none || win_in_focused_ws {
        return false;
    }
    if in_switch_guard && !(cursor_in_window && mouse_button_down) {
        return true;
    }
    after_overlay && !cursor_in_window
}

pub(super) fn cursor_inside_window(hwnd: HWND) -> bool {
    let mut pt = POINT::default();
    if unsafe { GetCursorPos(&mut pt) }.is_err() {
        return false;
    }
    let Some(r) = extended_frame_rect(hwnd) else {
        return false;
    };
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

pub(super) fn any_mouse_button_down() -> bool {
    unsafe {
        GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0
            || GetAsyncKeyState(VK_MBUTTON.0 as i32) < 0
    }
}

pub(super) fn is_task_switcher_class(cls: &str) -> bool {
    cls.eq_ignore_ascii_case("MultitaskingViewFrame")
        || cls.eq_ignore_ascii_case("TaskSwitcherWnd")
        || cls.eq_ignore_ascii_case("XamlExplorerHostIslandWindow")
}

/// Parses a positive unread badge from `(N)`/`[N]` at the start (followed by a space or end)
/// or at the end (preceded by a space) of a window title. Digits only, `N >= 1`.
fn parse_unread_badge(title: &str) -> Option<u32> {
    let parse_digits = |s: &str| -> Option<u32> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse::<u32>().ok().filter(|&n| n >= 1)
    };

    if let Some(first) = title.chars().next() {
        if let Some(close) = match first {
            '(' => Some(')'),
            '[' => Some(']'),
            _ => None,
        } {
            let rest = &title[1..];
            if let Some(end) = rest.find(close) {
                let after = &rest[end + 1..];
                if after.is_empty() || after.starts_with(char::is_whitespace) {
                    if let Some(n) = parse_digits(&rest[..end]) {
                        return Some(n);
                    }
                }
            }
        }
    }

    if let Some(last) = title.chars().last() {
        if let Some(open) = match last {
            ')' => Some('('),
            ']' => Some('['),
            _ => None,
        } {
            let inner = &title[..title.len() - last.len_utf8()];
            if let Some(start) = inner.rfind(open) {
                let before = &inner[..start];
                if before.ends_with(char::is_whitespace) {
                    return parse_digits(&inner[start + open.len_utf8()..]);
                }
            }
        }
    }

    None
}

/// Returns `true` when a window title change signals a new or increased unread badge.
pub fn is_unread_title_change(old: &str, new: &str) -> bool {
    let old = old.trim();
    let new = new.trim();
    if old == new || new.is_empty() {
        return false;
    }
    let Some(new_count) = parse_unread_badge(new) else {
        return false;
    };
    match parse_unread_badge(old) {
        None => true,
        Some(old_count) => new_count > old_count,
    }
}

#[cfg(test)]
mod tests {
    use super::is_unread_title_change;

    #[test]
    fn detects_leading_badge_on_new_unread() {
        assert!(is_unread_title_change("Discord", "(1) Discord"));
    }

    #[test]
    fn detects_trailing_badge_on_new_unread() {
        assert!(is_unread_title_change("Zalo", "Zalo (2)"));
    }

    #[test]
    fn detects_square_bracket_leading_badge() {
        assert!(is_unread_title_change("Mail", "[3] Mail"));
    }

    #[test]
    fn detects_count_increase() {
        assert!(is_unread_title_change("(1) Discord", "(2) Discord"));
    }

    #[test]
    fn rejects_count_decrease() {
        assert!(!is_unread_title_change("(2) Discord", "(1) Discord"));
    }

    #[test]
    fn rejects_unchanged_title() {
        assert!(!is_unread_title_change("(1) Discord", "(1) Discord"));
    }

    #[test]
    fn rejects_zero_badge() {
        assert!(!is_unread_title_change("Foo", "(0) Foo"));
    }

    #[test]
    fn rejects_percent_badge() {
        assert!(!is_unread_title_change("Browser", "(50%) Downloading"));
    }

    #[test]
    fn rejects_empty_strings() {
        assert!(!is_unread_title_change("", ""));
        assert!(!is_unread_title_change("Discord", ""));
        assert!(!is_unread_title_change("", "   "));
    }
}
