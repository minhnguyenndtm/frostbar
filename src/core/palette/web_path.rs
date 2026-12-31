use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use super::{fuzzy_score, PaletteAction, PaletteContext, PaletteEntry, PaletteMode};
use crate::core::i18n::Lang;

const MAX_PATH_ENTRIES: usize = 20;
const NON_URL_TLDS: &[&str] = &[
    "exe", "lnk", "txt", "rs", "json", "png", "jpg", "jpeg", "webp", "md", "pdf", "zip", "ps1",
    "bat", "cmd", "dll", "ini", "log", "toml", "yaml", "yml", "xml", "csv", "tmp",
];

pub fn percent_encode_query(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push_str("%20");
        } else {
            out.push('%');
            let hex = b"0123456789ABCDEF";
            out.push(hex[(b >> 4) as usize] as char);
            out.push(hex[(b & 0x0F) as usize] as char);
        }
    }
    out
}

pub fn build_search_url(template: &str, query: &str) -> Option<String> {
    let tpl = template.trim();
    let q = query.trim();
    if tpl.is_empty() || q.is_empty() {
        return None;
    }
    let encoded = percent_encode_query(q);
    if tpl.contains("{query}") {
        Some(tpl.replace("{query}", &encoded))
    } else {
        Some(format!("{tpl}{encoded}"))
    }
}

pub fn detect_direct_url(term: &str) -> Option<String> {
    let t = term.trim();
    if t.is_empty() || t.chars().any(|c| c.is_whitespace()) {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") || lower.starts_with("mailto:")
    {
        return Some(t.to_string());
    }
    if lower.starts_with("localhost:") || lower == "localhost" {
        return Some(format!("http://{t}"));
    }
    let host = t.split(['/', '?', '#']).next().unwrap_or("");
    let host_no_port = host.split(':').next().unwrap_or("");
    let (_, tld) = host_no_port.rsplit_once('.')?;
    if host_no_port.starts_with('.') || host_no_port.ends_with('.') {
        return None;
    }
    if !(2..=12).contains(&tld.len()) || !tld.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    if NON_URL_TLDS.iter().any(|ext| ext.eq_ignore_ascii_case(tld)) {
        return None;
    }
    Some(format!("https://{t}"))
}

pub fn expand_env_path(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    if s == "~" || s.starts_with("~/") || s.starts_with("~\\") {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            s = format!("{profile}{}", &s[1..]);
        }
    }
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '%' {
            if let Some(end_rel) = chars[i + 1..].iter().position(|&c| c == '%') {
                let end = i + 1 + end_rel;
                if end > i + 1 {
                    let var: String = chars[i + 1..end].iter().collect();
                    let found = std::env::var(&var).ok().or_else(|| {
                        std::env::vars()
                            .find(|(k, _)| k.eq_ignore_ascii_case(&var))
                            .map(|(_, v)| v)
                    });
                    if let Some(val) = found {
                        out.push_str(&val);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

pub fn looks_like_path(term: &str) -> bool {
    let t = term.trim();
    if t.is_empty() {
        return false;
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("shell:") {
        return true;
    }
    let bytes = t.as_bytes();
    let drive_abs = bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/');
    let unc = t.starts_with("\\\\");
    let home = t == "~" || t.starts_with("~/") || t.starts_with("~\\");
    let env_prefix = t.starts_with('%') && t[1..].contains('%');
    drive_abs || unc || home || env_prefix
}

pub(super) fn push_path_entries(out: &mut Vec<PaletteEntry>, term: &str, lang: Lang) {
    let t = term.trim();
    if t.to_ascii_lowercase().starts_with("shell:") {
        out.push(PaletteEntry {
            mode: PaletteMode::All,
            title: t.to_string(),
            subtitle: if lang == Lang::Vi {
                "Mở thư mục Shell"
            } else {
                "Open Shell folder"
            }
            .into(),
            badge: "PATH".into(),
            action: PaletteAction::OpenTarget(t.to_string()),
            score: 25_000,
            match_indices: Vec::new(),
        });
        return;
    }
    // Avoid blocking the UI thread on SMB timeouts for UNC network paths.
    if t.starts_with("\\\\") {
        if t.len() > 2 {
            out.push(PaletteEntry {
                mode: PaletteMode::All,
                title: t.to_string(),
                subtitle: if lang == Lang::Vi {
                    "Mở đường dẫn mạng"
                } else {
                    "Open network path"
                }
                .into(),
                badge: "PATH".into(),
                action: PaletteAction::OpenTarget(t.to_string()),
                score: 25_000,
                match_indices: Vec::new(),
            });
        }
        return;
    }
    let expanded = expand_env_path(t);
    let path = Path::new(&expanded);
    if path.exists() {
        let is_dir = path.is_dir();
        out.push(PaletteEntry {
            mode: PaletteMode::All,
            title: expanded.clone(),
            subtitle: if is_dir {
                if lang == Lang::Vi {
                    "Mở thư mục"
                } else {
                    "Open folder"
                }
            } else if lang == Lang::Vi {
                "Mở tệp"
            } else {
                "Open file"
            }
            .into(),
            badge: "PATH".into(),
            action: PaletteAction::OpenTarget(expanded.clone()),
            score: 25_000,
            match_indices: Vec::new(),
        });
    }

    let trailing_sep = expanded.ends_with('\\') || expanded.ends_with('/');
    let (dir, prefix) = if trailing_sep && path.is_dir() {
        (path, "")
    } else {
        let Some(parent) = path.parent() else {
            return;
        };
        let pref = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        (parent, pref)
    };
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let pref_lower = prefix.to_lowercase();
    let mut children: Vec<(bool, String, String)> = Vec::new();
    for entry in rd.flatten() {
        let child_path = entry.path();
        let Some(name) = child_path.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if !pref_lower.is_empty() && !name.to_lowercase().starts_with(&pref_lower) {
            continue;
        }
        let is_dir = entry.file_type().map(|ft| ft.is_dir()).unwrap_or(false);
        children.push((
            is_dir,
            name.to_string(),
            child_path.to_string_lossy().into_owned(),
        ));
        if children.len() >= MAX_PATH_ENTRIES * 2 {
            break;
        }
    }
    children.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
    });
    for (idx, (is_dir, name, full)) in children.into_iter().take(MAX_PATH_ENTRIES).enumerate() {
        if full.eq_ignore_ascii_case(&expanded) {
            continue;
        }
        out.push(PaletteEntry {
            mode: PaletteMode::All,
            title: name,
            subtitle: if is_dir {
                format!("DIR · {full}")
            } else {
                full.clone()
            },
            badge: "PATH".into(),
            action: PaletteAction::OpenTarget(full),
            score: 24_000 - idx as i32,
            match_indices: Vec::new(),
        });
    }
}

pub(super) fn push_custom_entries(
    out: &mut Vec<PaletteEntry>,
    mode: PaletteMode,
    term: &str,
    _lang: Lang,
    ctx: &PaletteContext<'_>,
) {
    let term_lower = term.to_lowercase();
    if mode == PaletteMode::All {
        for bm in ctx.bookmarks {
            let kw_exact = !term_lower.is_empty()
                && !bm.keyword.is_empty()
                && bm.keyword.to_lowercase() == term_lower;
            let matched = if kw_exact {
                Some((30, Vec::new()))
            } else {
                fuzzy_score(term, &bm.name)
                    .or_else(|| {
                        (!bm.keyword.is_empty())
                            .then(|| {
                                fuzzy_score(term, &bm.keyword).map(|(s, _)| (s + 4, Vec::new()))
                            })
                            .flatten()
                    })
                    .or_else(|| fuzzy_score(term, &bm.url).map(|(s, _)| (s - 6, Vec::new())))
            };
            if let Some((score, match_indices)) = matched {
                let subtitle = if bm.keyword.is_empty() {
                    bm.url.clone()
                } else {
                    format!("[{}] {}", bm.keyword, bm.url)
                };
                out.push(PaletteEntry {
                    mode: PaletteMode::All,
                    title: bm.name.clone(),
                    subtitle,
                    badge: "BMK".into(),
                    action: PaletteAction::OpenTarget(bm.url.clone()),
                    score: score + 2,
                    match_indices,
                });
            }
        }
    }
    for cc in ctx.custom_commands {
        let matched = fuzzy_score(term, &cc.name)
            .or_else(|| {
                (!cc.subtitle.is_empty())
                    .then(|| fuzzy_score(term, &cc.subtitle).map(|(s, _)| (s - 2, Vec::new())))
                    .flatten()
            })
            .or_else(|| fuzzy_score(term, &cc.command).map(|(s, _)| (s - 4, Vec::new())));
        if let Some((score, match_indices)) = matched {
            let sub = if cc.subtitle.is_empty() {
                if cc.admin {
                    format!("Admin · {}", cc.command)
                } else {
                    cc.command.clone()
                }
            } else {
                cc.subtitle.clone()
            };
            out.push(PaletteEntry {
                mode: PaletteMode::Commands,
                title: cc.name.clone(),
                subtitle: sub,
                badge: "USER".into(),
                action: PaletteAction::CustomExec {
                    command: cc.command.clone(),
                    admin: cc.admin,
                },
                score: score + 2,
                match_indices,
            });
        }
    }
}

/// Expands a single-pass alias matching the entire trimmed input or its first whitespace token.
pub fn expand_alias<'a>(raw: &'a str, aliases: &'a BTreeMap<String, String>) -> Cow<'a, str> {
    if aliases.is_empty() {
        return Cow::Borrowed(raw);
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Cow::Borrowed(raw);
    }
    let find_alias = |key: &str| -> Option<&String> {
        aliases.get(key).or_else(|| {
            aliases
                .iter()
                .find(|(k, _)| k.to_lowercase() == key)
                .map(|(_, v)| v)
        })
    };
    let lower_full = trimmed.to_lowercase();
    if let Some(target) = find_alias(&lower_full) {
        return Cow::Owned(target.clone());
    }
    if let Some((first, rest)) = trimmed.split_once(char::is_whitespace) {
        let lower_first = first.to_lowercase();
        if let Some(target) = find_alias(&lower_first) {
            let rest = rest.trim_start();
            if rest.is_empty() {
                return Cow::Owned(target.clone());
            }
            if target.ends_with(' ') {
                return Cow::Owned(format!("{target}{rest}"));
            }
            return Cow::Owned(format!("{target} {rest}"));
        }
    }
    Cow::Borrowed(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::config::{PaletteBookmark, PaletteCustomCommand};

    #[test]
    fn percent_encode_and_search_url_handle_vietnamese() {
        assert_eq!(percent_encode_query("rust lang"), "rust%20lang");
        assert_eq!(
            percent_encode_query("tiếng việt"),
            "ti%E1%BA%BFng%20vi%E1%BB%87t"
        );
        assert_eq!(
            build_search_url("https://www.google.com/search?q={query}", "a b").as_deref(),
            Some("https://www.google.com/search?q=a%20b")
        );
    }

    #[test]
    fn url_detection_skips_numbers_and_file_extensions() {
        assert_eq!(
            detect_direct_url("https://example.com").as_deref(),
            Some("https://example.com")
        );
        assert_eq!(
            detect_direct_url("github.com/rust-lang/rust").as_deref(),
            Some("https://github.com/rust-lang/rust")
        );
        assert_eq!(
            detect_direct_url("localhost:3000").as_deref(),
            Some("http://localhost:3000")
        );
        assert_eq!(detect_direct_url("3.14"), None);
        assert_eq!(detect_direct_url("main.rs"), None);
        assert_eq!(detect_direct_url("frostbar.exe"), None);
        assert_eq!(detect_direct_url("hello world"), None);
    }

    #[test]
    fn path_expansion_and_dir_autocomplete() {
        assert!(looks_like_path("C:\\Windows\\"));
        assert!(looks_like_path("shell:startup"));
        assert!(looks_like_path("%USERPROFILE%"));
        assert!(!looks_like_path("notepad"));

        let dir = std::env::temp_dir().join(format!("frostbar_path_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("alpha_dir")).expect("mkdir");
        fs::write(dir.join("alpha_file.txt"), b"x").expect("write");
        fs::write(dir.join("beta.txt"), b"y").expect("write");

        let mut out = Vec::new();
        let q = format!("{}\\alpha", dir.to_string_lossy());
        push_path_entries(&mut out, &q, Lang::En);
        assert!(out.iter().any(|e| e.title == "alpha_dir"));
        assert!(out.iter().any(|e| e.title == "alpha_file.txt"));
        assert!(!out.iter().any(|e| e.title == "beta.txt"));
        let _ = fs::remove_dir_all(&dir);

        let mut unc_out = Vec::new();
        push_path_entries(&mut unc_out, r"\\nonexistent-host\share", Lang::En);
        assert_eq!(unc_out.len(), 1);
        assert_eq!(
            unc_out[0].action,
            PaletteAction::OpenTarget(r"\\nonexistent-host\share".into())
        );
        let mut unc_root = Vec::new();
        push_path_entries(&mut unc_root, r"\\", Lang::En);
        assert!(unc_root.is_empty());
    }

    #[test]
    fn alias_bookmark_and_custom_command_matching() {
        let mut aliases = BTreeMap::new();
        aliases.insert("g".into(), "?".into());
        aliases.insert("vol50".into(), "> volume 50".into());
        assert_eq!(expand_alias("g rust", &aliases).as_ref(), "? rust");
        assert_eq!(expand_alias("vol50", &aliases).as_ref(), "> volume 50");
        assert_eq!(expand_alias("other", &aliases).as_ref(), "other");

        let bms = [PaletteBookmark {
            name: "GitHub".into(),
            url: "https://github.com".into(),
            keyword: "gh".into(),
        }];
        let ccs = [PaletteCustomCommand {
            name: "Clean Temp".into(),
            command: "cmd /c echo hi".into(),
            subtitle: "temp".into(),
            admin: true,
        }];
        let ctx = PaletteContext {
            bookmarks: &bms,
            custom_commands: &ccs,
            ..Default::default()
        };
        let mut out = Vec::new();
        push_custom_entries(&mut out, PaletteMode::All, "gh", Lang::En, &ctx);
        assert!(out.iter().any(|e| e.badge == "BMK"
            && e.action == PaletteAction::OpenTarget("https://github.com".into())));
        let mut out_cmd = Vec::new();
        push_custom_entries(&mut out_cmd, PaletteMode::Commands, "gh", Lang::En, &ctx);
        assert!(!out_cmd.iter().any(|e| e.badge == "BMK"));
        let mut out2 = Vec::new();
        push_custom_entries(&mut out2, PaletteMode::Commands, "clean", Lang::En, &ctx);
        assert!(out2.iter().any(|e| {
            e.badge == "USER"
                && e.action
                    == PaletteAction::CustomExec {
                        command: "cmd /c echo hi".into(),
                        admin: true,
                    }
        }));

        // Case-insensitive Unicode alias & inspect command match (UI-20)
        aliases.insert("KTRA".into(), "> KIỂM TRA".into());
        assert_eq!(expand_alias("ktra", &aliases).as_ref(), "> KIỂM TRA");
        let wm = crate::core::state::WmState::default();
        let entries = super::super::build_entries("> KIỂM TRA", &wm, Lang::Vi);
        assert!(entries.iter().any(|e| e.subtitle == "inspect"));

        // Process-name match must not paint highlight indices onto a non-empty window title.
        let mut wm_win = crate::core::state::WmState::default();
        wm_win.monitors.push(crate::core::state::WmMonitor {
            id: "m1".into(),
            device_name: "DISPLAY1".into(),
            x: 0,
            y: 0,
            has_focus: true,
            workspaces: vec![crate::core::state::WmWorkspace {
                name: "1".into(),
                display_name: None,
                is_displayed: true,
                has_focus: true,
                has_notification: false,
                layout_mode: "bsp".into(),
                monocle_indicator: None,
                windows: vec![crate::core::state::WmWindow {
                    id: "1".into(),
                    handle: 100,
                    pid: 1000,
                    title: "Daily Notes".into(),
                    process_name: "Code.exe".into(),
                    has_focus: true,
                    is_minimized: false,
                    has_notification: false,
                }],
            }],
        });
        let win_entries = super::super::build_entries("code", &wm_win, Lang::En);
        let code_entry = win_entries
            .iter()
            .find(|e| e.action == PaletteAction::FocusWindow(100))
            .expect("code window matched");
        assert!(
            code_entry.match_indices.is_empty(),
            "process_name match must not highlight unrelated title"
        );
    }
}
