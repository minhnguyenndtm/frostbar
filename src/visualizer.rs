use std::f32::consts::PI;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use crate::state::{AppState, DIRTY_VIZ};

const FFT_N: usize = 256;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("visualizer".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            loop {
                let res = run_capture_session(&state);
                if res.is_err() {
                    state.set_viz_bars([0; 8]);
                    thread::sleep(Duration::from_millis(1200));
                }
            }
            #[allow(unreachable_code)]
            CoUninitialize();
        })
        .expect("spawn visualizer thread");
}

unsafe fn run_capture_session(state: &Arc<AppState>) -> windows::core::Result<()> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let dev = en.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
    let cur_dev_id = dev.GetId()?.to_string().unwrap_or_default();

    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let mix_ptr = client.GetMixFormat()?;
    let fmt = &*mix_ptr;
    let channels = fmt.nChannels as usize;
    let bits = fmt.wBitsPerSample;
    let is_float = fmt.wFormatTag == WAVE_FORMAT_IEEE_FLOAT
        || (fmt.wFormatTag == WAVE_FORMAT_EXTENSIBLE && bits == 32);

    // 100ms buffer in 100-ns units
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        1_000_000,
        0,
        mix_ptr as *const WAVEFORMATEX,
        None,
    )?;
    CoTaskMemFree(Some(mix_ptr as *const _));

    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;

    let mut ring = [0.0f32; FFT_N];
    let mut ring_pos = 0usize;
    let mut smooth = [0.0f32; 8];
    let mut peak_env = 0.08f32;
    let mut last_nonzero = Instant::now();
    let mut last_bars = [0u8; 8];
    let mut last_dev_check = Instant::now();
    let mut sleep_idle = false;

    loop {
        if last_dev_check.elapsed() >= Duration::from_millis(1500) {
            last_dev_check = Instant::now();
            if let Ok(a) = state.audio.read() {
                if !a.default_playback_id.is_empty() && a.default_playback_id != cur_dev_id {
                    let _ = client.Stop();
                    return Ok(());
                }
            }
        }

        let mut got_audio = false;
        let mut saw_silent_packet = false;
        loop {
            let Ok(next_len) = capture.GetNextPacketSize() else {
                let _ = client.Stop();
                return Ok(());
            };
            if next_len == 0 {
                break;
            }
            let mut data_ptr = std::ptr::null_mut();
            let mut frames = 0u32;
            let mut flags = 0u32;
            if capture
                .GetBuffer(&mut data_ptr, &mut frames, &mut flags, None, None)
                .is_err()
            {
                let _ = client.Stop();
                return Ok(());
            }
            if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data_ptr.is_null() {
                saw_silent_packet = true;
            } else if channels > 0 {
                got_audio = true;
                let frame_count = frames as usize;
                if is_float && bits == 32 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const f32,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += slice[f * channels + c];
                        }
                        ring[ring_pos] = sum / channels as f32;
                        ring_pos = (ring_pos + 1) % FFT_N;
                    }
                } else if bits == 16 {
                    let slice = std::slice::from_raw_parts(
                        data_ptr as *const i16,
                        frame_count * channels,
                    );
                    for f in 0..frame_count {
                        let mut sum = 0.0f32;
                        for c in 0..channels {
                            sum += slice[f * channels + c] as f32 / 32768.0;
                        }
                        ring[ring_pos] = sum / channels as f32;
                        ring_pos = (ring_pos + 1) % FFT_N;
                    }
                }
            }
            let _ = capture.ReleaseBuffer(frames);
        }

        if got_audio {
            last_nonzero = Instant::now();
            sleep_idle = false;
            let mut ordered = [0.0f32; FFT_N];
            for i in 0..FFT_N {
                ordered[i] = ring[(ring_pos + i) % FFT_N];
            }
            let raw = compute_8_bands(&ordered);
            let frame_peak = raw.iter().copied().fold(0.0f32, f32::max);
            peak_env = (peak_env * 0.96).max(frame_peak).max(0.04);
            let mut bars = [0u8; 8];
            for i in 0..8 {
                let norm = (raw[i] / peak_env).clamp(0.0, 1.0);
                // Fast attack, smooth decay
                if norm > smooth[i] {
                    smooth[i] = smooth[i] * 0.25 + norm * 0.75;
                } else {
                    smooth[i] = smooth[i] * 0.68 + norm * 0.32;
                }
                let lvl = (smooth[i] * 9.0).round().clamp(0.0, 9.0) as u8;
                bars[i] = lvl;
            }
            if bars != last_bars {
                last_bars = bars;
                state.set_viz_bars(bars);
                state.notify(DIRTY_VIZ);
            }
        } else {
            let mut any = false;
            let mut bars = [0u8; 8];
            for i in 0..8 {
                smooth[i] *= 0.62;
                let lvl = if smooth[i] < 0.08 {
                    smooth[i] = 0.0;
                    0
                } else {
                    any = true;
                    (smooth[i] * 9.0).round().clamp(0.0, 9.0) as u8
                };
                bars[i] = lvl;
            }
            if bars != last_bars {
                last_bars = bars;
                state.set_viz_bars(bars);
                state.notify(DIRTY_VIZ);
            }
            if !any && (saw_silent_packet || last_nonzero.elapsed() > Duration::from_millis(500)) {
                sleep_idle = true;
            }
        }

        thread::sleep(Duration::from_millis(if sleep_idle { 120 } else { 55 }));
    }
}

/// 256-pt pure-Rust iterative radix-2 FFT returning 8 log-spaced band magnitudes.
pub fn compute_8_bands(samples: &[f32; FFT_N]) -> [f32; 8] {
    let mut re = [0.0f32; FFT_N];
    let mut im = [0.0f32; FFT_N];
    // Hann window
    for i in 0..FFT_N {
        let w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_N - 1) as f32).cos());
        re[i] = samples[i] * w;
    }

    // Bit-reversal permutation
    let mut j = 0usize;
    for i in 1..FFT_N {
        let mut bit = FFT_N >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }

    // Cooley-Tukey butterflies
    let mut len = 2usize;
    while len <= FFT_N {
        let ang = -2.0 * PI / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let half = len / 2;
        let mut i = 0;
        while i < FFT_N {
            let mut wr = 1.0f32;
            let mut wi = 0.0f32;
            for k in 0..half {
                let ur = re[i + k];
                let ui = im[i + k];
                let vr = re[i + k + half] * wr - im[i + k + half] * wi;
                let vi = re[i + k + half] * wi + im[i + k + half] * wr;
                re[i + k] = ur + vr;
                im[i + k] = ui + vi;
                re[i + k + half] = ur - vr;
                im[i + k + half] = ui - vi;
                let next_wr = wr * wlen_re - wi * wlen_im;
                wi = wr * wlen_im + wi * wlen_re;
                wr = next_wr;
            }
            i += len;
        }
        len <<= 1;
    }

    // 8 logarithmic bin ranges within bins 1..120
    const RANGES: [(usize, usize); 8] = [
        (1, 3),
        (3, 6),
        (6, 10),
        (10, 16),
        (16, 26),
        (26, 42),
        (42, 68),
        (68, 112),
    ];
    let mut bands = [0.0f32; 8];
    for (bi, &(start, end)) in RANGES.iter().enumerate() {
        let mut peak = 0.0f32;
        for k in start..end {
            peak = peak.max((re[k] * re[k] + im[k] * im[k]).sqrt());
        }
        bands[bi] = peak / (FFT_N as f32 * 0.25);
    }
    bands
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
