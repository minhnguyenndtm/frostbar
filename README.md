# frostbar

Ultra-lightweight **all-in-one native Rust** desktop shell (status bar + 4 popups + built-in BSP tiling WM + Direct2D window borders) for **Windows 10/11**.

Rendered directly with **Win32 + Direct2D / DirectWrite** — no Electron, no WebView2, no Node.js bridge, no PowerShell polling, and no separate GlazeWM or `tacky-borders` install required (`wm_mode: "glazewm"` fallback remains available).

**English** | [Tiếng Việt](./README.vi.md)

## Why frostbar?

Measured on Windows 10 Pro 22H2 (dual monitors, 8 GB RAM):

| Component | Typical WebView2 Bar Stack | frostbar |
|---|---:|---:|
| Status bar + 4 popups + systray | ~829 MB Private (14 procs) | **~17.5 MB Private (1 proc)** |
| Local bridge (`node`) | ~39 MB | 0 MB (built-in) |
| Taskbar guard helper | ~16 MB | 0 MB (built-in) |
| Audio visualizer (`cava`) | ~3 MB | 0 MB (built-in WASAPI FFT) |
| **Total** | **~887 MB** | **~17.5 MB (~98% less RAM)** |

## Screenshots

![frostbar status bar](./docs/assets/bar.png)

| Calendar | Control Center | Wallpaper Gallery |
| :---: | :---: | :---: |
| ![Calendar popup](./docs/assets/popup-calendar.png) | ![Control Center popup](./docs/assets/popup-control.png) | ![Wallpaper Gallery popup](./docs/assets/popup-wallpapers.png) |

## Features

- **Multi-monitor floating 3-island bar** with **Per-Monitor DPI v2**, negative monitor coordinates, dynamic vertical centering (`bar_height` `24–48`), and normal z-order so fullscreen apps cover it
- **Built-in BSP Tiling Window Manager & Borders (`wm_mode: "builtin"`, default)**: zero external WM needed — split-tree tiling with DPI-scaled gaps, workspaces `1..6` + `0 Desk`, global hotkeys (`Alt+H/J/K/L`, `Alt+1..6`, `Alt+R` resize mode, `Alt+Shift+R` reload, `Win+D`, `Alt+W`), wildcard ignore/floating rules, safe `--restore-windows` recovery, and Direct2D gradient window borders (non-topmost click-through, auto corner radius on Win10/11). Legacy `wm_mode: "glazewm"` WebSocket IPC remains available as a fallback.
- **Built-in System Tray** (`systray-util`): expandable horizontal strip with mouse-wheel scroll, hover tooltips, left/middle/right clicks, and dead-HWND pruning
- **Built-in WASAPI loopback visualizer**: 256-pt pure-Rust radix-2 FFT, 8 bars (Float32 / PCM 16/24/32-bit + `NaN` guard), auto-sleeps on silence, recovers automatically on playback device change
- **Native System Info**: CPU, RAM (60s sparkline history), Battery (charging indicator), Wi-Fi SSID/signal or Ethernet/VPN status, SMTC media controls (with `VK_MEDIA_*` fallback)
- **4 native Direct2D popups** (one shared window, memory released immediately on close):
  - **Calendar**: live clock, month navigation, Today shortcut
  - **Control Center**: DND, Dark/Light theme, Screenshot, Action Center (`Win+A`), Settings, switch back to Windows mode, Bluetooth radio toggle (WinRT), laptop Brightness slider (WMI), Output/Mic volume & **real Windows default endpoint switching (`IPolicyConfig`)**, Power Plans, and 2-click confirmed power actions
  - **System & Windows**: 60s CPU/RAM area sparklines + scrollable window list grouped by workspace
  - **Wallpaper Gallery**: scans your wallpaper folder recursively, **Unicode/IME & `Ctrl+V` search**, folder filter pills, lazy disk-cached `256×144` JPEG thumbnails (36-item in-RAM LRU cleared on close), automatic `.webp → .png` conversion when applying
- **Built-in Explorer-only Taskbar Guard**: hides Windows taskbar while GlazeWM runs and restores it safely on exit
- **Bilingual UI & Nerd Font Auto-Probe**: English (default) and Vietnamese via `config.json`, auto-probes installed Nerd Fonts with a one-time warning toast if missing, single **`~1.73 MiB`** release executable

## Prerequisites

- Windows 10 or Windows 11 (x86_64)
- [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) installed locally (or set another Nerd Font in `config.json`)
- *(Optional fallback only)* [GlazeWM v3](https://github.com/glzr-io/glazewm) if setting `"wm_mode": "glazewm"`

## Quick Install

### Option 1: From GitHub Releases

1. Download and extract `frostbar-windows-x86_64.zip` from the latest release.
2. Run in PowerShell:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -ApplyGlazeConfig
```

Add `-Language vi` for Vietnamese UI, or `-AutoStart` to create a Startup shortcut.

### Option 2: Build from Source

```powershell
git clone https://github.com/minhnguyenndtm/frostbar.git
cd frostbar
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -ApplyGlazeConfig
```

> **Note (GNU toolchain & 8 GB RAM):** This repo keeps `Cargo.lock` pinned to pre-`raw-dylib` versions (`tokio 1.45.1`, `tungstenite 0.24`, `uuid 1.11`, `windows-sys 0.52/0.59`) so it builds cleanly on `x86_64-pc-windows-gnu` without `dlltool.exe`. On low-RAM machines, pass `-j 1` to `cargo build`.

## Configuration

Config file location: `%USERPROFILE%\.config\frostbar\config.json`  
See [presets/config.example.json](./presets/config.example.json):

| Key | Type | Default | Description |
|---|---|---:|---|
| `language` | `"en"` \| `"vi"` | `"en"` | UI language |
| `font_family` | string | `"JetBrainsMono NF"` | Installed Nerd Font family name |
| `wallpaper_dir` | string | `""` | Wallpaper folder (empty = `%USERPROFILE%\Pictures\Wallpapers`; supports `~/` and `%USERPROFILE%`) |
| `hide_taskbar` | bool | `true` | Auto-hide Explorer taskbar while GlazeWM is running |
| `glazewm_port` | number | `6123` | GlazeWM WebSocket IPC port |
| `bar_height` | number | `32` | Bar height in px (`24–48`) |
| `bar_offset_y` | number | `6` | Top margin in px (`0–32`) |
| `visualizer_enabled` | bool | `true` | Enable WASAPI loopback audio visualizer |
| `wm_mode` | `"builtin"` \| `"glazewm"` | `"builtin"` | Window manager backend (`builtin` needs no external GlazeWM) |
| `wm` | object | preset defaults | Gaps (`inner_gap`, `outer_*`), `scale_with_dpi`, `cursor_jump`, `workspaces`, `workspace_monitors` (e.g. `{"1":"secondary","5":"primary"}`), `terminal`, extra ignore/floating rules |
| `borders` | object | Frost Midnight | Border overlay `enabled`, `width`, `offset`, `radius` (`"auto"`), `active_colors`, `active_angle_deg`, `inactive_color`, `show_inactive` |

## CLI Flags

- `frostbar.exe --toggle-desktop` — toggle empty `0 Desk` workspace on all monitors (used by `Win+D`)
- `frostbar.exe --open-wallpapers` — open the wallpaper gallery on the focused monitor (used by `Alt+W`)
- `frostbar.exe --restore-windows` — emergency recovery: unhide any tracked windows and restore the native Explorer taskbar
- `frostbar.exe --version` — write version string to `%TEMP%\frostbar-version.txt` and exit

## Switch Mode & Uninstall

Toggle between GlazeWM + frostbar and the native Windows taskbar:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:USERPROFILE\.config\frostbar\switch-mode.ps1" -Mode Toggle
```

Uninstall (restores the native Windows taskbar and leaves GlazeWM config untouched):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\uninstall.ps1
```

## Testing & Attribution

- Quality gates, integration suites, and live E2E checklist: [docs/TEST_PLAN.md](./docs/TEST_PLAN.md) (`16` automated Rust tests + `14/14` live mouse E2E checks)
- Release workflow: [docs/RELEASE_CHECKLIST.md](./docs/RELEASE_CHECKLIST.md)
- Third-party credits: [NOTICE](./NOTICE)

## License

[MIT](./LICENSE) © 2026 minhnguyenndtm
