<p align="center">
  <img src="./docs/assets/logo.png" width="128" height="128" alt="frostbar logo" />
</p>

<h1 align="center">frostbar</h1>

<p align="center">
  Ultra-lightweight <strong>all-in-one native Rust</strong> desktop shell (status bar + 12 popups + Direct2D OSD + built-in BSP/MasterStack/Grid/Monocle tiling WM + Direct2D window borders + local IPC CLI) for <strong>Windows 10/11</strong>.
</p>

<p align="center">
  <strong>English</strong> | <a href="./README.vi.md">Tiếng Việt</a>
</p>

Rendered directly with **Win32 + Direct2D / DirectWrite** — no Electron, no WebView2, no Node.js bridge, no PowerShell polling, and **no separate GlazeWM or `tacky-borders` install required**.

## Why frostbar v0.10.0?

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

| Command Palette (`Alt+Space`) | Per-App Volume Mixer |
| :---: | :---: |
| ![Command Palette popup](./docs/assets/popup-palette.png) | ![Per-App Volume Mixer popup](./docs/assets/popup-mixer.png) |

## Features

- **Built-in Tiling Window Manager**: split-tree BSP tiling with DPI-scaled gaps, `WM_GETMINMAXINFO`-aware water-filling balance, **4 per-workspace layouts (`Bsp` / `MasterStack` / `Grid` / `Monocle`)**, **4-mode edge-push resize (`Ctrl+Alt+Arrows`, multi-speed `Alt+R`) & one-shot Merge mode (`Alt+G`)**, `SwapMaster` / `BalanceTree`, **opt-in Smart Gaps & Smart Borders (`wm.smart_gaps`, `wm.smart_borders`)**, **Sticky / Pinned windows across workspaces (`Alt+Shift+Y`, rule `sticky: true`)**, **Window Marks (`Alt+Shift+'` / `Alt+'`, `a–z`)**, **Named Scratchpads (`wm.scratchpads`, `scratchpad-toggle <name>`) + default hidden scratchpad (`Alt+Minus`)**, **drag-to-monitor workspace transfer**, workspaces `1..6` + `0 Desk`, **new windows open on the focused workspace** (unless overridden by `wm.rules`), **workspace notification dots** (`HSHELL_FLASH` and unread title badges `(N)`/`[N]`) + stronger dashed previous-workspace border, **urgent workspace jump (`Alt+Shift+U`)**, **configured & inline workspace renaming (`wm.workspace_names`, `> rename`)**, **optional `wm.follow_on_move` / `show_workspace_window_count` / `workspace_app_icons` (Nerd Font glyphs)**, **`Alt+Tab` live-preview switcher** (cross-workspace on `0 Desk`; opt-in `wm.workspace_alt_tab` scoped to focused workspace incl. minimized & sticky, skipped if `<= 1` window), **per-workspace monitor pinning (`wm.workspace_monitors`)**, **customizable keybindings (`wm.keybindings`)**, **declarative window rules (`wm.rules`)**, floating/fullscreen/minimize, Sleep/Wake recovery, IME/PiP/UWP/owned-dialog hardening, owned shadow/companion window sync, safe `SWP_HIDEWINDOW`/`SWP_SHOWWINDOW` switching with PID + `creation_time`-verified recovery ledger + startup auto-recovery + panic hook + `--restore-windows` CLI, and **atomic session persistence/restore (`%LOCALAPPDATA%\frostbar\session.json`)**.
- **Built-in Direct2D Window Borders**: non-topmost click-through `FrostBarBorder` overlays with Frost Midnight linear-gradient active stroke, **opt-in `borders.auto_sync_theme`** syncing border colors to active Theme / Wallpaper preset, subtle inactive border, auto corner radius detection (Win10 `0px` / Win11 `8px`), modal-dialog Z-order safety, hidden in fullscreen & Smart Borders solo workspaces, capped at 12 overlays with immediate DIB release.
- **Multi-monitor floating 3-island bar**: **Per-Monitor DPI v2**, `bar_position: "top" | "bottom"`, opt-in smart auto-hide (`bar_autohide` with `bar_autohide_mode: "always" | "dodge"`), configurable `bar_modules` (including opt-in `gpu` & `bluetooth_battery`), `bar_middle_click: "close" | "new_window"`, `pinned_apps`, interactive **Bar App Icons** (Win32 `HICON` + real UWP `AppxManifest.xml` PNG logos, audio-playing indicator, drag-to-workspace & reorder, **Hover Live Preview** via `DwmRegisterThumbnail`), **Mic/Camera privacy indicators** (`ConsentStore`, left-click Mic toggles mute, right-click opens Privacy settings), optional Pomodoro & Custom Info Pill, negative monitor coordinates, dynamic vertical centering (`bar_height` `24–48`), normal z-order so fullscreen apps cover it, and **Theme Presets (`frost` / `catppuccin` / `nord` / `gruvbox` / `liquid-glass` Apple Tahoe 26 / `wallpaper`)** with `glass_variant`, `glass_appearance`, `theme_schedule` (`"hours" | "windows"`), and `context_rules` (`battery_calm`, `pause_on_fullscreen`).
- **Built-in System Tray** (`systray-util`): expandable horizontal strip with mouse-wheel scroll, hover tooltips, left/middle/right clicks, and dead-HWND pruning.
- **Built-in WASAPI loopback visualizer**: 256-pt pure-Rust radix-2 FFT, 8 bars (Float32 / PCM 16/24/32-bit + `NaN` guard), partial `render_viz_only` repaint, auto-sleeps on silence, recovers automatically on playback device change.
- **Native System Info & Full SMTC Media**: CPU, RAM (60s sparkline history), **GPU monitor** (PerfLib V2 / DXGI / `D3DKMT*`), **Bluetooth device battery** (`cfgmgr32.dll`), Battery (charging indicator & ETA tooltip), Wi-Fi SSID/signal or Ethernet/VPN status with live speed tooltip, scrolling `Artist – Title` bar marquee (active only while playing and overflowing) with a `2px` progress bar, album art, seek/shuffle/repeat, and persistent `media_preferred_app` multi-session switching (with `VK_MEDIA_*` fallback).
- **12 native Direct2D popups + Direct2D OSD Pill** (shared popup window, memory freed on close): **Calendar** (daily notes/pins & keyboard nav), **Control Center** (tabbed `[Controls | Mixer]` with **Per-App Volume Mixer via `IAudioSessionManager2`**, **Bluetooth battery strip**, **Caffeine idle inhibitor**, DND, theme, screenshot, notifications, Bluetooth WinRT, WMI brightness, **true Windows default audio endpoint switching via `IPolicyConfig`**, Power Plans, 2-click power actions), **System** (`CPU & RAM` | `GPU` | `Storage` fixed-height tabs above live-filtered open windows), **Wallpaper Gallery** (keyboard grid nav, **IMM32 IME / Vietnamese Telex** live composition & `Ctrl+V` search, disk-cached `256×144` JPEG thumbnails, 36-item in-RAM LRU cleared on close, `.webp → .png` conversion), **Media** (album art, seek bar, keyboard shortcuts, playback/shuffle/repeat controls, SMTC source switcher), **Command Palette (`Alt+Space`)** (fuzzy windows/commands/workspaces with DirectWrite match highlighting, lazy `18×18` app/file icons & atomic frecency, **Start Menu `.lnk` app launcher**, **auto-calc & `=` scientific calculator** with `hex`/`bin`, **URL/path/`%ENV%` dir autocomplete & `?` web search fallback**, **`$` 33 Windows Settings pages**, **`> inspect` Window Inspector** with 1-click `wm.rules` JSON copy, **`> audio` / `> diagnostics` / `> power` (2-step Restart/Shutdown) / `> recycle bin` / `> config` / `> theme` / `> color`**, **`palette` bookmarks/aliases/custom commands**, secondary hotkeys `Ctrl+Shift+Enter`/`Ctrl+O`/`Ctrl+C`/`Del`/`Ctrl+W`, **RAM-only clipboard history `@` with Pin `Ctrl+B` / Delete & `palette.snippets`**, full **IMM32 IME / Vietnamese Telex** live typing), **2-column Window Switcher (`Alt+Tab` on `0 Desk`, opt-in focused-workspace on normal workspaces)** with live DWM preview, hover `×` & `Del`/`W` close, **Keybind Cheatsheet (`Alt+/`)** with live search reflecting `wm.keybindings`, **Quick Settings (`Alt+,`)**, **Quick Notes (`Alt+N`, checklist + search + atomic `notes.md`)**, **Workspace Overview (`Alt+Shift+Tab`)**, and **Clipboard History Picker (`Alt+Shift+V` / opt-in `Win+V`, text + `#HEX`/`rgb()` color swatches + `CF_HDROP` files + `PNG`/`CF_DIB` images in RAM)**, plus a non-focus-stealing **Direct2D OSD Pill (`FrostBarOsd`)** for Volume, Mute, Mic Mute, Brightness, and Media.
- **Local Named Pipe CLI/IPC, Crash Watchdog, Bilingual UI, Live Hot-Reload & Explorer-only Taskbar Guard**: `frostbar cmd` & `frostbar query --json [--inspect]` over local-only Named Pipe (`\\.\pipe\frostbar-ipc`, including `audio-toggle-mic-mute`, `diagnostics`, `gpus`, `bluetooth_devices`, `audio.mic_muted`), watchdog `--guard`/`--restore`, `--try` preview mode, English (default) and Vietnamese, automatic 2s `config.json` hot-reload (plus `Alt+Shift+R`) with broken-JSON protection, `TaskbarCreated` recovery, Nerd Font auto-probe, single **`~4.05 MiB`** GNU release executable (`< 8 MiB` CI budget, `0` extra runtime dependencies).

## Default Keybindings

| Shortcut | Action |
|---|---|
| `Alt + 1..6` | Switch workspace (`Alt+A`/`S`/`D`: prev / next / recent) |
| `Alt + Shift + 1..6` | Move focused window to workspace (follows across monitors) |
| `Alt + H / J / K / L` *(or Arrows)* | Focus left / down / up / right |
| `Alt + Shift + H / J / K / L` *(or Arrows)* | Swap window position |
| `Ctrl + Alt + H / J / K / L` *(or Arrows)* | Edge-push resize (`±wm.resize_step`, works in BSP/Grid/MasterStack/Floating) |
| `Alt + U / I / O / P` | Quick resize width/height (`±2%`) |
| `Alt + R` | Enter multi-speed `resize` mode (`H/J/K/L`, `Shift` 2×, `Ctrl` 1%, `Esc`/`Enter` to exit) |
| `Alt + G` | Enter one-shot `merge` mode (`H/J/K/L` to merge/promote edge, `Esc`/`Enter` to cancel) |
| `Alt + V` | Toggle next split direction (horizontal / vertical) |
| `Alt + Shift + Space` / `Alt + T` | Toggle centered floating / restore tiling |
| `Alt + Shift + Y` | Toggle sticky / pinned window across workspaces |
| `Alt + Shift + O` / `Alt + Shift + I` | Toggle window opacity (85% / 100%) / always-on-top |
| `Alt + F` / `Alt + M` | Toggle fullscreen / minimize |
| `Alt + C` / `Alt + Shift + Q` | Cycle focus / close focused window |
| `Alt + Enter` | Launch terminal (`wm.terminal`, default `wt`) |
| `Alt + Shift + U` | Jump to workspace with unread notification |
| `Alt + Space` | Open Command Palette (windows, `.lnk` apps, `>` cmds/`inspect`/`audio`/`power`/`theme`, `#` ws, `$` settings, `?` web, `!` shell, `=`/auto calc, `@` clip, bookmarks/aliases; `Ctrl+Shift+Enter` Admin, `Ctrl+O` folder, `Ctrl+C` copy, `Del`/`Ctrl+W` close/delete) |
| `Alt + /` | Open Keybind Cheatsheet popup (reflects live `wm.keybindings`) |
| `Alt + ,` / `Alt + N` | Open Quick Settings / Quick Notes popup |
| `Alt + Shift + Tab` | Open Workspace Overview popup |
| `Alt + Shift + V` *(or opt-in `Win + V`)* | Open Clipboard History Picker (text, color swatch, files, images) |
| `Alt + Shift + C` | Pick color at cursor (`#HEX`) |
| `Ctrl + Alt + M` | Toggle global microphone mute (or left-click Mic indicator on bar) |
| `Alt + Shift + '` / `Alt + '` | Set window mark (`a–z`) / jump to window mark (`a–z`) |
| `Alt + W` | Open Wallpaper Gallery on focused monitor |
| `Alt + Minus` / `Alt + Shift + Minus` | Toggle scratchpad / move focused window to scratchpad |
| `Alt + Shift + G` | Cycle workspace layout (`Bsp` → `MasterStack` → `Grid` → `Monocle`) |
| `Alt + Shift + M` / `Alt + Shift + B` | Swap with master / balance tree |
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
| `theme` | string | `"frost"` | UI palette preset: `"frost"`, `"catppuccin"`, `"nord"`, `"gruvbox"`, `"liquid-glass"`, or `"wallpaper"` (auto-color) |
| `glass_variant` / `glass_appearance` | string | `"regular"` / `"auto"` | Liquid Glass surface style (`regular`/`clear`/`tinted`) and tone (`auto`/`light`/`dark`) |
| `theme_schedule` | object | disabled | Scheduled day/night or Windows theme switching (`enabled`, `mode`: `"hours"` \| `"windows"`, `day_start`, `night_start`, `day_theme`, `day_appearance`, `night_theme`, `night_appearance`) |
| `context_rules` | object | disabled | Runtime context overrides (`battery_calm`, `pause_on_fullscreen`) |
| `font_family` | string | `"JetBrainsMono NF"` | Installed Nerd Font family name |
| `wallpaper_dir` | string | `""` | Wallpaper folder (empty = `%USERPROFILE%\Pictures\Wallpapers`; supports `~/` and `%USERPROFILE%`) |
| `hide_taskbar` | bool | `true` | Hide Explorer taskbar while `frostbar` is running |
| `bar_autohide` / `bar_autohide_mode` | bool / string | `false` / `"always"` | Smart auto-hide the bar (`"always"` \| `"dodge"`) until pointer approaches edge or window overlaps |
| `bar_position` | `"top"` \| `"bottom"` | `"top"` | Place the bar at the top or bottom edge of each monitor |
| `bar_height` | number | `32` | Bar height in px (`24–48`) |
| `bar_offset_y` | number | `6` | Top/bottom margin in px (`0–32`) |
| `bar_middle_click` | `"close"` \| `"new_window"` | `"close"` | Middle-click behavior on bar app icons |
| `bar_hover_preview` | bool | `true` | Show live DWM window preview card when hovering bar app icons |
| `media_preferred_app` | string | `""` | Preferred SMTC media player app ID (`""` = Auto / follow Windows) |
| `pinned_apps` | array | `[]` | Pinned app launchers on the left bar (`process`, `command`, optional `label`) |
| `bar_modules` | object | all `true` (except `gpu`, `bluetooth_battery`: `false`) | Toggle visibility of individual bar modules |
| `clipboard_history` / `clipboard_history_limit` / `clipboard_win_v` | bool / num / bool | `false` / `20` / `false` | RAM-only clipboard history (`text`, colors, `CF_HDROP` files, `PNG`/`CF_DIB` images) and opt-in `Win+V` capture |
| `pomodoro` / `custom_pill` | object | disabled | Opt-in Pomodoro focus timer pill and single custom info pill (`file_path` or `command`) |
| `software_render` | bool | `false` | Opt-in Direct2D WARP software rendering (auto-fallback still active if HW D2D fails) |
| `visualizer_enabled` | bool | `true` | Enable WASAPI loopback audio visualizer *(hot-toggle supported)* |
| `show_workspace_window_count` | bool | `false` | Show window count next to non-empty workspace labels on the bar |
| `workspace_app_icons` | bool | `false` | Show dynamic Nerd Font app icons inside non-empty workspace pills |
| `palette` | object | Google `search_url`, empty lists | `search_url` (`{query}`), `snippets`, `bookmarks` (`name`, `url`, `keyword`), single-pass `aliases`, and `custom_commands` (`name`, `command`, `subtitle`, `admin`) |
| `osd` | object | enabled, `bottom_center`, `1500ms` | Native Direct2D OSD pill: `enabled`, `position` (`"bottom_center"` \| `"top_center"`), `duration_ms` (`500–5000`) |
| `wm` | object | preset defaults | Gaps (`inner_gap`, `outer_*`), `smart_gaps`, `smart_borders`, `resize_step`, `scale_with_dpi`, `cursor_jump`, `follow_on_move`, `focus_follows_mouse`, `alt_drag_windows`, `workspace_alt_tab`, `workspaces`, `workspace_monitors`, `workspace_names`, `layout_cycle`, `terminal`, `keybindings`, `rules` (including `sticky`), `scratchpads`, `startup_apps`, extra ignore/floating rules |
| `borders` | object | Frost Midnight | Border overlay `enabled`, `auto_sync_theme` (`false`), `width`, `offset`, `radius` (`"auto"`), `active_colors`, `active_angle_deg`, `inactive_color`, `show_inactive` |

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

Changes to `config.json` auto-reload within ~2 seconds (or press `Alt + Shift + R` immediately). Invalid JSON keeps the previous active settings and shows an error toast. `visualizer_enabled` hot-toggles immediately without restarting.

Window rules can be declared in `wm.rules` (first match wins, evaluated before built-in ignore/floating lists). Workspace layout modes, managed windows (workspace + floating state), and scratchpad membership are saved atomically to `%LOCALAPPDATA%\frostbar\session.json` on clean exit and restored on the next launch for windows that are still open.

## CLI Flags & Local IPC

- `frostbar.exe cmd <command> [--out <path>]` — send a WM/shell command over the local Named Pipe (`\\.\pipe\frostbar-ipc`), e.g. `frostbar.exe cmd theme nord`, `frostbar.exe cmd mark-set a`, `frostbar.exe cmd scratchpad-toggle notes`
- `frostbar.exe query [--json] [--inspect] [--out <path>]` — return live JSON snapshot (monitors, workspaces, focused window, marks, scratchpads, audio/media state; add `--inspect` for focused window metadata). In PowerShell, pipe output (e.g. `frostbar.exe query --json | Out-String`) or pass `--out <path>`
- `frostbar.exe --open-palette` — open the Command Palette on the focused monitor (used by `Alt+Space`)
- `frostbar.exe --toggle-desktop` — toggle empty `0 Desk` workspace on all monitors (used by `Win+D`)
- `frostbar.exe --open-wallpapers` — open the wallpaper gallery on the focused monitor (used by `Alt+W`)
- `frostbar.exe --try` — preview mode without hiding the native Explorer taskbar
- `frostbar.exe --restore` — full emergency recovery: unhide tracked windows and restore the Explorer taskbar
- `frostbar.exe --restore-windows` — emergency recovery: unhide any tracked windows only
- `frostbar.exe --guard <pid> [--taskbar]` — internal crash-recovery watchdog spawned automatically alongside `frostbar`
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
