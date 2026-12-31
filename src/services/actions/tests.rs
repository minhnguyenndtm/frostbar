use windows::core::GUID;

use super::power::{
    build_clipboard_image_from_dib, build_clipboard_image_from_png, build_dib_from_rgba,
    build_dropfiles_bytes, decode_dib_to_rgba, fit_thumb_dims, format_colorref_hex,
    format_colorref_rgb, guid_to_string, next_power_plan_guid, parse_guid, CLR_INVALID,
};
use super::wide_null;
use crate::core::state::{
    AppState, ClipboardImage, ClipboardKind, PowerPlan, MAX_CLIPBOARD_IMAGES,
};

#[test]
fn wide_null_empty_string_yields_only_terminator() {
    assert_eq!(wide_null(""), vec![0u16]);
}

#[test]
fn wide_null_ascii_matches_utf16_with_terminator() {
    let expected: Vec<u16> = "frostbar"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    assert_eq!(wide_null("frostbar"), expected);
}

#[test]
fn wide_null_vietnamese_unicode_is_utf16_encoded() {
    let s = "Tiếng Việt";
    let got = wide_null(s);
    let expected: Vec<u16> = s.encode_utf16().chain(std::iter::once(0)).collect();
    assert_eq!(got, expected);
    assert_eq!(got.last(), Some(&0u16));
}

#[test]
fn wide_null_emoji_uses_surrogate_pairs() {
    let s = "🎵";
    let got = wide_null(s);
    assert_eq!(got.len(), 3);
    assert_eq!(got[..2], s.encode_utf16().collect::<Vec<u16>>()[..]);
    assert_eq!(got[2], 0);
}

#[test]
fn wide_null_has_exactly_one_terminator_at_end() {
    let got = wide_null("a\0b");
    assert_eq!(got.len(), 4);
    assert_eq!(got[3], 0);
    assert_eq!(got.iter().filter(|&&c| c == 0).count(), 2);
}

#[test]
fn guid_round_trip_preserves_value() {
    let g = GUID::from_values(
        0x12345678,
        0x9abc,
        0xdef0,
        [0x01, 0x23, 0x45, 0x67, 0x89, 0xab, 0xcd, 0xef],
    );
    let s = guid_to_string(&g);
    assert_eq!(s, "12345678-9abc-def0-0123-456789abcdef");
    assert_eq!(parse_guid(&s), Some(g));
}

#[test]
fn guid_to_string_pads_with_leading_zeros() {
    let g = GUID::from_values(0x1, 0x2, 0x3, [0, 0, 0, 0, 0, 0, 0, 0xff]);
    assert_eq!(guid_to_string(&g), "00000001-0002-0003-0000-0000000000ff");
}

#[test]
fn parse_guid_accepts_lowercase() {
    let g = parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9").expect("valid GUID");
    assert_eq!(g, GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9));
}

#[test]
fn parse_guid_accepts_uppercase_and_matches_lowercase() {
    let upper = parse_guid("870AF99C-171D-4F9E-AF0D-E63DF40C2BC9");
    let lower = parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9");
    assert!(upper.is_some());
    assert_eq!(upper, lower);
}

#[test]
fn parse_guid_accepts_unhyphenated_form() {
    let g = parse_guid("870af99c171d4f9eaf0de63df40c2bc9");
    assert_eq!(g, parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9"));
    assert!(g.is_some());
}

#[test]
fn parse_guid_rejects_braced_form() {
    assert!(parse_guid("{870af99c-171d-4f9e-af0d-e63df40c2bc9}").is_none());
}

#[test]
fn parse_guid_rejects_empty_string() {
    assert!(parse_guid("").is_none());
}

#[test]
fn parse_guid_rejects_short_input() {
    assert!(parse_guid("870af99c-171d-4f9e").is_none());
}

#[test]
fn parse_guid_rejects_too_long_input() {
    assert!(parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bc9-00").is_none());
}

#[test]
fn parse_guid_rejects_non_hex_characters() {
    assert!(parse_guid("g70af99c-171d-4f9e-af0d-e63df40c2bc9").is_none());
    assert!(parse_guid("870af99c-171d-4f9e-af0d-e63df40c2bcz").is_none());
    // 32 UTF-8 bytes of multibyte chars must return None instead of panicking on slicing.
    assert!(parse_guid("éééééééééééééééé").is_none());
    assert!(parse_guid("0123456é0123456789abcdef0123456").is_none());
}

#[test]
fn format_colorref_decodes_bgr_and_rejects_invalid() {
    assert_eq!(format_colorref_hex(0x0000_0000), Some("#000000".into()));
    assert_eq!(
        format_colorref_rgb(0x0000_0000),
        Some("rgb(0, 0, 0)".into())
    );
    assert_eq!(format_colorref_hex(0x00FF_FFFF), Some("#FFFFFF".into()));
    assert_eq!(
        format_colorref_rgb(0x00FF_FFFF),
        Some("rgb(255, 255, 255)".into())
    );
    // Win32 COLORREF is 0x00BBGGRR.
    assert_eq!(format_colorref_hex(0x0000_00FF), Some("#FF0000".into()));
    assert_eq!(
        format_colorref_rgb(0x0000_00FF),
        Some("rgb(255, 0, 0)".into())
    );
    assert_eq!(format_colorref_hex(0x0000_FF00), Some("#00FF00".into()));
    assert_eq!(
        format_colorref_rgb(0x0000_FF00),
        Some("rgb(0, 255, 0)".into())
    );
    assert_eq!(format_colorref_hex(0x00FF_0000), Some("#0000FF".into()));
    assert_eq!(
        format_colorref_rgb(0x00FF_0000),
        Some("rgb(0, 0, 255)".into())
    );
    assert_eq!(format_colorref_hex(0x0056_3412), Some("#123456".into()));
    assert_eq!(
        format_colorref_rgb(0x0056_3412),
        Some("rgb(18, 52, 86)".into())
    );
    assert_eq!(format_colorref_hex(CLR_INVALID), None);
    assert_eq!(format_colorref_rgb(CLR_INVALID), None);
}

#[test]
fn next_power_plan_guid_cycles_and_handles_edge_cases() {
    let plan = |guid: &str, active: bool| PowerPlan {
        guid: guid.into(),
        name: guid.into(),
        active,
    };
    assert_eq!(next_power_plan_guid(&[]), None);
    assert_eq!(next_power_plan_guid(&[plan("p1", true)]), None);

    let two = [plan("p1", true), plan("p2", false)];
    assert_eq!(next_power_plan_guid(&two), Some("p2".into()));

    let three_mid = [plan("p1", false), plan("p2", true), plan("p3", false)];
    assert_eq!(next_power_plan_guid(&three_mid), Some("p3".into()));

    let three_last = [plan("p1", false), plan("p2", false), plan("p3", true)];
    assert_eq!(next_power_plan_guid(&three_last), Some("p1".into()));

    let none_active = [plan("p1", false), plan("p2", false)];
    assert_eq!(next_power_plan_guid(&none_active), Some("p1".into()));
}

#[test]
fn build_dropfiles_bytes_encodes_wide_header_and_double_nul() {
    assert_eq!(build_dropfiles_bytes(&[]), None);
    assert_eq!(build_dropfiles_bytes(&["   ".into()]), None);

    let paths = vec![r"C:\tmp\a.txt".into(), r"D:\b.png".into()];
    let bytes = build_dropfiles_bytes(&paths).expect("valid dropfiles");
    // 20-byte DROPFILES header: pFiles = 20, fWide = 1
    assert_eq!(u32::from_le_bytes(bytes[0..4].try_into().unwrap()), 20);
    assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 1);
    let payload_u16: Vec<u16> = bytes[20..]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    // Ends with double-NUL terminator (end of second string + final list NUL).
    assert!(payload_u16.len() >= 4);
    assert_eq!(payload_u16[payload_u16.len() - 2..], [0, 0]);
    let joined: Vec<String> = payload_u16[..payload_u16.len() - 1]
        .split(|&u| u == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    assert_eq!(joined, paths);
}

#[test]
fn clipboard_image_dib_and_png_roundtrip_dedup_and_caps() {
    // 2x2 RGBA image: red, green, blue, semi-transparent white
    let rgba = vec![
        255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 200, 100, 50, 128,
    ];
    let dib = build_dib_from_rgba(2, 2, &rgba).expect("valid DIB");
    let (w, h, decoded) = decode_dib_to_rgba(&dib).expect("decoded DIB");
    assert_eq!((w, h), (2, 2));
    assert_eq!(decoded, rgba);

    // 32-bit RGBX (all alpha bytes 0) must normalize to opaque alpha=255
    let mut rgbx_dib = dib.clone();
    for px in rgbx_dib[40..].as_chunks_mut::<4>().0 {
        px[3] = 0;
    }
    let (_, _, opaque) = decode_dib_to_rgba(&rgbx_dib).expect("RGBX DIB");
    assert!(opaque.as_chunks::<4>().0.iter().all(|px| px[3] == 255));

    // DIB ingest and PNG ingest produce identical content hash and valid premul thumbnail
    let from_dib = build_clipboard_image_from_dib(&dib).expect("img from DIB");
    let from_png = build_clipboard_image_from_png(from_dib.png.to_vec()).expect("img from PNG");
    assert_eq!(from_dib.hash, from_png.hash);
    assert_eq!((from_dib.width, from_dib.height), (2, 2));
    assert_eq!(fit_thumb_dims(1920, 1080, 56, 32), (56, 32));
    assert_eq!(
        from_dib.thumb_bgra.len(),
        (from_dib.thumb_w * from_dib.thumb_h * 4) as usize
    );

    // State dedup, pin preservation, and MAX_CLIPBOARD_IMAGES eviction cap
    let state = AppState::new(Default::default());
    let first = std::sync::Arc::new(from_dib);
    assert!(state.push_clipboard_image(first.clone(), 25));
    let key = crate::core::state::format_clipboard_image_key(first.width, first.height, first.hash);
    assert!(state.toggle_clipboard_pin(&key));
    for i in 0..(MAX_CLIPBOARD_IMAGES + 4) {
        let img = std::sync::Arc::new(ClipboardImage {
            hash: 1000 + i as u64,
            width: 4,
            height: 4,
            png: vec![1, 2, 3, 4].into(),
            thumb_w: 4,
            thumb_h: 4,
            thumb_bgra: vec![255u8; 64].into(),
        });
        assert!(state.push_clipboard_image(img, 25));
    }
    let snap = state.clipboard_entries_snapshot();
    assert_eq!(snap[0].text, key);
    assert!(snap[0].pinned);
    let unpinned_imgs = snap
        .iter()
        .filter(|e| !e.pinned && e.kind == ClipboardKind::Image)
        .count();
    assert_eq!(unpinned_imgs, MAX_CLIPBOARD_IMAGES);
}

#[test]
fn build_clipboard_image_from_png_rejects_oversized_and_non_png() {
    let mut wide_png = Vec::new();
    let img = image::RgbaImage::from_pixel(
        crate::core::state::MAX_CLIPBOARD_IMAGE_DIM + 1,
        1,
        image::Rgba([0, 0, 0, 255]),
    );
    img.write_to(
        &mut std::io::Cursor::new(&mut wide_png),
        image::ImageFormat::Png,
    )
    .expect("encode oversized png");
    assert!(build_clipboard_image_from_png(wide_png).is_none());

    let mut jpeg_bytes = Vec::new();
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([1, 2, 3])))
        .write_to(
            &mut std::io::Cursor::new(&mut jpeg_bytes),
            image::ImageFormat::Jpeg,
        )
        .expect("encode jpeg");
    assert!(build_clipboard_image_from_png(jpeg_bytes).is_none());
}

#[test]
fn ctrl_v_inputs_use_injected_tag_and_correct_order() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT_KEYBOARD, KEYEVENTF_KEYUP, VK_CONTROL,
    };
    let inputs = super::power::build_ctrl_v_inputs();
    assert_eq!(inputs.len(), 4);
    for inp in &inputs {
        assert_eq!(inp.r#type, INPUT_KEYBOARD);
    }
    let k0 = unsafe { inputs[0].Anonymous.ki };
    let k1 = unsafe { inputs[1].Anonymous.ki };
    let k2 = unsafe { inputs[2].Anonymous.ki };
    let k3 = unsafe { inputs[3].Anonymous.ki };
    assert_eq!(k0.wVk, VK_CONTROL);
    assert_eq!(k0.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k1.wVk.0, 0x56);
    assert_eq!(k1.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k2.wVk.0, 0x56);
    assert_ne!(k2.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k3.wVk, VK_CONTROL);
    assert_ne!(k3.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    let tag = crate::wm::hotkeys::FROSTBAR_INJECTED_TAG;
    for ki in [k0, k1, k2, k3] {
        assert_eq!(ki.dwExtraInfo, tag);
    }
    assert!(crate::wm::hotkeys::is_injected_key_event(
        windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(0),
        tag,
        0x56
    ));
}

#[test]
fn self_clipboard_seq_is_consumed_once() {
    let state = AppState::new(Default::default());
    assert!(!state.consume_self_clipboard_seq(0));
    assert!(!state.consume_self_clipboard_seq(42));
    state.mark_self_clipboard_seq(42);
    assert!(!state.consume_self_clipboard_seq(0));
    assert!(!state.consume_self_clipboard_seq(41));
    assert!(state.consume_self_clipboard_seq(42));
    assert!(!state.consume_self_clipboard_seq(42));

    // Normal path: CloseClipboard bumps sequence (e.g. 386 -> 389).
    state.begin_self_clipboard_write(386);
    state.finish_self_clipboard_write(389);
    assert!(!state.consume_self_clipboard_seq(386));
    assert!(state.consume_self_clipboard_seq(389));
    assert!(!state.consume_self_clipboard_seq(389));

    // Race path: WM_CLIPBOARDUPDATE arrives before finish_self_clipboard_write runs.
    state.begin_self_clipboard_write(386);
    assert!(state.consume_self_clipboard_seq(389));
    state.finish_self_clipboard_write(389);
    assert!(!state.consume_self_clipboard_seq(389));
}

#[test]
fn win_a_inputs_use_injected_tag_and_correct_order() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{INPUT_KEYBOARD, KEYEVENTF_KEYUP, VK_LWIN};
    let inputs = super::power::build_win_a_inputs();
    assert_eq!(inputs.len(), 4);
    for inp in &inputs {
        assert_eq!(inp.r#type, INPUT_KEYBOARD);
    }
    let k0 = unsafe { inputs[0].Anonymous.ki };
    let k1 = unsafe { inputs[1].Anonymous.ki };
    let k2 = unsafe { inputs[2].Anonymous.ki };
    let k3 = unsafe { inputs[3].Anonymous.ki };
    assert_eq!(k0.wVk, VK_LWIN);
    assert_eq!(k0.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k1.wVk.0, 0x41);
    assert_eq!(k1.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k2.wVk.0, 0x41);
    assert_ne!(k2.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    assert_eq!(k3.wVk, VK_LWIN);
    assert_ne!(k3.dwFlags.0 & KEYEVENTF_KEYUP.0, 0);
    let tag = crate::wm::hotkeys::FROSTBAR_INJECTED_TAG;
    for ki in [k0, k1, k2, k3] {
        assert_eq!(ki.dwExtraInfo, tag);
    }
    assert!(crate::wm::hotkeys::is_injected_key_event(
        windows::Win32::UI::WindowsAndMessaging::KBDLLHOOKSTRUCT_FLAGS(0),
        tag,
        0x41
    ));
}
