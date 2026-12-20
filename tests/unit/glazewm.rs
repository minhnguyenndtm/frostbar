use frostbar::glazewm::{compute_toggle_commands, parse_monitors_value, DesktopToggleState};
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
