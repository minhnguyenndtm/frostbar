use frostbar::services::visualizer::{
    compute_8_bands, decode_interleaved_mono, SampleFormat, FFT_N,
};

#[test]
fn decodes_float_pcm16_pcm24_pcm32_and_sanitizes_nan() {
    let mut out = Vec::new();

    // Float32 stereo: [0.5, -0.5] -> 0.0, [NaN, Inf] -> 0.0
    let mut f32_bytes = Vec::new();
    for v in [0.5f32, -0.5, f32::NAN, f32::INFINITY] {
        f32_bytes.extend_from_slice(&v.to_le_bytes());
    }
    decode_interleaved_mono(&f32_bytes, 2, SampleFormat::Float32, &mut out);
    assert_eq!(out.len(), 2);
    assert!(out[0].abs() < 1e-6);
    assert_eq!(out[1], 0.0);

    // PCM16 mono: 16384 -> ~0.5
    let pcm16 = 16_384i16.to_le_bytes();
    decode_interleaved_mono(&pcm16, 1, SampleFormat::Pcm16, &mut out);
    assert!((out[0] - 0.5).abs() < 1e-4);

    // PCM24 mono: -4_194_304 (0xC00000) -> -0.5
    let pcm24 = [0x00u8, 0x00, 0xC0];
    decode_interleaved_mono(&pcm24, 1, SampleFormat::Pcm24, &mut out);
    assert!((out[0] + 0.5).abs() < 1e-4);

    // PCM32 mono: 1_073_741_824 -> 0.5
    let pcm32 = 1_073_741_824i32.to_le_bytes();
    decode_interleaved_mono(&pcm32, 1, SampleFormat::Pcm32, &mut out);
    assert!((out[0] - 0.5).abs() < 1e-4);

    // Unsupported format yields empty output safely
    decode_interleaved_mono(&pcm32, 1, SampleFormat::Unsupported, &mut out);
    assert!(out.is_empty());
}

#[test]
fn compute_8_bands_never_emits_nan_for_non_finite_input() {
    let mut bad = [f32::NAN; FFT_N];
    bad[0] = f32::INFINITY;
    bad[1] = f32::NEG_INFINITY;
    let bands = compute_8_bands(&bad);
    assert!(bands.iter().all(|v| v.is_finite() && *v == 0.0));
}

#[test]
fn decode_interleaved_mono_handles_zero_channels_partial_bytes_and_clipping() {
    let mut out = vec![1.0];
    let bytes = [0u8; 8];
    decode_interleaved_mono(&bytes, 0, SampleFormat::Float32, &mut out);
    assert!(out.is_empty());

    // Trailing partial bytes (< 1 full frame) are ignored safely.
    let mut data = Vec::new();
    data.extend_from_slice(&2.5f32.to_le_bytes());
    data.extend_from_slice(&(-3.0f32).to_le_bytes());
    data.extend_from_slice(&[0xAA, 0xBB]);
    decode_interleaved_mono(&data, 1, SampleFormat::Float32, &mut out);
    assert_eq!(out, vec![1.0, -1.0]);
}

#[test]
fn compute_8_bands_silence_and_dc_offset_stay_clean() {
    let silence = [0.0f32; FFT_N];
    let sb = compute_8_bands(&silence);
    assert!(sb.iter().all(|&v| v == 0.0));

    let dc = [0.5f32; FFT_N];
    let db = compute_8_bands(&dc);
    assert!(db.iter().all(|v| v.is_finite() && *v >= 0.0));
    // High AC bands should be near zero for a pure DC signal.
    assert!(db[2..].iter().all(|&v| v < 0.02));
}
