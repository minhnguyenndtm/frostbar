use super::*;

pub(super) fn focus_window_reliable(hwnd: HWND) {
    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return;
        }
        if SetForegroundWindow(hwnd).as_bool() && GetForegroundWindow() == hwnd {
            return;
        }
        let cur_tid = GetCurrentThreadId();
        let fg = GetForegroundWindow();
        let fg_tid = if !fg.0.is_null() {
            GetWindowThreadProcessId(fg, None)
        } else {
            0
        };
        let target_tid = GetWindowThreadProcessId(hwnd, None);

        let attach_fg =
            fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
        let attach_target = target_tid != 0
            && target_tid != cur_tid
            && target_tid != fg_tid
            && AttachThreadInput(cur_tid, target_tid, true).as_bool();

        let _ = BringWindowToTop(hwnd);
        let _ = SetForegroundWindow(hwnd);

        if attach_target {
            let _ = AttachThreadInput(cur_tid, target_tid, false);
        }
        if attach_fg {
            let _ = AttachThreadInput(cur_tid, fg_tid, false);
        }
    }
}

pub(super) fn rect_to_wm(r: RECT) -> Rect {
    Rect {
        left: r.left,
        top: r.top,
        right: r.right,
        bottom: r.bottom,
    }
}

pub(super) fn get_window_class(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
    }
}

pub(super) fn get_window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
    }
}

pub(super) fn get_process_name(hwnd: HWND) -> (u32, String) {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == 0 {
        return (0, String::new());
    }
    let Ok(proc_h) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return (pid, String::new());
    };
    let mut buf = [0u16; 520];
    let mut size = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(
            proc_h,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    };
    let _ = unsafe { CloseHandle(proc_h) };
    if ok.is_err() || size == 0 {
        return (pid, String::new());
    }
    let full = OsString::from_wide(&buf[..(size as usize).min(buf.len())]);
    let name = full
        .to_string_lossy()
        .rsplit('\\')
        .next()
        .unwrap_or("")
        .to_string();
    (pid, name)
}

pub(super) fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr.is_ok() && cloaked != 0
}

pub(super) fn extended_frame_rect(hwnd: HWND) -> Option<RECT> {
    let mut frame = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr.is_ok() && frame.right > frame.left && frame.bottom > frame.top {
        Some(frame)
    } else {
        let mut wr = RECT::default();
        if unsafe { GetWindowRect(hwnd, &mut wr) }.is_ok()
            && wr.right > wr.left
            && wr.bottom > wr.top
        {
            Some(wr)
        } else {
            None
        }
    }
}

pub(super) fn invisible_frame_insets(hwnd: HWND) -> (i32, i32, i32, i32) {
    let mut wr = RECT::default();
    if unsafe { GetWindowRect(hwnd, &mut wr) }.is_err() {
        return (0, 0, 0, 0);
    }
    let mut frame = RECT::default();
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
    };
    if hr.is_err() {
        return (0, 0, 0, 0);
    }
    (
        (frame.left - wr.left).clamp(-24, 24),
        (frame.top - wr.top).clamp(-24, 24),
        (wr.right - frame.right).clamp(-24, 24),
        (wr.bottom - frame.bottom).clamp(-24, 24),
    )
}

pub(super) fn query_min_track_size(hwnd: HWND) -> Option<(i32, i32)> {
    let mut mmi = MINMAXINFO::default();
    let mut result: usize = 0;
    // Short timeout avoids stalling the WM thread on hung or UIPI-protected windows.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETMINMAXINFO,
            WPARAM(0),
            LPARAM(&mut mmi as *mut MINMAXINFO as isize),
            SMTO_ABORTIFHUNG,
            50,
            Some(&mut result),
        )
    };
    if ok.0 == 0 || (mmi.ptMinTrackSize.x <= 0 && mmi.ptMinTrackSize.y <= 0) {
        return None;
    }
    let (li, ti, ri, bi) = invisible_frame_insets(hwnd);
    Some((
        (mmi.ptMinTrackSize.x - li - ri).max(0),
        (mmi.ptMinTrackSize.y - ti - bi).max(0),
    ))
}

/// Returns an updated `(min_w, min_h)` when an actual frame exceeds its requested cell
/// (from a fresh `WM_GETMINMAXINFO` or a position-accepted Win32 clamp).
pub(super) fn detect_clamped_min_size(
    requested: Rect,
    actual: Rect,
    current_min: (i32, i32),
    queried_min: Option<(i32, i32)>,
) -> Option<(i32, i32)> {
    let mut next = current_min;
    if let Some((qw, qh)) = queried_min {
        next = (next.0.max(qw), next.1.max(qh));
    }
    let pos_accepted =
        (actual.left - requested.left).abs() <= 2 && (actual.top - requested.top).abs() <= 2;
    if pos_accepted {
        if actual.width() > requested.width() + 2 {
            next.0 = next.0.max(actual.width());
        }
        if actual.height() > requested.height() + 2 {
            next.1 = next.1.max(actual.height());
        }
    }
    (next != current_min).then_some(next)
}

pub(super) fn query_corner_radius(hwnd: HWND) -> Option<f32> {
    // DWM_WINDOW_CORNER_PREFERENCE: 0=Default, 1=DoNotRound, 2=Round, 3=RoundSmall
    let mut pref: u32 = 0;
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &mut pref as *mut u32 as *mut _,
            std::mem::size_of::<u32>() as u32,
        )
    };
    if hr.is_err() {
        return None;
    }
    match pref {
        1 => Some(0.0),
        2 => Some(8.0),
        3 => Some(4.0),
        _ => None,
    }
}

pub(super) fn current_monitors() -> Vec<MonitorRect> {
    let mut list: Vec<MonitorRect> = enum_monitors()
        .into_iter()
        .map(|m| MonitorRect {
            id: m.device_name.clone(),
            device_name: m.device_name,
            rect: Rect {
                left: m.left,
                top: m.top,
                right: m.right,
                bottom: m.bottom,
            },
            dpi: m.dpi,
            is_primary: m.is_primary,
        })
        .collect();
    list.sort_by_key(|m| (m.rect.left, m.rect.top));
    list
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
    unsafe {
        if !IsWindow(hwnd).as_bool() || !IsWindowVisible(hwnd).as_bool() {
            return None;
        }
        style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        if (style & WS_CHILD.0) != 0 {
            return None;
        }
        let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if (ex_style & (WS_EX_TOPMOST.0 | WS_EX_NOACTIVATE.0)) != 0 {
            return None;
        }
        let is_tool = (ex_style & WS_EX_TOOLWINDOW.0) != 0;
        let is_app = (ex_style & WS_EX_APPWINDOW.0) != 0;
        if is_tool && !is_app {
            return None;
        }
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
        if !owner.0.is_null() && !is_app {
            return None;
        }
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
    if rule.action == RuleAction::Tiling && !rule.fullscreen && (style & WS_THICKFRAME.0) == 0 {
        rule.action = RuleAction::Floating;
    }

    let rect = extended_frame_rect(hwnd)
        .map(rect_to_wm)
        .unwrap_or_default();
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
// Not yet wired into the EVENT_OBJECT_NAMECHANGE handler; remove once it is.
#[allow(dead_code)]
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
