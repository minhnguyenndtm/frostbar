# Changelog

## v0.10.0 — 2026-12-31

Major desktop shell polish & capability release (0 new Cargo crates, GNU release `~4.05 MiB` under the raised `8 MiB` CI budget) introducing Apple Liquid Glass (Tahoe 26), 4 new Direct2D popups (12 total), interactive bar app icons with live DWM hover previews, 2-column window switcher, watchdog `--guard`/`--restore`, Mic/Camera privacy indicators, Command Palette Wave 1, Smooth Pro Waves 1–3B (GPU monitor, Bluetooth battery, smart auto-hide `dodge`, Windows theme sync, context rules), Global Mic Mute, WCAG 2.1 AA / Win32 focus & clipboard hardening, and `718` passing tests (`1` ignored benchmark).

### Added
- **Global Mic Mute (`src/services/audio/`, `src/ui/bar/`, `src/ui/osd.rs`, `src/wm/hotkeys/`, `src/services/ipc.rs`, `src/core/palette/commands.rs`)**:
  - Event-driven CoreAudio `eCapture` notification callback for the default recording device.
  - Default `Ctrl+Alt+M` hotkey (overridable/unbindable in `wm.keybindings`, shown in Cheatsheet), Palette `> tat mic` / `> mic mute`, and IPC `audio-toggle-mic-mute` plus `audio.mic_muted` / `audio.default_mic` in `query --json`.
  - Clickable Mic bar indicator (left-click toggles mute, right-click opens Windows Privacy settings; stays visible with `MIC_OFF` icon while muted) and non-activating `OsdPayload::MicMute` Direct2D OSD pill.
- **Smooth Pro Waves 1–3B (`src/services/gpu.rs`, `src/services/bluetooth.rs`, `src/core/diagnostics.rs`, `src/core/config.rs`, `src/ui/`)**:
  - **Wave 1**: Hover `×` close button on Alt+Tab Switcher cards, configurable `bar_middle_click: "close" | "new_window"`, persistent `media_preferred_app` with `Auto` chip, and `> diagnostics` / `frostbar cmd diagnostics`.
  - **Wave 2**: Smart Auto-Hide `bar_autohide_mode: "always" | "dodge"`, `theme_schedule.mode: "hours" | "windows"` (`AppsUseLightTheme` + `ImmersiveColorSet`), and opt-in `context_rules` (`battery_calm`, `pause_on_fullscreen`).
  - **Wave 3A (GPU Monitor)**: Zero-crate PerfLib V2 / DXGI / `D3DKMT*` sampler (`System` popup 3 tabs: `CPU & RAM | GPU | Storage`), opt-in `bar_modules.gpu` pill, Quick Settings toggle, and IPC `gpus`.
  - **Wave 3B (Bluetooth Battery)**: Dynamic `cfgmgr32.dll` device classifier & battery strip in Control Center, opt-in `bar_modules.bluetooth_battery` pill, Quick Settings toggle, and IPC `bluetooth_devices`.
- **Command Palette Wave 1 (`src/core/calc.rs`, `src/core/palette/`, `src/core/config.rs`, `src/services/actions/`, `src/surface/{font,draw}.rs`, `src/ui/popups/{palette,palette_switcher}.rs`, `src/app/popup_proc.rs`)**:
  - Upgraded inline calculator with `sqrt`, `abs`, `sin`, `cos`, `tan`, `log`, `ln`, `round`, `floor`, `ceil`, `pow`, `root`, `logn`, constants `pi`/`e`, radices `0x`/`0b`/`0o` with `hex`/`bin` preview, and auto-calc in `All` mode (never shadows plain workspace numbers `1..6`).
  - Added direct URL / `localhost` launch, `%ENV%`/`~` expansion with 1-level directory autocomplete (up to 20 items), `shell:*`, UTF-8 web search via `?`/`??`, and web search fallback when `All` mode has no matches (default Google `https://www.google.com/search?q={query}`).
  - Added 33 bilingual Windows Settings pages (`ms-settings:*`) under `$`, plus `Power: Restart`, `Power: Shutdown`, and `System: Empty Recycle Bin` (`SHEmptyRecycleBinW`) with 2-step `Enter` confirmation.
  - Extended `PaletteConfig` (`#[serde(default)]`) with `search_url`, `bookmarks`, single-pass `aliases`, and `custom_commands` (supporting `admin: true`).
  - Added secondary hotkeys: `Ctrl+Shift+Enter` (Run as Admin), `Ctrl+O` (Open file location), `Ctrl+C` (Copy value/path/URL/command), and `Delete`/`Ctrl+W` (Close selected window or delete clipboard entry).
  - Added DirectWrite `match_indices` highlighting (bold + accent, Vietnamese & surrogate-pair safe, grayscale AA preserved), lazy `18×18` app/file icons for visible rows (cleared in `close_popup()`), and atomic `palette_frecency.json` (`<=200` entries).
- **Apple Liquid Glass (WWDC 2025 / macOS Tahoe 26) & Scheduled Themes (`src/core/theme/`, `src/surface/capture.rs`, `src/surface/lens/`, `src/surface/effects/`)**: added `liquid-glass` preset with `glass_variant` (`regular` | `clear` | `tinted`), `glass_appearance` (`auto` | `light` | `dark`), hybrid backdrop capture with DRM guard, O(1) 3-pass box blur + SDF bevel refraction, adaptive surface tone guard, Bento Control Center, day/night `theme_schedule` on `TIMER_CLOCK`, and opt-in `software_render` (WARP) with auto-fallback.
- **4 New Direct2D Popups on Shared `FrostBarPopup` (12 total)**:
  - **Quick Settings (`Alt+,`)** with live config toggles.
  - **Quick Notes (`Alt+N`)** with interactive checklist, stats footer, live search/line jump, IMM32 Telex IME, and atomic `notes.md`.
  - **Workspace Overview (`Alt+Shift+Tab`)** with live search (IME support) and keyboard navigation.
  - **Clipboard History Picker (`Alt+Shift+V` / opt-in `Win+V`)** storing RAM-only text, color swatches (`#HEX`/`rgb()`), `CF_HDROP` file entries, and `PNG`/`CF_DIB` images (24/32-bit + `BI_BITFIELDS`, background PNG encoding, `50×30` thumbnails, 8-image / `16 MiB` unpinned cap, paste-back as both `CF_DIB` + `PNG`).
- **Smooth Shell & Taskbar Features (Waves 1–3)**:
  - `--try` safe preview mode (runs without hiding the Explorer taskbar), `bar_position: "top" | "bottom"`, and `pinned_apps` on the left bar.
  - Interactive **Bar App Icons** (cached Win32 `HICON`, audio-playing indicator, drag-to-workspace & reorder) and **Hover Live Preview** (`FrostBarHoverPreview` + non-layered `FrostBarThumb`, `bar_hover_preview` default `true`).
  - **2-column Window Switcher (`760×440`)** with live `DwmRegisterThumbnail`, IMM32 type-to-filter, `All`/`WS` scope, `Del`/`W` window close, bilingual footer hint, and opt-in `wm.workspace_alt_tab`.
  - Crash-recovery watchdog **`--guard <pid> [--taskbar]`** + **`--restore`** CLI.
  - **Mic & Camera Privacy Indicators** on the bar via `ConsentStore` (opening `ms-settings:privacy-*` on click) + IPC `privacy` query field.
- **Bar, Productivity & WM Power-Ups**:
  - Configurable `bar_modules` visibility toggles, opt-in Smart Bar Auto-hide (`bar_autohide`), **Pomodoro** & **Custom Info Pill** (`B036`), Cursor Color Eyedropper (`Alt+Shift+C` / `> color`).
  - **System popup 3 tabs** (`CPU & RAM` | `GPU` | `Storage` above live-filtered open windows), Calendar daily notes/event pins & keyboard nav, Wallpaper slideshow, Network speed & Battery ETA tooltips, and full keyboard navigation across popups (`F1–F55`).
  - Workspace Startup App Profiles (`wm.startup_apps`), Workspace Layout Snapshots (`save-layout`/`load-layout`), Window Opacity (`Alt+Shift+O`) & Always-on-Top (`Alt+Shift+I`), Floating Window Snap Presets, Cross-Monitor Swap/Move (`swap-monitors`/`move-workspace-to-monitor`), and opt-in Focus-Follows-Mouse & Alt+Drag Move/Resize.
  - **Liquid Glass Frost Tile** branding logo (`docs/assets/logo.{svg,png}`, `assets/frostbar.ico`) and pure-Rust COFF `.rsrc` PE icon embedder (`build.rs`).

### Changed & Performance
- Runtime optimizations: event-driven CoreAudio COM callbacks (`0 ms` idle), `bar::render_viz_only` partial repaint (`3.8×` lower CPU during playback), `FrostBarBorder` 4s lazy scratch eviction, row-major Liquid Glass blur/refract (`-55%` Wallpapers open time), DirectWrite text layout/measure cache, and fat LTO.
- Raised CI release binary size guard from `4 MiB` to `8 MiB` (`.github/workflows/ci.yml`).
- Replaced dashed previous-workspace border with a glowing rounded bottom indicator bar.
- Split oversized production modules and WM/UI test suites into smaller submodules and expanded the suite to `718` tests (with `1` ignored live benchmark).

### Fixed
- **Win32 focus, popup, clipboard & SendInput hardening**: restored previous foreground focus when actively closing all 12 popups, auto-pasted from `Palette @`, suppressed Win11 `CloseClipboard()` echo sequence jumps (`begin`/`finish_self_clipboard_write`), retried transient clipboard open failures (`3×5ms`), enforced `SW_SHOWNOACTIVATE` + `MA_NOACTIVATE` on `FrostBar`, killed `TIMER_POPUP_FOCUS_RECHECK` cleanly, and tagged injected `send_win_a`/`send_media_key` inputs with `FROSTBAR_INJECTED_TAG`.
- **Real UWP / packaged app icons**: extracted real PNG logos from `AppxManifest.xml` (tone-aware unplated assets, `CoreWindow` child lookup) and deferred `ApplicationFrameHost.exe` caching until `CoreWindow` attaches.
- **WCAG 2.1 AA, High Contrast & `cycle-015` UI/IME audit fixes**: unified `single_line_input_layout` and `set_ime_anchor` across 8 inputs, enforced AA contrast across themes including `liquid-glass` Light/Dark and Command Palette mode pills (`th.prominent_text`), fixed `bottom_luma` selection for bottom bars, hardened `HoverPreview` autohide & `raise_topmost`, added popup tooltips, rounded wallpaper thumbnails, and cleaned dead code.
- Eliminated Named Pipe IPC reconnect race at `--release` speed (`B038`) and exported per-window `has_notification`.
- Prevented Liquid Glass blue wallpaper backdrop bleed over dark windows and removed redundant Control Center hint footer.
- Coupled `clipboard_win_v` with `clipboard_history` in `Config::normalize()`, `sync_flags()`, and `patch_config_json()`.
- Fixed `0 Desk` Alt+Tab switcher first-frame filter bar flash and hid unusable type-to-filter box in Alt+Tab mode.
- Hardened `FrostBarHoverPreview` to hide immediately on `DIRTY_WM` and inside `rebuild_bars()` (display/DPI/resume/reload transitions).

## v0.9.0 — 2026-12-27

Power-user workflow & native Direct2D polish release (0 new Cargo crates, GNU release `~3.38 MiB`) adding local Named Pipe CLI/IPC, Window Marks, Named Scratchpads, Keybind Cheatsheet popup, non-focus-stealing Direct2D OSD pill, Command Palette quick actions & Window Inspector, Theme-synced borders, and remaining Win32 WM/UI audit hardening.

### Added
- **CLI & Local Named Pipe IPC (`src/services/ipc.rs`, `src/app/cli.rs`, `Cargo.toml`)**: added local-only Named Pipe server `\\.\pipe\frostbar-ipc` (`PIPE_REJECT_REMOTE_CLIENTS`, `64 KiB` request cap, `500ms` timeout) supporting `frostbar cmd <command> [--out <path>]` (reusing `WmCommand::parse()` plus `inspect`, `theme`, `volume`) and `frostbar query [--json] [--inspect] [--out <path>]` (read-only JSON snapshot excluding `art_bgra`), using 4 existing `windows 0.58` features with `0` new crates.
- **Window Inspector (`src/wm/win32/window_query.rs`, `src/core/palette.rs`, `src/ui/popups/lifecycle.rs`)**: added `> inspect` in Command Palette (caching the last managed focused window handle before `FrostBarPopup` opens) showing process, class, title, geometry, and matched rule, with `Enter` copying a ready-to-paste `wm.rules` JSON snippet.
- **Command Palette Quick Actions & `@clipboard` Pin/Delete/Snippets (`src/core/{config,palette,state/mod}.rs`, `src/ui/popups/palette.rs`, `src/app/popup_proc.rs`)**: added `palette.snippets`, `> audio`, `> power` (Power Plans + Lock/Sleep only), `> config`, `> clipboard clear [all]`, `@` ordering (`PIN → SNIP → CLIP`), pinned clipboard entries (`Ctrl+B`, `Delete`, inline icons, `25` unpinned / `50` hard cap).
- **Border Auto-Sync with Theme / Wallpaper (`src/core/config.rs`, `src/ui/borders.rs`, `src/services/actions/mod.rs`)**: added opt-in `borders.auto_sync_theme` (default `false`) resolving border gradient colors from the active `ThemePalette` and repainting immediately on theme or wallpaper changes.
- **Window Marks (`src/wm/tree/`, `src/wm/hotkeys/`, `src/wm/session.rs`)**: added i3/Sway-style `a–z` window marks via 2-step hotkeys (`Alt+Shift+'` to set, `Alt+'` to jump) and direct CLI/WM commands (`mark-set <a-z>`, `mark-jump <a-z>`, `mark-clear <a-z>`), auto-exiting `0 Desk`, auto-pruning dead HWNDs, and persisting in `session.json`.
- **Named Scratchpads (`src/core/config.rs`, `src/wm/tree/`, `src/wm/win32/`, `src/wm/session.rs`)**: added `wm.scratchpads.<name>` (`command`, `process`, `class`, `title`, `width`, `height`) and `scratchpad-toggle <name>` supporting both config-driven auto-spawn (`8s` claim TTL) and ad-hoc assignment, integrated with `SWP_HIDEWINDOW` + recovery ledger and persisted in `session.json`.
- **Keybind Cheatsheet Popup (`src/ui/popups/cheatsheet.rs`, `src/wm/hotkeys/keymap.rs`)**: added `PopupKind::Cheatsheet` (`Alt+/`) rendering a 2-column bilingual Direct2D reference sheet reflecting live `wm.keybindings` overrides, custom bindings, and unbound combos inside the shared `FrostBarPopup` window.
- **Native Direct2D OSD Pill (`src/ui/osd.rs`, `src/core/config.rs`, `src/services/audio.rs`)**: added `FrostBarOsd` (`WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW`) floating pill for Volume, Mute, Brightness, and Media actions with configurable `osd.{enabled, position, duration_ms}`, non-focus-stealing display, `<=100ms` audio polling fast-path, and immediate surface release on hide.

### Fixed
- **Win32 WM & UI audit hardening (`src/wm/win32/ledger.rs`, `src/wm/rules.rs`, `src/wm/win32/{helpers,events,commands}.rs`, `src/services/{taskbar,systray}.rs`)**:
  - Verified hidden-window ledger entries with `{hwnd, pid, creation_time}` via `GetProcessTimes` (backward-compatible with `v0.8.0` ledgers).
  - Hardened Unicode case-insensitive rule matching, expanded IME ignore lists (`WM-15`), multilingual PiP detection (`WM-19`), and VI/EN `ApplicationFrameHost` handling (`WM-20`).
  - Distinguished owned app dialogs (`#32770`/caption `>= 120×80`, `WM-16`) from shadows/tooltips, cleared `empty_ws_guard_until` on real user click/hover (`WM-04`), added background window insertion without pulling focus out of `0 Desk` (`WM-05`), retried empty monitor enumeration on display/resume (`WM-14`), synced secondary Explorer taskbars when disabling autohide (`UI-08`), and added `owner_pid` validation + `2s` dead-tray pruning (`UI-09`).

### Changed
- Expanded automated test suite to **458 passing tests** (including live Windows Named Pipe IPC roundtrips and Direct2D offscreen `96/120 DPI` rendering tests for Cheatsheet `en`/`vi` and all 7 OSD variants).
- Updated `presets/config.example.json`, `README.md`, and `README.vi.md` for `v0.9.0`.

## v0.8.0 — 2026-12-26

Major desktop shell upgrade adding Linux-inspired WM & UI features (0 new Cargo crates), flexible edge-push resize & merge controls, full IMM32 IME composition support, comprehensive Win32 WM/UI stability hardening, and a clean 6-domain source layout.

### Added
- **Theme Presets & Wallpaper Auto-Color (`src/core/theme.rs`, `src/services/wallpapers.rs`, `src/ui/`)**: added hot-reloadable `theme` (`"frost"`, `"catppuccin"`, `"nord"`, `"gruvbox"`, `"wallpaper"`) with pywal-style wallpaper accent extraction using the existing `image 0.25` crate and Command Palette `> theme ...` commands (preserving user `borders.active_colors`).
- **Command Palette Power-Ups (`src/core/{palette,calc,apps}.rs`, `src/app/ipc_proc.rs`)**: added Start Menu `.lnk` app launching (`ShellExecuteW`), inline math evaluator (`=2+2`, Enter to copy), RAM-only clipboard history (`@`, 25 entries ≤ 4 KB via `AddClipboardFormatListener` / `WM_CLIPBOARDUPDATE`), and English alias matching in Vietnamese mode.
- **Per-App Volume Mixer (`src/services/audio.rs`, `src/ui/popups/control/mixer.rs`)**: enumerated per-application audio sessions via `IAudioSessionManager2` + `ISimpleAudioVolume` with volume sliders and mute toggles under a `[Controls | Mixer]` tabbed Control Center (excluding `frostbar` itself).
- **Caffeine / Idle Inhibitor (`src/services/actions/`, `src/ui/popups/control/tiles.rs`, `src/ui/bar/right.rs`)**: added display/system sleep inhibition via `SetThreadExecutionState`, split `[Bluetooth | Caffeine]` Control Center row, and dynamic right-island status icon.
- **Sticky / Pinned Windows (`src/wm/tree/`, `src/wm/rules.rs`, `src/wm/hotkeys/`)**: added `toggle-sticky` (`Alt+Shift+Y`), declarative rule `sticky: true`, and Command Palette entry so floating windows follow across workspaces while hiding cleanly on `0 Desk`.
- **Smart Gaps & Smart Borders (`src/wm/tree/layout.rs`, `src/wm/win32/layout_apply.rs`)**: added opt-in `wm.smart_gaps` and `wm.smart_borders` for solo / Monocle workspaces (preserving `outer_top` bar clearance and floating window borders).
- **Dynamic Workspace App Icons (`src/ui/bar/left.rs`, `src/core/config.rs`)**: added opt-in `workspace_app_icons` showing Nerd Font process icons inside workspace pills.
- **Flexible Layout Resize & Merge (`src/wm/tree/`, `src/wm/hotkeys/`, `docs/LAYOUT_GUIDE.md`)**: added 4-mode `resize_edge` (`BSP` / `Grid` / `MasterStack` / `Floating`) with `wm.resize_step`, Scheme A hotkeys (`Ctrl+Alt+Arrows`, multi-speed `Alt+R`, one-shot `Alt+G` Merge mode), `MergeDirection` / `promote_to_edge`, and target-workspace insertion at `last_focused`.
- **Full IMM32 IME Composition Support (`src/ui/ime.rs`, `src/app/popup_proc.rs`, `src/ui/popups/{palette,wallpapers}`)**: dynamically loads `imm32.dll` (`OnceLock`, keeping GNU builds self-contained) to display and filter live IME composition strings (such as Windows Vietnamese Telex) with a cyan underline in Command Palette and Wallpaper search without dropping characters or resetting selection on verbatim commit.

### Fixed
- **Win32 WM & UI stability audit (`docs/WIN32_BUG_AUDIT.md`, `src/wm/win32/`, `src/ui/`, `src/app/`)**:
  - Synchronized hide/show of owned companion and shadow windows (`WindowShadow`, `WM-01`) and hardened owned dialog activation (`WM-03`).
  - Tagged hidden-window ledger entries with `{hwnd, pid}` (`WM-08`, backward-compatible with `Vec<isize>`), recovered leftover ledgers at startup before initial scan, forwarded `WM_CLOSE` from `FrostBar`/`FrostBarBorder` to `FrostBarIpc`, and waited cleanly for WM shutdown while avoiding duplicate `SHAppBarMessage` calls.
  - Scaled `invisible_frame_insets()` clamp by window DPI (`WM-12`) and automatically moved windows dragged across monitors to the drop monitor's active workspace (`WM-13`).
  - Kept `FrostBarBorder` strictly in the non-topmost band and below disabled/modal owners (`UI-02`), filtered invisible/cloaked targets (`UI-01`), hid stale tooltips (`UI-03`), released slider capture on close (`UI-04`), guarded popup `WA_INACTIVE` dismissal with own-process PID check + `250ms` focus recheck timer (`UI-05`), handled `TaskbarCreated` (`UI-07`), and hardened popup activation via `focus_window_reliable` + `SetFocus`.
  - Fixed right-island width clipping when Caffeine icon is active and preserved current workspace when focusing sticky windows.

### Changed
- **Codebase & test reorganization**: organized `src/` into 6 domain folders (`app`, `core`, `services`, `surface`, `ui`, `wm`), renamed legacy `Glaze*` symbols to `Wm*`, consolidated integration tests into 4 domain test crates (`tests/{core,services,ui,wm}.rs`, **442 passing tests**), and added `[profile.dev] debug = "line-tables-only"`.
- Updated `presets/config.example.json`, `README.md`, and `README.vi.md` for `v0.8.0`.

## v0.7.0 — 2026-12-25

Architecture modularization, Per-Monitor DPI hardening, and new workspace navigation/customization features.

### Added
- **Jump to urgent workspace (`src/wm/mod.rs`, `src/wm/tree/workspace.rs`, `src/wm/hotkeys.rs`, `src/palette.rs`)**: added `focus --urgent-workspace` (`Alt+Shift+U` default hotkey and bilingual Command Palette entry) that jumps to the lowest-numbered unfocused workspace with an unread notification dot, exiting `0 Desk` across all monitors if active.
- **Configured & inline workspace renaming (`src/config.rs`, `src/wm/tree/`, `src/palette.rs`, `src/ui/popup_lifecycle.rs`)**: added hot-reloadable `wm.workspace_names` map, `rename-workspace <label>` / `rename-workspace --clear` commands (24-char cap, rejecting `0 Desk`), and inline Command Palette `> rename <label>` + `Clear Workspace Name`.
- **Opt-in `wm.follow_on_move` & `show_workspace_window_count` (`src/config.rs`, `src/wm/mod.rs`, `src/wm/win32/events_cmds.rs`, `src/ui/bar/left.rs`)**: added `wm.follow_on_move` (default `true`) plus `--no-follow` flag on `move --workspace <name>`, and `show_workspace_window_count` (default `false`) to show per-workspace window counts on the bar.
- **v0.7.0 regression tests (`tests/f19_v07_features.rs`, `src/ui/mod.rs`)**: added integration coverage for urgent jump, workspace renaming, `follow_on_move`, multi-DPI popup/tooltip clamping, and a `125%` (`120.0` DPI) Direct2D offscreen bar test.

### Fixed
- **Per-Monitor DPI hardening (`src/main.rs`, `src/ui/popup_lifecycle.rs`, `src/surface/tooltip.rs`)**: synced WM layout via `WmCommand::DisplayChanged` on bar `WM_DPICHANGED`, clamped all 7 popups within signed monitor bounds across 125%–200% DPI and negative coordinates, re-rendered `TooltipWindow` on DPI change, and clamped tooltip placement inside monitor bounds (`clamp_tooltip_pos`).

### Changed
- **Modularized large source files**: split `src/surface.rs` into `src/surface/{mod,font,tooltip}.rs`, extracted `src/ui/{types,actions,popup_lifecycle}.rs` from `src/ui/mod.rs`, and split `src/wm/tree/{navigation,window_ops}.rs` from `src/wm/tree/mod.rs` with zero behavior change.
- Updated `presets/config.example.json` to document `show_workspace_window_count`, `wm.follow_on_move`, `wm.workspace_names`, and `alt+shift+u`.

## v0.6.1 — 2026-12-24

Patch release hardening `0 Desk` workspace behavior and refreshing documentation with `v0.6.0` screenshots.

### Fixed
- **`0 Desk` empty-workspace guard (`src/wm/tree/workspace.rs`, `src/wm/tree/mod.rs`, `src/wm/win32/events_cmds.rs`)**: keeps workspace `0` / `0-*` permanently empty (rejecting `move_window_to_workspace` and `workspace_override` targeting desk), auto-exits `0 Desk` across all monitors when a new window opens or an existing window is focused (`any_monitor_on_desk()`, `exit_desktop_all()`), while preserving `toggle_scratchpad()`. Added unit test coverage (`tests/f11_wm_tree.rs`, `tests/f11_wm_tree_deep.rs`).

### Documentation
- Updated `README.md` and `README.vi.md` for `v0.6.0` features, updated binary size notes, and added clean Direct2D screenshots for `Media` and `0 Desk` Switcher popups (`docs/assets/popup-media.png`, `docs/assets/popup-switcher.png`).

## v0.6.0 — 2026-12-24

UX and media control release adding workspace notification dots, a cross-workspace `0 Desk` Alt+Tab switcher, full SMTC media controls with a dedicated `Media` popup, and expanded automated test coverage.

### Added
- **Workspace notifications (`src/wm/tree/workspace.rs`, `src/wm/win32/`, `src/ui/bar/left.rs`)**: tracks per-workspace `has_notification` triggered by `HSHELL_FLASH` and unread title badges (`(N)` / `[N]`), cleared automatically when focused. The dot indicator now marks unfocused workspaces with unread notifications instead of the previous workspace.
- **`0 Desk` cross-workspace Alt+Tab switcher (`src/wm/hotkeys.rs`, `src/ui/popup_switcher.rs`)**: tracks MRU window order and `on_desk` state, intercepting `Alt+Tab` while on `0 Desk` to display `PopupKind::Switcher` while keeping native Windows `Alt+Tab` untouched on regular workspaces.
- **Full SMTC media backend (`Cargo.toml`, `src/media.rs`)**: enables `Media` and `Storage_Streams` WinRT features to read album artwork (scaled within `96x96`), timeline position/duration, shuffle/repeat state, and multi-session sources, with `seek_ms`, `toggle_shuffle`, `cycle_repeat`, and `select_session` commands.
- **Media bar marquee & `PopupKind::Media` (`src/ui/bar/center.rs`, `src/ui/popup_media.rs`, `src/ui/mod.rs`)**: shows scrolling `Artist – Title` (animated only while playing and overflowing), a `2px` progress bar, and opens a dedicated Media popup featuring album art, seek bar, playback/shuffle/repeat controls, and source switcher. Releases `media_art_bmp` when closing the popup.
- **Expanded test suite (`tests/`)**: adds deep unit, Direct2D offscreen smoke, rules/session/win32, layouts/scratchpad, UX corner-case (`tests/f18_ux_upgrades.rs`), and expanded WM state-machine fuzz tests.

### Changed
- Strengthened the previous-workspace dashed border (`WS_PREV_BORDER` alpha `0.60 → 0.85`, stroke width `1.0 → 1.5`).

### Fixed
- Guarded focused-workspace notification suppression, switcher debounce, and marquee reset (`aa0556e`).
- Guarded zero-capacity `LruCache` and scratchpad workspace moves (`5520d64`).

## v0.5.0 — 2026-12-23

Window-manager workflow release adding workspace session persistence, declarative window rules, a scratchpad, per-workspace layout modes, and master-stack operations.

### Added
- **Atomic WM session persistence (`src/wm/session.rs`)**: saves each workspace's `layout_mode`/`display_name`, managed windows (workspace + floating state), and scratchpad membership to `%LOCALAPPDATA%\frostbar\session.json` (fallback `%USERPROFILE%\.config\frostbar\session.json`) on `Shutdown`/`wm-exit` via temp-write + rename, and restores them on startup only for windows that are still open and managed. Missing, corrupt, or version-mismatched files are ignored safely.
- **Declarative window rules (`wm.rules`)**: ordered first-match user rules (matched before built-in/legacy ignore/floating lists) for tiling/floating/ignore actions, target workspace, centering, size, fullscreen, and border overrides.
- **Hidden scratchpad**: `Alt+Minus` toggles the scratchpad centered on the focused monitor; `Alt+Shift+Minus` moves the focused window into it (`toggle-scratchpad` / `move-to-scratchpad`).
- **Per-workspace layout modes**: `Bsp`, `MasterStack` (master pane + vertical stack with configurable `master_ratio`), and `Monocle` (active window only, with `[n/total]` indicator); `Alt+Shift+G` cycles layouts (`cycle-layout` / `set-layout`).
- **Master-stack commands**: `Alt+Shift+M` swaps the focused window with the master (`swap-master`); `Alt+Shift+B` rebalances the BSP tree (`balance-tree`).
- **Command Palette entries (`src/palette.rs`)**: exposed `toggle-scratchpad`, `move-to-scratchpad`, `cycle-layout`, `swap-master`, and `balance-tree` in both English and Vietnamese.

### Changed
- `presets/config.example.json` now documents `"rules": []` and the v0.5.0 default keybindings (`Alt+Minus`, `Alt+Shift+Minus`, `Alt+Shift+G`, `Alt+Shift+M`, `Alt+Shift+B`) without overriding `Alt+Space`, `Alt+P`, `Alt+Shift+P`, or `Alt+Shift+R`.
- Session restore is skipped when the session file is missing, unreadable, corrupt JSON, or has a different `session.json` `version`.

## v0.3.1 — 2026-12-21

Stability patch release for built-in WM focus handling and clamped minimum-size tiling.

### Fixed
- **Empty-workspace focus-steal guard (`src/wm/win32.rs`, `tests/f11_wm_tree.rs`)**: prevented Windows from shifting focus back to another monitor or workspace when switching to an empty workspace, closing/hiding/minimizing the last window, or dismissing overlays (such as PowerToys Command Palette `Win+Alt+Space`).
- **Clamped `WM_GETMINMAXINFO` verification & self-heal (`src/wm/win32.rs`)**: increased `query_min_track_size` timeout (`25ms → 50ms`) and ignored `ptMinTrackSize <= (0, 0)`, added `detect_clamped_min_size`, post-placement `extended_frame_rect` verification (up to 3 passes, clearing unaccepted `last_placed_rects`), and 2-second self-heal checks in `prune_dead_windows()` so windows whose minimum width clamps late (e.g., `Arke` launched via "Show in File Explorer") never remain overlapping siblings.

## v0.3.0 — 2026-12-21

Streamlined pure All-in-One release removing the legacy GlazeWM fallback, adding customizable keybindings, live `config.json` hot-reload, Sleep/Wake recovery, and CI tests.

### Breaking / Removed
- **Removed legacy GlazeWM fallback (`B013`)**: deleted `src/glazewm.rs`, `presets/glazewm/config.yaml`, `tungstenite 0.24`, `WmMode`, `glazewm_port`, `is_glazewm_running()`, and `-ApplyGlazeConfig`. Legacy `config.json` files containing `"wm_mode"` or `"glazewm_port"` are still parsed and safely ignored. Release binary shrinks to **`~1.78 MiB`**.
- **Script cleanup**: removed GlazeWM / `tacky-borders` startup/shutdown branches from `scripts/{install,switch-mode,uninstall}.ps1` and unused `Resolve-FirstPath` helper.

### Added
- **Customizable keybindings (`B014`)**: added `wm.keybindings` map in `config.json` to override any combo using `WmCommand::parse` strings (including `toggle-desktop`, `open-wallpapers`, and `terminal`) or unbind defaults with `""`. Uses non-blocking `try_read()` in `WH_KEYBOARD_LL` and keeps fixed safety branches for `paused` and `resize` mode.
- **Full `config.json` hot-reload (`B012`)**: 2-second `mtime` polling (on `TIMER_CLOCK`, no extra crate) plus `Alt+Shift+R` (`WM_RELOAD_CONFIG`) dynamically reload bar geometry, font (`D2DContext::reload_font`), language, Explorer taskbar guard, wallpaper directory, borders, WM layout, and keybindings. Malformed/empty JSON keeps the previous config active (`Config::try_load()`) with an error toast; changing `visualizer_enabled` prompts for restart.

### Fixed
- **Sleep/Wake recovery**: handled `WM_POWERBROADCAST` / `PBT_APMRESUMEAUTOMATIC` to rebuild bars, dispatch `WmCommand::SystemResumed`, and reinstall the `WH_KEYBOARD_LL` hook via `WM_HOTKEY_REINSTALL`.
- **Minimum-size layout balancing (`B015`, commit `3eddd4e`)**: respected `WM_GETMINMAXINFO` (`ptMinTrackSize`) minus frame insets with `1/n` balancing, water-filling `allocate_1d`, 2-row reflow, and temp-float fallback to prevent overlapping windows.

### CI
- Enabled `cargo test` (`70` automated tests) in `.github/workflows/ci.yml`.

## v0.2.1 — 2026-12-21

Stability and correctness patch release for the built-in BSP tiling WM, global hotkeys, and Direct2D border sync.

### Fixed
- **BSP sibling preservation on removal (`src/wm/tree.rs`)**: fixed `BspNode::remove` discarding surviving sibling subtrees at depth ≥ 2 when un-tiling (`Alt+Shift+Space`), closing a window, or moving a window to another workspace.
- **Directional focus from floating windows (`src/wm/win32.rs`)**: allowed `Alt+H/J/K/L` from floating windows into tiling trees and added `focus_window_reliable` fallback (`AttachThreadInput` + `BringWindowToTop` + `SetForegroundWindow`) to overcome Windows foreground-lock desync.
- **`Win+D` frozen border overlay (`src/state.rs`, `src/main.rs`)**: coalesced posted `WM_APP_DIRTY` notifications via lock-free `pending_dirty: AtomicUsize` so continuous visualizer updates no longer starve or drop `DIRTY_BORDERS`, and prioritized `sync_borders()` ahead of bar repaints.
- **Built-in WM audit fixes (`src/wm/hotkeys.rs`, `src/wm/tree.rs`, `src/wm/win32.rs`)**:
  - Added `RWin+D` support (`mods.any_win()`).
  - Focused `GetShellWindow()` fallback when hiding the foreground window onto an empty workspace.
  - Added `force_zorder` updates on `publish_borders()` and pruned hidden/cloaked ghost windows in `prune_dead_windows()`.
  - Collapsed space and shifted focus cleanly on `Alt+M` minimize (`BspNode::layout_filtered`).
  - Unmarked externally reactivated visible windows in `EVENT_SYSTEM_FOREGROUND`.
  - Preserved `floating_order` membership, recentered floating windows across monitors (`recenter_floating_to_monitor()`), ignored `toggle_fullscreen` when minimized, cleared `last_placed_rects` on `SW_RESTORE`, and added 2-pass UIPI removal retry.

### Changed
- Kept only core source, scripts, presets, assets, and public documentation tracked on GitHub.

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
