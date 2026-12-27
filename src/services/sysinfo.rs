use std::ffi::c_void;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, FILETIME, HANDLE};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GetBestInterface, GAA_FLAG_INCLUDE_PREFIX, IF_TYPE_ETHERNET_CSMACD,
    IF_TYPE_IEEE80211, IF_TYPE_PPP, IF_TYPE_PROP_VIRTUAL, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::NetworkManagement::WiFi::{
    wlan_intf_opcode_current_connection, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
    WlanOpenHandle, WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO_LIST,
};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

use crate::core::state::{AppState, NetworkKind, DIRTY_SYSINFO};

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

pub fn spawn(state: Arc<AppState>) {
    thread::Builder::new()
        .name("sysinfo".into())
        .spawn(move || {
            // Prime CPU counters
            let (mut prev_idle, mut prev_kernel, mut prev_user) = read_system_times();
            let mut tick = 0u32;
            let mut wlan = WlanClient::new();
            let mut net_buf = vec![0u8; 16384];
            let mut last_bar: Option<BarSysSnapshot> = None;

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
                let (has_bat, bat_pct, charging) = read_battery();
                let net_opt = if tick.is_multiple_of(3) {
                    Some(read_network(&mut wlan, &mut net_buf))
                } else {
                    None
                };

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
                    if let Some((kind, ssid, sig)) = net_opt {
                        s.net_kind = kind;
                        s.net_ssid = ssid;
                        s.wifi_signal = sig;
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

fn read_battery() -> (bool, u8, bool) {
    let mut sps = SYSTEM_POWER_STATUS::default();
    unsafe {
        if GetSystemPowerStatus(&mut sps).is_ok() {
            // 128 = no system battery, 255 = unknown
            if sps.BatteryFlag & 128 != 0 || sps.BatteryLifePercent == 255 {
                return (false, 0, false);
            }
            let charging = sps.ACLineStatus == 1 || (sps.BatteryFlag & 8 != 0);
            return (true, sps.BatteryLifePercent.min(100), charging);
        }
    }
    (false, 0, false)
}

fn read_network(wlan: &mut WlanClient, buf: &mut Vec<u8>) -> (NetworkKind, String, u8) {
    // Check best route interface first (8.8.8.8 in network byte order)
    let mut best_idx = 0u32;
    let best_ok = unsafe { GetBestInterface(u32::from_be_bytes([8, 8, 8, 8]), &mut best_idx) }
        == ERROR_SUCCESS.0;

    if best_ok {
        if buf.len() < 16384 {
            buf.resize(16384, 0);
        }
        let mut buf_len = buf.len() as u32;
        let mut ret = unsafe {
            GetAdaptersAddresses(
                0, // AF_UNSPEC
                GAA_FLAG_INCLUDE_PREFIX,
                None,
                Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                &mut buf_len,
            )
        };
        if ret == ERROR_BUFFER_OVERFLOW.0 && buf_len > 0 && buf_len <= 2 * 1024 * 1024 {
            buf.resize(buf_len as usize, 0);
            ret = unsafe {
                GetAdaptersAddresses(
                    0,
                    GAA_FLAG_INCLUDE_PREFIX,
                    None,
                    Some(buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH),
                    &mut buf_len,
                )
            };
        }
        if ret == ERROR_SUCCESS.0 {
            let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
            while !cur.is_null() {
                unsafe {
                    let ad = &*cur;
                    let idx = ad.Anonymous1.Anonymous.IfIndex;
                    if idx == best_idx && ad.OperStatus == IfOperStatusUp {
                        match ad.IfType {
                            IF_TYPE_ETHERNET_CSMACD => {
                                return (NetworkKind::Ethernet, String::new(), 100);
                            }
                            IF_TYPE_PROP_VIRTUAL | IF_TYPE_PPP => {
                                return (NetworkKind::Vpn, String::new(), 100);
                            }
                            IF_TYPE_IEEE80211 => {
                                if let Some((ssid, sig)) = wlan.read_wifi_info() {
                                    return (NetworkKind::Wifi, ssid, sig);
                                }
                                return (NetworkKind::Wifi, String::new(), 0);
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
        return (NetworkKind::Wifi, ssid, sig);
    }
    (NetworkKind::Offline, String::new(), 0)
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
}
