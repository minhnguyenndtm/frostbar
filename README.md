# frostbar

Ultra-lightweight native Rust status bar and popup shell for **Windows 10/11 + [GlazeWM](https://github.com/glzr-io/glazewm)**.

Rendered directly with **Win32 + Direct2D / DirectWrite** — no Electron, no WebView2, no Node.js bridge, no PowerShell polling.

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

## Features

- **Multi-monitor floating 3-island bar** (supports negative monitor coordinates and normal z-order so fullscreen apps cover it)
- **GlazeWM v3 live IPC** via WebSocket: workspace pills (click / scroll / previous dot), `PAUSED` & binding mode badges, tiling direction toggle, focused window pills, and `--toggle-desktop` (`Win+D`)
- **Built-in System Tray** (`systray-util`): expandable horizontal strip with mouse-wheel scroll, hover tooltips, left/middle/right clicks, and dead-HWND pruning
- **Built-in WASAPI loopback visualizer**: 256-pt pure-Rust radix-2 FFT, 8 bars, auto-sleeps on silence, recovers automatically on playback device change
- **Native System Info**: CPU, RAM (60s sparkline history), Battery (charging indicator), Wi-Fi SSID/signal or Ethernet/VPN status, SMTC media controls
- **4 native Direct2D popups** (one shared window, memory released immediately on close):
  - **Calendar**: live clock, month navigation, Today shortcut
  - **Control Center**: DND, Dark/Light theme, Screenshot, Action Center (`Win+A`), Settings, switch back to Windows mode, Bluetooth radio toggle (WinRT), laptop Brightness slider (WMI), Output/Mic volume & device switchers (CoreAudio), Power Plans, and 2-click confirmed power actions
  - **System & Windows**: 60s CPU/RAM area sparklines + scrollable window list grouped by workspace
  - **Wallpaper Gallery**: scans your wallpaper folder recursively, search & folder filter pills, lazy disk-cached `256×144` JPEG thumbnails (36-item in-RAM LRU cleared on close), automatic `.webp → .png` conversion when applying
- **Built-in Explorer-only Taskbar Guard**: hides Windows taskbar while GlazeWM runs and restores it safely on exit
- **Bilingual UI**: English (default) and Vietnamese via `config.json`

## Prerequisites

- Windows 10 or Windows 11 (x86_64)
- [GlazeWM v3](https://github.com/glzr-io/glazewm)
- [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) installed locally (or set another Nerd Font in `config.json`)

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

## CLI Flags

- `frostbar.exe --toggle-desktop` — toggle empty `0 Desk` workspace on all monitors (used by `Win+D`)
- `frostbar.exe --open-wallpapers` — open the wallpaper gallery on the focused monitor (used by `Alt+W`)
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

## License

[MIT](./LICENSE) © 2026 minhnguyenndtm
