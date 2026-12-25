# frostbar

Ultra-lightweight **all-in-one native Rust** desktop shell (status bar + 5 popups + built-in BSP tiling WM + Direct2D window borders) for **Windows 10/11**.

Rendered directly with **Win32 + Direct2D / DirectWrite** — no Electron, no WebView2, no Node.js bridge, no PowerShell polling, and **no separate GlazeWM or `tacky-borders` install required**.

**English** | [Tiếng Việt](./README.vi.md)

## Why frostbar v0.7.0?

Measured on Windows 10 Pro 22H2 (dual monitors, 8 GB RAM; baseline numbers from v0.3.0):

| Component | WebView2 Stack + Separate WM/Borders | Separate `frostbar` v0.1 + GlazeWM + `tacky-borders` | **frostbar All-in-One (v0.3.0 baseline)** |
|---|---:|---:|---:|
| Status bar + 4 popups + systray | ~829 MB Private (14 procs) | ~18.8 MB (1 proc) | **Included** |
| Local bridge + taskbar guard + visualizer | ~58 MB (3 procs) | Included | **Included** |
| Tiling WM (`GlazeWM`) | ~5.4 MB (1 proc) | ~5.4 MB (1 proc) | **Built-in (BSP tree)** |
| Window borders (`tacky-borders`) | ~12.8 MB (1 proc) | ~12.8 MB (1 proc) | **Built-in (Direct2D)** |
| **Total** | **~905 MB (19 procs)** | **~37.0 MB (3 procs)** | **~24.1 MB (1 proc)** |

## Screenshots

### All-in-One Desktop (BSP Split-Tree Tiling + Frost Midnight Gradient Borders)

![frostbar All-in-One desktop](./docs/assets/hero-desktop.png)

### Status Bar (Workspaces, `resize` Mode Badge, Split Toggle, Media & Visualizer, Tray, Sysinfo)

![frostbar status bar](./docs/assets/bar.png)

### Popups (Shared Window — Memory Freed Immediately on Close)

| Calendar | Control Center |
| :---: | :---: |
| ![Calendar popup](./docs/assets/popup-calendar.png) | ![Control Center popup](./docs/assets/popup-control.png) |

| System & Open Windows | Wallpaper Gallery |
| :---: | :---: |
| ![System and Open Windows popup](./docs/assets/popup-system.png) | ![Wallpaper Gallery popup](./docs/assets/popup-wallpapers.png) |

| Media Controls (SMTC) | `0 Desk` Window Switcher (`Alt+Tab`) |
| :---: | :---: |
| ![Media popup](./docs/assets/popup-media.png) | ![Window Switcher popup](./docs/assets/popup-switcher.png) |

## Features

- **Built-in BSP Tiling Window Manager**: split-tree tiling with DPI-scaled gaps, `WM_GETMINMAXINFO`-aware water-filling balance, **per-workspace layouts (`Bsp` / `MasterStack` / `Monocle`)**, `SwapMaster` / `BalanceTree`, workspaces `1..6` + `0 Desk`, **workspace notification dots** (`HSHELL_FLASH` and unread title badges `(N)`/`[N]`) + stronger dashed previous-workspace border, **urgent workspace jump (`Alt+Shift+U`)**, **configured & inline workspace renaming (`wm.workspace_names`, `> rename`)**, **optional `wm.follow_on_move` / `show_workspace_window_count`**, **cross-workspace `Alt+Tab` switcher while on `0 Desk`** (native Windows `Alt+Tab` preserved elsewhere), **per-workspace monitor pinning (`wm.workspace_monitors`)**, **customizable keybindings (`wm.keybindings`)**, **declarative window rules (`wm.rules`)**, floating/fullscreen/minimize, **hidden scratchpad (`Alt+Minus`)**, Sleep/Wake recovery, safe `SWP_HIDEWINDOW`/`SWP_SHOWWINDOW` switching with persisted recovery ledger + panic hook + `--restore-windows` CLI, and **atomic session persistence/restore (`%LOCALAPPDATA%\frostbar\session.json`)**.
- **Built-in Direct2D Window Borders**: non-topmost click-through `FrostBarBorder` overlays with Frost Midnight linear-gradient active stroke, subtle inactive border, auto corner radius detection (Win10 `0px` / Win11 `8px`), hidden in fullscreen, capped at 12 overlays with immediate DIB release.
- **Multi-monitor floating 3-island bar**: **Per-Monitor DPI v2**, negative monitor coordinates, dynamic vertical centering (`bar_height` `24–48`), normal z-order so fullscreen apps cover it.
- **Built-in System Tray** (`systray-util`): expandable horizontal strip with mouse-wheel scroll, hover tooltips, left/middle/right clicks, and dead-HWND pruning.
- **Built-in WASAPI loopback visualizer**: 256-pt pure-Rust radix-2 FFT, 8 bars (Float32 / PCM 16/24/32-bit + `NaN` guard), auto-sleeps on silence, recovers automatically on playback device change.
- **Native System Info & Full SMTC Media**: CPU, RAM (60s sparkline history), Battery (charging indicator), Wi-Fi SSID/signal or Ethernet/VPN status, scrolling `Artist – Title` bar marquee (active only while playing and overflowing) with a `2px` progress bar, album art, seek/shuffle/repeat, and multi-session source switching (with `VK_MEDIA_*` fallback).
- **5 native Direct2D popups** (shared window, memory freed on close): Calendar, Control Center (DND, theme, screenshot, notifications, Bluetooth WinRT, WMI brightness, **true Windows default audio endpoint switching via `IPolicyConfig`**, Power Plans, 2-click power actions), System & Open Windows, Wallpaper Gallery (Unicode/IME & `Ctrl+V` search, disk-cached `256×144` JPEG thumbnails, 36-item in-RAM LRU cleared on close, `.webp → .png` conversion), and **Media** (album art, seek bar, playback/shuffle/repeat controls, SMTC source switcher).
- **Bilingual UI, Live Hot-Reload & Explorer-only Taskbar Guard**: English (default) and Vietnamese, automatic 2s `config.json` hot-reload (plus `Alt+Shift+R`) with broken-JSON protection, Nerd Font auto-probe, single **`~2.73 MiB`** CI release executable (MSVC; `~2.98 MiB` GNU).

## Default Keybindings

| Shortcut | Action |
|---|---|
| `Alt + 1..6` | Switch workspace (`Alt+A`/`S`/`D`: prev / next / recent) |
| `Alt + Shift + 1..6` | Move focused window to workspace (follows across monitors) |
| `Alt + H / J / K / L` *(or Arrows)* | Focus left / down / up / right |
| `Alt + Shift + H / J / K / L` *(or Arrows)* | Swap window position |
| `Alt + U / I / O / P` | Quick resize width/height (`±2%`) |
| `Alt + R` | Enter `resize` mode (`H/J/K/L`, `Esc`/`Enter` to exit) |
| `Alt + V` | Toggle next split direction (horizontal / vertical) |
| `Alt + Shift + Space` / `Alt + T` | Toggle centered floating / restore tiling |
| `Alt + F` / `Alt + M` | Toggle fullscreen / minimize |
| `Alt + C` / `Alt + Shift + Q` | Cycle focus / close focused window |
| `Alt + Enter` | Launch terminal (`wm.terminal`, default `wt`) |
| `Alt + Shift + U` | Jump to workspace with unread notification |
| `Alt + Space` | Open Command Palette (fuzzy switcher, commands, `> rename <name>`) |
| `Alt + W` | Open Wallpaper Gallery on focused monitor |
| `Alt + Minus` / `Alt + Shift + Minus` | Toggle scratchpad / move focused window to scratchpad |
| `Alt + Shift + G` | Cycle workspace layout (`Bsp` → `MasterStack` → `Monocle`) |
| `Alt + Shift + M` / `Alt + Shift + B` | Swap with master / balance BSP tree |
| `Win + D` | Toggle empty `0 Desk` workspace on all monitors |
| `Alt + Tab` *(on `0 Desk`)* | Open cross-workspace MRU window switcher |
| `Alt + Shift + P` | Pause / resume WM & hotkeys |
| `Alt + Shift + R` / `Alt + Shift + E` | Reload `config.json` / exit `frostbar` cleanly |

## Prerequisites

- Windows 10 or Windows 11 (x86_64)
- [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) installed locally (or set another Nerd Font in `config.json`)

## Quick Install

### Option 1: From GitHub Releases

1. Download and extract `frostbar-windows-x86_64.zip` from the latest release.
2. Run in PowerShell:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

Add `-Language vi` for Vietnamese UI or `-AutoStart` to create a Startup shortcut.

### Option 2: Build from Source

```powershell
git clone https://github.com/minhnguyenndtm/frostbar.git
cd frostbar
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1
```

> **Note (GNU toolchain & 8 GB RAM):** This repo keeps `Cargo.lock` pinned to pre-`raw-dylib` versions so it builds cleanly on `x86_64-pc-windows-gnu` without `dlltool.exe`. On low-RAM machines, pass `-j 1` to `cargo build`.

## Configuration

Config file location: `%USERPROFILE%\.config\frostbar\config.json`  
See [presets/config.example.json](./presets/config.example.json):

| Key | Type | Default | Description |
|---|---|---:|---|
| `language` | `"en"` \| `"vi"` | `"en"` | UI language |
| `font_family` | string | `"JetBrainsMono NF"` | Installed Nerd Font family name |
| `wallpaper_dir` | string | `""` | Wallpaper folder (empty = `%USERPROFILE%\Pictures\Wallpapers`; supports `~/` and `%USERPROFILE%`) |
| `hide_taskbar` | bool | `true` | Hide Explorer taskbar while `frostbar` is running |
| `bar_height` | number | `32` | Bar height in px (`24–48`) |
| `bar_offset_y` | number | `6` | Top margin in px (`0–32`) |
| `visualizer_enabled` | bool | `true` | Enable WASAPI loopback audio visualizer *(restart required on change)* |
| `show_workspace_window_count` | bool | `false` | Show window count next to non-empty workspace labels on the bar |
| `wm` | object | preset defaults | Gaps (`inner_gap`, `outer_*`), `scale_with_dpi`, `cursor_jump`, `follow_on_move`, `workspaces`, `workspace_monitors`, `workspace_names`, `terminal`, `keybindings`, `rules`, extra ignore/floating rules |
| `borders` | object | Frost Midnight | Border overlay `enabled`, `width`, `offset`, `radius` (`"auto"`), `active_colors`, `active_angle_deg`, `inactive_color`, `show_inactive` |

### Pinning Workspaces & Custom Keybindings

Pin workspaces using `"primary"`, `"secondary"`, a monitor index (`"0"`, `"1"`), or a device name (`"DISPLAY2"`, `"\\\\.\\DISPLAY2"`). Unplugged monitors fall back automatically to `primary`. Override any hotkey under `wm.keybindings` (including `toggle-desktop`, `open-wallpapers`, `terminal`), or set `""` to unbind a default shortcut:

```json
{
  "wm": {
    "workspace_monitors": {
      "1": "secondary",
      "2": "secondary",
      "3": "secondary",
      "4": "secondary",
      "5": "primary",
      "6": "primary"
    },
    "keybindings": {
      "alt+shift+x": "open-wallpapers",
      "alt+w": ""
    }
  }
}
```

Changes to `config.json` auto-reload within ~2 seconds (or press `Alt + Shift + R` immediately). Invalid JSON keeps the previous active settings and shows an error toast. Changing `visualizer_enabled` requires a restart.

Window rules can be declared in `wm.rules` (first match wins, evaluated before built-in ignore/floating lists). Workspace layout modes, managed windows (workspace + floating state), and scratchpad membership are saved atomically to `%LOCALAPPDATA%\frostbar\session.json` on clean exit and restored on the next launch for windows that are still open.

## CLI Flags

- `frostbar.exe --toggle-desktop` — toggle empty `0 Desk` workspace on all monitors (used by `Win+D`)
- `frostbar.exe --open-wallpapers` — open the wallpaper gallery on the focused monitor (used by `Alt+W`)
- `frostbar.exe --restore-windows` — emergency recovery: unhide any tracked windows and restore the native Explorer taskbar
- `frostbar.exe --version` — write version string to `%TEMP%\frostbar-version.txt` and exit

## Switch Mode & Uninstall

Toggle between `frostbar` and the native Windows taskbar:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:USERPROFILE\.config\frostbar\switch-mode.ps1" -Mode Toggle
```

Uninstall (restores hidden windows and the native Windows taskbar):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\uninstall.ps1
```

## Attribution

- Third-party credits: [NOTICE](./NOTICE)

## License

[MIT](./LICENSE) © 2026 minhnguyenndtm
