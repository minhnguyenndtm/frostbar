//! Hardware GPU monitoring via Win32 PerfLib V2 (dynamic-loaded from `advapi32.dll`),
//! DXGI adapter enumeration, and optional `D3DKMTQueryAdapterInfo` temperature (dynamic-loaded
//! from `gdi32.dll`). Zero PDH overhead and zero extra static import libs for GNU targets.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::OnceLock;

use windows::core::{s, w, GUID, PCWSTR};
use windows::Win32::Foundation::{ERROR_NOT_ENOUGH_MEMORY, ERROR_SUCCESS, HANDLE, LUID};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::core::state::GpuInfo;

const PERF_HEADER: usize = 48;
const PERF_BLOCK: usize = 16;
const PERF_SINGLE: u32 = 2;
const PERF_MULTI: u32 = 6;
const PERF_WILDCARD_COUNTER: u32 = u32::MAX;

const GPU_ENGINES_GUID: GUID = GUID::from_u128(0x978c167d_4764_4d9c_9824_14747351dc81);
const COUNTER_RUNNING_TIME: u32 = 1;
const GPU_MEMORY_GUID: GUID = GUID::from_u128(0xbe2139c7_ab81_424d_b107_d87f7c9322ac);
const COUNTER_DEDICATED: u32 = 2;
const COUNTER_SHARED: u32 = 3;

/// Adapters with at least 1 GiB of dedicated VRAM report dedicated memory; integrated GPUs
/// report dedicated + shared system memory.
const OWN_VRAM_THRESHOLD: u64 = 1 << 30;
const KMTQAITYPE_ADAPTERPERFDATA: i32 = 62;

type FarProc = unsafe extern "system" fn() -> isize;
type PerfOpenQueryHandleFn = unsafe extern "system" fn(PCWSTR, *mut HANDLE) -> u32;
type PerfAddCountersFn = unsafe extern "system" fn(HANDLE, *mut PerfCounterIdentifier, u32) -> u32;
type PerfQueryCounterDataFn = unsafe extern "system" fn(HANDLE, *mut c_void, u32, *mut u32) -> u32;
type PerfCloseQueryHandleFn = unsafe extern "system" fn(HANDLE) -> u32;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct PerfCounterIdentifier {
    counter_set_guid: GUID,
    status: u32,
    size: u32,
    counter_id: u32,
    instance_id: u32,
    index: u32,
    reserved: u32,
}

struct PerfApi {
    open: PerfOpenQueryHandleFn,
    add: PerfAddCountersFn,
    query: PerfQueryCounterDataFn,
    close: PerfCloseQueryHandleFn,
}

fn perf_api() -> Option<&'static PerfApi> {
    static API: OnceLock<Option<PerfApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("advapi32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let open = std::mem::transmute::<FarProc, PerfOpenQueryHandleFn>(GetProcAddress(
            m,
            s!("PerfOpenQueryHandle"),
        )?);
        let add = std::mem::transmute::<FarProc, PerfAddCountersFn>(GetProcAddress(
            m,
            s!("PerfAddCounters"),
        )?);
        let query = std::mem::transmute::<FarProc, PerfQueryCounterDataFn>(GetProcAddress(
            m,
            s!("PerfQueryCounterData"),
        )?);
        let close = std::mem::transmute::<FarProc, PerfCloseQueryHandleFn>(GetProcAddress(
            m,
            s!("PerfCloseQueryHandle"),
        )?);
        Some(PerfApi {
            open,
            add,
            query,
            close,
        })
    })
    .as_ref()
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct D3dkmtOpenAdapterFromLuid {
    adapter_luid: LUID,
    h_adapter: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3dkmtQueryAdapterInfo {
    h_adapter: u32,
    info_type: i32,
    private_data: *mut c_void,
    private_data_size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct D3dkmtCloseAdapter {
    h_adapter: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct D3dkmtAdapterPerfData {
    physical_adapter_index: u32,
    memory_frequency: u64,
    max_memory_frequency: u64,
    max_memory_frequency_oc: u64,
    memory_bandwidth: u64,
    pcie_bandwidth: u64,
    fan_rpm: u32,
    power: u32,
    temperature: u32,
    power_state_override: u8,
}

type D3dkmtOpenFn = unsafe extern "system" fn(*mut D3dkmtOpenAdapterFromLuid) -> i32;
type D3dkmtQueryFn = unsafe extern "system" fn(*mut D3dkmtQueryAdapterInfo) -> i32;
type D3dkmtCloseFn = unsafe extern "system" fn(*const D3dkmtCloseAdapter) -> i32;

struct KmtApi {
    open: D3dkmtOpenFn,
    query: D3dkmtQueryFn,
    close: D3dkmtCloseFn,
}

fn kmt_api() -> Option<&'static KmtApi> {
    static API: OnceLock<Option<KmtApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("gdi32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let open = std::mem::transmute::<FarProc, D3dkmtOpenFn>(GetProcAddress(
            m,
            s!("D3DKMTOpenAdapterFromLuid"),
        )?);
        let query = std::mem::transmute::<FarProc, D3dkmtQueryFn>(GetProcAddress(
            m,
            s!("D3DKMTQueryAdapterInfo"),
        )?);
        let close = std::mem::transmute::<FarProc, D3dkmtCloseFn>(GetProcAddress(
            m,
            s!("D3DKMTCloseAdapter"),
        )?);
        Some(KmtApi { open, query, close })
    })
    .as_ref()
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// Parses a Windows `PerfQueryCounterData` binary buffer. Returns the reading timestamp
/// in 100ns units, or `None` when the buffer is truncated or malformed.
pub fn parse_perf_counter_data<const N: usize>(
    b: &[u8],
    ids: [u32; N],
    mut each: impl FnMut(&str, [u64; N]),
) -> Option<u64> {
    let at = u64::from_le_bytes(b.get(16..24)?.try_into().ok()?);
    let num_blocks = u32_at(b, 4)?;
    let mut name = String::new();
    let mut from = PERF_HEADER;
    for _ in 0..num_blocks {
        let kind = u32_at(b, from + 4)?;
        let size = (u32_at(b, from + 8)? as usize).max(PERF_BLOCK);
        let block = b.get(from..from + size)?;
        from += size;
        if kind != PERF_SINGLE && kind != PERF_MULTI {
            continue;
        }
        let head = u32_at(block, PERF_BLOCK)? as usize;
        let num_counters = u32_at(block, PERF_BLOCK + 4)? as usize;
        let place = |k: usize| {
            u32_at(block, PERF_BLOCK + 8 + 4 * k).and_then(|id| ids.iter().position(|x| *x == id))
        };
        let mut p = PERF_BLOCK + head;
        let instances = if kind == PERF_MULTI {
            let count = u32_at(block, p + 4)?;
            p += 8;
            count
        } else {
            1
        };
        for _ in 0..instances {
            name.clear();
            if kind == PERF_MULTI {
                let name_size = u32_at(block, p)? as usize;
                let text_bytes = block.get(p + 8..p + name_size)?;
                let utf16 = text_bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|c| u16::from_le_bytes(*c))
                    .take_while(|&c| c != 0);
                name.extend(char::decode_utf16(utf16).map(|r| r.unwrap_or('\u{FFFD}')));
                p += name_size.max(8);
            }
            let mut values = [0u64; N];
            for k in 0..num_counters {
                let len = u32_at(block, p)? as usize;
                let val_size = (u32_at(block, p + 4)? as usize).max(8);
                let raw = block.get(p + 8..p + 8 + len.min(8))?;
                if let Some(slot) = place(k) {
                    values[slot] = raw.iter().rev().fold(0u64, |v, &x| (v << 8) | x as u64);
                }
                p += val_size;
            }
            each(&name, values);
        }
    }
    Some(at)
}

fn parse_card_luid(s: &str) -> Option<(u64, u32, &str)> {
    let mut parts = s.strip_prefix("luid_")?.splitn(5, '_');
    let mut hex = || u32::from_str_radix(parts.next()?.strip_prefix("0x")?, 16).ok();
    let id = ((hex()? as u64) << 32) | (hex()? as u64);
    let phys = parts.next().filter(|p| *p == "phys").and(parts.next())?;
    Some((id, phys.parse().ok()?, parts.next().unwrap_or("")))
}

/// Extracts the adapter LUID from a GPU Adapter Memory instance name.
pub fn parse_gpu_memory_luid(name: &str) -> Option<u64> {
    parse_card_luid(name).map(|(id, _, _)| id)
}

/// Extracts `(pid, adapter_luid, engine_key)` from a GPU Engine instance name.
pub fn parse_gpu_engine_instance(name: &str) -> Option<(u32, u64, u32)> {
    let (pid_str, rest) = name.strip_prefix("pid_")?.split_once('_')?;
    let (id, part, rest) = parse_card_luid(rest)?;
    let eng_str = rest.strip_prefix("eng_")?.split('_').next()?;
    let eng: u32 = eng_str.parse().ok()?;
    Some((pid_str.parse().ok()?, id, (part << 16) | eng))
}

/// Tracks per-engine running times to compute peak-engine GPU utilization per adapter.
#[derive(Default)]
pub struct GpuEngineTracker {
    at: u64,
    ran: HashMap<(u32, u64, u32), u64>,
}

impl GpuEngineTracker {
    /// Returns a map `adapter_luid -> load (0.0..=1.0)`.
    pub fn next_load(&mut self, at: u64, samples: &[((u32, u64, u32), u64)]) -> HashMap<u64, f32> {
        let elapsed = at.saturating_sub(std::mem::replace(&mut self.at, at));
        let mut per_engine: HashMap<(u64, u32), f32> = HashMap::new();
        if elapsed > 0 {
            for &((pid, card, eng), cur) in samples {
                if let Some(&prev) = self.ran.get(&(pid, card, eng)) {
                    let delta = cur.saturating_sub(prev);
                    if delta > 0 {
                        *per_engine.entry((card, eng)).or_insert(0.0) +=
                            delta as f32 / elapsed as f32;
                    }
                }
            }
        }
        self.ran.clear();
        self.ran.extend(samples.iter().copied());

        let mut per_card: HashMap<u64, f32> = HashMap::new();
        for ((card, _), share) in per_engine {
            let entry = per_card.entry(card).or_insert(0.0);
            *entry = entry.max(share.min(1.0));
        }
        per_card
    }
}

/// EMA-smoothed adapter picker with hysteresis to avoid flickering between iGPU and dGPU.
#[derive(Default)]
pub struct GpuChoice {
    current: Option<u64>,
    ema: HashMap<u64, f32>,
}

impl GpuChoice {
    pub fn next(&mut self, cards: &[(u64, f32)]) -> Option<u64> {
        let mut next_ema = HashMap::with_capacity(cards.len());
        for &(id, load) in cards {
            let smoothed = self.ema.get(&id).map_or(load, |w| w * 0.7 + load * 0.3);
            next_ema.insert(id, smoothed);
        }
        self.ema = next_ema;
        let best =
            cards
                .iter()
                .map(|c| c.0)
                .reduce(|a, b| if self.ema[&b] > self.ema[&a] { b } else { a })?;
        let best_load = self.ema[&best];
        let stays = |cur: &u64| {
            self.ema.get(cur).is_some_and(|&v| {
                let threshold = if v < 0.01 { 0.01 } else { v + 0.1 };
                best_load < threshold
            })
        };
        self.current = Some(self.current.filter(stays).unwrap_or(best));
        self.current
    }

    pub fn sleeps(&self, card: u64) -> bool {
        self.ema.get(&card).is_none_or(|&v| v < 0.01)
    }
}

/// Formats VRAM usage cleanly (`"320 / 512 MB"` below 1 GiB, `"1.2 / 4.0 GB"` otherwise).
pub fn format_vram_pair(used_bytes: u64, total_bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    if total_bytes >= OWN_VRAM_THRESHOLD {
        format!(
            "{:.1} / {:.1} GB",
            used_bytes as f64 / GIB,
            total_bytes as f64 / GIB
        )
    } else {
        format!(
            "{} / {} MB",
            (used_bytes as f64 / MIB).round() as u64,
            (total_bytes as f64 / MIB).round() as u64
        )
    }
}

struct PerfQuery {
    api: &'static PerfApi,
    handle: HANDLE,
    buf: Vec<u64>,
}

impl PerfQuery {
    fn open(set: GUID, instance: &str) -> Option<Self> {
        let api = perf_api()?;
        let mut handle = HANDLE::default();
        if unsafe { (api.open)(PCWSTR::null(), &mut handle) } != ERROR_SUCCESS.0 {
            return None;
        }
        let q = Self {
            api,
            handle,
            buf: Vec::new(),
        };
        let head = std::mem::size_of::<PerfCounterIdentifier>();
        let name: Vec<u16> = instance.encode_utf16().chain(Some(0)).collect();
        let size = (head + name.len() * 2).next_multiple_of(8);
        let mut raw = vec![0u64; size / 8];
        let ask = raw.as_mut_ptr() as *mut PerfCounterIdentifier;
        unsafe {
            *ask = PerfCounterIdentifier {
                counter_set_guid: set,
                size: size as u32,
                counter_id: PERF_WILDCARD_COUNTER,
                instance_id: u32::MAX,
                ..Default::default()
            };
            std::ptr::copy_nonoverlapping(
                name.as_ptr(),
                (ask as *mut u8).add(head) as *mut u16,
                name.len(),
            );
            if (api.add)(handle, ask, size as u32) == ERROR_SUCCESS.0
                && (*ask).status == ERROR_SUCCESS.0
            {
                Some(q)
            } else {
                None
            }
        }
    }

    fn read<const N: usize>(
        &mut self,
        ids: [u32; N],
        each: impl FnMut(&str, [u64; N]),
    ) -> Option<u64> {
        for _ in 0..4 {
            let mut needed = 0u32;
            let err = unsafe {
                (self.api.query)(
                    self.handle,
                    self.buf.as_mut_ptr().cast(),
                    (self.buf.len() * 8) as u32,
                    &mut needed,
                )
            };
            let words = (needed as usize).div_ceil(8);
            if err == ERROR_NOT_ENOUGH_MEMORY.0 && words > self.buf.len() {
                self.buf.resize(words + 512, 0);
            } else if err == ERROR_SUCCESS.0 && words <= self.buf.len() {
                let bytes = unsafe {
                    std::slice::from_raw_parts(self.buf.as_ptr().cast::<u8>(), needed as usize)
                };
                return parse_perf_counter_data(bytes, ids, each);
            } else {
                break;
            }
        }
        None
    }
}

impl Drop for PerfQuery {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.api.close)(self.handle);
        }
    }
}

struct AdapterMeta {
    name: String,
    dedicated: u64,
    shared: u64,
}

fn luid_from_u64(id: u64) -> LUID {
    LUID {
        HighPart: (id >> 32) as i32,
        LowPart: id as u32,
    }
}

fn enumerate_dxgi_adapters() -> Vec<(u64, AdapterMeta)> {
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut idx = 0u32;
    while let Ok(adapter) = unsafe { factory.EnumAdapters1(idx) } {
        idx += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
            continue;
        }
        let id =
            ((desc.AdapterLuid.HighPart as u32 as u64) << 32) | (desc.AdapterLuid.LowPart as u64);
        let len = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..len])
            .replace("(R)", "")
            .replace("(TM)", "")
            .trim()
            .to_string();
        out.push((
            id,
            AdapterMeta {
                name,
                dedicated: desc.DedicatedVideoMemory as u64,
                shared: desc.SharedSystemMemory as u64,
            },
        ));
    }
    out
}

fn read_gpu_temp_c(id: u64) -> Option<i16> {
    let api = kmt_api()?;
    let mut open_arg = D3dkmtOpenAdapterFromLuid {
        adapter_luid: luid_from_u64(id),
        h_adapter: 0,
    };
    if unsafe { (api.open)(&mut open_arg) } < 0 {
        return None;
    }
    let mut data = D3dkmtAdapterPerfData::default();
    let mut query_arg = D3dkmtQueryAdapterInfo {
        h_adapter: open_arg.h_adapter,
        info_type: KMTQAITYPE_ADAPTERPERFDATA,
        private_data: (&mut data as *mut D3dkmtAdapterPerfData).cast(),
        private_data_size: std::mem::size_of::<D3dkmtAdapterPerfData>() as u32,
    };
    let status = unsafe { (api.query)(&mut query_arg) };
    let close_arg = D3dkmtCloseAdapter {
        h_adapter: open_arg.h_adapter,
    };
    unsafe {
        let _ = (api.close)(&close_arg);
    }
    (status >= 0 && (1..1500).contains(&data.temperature))
        .then(|| (data.temperature as f32 / 10.0).round() as i16)
}

/// Lazy GPU sampler. Call `rest()` whenever neither the GPU bar pill nor System popup needs updates.
#[derive(Default)]
pub struct GpuSampler {
    open: Option<(PerfQuery, PerfQuery)>,
    known: Vec<(u64, Option<AdapterMeta>)>,
    engines: GpuEngineTracker,
    loads: HashMap<u64, f32>,
    choice: GpuChoice,
}

impl GpuSampler {
    pub fn rest(&mut self) {
        self.open = None;
    }

    pub fn sample(&mut self, read_temp: bool, preferred_name: &str) -> Vec<GpuInfo> {
        if self.open.is_none() {
            self.open =
                PerfQuery::open(GPU_ENGINES_GUID, "*").zip(PerfQuery::open(GPU_MEMORY_GUID, "*"));
        }
        let Some((engines_q, mem_q)) = self.open.as_mut() else {
            // Fallback to DXGI metadata if PerfLib V2 is unavailable on this host.
            return enumerate_dxgi_adapters()
                .into_iter()
                .map(|(_, m)| {
                    let total = if m.dedicated >= OWN_VRAM_THRESHOLD {
                        m.dedicated
                    } else {
                        m.dedicated + m.shared
                    };
                    GpuInfo {
                        name: m.name,
                        load_pct: 0,
                        vram_used_bytes: 0,
                        vram_total_bytes: total,
                        temp_c: None,
                    }
                })
                .collect();
        };

        let mut mem_used: Vec<(u64, u64, u64)> = Vec::new();
        mem_q.read([COUNTER_DEDICATED, COUNTER_SHARED], |name, [ded, shr]| {
            if let Some(id) = parse_gpu_memory_luid(name) {
                mem_used.push((id, ded, shr));
            }
        });
        if mem_used
            .iter()
            .any(|m| self.known.iter().all(|k| k.0 != m.0))
            || self.known.is_empty()
        {
            let mut all: Vec<(u64, Option<AdapterMeta>)> = enumerate_dxgi_adapters()
                .into_iter()
                .map(|(id, m)| (id, Some(m)))
                .collect();
            for m in &mem_used {
                if all.iter().all(|a| a.0 != m.0) {
                    all.push((m.0, None));
                }
            }
            self.known = all;
        }

        let mut samples = Vec::new();
        if let Some(at) = engines_q.read([COUNTER_RUNNING_TIME], |name, [t]| {
            if let Some(e) = parse_gpu_engine_instance(name) {
                samples.push((e, t));
            }
        }) {
            self.loads = self.engines.next_load(at, &samples);
        }

        let mut active: Vec<(u64, &AdapterMeta, u64, u64, f32)> = self
            .known
            .iter()
            .filter_map(|(id, meta_opt)| {
                let meta = meta_opt.as_ref()?;
                let (_, ded, shr) = mem_used
                    .iter()
                    .copied()
                    .find(|m| m.0 == *id)
                    .unwrap_or((*id, 0, 0));
                let load = self.loads.get(id).copied().unwrap_or(0.0);
                Some((*id, meta, ded, shr, load))
            })
            .collect();

        if active.is_empty() {
            return Vec::new();
        }
        let pairs: Vec<(u64, f32)> = active.iter().map(|a| (a.0, a.4)).collect();
        let busiest = self.choice.next(&pairs);
        let pref = preferred_name.trim();
        let wanted = (!pref.is_empty())
            .then(|| {
                active
                    .iter()
                    .find(|a| a.1.name.eq_ignore_ascii_case(pref))
                    .map(|a| a.0)
            })
            .flatten();
        let shown = wanted.or(busiest);
        let primary_id = active.first().map(|a| a.0);
        let should_query_temp = read_temp
            && (wanted.is_none()
                || wanted == primary_id
                || !shown.is_some_and(|id| self.choice.sleeps(id)));

        active.sort_by_key(|a| Some(a.0) != shown);
        active
            .into_iter()
            .map(|(id, meta, ded, shr, load)| {
                let (used, total) = if meta.dedicated >= OWN_VRAM_THRESHOLD {
                    (ded, meta.dedicated)
                } else {
                    (
                        ded.saturating_add(shr),
                        meta.dedicated.saturating_add(meta.shared),
                    )
                };
                let temp_c = if should_query_temp && Some(id) == shown {
                    read_gpu_temp_c(id)
                } else {
                    None
                };
                GpuInfo {
                    name: meta.name.clone(),
                    load_pct: (load * 100.0).round().clamp(0.0, 100.0) as u8,
                    vram_used_bytes: used,
                    vram_total_bytes: total,
                    temp_c,
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(v: &[u32]) -> Vec<u8> {
        v.iter().flat_map(|x| x.to_le_bytes()).collect()
    }

    fn build_answer(kind: u32, body: Vec<u8>) -> Vec<u8> {
        let mut b = words(&[
            (PERF_HEADER + PERF_BLOCK + body.len()) as u32,
            1,
            0,
            0,
            7000,
            0,
            0,
            0,
            0,
            0,
            0,
            0,
        ]);
        b.extend(words(&[0, kind, (PERF_BLOCK + body.len()) as u32, 0]));
        b.extend(body);
        b
    }

    #[test]
    fn perf_counter_parser_reads_single_and_multi_and_survives_truncation() {
        let mut body = words(&[16, 2, 4, 9, 0, 2]);
        for (name, small, large) in [("gpu_a", 5u32, 1u64 << 40), ("gpu_b", 6, 2)] {
            let mut text: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            text.resize(16, 0);
            body.extend(words(&[24, 0]));
            body.extend(text);
            body.extend(words(&[4, 16, small, 0, 8, 16]));
            body.extend(large.to_le_bytes());
        }
        let multi = build_answer(PERF_MULTI, body);
        let mut rows = Vec::new();
        let ts = parse_perf_counter_data(&multi, [9, 4], |n, v| rows.push((n.to_string(), v)));
        assert_eq!(ts, Some(7000));
        assert_eq!(
            rows,
            vec![
                ("gpu_a".to_string(), [1u64 << 40, 5]),
                ("gpu_b".to_string(), [2, 6]),
            ]
        );
        for n in 0..multi.len() {
            assert_eq!(parse_perf_counter_data(&multi[..n], [4], |_, _| ()), None);
        }

        let single = build_answer(
            PERF_SINGLE,
            words(&[16, 2, 26, 27, 8, 16, 500, 0, 4, 16, 90, 0]),
        );
        let mut srows = Vec::new();
        assert_eq!(
            parse_perf_counter_data(&single, [26, 27], |n, v| srows.push((n.to_string(), v))),
            Some(7000)
        );
        assert_eq!(srows, vec![(String::new(), [500, 90])]);
    }

    #[test]
    fn instance_parsers_handle_windows_gpu_names() {
        assert_eq!(
            parse_gpu_memory_luid("luid_0x00000000_0x00015462_phys_0"),
            Some(0x0001_5462)
        );
        assert_eq!(
            parse_gpu_engine_instance(
                "pid_1328_luid_0x00000000_0x00015462_phys_0_eng_13_engtype_3D"
            ),
            Some((1328, 0x0001_5462, 13))
        );
        assert_eq!(parse_gpu_memory_luid("bad_name"), None);
        assert_eq!(
            parse_gpu_engine_instance("pid_x_luid_0x0_0x1_phys_0_eng_0"),
            None
        );
    }

    #[test]
    fn tracker_choice_and_vram_format() {
        let mut t = GpuEngineTracker::default();
        let _ = t.next_load(1_000, &[((10, 1, 0), 100), ((20, 1, 0), 200)]);
        let loads = t.next_load(2_000, &[((10, 1, 0), 400), ((20, 1, 0), 500)]);
        assert!((loads[&1] - 0.6).abs() < 0.01);

        let mut ch = GpuChoice::default();
        assert_eq!(ch.next(&[(1, 0.1), (2, 0.8)]), Some(2));
        assert!(!ch.sleeps(2));

        assert_eq!(
            format_vram_pair(320 * 1024 * 1024, 512 * 1024 * 1024),
            "320 / 512 MB"
        );
        assert_eq!(
            format_vram_pair(1024 * 1024 * 1024, 4 * 1024 * 1024 * 1024),
            "1.0 / 4.0 GB"
        );
    }
}
