# Changelog

## v0.1.0 — 2026-12-20

Initial public release of **frostbar**, replacing multi-process WebView2 bars with a single native Rust executable (~17.5 MB Private RAM).

### Added
- Native Win32 + Direct2D/DirectWrite multi-monitor 3-island status bar with grayscale AA layered rendering.
- GlazeWM v3 WebSocket IPC integration, live event subscriptions, and `--toggle-desktop` (`Win+D`).
- System tray integration via `systray-util 0.2.0` on a single-threaded Tokio runtime.
- Pure-Rust 256-pt radix-2 FFT WASAPI loopback visualizer with silence auto-sleep and device-change recovery.
- Native system providers: CPU/RAM/Battery/Network (`IpHelper` + `WlanAPI`), CoreAudio devices, WinRT SMTC media controls, WinRT Bluetooth radio toggle, WMI laptop brightness, Power Plans, Registry Dark/Light & DND toggles.
- Four shared-window Direct2D popups: Calendar, Control Center, System & Open Windows, and Wallpaper Gallery (disk-cached `256×144` JPEG thumbnails + 36-item in-RAM LRU cleared on close + `.webp → .png` conversion).
- Explorer-only taskbar guard built into the main binary.
- JSON configuration (`~/.config/frostbar/config.json`) and bilingual UI (`en` / `vi`).
- Clean GlazeWM preset, portable `install.ps1` / `uninstall.ps1` / `switch-mode.ps1`, MIT license, and GitHub Actions CI/Release workflow.
