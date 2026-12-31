mod commands;
mod frecency;
mod settings;
mod web_path;

pub use frecency::{frecency_key, frecency_path, now_unix_secs, PaletteFrecency};
pub use settings::WINDOWS_SETTINGS;
pub use web_path::{
    build_search_url, detect_direct_url, expand_alias, expand_env_path, looks_like_path,
    percent_encode_query,
};

use std::collections::BTreeMap;

use crate::core::config::{PaletteBookmark, PaletteCustomCommand, PaletteSnippet};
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
    Web,
    Settings,
}

#[derive(Clone, Debug, PartialEq)]
pub enum PaletteAction {
    FocusWindow(isize),
    FocusWorkspace(String),
    WmCmd(WmCommand),
    OpenPopup(PopupKind),
    ShellExec(String),
    CustomExec {
        command: String,
        admin: bool,
    },
    OpenTarget(String),
    RenameWorkspace(Option<String>),
    CopyText(String),
    SaveWindowRule {
        rule: crate::core::config::WindowRule,
        label: String,
    },
    LaunchApp(std::path::PathBuf),
    SetTheme(String),
    SetGlassVariant(String),
    SetGlassAppearance(String),
    SetAudioOutput(String),
    SetPowerPlan(String),
    SysPower(PowerOp),
    EmptyRecycleBin,
    OpenConfig,
    CopyDiagnostics,
    ClearClipboard {
        include_pinned: bool,
    },
}

/// Returns `true` for destructive actions that require a second Enter press in the Palette UI.
pub fn is_dangerous_palette_action(action: &PaletteAction) -> bool {
    matches!(
        action,
        PaletteAction::SysPower(PowerOp::Restart | PowerOp::Shutdown)
            | PaletteAction::EmptyRecycleBin
    )
}

#[derive(Default)]
pub struct PaletteContext<'a> {
    pub apps: &'a [crate::core::apps::AppShortcut],
    pub clipboard: &'a [ClipboardEntry],
    pub snippets: &'a [PaletteSnippet],
    pub bookmarks: &'a [PaletteBookmark],
    pub aliases: Option<&'a BTreeMap<String, String>>,
    pub custom_commands: &'a [PaletteCustomCommand],
    pub search_url: &'a str,
    pub frecency: Option<&'a PaletteFrecency>,
    pub now_unix: u64,
    pub audio_outputs: &'a [AudioDevice],
    pub power_plans: &'a [PowerPlan],
    pub inspect: Option<&'a WindowInspectInfo>,
    pub focused_workspace: Option<&'a str>,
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

/// `>` = commands, `#` = workspaces, `!` = shell, `=` = calc, `@` = clipboard,
/// `$` = Windows Settings, `?` / `??` = web search, otherwise everything.
pub fn parse_query(raw: &str) -> (PaletteMode, &str) {
    let t = raw.trim_start();
    if let Some(rest) = t.strip_prefix("??") {
        return (PaletteMode::Web, rest.trim());
    }
    match t.as_bytes().first() {
        Some(b'>') => (PaletteMode::Commands, t[1..].trim()),
        Some(b'#') => (PaletteMode::Workspaces, t[1..].trim()),
        Some(b'!') => (PaletteMode::Shell, t[1..].trim()),
        Some(b'=') => (PaletteMode::Calc, t[1..].trim()),
        Some(b'@') => (PaletteMode::Clipboard, t[1..].trim()),
        Some(b'$') => (PaletteMode::Settings, t[1..].trim()),
        Some(b'?') => (PaletteMode::Web, t[1..].trim()),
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

pub fn build_entries(query: &str, wm: &WmState, lang: Lang) -> Vec<PaletteEntry> {
    build_entries_with_extras(query, wm, lang, &[], &[])
}

pub fn clipboard_preview(entry: &str) -> String {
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
            kind: crate::core::state::ClipboardKind::Text,
            image: None,
        })
        .collect();
    let ctx = PaletteContext {
        apps,
        clipboard: &entries,
        ..Default::default()
    };
    build_entries_full(query, wm, lang, &ctx)
}

fn make_calc_entry(res: crate::core::calc::CalcResult, lang: Lang, score: i32) -> PaletteEntry {
    let copy_hint = if lang == Lang::Vi {
        "Enter để sao chép"
    } else {
        "Enter to copy"
    };
    let subtitle = match res.alt {
        Some(alt) => format!("{alt} · {copy_hint}"),
        None => copy_hint.into(),
    };
    PaletteEntry {
        mode: PaletteMode::Calc,
        title: format!("= {}", res.value),
        subtitle,
        badge: "CALC".into(),
        action: PaletteAction::CopyText(res.value),
        score,
        match_indices: Vec::new(),
    }
}

fn make_web_search_entry(
    template: &str,
    term: &str,
    lang: Lang,
    score: i32,
) -> Option<PaletteEntry> {
    let url = build_search_url(template, term)?;
    let title = if lang == Lang::Vi {
        format!("Tìm trên web: {term}")
    } else {
        format!("Search web: {term}")
    };
    Some(PaletteEntry {
        mode: PaletteMode::Web,
        title,
        subtitle: url.clone(),
        badge: "WEB".into(),
        action: PaletteAction::OpenTarget(url),
        score,
        match_indices: Vec::new(),
    })
}

pub fn build_entries_full(
    query: &str,
    wm: &WmState,
    lang: Lang,
    ctx: &PaletteContext<'_>,
) -> Vec<PaletteEntry> {
    let expanded = match ctx.aliases {
        Some(aliases) => expand_alias(query, aliases),
        None => std::borrow::Cow::Borrowed(query),
    };
    let (mode, term) = parse_query(expanded.as_ref());
    let mut out: Vec<PaletteEntry> = Vec::new();
    match mode {
        PaletteMode::Calc => {
            if let Some(res) = crate::core::calc::eval_expr_rich(term) {
                out.push(make_calc_entry(res, lang, 0));
            }
        }
        PaletteMode::Web => {
            if let Some(entry) = make_web_search_entry(ctx.search_url, term, lang, 0) {
                out.push(entry);
            }
        }
        PaletteMode::Settings => {
            settings::push_settings_entries(&mut out, term, lang, 0);
        }
        PaletteMode::Clipboard => {
            for (idx, entry) in ctx.clipboard.iter().enumerate() {
                let (preview, subtitle, default_badge) = match entry.kind {
                    crate::core::state::ClipboardKind::Image => {
                        let (w, h, bytes) = entry
                            .image
                            .as_ref()
                            .map_or((0, 0, 0), |i| (i.width, i.height, i.png.len()));
                        let title = if lang == Lang::Vi {
                            format!("Ảnh · {w}×{h}")
                        } else {
                            format!("Image · {w}×{h}")
                        };
                        (
                            title,
                            crate::ui::popups::clipboard::format_bytes_short(bytes),
                            "IMG",
                        )
                    }
                    crate::core::state::ClipboardKind::Files => (
                        crate::core::state::format_clipboard_files_label(&entry.text),
                        format!(
                            "{} files",
                            crate::core::state::clipboard_file_paths(&entry.text)
                                .len()
                                .max(1)
                        ),
                        "CLIP",
                    ),
                    crate::core::state::ClipboardKind::Text => (
                        clipboard_preview(&entry.text),
                        format!("{} chars", entry.text.chars().count()),
                        "CLIP",
                    ),
                };
                if let Some((score, match_indices)) = fuzzy_score(term, &preview) {
                    let boost = if entry.pinned { 10_000 } else { 0 };
                    out.push(PaletteEntry {
                        mode: PaletteMode::Clipboard,
                        title: preview,
                        subtitle,
                        badge: if entry.pinned { "PIN" } else { default_badge }.into(),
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
            if mode == PaletteMode::All && !term.is_empty() {
                if crate::core::calc::looks_like_math_expr(term) {
                    if let Some(res) = crate::core::calc::eval_expr_rich(term) {
                        out.push(make_calc_entry(res, lang, 20_000));
                    }
                }
                if let Some(url) = detect_direct_url(term) {
                    let title = if lang == Lang::Vi {
                        format!("Mở URL: {term}")
                    } else {
                        format!("Open URL: {term}")
                    };
                    out.push(PaletteEntry {
                        mode: PaletteMode::Web,
                        title,
                        subtitle: url.clone(),
                        badge: "WEB".into(),
                        action: PaletteAction::OpenTarget(url),
                        score: 22_000,
                        match_indices: Vec::new(),
                    });
                }
                if looks_like_path(term) {
                    web_path::push_path_entries(&mut out, term, lang);
                }
            }
            if matches!(mode, PaletteMode::All | PaletteMode::Windows) {
                for mon in &wm.monitors {
                    for ws in &mon.workspaces {
                        for w in &ws.windows {
                            let title = if w.title.is_empty() {
                                w.process_name.clone()
                            } else {
                                w.title.clone()
                            };
                            let proc_match = fuzzy_score(term, &w.process_name).map(|(sc, idx)| {
                                if w.title.is_empty() {
                                    (sc, idx)
                                } else {
                                    (sc, Vec::new())
                                }
                            });
                            let best = match (fuzzy_score(term, &title), proc_match) {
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
            if matches!(mode, PaletteMode::All | PaletteMode::Commands)
                && commands::push_commands(&mut out, mode, term, lang, ctx)
            {
                out.truncate(MAX_PALETTE_ITEMS);
                return out;
            }
            if matches!(mode, PaletteMode::All | PaletteMode::Commands) {
                web_path::push_custom_entries(&mut out, mode, term, lang, ctx);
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
            if mode == PaletteMode::All && out.is_empty() && !term.is_empty() {
                if let Some(entry) = make_web_search_entry(ctx.search_url, term, lang, i32::MIN) {
                    out.push(entry);
                }
            }
        }
    }
    if let Some(frec) = ctx.frecency {
        for entry in &mut out {
            if entry.score != i32::MAX && entry.score != i32::MIN {
                if let Some(key) = frecency_key(&entry.action) {
                    let bonus = frec.bonus(&key, ctx.now_unix);
                    if bonus > 0 {
                        entry.score = entry.score.saturating_add(bonus);
                    }
                }
            }
        }
    }
    out.sort_by_key(|e| std::cmp::Reverse(e.score));
    out.truncate(MAX_PALETTE_ITEMS);
    out
}
