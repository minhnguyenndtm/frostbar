use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tungstenite::{client, Message, WebSocket};

use crate::state::{
    AppState, GlazeMonitor, GlazeWindow, GlazeWorkspace, DIRTY_GLAZEWM,
};

const SUB_CMD: &str = "sub -e workspace_activated workspace_deactivated workspace_updated focus_changed focused_container_moved window_managed window_unmanaged binding_modes_changed pause_changed tiling_direction_changed monitor_added monitor_updated monitor_removed";

#[derive(Clone)]
pub struct GlazeSender {
    tx: mpsc::Sender<String>,
}

impl GlazeSender {
    pub fn send(&self, subcommand: impl Into<String>) {
        let cmd = subcommand.into();
        let _ = self.tx.send(cmd);
    }
}

pub fn spawn(state: Arc<AppState>) -> GlazeSender {
    let port = state.config.glazewm_port;
    let (tx, rx) = mpsc::channel::<String>();
    thread::Builder::new()
        .name("glazewm-ipc".into())
        .spawn(move || run_loop(state, port, rx))
        .expect("spawn glazewm thread");
    GlazeSender { tx }
}

fn connect_ws(port: u16) -> Option<WebSocket<TcpStream>> {
    let addr = format!("127.0.0.1:{port}").parse().ok()?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_millis(800)).ok()?;
    stream.set_nodelay(true).ok()?;
    stream.set_read_timeout(Some(Duration::from_millis(50))).ok()?;
    stream.set_write_timeout(Some(Duration::from_millis(800))).ok()?;
    let url = format!("ws://127.0.0.1:{port}");
    let (ws, _) = client(url, stream).ok()?;
    Some(ws)
}

fn run_loop(state: Arc<AppState>, port: u16, rx: mpsc::Receiver<String>) {
    loop {
        let Some(mut ws) = connect_ws(port) else {
            mark_disconnected(&state);
            // Drain stale commands while disconnected
            while rx.try_recv().is_ok() {}
            thread::sleep(Duration::from_millis(1200));
            continue;
        };

        {
            if let Ok(mut g) = state.glaze.write() {
                g.connected = true;
            }
        }
        let _ = ws.send(Message::Text(SUB_CMD.into()));
        send_queries(&mut ws);

        let mut need_refresh = false;
        let mut refresh_at = Instant::now();
        let mut disconnected = false;

        while !disconnected {
            // Send queued user commands first
            while let Ok(cmd) = rx.try_recv() {
                let msg = format!("c {cmd}");
                if ws.send(Message::Text(msg.into())).is_err() {
                    disconnected = true;
                    break;
                }
            }
            if disconnected {
                break;
            }

            if need_refresh && Instant::now() >= refresh_at {
                need_refresh = false;
                if !send_queries(&mut ws) {
                    break;
                }
            }

            match ws.read() {
                Ok(Message::Text(txt)) => {
                    if let Ok(val) = serde_json::from_str::<Value>(txt.as_str()) {
                        let msg_type = val.get("messageType").and_then(|v| v.as_str()).unwrap_or("");
                        if msg_type == "client_response" {
                            if handle_query_response(&state, &val) {
                                state.notify(DIRTY_GLAZEWM);
                            }
                        } else if msg_type == "event_subscription" {
                            need_refresh = true;
                            refresh_at = Instant::now() + Duration::from_millis(30);
                        }
                    }
                }
                Ok(Message::Ping(p)) => {
                    if ws.send(Message::Pong(p)).is_err() {
                        break;
                    }
                }
                Ok(Message::Close(_)) => break,
                Ok(_) => {}
                Err(tungstenite::Error::Io(ref e))
                    if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => break,
            }
        }

        let _ = ws.close(None);
        mark_disconnected(&state);
        thread::sleep(Duration::from_millis(1200));
    }
}

fn mark_disconnected(state: &AppState) {
    let changed = if let Ok(mut g) = state.glaze.write() {
        if g.connected {
            g.connected = false;
            true
        } else {
            false
        }
    } else {
        false
    };
    if changed {
        state.notify(DIRTY_GLAZEWM);
    }
}

fn send_queries(ws: &mut WebSocket<TcpStream>) -> bool {
    for q in [
        "query monitors",
        "query tiling-direction",
        "query binding-modes",
        "query paused",
    ] {
        if ws.send(Message::Text(q.into())).is_err() {
            return false;
        }
    }
    true
}

fn handle_query_response(state: &AppState, val: &Value) -> bool {
    let client_msg = val
        .get("clientMessage")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let Some(data) = val.get("data") else {
        return false;
    };
    let Ok(mut g) = state.glaze.write() else {
        return false;
    };

    match client_msg {
        "query monitors" => {
            if let Some(monitors) = parse_monitors_value(data) {
                // Update previous workspace tracking
                let focused_ws = monitors
                    .iter()
                    .flat_map(|m| &m.workspaces)
                    .find(|w| w.has_focus)
                    .map(|w| w.name.clone());
                if let Some(cur) = focused_ws {
                    if let Some(last) = g.last_focused_ws.clone() {
                        if last != cur {
                            g.prev_workspace = Some(last);
                        }
                    }
                    g.last_focused_ws = Some(cur);
                }
                g.monitors = monitors;
                return true;
            }
        }
        "query tiling-direction" => {
            if let Some(dir) = data.get("tilingDirection").and_then(|v| v.as_str()) {
                g.tiling_direction = dir.to_string();
                return true;
            }
        }
        "query binding-modes" => {
            if let Some(arr) = data.get("bindingModes").and_then(|v| v.as_array()) {
                g.binding_modes = arr
                    .iter()
                    .filter_map(|m| {
                        let name = m.get("name").and_then(|v| v.as_str())?.to_string();
                        let display = m
                            .get("displayName")
                            .and_then(|v| v.as_str())
                            .map(|s| s.to_string());
                        Some((name, display))
                    })
                    .collect();
                return true;
            }
        }
        "query paused" => {
            if let Some(p) = data.as_bool() {
                g.paused = p;
                return true;
            }
        }
        _ => {}
    }
    false
}

fn collect_windows_recursive(node: &Value, out: &mut Vec<GlazeWindow>) {
    let typ = node.get("type").and_then(|v| v.as_str()).unwrap_or("");
    if typ == "window" {
        let id = node
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let handle = node.get("handle").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
        let title = node
            .get("title")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let process_name = node
            .get("processName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let has_focus = node
            .get("hasFocus")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        out.push(GlazeWindow {
            id,
            handle,
            title,
            process_name,
            has_focus,
        });
        return;
    }
    if let Some(children) = node.get("children").and_then(|v| v.as_array()) {
        for ch in children {
            collect_windows_recursive(ch, out);
        }
    }
}

pub fn parse_monitors_value(data: &Value) -> Option<Vec<GlazeMonitor>> {
    let arr = data.get("monitors")?.as_array()?;
    let mut monitors = Vec::with_capacity(arr.len());
    for m in arr {
        let id = m.get("id").and_then(|v| v.as_str()).unwrap_or("").to_string();
        let device_name = m
            .get("deviceName")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let x = m.get("x").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let y = m.get("y").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
        let has_focus = m.get("hasFocus").and_then(|v| v.as_bool()).unwrap_or(false);
        let mut workspaces = Vec::new();
        if let Some(children) = m.get("children").and_then(|v| v.as_array()) {
            for w in children {
                if w.get("type").and_then(|v| v.as_str()) != Some("workspace") {
                    continue;
                }
                let name = w
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let display_name = w
                    .get("displayName")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string());
                let ws_focus = w.get("hasFocus").and_then(|v| v.as_bool()).unwrap_or(false);
                let is_displayed = w
                    .get("isDisplayed")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                let mut windows = Vec::new();
                collect_windows_recursive(w, &mut windows);
                workspaces.push(GlazeWorkspace {
                    name,
                    display_name,
                    has_focus: ws_focus,
                    is_displayed,
                    windows,
                });
            }
        }
        monitors.push(GlazeMonitor {
            id,
            device_name,
            x,
            y,
            has_focus,
            workspaces,
        });
    }
    Some(monitors)
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct DesktopToggleState {
    #[serde(rename = "focusedMonitorId")]
    focused_monitor_id: Option<String>,
    #[serde(default)]
    workspaces: std::collections::HashMap<String, String>,
}

fn desk_name(i: usize) -> String {
    if i == 0 {
        "0".to_string()
    } else {
        format!("0-{}", i + 1)
    }
}

fn is_desk(name: &str) -> bool {
    name == "0" || name.strip_prefix("0-").is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn compute_toggle_commands(
    monitors: &[GlazeMonitor],
    prev: &DesktopToggleState,
) -> (Option<DesktopToggleState>, Vec<String>) {
    if monitors.is_empty() {
        return (None, Vec::new());
    }
    let focused_idx = monitors
        .iter()
        .position(|m| m.has_focus || m.workspaces.iter().any(|w| w.has_focus))
        .unwrap_or(0);
    fn displayed_name(m: &GlazeMonitor) -> Option<&str> {
        m.workspaces
            .iter()
            .find(|w| w.is_displayed)
            .map(|w| w.name.as_str())
    }
    let all_on_desk = monitors
        .iter()
        .all(|m| displayed_name(m).is_some_and(is_desk));

    let mut cmds = Vec::new();
    if !all_on_desk {
        let mut next_ws = prev.workspaces.clone();
        for mon in monitors {
            if let Some(cur) = displayed_name(mon) {
                if !is_desk(cur) {
                    next_ws.insert(mon.id.clone(), cur.to_string());
                }
            }
        }
        let saved = DesktopToggleState {
            focused_monitor_id: Some(monitors[focused_idx].id.clone()),
            workspaces: next_ws,
        };
        let mut switched_other = false;
        for (i, mon) in monitors.iter().enumerate() {
            if i == focused_idx {
                continue;
            }
            let target = desk_name(i);
            if displayed_name(mon) != Some(target.as_str()) {
                cmds.push(format!("focus --workspace {target}"));
                switched_other = true;
            }
        }
        let final_target = desk_name(focused_idx);
        if displayed_name(&monitors[focused_idx]) != Some(final_target.as_str()) || switched_other {
            cmds.push(format!("focus --workspace {final_target}"));
        }
        (Some(saved), cmds)
    } else {
        let final_idx = prev
            .focused_monitor_id
            .as_ref()
            .and_then(|id| monitors.iter().position(|m| &m.id == id))
            .unwrap_or(focused_idx);
        let targets: Vec<Option<String>> = monitors
            .iter()
            .map(|mon| {
                if let Some(saved) = prev.workspaces.get(&mon.id) {
                    if !is_desk(saved) {
                        return Some(saved.clone());
                    }
                }
                mon.workspaces
                    .iter()
                    .find(|w| !is_desk(&w.name))
                    .map(|w| w.name.clone())
            })
            .collect();
        for (i, t) in targets.iter().enumerate() {
            if i == final_idx {
                continue;
            }
            if let Some(name) = t {
                cmds.push(format!("focus --workspace {name}"));
            }
        }
        if let Some(name) = &targets[final_idx] {
            cmds.push(format!("focus --workspace {name}"));
        }
        (None, cmds)
    }
}

pub fn run_toggle_desktop(port: u16) {
    let Some(mut ws) = connect_ws(port) else {
        return;
    };
    let _ = ws.send(Message::Text("query monitors".into()));
    let mut monitors = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if let Ok(Message::Text(txt)) = ws.read() {
            if let Ok(val) = serde_json::from_str::<Value>(txt.as_str()) {
                if val.get("clientMessage").and_then(|v| v.as_str()) == Some("query monitors") {
                    if let Some(data) = val.get("data") {
                        monitors = parse_monitors_value(data).unwrap_or_default();
                        break;
                    }
                }
            }
        }
    }
    if monitors.is_empty() {
        let _ = ws.close(None);
        return;
    }

    let state_path = std::env::temp_dir().join("glazewm-toggle-desktop.json");
    let prev: DesktopToggleState = std::fs::read_to_string(&state_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let (save_opt, cmds) = compute_toggle_commands(&monitors, &prev);
    if let Some(save) = save_opt {
        if let Ok(json) = serde_json::to_string(&save) {
            let _ = std::fs::write(&state_path, json);
        }
    }
    for cmd in cmds {
        let _ = ws.send(Message::Text(format!("c {cmd}").into()));
    }
    // Wait briefly for responses to flush
    let _ = ws.flush();
    thread::sleep(Duration::from_millis(60));
    let _ = ws.close(None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_monitors_and_toggle_desktop_logic() {
        let sample = json!({
            "monitors": [
                {
                    "id": "m0",
                    "deviceName": "\\\\.\\DISPLAY2",
                    "x": -1080, "y": -1080, "width": 1920, "height": 1080,
                    "hasFocus": true,
                    "children": [
                        {
                            "type": "workspace", "id": "w1", "name": "1",
                            "hasFocus": true, "isDisplayed": true,
                            "children": [
                                {
                                    "type": "split",
                                    "children": [
                                        {
                                            "type": "window", "id": "win1", "handle": 123,
                                            "title": "Editor", "processName": "code",
                                            "hasFocus": true, "state": { "type": "tiling" }
                                        }
                                    ]
                                }
                            ]
                        },
                        { "type": "workspace", "id": "w0", "name": "0", "hasFocus": false, "isDisplayed": false, "children": [] }
                    ]
                },
                {
                    "id": "m1",
                    "deviceName": "\\\\.\\DISPLAY1",
                    "x": 0, "y": 0, "width": 1366, "height": 768,
                    "hasFocus": false,
                    "children": [
                        { "type": "workspace", "id": "w5", "name": "5", "hasFocus": false, "isDisplayed": true, "children": [] },
                        { "type": "workspace", "id": "w02", "name": "0-2", "hasFocus": false, "isDisplayed": false, "children": [] }
                    ]
                }
            ]
        });

        let mut monitors = parse_monitors_value(&sample).expect("parse monitors");
        assert_eq!(monitors.len(), 2);
        assert_eq!(monitors[0].workspaces[0].windows.len(), 1);
        assert_eq!(monitors[0].workspaces[0].windows[0].process_name, "code");
        assert_eq!(monitors[0].x, -1080);

        let (saved, cmds) = compute_toggle_commands(&monitors, &DesktopToggleState::default());
        assert!(saved.is_some());
        assert_eq!(cmds, vec!["focus --workspace 0-2", "focus --workspace 0"]);

        // Simulate both monitors now on 0 / 0-2 -> restore back to 5 then 1
        monitors[0].workspaces[0].is_displayed = false;
        monitors[0].workspaces[1].is_displayed = true;
        monitors[1].workspaces[0].is_displayed = false;
        monitors[1].workspaces[1].is_displayed = true;

        let (saved2, restore_cmds) = compute_toggle_commands(&monitors, &saved.unwrap());
        assert!(saved2.is_none());
        assert_eq!(
            restore_cmds,
            vec!["focus --workspace 5", "focus --workspace 1"]
        );
    }
}
