use crate::core::config::PaletteSnippet;
use crate::core::i18n::Lang;
use crate::core::state::{AudioDevice, ClipboardEntry, PowerPlan, WmState};
use crate::ui::{PopupKind, PowerOp};
use crate::wm::win32::WindowInspectInfo;
use crate::wm::WmCommand;

pub const MAX_PALETTE_ITEMS: usize = 50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteMode {
    All,
    Windows,
    Commands,
    Workspaces,
    Shell,
    Calc,
    Clipboard,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteAction {
    FocusWindow(isize),
    FocusWorkspace(String),
    WmCmd(WmCommand),
    OpenPopup(PopupKind),
    ShellExec(String),
    RenameWorkspace(Option<String>),
    CopyText(String),
    LaunchApp(std::path::PathBuf),
    SetTheme(String),
    SetGlassVariant(String),
    SetGlassAppearance(String),
    SetAudioOutput(String),
    SetPowerPlan(String),
    SysPower(PowerOp),
    OpenConfig,
    ClearClipboard { include_pinned: bool },
}

#[derive(Default)]
pub struct PaletteContext<'a> {
    pub apps: &'a [crate::core::apps::AppShortcut],
    pub clipboard: &'a [ClipboardEntry],
    pub snippets: &'a [PaletteSnippet],
    pub audio_outputs: &'a [AudioDevice],
    pub power_plans: &'a [PowerPlan],
    pub inspect: Option<&'a WindowInspectInfo>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PaletteEntry {
    pub mode: PaletteMode,
    pub title: String,
    pub subtitle: String,
    pub badge: String,
    pub action: PaletteAction,
    pub score: i32,
    pub match_indices: Vec<usize>,
}

/// `>` = commands, `#` = workspaces, `!` = shell, `=` = calc, `@` = clipboard, otherwise everything.
pub fn parse_query(raw: &str) -> (PaletteMode, &str) {
    let t = raw.trim_start();
    match t.as_bytes().first() {
        Some(b'>') => (PaletteMode::Commands, t[1..].trim()),
        Some(b'#') => (PaletteMode::Workspaces, t[1..].trim()),
        Some(b'!') => (PaletteMode::Shell, t[1..].trim()),
        Some(b'=') => (PaletteMode::Calc, t[1..].trim()),
        Some(b'@') => (PaletteMode::Clipboard, t[1..].trim()),
        _ => (PaletteMode::All, raw.trim()),
    }
}

/// Greedy subsequence match over lowercased Unicode chars.
/// Bonuses: prefix +12, word boundary +8, consecutive +10; penalties: gap -1, surplus length -1 per 2 chars.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<(i32, Vec<usize>)> {
    let q: Vec<char> = query.to_lowercase().chars().collect();
    if q.is_empty() {
        return Some((0, Vec::new()));
    }
    let c: Vec<char> = candidate.to_lowercase().chars().collect();
    let mut score = 0i32;
    let mut indices = Vec::with_capacity(q.len());
    let mut prev: Option<usize> = None;
    let mut qi = 0usize;
    for (ci, &ch) in c.iter().enumerate() {
        if qi < q.len() && ch == q[qi] {
            if ci == 0 {
                score += 12;
            } else if matches!(c[ci - 1], ' ' | '-' | '_' | '/' | '.') {
                score += 8;
            }
            if ci > 0 && prev == Some(ci - 1) {
                score += 10;
            }
            indices.push(ci);
            prev = Some(ci);
            qi += 1;
        } else if qi > 0 && qi < q.len() {
            score -= 1;
        }
    }
    if qi < q.len() {
        return None;
    }
    score -= (c.len() - q.len()) as i32 / 2;
    Some((score, indices))
}

fn push_command(
    out: &mut Vec<PaletteEntry>,
    term: &str,
    lang: Lang,
    title_en: &str,
    title_vi: &str,
    subtitle: &str,
    action: PaletteAction,
) {
    let title = if lang == Lang::Vi { title_vi } else { title_en };
    let matched = fuzzy_score(term, title).or_else(|| {
        if lang == Lang::Vi {
            // Allow typing English command keywords (e.g. `> theme nord`, `> sticky`) in VI UI.
            fuzzy_score(term, title_en).map(|(score, _)| (score, Vec::new()))
        } else {
            None
        }
    });
    if let Some((score, match_indices)) = matched {
        out.push(PaletteEntry {
            mode: PaletteMode::Commands,
            title: title.to_string(),
            subtitle: subtitle.to_string(),
            badge: "CMD".into(),
            action,
            score,
            match_indices,
        });
    }
}

pub fn build_entries(query: &str, wm: &WmState, lang: Lang) -> Vec<PaletteEntry> {
    build_entries_with_extras(query, wm, lang, &[], &[])
}

fn clipboard_preview(entry: &str) -> String {
    let collapsed = entry.split_whitespace().collect::<Vec<_>>().join(" ");
    const MAX_CHARS: usize = 80;
    if collapsed.chars().count() <= MAX_CHARS {
        collapsed
    } else {
        let mut preview: String = collapsed.chars().take(MAX_CHARS - 1).collect();
        preview.push('…');
        preview
    }
}

pub fn build_entries_with_extras(
    query: &str,
    wm: &WmState,
    lang: Lang,
    apps: &[crate::core::apps::AppShortcut],
    clipboard: &[String],
) -> Vec<PaletteEntry> {
    let entries: Vec<ClipboardEntry> = clipboard
        .iter()
        .cloned()
        .map(|text| ClipboardEntry {
            text,
            pinned: false,
        })
        .collect();
    let ctx = PaletteContext {
        apps,
        clipboard: &entries,
        ..Default::default()
    };
    build_entries_full(query, wm, lang, &ctx)
}

fn push_inspect_entries(out: &mut Vec<PaletteEntry>, info: &WindowInspectInfo, lang: Lang) {
    let copy_title = if lang == Lang::Vi {
        "Sao chép JSON wm.rules"
    } else {
        "Copy wm.rules JSON"
    };
    let compact_rule = info
        .rule_json
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: copy_title.into(),
        subtitle: compact_rule,
        badge: "RULE".into(),
        action: PaletteAction::CopyText(info.rule_json.clone()),
        score: i32::MAX,
        match_indices: Vec::new(),
    });
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Process: {} (PID {})", info.process, info.pid),
        subtitle: format!("Class: {}", info.class),
        badge: "PROC".into(),
        action: PaletteAction::CopyText(info.process.clone()),
        score: i32::MAX - 1,
        match_indices: Vec::new(),
    });
    let title_text = if info.title.is_empty() {
        "(empty)".to_string()
    } else {
        info.title.clone()
    };
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Title: {title_text}"),
        subtitle: format!("HWND: 0x{:X} · Owner: 0x{:X}", info.hwnd, info.owner_hwnd),
        badge: "TITLE".into(),
        action: PaletteAction::CopyText(info.title.clone()),
        score: i32::MAX - 2,
        match_indices: Vec::new(),
    });
    let min_str = match info.min_size {
        Some((mw, mh)) => format!("{mw}x{mh}"),
        None => "none".into(),
    };
    let geom = format!(
        "{},{} {}x{} · Min: {}",
        info.rect[0], info.rect[1], info.rect[2], info.rect[3], min_str
    );
    out.push(PaletteEntry {
        mode: PaletteMode::Commands,
        title: format!("Rect: {geom}"),
        subtitle: format!(
            "Style: 0x{:08X} · ExStyle: 0x{:08X}",
            info.style, info.ex_style
        ),
        badge: "GEOM".into(),
        action: PaletteAction::CopyText(geom),
        score: i32::MAX - 3,
        match_indices: Vec::new(),
    });
}

pub fn build_entries_full(
    query: &str,
    wm: &WmState,
    lang: Lang,
    ctx: &PaletteContext<'_>,
) -> Vec<PaletteEntry> {
    let (mode, term) = parse_query(query);
    let mut out: Vec<PaletteEntry> = Vec::new();
    match mode {
        PaletteMode::Calc => {
            if let Some(result) = crate::core::calc::eval_expr(term) {
                out.push(PaletteEntry {
                    mode: PaletteMode::Calc,
                    title: format!("= {result}"),
                    subtitle: if lang == Lang::Vi {
                        "Enter để sao chép"
                    } else {
                        "Enter to copy"
                    }
                    .into(),
                    badge: "CALC".into(),
                    action: PaletteAction::CopyText(result),
                    score: 0,
                    match_indices: Vec::new(),
                });
            }
        }
        PaletteMode::Clipboard => {
            for (idx, entry) in ctx.clipboard.iter().enumerate() {
                let preview = clipboard_preview(&entry.text);
                if let Some((score, match_indices)) = fuzzy_score(term, &preview) {
                    let boost = if entry.pinned { 10_000 } else { 0 };
                    out.push(PaletteEntry {
                        mode: PaletteMode::Clipboard,
                        title: preview,
                        subtitle: format!("{} chars", entry.text.chars().count()),
                        badge: if entry.pinned { "PIN" } else { "CLIP" }.into(),
                        action: PaletteAction::CopyText(entry.text.clone()),
                        score: boost + score - idx as i32,
                        match_indices,
                    });
                }
            }
            for (idx, snip) in ctx.snippets.iter().enumerate() {
                let preview = clipboard_preview(&snip.text);
                let matched = fuzzy_score(term, &snip.name)
                    .or_else(|| fuzzy_score(term, &preview).map(|(sc, _)| (sc - 2, Vec::new())));
                if let Some((score, match_indices)) = matched {
                    out.push(PaletteEntry {
                        mode: PaletteMode::Clipboard,
                        title: snip.name.clone(),
                        subtitle: preview,
                        badge: "SNIP".into(),
                        action: PaletteAction::CopyText(snip.text.clone()),
                        score: 5_000 + score - idx as i32,
                        match_indices,
                    });
                }
            }
        }
        PaletteMode::Shell => {
            let trimmed = term.trim();
            if !trimmed.is_empty() {
                out.push(PaletteEntry {
                    mode: PaletteMode::Shell,
                    title: trimmed.to_string(),
                    subtitle: String::new(),
                    badge: "SHELL".into(),
                    action: PaletteAction::ShellExec(trimmed.to_string()),
                    score: 0,
                    match_indices: Vec::new(),
                });
            }
        }
        _ => {
            if matches!(mode, PaletteMode::All | PaletteMode::Windows) {
                for mon in &wm.monitors {
                    for ws in &mon.workspaces {
                        for w in &ws.windows {
                            let title = if w.title.is_empty() {
                                w.process_name.clone()
                            } else {
                                w.title.clone()
                            };
                            let best = match (
                                fuzzy_score(term, &title),
                                fuzzy_score(term, &w.process_name),
                            ) {
                                (Some(a), Some(b)) if b.0 > a.0 => Some(b),
                                (a, b) => a.or(b),
                            };
                            let Some((score, match_indices)) = best else {
                                continue;
                            };
                            out.push(PaletteEntry {
                                mode: PaletteMode::Windows,
                                title,
                                subtitle: w.process_name.clone(),
                                badge: if w.is_minimized {
                                    "MIN".into()
                                } else {
                                    ws.name.clone()
                                },
                                action: PaletteAction::FocusWindow(w.handle),
                                score,
                                match_indices,
                            });
                        }
                    }
                }
            }
            if matches!(mode, PaletteMode::All | PaletteMode::Workspaces) {
                for mon in &wm.monitors {
                    for ws in &mon.workspaces {
                        let name = ws.display_name.clone().unwrap_or_else(|| ws.name.clone());
                        if let Some((score, match_indices)) = fuzzy_score(term, &name) {
                            out.push(PaletteEntry {
                                mode: PaletteMode::Workspaces,
                                title: name,
                                subtitle: mon.id.clone(),
                                badge: "WS".into(),
                                action: PaletteAction::FocusWorkspace(ws.name.clone()),
                                score,
                                match_indices,
                            });
                        }
                    }
                }
            }
            if matches!(mode, PaletteMode::All | PaletteMode::Commands) {
                let s = crate::core::i18n::strings(lang);
                let mut prefix_chars = term.chars();
                let prefix: String = prefix_chars.by_ref().take(7).collect();
                if prefix.eq_ignore_ascii_case("rename ") {
                    let target = prefix_chars.as_str().trim();
                    if !target.is_empty() {
                        let label: String = target.chars().take(24).collect();
                        out.push(PaletteEntry {
                            mode: PaletteMode::Commands,
                            title: format!("{}: {label}", s.palette_rename_workspace),
                            subtitle: "rename-workspace".into(),
                            badge: "CMD".into(),
                            action: PaletteAction::RenameWorkspace(Some(label)),
                            score: i32::MAX,
                            match_indices: Vec::new(),
                        });
                    }
                }
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle fullscreen",
                    "Toàn màn hình",
                    "toggle-fullscreen",
                    PaletteAction::WmCmd(WmCommand::ToggleFullscreen),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Float centered",
                    "Cửa sổ nổi giữa",
                    "toggle-floating --centered",
                    PaletteAction::WmCmd(WmCommand::ToggleFloating { centered: true }),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Tile window",
                    "Chia cửa sổ",
                    "toggle-tiling",
                    PaletteAction::WmCmd(WmCommand::SetTiling),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle tiling direction",
                    "Đổi hướng chia",
                    "toggle-tiling-direction",
                    PaletteAction::WmCmd(WmCommand::ToggleTilingDir),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle minimize",
                    "Thu nhỏ / khôi phục",
                    "toggle-minimized",
                    PaletteAction::WmCmd(WmCommand::ToggleMinimized),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle Sticky / Pin Window",
                    "Ghim cửa sổ xuyên Workspace",
                    "Alt+Shift+Y",
                    PaletteAction::WmCmd(WmCommand::ToggleSticky),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Close window",
                    "Đóng cửa sổ",
                    "close",
                    PaletteAction::WmCmd(WmCommand::CloseFocused),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Cycle focus",
                    "Xoay focus",
                    "wm-cycle-focus",
                    PaletteAction::WmCmd(WmCommand::CycleFocus),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Pause tiling",
                    "Tạm dừng tiling",
                    "wm-toggle-pause",
                    PaletteAction::WmCmd(WmCommand::TogglePause),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle scratchpad",
                    "Ẩn hiện scratchpad",
                    "toggle-scratchpad",
                    PaletteAction::WmCmd(WmCommand::ToggleScratchpad),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Move to scratchpad",
                    "Đưa vào scratchpad",
                    "move-to-scratchpad",
                    PaletteAction::WmCmd(WmCommand::MoveToScratchpad),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Cycle layout",
                    "Đổi kiểu bố cục",
                    "cycle-layout",
                    PaletteAction::WmCmd(WmCommand::CycleLayout),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Layout: BSP",
                    "Bố cục: BSP",
                    "set-layout bsp",
                    PaletteAction::WmCmd(WmCommand::SetLayout("bsp".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Layout: Master-Stack",
                    "Bố cục: Cửa sổ chính",
                    "set-layout master",
                    PaletteAction::WmCmd(WmCommand::SetLayout("master".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Layout: Grid",
                    "Bố cục: Lưới",
                    "set-layout grid",
                    PaletteAction::WmCmd(WmCommand::SetLayout("grid".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Layout: Monocle",
                    "Bố cục: Đơn cửa sổ",
                    "set-layout monocle",
                    PaletteAction::WmCmd(WmCommand::SetLayout("monocle".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Swap master",
                    "Đổi cửa sổ chính",
                    "swap-master",
                    PaletteAction::WmCmd(WmCommand::SwapMaster),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Focus urgent workspace",
                    "Tới workspace khẩn cấp",
                    "focus --urgent-workspace",
                    PaletteAction::WmCmd(WmCommand::FocusUrgentWorkspace),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Balance tree",
                    "Cân bằng bố cục",
                    "balance-tree",
                    PaletteAction::WmCmd(WmCommand::BalanceTree),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Reload config",
                    "Nạp lại cấu hình",
                    "wm-reload-config",
                    PaletteAction::WmCmd(WmCommand::ReloadConfig),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Open wallpapers",
                    "Mở hình nền",
                    "open-wallpapers",
                    PaletteAction::WmCmd(WmCommand::OpenWallpapers),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Merge mode",
                    "Chế độ nhập/tách nhánh",
                    "wm-enable-binding-mode --name merge",
                    PaletteAction::WmCmd(WmCommand::EnableBindingMode("merge".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Resize mode",
                    "Chế độ chỉnh cỡ",
                    "wm-enable-binding-mode --name resize",
                    PaletteAction::WmCmd(WmCommand::EnableBindingMode("resize".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Toggle desktop",
                    "Ẩn hiện desktop",
                    "toggle-desktop",
                    PaletteAction::WmCmd(WmCommand::ToggleDesktop),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Terminal",
                    "Terminal",
                    "terminal",
                    PaletteAction::WmCmd(WmCommand::ShellExec("__TERMINAL__".into())),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Calendar",
                    "Lịch",
                    "calendar",
                    PaletteAction::OpenPopup(PopupKind::Calendar),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Control center",
                    "Trung tâm điều khiển",
                    "control",
                    PaletteAction::OpenPopup(PopupKind::Control),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "System menu",
                    "Menu hệ thống",
                    "system",
                    PaletteAction::OpenPopup(PopupKind::System),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Wallpaper picker",
                    "Chọn hình nền",
                    "wallpapers",
                    PaletteAction::OpenPopup(PopupKind::Wallpapers),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Keybind Cheatsheet",
                    "Bảng phím tắt",
                    "Alt+/ · open-cheatsheet",
                    PaletteAction::OpenPopup(PopupKind::Cheatsheet),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Frost",
                    "Giao diện: Frost",
                    "theme",
                    PaletteAction::SetTheme("frost".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Catppuccin",
                    "Giao diện: Catppuccin",
                    "theme",
                    PaletteAction::SetTheme("catppuccin".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Nord",
                    "Giao diện: Nord",
                    "theme",
                    PaletteAction::SetTheme("nord".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Gruvbox",
                    "Giao diện: Gruvbox",
                    "theme",
                    PaletteAction::SetTheme("gruvbox".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Wallpaper Auto",
                    "Giao diện: Tự động theo hình nền",
                    "theme",
                    PaletteAction::SetTheme("wallpaper".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Liquid Glass (Apple)",
                    "Giao diện: Liquid Glass (Apple)",
                    "theme liquid-glass",
                    PaletteAction::SetTheme("liquid-glass".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Theme: Frost Glass (Legacy)",
                    "Giao diện: Frost Glass (Bản cũ)",
                    "theme frost-glass",
                    PaletteAction::SetTheme("frost-glass".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass: Regular",
                    "Kính: Regular (Tiêu chuẩn)",
                    "glass-variant regular",
                    PaletteAction::SetGlassVariant("regular".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass: Clear",
                    "Kính: Clear (Trong vắt)",
                    "glass-variant clear",
                    PaletteAction::SetGlassVariant("clear".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass: Tinted",
                    "Kính: Tinted (Tương phản cao)",
                    "glass-variant tinted",
                    PaletteAction::SetGlassVariant("tinted".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass Tone: Auto",
                    "Tông kính: Tự động (Auto)",
                    "glass-appearance auto",
                    PaletteAction::SetGlassAppearance("auto".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass Tone: Light",
                    "Tông kính: Sáng (Light)",
                    "glass-appearance light",
                    PaletteAction::SetGlassAppearance("light".into()),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Glass Tone: Dark",
                    "Tông kính: Tối (Dark)",
                    "glass-appearance dark",
                    PaletteAction::SetGlassAppearance("dark".into()),
                );
                let lower_term = term.to_ascii_lowercase();
                if mode == PaletteMode::Commands
                    && (lower_term == "inspect"
                        || lower_term.starts_with("inspect ")
                        || lower_term == "kiểm tra")
                {
                    if let Some(info) = ctx.inspect {
                        push_inspect_entries(&mut out, info, lang);
                    } else {
                        out.push(PaletteEntry {
                            mode: PaletteMode::Commands,
                            title: if lang == Lang::Vi {
                                "Không có cửa sổ đang focus để kiểm tra"
                            } else {
                                "No focused window to inspect"
                            }
                            .into(),
                            subtitle: "inspect".into(),
                            badge: "INFO".into(),
                            action: PaletteAction::CopyText(String::new()),
                            score: i32::MAX,
                            match_indices: Vec::new(),
                        });
                    }
                    out.truncate(MAX_PALETTE_ITEMS);
                    return out;
                }
                if let Some(info) = ctx.inspect {
                    push_command(
                        &mut out,
                        term,
                        lang,
                        &format!("Inspect window ({})", info.process),
                        &format!("Kiểm tra cửa sổ ({})", info.process),
                        "inspect · Enter to copy wm.rules JSON",
                        PaletteAction::CopyText(info.rule_json.clone()),
                    );
                }
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Open config.json",
                    "Mở file cấu hình config.json",
                    "config",
                    PaletteAction::OpenConfig,
                );
                let clear_all = lower_term.contains("all");
                push_command(
                    &mut out,
                    term,
                    lang,
                    if clear_all {
                        "Clipboard clear all (including pinned)"
                    } else {
                        "Clipboard clear history"
                    },
                    if clear_all {
                        "Xóa toàn bộ clipboard (gồm mục đã ghim)"
                    } else {
                        "Xóa lịch sử clipboard"
                    },
                    if clear_all {
                        "clipboard clear all"
                    } else {
                        "clipboard clear"
                    },
                    PaletteAction::ClearClipboard {
                        include_pinned: clear_all,
                    },
                );
                // Quick Actions: Audio outputs (`> audio ...`)
                let audio_filter = lower_term
                    .strip_prefix("audio")
                    .map(|r| r.trim())
                    .filter(|_| lower_term == "audio" || lower_term.starts_with("audio "));
                for dev in ctx.audio_outputs {
                    let star = if dev.is_default { "★ " } else { "" };
                    let title = format!("Audio: {star}{}", dev.name);
                    let matched = if let Some(sub) = audio_filter {
                        fuzzy_score(sub, &dev.name).map(|(sc, _)| (sc + 50, Vec::new()))
                    } else {
                        fuzzy_score(term, &title)
                    };
                    if let Some((score, match_indices)) = matched {
                        let mute_str = if dev.is_muted { " · Muted" } else { "" };
                        out.push(PaletteEntry {
                            mode: PaletteMode::Commands,
                            title,
                            subtitle: format!("{}%{}", dev.volume, mute_str),
                            badge: "OUT".into(),
                            action: PaletteAction::SetAudioOutput(dev.id.clone()),
                            score,
                            match_indices,
                        });
                    }
                }
                // Quick Actions: Power plans + Lock / Sleep (`> power ...`)
                let power_filter = lower_term
                    .strip_prefix("power")
                    .map(|r| r.trim())
                    .filter(|_| lower_term == "power" || lower_term.starts_with("power "));
                for plan in ctx.power_plans {
                    let star = if plan.active { "★ " } else { "" };
                    let title = format!("Power: {star}{}", plan.name);
                    let matched = if let Some(sub) = power_filter {
                        fuzzy_score(sub, &plan.name).map(|(sc, _)| (sc + 50, Vec::new()))
                    } else {
                        fuzzy_score(term, &title)
                    };
                    if let Some((score, match_indices)) = matched {
                        out.push(PaletteEntry {
                            mode: PaletteMode::Commands,
                            title,
                            subtitle: if plan.active { "Active" } else { "power plan" }.into(),
                            badge: "PWR".into(),
                            action: PaletteAction::SetPowerPlan(plan.guid.clone()),
                            score,
                            match_indices,
                        });
                    }
                }
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Power: Lock",
                    "Nguồn: Khóa máy",
                    "power lock",
                    PaletteAction::SysPower(PowerOp::Lock),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    "Power: Sleep",
                    "Nguồn: Ngủ",
                    "power sleep",
                    PaletteAction::SysPower(PowerOp::Sleep),
                );
                push_command(
                    &mut out,
                    term,
                    lang,
                    s.palette_clear_workspace_name,
                    s.palette_clear_workspace_name,
                    "rename-workspace --clear",
                    PaletteAction::RenameWorkspace(None),
                );
            }
            if matches!(mode, PaletteMode::All) && !term.is_empty() {
                for app in ctx.apps {
                    if let Some((score, match_indices)) = fuzzy_score(term, &app.name) {
                        out.push(PaletteEntry {
                            mode: PaletteMode::All,
                            title: app.name.clone(),
                            subtitle: "Start Menu".into(),
                            badge: "APP".into(),
                            action: PaletteAction::LaunchApp(app.path.clone()),
                            score: score - 4,
                            match_indices,
                        });
                    }
                }
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.score));
    out.truncate(MAX_PALETTE_ITEMS);
    out
}
