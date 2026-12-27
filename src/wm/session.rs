//! Atomic workspace session persistence (`session.json`) across restarts.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::wm::tree::{BspNode, LayoutMode, Rect, WindowMode, WmTree};

pub const SESSION_VERSION: u32 = 1;
pub const LAYOUTS_VERSION: u32 = 1;
pub const MAX_LAYOUT_SNAPSHOTS: usize = 32;
pub const MAX_LAYOUT_NAME_LEN: usize = 32;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LayoutSnapshotStore {
    pub version: u32,
    #[serde(default)]
    pub snapshots: BTreeMap<String, WorkspaceLayoutSnapshot>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceLayoutSnapshot {
    #[serde(default)]
    pub workspaces: BTreeMap<String, WorkspaceSnapshot>,
    #[serde(default)]
    pub workspace_monitors: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WmSessionSnapshot {
    pub version: u32,
    pub workspaces: BTreeMap<String, WorkspaceSnapshot>,
    pub windows: Vec<WindowSnapshot>,
    pub scratchpad: Vec<isize>,
    #[serde(default)]
    pub marks: BTreeMap<char, isize>,
    #[serde(default)]
    pub named_scratchpads: BTreeMap<String, isize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WorkspaceSnapshot {
    pub layout_mode: LayoutMode,
    pub display_name: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowSnapshot {
    pub hwnd: isize,
    pub process_name: String,
    pub workspace_id: String,
    pub is_floating: bool,
}

fn frostbar_data_dir() -> PathBuf {
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        return PathBuf::from(local).join("frostbar");
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(profile).join(".config").join("frostbar");
    }
    PathBuf::from(".config").join("frostbar")
}

/// `%LOCALAPPDATA%\frostbar\session.json`, falling back to
/// `%USERPROFILE%\.config\frostbar\session.json`.
pub fn session_path() -> PathBuf {
    frostbar_data_dir().join("session.json")
}

/// `%LOCALAPPDATA%\frostbar\layouts.json`, falling back to
/// `%USERPROFILE%\.config\frostbar\layouts.json`.
pub fn layouts_path() -> PathBuf {
    frostbar_data_dir().join("layouts.json")
}

/// Validates a layout snapshot name (`1..=32` ASCII alphanumeric, `-`, or `_`).
pub fn validate_layout_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_LAYOUT_NAME_LEN {
        return None;
    }
    trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        .then(|| trimmed.to_string())
}

pub fn capture_session(tree: &WmTree) -> WmSessionSnapshot {
    let workspaces = tree
        .workspaces
        .iter()
        .map(|(name, ws)| {
            (
                name.clone(),
                WorkspaceSnapshot {
                    layout_mode: ws.layout_mode,
                    display_name: ws.display_name.clone(),
                },
            )
        })
        .collect();
    let mut windows: Vec<WindowSnapshot> = tree
        .windows
        .values()
        .map(|w| WindowSnapshot {
            hwnd: w.hwnd,
            process_name: w.process_name.clone(),
            workspace_id: w.workspace_id.clone(),
            is_floating: matches!(w.mode, WindowMode::Floating(_)),
        })
        .collect();
    windows.sort_by_key(|w| w.hwnd);
    let named_scratchpads: BTreeMap<String, isize> = tree
        .named_scratchpads
        .iter()
        .filter_map(|(name, slot)| slot.hwnd.map(|h| (name.clone(), h)))
        .collect();
    WmSessionSnapshot {
        version: SESSION_VERSION,
        workspaces,
        windows,
        scratchpad: tree.scratchpad.clone(),
        marks: tree.marks.clone(),
        named_scratchpads,
    }
}

pub(crate) fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("session.json");
    let tmp = parent.join(format!("{name}.{}.tmp", std::process::id()));
    let write_result = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        let _ = f.sync_all();
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

pub fn save_session(path: &Path, snap: &WmSessionSnapshot) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(snap)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    write_file_atomic(path, &bytes)
}

/// Returns `None` when the file is missing, unreadable, corrupt JSON, or has a
/// different `version`.
pub fn load_session(path: &Path) -> Option<WmSessionSnapshot> {
    let raw = std::fs::read_to_string(path).ok()?;
    let snap: WmSessionSnapshot = serde_json::from_str(&raw).ok()?;
    (snap.version == SESSION_VERSION).then_some(snap)
}

fn set_window_floating(tree: &mut WmTree, hwnd: isize, floating: bool) {
    let Some(win) = tree.windows.get(&hwnd).cloned() else {
        return;
    };
    let dir = tree.tiling_direction;
    match (floating, win.mode) {
        (true, WindowMode::Tiling) => {
            if let Some(ws) = tree.workspaces.get_mut(&win.workspace_id) {
                BspNode::remove(&mut ws.root, hwnd);
                if !ws.floating_order.contains(&hwnd) {
                    ws.floating_order.push(hwnd);
                }
            }
            let mon_rect = tree.focused_monitor().map(|m| m.rect).unwrap_or(Rect {
                left: 0,
                top: 0,
                right: 1280,
                bottom: 720,
            });
            let rect = mon_rect.centered(
                (mon_rect.width() as f32 * 0.6).round() as i32,
                (mon_rect.height() as f32 * 0.6).round() as i32,
            );
            if let Some(w) = tree.windows.get_mut(&hwnd) {
                w.mode = WindowMode::Floating(rect);
            }
        }
        (false, WindowMode::Floating(_)) => {
            if let Some(ws) = tree.workspaces.get_mut(&win.workspace_id) {
                ws.floating_order.retain(|&h| h != hwnd);
                if let Some(ref mut root) = ws.root {
                    root.insert_rightmost(hwnd, dir);
                } else {
                    ws.root = Some(BspNode::Leaf(hwnd));
                }
            }
            if let Some(w) = tree.windows.get_mut(&hwnd) {
                w.mode = WindowMode::Tiling;
            }
        }
        _ => {}
    }
}

pub fn apply_session(tree: &mut WmTree, snap: &WmSessionSnapshot, live_hwnds: &HashSet<isize>) {
    for (name, ws_snap) in &snap.workspaces {
        if let Some(ws) = tree.workspaces.get_mut(name) {
            ws.layout_mode = ws_snap.layout_mode;
            ws.display_name = ws_snap.display_name.clone();
        }
    }

    let named_hwnds: HashSet<isize> = snap.named_scratchpads.values().copied().collect();
    for w in &snap.windows {
        if !live_hwnds.contains(&w.hwnd) || !tree.windows.contains_key(&w.hwnd) {
            continue;
        }
        if tree.is_in_any_scratchpad(w.hwnd)
            || snap.scratchpad.contains(&w.hwnd)
            || named_hwnds.contains(&w.hwnd)
        {
            continue;
        }
        tree.move_window_to_workspace(w.hwnd, &w.workspace_id, false);
        set_window_floating(tree, w.hwnd, w.is_floating);
    }

    for &hwnd in &snap.scratchpad {
        if !live_hwnds.contains(&hwnd) || !tree.windows.contains_key(&hwnd) {
            continue;
        }
        if tree.is_in_any_scratchpad(hwnd) {
            continue;
        }
        tree.move_to_scratchpad(hwnd);
    }

    for (name, &hwnd) in &snap.named_scratchpads {
        if !live_hwnds.contains(&hwnd) || !tree.windows.contains_key(&hwnd) {
            continue;
        }
        if tree.is_in_any_scratchpad(hwnd) {
            continue;
        }
        tree.assign_named_scratchpad(name, hwnd, None, false);
    }

    for (&mark, &hwnd) in &snap.marks {
        if live_hwnds.contains(&hwnd) && tree.windows.contains_key(&hwnd) {
            tree.set_mark(mark, hwnd);
        }
    }
}

/// Captures non-desk workspace layout modes, display names, and monitor assignments.
pub fn capture_layout_snapshot(tree: &WmTree) -> WorkspaceLayoutSnapshot {
    let mut workspaces = BTreeMap::new();
    let mut workspace_monitors = BTreeMap::new();
    for (name, ws) in &tree.workspaces {
        if crate::wm::tree::is_desk_name(name) {
            continue;
        }
        workspaces.insert(
            name.clone(),
            WorkspaceSnapshot {
                layout_mode: ws.layout_mode,
                display_name: ws.display_name.clone(),
            },
        );
        if !ws.monitor_id.is_empty() {
            workspace_monitors.insert(name.clone(), ws.monitor_id.clone());
        }
    }
    WorkspaceLayoutSnapshot {
        workspaces,
        workspace_monitors,
    }
}

pub fn save_layouts_store(path: &Path, store: &LayoutSnapshotStore) -> std::io::Result<()> {
    let bytes = serde_json::to_vec_pretty(store)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    write_file_atomic(path, &bytes)
}

/// Returns `None` when the file is missing, unreadable, corrupt JSON, or has a
/// different `version`.
pub fn load_layouts_store(path: &Path) -> Option<LayoutSnapshotStore> {
    let raw = std::fs::read_to_string(path).ok()?;
    let store: LayoutSnapshotStore = serde_json::from_str(&raw).ok()?;
    (store.version == LAYOUTS_VERSION).then_some(store)
}

/// Saves a named snapshot atomically into `path`, enforcing `MAX_LAYOUT_SNAPSHOTS`.
pub fn save_named_layout(
    path: &Path,
    raw_name: &str,
    snap: WorkspaceLayoutSnapshot,
) -> std::io::Result<String> {
    let name = validate_layout_name(raw_name)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidInput, "invalid name"))?;
    let mut store = load_layouts_store(path).unwrap_or_else(|| LayoutSnapshotStore {
        version: LAYOUTS_VERSION,
        snapshots: BTreeMap::new(),
    });
    if !store.snapshots.contains_key(&name) && store.snapshots.len() >= MAX_LAYOUT_SNAPSHOTS {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "layout snapshot limit reached",
        ));
    }
    store.snapshots.insert(name.clone(), snap);
    save_layouts_store(path, &store)?;
    Ok(name)
}

pub fn load_named_layout(path: &Path, raw_name: &str) -> Option<WorkspaceLayoutSnapshot> {
    let name = validate_layout_name(raw_name)?;
    let store = load_layouts_store(path)?;
    store.snapshots.get(&name).cloned()
}

/// Applies saved workspace layouts, display names, and monitor assignments while skipping desk workspaces.
pub fn apply_layout_snapshot(tree: &mut WmTree, snap: &WorkspaceLayoutSnapshot) -> usize {
    let layouts: BTreeMap<String, (LayoutMode, Option<String>)> = snap
        .workspaces
        .iter()
        .map(|(k, v)| (k.clone(), (v.layout_mode, v.display_name.clone())))
        .collect();
    tree.apply_workspace_layouts(&layouts, &snap.workspace_monitors)
}
