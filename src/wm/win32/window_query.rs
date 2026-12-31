use super::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;

pub(super) fn owner_chain_match(hwnd: HWND, targets: &HashSet<isize>) -> Option<isize> {
    let mut cur = hwnd;
    let mut seen = HashSet::new();
    for _ in 0..8 {
        let raw = cur.0 as isize;
        if !seen.insert(raw) {
            return None;
        }
        let next = unsafe { GetWindow(cur, GW_OWNER).ok()? };
        if next.0.is_null() || next == cur {
            return None;
        }
        let next_raw = next.0 as isize;
        if targets.contains(&next_raw) {
            return Some(next_raw);
        }
        cur = next;
    }
    None
}

pub(super) fn find_owned_companions(
    owners: &HashSet<isize>,
    managed: &HashSet<isize>,
) -> HashMap<isize, Vec<isize>> {
    struct Ctx<'a> {
        owners: &'a HashSet<isize>,
        managed: &'a HashSet<isize>,
        found: HashMap<isize, Vec<isize>>,
    }
    unsafe extern "system" fn cb(hwnd: HWND, lp: LPARAM) -> BOOL {
        let ctx = &mut *(lp.0 as *mut Ctx<'_>);
        let raw = hwnd.0 as isize;
        if !IsWindowVisible(hwnd).as_bool() || ctx.managed.contains(&raw) {
            return BOOL(1);
        }
        if let Some(owner) = owner_chain_match(hwnd, ctx.owners) {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok()
                && should_track_owned_companion(
                    &get_window_class(hwnd),
                    rect_to_wm(rect),
                    true,
                    false,
                )
            {
                ctx.found.entry(owner).or_default().push(raw);
            }
        }
        BOOL(1)
    }
    let mut ctx = Ctx {
        owners,
        managed,
        found: HashMap::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.found
}

pub(crate) fn focus_window_reliable(hwnd: HWND) {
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
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
    }
    if pid == std::process::id() {
        let len = unsafe { GetWindowTextW(hwnd, &mut buf) };
        return if len <= 0 {
            String::new()
        } else {
            String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())])
        };
    }
    // Avoid blocking the WM thread indefinitely on hung cross-process windows.
    let mut copied = 0usize;
    let res = unsafe {
        SendMessageTimeoutW(
            hwnd,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG | SMTO_BLOCK,
            50,
            Some(&mut copied),
        )
    };
    if res.0 == 0 || copied == 0 {
        return String::new();
    }
    let max_len = copied.min(buf.len());
    let len = buf[..max_len]
        .iter()
        .position(|&u| u == 0)
        .unwrap_or(max_len);
    String::from_utf16_lossy(&buf[..len])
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

pub(super) fn frame_inset_limit(dpi: u32) -> i32 {
    ((24 * dpi.max(96)) as i32 + 48) / 96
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
    let lim = frame_inset_limit(unsafe { GetDpiForWindow(hwnd) });
    (
        (frame.left - wr.left).clamp(-lim, lim),
        (frame.top - wr.top).clamp(-lim, lim),
        (wr.right - frame.right).clamp(-lim, lim),
        (wr.bottom - frame.bottom).clamp(-lim, lim),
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

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct WindowInspectInfo {
    pub hwnd: isize,
    pub pid: u32,
    pub process: String,
    pub class: String,
    pub title: String,
    pub style: u32,
    pub ex_style: u32,
    pub owner_hwnd: isize,
    pub rect: [i32; 4], // [x, y, width, height]
    pub min_size: Option<(i32, i32)>,
    pub rule_json: String,
}

impl WindowInspectInfo {
    /// Builds a ready-to-paste `wm.rules` JSON snippet for this window.
    pub fn build_rule_json(process: &str, class: &str) -> String {
        let mut map = serde_json::Map::new();
        let proc_trimmed = process.trim();
        let cls_trimmed = class.trim();
        if !proc_trimmed.is_empty() {
            map.insert(
                "process".into(),
                serde_json::Value::String(proc_trimmed.into()),
            );
        }
        if !cls_trimmed.is_empty() {
            map.insert(
                "class".into(),
                serde_json::Value::String(cls_trimmed.into()),
            );
        }
        map.insert(
            "action".into(),
            serde_json::Value::String("floating".into()),
        );
        serde_json::to_string_pretty(&serde_json::Value::Object(map))
            .unwrap_or_else(|_| "{}".into())
    }
}

pub fn inspect_window(raw: isize) -> Option<WindowInspectInfo> {
    if raw == 0 {
        return None;
    }
    let hwnd = HWND(raw as _);
    if !unsafe { IsWindow(hwnd).as_bool() } {
        return None;
    }
    let (pid, process) = get_process_name(hwnd);
    let class = get_window_class(hwnd);
    let title = get_window_title(hwnd);
    let (style, ex_style, owner_hwnd) = unsafe {
        let s = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let ex = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default().0 as isize;
        (s, ex, owner)
    };
    let rect = extended_frame_rect(hwnd)
        .map(|r| [r.left, r.top, r.right - r.left, r.bottom - r.top])
        .unwrap_or([0, 0, 0, 0]);
    let min_size = query_min_track_size(hwnd);
    let rule_json = WindowInspectInfo::build_rule_json(&process, &class);
    Some(WindowInspectInfo {
        hwnd: raw,
        pid,
        process,
        class,
        title,
        style,
        ex_style,
        owner_hwnd,
        rect,
        min_size,
        rule_json,
    })
}
