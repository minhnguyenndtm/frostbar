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
) -> Option<(RuleMatch, u32, String, String, Rect)> {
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

    Some((rule, pid, title, proc_name, rect))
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
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
    }
    if let Some((exe, args)) = cmd.split_once(char::is_whitespace) {
        if !cmd.starts_with(r"\\") && !has_exe_extension(exe) {
            // Handle unquoted paths with spaces like `C:\Program Files\App\app.exe --flag`.
            let lower = cmd.to_ascii_lowercase();
            let mut best: Option<usize> = None;
            for ext in [".exe", ".bat", ".cmd", ".com", ".lnk"] {
                let mut offset = 0;
                while let Some(pos) = lower[offset..].find(ext) {
                    let end = offset + pos + ext.len();
                    let at_boundary = cmd
                        .as_bytes()
                        .get(end)
                        .is_none_or(|b| b.is_ascii_whitespace());
                    if at_boundary {
                        best = Some(best.map_or(end, |cur| cur.min(end)));
                        break;
                    }
                    offset = end;
                }
            }
            if let Some(end) = best {
                return (cmd[..end].to_string(), cmd[end..].trim().to_string());
            }
        }
        (exe.to_string(), args.trim().to_string())
    } else {
        (cmd.to_string(), String::new())
    }
}

fn has_exe_extension(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    [".exe", ".bat", ".cmd", ".com", ".lnk"]
        .iter()
        .any(|ext| lower.ends_with(ext))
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

pub(super) fn is_alt_down() -> bool {
    unsafe { GetAsyncKeyState(VK_MENU.0 as i32) < 0 }
}

pub(super) fn is_left_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 }
}

pub(super) fn is_right_button_down() -> bool {
    unsafe { GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0 }
}

pub(super) fn is_frostbar_class(cls: &str) -> bool {
    cls.as_bytes()
        .get(..8)
        .is_some_and(|p| p.eq_ignore_ascii_case(b"frostbar"))
}

pub(super) fn is_shell_or_frostbar_class(cls: &str) -> bool {
    is_frostbar_class(cls)
        || cls.eq_ignore_ascii_case("Progman")
        || cls.eq_ignore_ascii_case("WorkerW")
        || cls.eq_ignore_ascii_case("Shell_TrayWnd")
        || cls.eq_ignore_ascii_case("Shell_SecondaryTrayWnd")
}

pub(super) fn window_under_cursor(cursor: (i32, i32)) -> Option<isize> {
    let pt = POINT {
        x: cursor.0,
        y: cursor.1,
    };
    let hit = unsafe { WindowFromPoint(pt) };
    if hit.0.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(hit, GA_ROOT) };
    if root.0.is_null() {
        return None;
    }
    let cls = get_window_class(root);
    if is_shell_or_frostbar_class(&cls) {
        return None;
    }
    Some(root.0 as isize)
}

pub const FFM_DEBOUNCE: Duration = Duration::from_millis(80);
pub const ALT_DRAG_THRESHOLD_PX: i32 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfmInputs {
    pub enabled: bool,
    pub paused: bool,
    pub popup_open: bool,
    pub in_movesize: bool,
    pub alt_drag_active: bool,
    pub mouse_button_down: bool,
    pub any_fullscreen: bool,
    pub cursor_moved: bool,
    pub hover_hwnd: Option<isize>,
    pub focused_hwnd: Option<isize>,
    pub is_managed_hover: bool,
    pub is_hover_displayed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FfmStep {
    pub next_pending: Option<(isize, Instant)>,
    pub focus_hwnd: Option<isize>,
}

/// Pure debounced Focus-Follows-Mouse decision step.
pub fn ffm_step(inp: FfmInputs, pending: Option<(isize, Instant)>, now: Instant) -> FfmStep {
    if !inp.enabled
        || inp.paused
        || inp.popup_open
        || inp.in_movesize
        || inp.alt_drag_active
        || inp.mouse_button_down
        || inp.any_fullscreen
        || !inp.is_managed_hover
        || !inp.is_hover_displayed
    {
        return FfmStep {
            next_pending: None,
            focus_hwnd: None,
        };
    }
    let Some(target) = inp.hover_hwnd else {
        return FfmStep {
            next_pending: None,
            focus_hwnd: None,
        };
    };
    if inp.focused_hwnd == Some(target) {
        return FfmStep {
            next_pending: None,
            focus_hwnd: None,
        };
    }
    match pending {
        Some((hwnd, since)) if hwnd == target => {
            if now.duration_since(since) >= FFM_DEBOUNCE {
                FfmStep {
                    next_pending: None,
                    focus_hwnd: Some(target),
                }
            } else {
                FfmStep {
                    next_pending: Some((hwnd, since)),
                    focus_hwnd: None,
                }
            }
        }
        _ if inp.cursor_moved => FfmStep {
            next_pending: Some((target, now)),
            focus_hwnd: None,
        },
        _ => FfmStep {
            next_pending: None,
            focus_hwnd: None,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AltDragKind {
    Move,
    Resize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AltDragState {
    pub hwnd: isize,
    pub kind: AltDragKind,
    pub start_cursor: (i32, i32),
    pub start_rect: Rect,
    pub last_rect: Rect,
    pub min_size: (i32, i32),
    pub activated: bool,
    pub focus_established: bool,
}

pub fn alt_drag_start_kind(
    enabled: bool,
    paused: bool,
    popup_open: bool,
    alt_down: bool,
    left_down: bool,
    right_down: bool,
) -> Option<AltDragKind> {
    if !enabled || paused || popup_open || !alt_down {
        return None;
    }
    if left_down {
        Some(AltDragKind::Move)
    } else if right_down {
        Some(AltDragKind::Resize)
    } else {
        None
    }
}

pub fn alt_drag_can_start(kind: AltDragKind, mode: WindowMode) -> bool {
    match kind {
        AltDragKind::Move => matches!(mode, WindowMode::Tiling | WindowMode::Floating(_)),
        AltDragKind::Resize => matches!(mode, WindowMode::Floating(_)),
    }
}

pub fn alt_drag_exceeded_threshold(start: (i32, i32), cur: (i32, i32)) -> bool {
    (cur.0 - start.0).abs() >= ALT_DRAG_THRESHOLD_PX
        || (cur.1 - start.1).abs() >= ALT_DRAG_THRESHOLD_PX
}

pub fn compute_alt_drag_rect(
    kind: AltDragKind,
    start_cursor: (i32, i32),
    start_rect: Rect,
    min_size: (i32, i32),
    cursor: (i32, i32),
) -> Rect {
    let dx = cursor.0 - start_cursor.0;
    let dy = cursor.1 - start_cursor.1;
    match kind {
        AltDragKind::Move => Rect {
            left: start_rect.left + dx,
            top: start_rect.top + dy,
            right: start_rect.right + dx,
            bottom: start_rect.bottom + dy,
        },
        AltDragKind::Resize => {
            let min_w = min_size.0.max(120);
            let min_h = min_size.1.max(80);
            let w = (start_rect.width() + dx).max(min_w);
            let h = (start_rect.height() + dy).max(min_h);
            Rect {
                left: start_rect.left,
                top: start_rect.top,
                right: start_rect.left + w,
                bottom: start_rect.top + h,
            }
        }
    }
}

pub fn alt_drag_should_continue(
    enabled: bool,
    paused: bool,
    popup_open: bool,
    alt_down: bool,
    button_down: bool,
    focus_lost: bool,
) -> bool {
    enabled && !paused && !popup_open && alt_down && button_down && !focus_lost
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

/// Window placement TTL for apps spawned from `wm.startup_apps`.
pub const STARTUP_LAUNCH_TTL: Duration = Duration::from_secs(10);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingStartupLaunch {
    pub process: String,
    pub workspace: String,
    pub launched_at: Instant,
}

pub use crate::core::config::normalize_process_stem;

/// Resolves the normalized process stem for a startup app entry, preferring `process`
/// and falling back to the executable name parsed from `command`.
pub fn startup_app_process_name(entry: &crate::core::config::StartupAppConfig) -> Option<String> {
    if let Some(ref proc_name) = entry.process {
        let stem = normalize_process_stem(proc_name);
        if !stem.is_empty() {
            return Some(stem);
        }
    }
    let (exe, _) = split_command_line(entry.command.trim());
    let stem = normalize_process_stem(&exe);
    (!stem.is_empty()).then_some(stem)
}

/// Returns `true` when a non-scratchpad managed window matching `entry` is already open
/// in `entry.workspace`.
pub fn startup_app_already_running(
    tree: &WmTree,
    entry: &crate::core::config::StartupAppConfig,
) -> bool {
    let target_ws = entry.workspace.trim();
    if target_ws.is_empty() || crate::wm::tree::is_desk_name(target_ws) {
        return false;
    }
    let Some(target_proc) = startup_app_process_name(entry) else {
        return false;
    };
    tree.windows.values().any(|win| {
        !tree.is_in_any_scratchpad(win.hwnd)
            && win.workspace_id == target_ws
            && normalize_process_stem(&win.process_name) == target_proc
    })
}

/// Removes pending startup workspace assignments older than [`STARTUP_LAUNCH_TTL`].
pub fn prune_expired_startup_launches(pending: &mut Vec<PendingStartupLaunch>, now: Instant) {
    pending.retain(|p| {
        !now.checked_duration_since(p.launched_at)
            .is_some_and(|age| age > STARTUP_LAUNCH_TTL)
    });
}

/// Claims the first unexpired pending target workspace matching `process_name` (FIFO).
pub fn claim_pending_startup_workspace(
    pending: &mut Vec<PendingStartupLaunch>,
    process_name: &str,
    now: Instant,
) -> Option<String> {
    prune_expired_startup_launches(pending, now);
    let stem = normalize_process_stem(process_name);
    if stem.is_empty() {
        return None;
    }
    let idx = pending.iter().position(|p| {
        p.process == stem && !p.workspace.is_empty() && !crate::wm::tree::is_desk_name(&p.workspace)
    })?;
    Some(pending.remove(idx).workspace)
}

/// Plans which startup app commands to spawn, skipping entries already running in their
/// target workspace or already queued for the same `(process, workspace)`, and records
/// pending workspace assignments for the commands to be launched.
pub fn plan_startup_launches(
    tree: &WmTree,
    entries: &[crate::core::config::StartupAppConfig],
    pending: &mut Vec<PendingStartupLaunch>,
    only_auto: bool,
    now: Instant,
) -> Vec<String> {
    prune_expired_startup_launches(pending, now);
    let mut commands = Vec::new();
    for entry in entries {
        if only_auto && !entry.launch_on_startup {
            continue;
        }
        let cmd = entry.command.trim();
        let ws = entry.workspace.trim();
        if cmd.is_empty() || ws.is_empty() || crate::wm::tree::is_desk_name(ws) {
            continue;
        }
        if startup_app_already_running(tree, entry) {
            continue;
        }
        let proc_stem = startup_app_process_name(entry);
        if let Some(ref proc) = proc_stem {
            if pending
                .iter()
                .any(|p| p.process == *proc && p.workspace == ws)
            {
                continue;
            }
            pending.push(PendingStartupLaunch {
                process: proc.clone(),
                workspace: ws.to_string(),
                launched_at: now,
            });
        }
        commands.push(cmd.to_string());
    }
    commands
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

    #[test]
    fn shell_or_frostbar_class_handles_multibyte_utf8() {
        assert!(super::is_shell_or_frostbar_class("FrostBarPopup"));
        assert!(super::is_shell_or_frostbar_class("frostbar"));
        assert!(super::is_shell_or_frostbar_class("Progman"));
        assert!(!super::is_shell_or_frostbar_class("ééééé"));
        assert!(!super::is_shell_or_frostbar_class("abcdefgếx"));
        assert!(!super::is_shell_or_frostbar_class("Notepad"));
    }
}
