use crate::core::i18n::Lang;
use crate::core::state::WmState;
use crate::ui::PopupKind;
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
            for (idx, entry) in clipboard.iter().enumerate() {
                let preview = clipboard_preview(entry);
                if let Some((score, match_indices)) = fuzzy_score(term, &preview) {
                    out.push(PaletteEntry {
                        mode: PaletteMode::Clipboard,
                        title: preview,
                        subtitle: format!("{} chars", entry.chars().count()),
                        badge: "CLIP".into(),
                        action: PaletteAction::CopyText(entry.clone()),
                        score: score - idx as i32,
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
                    s.palette_clear_workspace_name,
                    s.palette_clear_workspace_name,
                    "rename-workspace --clear",
                    PaletteAction::RenameWorkspace(None),
                );
            }
            if matches!(mode, PaletteMode::All) && !term.is_empty() {
                for app in apps {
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
