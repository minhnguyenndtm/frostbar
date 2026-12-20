# Changelog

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
