use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use frostbar::core::state::BtDeviceKind;
use frostbar::services::bluetooth::{classify_bt_device, resolve_bt_batteries, RawBtNode};
use frostbar::services::gpu::{
    format_vram_pair, parse_gpu_engine_instance, parse_gpu_memory_luid, parse_perf_counter_data,
    GpuChoice, GpuEngineTracker,
};
use frostbar::ui::popups::app_icon::{
    is_application_frame_host_path, is_windows_apps_package_path, load_appx_icon_bgra,
    parse_appx_logo_rel_path, pick_best_appx_logo_file,
};

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn pick<'a, T>(&mut self, items: &'a [T]) -> &'a T {
        let idx = (self.next_u64() as usize) % items.len();
        &items[idx]
    }
}

fn unique_tmp_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    std::env::temp_dir().join(format!("frostbar_t04_{tag}_{}_{nanos}", std::process::id()))
}

fn words(values: &[u32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

fn build_perf_block(kind: u32, body: Vec<u8>) -> Vec<u8> {
    let mut buf = Vec::with_capacity(48 + 16 + body.len());
    buf.extend_from_slice(&((48 + 16 + body.len()) as u32).to_le_bytes()); // total bytes
    buf.extend_from_slice(&1u32.to_le_bytes()); // 1 block
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&123_456_789u64.to_le_bytes()); // timestamp at 16..24
    buf.resize(48, 0);

    let block_size = (16 + body.len()) as u32;
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&kind.to_le_bytes());
    buf.extend_from_slice(&block_size.to_le_bytes());
    buf.extend_from_slice(&0u32.to_le_bytes());
    buf.extend_from_slice(&body);
    buf
}

fn make_single_perf_buffer() -> Vec<u8> {
    let mut body = words(&[12, 1, 7]); // head=12, 1 counter (id=7)
    body.extend(words(&[8, 16])); // len=8, val_size=16
    body.extend_from_slice(&42u64.to_le_bytes());
    build_perf_block(2, body) // PERF_SINGLE
}

fn make_multi_perf_buffer(name_utf16: &[u16]) -> Vec<u8> {
    let mut body = words(&[12, 1, 9]); // head=12, 1 counter (id=9)
    body.extend(words(&[0, 1])); // multi header, 1 instance
    let name_bytes_len = name_utf16.len() * 2;
    let padded_name = (8 + name_bytes_len + 3) & !3;
    body.extend(words(&[padded_name as u32, 0]));
    for unit in name_utf16 {
        body.extend_from_slice(&unit.to_le_bytes());
    }
    body.resize(body.len() + (padded_name - 8 - name_bytes_len), 0);
    body.extend(words(&[8, 16]));
    body.extend_from_slice(&999u64.to_le_bytes());
    build_perf_block(6, body) // PERF_MULTI
}

#[test]
fn uwp_path_manifest_and_logo_edge_cases() {
    // Host & WindowsApps package path boundaries.
    for path in [
        "",
        "   ",
        "ApplicationFrameHost",
        "C:\\WindowsApps\\App\\app.exe",
    ] {
        assert!(!is_application_frame_host_path(path));
    }
    assert!(is_application_frame_host_path(
        "C:\\WINDOWS\\System32\\APPLICATIONFRAMEHOST.EXE"
    ));
    // Contract: unquoted raw exe path (callers strip quotes/whitespace before checking).
    assert!(!is_application_frame_host_path(
        "  \"C:\\WINDOWS\\System32\\APPLICATIONFRAMEHOST.EXE\"  "
    ));
    assert!(is_application_frame_host_path(
        "c:/windows/system32/applicationframehost.exe"
    ));
    assert!(!is_windows_apps_package_path(""));
    assert!(!is_windows_apps_package_path(
        "C:\\Users\\demo\\AppData\\Local\\Microsoft\\WindowsApps\\wt.exe"
    ));
    assert!(is_windows_apps_package_path(
        "C:\\Program Files\\WindowsApps\\Microsoft.Calc_1.0\\CalculatorApp.exe"
    ));
    assert!(is_windows_apps_package_path(
        "\"c:/program files/windowsapps/pkg/app.exe\""
    ));

    // Manifest XML parsing: empty, Unicode, prefix collisions, quotes, traversal, absolute paths.
    assert_eq!(parse_appx_logo_rel_path(""), None);
    assert_eq!(
        parse_appx_logo_rel_path("<Package>tiếng việt 🚀</Package>"),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements notSquare44x44Logo="Assets\bad.png" />"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements Square44x44Logo="Assets\unclosed.png>"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements Square44x44Logo="..\escape.png" />"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements Square44x44Logo="/abs.png" />"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements Square44x44Logo="C:\abs.png" />"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(r#"<uap:VisualElements Square44x44Logo="   " />"#),
        None
    );
    assert_eq!(
        parse_appx_logo_rel_path(
            r#"<Properties DisplayName="Máy tính 🚀"><Logo>Assets\TiếngViệt.png</Logo></Properties>"#
        )
        .as_deref(),
        Some(r"Assets\TiếngViệt.png")
    );
    assert_eq!(
        parse_appx_logo_rel_path(
            r#"<!-- 😀 --><VisualElements Square44x44Logo='Assets/good.png' Square30x30Logo="Assets/old.png" />"#
        )
        .as_deref(),
        Some("Assets/good.png")
    );
    assert_eq!(
        parse_appx_logo_rel_path(
            r#"<VisualElements Square44x44Logo="../bad.png" Square30x30Logo="Assets/fallback.png" />"#
        )
        .as_deref(),
        Some("Assets/fallback.png")
    );

    // Picker & loader boundaries with temp dir.
    let dir = unique_tmp_dir("uwp_edge");
    let assets = dir.join("Assets");
    fs::create_dir_all(&assets).expect("mkdir");
    fs::create_dir_all(assets.join("Icon.png")).expect("mkdir dir named like png");
    fs::write(assets.join("Icon.txt"), b"not image").expect("write txt");
    fs::write(assets.join("Icon.contrast-black_targetsize-32.png"), b"bad").expect("write");
    fs::write(
        assets.join("Icon.targetsize-32_altform-unplated.png"),
        b"dark",
    )
    .expect("write");
    fs::write(
        assets.join("Icon.targetsize-32_altform-lightunplated.png"),
        b"light",
    )
    .expect("write");
    fs::write(dir.join("app.exe"), b"").expect("write exe");

    assert_eq!(pick_best_appx_logo_file(&dir, "", false), None);
    assert_eq!(pick_best_appx_logo_file(&dir, "..\\evil.png", false), None);
    assert_eq!(pick_best_appx_logo_file(&dir, "/abs.png", true), None);
    assert_eq!(
        pick_best_appx_logo_file(&dir, "Assets\\Icon.png", false)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .as_deref(),
        Some("Icon.targetsize-32_altform-unplated.png")
    );
    assert_eq!(
        pick_best_appx_logo_file(&dir, "Assets\\Icon.png", true)
            .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
            .as_deref(),
        Some("Icon.targetsize-32_altform-lightunplated.png")
    );

    // Zero size, missing manifest, invalid PNG bytes all return None cleanly.
    assert_eq!(load_appx_icon_bgra(&dir.join("app.exe"), 0, false), None);
    assert_eq!(load_appx_icon_bgra(&dir.join("app.exe"), 32, false), None);
    fs::write(
        dir.join("AppxManifest.xml"),
        r#"<VisualElements Square44x44Logo="Assets\Icon.png" />"#,
    )
    .expect("write manifest");
    assert_eq!(load_appx_icon_bgra(&dir.join("app.exe"), 32, false), None);
    assert_eq!(load_appx_icon_bgra(Path::new(""), 32, false), None);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn bluetooth_classify_and_resolve_edge_cases_and_fuzz() {
    assert_eq!(classify_bt_device(""), BtDeviceKind::Other);
    assert_eq!(classify_bt_device("   🎧   "), BtDeviceKind::Other);
    assert_eq!(classify_bt_device("MX MASTER 3S"), BtDeviceKind::Mouse);
    assert_eq!(classify_bt_device("Keychron K2"), BtDeviceKind::Keyboard);
    assert_eq!(
        classify_bt_device("AirPods Pro Hands-Free"),
        BtDeviceKind::Headphones
    );
    assert_eq!(classify_bt_device("JBL Flip"), BtDeviceKind::Speaker);
    assert_eq!(classify_bt_device("Xbox Controller"), BtDeviceKind::Gamepad);
    assert_eq!(classify_bt_device("iPhone 15"), BtDeviceKind::Phone);
    // Priority: mouse beats keyboard/headphone tokens in same name.
    assert_eq!(classify_bt_device("Mouse Headset"), BtDeviceKind::Mouse);

    assert!(resolve_bt_batteries(Vec::new()).is_empty());

    let nodes = vec![
        RawBtNode {
            container_id: "   ".into(),
            name: "  Tiếng Việt Audio".into(),
            connected: true,
            battery: Some(101), // out-of-range battery must be dropped
        },
        RawBtNode {
            container_id: "".into(),
            name: "🎧 Hands-Free AG Audio".into(),
            connected: true,
            battery: Some(255),
        },
        RawBtNode {
            container_id: " {ABC} ".into(),
            name: "Microsoft Bluetooth LE Enumerator".into(),
            connected: true,
            battery: Some(10),
        },
        RawBtNode {
            container_id: "{abc}".into(),
            name: "WH-1000XM5 Stereo".into(),
            connected: false,
            battery: Some(50),
        },
        RawBtNode {
            container_id: "{ABC}".into(),
            name: "WH-1000XM5".into(),
            connected: true,
            battery: None,
        },
        RawBtNode {
            container_id: "bat0".into(),
            name: "Keychron K8".into(),
            connected: true,
            battery: Some(0),
        },
        RawBtNode {
            container_id: "bat100".into(),
            name: "MX Anywhere".into(),
            connected: true,
            battery: Some(100),
        },
    ];
    let resolved = resolve_bt_batteries(nodes);
    assert_eq!(resolved.len(), 5);
    assert_eq!(resolved[0].name, "Keychron K8");
    assert_eq!(resolved[0].battery, Some(0));
    assert_eq!(resolved[1].name, "WH-1000XM5");
    assert_eq!(resolved[1].battery, Some(50));
    assert_eq!(resolved[2].name, "MX Anywhere");
    assert_eq!(resolved[2].battery, Some(100));
    assert!(resolved
        .iter()
        .any(|d| d.name == "Tiếng Việt" && d.battery.is_none()));
    assert!(resolved
        .iter()
        .any(|d| d.name == "🎧" && d.battery.is_none()));

    let mut rng = Rng::new(0xB700_F022_0003);
    let names = [
        "",
        " ",
        "Bluetooth Device",
        "Battery Service",
        "Audio",
        " Stereo",
        "🎧 Hands-Free",
        "Tai nghe Việt Audio",
        "MX Master",
        "Bose QC45",
        "DualSense",
        "Galaxy S24",
    ];
    let cids = ["", "  ", "{A}", "{a}", "cid-1", "CID-1", "漢字"];
    for _ in 0..200 {
        let count = (rng.next_u64() as usize) % 12;
        let mut batch = Vec::with_capacity(count);
        for _ in 0..count {
            let bat = match rng.next_u64() % 5 {
                0 => None,
                1 => Some(0),
                2 => Some(100),
                3 => Some(101),
                _ => Some((rng.next_u64() % 256) as u8),
            };
            batch.push(RawBtNode {
                container_id: (*rng.pick(&cids)).to_string(),
                name: (*rng.pick(&names)).to_string(),
                connected: (rng.next_u64() & 1) == 0,
                battery: bat,
            });
        }
        let out = resolve_bt_batteries(batch);
        for d in &out {
            assert!(d.connected);
            assert!(d.battery.is_none_or(|b| b <= 100));
            assert!(!d.name.is_empty());
        }
        for pair in out.windows(2) {
            let k0 = (pair[0].battery.is_none(), pair[0].battery.unwrap_or(255));
            let k1 = (pair[1].battery.is_none(), pair[1].battery.unwrap_or(255));
            assert!(k0 <= k1, "unsorted batteries: {out:?}");
        }
    }
}

#[test]
fn gpu_parsers_tracker_choice_vram_edge_cases_and_fuzz() {
    // Truncate valid single & multi buffers at every single byte offset.
    let single = make_single_perf_buffer();
    for len in 0..single.len() {
        let res = parse_perf_counter_data(&single[..len], [7], |_, _| {});
        assert_eq!(res, None, "single truncated at {len} should fail");
    }
    let mut single_hits = 0;
    assert_eq!(
        parse_perf_counter_data(&single, [7], |_, v| {
            single_hits += 1;
            assert_eq!(v[0], 42);
        }),
        Some(123_456_789)
    );
    assert_eq!(single_hits, 1);

    // Lone UTF-16 surrogate in multi-instance name becomes U+FFFD cleanly.
    let multi = make_multi_perf_buffer(&[0x0061, 0xD800, 0x0062, 0x0000]);
    for len in 0..multi.len() {
        let res = parse_perf_counter_data(&multi[..len], [9], |_, _| {});
        assert_eq!(res, None, "multi truncated at {len} should fail");
    }
    let mut seen_name = String::new();
    assert_eq!(
        parse_perf_counter_data(&multi, [9], |name, v| {
            seen_name = name.to_string();
            assert_eq!(v[0], 999);
        }),
        Some(123_456_789)
    );
    assert_eq!(seen_name, "a\u{FFFD}b");

    // Hostile header values: max counts, tiny name_size (<8), unknown block kind, oversized len.
    let hostile_buffers = [
        Vec::new(),
        vec![0u8; 39],
        {
            let mut b = vec![0u8; 48];
            b[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
            b
        },
        build_perf_block(99, words(&[0, 0, 0, 0])),
        build_perf_block(2, words(&[u32::MAX, 1, 7])),
        build_perf_block(2, words(&[12, u32::MAX, 7])),
        build_perf_block(6, words(&[12, 1, 9, 0, 1, 4, 0])), // name_size = 4 (< 8)
        build_perf_block(6, words(&[12, 1, 9, 0, u32::MAX])),
        build_perf_block(2, words(&[12, 1, 7, u32::MAX, 8, 1, 2])),
    ];
    for buf in &hostile_buffers {
        let _ = parse_perf_counter_data(buf, [7, 9], |_, _| {});
    }

    // Random byte fuzzing across N=1 and N=2.
    let mut rng = Rng::new(0x6900_F022_0004);
    let mut buf = Vec::new();
    for _ in 0..500 {
        let len = (rng.next_u64() as usize) % 128;
        buf.clear();
        for _ in 0..len {
            buf.push((rng.next_u64() & 0xFF) as u8);
        }
        if buf.len() >= 56 {
            // Occasionally stamp plausible block headers to probe deeper parser paths.
            if (rng.next_u64() & 3) == 0 {
                buf[4..8].copy_from_slice(&1u32.to_le_bytes());
                let kind = if (rng.next_u64() & 1) == 0 {
                    2u32
                } else {
                    6u32
                };
                buf[52..56].copy_from_slice(&kind.to_le_bytes());
            }
        }
        let _ = parse_perf_counter_data(&buf, [1], |_, _| {});
        let _ = parse_perf_counter_data(&buf, [1, 2], |_, _| {});
    }

    // Instance string parsers.
    for bad in [
        "",
        "luid_",
        "luid_0x0_0x0",
        "luid_0xGGGG_0x0_phys_0",
        "luid_0x0_0x0_phys_notnum",
        "luid_0xFFFFFFFFF_0x0_phys_0",
        "pid_123",
        "pid_abc_luid_0x0_0x1_phys_0_eng_0",
        "pid_1_luid_0x0_0x1_phys_0_eng_xyz",
        "pid_1_luid_0x0_0x1_phys_0_tiếng",
        "pid_999999999999_luid_0x0_0x1_phys_0_eng_0",
    ] {
        assert_eq!(parse_gpu_memory_luid(bad), None, "bad luid={bad:?}");
        assert_eq!(parse_gpu_engine_instance(bad), None, "bad engine={bad:?}");
    }
    assert_eq!(
        parse_gpu_memory_luid("luid_0x00000001_0x00000002_phys_0"),
        Some(0x0000_0001_0000_0002)
    );
    assert_eq!(
        parse_gpu_engine_instance("pid_42_luid_0x0_0xA_phys_2_eng_3_engtype_3D"),
        Some((42, 0xA, (2 << 16) | 3))
    );

    // GpuEngineTracker: backward timestamp, counter reset, clamping, multi-pid sum, empty clear.
    let mut tracker = GpuEngineTracker::default();
    assert!(tracker.next_load(100, &[((1, 10, 0), 50)]).is_empty());
    let l1 = tracker.next_load(90, &[((1, 10, 0), 80)]); // elapsed saturates to 0
    assert!(l1.is_empty());
    let l2 = tracker.next_load(100, &[((1, 10, 0), 10)]); // counter reset cur < prev
    assert!(l2.is_empty());
    let l3 = tracker.next_load(
        110,
        &[((1, 10, 0), 20), ((2, 10, 0), 999)], // pid 2 has no prev sample
    );
    assert_eq!(l3.get(&10).copied(), Some(1.0));
    let l4 = tracker.next_load(120, &[((1, 10, 0), 25), ((2, 10, 0), 1005)]);
    assert_eq!(l4.get(&10).copied(), Some(1.0)); // (5 + 6) / 10 clamped to 1.0
    assert!(tracker.next_load(130, &[]).is_empty());

    // GpuChoice: empty, hysteresis, sleeping boundary, disappearing card.
    let mut choice = GpuChoice::default();
    assert_eq!(choice.next(&[]), None);
    assert!(choice.sleeps(99));
    assert_eq!(choice.next(&[(1, 0.005)]), Some(1));
    assert!(choice.sleeps(1));
    assert_eq!(choice.next(&[(1, 0.5), (2, 0.55)]), Some(2)); // new card 2 (0.55) beats smoothed card 1 (0.1535)
    assert_eq!(choice.next(&[(2, 0.8)]), Some(2));
    assert!(!choice.sleeps(2));
    assert_eq!(choice.next(&[(1, 0.8)]), Some(1)); // card 2 disappeared

    let mut hyst = GpuChoice::default();
    assert_eq!(hyst.next(&[(1, 0.5)]), Some(1));
    assert_eq!(hyst.next(&[(1, 0.5), (2, 0.55)]), Some(1)); // stays under +0.1 hysteresis
    assert_eq!(hyst.next(&[(1, 0.5), (2, 0.8)]), Some(2)); // ema[2]=0.625 crosses +0.1 threshold

    // VRAM formatter boundaries.
    const GIB: u64 = 1024 * 1024 * 1024;
    assert_eq!(format_vram_pair(0, 0), "0 / 0 MB");
    assert_eq!(format_vram_pair(GIB, GIB / 2), "1024 / 512 MB");
    assert_eq!(format_vram_pair(GIB, GIB), "1.0 / 1.0 GB");
    assert!(!format_vram_pair(u64::MAX, u64::MAX).is_empty());
}
