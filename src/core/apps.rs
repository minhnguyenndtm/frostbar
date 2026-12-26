use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

const APP_LIMIT: usize = 500;
const SKIP_STEMS: [&str; 4] = ["uninstall", "readme", "license", "help"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppShortcut {
    pub name: String,
    pub path: PathBuf,
}

pub fn scan_lnk_dir(dir: &Path, max_depth: usize, out: &mut Vec<AppShortcut>) {
    scan_dir_recursive(dir, 0, max_depth, out);
}

fn scan_dir_recursive(dir: &Path, depth: usize, max_depth: usize, out: &mut Vec<AppShortcut>) {
    if out.len() >= APP_LIMIT {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut items: Vec<_> = entries.flatten().collect();
    items.sort_by_key(|e| e.file_name());
    for entry in items {
        if out.len() >= APP_LIMIT {
            return;
        }
        let path = entry.path();
        let Ok(file_type) = entry.file_type() else {
            continue;
        };
        if file_type.is_dir() {
            if depth < max_depth {
                scan_dir_recursive(&path, depth + 1, max_depth, out);
            }
        } else if file_type.is_file() && is_lnk(&path) {
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let lower = stem.to_lowercase();
            if SKIP_STEMS.iter().any(|skip| lower.contains(skip)) {
                continue;
            }
            out.push(AppShortcut {
                name: stem.to_string(),
                path,
            });
        }
    }
}

fn is_lnk(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.eq_ignore_ascii_case("lnk"))
        .unwrap_or(false)
}

pub fn scan_start_menu_apps() -> Vec<AppShortcut> {
    let mut out = Vec::new();
    for env_key in ["APPDATA", "PROGRAMDATA"] {
        let Ok(base) = std::env::var(env_key) else {
            continue;
        };
        let dir = PathBuf::from(base)
            .join("Microsoft")
            .join("Windows")
            .join("Start Menu")
            .join("Programs");
        scan_lnk_dir(&dir, 6, &mut out);
    }
    let mut seen = HashSet::new();
    out.retain(|app| seen.insert(app.name.to_lowercase()));
    out.sort_by_key(|app| app.name.to_lowercase());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn scans_lnk_files_with_filters_and_depth_limit() {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "frostbar_apps_test_{}_{}",
            std::process::id(),
            unique
        ));
        let sub = root.join("Sub");
        let deep = sub.join("Deep");
        fs::create_dir_all(&deep).expect("create temp dirs");

        for rel in [
            "Alpha.lnk",
            "Uninstall Alpha.lnk",
            "ReadMe notes.lnk",
            "License.lnk",
            "Help.lnk",
            "note.txt",
        ] {
            fs::write(root.join(rel), b"").expect("write fixture");
        }
        fs::write(sub.join("Beta.LNK"), b"").expect("write fixture");
        fs::write(deep.join("Gamma.lnk"), b"").expect("write fixture");

        let mut out = Vec::new();
        scan_lnk_dir(&root, 1, &mut out);
        let mut names: Vec<String> = out.iter().map(|a| a.name.clone()).collect();
        names.sort();
        assert_eq!(names, vec!["Alpha".to_string(), "Beta".to_string()]);
        assert!(out.iter().all(|a| a.path.is_file()));

        let mut deep_out = Vec::new();
        scan_lnk_dir(&root, 2, &mut deep_out);
        let mut deep_names: Vec<String> = deep_out.iter().map(|a| a.name.clone()).collect();
        deep_names.sort();
        assert_eq!(
            deep_names,
            vec!["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()]
        );

        let _ = fs::remove_dir_all(&root);
    }
}
