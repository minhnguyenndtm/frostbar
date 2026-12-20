# Changelog

## v0.2.0 — 2026-12-21

**All-in-One native Rust desktop shell release** — a single **`~1.93 MiB`** executable (**`~24 MB` Private RAM**) replacing `frostbar` + `GlazeWM` + `tacky-borders` with zero new dependencies (`wm_mode: "glazewm"` fallback retained).

### Added
- **Built-in BSP Split-Tree Tiling WM (`src/wm/`)** — runs directly inside `frostbar.exe` with no separate GlazeWM installation required:
  - Pure-Rust BSP split-tree layout (`src/wm/tree.rs`) with configurable inner/outer gaps, DPI scaling, workspaces `1..6` + `0 Desk`, multi-monitor support, floating/fullscreen/minimize, and `WmCommand::parse`.
  - Zero-dependency wildcard window rules (`src/wm/rules.rs`) matching shell/IME/Office/PiP ignores and floating utilities.
  - Win32 runtime (`src/wm/win32.rs`) via `SetWinEventHook` + `DeferWindowPos` with `DWMWA_EXTENDED_FRAME_BOUNDS` invisible-border compensation, safe `SWP_HIDEWINDOW`/`SWP_SHOWWINDOW` workspace switching (show target → focus → hide old), persisted recovery ledger (`%TEMP%\frostbar-hidden-windows.json`), panic restore hook, and periodic dead-HWND pruning.
  - Low-level global hotkeys (`src/wm/hotkeys.rs`, `WH_KEYBOARD_LL`) matching the GlazeWM preset keymap (`Alt+H/J/K/L`, `Alt+Shift+...`, `Alt+R` resize mode, `Alt+1..6`, `Win+D`, `Alt+W`, `Alt+Shift+R` reload config) with `GetAsyncKeyState` modifier reading and VK `0xE8` menu-mask injection.
- **Built-in Direct2D Window Border Engine (`src/borders.rs`)** — replaces `tacky-borders` with non-topmost click-through `FrostBarBorder` overlays using `D2D1` linear-gradient strokes, Windows 10/11 auto corner radius detection, and immediate surface release on hide/shutdown.
- **Dual-backend `WmSender`** — defaults to `wm_mode: "builtin"` while retaining `"glazewm"` fallback in `config.json`.
- **Emergency recovery CLI**: `frostbar.exe --restore-windows` unhides any windows tracked by the built-in WM and restores the Explorer taskbar.
- **Per-workspace monitor binding (`wm.workspace_monitors`)**: pin any workspace to `"primary"`, `"secondary"`, a monitor index (`"0"`, `"1"`, ...), or device name (`"DISPLAY2"`, `"\\\\.\\DISPLAY2"`), with automatic primary fallback on disconnect and live reload via `Alt+Shift+R`.
- **New automated tests** across `tests/f11_wm_tree.rs` (16), `tests/f12_hotkeys.rs` (3), and `tests/f13_borders.rs` (3).

### Changed
- `presets/config.example.json` and `scripts/{install,switch-mode,uninstall}.ps1` now default to All-in-One `builtin` mode while preserving `glazewm` fallback and invoking `--restore-windows` on forced shutdown/uninstall.

## v0.1.0 — 2026-12-20

Initial public release of **frostbar**, replacing multi-process WebView2 bars with a single native Rust executable (~17.5 MB Private RAM, ~1.73 MiB binary).

### Added
- Native Win32 + Direct2D/DirectWrite multi-monitor 3-island status bar with grayscale AA layered rendering, Per-Monitor DPI v2 scaling, dynamic vertical centering (`bar_height` `24–48`), and explicit `IDC_ARROW` class cursors.
- GlazeWM v3 WebSocket IPC integration, live event subscriptions, auto-reconnect, configurable `glazewm_port` fallback guard, and `--toggle-desktop` (`Win+D`).
- System tray integration via `systray-util 0.2.0` on a single-threaded Tokio runtime with dead-HWND pruning.
- Pure-Rust 256-pt radix-2 FFT WASAPI loopback visualizer supporting Float32 / 16-, 24-, and 32-bit PCM with `NaN` guards, silence auto-sleep, and automatic endpoint-change recovery.
- Native system providers: CPU/RAM/Battery/Network (`IpHelper` + `WlanAPI`), CoreAudio volume/mute and true Windows default endpoint switching (`IPolicyConfig`), WinRT SMTC media controls (with `VK_MEDIA_*` fallback), WinRT Bluetooth radio toggle, WMI laptop brightness, Power Plans, non-blocking Registry Dark/Light & DND toggles, and STA `ShellExecuteW`.
- Four shared-window Direct2D popups (safe re-entrancy handling, clean shutdown order before `ExitProcess`, opaque toast backdrops, tooltip suppression while popups are open): Calendar, Control Center, System & Open Windows, and Wallpaper Gallery (Unicode/IME + `Ctrl+V` search, disk-cached `256×144` JPEG thumbnails with corrupt-cache recovery, 36-item in-RAM LRU cleared on close, and direct PNG/JPEG/WebP codecs).
- Explorer-only taskbar guard built into the main binary.
- JSON configuration (`~/.config/frostbar/config.json`), bilingual UI (`en` / `vi`), and Nerd Font auto-probe with one-time warning toast.
- Clean GlazeWM preset, hardened `install.ps1` / `uninstall.ps1` / `switch-mode.ps1` scripts (`WM_CLOSE` IPC, Explorer-only taskbar detection, `tacky-borders` deduplication, detached WMI launch), `16` automated Rust tests, clean English screenshots, `NOTICE`, MIT license, and GitHub Actions CI/Release workflow (`rustfmt`, `clippy`, `< 4 MiB` size guard, SHA-256 checksum).
