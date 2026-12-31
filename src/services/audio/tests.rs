use super::com::friendly_process_name;
use super::*;
use crate::core::state::AppAudioSession;

fn device(id: &str, name: &str, volume: u8, is_muted: bool, is_default: bool) -> AudioDevice {
    AudioDevice {
        id: id.to_string(),
        name: name.to_string(),
        volume,
        is_muted,
        is_default,
    }
}

fn base() -> AudioDevice {
    device("{id-1}", "Speakers", 50, false, true)
}

#[test]
fn devices_eq_empty_slices_are_equal() {
    assert!(devices_eq(&[], &[]));
}

#[test]
fn devices_eq_identical_lists_are_equal() {
    let a = vec![base(), device("{id-2}", "Headset", 10, true, false)];
    let b = a.clone();
    assert!(devices_eq(&a, &b));
}

#[test]
fn devices_eq_length_mismatch_is_not_equal() {
    let a = vec![base()];
    let b = vec![base(), base()];
    assert!(!devices_eq(&a, &b));
    assert!(!devices_eq(&b, &a));
    assert!(!devices_eq(&[], &a));
}

#[test]
fn devices_eq_detects_id_difference() {
    let a = vec![base()];
    let b = vec![device("{other}", "Speakers", 50, false, true)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn devices_eq_detects_name_difference() {
    let a = vec![base()];
    let b = vec![device("{id-1}", "Headphones", 50, false, true)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn devices_eq_detects_volume_difference() {
    let a = vec![base()];
    let b = vec![device("{id-1}", "Speakers", 51, false, true)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn devices_eq_detects_mute_difference() {
    let a = vec![base()];
    let b = vec![device("{id-1}", "Speakers", 50, true, true)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn devices_eq_detects_default_difference() {
    let a = vec![base()];
    let b = vec![device("{id-1}", "Speakers", 50, false, false)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn devices_eq_compares_all_elements_not_just_first() {
    let a = vec![base(), device("{id-2}", "Headset", 10, true, false)];
    let b = vec![base(), device("{id-2}", "Headset", 11, true, false)];
    assert!(!devices_eq(&a, &b));
}

#[test]
fn friendly_process_name_strips_directory_and_exe() {
    assert_eq!(
        friendly_process_name(r"C:\Program Files\Spotify\Spotify.exe"),
        "Spotify"
    );
    assert_eq!(friendly_process_name("firefox.exe"), "firefox");
    assert_eq!(friendly_process_name(r"\\server\share\Tool.EXE"), "Tool");
    assert_eq!(friendly_process_name("/usr/bin/app"), "app");
}

#[test]
fn friendly_process_name_handles_empty_and_fallback() {
    assert_eq!(friendly_process_name(""), "");
    assert_eq!(friendly_process_name("   "), "");
    assert_eq!(friendly_process_name(r"C:\Windows\"), "");
    assert_eq!(friendly_process_name(r"C:\Tools\my.app"), "my.app");
}

#[test]
fn app_audio_session_equality() {
    let a = AppAudioSession {
        id: "sid-1".into(),
        pid: 42,
        name: "Spotify".into(),
        volume: 75,
        is_muted: false,
        is_active: true,
    };
    assert_eq!(a, a.clone());
    let mut b = a.clone();
    b.volume = 76;
    assert_ne!(a, b);
    let mut c = a.clone();
    c.is_muted = true;
    assert_ne!(a, c);
    let mut d = a.clone();
    d.name = "Other".into();
    assert_ne!(a, d);
    let mut e = a.clone();
    e.id = "sid-2".into();
    assert_ne!(a, e);
    let mut f = a.clone();
    f.pid = 43;
    assert_ne!(a, f);
    let mut g = a.clone();
    g.is_active = false;
    assert_ne!(a, g);
}

#[test]
fn fast_volume_update_mutates_only_on_change() {
    let state = AppState::new(crate::core::config::Config::default());
    if let Ok(mut g) = state.audio.write() {
        g.default_playback_id = "{id-1}".into();
        g.playback = vec![base()];
    }
    assert!(!apply_fast_volume_update(&state, 50, false));
    assert!(apply_fast_volume_update(&state, 62, true));
    let g = state.audio.read().unwrap();
    assert_eq!(g.default_playback().unwrap().volume, 62);
    assert!(g.default_playback().unwrap().is_muted);
}

#[test]
fn fast_recording_update_mutates_only_on_change() {
    let state = AppState::new(crate::core::config::Config::default());
    if let Ok(mut g) = state.audio.write() {
        g.default_recording_id = "{mic-1}".into();
        g.recording = vec![device("{mic-1}", "Microphone", 80, false, true)];
    }
    assert!(!apply_fast_recording_update(&state, 80, false));
    assert!(apply_fast_recording_update(&state, 80, true));
    {
        let g = state.audio.read().unwrap();
        assert!(g.default_recording().unwrap().is_muted);
        assert_eq!(g.default_recording().unwrap().volume, 80);
    }
    assert!(!apply_fast_recording_update(&state, 80, true));
    assert!(apply_fast_recording_update(&state, 65, false));
    {
        let g = state.audio.read().unwrap();
        assert_eq!(g.default_recording().unwrap().volume, 65);
        assert!(!g.default_recording().unwrap().is_muted);
    }
}

#[test]
fn next_audio_output_id_cycles_and_handles_edges() {
    assert_eq!(next_audio_output_id(&[]), None);
    assert_eq!(next_audio_output_id(&[base()]), None);

    let two = vec![
        device("{id-1}", "Speakers", 50, false, true),
        device("{id-2}", "Headset", 60, false, false),
    ];
    assert_eq!(next_audio_output_id(&two), Some("{id-2}".into()));

    let two_wrap = vec![
        device("{id-1}", "Speakers", 50, false, false),
        device("{id-2}", "Headset", 60, false, true),
    ];
    assert_eq!(next_audio_output_id(&two_wrap), Some("{id-1}".into()));

    let three_mid = vec![
        device("{id-1}", "Speakers", 50, false, false),
        device("{id-2}", "Headset", 60, false, true),
        device("{id-3}", "Monitor", 70, false, false),
    ];
    assert_eq!(next_audio_output_id(&three_mid), Some("{id-3}".into()));

    let three_wrap = vec![
        device("{id-1}", "Speakers", 50, false, false),
        device("{id-2}", "Headset", 60, false, false),
        device("{id-3}", "Monitor", 70, false, true),
    ];
    assert_eq!(next_audio_output_id(&three_wrap), Some("{id-1}".into()));

    let no_default = vec![
        device("{id-1}", "Speakers", 50, false, false),
        device("{id-2}", "Headset", 60, false, false),
        device("{id-3}", "Monitor", 70, false, false),
    ];
    assert_eq!(next_audio_output_id(&no_default), Some("{id-1}".into()));
}
