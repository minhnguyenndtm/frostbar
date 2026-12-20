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
