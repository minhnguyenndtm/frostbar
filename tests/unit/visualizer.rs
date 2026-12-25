use std::f32::consts::PI;

use frostbar::services::visualizer::{compute_8_bands, FFT_N};

#[test]
fn fft_detects_tone_band() {
    // Silence -> all zeros
    let silence = [0.0f32; FFT_N];
    let s_bands = compute_8_bands(&silence);
    assert!(s_bands.iter().all(|&v| v == 0.0));

    // Pure sine wave at bin 12 -> should peak in band 3 (bins 10..16)
    let mut tone = [0.0f32; FFT_N];
    for (i, sample) in tone.iter_mut().enumerate() {
        *sample = (2.0 * PI * 12.0 * i as f32 / FFT_N as f32).sin();
    }
    let t_bands = compute_8_bands(&tone);
    let peak_idx = t_bands
        .iter()
        .enumerate()
        .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
        .unwrap()
        .0;
    assert_eq!(peak_idx, 3, "expected peak in band 3, got {t_bands:?}");
    assert!(t_bands[peak_idx] > 0.5);
}
