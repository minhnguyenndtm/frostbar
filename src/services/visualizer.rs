use std::f32::consts::PI;
use std::ffi::c_void;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::core::{GUID, PWSTR};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IAudioCaptureClient, IAudioClient, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_LOOPBACK, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};

use crate::core::state::{AppState, DIRTY_VIZ};

pub const FFT_N: usize = 256;
const WAVE_FORMAT_PCM: u16 = 1;
const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;
const WAVE_FORMAT_EXTENSIBLE: u16 = 0xFFFE;

// Defined inline to avoid pulling in the heavy Win32_Media_KernelStreaming feature.
const KSDATAFORMAT_SUBTYPE_PCM: GUID = GUID::from_u128(0x00000001_0000_0010_8000_00aa00389b71);
const KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: GUID =
    GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    Float32,
    Pcm16,
    Pcm24,
    Pcm32,
    Unsupported,
}

impl SampleFormat {
    pub fn bytes_per_sample(self) -> usize {
        match self {
            Self::Float32 | Self::Pcm32 => 4,
            Self::Pcm24 => 3,
            Self::Pcm16 => 2,
            Self::Unsupported => 0,
        }
    }
}

struct CoTaskMemGuard(*mut c_void);

impl Drop for CoTaskMemGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0 as *const _));
            }
        }
    }
}

unsafe fn device_id_owned(dev: &IMMDevice) -> String {
    let Ok(p): Result<PWSTR, _> = dev.GetId() else {
        return String::new();
    };
    let _guard = CoTaskMemGuard(p.0 as *mut c_void);
    if p.0.is_null() {
        String::new()
    } else {
        p.to_string().unwrap_or_default()
    }
}

unsafe fn detect_sample_format(mix_ptr: *const WAVEFORMATEX) -> SampleFormat {
    let fmt = std::ptr::read_unaligned(mix_ptr);
    let tag = fmt.wFormatTag;
    let bits = fmt.wBitsPerSample;
    if tag == WAVE_FORMAT_IEEE_FLOAT && bits == 32 {
        return SampleFormat::Float32;
    }
    if tag == WAVE_FORMAT_PCM {
        return match bits {
            16 => SampleFormat::Pcm16,
            24 => SampleFormat::Pcm24,
            32 => SampleFormat::Pcm32,
            _ => SampleFormat::Unsupported,
        };
    }
    if tag == WAVE_FORMAT_EXTENSIBLE && fmt.cbSize >= 22 {
        let ext = mix_ptr as *const WAVEFORMATEXTENSIBLE;
        let sub = std::ptr::read_unaligned(std::ptr::addr_of!((*ext).SubFormat));
        if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
            return SampleFormat::Float32;
        }
        if sub == KSDATAFORMAT_SUBTYPE_PCM {
            return match bits {
                16 => SampleFormat::Pcm16,
                24 => SampleFormat::Pcm24,
                32 => SampleFormat::Pcm32,
                _ => SampleFormat::Unsupported,
            };
        }
    }
    SampleFormat::Unsupported
}

/// Decode interleaved multi-channel PCM/float frames into mono [-1.0, 1.0] samples.
/// Non-finite inputs (NaN/Inf) are sanitized to 0.0 so they cannot poison smoothing state.
pub fn decode_interleaved_mono(
    bytes: &[u8],
    channels: usize,
    fmt: SampleFormat,
    out: &mut Vec<f32>,
) {
    out.clear();
    let bps = fmt.bytes_per_sample();
    if channels == 0 || bps == 0 {
        return;
    }
    let frame_bytes = channels * bps;
    let frame_count = bytes.len() / frame_bytes;
    out.reserve(frame_count);

    for f in 0..frame_count {
        let base = f * frame_bytes;
        let mut sum = 0.0f32;
        for c in 0..channels {
            let off = base + c * bps;
            let sample = match fmt {
                SampleFormat::Float32 => {
                    let v = f32::from_le_bytes([
                        bytes[off],
                        bytes[off + 1],
                        bytes[off + 2],
                        bytes[off + 3],
                    ]);
                    if v.is_finite() {
                        v
                    } else {
                        0.0
                    }
                }
                SampleFormat::Pcm16 => {
                    let v = i16::from_le_bytes([bytes[off], bytes[off + 1]]);
                    v as f32 / 32_768.0
                }
                SampleFormat::Pcm24 => {
                    let raw = (bytes[off] as i32)
                        | ((bytes[off + 1] as i32) << 8)
                        | ((bytes[off + 2] as i32) << 16);
                    let signed = (raw << 8) >> 8;
                    signed as f32 / 8_388_608.0
                }
                SampleFormat::Pcm32 => {
                    let v = i32::from_le_bytes([
                        bytes[off],
                        bytes[off + 1],
                        bytes[off + 2],
                        bytes[off + 3],
                    ]);
                    v as f32 / 2_147_483_648.0
                }
                SampleFormat::Unsupported => 0.0,
            };
            sum += sample;
        }
        let mono = sum / channels as f32;
        out.push(if mono.is_finite() {
            mono.clamp(-1.0, 1.0)
        } else {
            0.0
        });
    }
}

pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("visualizer".into())
        .spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            loop {
                state.wait_until_viz_wanted();
                match run_capture_session(&state) {
                    Ok(()) => {
                        state.set_viz_bars([0; 8]);
                        state.notify(DIRTY_VIZ);
                        if state.viz_wanted() {
                            // Device changed cleanly; give Bluetooth A2DP time to settle.
                            thread::sleep(Duration::from_millis(300));
                        }
                    }
                    Err(_) => {
                        state.set_viz_bars([0; 8]);
                        state.notify(DIRTY_VIZ);
                        if state.viz_wanted() {
                            thread::sleep(Duration::from_millis(1200));
                        }
                    }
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
    let cur_dev_id = device_id_owned(&dev);

    let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
    let mix_ptr = client.GetMixFormat()?;
    let _mix_guard = CoTaskMemGuard(mix_ptr as *mut c_void);

    let channels = std::ptr::read_unaligned(std::ptr::addr_of!((*mix_ptr).nChannels)) as usize;
    let sample_fmt = detect_sample_format(mix_ptr);
    let bps = sample_fmt.bytes_per_sample();

    // 200ms buffer in 100-ns units (> 120ms idle sleep to prevent dropped packets on wake)
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        2_000_000,
        0,
        mix_ptr as *const WAVEFORMATEX,
        None,
    )?;

    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;

    let mut ring = [0.0f32; FFT_N];
    let mut ring_pos = 0usize;
    let mut mono_buf: Vec<f32> = Vec::with_capacity(2048);
    let mut smooth = [0.0f32; 8];
    let mut peak_env = 0.08f32;
    let mut last_nonzero = Instant::now();
    let mut last_bars = [0u8; 8];
    let mut last_dev_check = Instant::now();
    let mut last_com_dev_check = Instant::now();
    let mut sleep_idle = false;

    loop {
        if !state.viz_wanted() {
            let _ = client.Stop();
            state.set_viz_bars([0; 8]);
            state.notify(DIRTY_VIZ);
            return Ok(());
        }
        if last_dev_check.elapsed() >= Duration::from_millis(1000) {
            last_dev_check = Instant::now();
            // Audio thread tracks endpoint changes via COM callbacks; read state directly first.
            if let Ok(a) = state.audio.read() {
                if !a.default_playback_id.is_empty() && a.default_playback_id != cur_dev_id {
                    let _ = client.Stop();
                    return Ok(());
                }
            }
            if last_com_dev_check.elapsed() >= Duration::from_secs(10) {
                last_com_dev_check = Instant::now();
                let live_id = en
                    .GetDefaultAudioEndpoint(eRender, eMultimedia)
                    .ok()
                    .map(|d| device_id_owned(&d))
                    .unwrap_or_default();
                if !live_id.is_empty() && live_id != cur_dev_id {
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
            } else if channels > 0 && bps > 0 && frames > 0 {
                let total_bytes = (frames as usize) * channels * bps;
                let slice = std::slice::from_raw_parts(data_ptr, total_bytes);
                decode_interleaved_mono(slice, channels, sample_fmt, &mut mono_buf);
                if !mono_buf.is_empty() {
                    got_audio = true;
                    for &sample in &mono_buf {
                        ring[ring_pos] = sample;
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
            for (i, slot) in ordered.iter_mut().enumerate() {
                *slot = ring[(ring_pos + i) % FFT_N];
            }
            let raw = compute_8_bands(&ordered);
            let frame_peak = raw.iter().copied().fold(0.0f32, f32::max);
            peak_env = (peak_env * 0.96).max(frame_peak).max(0.04);
            let mut bars = [0u8; 8];
            for i in 0..8 {
                let val = if raw[i].is_finite() { raw[i] } else { 0.0 };
                let norm = (val / peak_env).clamp(0.0, 1.0);
                // Fast attack, smooth decay
                if norm > smooth[i] {
                    smooth[i] = smooth[i] * 0.25 + norm * 0.75;
                } else {
                    smooth[i] = smooth[i] * 0.68 + norm * 0.32;
                }
                if !smooth[i].is_finite() {
                    smooth[i] = 0.0;
                }
                bars[i] = (smooth[i] * 9.0).round().clamp(0.0, 9.0) as u8;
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
                let lvl = if !smooth[i].is_finite() || smooth[i] < 0.08 {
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

        thread::sleep(Duration::from_millis(if sleep_idle { 150 } else { 66 }));
    }
}

/// 256-pt pure-Rust iterative radix-2 FFT returning 8 log-spaced band magnitudes (peak per band).
pub fn compute_8_bands(samples: &[f32; FFT_N]) -> [f32; 8] {
    let mut re = [0.0f32; FFT_N];
    let mut im = [0.0f32; FFT_N];
    // Hann window + finite guard
    for i in 0..FFT_N {
        let s = if samples[i].is_finite() {
            samples[i]
        } else {
            0.0
        };
        let w = 0.5 * (1.0 - (2.0 * PI * i as f32 / (FFT_N - 1) as f32).cos());
        re[i] = s * w;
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

    // 8 logarithmic bin ranges within bins 1..112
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
        let mag = peak / (FFT_N as f32 * 0.25);
        bands[bi] = if mag.is_finite() { mag } else { 0.0 };
    }
    bands
}
