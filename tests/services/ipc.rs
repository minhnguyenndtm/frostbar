use std::sync::Arc;
use std::time::Duration;

use frostbar::core::config::Config;
use frostbar::core::state::{
    AppState, AudioDevice, MediaState, WmMonitor, WmState, WmWindow, WmWorkspace,
};
use frostbar::services::actions::ActionSender;
use frostbar::services::audio::AudioSender;
use frostbar::services::ipc::{
    build_query_snapshot, parse_request, send_request_on_pipe, spawn_on_pipe, IpcRequest,
    MAX_IPC_REQUEST_BYTES,
};
use frostbar::wm::win32::BuiltinWmSender;
use frostbar::wm::{WmCommand, WmSender};

#[test]
fn ipc_parse_request_validates_schema_and_size_limit() {
    let q = parse_request(br#"{"op":"query"}"#).expect("parse query");
    assert_eq!(q, IpcRequest::Query { inspect: false });

    let qi = parse_request(br#"{"op":"query","inspect":true}"#).expect("parse query inspect");
    assert_eq!(qi, IpcRequest::Query { inspect: true });

    let c = parse_request(br#"{"op":"cmd","command":"focus --workspace 2"}"#).expect("parse cmd");
    assert_eq!(
        c,
        IpcRequest::Cmd {
            command: "focus --workspace 2".into()
        }
    );

    assert!(parse_request(b"").is_err());
    assert!(parse_request(b"{bad json").is_err());
    let oversized = vec![b'a'; MAX_IPC_REQUEST_BYTES + 1];
    assert!(parse_request(&oversized).is_err());
}

#[test]
fn ipc_query_snapshot_excludes_heavy_art_and_serializes_state() {
    let state = AppState::new(Config::default());
    if let Ok(mut wm) = state.wm.write() {
        *wm = WmState {
            connected: true,
            tiling_direction: "vertical".into(),
            monitors: vec![WmMonitor {
                id: "DISPLAY1".into(),
                device_name: "DISPLAY1".into(),
                x: 0,
                y: 0,
                has_focus: true,
                workspaces: vec![WmWorkspace {
                    name: "2".into(),
                    has_focus: true,
                    is_displayed: true,
                    layout_mode: "bsp".into(),
                    windows: vec![
                        WmWindow {
                            id: "77".into(),
                            handle: 77,
                            pid: 0,
                            title: "Editor".into(),
                            process_name: "code.exe".into(),
                            has_focus: true,
                            is_minimized: false,
                            has_notification: false,
                        },
                        WmWindow {
                            id: "88".into(),
                            handle: 88,
                            pid: 0,
                            title: "Chat".into(),
                            process_name: "chat.exe".into(),
                            has_focus: false,
                            is_minimized: true,
                            has_notification: true,
                        },
                    ],
                    ..Default::default()
                }],
            }],
            ..Default::default()
        };
    }
    if let Ok(mut audio) = state.audio.write() {
        audio.default_playback_id = "out1".into();
        audio.playback.push(AudioDevice {
            id: "out1".into(),
            name: "Speakers".into(),
            volume: 55,
            is_muted: false,
            is_default: true,
        });
    }
    if let Ok(mut media) = state.media.write() {
        *media = MediaState {
            title: "Song".into(),
            artist: "Artist".into(),
            is_playing: true,
            art_bgra: vec![255; 4096].into(),
            ..Default::default()
        };
    }

    let snap = build_query_snapshot(&state, None);
    assert_eq!(snap["ok"], true);
    assert_eq!(snap["focused_workspace"], "2");
    assert_eq!(snap["focused_hwnd"], 77);
    assert_eq!(snap["audio"]["volume"], 55);
    assert_eq!(snap["media"]["title"], "Song");
    assert!(snap["media"].get("art_bgra").is_none());
    assert!(snap.get("inspect").is_none());
    let wins = snap["monitors"][0]["workspaces"][0]["windows"]
        .as_array()
        .expect("windows array");
    assert_eq!(wins.len(), 2);
    assert_eq!(wins[0]["has_notification"], false);
    assert_eq!(wins[1]["has_notification"], true);
    assert_eq!(wins[1]["is_minimized"], true);
}

#[test]
fn ipc_named_pipe_roundtrip_query_and_cmd() {
    let state = Arc::new(AppState::new(Config::default()));
    let (builtin, wm_rx) = BuiltinWmSender::channel_for_test();
    let wm = WmSender::from_builtin(builtin);
    let (audio, _audio_rx) = AudioSender::channel_for_test();
    let (actions, _actions_rx) = ActionSender::channel_for_test();

    let pipe_name = format!(r"\\.\pipe\frostbar-ipc-test-{}", std::process::id());
    let server = spawn_on_pipe(pipe_name.clone(), state, wm, audio, actions);
    std::thread::sleep(Duration::from_millis(60));

    let q_raw = send_request_on_pipe(&pipe_name, &IpcRequest::Query { inspect: false }, 1000)
        .expect("query over named pipe");
    let q_json: serde_json::Value = serde_json::from_str(&q_raw).expect("valid query json");
    assert_eq!(q_json["ok"], true);
    assert_eq!(q_json["version"], env!("CARGO_PKG_VERSION"));

    let c_raw = send_request_on_pipe(
        &pipe_name,
        &IpcRequest::Cmd {
            command: "focus --workspace 3".into(),
        },
        1000,
    )
    .expect("cmd over named pipe");
    let c_json: serde_json::Value = serde_json::from_str(&c_raw).expect("valid cmd json");
    assert_eq!(c_json["ok"], true);
    assert_eq!(
        wm_rx.recv_timeout(Duration::from_millis(500)).ok(),
        Some(WmCommand::FocusWorkspace("3".into()))
    );

    let bad_raw = send_request_on_pipe(
        &pipe_name,
        &IpcRequest::Cmd {
            command: "definitely-not-a-command".into(),
        },
        1000,
    )
    .expect("bad cmd over named pipe");
    let bad_json: serde_json::Value = serde_json::from_str(&bad_raw).expect("valid err json");
    assert_eq!(bad_json["ok"], false);

    let send = |cmd: &str| -> serde_json::Value {
        let raw = send_request_on_pipe(
            &pipe_name,
            &IpcRequest::Cmd {
                command: cmd.into(),
            },
            1000,
        )
        .unwrap_or_else(|e| panic!("cmd '{cmd}' failed: {e}"));
        serde_json::from_str(&raw).expect("valid cmd json")
    };

    // Glass IPC commands and query fields
    let gv_json = send("glass-variant clear");
    assert_eq!(gv_json["ok"], true);
    assert_eq!(gv_json["glass_variant"], "clear");

    assert_eq!(send("glass-variant neon")["ok"], false);

    let ga_json = send("glass-appearance light");
    assert_eq!(ga_json["ok"], true);
    assert_eq!(ga_json["glass_appearance"], "light");

    assert_eq!(send("theme frost-glass")["theme"], "liquid-glass");
    assert_eq!(send("theme tahoe")["theme"], "liquid-glass");

    let q2_raw = send_request_on_pipe(&pipe_name, &IpcRequest::Query { inspect: false }, 1000)
        .expect("query2");
    let q2_json: serde_json::Value = serde_json::from_str(&q2_raw).expect("valid query2 json");
    assert_eq!(q2_json["theme"], "liquid-glass");
    assert_eq!(q2_json["glass_variant"], "clear");
    assert_eq!(q2_json["glass_appearance"], "light");

    // Reset global theme state so parallel tests remain isolated.
    frostbar::core::theme::set_glass_variant(frostbar::core::theme::GlassVariant::Regular);
    frostbar::core::theme::set_glass_appearance(frostbar::core::theme::GlassAppearance::Auto);
    frostbar::core::theme::apply_preset("frost");

    server.stop();
}

#[test]
fn ipc_named_pipe_consecutive_burst_has_no_race() {
    let state = Arc::new(AppState::new(Config::default()));
    let (builtin, wm_rx) = BuiltinWmSender::channel_for_test();
    let wm = WmSender::from_builtin(builtin);
    let (audio, _audio_rx) = AudioSender::channel_for_test();
    let (actions, _actions_rx) = ActionSender::channel_for_test();

    let pipe_name = format!(r"\\.\pipe\frostbar-ipc-burst-{}", std::process::id());
    let server = spawn_on_pipe(pipe_name.clone(), state, wm, audio, actions);

    // 10 consecutive query + cmd pairs with zero sleep and no external retry.
    for i in 1..=10 {
        let q_raw = send_request_on_pipe(&pipe_name, &IpcRequest::Query { inspect: false }, 500)
            .unwrap_or_else(|e| panic!("burst query #{i} failed: {e}"));
        let q_json: serde_json::Value = serde_json::from_str(&q_raw).expect("valid query json");
        assert_eq!(q_json["ok"], true, "query #{i}");

        let ws = ((i - 1) % 9 + 1).to_string();
        let c_raw = send_request_on_pipe(
            &pipe_name,
            &IpcRequest::Cmd {
                command: format!("focus --workspace {ws}"),
            },
            500,
        )
        .unwrap_or_else(|e| panic!("burst cmd #{i} failed: {e}"));
        let c_json: serde_json::Value = serde_json::from_str(&c_raw).expect("valid cmd json");
        assert_eq!(c_json["ok"], true, "cmd #{i}");
        assert_eq!(
            wm_rx.recv_timeout(Duration::from_millis(500)).ok(),
            Some(WmCommand::FocusWorkspace(ws))
        );
    }

    server.stop();

    // Missing pipe must fail cleanly within the bounded retry budget.
    let missing = format!(r"\\.\pipe\frostbar-ipc-missing-{}", std::process::id());
    let err = send_request_on_pipe(&missing, &IpcRequest::Query { inspect: false }, 40);
    assert!(err.is_err());
}

#[test]
fn ipc_volume_delta_saturates_instead_of_overflowing() {
    let state = AppState::new(Config::default());
    if let Ok(mut audio) = state.audio.write() {
        audio.default_playback_id = "out1".into();
        audio.playback.push(AudioDevice {
            id: "out1".into(),
            name: "Speakers".into(),
            volume: 80,
            is_muted: false,
            is_default: true,
        });
    }
    let (builtin, _wm_rx) = BuiltinWmSender::channel_for_test();
    let wm = WmSender::from_builtin(builtin);
    let (audio, _audio_rx) = AudioSender::channel_for_test();
    let (actions, _actions_rx) = ActionSender::channel_for_test();

    let high =
        frostbar::services::ipc::dispatch_cmd_text("volume +32767", &state, &wm, &audio, &actions);
    assert_eq!(high["ok"], true);
    assert_eq!(high["volume"], 100);

    let low =
        frostbar::services::ipc::dispatch_cmd_text("volume -32768", &state, &wm, &audio, &actions);
    assert_eq!(low["ok"], true);
    assert_eq!(low["volume"], 0);

    let pct_up =
        frostbar::services::ipc::dispatch_cmd_text("volume +5%", &state, &wm, &audio, &actions);
    assert_eq!(pct_up["ok"], true);
    assert_eq!(pct_up["volume"], 85);

    let pct_abs =
        frostbar::services::ipc::dispatch_cmd_text("volume 50%", &state, &wm, &audio, &actions);
    assert_eq!(pct_abs["ok"], true);
    assert_eq!(pct_abs["volume"], 50);
}
