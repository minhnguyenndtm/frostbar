use frostbar::glazewm::{compute_toggle_commands, parse_monitors_value, DesktopToggleState};
use serde_json::json;

#[test]
fn handles_empty_and_negative_coordinate_monitors() {
    let empty = json!({ "monitors": [] });
    let mons = parse_monitors_value(&empty).expect("empty list parses");
    let (saved, cmds) = compute_toggle_commands(&mons, &DesktopToggleState::default());
    assert!(saved.is_none());
    assert!(cmds.is_empty());

    let single = json!({
        "monitors": [{
            "id": "m-neg",
            "deviceName": "\\\\.\\DISPLAY2",
            "x": -1920, "y": -1080, "width": 1920, "height": 1080,
            "hasFocus": true,
            "children": [
                { "type": "workspace", "id": "w2", "name": "2", "hasFocus": true, "isDisplayed": true, "children": [] }
            ]
        }]
    });
    let parsed = parse_monitors_value(&single).expect("single negative monitor");
    assert_eq!(parsed[0].x, -1920);
    assert_eq!(parsed[0].y, -1080);
    let (_, cmds) = compute_toggle_commands(&parsed, &DesktopToggleState::default());
    assert_eq!(cmds, vec!["focus --workspace 0"]);
}

#[test]
fn toggle_desktop_dual_monitors_saves_and_restores_exact_workspaces() {
    let dual = json!({
        "monitors": [
            {
                "id": "m1",
                "deviceName": "\\\\.\\DISPLAY1",
                "x": 0, "y": 0,
                "hasFocus": true,
                "children": [
                    { "type": "workspace", "name": "5", "hasFocus": true, "isDisplayed": true, "children": [] }
                ]
            },
            {
                "id": "m2",
                "deviceName": "\\\\.\\DISPLAY2",
                "x": -1080, "y": -1080,
                "hasFocus": false,
                "children": [
                    { "type": "workspace", "name": "2", "hasFocus": false, "isDisplayed": true, "children": [] }
                ]
            }
        ]
    });
    let mons = parse_monitors_value(&dual).expect("dual monitors");
    let (saved, cmds) = compute_toggle_commands(&mons, &DesktopToggleState::default());
    let saved = saved.expect("should save toggle state");
    assert_eq!(saved.focused_monitor_id.as_deref(), Some("m1"));
    assert_eq!(saved.workspaces.get("m1").map(String::as_str), Some("5"));
    assert_eq!(saved.workspaces.get("m2").map(String::as_str), Some("2"));
    assert_eq!(cmds, vec!["focus --workspace 0-2", "focus --workspace 0"]);

    let on_desk = json!({
        "monitors": [
            {
                "id": "m1",
                "deviceName": "\\\\.\\DISPLAY1",
                "x": 0, "y": 0,
                "hasFocus": true,
                "children": [
                    { "type": "workspace", "name": "0", "hasFocus": true, "isDisplayed": true, "children": [] },
                    { "type": "workspace", "name": "5", "hasFocus": false, "isDisplayed": false, "children": [] }
                ]
            },
            {
                "id": "m2",
                "deviceName": "\\\\.\\DISPLAY2",
                "x": -1080, "y": -1080,
                "hasFocus": false,
                "children": [
                    { "type": "workspace", "name": "0-2", "hasFocus": false, "isDisplayed": true, "children": [] },
                    { "type": "workspace", "name": "2", "hasFocus": false, "isDisplayed": false, "children": [] }
                ]
            }
        ]
    });
    let desk_mons = parse_monitors_value(&on_desk).expect("desk monitors");
    let (cleared, restore_cmds) = compute_toggle_commands(&desk_mons, &saved);
    assert!(cleared.is_none());
    assert_eq!(
        restore_cmds,
        vec!["focus --workspace 2", "focus --workspace 5"]
    );
}

#[test]
fn parse_monitors_handles_nested_containers_and_missing_fields() {
    let nested = json!({
        "monitors": [{
            "id": "m1",
            "children": [
                { "type": "non_workspace" },
                {
                    "type": "workspace",
                    "name": "1",
                    "isDisplayed": true,
                    "children": [{
                        "type": "split",
                        "children": [
                            { "type": "window", "id": "w1", "handle": 101, "title": "Editor", "processName": "zed", "hasFocus": true },
                            { "type": "split", "children": [
                                { "type": "window", "id": "w2" }
                            ]}
                        ]
                    }]
                }
            ]
        }]
    });
    let mons = parse_monitors_value(&nested).expect("nested parses");
    assert_eq!(mons.len(), 1);
    assert_eq!(mons[0].x, 0);
    assert_eq!(mons[0].workspaces.len(), 1);
    let wins = &mons[0].workspaces[0].windows;
    assert_eq!(wins.len(), 2);
    assert_eq!(wins[0].handle, 101);
    assert!(wins[0].has_focus);
    assert_eq!(wins[1].id, "w2");
    assert_eq!(wins[1].handle, 0);
    assert_eq!(wins[1].title, "");
    assert!(!wins[1].has_focus);
}
