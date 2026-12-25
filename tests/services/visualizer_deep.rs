use std::f32::consts::PI;

use frostbar::services::visualizer::{
    compute_8_bands, decode_interleaved_mono, SampleFormat, FFT_N,
};

fn decode(bytes: &[u8], channels: usize, fmt: SampleFormat) -> Vec<f32> {
    let mut out = Vec::new();
    decode_interleaved_mono(bytes, channels, fmt, &mut out);
    out
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

fn pcm24_bytes(value: i32) -> [u8; 3] {
    let b = value.to_le_bytes();
    [b[0], b[1], b[2]]
}

/// Unit-amplitude sine that completes `bin` cycles across the FFT window.
fn tone(bin: usize) -> [f32; FFT_N] {
    let mut s = [0.0f32; FFT_N];
    for (i, v) in s.iter_mut().enumerate() {
        *v = (2.0 * PI * bin as f32 * i as f32 / FFT_N as f32).sin();
    }
    s
}

fn argmax(values: &[f32; 8]) -> usize {
    values
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.total_cmp(b.1))
        .map(|(i, _)| i)
        .unwrap_or(0)
}

#[test]
fn bytes_per_sample_matches_each_variant() {
    assert_eq!(SampleFormat::Float32.bytes_per_sample(), 4);
    assert_eq!(SampleFormat::Pcm16.bytes_per_sample(), 2);
    assert_eq!(SampleFormat::Pcm24.bytes_per_sample(), 3);
    assert_eq!(SampleFormat::Pcm32.bytes_per_sample(), 4);
    assert_eq!(SampleFormat::Unsupported.bytes_per_sample(), 0);
}

#[test]
fn float32_sanitizes_non_finite_and_clamps_out_of_range() {
    let nan = decode(&f32_bytes(&[f32::NAN]), 1, SampleFormat::Float32);
    assert_eq!(nan, vec![0.0]);

    let pos_inf = decode(&f32_bytes(&[f32::INFINITY]), 1, SampleFormat::Float32);
    assert_eq!(pos_inf, vec![0.0]);

    let neg_inf = decode(&f32_bytes(&[f32::NEG_INFINITY]), 1, SampleFormat::Float32);
    assert_eq!(neg_inf, vec![0.0]);

    let over = decode(&f32_bytes(&[1.5, -2.0]), 1, SampleFormat::Float32);
    assert_eq!(over, vec![1.0, -1.0]);
}

#[test]
fn float32_stereo_sanitizes_per_sample_before_downmix() {
    // [NaN, +Inf] -> both channels become 0.0; [0.5, NaN] -> (0.5 + 0.0) / 2.
    let out = decode(
        &f32_bytes(&[f32::NAN, f32::INFINITY, 0.5, f32::NAN]),
        2,
        SampleFormat::Float32,
    );
    assert_eq!(out.len(), 2);
    assert_eq!(out[0], 0.0);
    assert!((out[1] - 0.25).abs() < 1e-6);
}

#[test]
fn pcm16_extremes_and_zero() {
    let bytes = [
        i16::MIN.to_le_bytes(),
        0i16.to_le_bytes(),
        i16::MAX.to_le_bytes(),
    ]
    .concat();
    let out = decode(&bytes, 1, SampleFormat::Pcm16);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0], -1.0);
    assert_eq!(out[1], 0.0);
    assert!((out[2] - 32_767.0 / 32_768.0).abs() < 1e-7);
}

#[test]
fn pcm24_extremes_and_zero_sign_extend_correctly() {
    let bytes = [
        pcm24_bytes(-8_388_608),
        pcm24_bytes(0),
        pcm24_bytes(8_388_607),
    ]
    .concat();
    let out = decode(&bytes, 1, SampleFormat::Pcm24);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0], -1.0);
    assert_eq!(out[1], 0.0);
    assert!((out[2] - 8_388_607.0 / 8_388_608.0).abs() < 1e-7);
}

#[test]
fn pcm32_extremes_and_zero() {
    let bytes = [
        i32::MIN.to_le_bytes(),
        0i32.to_le_bytes(),
        i32::MAX.to_le_bytes(),
    ]
    .concat();
    let out = decode(&bytes, 1, SampleFormat::Pcm32);
    assert_eq!(out.len(), 3);
    assert_eq!(out[0], -1.0);
    assert_eq!(out[1], 0.0);
    assert!(out[2] > 0.999_999 && out[2] <= 1.0);
}

#[test]
fn mono_stereo_and_five_one_downmix_average_all_channels() {
    // Stereo PCM16: (MAX + MIN) / 2 averages to about zero.
    let stereo = [i16::MAX.to_le_bytes(), i16::MIN.to_le_bytes()].concat();
    let out = decode(&stereo, 2, SampleFormat::Pcm16);
    assert_eq!(out.len(), 1);
    assert!(out[0].abs() < 1e-4);

    // 5.1 (6 channels) float: frame 1 is uniform 0.6, frame 2 is a single 1.0 channel.
    let mut frames = vec![0.6f32; 6];
    frames.extend_from_slice(&[1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
    let out = decode(&f32_bytes(&frames), 6, SampleFormat::Float32);
    assert_eq!(out.len(), 2);
    assert!((out[0] - 0.6).abs() < 1e-5);
    assert!((out[1] - 1.0 / 6.0).abs() < 1e-5);
}

#[test]
fn zero_channels_or_empty_input_yield_empty_output() {
    let bytes = [0u8; 8];
    let mut out = vec![0.5f32, -0.5];
    decode_interleaved_mono(&bytes, 0, SampleFormat::Pcm16, &mut out);
    assert!(out.is_empty());

    let mut out = vec![0.5f32];
    decode_interleaved_mono(&[], 2, SampleFormat::Float32, &mut out);
    assert!(out.is_empty());
}

#[test]
fn truncated_trailing_bytes_are_ignored() {
    // Stereo PCM16: one full frame plus a dangling byte.
    let bytes = [
        i16::MAX.to_le_bytes(),
        i16::MAX.to_le_bytes(),
        [0x01u8, 0x00],
    ]
    .concat();
    let out = decode(&bytes, 2, SampleFormat::Pcm16);
    assert_eq!(out.len(), 1);

    // Mono PCM24: two full samples plus two stray bytes.
    let bytes = [
        pcm24_bytes(0).as_slice(),
        pcm24_bytes(-8_388_608).as_slice(),
        &[0xAA, 0xBB],
    ]
    .concat();
    let out = decode(&bytes, 1, SampleFormat::Pcm24);
    assert_eq!(out, vec![0.0, -1.0]);
}

#[test]
fn unsupported_format_yields_empty_output() {
    let out = decode(&[0u8; 16], 2, SampleFormat::Unsupported);
    assert!(out.is_empty());
}

#[test]
fn compute_8_bands_silence_is_all_zero() {
    let bands = compute_8_bands(&[0.0f32; FFT_N]);
    assert!(bands.iter().all(|&v| v == 0.0));
}

#[test]
fn compute_8_bands_dc_offset_has_no_high_band_energy() {
    let bands = compute_8_bands(&[0.5f32; FFT_N]);
    assert!(bands.iter().all(|v| v.is_finite() && *v >= 0.0));
    // DC leaks only into the lowest bins; the upper bands must stay quiet.
    assert!(bands[2..].iter().all(|&v| v < 0.02));
}

#[test]
fn compute_8_bands_orders_low_mid_high_tones_into_distinct_bands() {
    // Bin 2 -> band 0 (1..3), bin 12 -> band 3 (10..16), bin 90 -> band 7 (68..112).
    let low = compute_8_bands(&tone(2));
    let mid = compute_8_bands(&tone(12));
    let high = compute_8_bands(&tone(90));

    assert_eq!(argmax(&low), 0);
    assert_eq!(argmax(&mid), 3);
    assert_eq!(argmax(&high), 7);

    // Peak bands should be strictly ordered: low band < mid band < high band.
    assert!(argmax(&low) < argmax(&mid));
    assert!(argmax(&mid) < argmax(&high));

    // A unit-amplitude sine should read close to 1.0 in its own band.
    assert!((low[0] - 1.0).abs() < 0.2);
    assert!((mid[3] - 1.0).abs() < 0.2);
    assert!((high[7] - 1.0).abs() < 0.2);
}

#[test]
fn compute_8_bands_guards_nan_and_inf_inputs() {
    let mut samples = tone(12);
    samples[0] = f32::NAN;
    samples[1] = f32::INFINITY;
    samples[2] = f32::NEG_INFINITY;
    samples[FFT_N - 1] = f32::NAN;
    let bands = compute_8_bands(&samples);
    assert!(bands.iter().all(|v| v.is_finite() && *v >= 0.0));
    assert_eq!(argmax(&bands), 3);
}
