use windows::core::PCWSTR;
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, REG_DWORD,
    REG_SZ, REG_VALUE_TYPE,
};

use crate::core::state::AppState;
use crate::ui::{enum_monitors, MonitorInfo};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticsMonitor {
    pub width: i32,
    pub height: i32,
    pub scale_pct: u32,
    pub left: i32,
    pub top: i32,
    pub is_primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiagnosticsSnapshot {
    pub version: String,
    pub try_mode: bool,
    pub windows_build: String,
    pub monitors: Vec<DiagnosticsMonitor>,
    pub bar_position: String,
    pub bar_autohide: bool,
    pub bar_autohide_mode: String,
    pub bar_middle_click: String,
    pub theme: String,
    pub glass_variant: String,
    pub glass_appearance: String,
    pub software_render: bool,
    pub media_preferred_set: bool,
    pub wm_paused: bool,
    pub wm_workspace_count: usize,
    pub wm_window_count: usize,
    pub pinned_apps_count: usize,
    pub startup_lnk_exists: bool,
}

/// Formats a privacy-clean plain-text diagnostics summary suitable for GitHub issues.
/// Never includes usernames, personal paths, window titles, Wi-Fi SSIDs, or clipboard text.
pub fn format_diagnostics_report(d: &DiagnosticsSnapshot) -> String {
    let mut out = String::with_capacity(512);
    out.push_str(&format!(
        "FrostBar: v{} (try_mode={})\n",
        d.version, d.try_mode
    ));
    out.push_str(&format!("Windows: {}\n", d.windows_build));
    out.push_str(&format!("Monitors ({}):\n", d.monitors.len()));
    for (i, m) in d.monitors.iter().enumerate() {
        let prim = if m.is_primary { "; primary" } else { "" };
        out.push_str(&format!(
            "  #{} {}x{} @ {}% (pos {},{}{})\n",
            i + 1,
            m.width,
            m.height,
            m.scale_pct,
            m.left,
            m.top,
            prim
        ));
    }
    out.push_str(&format!(
        "Bar: pos={} autohide={}(mode={}) middle_click={}\n",
        d.bar_position, d.bar_autohide, d.bar_autohide_mode, d.bar_middle_click
    ));
    out.push_str(&format!(
        "Theme: {} (variant={}, appearance={}, software_render={})\n",
        d.theme, d.glass_variant, d.glass_appearance, d.software_render
    ));
    out.push_str(&format!(
        "Media preferred: {}\n",
        if d.media_preferred_set { "set" } else { "auto" }
    ));
    out.push_str(&format!(
        "WM: paused={} workspaces={} windows={} pinned_apps={} startup_lnk={}",
        d.wm_paused,
        d.wm_workspace_count,
        d.wm_window_count,
        d.pinned_apps_count,
        d.startup_lnk_exists
    ));
    out
}

fn reg_read_string(hkey: HKEY, name: &str) -> Option<String> {
    let wname: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if status.is_err() || kind != REG_SZ || !(2..=512).contains(&size) {
        return None;
    }
    let mut buf = vec![0u16; (size as usize).div_ceil(2)];
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut kind),
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    let val = String::from_utf16_lossy(&buf[..len]).trim().to_string();
    (!val.is_empty()).then_some(val)
}

fn reg_read_dword(hkey: HKEY, name: &str) -> Option<u32> {
    let wname: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    let mut kind = REG_VALUE_TYPE::default();
    let mut val = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(wname.as_ptr()),
            None,
            Some(&mut kind),
            Some((&mut val as *mut u32).cast()),
            Some(&mut size),
        )
    };
    if status.is_err() || kind != REG_DWORD || size != 4 {
        return None;
    }
    Some(val)
}

pub fn read_windows_build_string() -> String {
    let subkey: Vec<u16> = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"
        .encode_utf16()
        .chain(Some(0))
        .collect();
    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if opened.is_err() {
        return "unknown".into();
    }
    let build = reg_read_string(hkey, "CurrentBuildNumber");
    let ubr = reg_read_dword(hkey, "UBR");
    let display =
        reg_read_string(hkey, "DisplayVersion").or_else(|| reg_read_string(hkey, "ReleaseId"));
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    match (display, build, ubr) {
        (Some(dv), Some(b), Some(u)) => format!("{dv} (build {b}.{u})"),
        (Some(dv), Some(b), None) => format!("{dv} (build {b})"),
        (None, Some(b), Some(u)) => format!("build {b}.{u}"),
        (None, Some(b), None) => format!("build {b}"),
        _ => "unknown".into(),
    }
}

fn startup_shortcut_exists() -> bool {
    let Some(appdata) = std::env::var_os("APPDATA") else {
        return false;
    };
    std::path::PathBuf::from(appdata)
        .join("Microsoft")
        .join("Windows")
        .join("Start Menu")
        .join("Programs")
        .join("Startup")
        .join("frostbar.lnk")
        .exists()
}

pub fn collect_diagnostics_snapshot(state: &AppState) -> DiagnosticsSnapshot {
    let cfg = state.config_snapshot();
    let mons: Vec<MonitorInfo> = enum_monitors();
    let monitors = mons
        .into_iter()
        .map(|m| DiagnosticsMonitor {
            width: m.width(),
            height: m.height(),
            scale_pct: (m.scale() * 100.0).round() as u32,
            left: m.left,
            top: m.top,
            is_primary: m.is_primary,
        })
        .collect();
    let (wm_paused, wm_workspace_count, wm_window_count) = state
        .wm
        .read()
        .ok()
        .map(|wm| {
            let ws_count: usize = wm.monitors.iter().map(|m| m.workspaces.len()).sum();
            let win_count = wm.total_windows();
            (wm.paused, ws_count, win_count)
        })
        .unwrap_or((false, 0, 0));

    DiagnosticsSnapshot {
        version: env!("CARGO_PKG_VERSION").into(),
        try_mode: state.is_try_mode(),
        windows_build: read_windows_build_string(),
        monitors,
        bar_position: cfg.bar_position,
        bar_autohide: cfg.bar_autohide,
        bar_autohide_mode: cfg.bar_autohide_mode,
        bar_middle_click: cfg.bar_middle_click,
        theme: cfg.theme,
        glass_variant: cfg.glass_variant,
        glass_appearance: cfg.glass_appearance,
        software_render: cfg.software_render,
        media_preferred_set: !cfg.media_preferred_app.trim().is_empty(),
        wm_paused,
        wm_workspace_count,
        wm_window_count,
        pinned_apps_count: cfg.pinned_apps.len(),
        startup_lnk_exists: startup_shortcut_exists(),
    }
}

pub fn collect_diagnostics(state: &AppState) -> String {
    format_diagnostics_report(&collect_diagnostics_snapshot(state))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_report_is_clean_and_contains_core_fields() {
        let snap = DiagnosticsSnapshot {
            version: "0.10.0".into(),
            try_mode: false,
            windows_build: "23H2 (build 22631.4037)".into(),
            monitors: vec![
                DiagnosticsMonitor {
                    width: 1920,
                    height: 1080,
                    scale_pct: 100,
                    left: 0,
                    top: 0,
                    is_primary: true,
                },
                DiagnosticsMonitor {
                    width: 1920,
                    height: 1080,
                    scale_pct: 125,
                    left: 1920,
                    top: 0,
                    is_primary: false,
                },
            ],
            bar_position: "top".into(),
            bar_autohide: false,
            bar_autohide_mode: "always".into(),
            bar_middle_click: "close".into(),
            theme: "liquid-glass".into(),
            glass_variant: "regular".into(),
            glass_appearance: "dark".into(),
            software_render: false,
            media_preferred_set: true,
            wm_paused: false,
            wm_workspace_count: 6,
            wm_window_count: 4,
            pinned_apps_count: 2,
            startup_lnk_exists: true,
        };
        let report = format_diagnostics_report(&snap);
        assert!(report.contains("FrostBar: v0.10.0 (try_mode=false)"));
        assert!(report.contains("Windows: 23H2 (build 22631.4037)"));
        assert!(report.contains("Monitors (2):"));
        assert!(report.contains("#1 1920x1080 @ 100% (pos 0,0; primary)"));
        assert!(report.contains("#2 1920x1080 @ 125% (pos 1920,0)"));
        assert!(report.contains("Bar: pos=top autohide=false(mode=always) middle_click=close"));
        assert!(report.contains("Media preferred: set"));
        assert!(!report.contains("C:\\"));
        assert!(!report.contains("Users"));
    }
}
