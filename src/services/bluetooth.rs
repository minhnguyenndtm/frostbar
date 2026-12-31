//! Connected Bluetooth device battery reading via dynamic-loaded `cfgmgr32.dll`.
//! Zero extra Cargo features, zero WinRT collection boilerplate, fast synchronous scan.

use std::collections::HashMap;
use std::sync::OnceLock;

use windows::core::{s, w, GUID, PCWSTR};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};

use crate::core::state::{BluetoothDevice, BtDeviceKind};

const CR_SUCCESS: u32 = 0;
const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;
const CM_LOCATE_DEVNODE_NORMAL: u32 = 0;

const DEVPROP_TYPE_BYTE: u32 = 0x0000_0003;
const DEVPROP_TYPE_GUID: u32 = 0x0000_000D;
const DEVPROP_TYPE_BOOLEAN: u32 = 0x0000_0011;
const DEVPROP_TYPE_STRING: u32 = 0x0000_0012;

#[repr(C)]
#[derive(Clone, Copy)]
struct DevPropKey {
    fmtid: GUID,
    pid: u32,
}

const DEVPKEY_DEVICE_DESC: DevPropKey = DevPropKey {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 2,
};
const DEVPKEY_DEVICE_FRIENDLY_NAME: DevPropKey = DevPropKey {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const DEVPKEY_DEVICE_CONTAINER_ID: DevPropKey = DevPropKey {
    fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
    pid: 2,
};
const DEVPKEY_BLUETOOTH_BATTERY: DevPropKey = DevPropKey {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const DEVPKEY_DEVICE_IS_CONNECTED: DevPropKey = DevPropKey {
    fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
    pid: 15,
};

type FarProc = unsafe extern "system" fn() -> isize;
type CmGetDeviceIdListSizeWFn = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type CmGetDeviceIdListWFn = unsafe extern "system" fn(PCWSTR, *mut u16, u32, u32) -> u32;
type CmLocateDevNodeWFn = unsafe extern "system" fn(*mut u32, PCWSTR, u32) -> u32;
type CmGetDevNodePropertyWFn =
    unsafe extern "system" fn(u32, *const DevPropKey, *mut u32, *mut u8, *mut u32, u32) -> u32;

struct CfgMgrApi {
    list_size: CmGetDeviceIdListSizeWFn,
    list: CmGetDeviceIdListWFn,
    locate: CmLocateDevNodeWFn,
    get_prop: CmGetDevNodePropertyWFn,
}

fn cfgmgr_api() -> Option<&'static CfgMgrApi> {
    static API: OnceLock<Option<CfgMgrApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let m = LoadLibraryExW(w!("cfgmgr32.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let list_size = std::mem::transmute::<FarProc, CmGetDeviceIdListSizeWFn>(GetProcAddress(
            m,
            s!("CM_Get_Device_ID_List_SizeW"),
        )?);
        let list = std::mem::transmute::<FarProc, CmGetDeviceIdListWFn>(GetProcAddress(
            m,
            s!("CM_Get_Device_ID_ListW"),
        )?);
        let locate = std::mem::transmute::<FarProc, CmLocateDevNodeWFn>(GetProcAddress(
            m,
            s!("CM_Locate_DevNodeW"),
        )?);
        let get_prop = std::mem::transmute::<FarProc, CmGetDevNodePropertyWFn>(GetProcAddress(
            m,
            s!("CM_Get_DevNode_PropertyW"),
        )?);
        Some(CfgMgrApi {
            list_size,
            list,
            locate,
            get_prop,
        })
    })
    .as_ref()
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RawBtNode {
    pub container_id: String,
    pub name: String,
    pub connected: bool,
    pub battery: Option<u8>,
}

/// Classifies a Bluetooth device into an icon category based on its display name.
pub fn classify_bt_device(name: &str) -> BtDeviceKind {
    let n = name.to_ascii_lowercase();
    if [
        "mouse",
        "mx master",
        "mx anywhere",
        "g pro",
        "deathadder",
        "viper",
        "trackpad",
        "trackball",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Mouse
    } else if ["keyboard", "keychron", "hhkb", "anne pro", "kbd"]
        .iter()
        .any(|k| n.contains(k))
    {
        BtDeviceKind::Keyboard
    } else if [
        "headphone",
        "headset",
        "airpod",
        "buds",
        "earbud",
        "wh-1000",
        "wf-1000",
        "qc",
        "bose",
        "jabra",
        "beats",
        "earphone",
        "hands-free",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Headphones
    } else if [
        "speaker", "soundbar", "jbl", "marshall", "homepod", "sonos", "boombox",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Speaker
    } else if [
        "controller",
        "gamepad",
        "xbox",
        "dualshock",
        "dualsense",
        "joy-con",
        "8bitdo",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Gamepad
    } else if [
        "iphone", "pixel", "galaxy", "phone", "xiaomi", "oneplus", "oppo",
    ]
    .iter()
    .any(|k| n.contains(k))
    {
        BtDeviceKind::Phone
    } else {
        BtDeviceKind::Other
    }
}

fn clean_bt_name(raw: &str) -> String {
    let mut name = raw.trim();
    for suffix in [
        " Hands-Free AG Audio",
        " Hands-Free",
        " Avrcp Transport",
        " Stereo",
        " Audio",
    ] {
        if name.len() > suffix.len() {
            let cut = name.len() - suffix.len();
            if name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(suffix) {
                name = name[..cut].trim();
            }
        }
    }
    name.to_string()
}

fn is_generic_bt_name(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.is_empty()
        || n.contains("microsoft bluetooth")
        || n == "bluetooth device"
        || n == "bluetooth le device"
        || n == "device information service"
        || n == "generic attribute profile"
        || n == "generic access profile"
        || n == "battery service"
}

/// Merges raw Bluetooth devnodes by `container_id`, keeps connected non-generic entries,
/// and sorts devices with battery readings first (lowest battery first).
pub fn resolve_bt_batteries(nodes: Vec<RawBtNode>) -> Vec<BluetoothDevice> {
    let mut merged: HashMap<String, BluetoothDevice> = HashMap::new();
    for node in nodes {
        let name = clean_bt_name(&node.name);
        if is_generic_bt_name(&name) {
            continue;
        }
        let key = if node.container_id.trim().is_empty() {
            format!("name:{}", name.to_ascii_lowercase())
        } else {
            node.container_id.trim().to_ascii_lowercase()
        };
        let bat = node.battery.filter(|&v| v <= 100);
        let entry = merged
            .entry(key.clone())
            .or_insert_with(|| BluetoothDevice {
                id: key,
                name: name.clone(),
                connected: node.connected,
                battery: bat,
                kind: classify_bt_device(&name),
            });
        entry.connected |= node.connected;
        if entry.battery.is_none() {
            entry.battery = bat;
        }
        if name.len() < entry.name.len() {
            entry.name = name;
            entry.kind = classify_bt_device(&entry.name);
        }
    }
    let mut out: Vec<BluetoothDevice> = merged.into_values().filter(|d| d.connected).collect();
    out.sort_by_key(|d| {
        (
            d.battery.is_none(),
            d.battery.unwrap_or(255),
            d.name.to_ascii_lowercase(),
        )
    });
    out
}

fn read_prop(api: &CfgMgrApi, devinst: u32, key: &DevPropKey) -> Option<(u32, Vec<u8>)> {
    let mut prop_type = 0u32;
    let mut size = 0u32;
    unsafe {
        let _ = (api.get_prop)(
            devinst,
            key,
            &mut prop_type,
            std::ptr::null_mut(),
            &mut size,
            0,
        );
    }
    if size == 0 || size > 1024 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let cr =
        unsafe { (api.get_prop)(devinst, key, &mut prop_type, buf.as_mut_ptr(), &mut size, 0) };
    if cr != CR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some((prop_type, buf))
}

fn read_prop_string(api: &CfgMgrApi, devinst: u32, key: &DevPropKey) -> Option<String> {
    let (ty, buf) = read_prop(api, devinst, key)?;
    if ty != DEVPROP_TYPE_STRING || buf.len() < 2 {
        return None;
    }
    let units: Vec<u16> = buf
        .as_chunks::<2>()
        .0
        .iter()
        .map(|c| u16::from_le_bytes(*c))
        .take_while(|&c| c != 0)
        .collect();
    let s = String::from_utf16_lossy(&units).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn read_prop_guid_hex(api: &CfgMgrApi, devinst: u32, key: &DevPropKey) -> Option<String> {
    let (ty, buf) = read_prop(api, devinst, key)?;
    if ty != DEVPROP_TYPE_GUID || buf.len() != 16 {
        return None;
    }
    let mut s = String::with_capacity(32);
    for b in buf {
        use std::fmt::Write;
        let _ = write!(&mut s, "{b:02x}");
    }
    Some(s)
}

fn read_prop_byte(api: &CfgMgrApi, devinst: u32, key: &DevPropKey) -> Option<u8> {
    let (ty, buf) = read_prop(api, devinst, key)?;
    if ty == DEVPROP_TYPE_BYTE && !buf.is_empty() {
        Some(buf[0])
    } else {
        None
    }
}

fn read_prop_bool(api: &CfgMgrApi, devinst: u32, key: &DevPropKey) -> Option<bool> {
    let (ty, buf) = read_prop(api, devinst, key)?;
    if ty == DEVPROP_TYPE_BOOLEAN && !buf.is_empty() {
        Some(buf[0] != 0)
    } else {
        None
    }
}

fn is_bt_device_id(id: &str) -> bool {
    id.starts_with("BTHENUM\\")
        || id.starts_with("BTHLE\\")
        || id.starts_with("BTHLEDEVICE\\")
        || id.starts_with("bthenum\\")
        || id.starts_with("bthle\\")
        || id.starts_with("bthledevice\\")
}

/// Scans currently present Bluetooth devnodes via `cfgmgr32.dll` and merges battery readings.
pub fn query_bluetooth_devices() -> Vec<BluetoothDevice> {
    let Some(api) = cfgmgr_api() else {
        return Vec::new();
    };
    let mut len = 0u32;
    if unsafe { (api.list_size)(&mut len, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT) }
        != CR_SUCCESS
        || len < 2
    {
        return Vec::new();
    }
    let mut wide = vec![0u16; len as usize];
    if unsafe {
        (api.list)(
            PCWSTR::null(),
            wide.as_mut_ptr(),
            len,
            CM_GETIDLIST_FILTER_PRESENT,
        )
    } != CR_SUCCESS
    {
        return Vec::new();
    }

    let mut nodes = Vec::new();
    let mut start = 0usize;
    while start < wide.len() && wide[start] != 0 {
        let mut end = start;
        while end < wide.len() && wide[end] != 0 {
            end += 1;
        }
        let id_str = String::from_utf16_lossy(&wide[start..end]);
        if is_bt_device_id(&id_str) {
            let mut id_nul = wide[start..end].to_vec();
            id_nul.push(0);
            let mut devinst = 0u32;
            if unsafe {
                (api.locate)(
                    &mut devinst,
                    PCWSTR(id_nul.as_ptr()),
                    CM_LOCATE_DEVNODE_NORMAL,
                )
            } == CR_SUCCESS
            {
                let name = read_prop_string(api, devinst, &DEVPKEY_DEVICE_FRIENDLY_NAME)
                    .or_else(|| read_prop_string(api, devinst, &DEVPKEY_DEVICE_DESC))
                    .unwrap_or_default();
                let container_id = read_prop_guid_hex(api, devinst, &DEVPKEY_DEVICE_CONTAINER_ID)
                    .unwrap_or_default();
                let battery = read_prop_byte(api, devinst, &DEVPKEY_BLUETOOTH_BATTERY);
                let connected = read_prop_bool(api, devinst, &DEVPKEY_DEVICE_IS_CONNECTED)
                    .unwrap_or(battery.is_some());
                nodes.push(RawBtNode {
                    container_id,
                    name,
                    connected,
                    battery,
                });
            }
        }
        start = end + 1;
    }

    resolve_bt_batteries(nodes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify_covers_all_device_kinds() {
        assert_eq!(
            classify_bt_device("Logitech MX Master 3S"),
            BtDeviceKind::Mouse
        );
        assert_eq!(classify_bt_device("Keychron K2"), BtDeviceKind::Keyboard);
        assert_eq!(
            classify_bt_device("Sony WH-1000XM5"),
            BtDeviceKind::Headphones
        );
        assert_eq!(
            classify_bt_device("JBL Flip 6 Speaker"),
            BtDeviceKind::Speaker
        );
        assert_eq!(
            classify_bt_device("Xbox Wireless Controller"),
            BtDeviceKind::Gamepad
        );
        assert_eq!(classify_bt_device("iPhone 15 Pro"), BtDeviceKind::Phone);
        assert_eq!(classify_bt_device("Mystery Gadget"), BtDeviceKind::Other);
    }

    #[test]
    fn resolve_merges_container_strips_suffix_and_sorts_low_first() {
        let devs = resolve_bt_batteries(vec![
            RawBtNode {
                container_id: "cid1".into(),
                name: "WH-1000XM5 Hands-Free AG Audio".into(),
                connected: true,
                battery: None,
            },
            RawBtNode {
                container_id: "cid1".into(),
                name: "WH-1000XM5".into(),
                connected: true,
                battery: Some(80),
            },
            RawBtNode {
                container_id: "cid2".into(),
                name: "MX Master 3S".into(),
                connected: true,
                battery: Some(12),
            },
            RawBtNode {
                container_id: "cid3".into(),
                name: "Microsoft Bluetooth Enumerator".into(),
                connected: true,
                battery: Some(100),
            },
            RawBtNode {
                container_id: "cid4".into(),
                name: "Keychron K2".into(),
                connected: true,
                battery: Some(150), // invalid > 100 ignored
            },
        ]);
        assert_eq!(devs.len(), 3);
        assert_eq!(devs[0].name, "MX Master 3S");
        assert_eq!(devs[0].battery, Some(12));
        assert!(devs[0].is_low_battery());
        assert_eq!(devs[1].name, "WH-1000XM5");
        assert_eq!(devs[1].battery, Some(80));
        assert!(!devs[1].is_low_battery());
        assert_eq!(devs[2].name, "Keychron K2");
        assert_eq!(devs[2].battery, None);
    }

    #[test]
    fn query_bluetooth_devices_smoke_does_not_panic() {
        let _ = query_bluetooth_devices();
    }
}
