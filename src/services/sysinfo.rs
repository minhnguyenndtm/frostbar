use std::ffi::c_void;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetAdaptersAddresses, GetBestInterface, GetIfTable2, GAA_FLAG_INCLUDE_PREFIX,
    IF_TYPE_ETHERNET_CSMACD, IF_TYPE_IEEE80211, IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL,
    IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
    WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::Storage::FileSystem::{
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
    REG_QWORD, REG_VALUE_TYPE,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::core::state::{AppState, DiskInfo, NetworkKind, DIRTY_SYSINFO};

// Win32 winbase.h DRIVE_FIXED value — avoids extra feature crate flags.
const DRIVE_FIXED: u32 = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
struct BarSysSnapshot {
    cpu_pct: u8,
    mem_pct: u8,
    has_battery: bool,
    battery_pct: u8,
    is_charging: bool,
    net_kind: NetworkKind,
    net_ssid: String,
    wifi_bucket: u8,
    gpu_pct: u8,
    gpu_temp_c: Option<i16>,
    mic_in_use: bool,
    cam_in_use: bool,
}

fn wifi_signal_bucket(sig: u8) -> u8 {
    match sig {
        80..=100 => 4,
        65..=79 => 3,
        45..=64 => 2,
        25..=44 => 1,
        _ => 0,
    }
}

struct WlanClient {
    handle: Option<HANDLE>,
}

impl WlanClient {
    fn new() -> Self {
        Self { handle: None }
    }

    fn ensure_handle(&mut self) -> Option<HANDLE> {
        if let Some(h) = self.handle {
            return Some(h);
        }
        let mut neg_ver = 0u32;
        let mut handle = HANDLE::default();
        if unsafe { WlanOpenHandle(2, None, &mut neg_ver, &mut handle) } == ERROR_SUCCESS.0 {
            self.handle = Some(handle);
            Some(handle)
        } else {
            None
        }
    }

    fn reset(&mut self) {
        if let Some(h) = self.handle.take() {
            unsafe {
                let _ = WlanCloseHandle(h, None);
            }
        }
    }

    fn read_wifi_info(&mut self) -> Option<(String, u8)> {
        for attempt in 0..2 {
            let handle = self.ensure_handle()?;
            unsafe {
                let mut list_ptr: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
                let res = WlanEnumInterfaces(handle, None, &mut list_ptr);
                if res != ERROR_SUCCESS.0 {
                    self.reset();
                    if attempt == 0 {
                        continue;
                    }
                    return None;
                }
                let mut result = None;
                if !list_ptr.is_null() {
                    let count = (*list_ptr).dwNumberOfItems as usize;
                    let first_ptr = (*list_ptr).InterfaceInfo.as_ptr();
                    for i in 0..count {
                        let info = &*first_ptr.add(i);
                        let mut data_size = 0u32;
                        let mut data_ptr: *mut c_void = std::ptr::null_mut();
                        let mut opcode_val_type = Default::default();
                        let q = WlanQueryInterface(
                            handle,
                            &info.InterfaceGuid,
                            wlan_intf_opcode_current_connection,
                            None,
                            &mut data_size,
                            &mut data_ptr,
                            Some(&mut opcode_val_type),
                        );
                        if q == ERROR_SUCCESS.0 && !data_ptr.is_null() {
                            let conn = &*(data_ptr as *const WLAN_CONNECTION_ATTRIBUTES);
                            let ssid_len =
                                conn.wlanAssociationAttributes.dot11Ssid.uSSIDLength as usize;
                            let ssid_bytes = &conn.wlanAssociationAttributes.dot11Ssid.ucSSID
                                [..ssid_len.min(32)];
                            let ssid = String::from_utf8_lossy(ssid_bytes).trim().to_string();
                            let signal =
                                conn.wlanAssociationAttributes.wlanSignalQuality.min(100) as u8;
                            WlanFreeMemory(data_ptr);
                            if !ssid.is_empty() {
                                result = Some((ssid, signal));
                                break;
                            }
                        }
                    }
                    WlanFreeMemory(list_ptr as *const c_void);
                }
                return result;
            }
        }
        None
    }
}

impl Drop for WlanClient {
    fn drop(&mut self) {
        self.reset();
    }
}

// Bitfield masks from netioapi.h MIB_IF_ROW2.InterfaceAndOperStatusFlags
const IF_FLAG_HARDWARE: u8 = 0x01;
const IF_FLAG_FILTER: u8 = 0x02;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct IfSample {
    index: u32,
    if_type: u32,
    flags: u8,
    is_up: bool,
    in_octets: u64,
    out_octets: u64,
}

fn select_if_octets_iter<I: IntoIterator<Item = IfSample>>(
    rows: I,
    best_idx: Option<u32>,
) -> Option<(Option<u32>, u64, u64)> {
    let mut found = false;
    let mut sum_in = 0u64;
    let mut sum_out = 0u64;
    for row in rows {
        if !row.is_up || row.if_type == IF_TYPE_SOFTWARE_LOOPBACK {
            continue;
        }
        if best_idx == Some(row.index) {
            return Some((Some(row.index), row.in_octets, row.out_octets));
        }
        if (row.flags & IF_FLAG_FILTER) == 0 && (row.flags & IF_FLAG_HARDWARE) != 0 {
            found = true;
            sum_in = sum_in.saturating_add(row.in_octets);
            sum_out = sum_out.saturating_add(row.out_octets);
        }
    }
    found.then_some((None, sum_in, sum_out))
}

#[cfg(test)]
fn select_if_octets(rows: &[IfSample], best_idx: Option<u32>) -> Option<(Option<u32>, u64, u64)> {
    select_if_octets_iter(rows.iter().copied(), best_idx)
}

fn compute_net_speed_bps(prev_octets: u64, cur_octets: u64, elapsed_ms: u128) -> u64 {
    if elapsed_ms == 0 || cur_octets < prev_octets {
        return 0;
    }
    let delta = (cur_octets - prev_octets) as u128;
    delta
        .saturating_mul(1000)
        .checked_div(elapsed_ms)
        .unwrap_or(0)
        .min(u64::MAX as u128) as u64
}

fn parse_battery_life_secs(life_time: u32, is_charging: bool) -> Option<u32> {
    if is_charging || life_time == u32::MAX || life_time == 0 {
        None
    } else {
        Some(life_time)
    }
}

fn read_if_octets(best_idx: Option<u32>) -> Option<(Option<u32>, u64, u64)> {
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    let ret = unsafe { GetIfTable2(&mut table_ptr) };
    if ret != ERROR_SUCCESS || table_ptr.is_null() {
        return None;
    }
    let out = unsafe {
        let count = (*table_ptr).NumEntries as usize;
        let slice = std::slice::from_raw_parts((*table_ptr).Table.as_ptr(), count);
        let res = select_if_octets_iter(
            slice.iter().map(|r| IfSample {
                index: r.InterfaceIndex,
                if_type: r.Type,
                flags: r.InterfaceAndOperStatusFlags._bitfield,
                is_up: r.OperStatus == IfOperStatusUp,
                in_octets: r.InOctets,
                out_octets: r.OutOctets,
            }),
            best_idx,
        );
        FreeMibTable(table_ptr as *const c_void);
        res
    };
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BtPollAction {
    None,
    Clear,
    Query,
}

fn decide_bt_poll_action(
    bt_on: bool,
    prev_bt_on: bool,
    want_poll: bool,
    prev_want_poll: bool,
    control_open: bool,
    tick: u32,
) -> BtPollAction {
    if !bt_on {
        return BtPollAction::Clear;
    }
    if !want_poll {
        return BtPollAction::None;
    }
    let turned_on = !prev_bt_on;
    let poll_enabled = !prev_want_poll;
    if turned_on
        || poll_enabled
        || tick.is_multiple_of(30)
        || (control_open && tick.is_multiple_of(5))
    {
        BtPollAction::Query
    } else {
        BtPollAction::None
    }
}

fn apply_bt_devices_update(
    ctrl: &mut crate::core::state::ControlState,
    next_bt: Vec<crate::core::state::BluetoothDevice>,
) -> bool {
    if ctrl.bluetooth != Some(true) {
        if ctrl.bt_devices.is_empty() {
            false
        } else {
            ctrl.bt_devices.clear();
            true
        }
    } else if ctrl.bt_devices != next_bt {
        ctrl.bt_devices = next_bt;
        true
    } else {
        false
    }
}

pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("sysinfo".into())
        .spawn(move || {
            // Prime CPU counters
            let (mut prev_idle, mut prev_kernel, mut prev_user) = read_system_times();
            let mut tick = 0u32;
            let mut wlan = WlanClient::new();
            let mut net_buf = vec![0u64; 16384 / std::mem::size_of::<u64>()];
            let mut last_bar: Option<BarSysSnapshot> = None;
            let mut best_if_idx: Option<u32> = None;
            let mut prev_if: Option<(Option<u32>, u64, u64, Instant)> = None;
            let mut gpu_sampler = crate::services::gpu::GpuSampler::default();
            let mut prev_bt_on = false;
            let mut prev_want_bt_poll = false;

            loop {
                let (idle, kernel, user) = read_system_times();
                let d_idle = idle.saturating_sub(prev_idle);
                let d_kernel = kernel.saturating_sub(prev_kernel);
                let d_user = user.saturating_sub(prev_user);
                prev_idle = idle;
                prev_kernel = kernel;
                prev_user = user;
                let total = d_kernel.saturating_add(d_user);
                let cpu = if total > 0 {
                    ((total.saturating_sub(d_idle)) as f32 / total as f32 * 100.0).clamp(0.0, 100.0)
                } else {
                    0.0
                };

                let (mem_pct, used_gb, total_gb) = read_memory();
                let (has_bat, bat_pct, charging, bat_secs_left, on_battery_or_saver) =
                    read_battery();
                let cfg = state.config_snapshot();
                let ctx_rules = cfg.context_rules;
                let want_gpu = (cfg.bar_modules.gpu || state.is_system_popup_open())
                    && !state.is_fullscreen_paused();
                let gpus_opt = if want_gpu {
                    Some(gpu_sampler.sample(true, ""))
                } else {
                    gpu_sampler.rest();
                    None
                };
                crate::surface::set_calm_motion_override(should_calm_on_battery(
                    ctx_rules.battery_calm,
                    on_battery_or_saver,
                ));
                if ctx_rules.pause_on_fullscreen {
                    if tick.is_multiple_of(2) {
                        let fs = query_fullscreen_notification_state();
                        state.set_fullscreen_paused(fs);
                    }
                } else {
                    state.set_fullscreen_paused(false);
                }
                let net_opt = if tick.is_multiple_of(3) {
                    let (kind, ssid, sig, idx) = read_network(&mut wlan, &mut net_buf);
                    best_if_idx = idx;
                    Some((kind, ssid, sig))
                } else {
                    None
                };

                let now = Instant::now();
                let (rx_bps, tx_bps) = match read_if_octets(best_if_idx) {
                    Some((key, in_b, out_b)) => {
                        let rates = if let Some((pk, pin, pout, pat)) = prev_if {
                            if pk == key {
                                let elapsed_ms = now.duration_since(pat).as_millis();
                                (
                                    compute_net_speed_bps(pin, in_b, elapsed_ms),
                                    compute_net_speed_bps(pout, out_b, elapsed_ms),
                                )
                            } else {
                                (0, 0)
                            }
                        } else {
                            (0, 0)
                        };
                        prev_if = Some((key, in_b, out_b, now));
                        rates
                    }
                    None => {
                        prev_if = None;
                        (0, 0)
                    }
                };

                let disks_opt = if state.is_system_popup_open() && tick.is_multiple_of(5) {
                    Some(read_fixed_disks())
                } else {
                    None
                };

                let privacy_opt = if tick.is_multiple_of(2) {
                    Some((
                        read_consent_store_active_apps("microphone"),
                        read_consent_store_active_apps("webcam"),
                    ))
                } else {
                    None
                };

                let bt_on = state.control.read().ok().and_then(|c| c.bluetooth) == Some(true);
                let control_open = state.is_control_popup_open();
                let want_bt_poll = cfg.bar_modules.bluetooth_battery || control_open;
                match decide_bt_poll_action(
                    bt_on,
                    prev_bt_on,
                    want_bt_poll,
                    prev_want_bt_poll,
                    control_open,
                    tick,
                ) {
                    BtPollAction::Clear => {
                        let cleared = state.control.write().ok().is_some_and(|mut c| {
                            if c.bt_devices.is_empty() {
                                false
                            } else {
                                c.bt_devices.clear();
                                true
                            }
                        });
                        if cleared {
                            state.notify(crate::core::state::DIRTY_SYSSTATE);
                        }
                    }
                    BtPollAction::Query => {
                        let next_bt = crate::services::bluetooth::query_bluetooth_devices();
                        let changed = state
                            .control
                            .write()
                            .ok()
                            .is_some_and(|mut c| apply_bt_devices_update(&mut c, next_bt));
                        if changed {
                            state.notify(crate::core::state::DIRTY_SYSSTATE);
                        }
                    }
                    BtPollAction::None => {}
                }
                prev_bt_on = bt_on;
                prev_want_bt_poll = want_bt_poll;

                let cur_bar = if let Ok(mut s) = state.sysinfo.write() {
                    s.cpu_usage = cpu;
                    s.mem_usage = mem_pct;
                    s.mem_used_gb = used_gb;
                    s.mem_total_gb = total_gb;
                    s.history
                        .push_back((cpu.round() as u8, mem_pct.round() as u8));
                    if s.history.len() > 60 {
                        s.history.pop_front();
                    }
                    s.has_battery = has_bat;
                    s.battery_pct = bat_pct;
                    s.is_charging = charging;
                    s.battery_secs_left = bat_secs_left;
                    s.net_rx_bps = rx_bps;
                    s.net_tx_bps = tx_bps;
                    if let Some((kind, ssid, sig)) = net_opt {
                        s.net_kind = kind;
                        s.net_ssid = ssid;
                        s.wifi_signal = sig;
                    }
                    if let Some(disks) = disks_opt {
                        s.disks = disks;
                    }
                    if let Some(gpus) = gpus_opt {
                        let primary_load = gpus.first().map_or(0, |g| g.load_pct);
                        s.gpu_history.push_back(primary_load);
                        if s.gpu_history.len() > 60 {
                            s.gpu_history.pop_front();
                        }
                        s.gpus = gpus;
                    }
                    if let Some((mic_apps, cam_apps)) = privacy_opt {
                        s.mic_in_use = !mic_apps.is_empty();
                        s.mic_apps = mic_apps;
                        s.cam_in_use = !cam_apps.is_empty();
                        s.cam_apps = cam_apps;
                    }
                    Some(BarSysSnapshot {
                        cpu_pct: cpu.round() as u8,
                        mem_pct: mem_pct.round() as u8,
                        has_battery: has_bat,
                        battery_pct: bat_pct,
                        is_charging: charging,
                        net_kind: s.net_kind,
                        net_ssid: s.net_ssid.clone(),
                        wifi_bucket: wifi_signal_bucket(s.wifi_signal),
                        gpu_pct: if cfg.bar_modules.gpu {
                            s.gpus.first().map_or(0, |g| g.load_pct)
                        } else {
                            0
                        },
                        gpu_temp_c: if cfg.bar_modules.gpu {
                            s.gpus.first().and_then(|g| g.temp_c)
                        } else {
                            None
                        },
                        mic_in_use: s.mic_in_use,
                        cam_in_use: s.cam_in_use,
                    })
                } else {
                    None
                };

                // Skip bar D2D repaint at idle when nothing bar-visible changed and System popup is closed.
                let bar_changed = cur_bar.as_ref() != last_bar.as_ref();
                if bar_changed {
                    last_bar = cur_bar;
                }
                if bar_changed || state.is_system_popup_open() {
                    state.notify(DIRTY_SYSINFO);
                }
                tick = tick.wrapping_add(1);
                thread::sleep(Duration::from_secs(1));
            }
        })
        .expect("spawn sysinfo thread");
}

fn ft_to_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_times() -> (u64, u64, u64) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    unsafe {
        let _ = GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user));
    }
    (ft_to_u64(idle), ft_to_u64(kernel), ft_to_u64(user))
}

fn read_memory() -> (f32, f32, f32) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    unsafe {
        if GlobalMemoryStatusEx(&mut mem).is_ok() && mem.ullTotalPhys > 0 {
            let total = mem.ullTotalPhys as f64;
            let used = total - (mem.ullAvailPhys as f64);
            let pct = (used / total * 100.0) as f32;
            const GIB: f64 = 1073741824.0;
            return (
                pct.clamp(0.0, 100.0),
                (used / GIB) as f32,
                (total / GIB) as f32,
            );
        }
    }
    (0.0, 0.0, 0.0)
}

/// Returns `true` when calm-motion override should activate for battery/saver context.
pub const fn should_calm_on_battery(enabled: bool, on_battery_or_saver: bool) -> bool {
    enabled && on_battery_or_saver
}

/// Returns `true` for Win32 `QUERY_USER_NOTIFICATION_STATE` values that indicate
/// fullscreen/busy/presentation mode (`QUNS_BUSY=2`, `QUNS_RUNNING_D3D_FULL_SCREEN=3`, `QUNS_PRESENTATION_MODE=4`).
pub const fn is_fullscreen_notification_state(state_raw: i32) -> bool {
    matches!(state_raw, 2..=4)
}

fn query_fullscreen_notification_state() -> bool {
    use windows::Win32::UI::Shell::SHQueryUserNotificationState;
    unsafe {
        SHQueryUserNotificationState()
            .map(|q| is_fullscreen_notification_state(q.0))
            .unwrap_or(false)
    }
}

fn read_battery() -> (bool, u8, bool, Option<u32>, bool) {
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps).is_ok() {
            let saver = sps.SystemStatusFlag == 1;
            // 128 = no system battery, 255 = unknown
            if sps.BatteryFlag & 128 != 0 || sps.BatteryLifePercent == 255 {
                return (false, 0, false, None, saver);
            }
            let charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8 != 0);
            let on_battery_or_saver = sps.ACLineStatus == 0 || saver;
            let secs_left = parse_battery_life_secs(sps.BatteryLifeTime, charging);
            return (
                true,
                sps.BatteryLifePercent.min(100),
                charging,
                secs_left,
                on_battery_or_saver,
            );
        }
    }
    (false, 0, false, None, false)
}

fn read_network(
    wlan: &mut WlanClient,
    buf: &mut Vec<u64>,
) -> (NetworkKind, String, u8, Option<u32>) {
    const _: () =
        assert!(std::mem::align_of::<u64>() >= std::mem::align_of::<IP_ADAPTER_ADDRESSES_LH>());
    const MIN_WORDS: usize = 16384 / std::mem::size_of::<u64>();
    // Check best route interface first (8.8.8.8 in network byte order)
    let mut best_idx = 0u32;
    let best_ok = unsafe { GetBestInterface(u32::from_be_bytes([8, 8, 8, 8]), &mut best_idx) }
        == ERROR_SUCCESS.0;
    let best_opt = best_ok.then_some(best_idx);

    if best_ok {
        if buf.len() < MIN_WORDS {
            buf.resize(MIN_WORDS, 0);
        }
        let mut buf_len = (buf.len() * std::mem::size_of::<u64>()) as u32;
        let mut ret = unsafe {
            GetAdaptersAddresses(
                0, // AF_UNSPEC
                GAA_FLAG_INCLUDE_PREFIX,
                None,
                Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                &mut buf_len,
            )
        };
        if ret == ERROR_BUFFER_OVERFLOW.0 && buf_len > 0 && buf_len <= 2 * 1024 * 1024 {
            let needed_words = (buf_len as usize).div_ceil(std::mem::size_of::<u64>());
            buf.resize(needed_words, 0);
            buf_len = (buf.len() * std::mem::size_of::<u64>()) as u32;
            ret = unsafe {
                GetAdaptersAddresses(
                    0,
                    GAA_FLAG_INCLUDE_PREFIX,
                    None,
                    Some(buf.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>()),
                    &mut buf_len,
                )
            };
        }
        if ret == ERROR_SUCCESS.0 {
            let mut cur = buf.as_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
            while !cur.is_null() {
                unsafe {
                    let ad = &*cur;
                    let idx = ad.Anonymous1.Anonymous.IfIndex;
                    if idx == best_idx && ad.OperStatus == IfOperStatusUp {
                        match ad.IfType {
                            IF_TYPE_ETHERNET_CSMACD => {
                                return (NetworkKind::Ethernet, String::new(), 100, best_opt);
                            }
                            IF_TYPE_PROP_VIRTUAL | IF_TYPE_PPP => {
                                return (NetworkKind::Vpn, String::new(), 100, best_opt);
                            }
                            IF_TYPE_IEEE80211 => {
                                if let Some((ssid, sig)) = wlan.read_wifi_info() {
                                    return (NetworkKind::Wifi, ssid, sig, best_opt);
                                }
                                return (NetworkKind::Wifi, String::new(), 0, best_opt);
                            }
                            _ => {}
                        }
                    }
                    cur = ad.Next;
                }
            }
        }
    }

    if let Some((ssid, sig)) = wlan.read_wifi_info() {
        return (NetworkKind::Wifi, ssid, sig, best_opt);
    }
    (NetworkKind::Offline, String::new(), 0, None)
}

/// Parses a Win32 `GetLogicalDriveStringsW` double-NUL-terminated UTF-16 buffer into
/// sorted root paths (e.g. `["C:\\", "D:\\"]`).
pub fn parse_drive_strings(buf: &[u16]) -> Vec<String> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut stopped = false;
    for (i, &unit) in buf.iter().enumerate() {
        if unit == 0 {
            if i == start {
                stopped = true;
                break;
            }
            let s = String::from_utf16_lossy(&buf[start..i]);
            let trimmed = s.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
            start = i + 1;
        }
    }
    if !stopped && start < buf.len() {
        let s = String::from_utf16_lossy(&buf[start..]);
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            out.push(trimmed.to_string());
        }
    }
    out.sort_by_key(|a| a.to_ascii_uppercase());
    out
}

/// Computes rounded disk usage percentage `0..=100`, guarding against `total == 0` and `used > total`.
pub fn disk_usage_pct(used_bytes: u64, total_bytes: u64) -> u8 {
    if total_bytes == 0 {
        return 0;
    }
    let used = used_bytes.min(total_bytes) as u128;
    let total = total_bytes as u128;
    ((used * 100 + total / 2) / total).min(100) as u8
}

/// Formats a byte count into a compact MB / GB / TB string.
pub fn format_storage_gb(bytes: u64) -> String {
    const MIB: f64 = 1024.0 * 1024.0;
    const GIB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TIB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= TIB {
        format!("{:.1} TB", b / TIB)
    } else if b >= 10.0 * GIB {
        format!("{:.0} GB", b / GIB)
    } else if b >= GIB {
        format!("{:.1} GB", b / GIB)
    } else {
        format!("{:.0} MB", b / MIB)
    }
}

/// Formats `(used, total)` in a shared unit based on `total` (e.g. `182 / 476 GB`, `1.2 / 2.0 TB`).
pub fn format_storage_pair(used_bytes: u64, total_bytes: u64) -> String {
    const MIB: u64 = 1024 * 1024;
    const GIB: u64 = 1024 * 1024 * 1024;
    const TIB: u64 = 1024 * 1024 * 1024 * 1024;
    let used = used_bytes.min(total_bytes) as f64;
    let total = total_bytes as f64;
    if total_bytes >= TIB {
        format!("{:.1} / {:.1} TB", used / TIB as f64, total / TIB as f64)
    } else if total_bytes >= 10 * GIB {
        format!("{:.0} / {:.0} GB", used / GIB as f64, total / GIB as f64)
    } else if total_bytes >= GIB {
        format!("{:.1} / {:.1} GB", used / GIB as f64, total / GIB as f64)
    } else {
        format!("{:.0} / {:.0} MB", used / MIB as f64, total / MIB as f64)
    }
}

/// Enumerates local fixed drives (`DRIVE_FIXED` only — skips CD-ROM, network & removable drives).
pub fn read_fixed_disks() -> Vec<DiskInfo> {
    let mut buf = vec![0u16; 256];
    let mut len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
    if len == 0 {
        return Vec::new();
    }
    if len as usize >= buf.len() {
        buf.resize(len as usize + 1, 0);
        len = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) };
        if len == 0 {
            return Vec::new();
        }
    }
    let slice_end = (len as usize).min(buf.len());
    let roots = parse_drive_strings(&buf[..slice_end]);
    let mut disks = Vec::with_capacity(roots.len());
    for root in roots {
        let wide: Vec<u16> = root.encode_utf16().chain(std::iter::once(0)).collect();
        if unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) } != DRIVE_FIXED {
            continue;
        }
        let mut total_bytes = 0u64;
        let mut total_free_bytes = 0u64;
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                PCWSTR(wide.as_ptr()),
                None,
                Some(&mut total_bytes),
                Some(&mut total_free_bytes),
            )
            .is_ok()
        };
        if ok && total_bytes > 0 {
            disks.push(DiskInfo {
                mount: root,
                used_bytes: total_bytes.saturating_sub(total_free_bytes),
                total_bytes,
            });
        }
    }
    disks
}

/// Refreshes fixed local disk usage on-demand (called only when System popup opens).
pub fn refresh_disks(state: &AppState) {
    let disks = read_fixed_disks();
    if let Ok(mut s) = state.sysinfo.write() {
        s.disks = disks;
    }
}

/// Extracts a concise app label from a Windows `CapabilityAccessManager\ConsentStore` subkey name.
pub fn parse_privacy_app_name(subkey: &str, non_packaged: bool) -> String {
    let trimmed = subkey.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if non_packaged {
        let last = trimmed.rsplit('#').next().unwrap_or(trimmed);
        let stem = if last.len() > 4 {
            crate::core::config::strip_exe_suffix(last)
        } else {
            last
        };
        stem.trim().to_string()
    } else {
        let without_pub = trimmed.split('_').next().unwrap_or(trimmed);
        let tail = without_pub.rsplit('.').next().unwrap_or(without_pub);
        tail.trim().to_string()
    }
}

fn read_reg_qword(hkey: HKEY, name_w: &[u16]) -> Option<u64> {
    let mut val = 0u64;
    let mut size = std::mem::size_of::<u64>() as u32;
    let mut kind = REG_VALUE_TYPE::default();
    let res = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut kind),
            Some(&mut val as *mut u64 as *mut u8),
            Some(&mut size),
        )
    };
    if res == ERROR_SUCCESS && kind == REG_QWORD && size == 8 {
        Some(val)
    } else {
        None
    }
}

fn scan_consent_key(parent: HKEY, non_packaged: bool, out: &mut Vec<String>) {
    const START_W: &[u16] = &[
        b'L' as u16,
        b'a' as u16,
        b's' as u16,
        b't' as u16,
        b'U' as u16,
        b's' as u16,
        b'e' as u16,
        b'd' as u16,
        b'T' as u16,
        b'i' as u16,
        b'm' as u16,
        b'e' as u16,
        b'S' as u16,
        b't' as u16,
        b'a' as u16,
        b'r' as u16,
        b't' as u16,
        0,
    ];
    const STOP_W: &[u16] = &[
        b'L' as u16,
        b'a' as u16,
        b's' as u16,
        b't' as u16,
        b'U' as u16,
        b's' as u16,
        b'e' as u16,
        b'd' as u16,
        b'T' as u16,
        b'i' as u16,
        b'm' as u16,
        b'e' as u16,
        b'S' as u16,
        b't' as u16,
        b'o' as u16,
        b'p' as u16,
        0,
    ];
    let mut name_buf = [0u16; 261];
    let mut idx = 0u32;
    loop {
        let mut len = 260u32;
        let res = unsafe {
            RegEnumKeyExW(
                parent,
                idx,
                windows::core::PWSTR(name_buf.as_mut_ptr()),
                &mut len,
                None,
                windows::core::PWSTR::null(),
                None,
                None,
            )
        };
        idx += 1;
        if res != ERROR_SUCCESS {
            break;
        }
        let n = (len as usize).min(260);
        name_buf[n] = 0;
        let sub_name = String::from_utf16_lossy(&name_buf[..n]);
        if !non_packaged && sub_name.eq_ignore_ascii_case("NonPackaged") {
            let mut np_key = HKEY::default();
            if unsafe { RegOpenKeyExW(parent, PCWSTR(name_buf.as_ptr()), 0, KEY_READ, &mut np_key) }
                == ERROR_SUCCESS
            {
                scan_consent_key(np_key, true, out);
                let _ = unsafe { RegCloseKey(np_key) };
            }
            continue;
        }
        let mut child_key = HKEY::default();
        if unsafe {
            RegOpenKeyExW(
                parent,
                PCWSTR(name_buf.as_ptr()),
                0,
                KEY_READ,
                &mut child_key,
            )
        } != ERROR_SUCCESS
        {
            continue;
        }
        let start = read_reg_qword(child_key, START_W).unwrap_or(0);
        let stop = read_reg_qword(child_key, STOP_W).unwrap_or(1);
        let _ = unsafe { RegCloseKey(child_key) };
        if start > 0 && stop == 0 {
            let label = parse_privacy_app_name(&sub_name, non_packaged);
            if !label.is_empty() && !out.iter().any(|e| e.eq_ignore_ascii_case(&label)) {
                out.push(label);
                if out.len() >= 8 {
                    break;
                }
            }
        }
    }
}

/// Reads apps currently holding `microphone` or `webcam` from Windows CapabilityAccessManager.
pub fn read_consent_store_active_apps(device: &str) -> Vec<String> {
    let path = format!(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{device}\0"
    );
    let path_w: Vec<u16> = path.encode_utf16().collect();
    let mut root = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(path_w.as_ptr()),
            0,
            KEY_READ,
            &mut root,
        )
    } != ERROR_SUCCESS
    {
        return Vec::new();
    }
    let mut out = Vec::new();
    scan_consent_key(root, false, &mut out);
    let _ = unsafe { RegCloseKey(root) };
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filetime(high: u32, low: u32) -> FILETIME {
        FILETIME {
            dwLowDateTime: low,
            dwHighDateTime: high,
        }
    }

    #[test]
    fn ft_to_u64_zero() {
        assert_eq!(ft_to_u64(filetime(0, 0)), 0);
    }

    #[test]
    fn ft_to_u64_low_only() {
        assert_eq!(ft_to_u64(filetime(0, 0xDEAD_BEEF)), 0xDEAD_BEEF);
    }

    #[test]
    fn ft_to_u64_high_only() {
        assert_eq!(ft_to_u64(filetime(0x1, 0)), 0x1_0000_0000);
    }

    #[test]
    fn ft_to_u64_max_u32_packing() {
        assert_eq!(ft_to_u64(filetime(u32::MAX, u32::MAX)), u64::MAX);
    }

    #[test]
    fn ft_to_u64_combines_high_and_low() {
        assert_eq!(
            ft_to_u64(filetime(0x0000_0002, 0x0000_0003)),
            0x0000_0002_0000_0003
        );
    }

    #[test]
    fn wifi_signal_bucket_matches_bar_thresholds() {
        assert_eq!(wifi_signal_bucket(100), 4);
        assert_eq!(wifi_signal_bucket(80), 4);
        assert_eq!(wifi_signal_bucket(79), 3);
        assert_eq!(wifi_signal_bucket(65), 3);
        assert_eq!(wifi_signal_bucket(64), 2);
        assert_eq!(wifi_signal_bucket(45), 2);
        assert_eq!(wifi_signal_bucket(44), 1);
        assert_eq!(wifi_signal_bucket(25), 1);
        assert_eq!(wifi_signal_bucket(24), 0);
        assert_eq!(wifi_signal_bucket(0), 0);
    }

    #[test]
    fn compute_net_speed_bps_handles_normal_zero_elapsed_and_wrap() {
        assert_eq!(compute_net_speed_bps(1000, 3000, 1000), 2000);
        assert_eq!(compute_net_speed_bps(1000, 3000, 500), 4000);
        assert_eq!(compute_net_speed_bps(1000, 3000, 2000), 1000);
        assert_eq!(compute_net_speed_bps(1000, 3000, 0), 0);
        // Counter reset / wrap must yield 0 instead of underflowing or spiking.
        assert_eq!(compute_net_speed_bps(5000, 1200, 1000), 0);
        assert_eq!(compute_net_speed_bps(100, 100, 1000), 0);
    }

    #[test]
    fn select_if_octets_prefers_best_idx_and_skips_loopback_filter_down() {
        let rows = [
            IfSample {
                index: 1,
                if_type: IF_TYPE_SOFTWARE_LOOPBACK,
                flags: IF_FLAG_HARDWARE,
                is_up: true,
                in_octets: 9999,
                out_octets: 9999,
            },
            IfSample {
                index: 2,
                if_type: IF_TYPE_ETHERNET_CSMACD,
                flags: IF_FLAG_HARDWARE | IF_FLAG_FILTER,
                is_up: true,
                in_octets: 5000,
                out_octets: 5000,
            },
            IfSample {
                index: 3,
                if_type: IF_TYPE_ETHERNET_CSMACD,
                flags: IF_FLAG_HARDWARE,
                is_up: false,
                in_octets: 800,
                out_octets: 400,
            },
            IfSample {
                index: 4,
                if_type: IF_TYPE_IEEE80211,
                flags: IF_FLAG_HARDWARE,
                is_up: true,
                in_octets: 1200,
                out_octets: 300,
            },
            IfSample {
                index: 5,
                if_type: IF_TYPE_ETHERNET_CSMACD,
                flags: IF_FLAG_HARDWARE,
                is_up: true,
                in_octets: 200,
                out_octets: 100,
            },
        ];

        assert_eq!(select_if_octets(&rows, Some(4)), Some((Some(4), 1200, 300)));
        // Best index pointing at loopback falls back to non-loopback non-filter hardware sum.
        assert_eq!(select_if_octets(&rows, Some(1)), Some((None, 1400, 400)));
        assert_eq!(select_if_octets(&rows, None), Some((None, 1400, 400)));
        // Only down/loopback rows yields None.
        assert_eq!(select_if_octets(&rows[..3], Some(1)), None);
    }

    #[test]
    fn parse_battery_life_secs_handles_unknown_zero_and_charging() {
        assert_eq!(parse_battery_life_secs(u32::MAX, false), None);
        assert_eq!(parse_battery_life_secs(0, false), None);
        assert_eq!(parse_battery_life_secs(7200, true), None);
        assert_eq!(parse_battery_life_secs(5400, false), Some(5400));
    }

    #[test]
    fn format_net_speed_and_battery_tooltips_in_en_and_vi() {
        use crate::core::i18n::{
            format_battery_remaining, format_battery_tooltip, format_net_speed, format_net_tooltip,
            Lang,
        };

        assert_eq!(format_net_speed(0), "0 B/s");
        assert_eq!(format_net_speed(512), "512 B/s");
        assert_eq!(format_net_speed(1536), "1.5 KB/s");
        assert_eq!(format_net_speed(2 * 1024 * 1024 + 524_288), "2.5 MB/s");

        assert_eq!(format_battery_remaining(Lang::En, 45), "1m");
        assert_eq!(format_battery_remaining(Lang::En, 2700), "45m");
        assert_eq!(format_battery_remaining(Lang::En, 8100), "2h 15m");
        assert_eq!(format_battery_remaining(Lang::Vi, 2700), "45p");
        assert_eq!(format_battery_remaining(Lang::Vi, 8100), "2g 15p");

        assert_eq!(
            format_net_tooltip(Lang::En, NetworkKind::Offline, "", 0, 0, 0),
            "Offline"
        );
        assert_eq!(
            format_net_tooltip(Lang::Vi, NetworkKind::Offline, "", 0, 0, 0),
            "Ngoại tuyến"
        );
        assert_eq!(
            format_net_tooltip(Lang::En, NetworkKind::Wifi, "Home", 85, 2048, 512),
            "Home (85%) · ↓ 2.0 KB/s  ↑ 512 B/s"
        );
        assert_eq!(
            format_net_tooltip(Lang::Vi, NetworkKind::Ethernet, "", 100, 1024 * 1024, 1024),
            "Ethernet · ↓ 1.0 MB/s  ↑ 1.0 KB/s"
        );

        assert_eq!(
            format_battery_tooltip(Lang::En, 80, false, Some(5400)),
            "Battery 80% · 1h 30m left"
        );
        assert_eq!(
            format_battery_tooltip(Lang::Vi, 80, false, Some(5400)),
            "Pin 80% · Còn 1g 30p"
        );
        assert_eq!(
            format_battery_tooltip(Lang::En, 95, true, None),
            "Battery 95% · Charging"
        );
        assert_eq!(
            format_battery_tooltip(Lang::Vi, 95, true, None),
            "Pin 95% · Đang sạc"
        );
        assert_eq!(
            format_battery_tooltip(Lang::En, 50, false, None),
            "Battery 50%"
        );
    }

    #[test]
    fn parse_drive_strings_splits_sorts_and_stops_at_double_nul() {
        let mut buf: Vec<u16> = Vec::new();
        for s in ["D:\\", "c:\\", "E:\\"] {
            buf.extend(s.encode_utf16());
            buf.push(0);
        }
        buf.push(0);
        // Trailing garbage after double-NUL must be ignored.
        buf.extend("Z:\\".encode_utf16());
        buf.push(0);

        assert_eq!(parse_drive_strings(&buf), vec!["c:\\", "D:\\", "E:\\"]);
        assert!(parse_drive_strings(&[]).is_empty());
        assert!(parse_drive_strings(&[0, 0]).is_empty());
        // Single entry without trailing NUL still decodes cleanly.
        let single: Vec<u16> = "C:\\".encode_utf16().collect();
        assert_eq!(parse_drive_strings(&single), vec!["C:\\"]);
    }

    #[test]
    fn disk_usage_pct_handles_zero_normal_rounding_and_overflow() {
        assert_eq!(disk_usage_pct(0, 0), 0);
        assert_eq!(disk_usage_pct(100, 0), 0);
        assert_eq!(disk_usage_pct(0, 1000), 0);
        assert_eq!(disk_usage_pct(500, 1000), 50);
        assert_eq!(disk_usage_pct(796, 1000), 80);
        assert_eq!(disk_usage_pct(916, 1000), 92);
        assert_eq!(disk_usage_pct(1000, 1000), 100);
        // used > total must clamp to 100 instead of overflowing
        assert_eq!(disk_usage_pct(2500, 1000), 100);
        // Multi-TB values must not overflow u64 arithmetic
        let tib = 1024u64 * 1024 * 1024 * 1024;
        assert_eq!(disk_usage_pct(3 * tib, 4 * tib), 75);
    }

    #[test]
    fn format_storage_gb_and_pair_cover_mb_gb_tb_and_clamp() {
        const MIB: u64 = 1024 * 1024;
        const GIB: u64 = 1024 * 1024 * 1024;
        const TIB: u64 = 1024 * 1024 * 1024 * 1024;

        assert_eq!(format_storage_gb(0), "0 MB");
        assert_eq!(format_storage_gb(512 * MIB), "512 MB");
        assert_eq!(format_storage_gb(2 * GIB + 512 * MIB), "2.5 GB");
        assert_eq!(format_storage_gb(182 * GIB), "182 GB");
        assert_eq!(format_storage_gb(2 * TIB), "2.0 TB");

        assert_eq!(format_storage_pair(256 * MIB, 512 * MIB), "256 / 512 MB");
        assert_eq!(
            format_storage_pair(2 * GIB + 512 * MIB, 8 * GIB),
            "2.5 / 8.0 GB"
        );
        assert_eq!(format_storage_pair(182 * GIB, 476 * GIB), "182 / 476 GB");
        assert_eq!(
            format_storage_pair(TIB + 205 * GIB, 2 * TIB),
            "1.2 / 2.0 TB"
        );
        // Clamps used > total cleanly
        assert_eq!(format_storage_pair(600 * GIB, 500 * GIB), "500 / 500 GB");
    }

    #[test]
    fn read_fixed_disks_returns_valid_entries() {
        let disks = read_fixed_disks();
        for d in &disks {
            assert!(!d.mount.is_empty());
            assert!(d.total_bytes > 0);
            assert!(d.used_bytes <= d.total_bytes);
        }
    }

    #[test]
    fn parse_privacy_app_name_formats_nonpackaged_and_uwp_keys() {
        assert_eq!(
            parse_privacy_app_name("C:#Program Files#Discord#app-1.0#Discord.exe", true),
            "Discord"
        );
        assert_eq!(
            parse_privacy_app_name("C:#Windows#System32#obs64.EXE", true),
            "obs64"
        );
        assert_eq!(
            parse_privacy_app_name("Microsoft.WindowsCamera_8wekyb3d8bbwe", false),
            "WindowsCamera"
        );
        assert_eq!(parse_privacy_app_name("Zoom_12345", false), "Zoom");
        assert_eq!(parse_privacy_app_name("", true), "");
    }

    #[test]
    fn read_consent_store_smoke_does_not_panic() {
        let _ = read_consent_store_active_apps("microphone");
        let _ = read_consent_store_active_apps("webcam");
    }

    #[test]
    fn context_rules_helpers_match_expected_states() {
        assert!(!should_calm_on_battery(false, true));
        assert!(!should_calm_on_battery(true, false));
        assert!(should_calm_on_battery(true, true));

        assert!(!is_fullscreen_notification_state(1)); // QUNS_NOT_PRESENT
        assert!(is_fullscreen_notification_state(2)); // QUNS_BUSY
        assert!(is_fullscreen_notification_state(3)); // QUNS_RUNNING_D3D_FULL_SCREEN
        assert!(is_fullscreen_notification_state(4)); // QUNS_PRESENTATION_MODE
        assert!(!is_fullscreen_notification_state(5)); // QUNS_ACCEPTS_NOTIFICATIONS
    }

    #[test]
    fn decide_bt_poll_action_refreshes_on_transitions_and_clears_when_off() {
        // Startup race: tick 0 sees BT unknown/off, tick 1 sees BT on with pill enabled.
        assert_eq!(
            decide_bt_poll_action(false, false, true, false, false, 0),
            BtPollAction::Clear
        );
        assert_eq!(
            decide_bt_poll_action(true, false, true, true, false, 1),
            BtPollAction::Query
        );
        // BT turns on while polling is disabled -> no wasted scan.
        assert_eq!(
            decide_bt_poll_action(true, false, false, false, false, 1),
            BtPollAction::None
        );
        // Enabling pill or opening Control Center mid-cycle triggers immediate query.
        assert_eq!(
            decide_bt_poll_action(true, true, true, false, false, 7),
            BtPollAction::Query
        );
        assert_eq!(
            decide_bt_poll_action(true, true, true, false, true, 7),
            BtPollAction::Query
        );
        // Steady state respects 30s (bar pill) and 5s (Control popup open) cadence.
        assert_eq!(
            decide_bt_poll_action(true, true, true, true, false, 1),
            BtPollAction::None
        );
        assert_eq!(
            decide_bt_poll_action(true, true, true, true, false, 5),
            BtPollAction::None
        );
        assert_eq!(
            decide_bt_poll_action(true, true, true, true, true, 5),
            BtPollAction::Query
        );
        assert_eq!(
            decide_bt_poll_action(true, true, true, true, false, 30),
            BtPollAction::Query
        );
        // Turning BT off clears immediately.
        assert_eq!(
            decide_bt_poll_action(false, true, true, true, false, 12),
            BtPollAction::Clear
        );
    }

    #[test]
    fn apply_bt_devices_update_guards_against_bt_turning_off_mid_scan() {
        use crate::core::state::{BluetoothDevice, BtDeviceKind, ControlState};

        let sample = vec![BluetoothDevice {
            id: "dev1".into(),
            name: "Headphones".into(),
            connected: true,
            battery: Some(80),
            kind: BtDeviceKind::Headphones,
        }];
        let mut ctrl = ControlState {
            bluetooth: Some(true),
            ..Default::default()
        };

        assert!(apply_bt_devices_update(&mut ctrl, sample.clone()));
        assert_eq!(ctrl.bt_devices, sample);
        assert!(!apply_bt_devices_update(&mut ctrl, sample.clone()));

        // BT turns off while a scan was in flight -> clear instead of storing stale devices.
        ctrl.bluetooth = Some(false);
        assert!(apply_bt_devices_update(&mut ctrl, sample.clone()));
        assert!(ctrl.bt_devices.is_empty());
        assert!(!apply_bt_devices_update(&mut ctrl, sample));
    }
}
