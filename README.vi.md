<p align="center">
  <img src="./docs/assets/logo.png" width="128" height="128" alt="Logo frostbar" />
</p>

<h1 align="center">frostbar</h1>

<p align="center">
  Desktop shell <strong>all-in-one viết bằng Rust thuần</strong> (thanh trạng thái + 12 popup + OSD Direct2D + tiling WM BSP/MasterStack/Grid/Monocle nội bộ + viền cửa sổ Direct2D + CLI IPC cục bộ) cho <strong>Windows 10/11</strong>.
</p>

<p align="center">
  <a href="./README.md">English</a> | <strong>Tiếng Việt</strong>
</p>

Vẽ trực tiếp bằng **Win32 + Direct2D / DirectWrite** — không Electron, không WebView2, không Node.js bridge, không spawn PowerShell định kỳ, và **không cần cài riêng GlazeWM hay `tacky-borders`**.

## Vì sao chọn frostbar v0.10.0?

Đo thực tế trên Windows 10 Pro 22H2 (2 màn hình, 8 GB RAM; số liệu nền đo ở v0.3.0):

| Thành phần | Bộ WebView2 + WM/viền rời | `frostbar` v0.1 + GlazeWM + `tacky-borders` | **frostbar All-in-One (mốc v0.3.0)** |
|---|---:|---:|---:|
| Bar + 4 popup + systray | ~829 MB Private (14 tiến trình) | ~18.8 MB (1 tiến trình) | **Tích hợp sẵn** |
| Bridge + taskbar guard + sóng nhạc | ~58 MB (3 tiến trình) | Tích hợp sẵn | **Tích hợp sẵn** |
| Tiling WM (`GlazeWM`) | ~5.4 MB (1 tiến trình) | ~5.4 MB (1 tiến trình) | **Tích hợp sẵn (BSP)** |
| Viền cửa sổ (`tacky-borders`) | ~12.8 MB (1 tiến trình) | ~12.8 MB (1 tiến trình) | **Tích hợp sẵn (Direct2D)** |
| **Tổng** | **~905 MB (19 tiến trình)** | **~37.0 MB (3 tiến trình)** | **~24.1 MB (1 tiến trình)** |

## Giao diện

### Desktop All-in-One (Chia ô BSP + Viền gradient Frost Midnight)

![Desktop All-in-One frostbar](./docs/assets/hero-desktop.png)

### Thanh trạng thái (Workspace, badge `resize`, nút hướng chia, sóng nhạc, tray, thông số)

![Thanh bar frostbar](./docs/assets/bar.png)

### Popup dùng chung 1 cửa sổ (tự xả RAM ngay khi đóng)

| Lịch | Control Center |
| :---: | :---: |
| ![Popup Lịch](./docs/assets/popup-calendar.png) | ![Popup Control Center](./docs/assets/popup-control.png) |

| Hệ thống & Cửa sổ mở | Kho hình nền |
| :---: | :---: |
| ![Popup Hệ thống và Cửa sổ](./docs/assets/popup-system.png) | ![Popup Hình nền](./docs/assets/popup-wallpapers.png) |

| Media Controls (SMTC) | Bộ chuyển cửa sổ `0 Desk` (`Alt+Tab`) |
| :---: | :---: |
| ![Popup Media](./docs/assets/popup-media.png) | ![Popup chuyển cửa sổ](./docs/assets/popup-switcher.png) |

| Command Palette (`Alt+Space`) | Mixer âm lượng từng ứng dụng |
| :---: | :---: |
| ![Popup Command Palette](./docs/assets/popup-palette.png) | ![Popup Mixer từng ứng dụng](./docs/assets/popup-mixer.png) |

## Tính năng chính

- **Tiling WM tích hợp sẵn**: cây chia BSP với gap theo DPI, cân bằng water-filling tôn trọng `WM_GETMINMAXINFO`, **4 layout theo từng workspace (`Bsp` / `MasterStack` / `Grid` / `Monocle`)**, **chỉnh cỡ cạnh 4 chế độ (`Ctrl+Alt+Mũi tên`, `Alt+R` đa tốc độ) & chế độ nhập nhánh (`Alt+G`)**, `SwapMaster` / `BalanceTree`, **Smart Gaps & Smart Borders (`wm.smart_gaps`, `wm.smart_borders`)**, **cửa sổ ghim xuyên workspace (`Alt+Shift+Y`, rule `sticky: true`)**, **đánh dấu cửa sổ Window Marks (`Alt+Shift+'` / `Alt+'`, `a–z`)**, **Named Scratchpads (`wm.scratchpads`, `scratchpad-toggle <name>`) + scratchpad mặc định (`Alt+Minus`)**, **kéo cửa sổ sang màn hình khác tự chuyển workspace đích**, workspace `1..6` + `0 Desk`, **cửa sổ mới luôn mở trên workspace đang focus** (trừ khi `wm.rules` ghi đè), **chấm báo thông báo workspace** (`HSHELL_FLASH` và badge chưa đọc `(N)`/`[N]`) + viền nét đứt workspace trước đậm hơn, **nhảy nhanh tới workspace có thông báo (`Alt+Shift+U`)**, **đổi tên workspace trong config & Command Palette (`wm.workspace_names`, `> rename`)**, tùy chọn **`wm.follow_on_move` / `show_workspace_window_count` / `workspace_app_icons` (icon Nerd Font)**, **bộ chuyển cửa sổ `Alt+Tab` có preview DWM** (xuyên workspace khi ở `0 Desk`; bật `wm.workspace_alt_tab` lọc theo workspace đang focus gồm cả minimized & sticky, bỏ qua nếu `<= 1` cửa sổ), **ghim workspace vào từng màn hình (`wm.workspace_monitors`)**, **tùy biến phím tắt (`wm.keybindings`)**, **rule cửa sổ khai báo (`wm.rules`)**, floating/fullscreen/minimize, tự phục hồi sau Sleep/Wake, lọc IME/PiP/UWP/hộp thoại phụ an toàn, ẩn/hiện đồng bộ bóng đổ & cửa sổ phụ (`WindowShadow`), ẩn/hiện workspace an toàn kèm file cứu hộ xác thực PID + `creation_time` + tự hồi phục khi khởi động + panic hook + `--restore-windows`, và **lưu/khôi phục phiên làm việc nguyên tử (`%LOCALAPPDATA%\frostbar\session.json`)**.
- **Viền cửa sổ Direct2D tích hợp sẵn**: overlay `FrostBarBorder` non-topmost click-through với viền chuyển màu Frost Midnight cho cửa sổ đang chọn, tùy chọn **`borders.auto_sync_theme`** đồng bộ màu viền theo Theme / Hình nền, viền mờ cho cửa sổ nền, tự nhận bo góc Win10 (`0px`) / Win11 (`8px`), giữ đúng Z-order dưới hộp thoại modal, tự ẩn khi fullscreen & Smart Borders, tối đa 12 overlay và xả DIB ngay khi ẩn.
- **Thanh bar 3 đảo nổi trên nhiều màn hình**: **Per-Monitor DPI v2**, `bar_position: "top" | "bottom"`, tự ẩn thông minh (`bar_autohide` kèm `bar_autohide_mode: "always" | "dodge"`), tùy chọn `bar_modules` (gồm opt-in `gpu` & `bluetooth_battery`), `bar_middle_click: "close" | "new_window"`, `pinned_apps`, **icon ứng dụng tương tác trên bar** (Win32 `HICON` + icon PNG thật từ UWP `AppxManifest.xml`, báo đang phát âm thanh, kéo thả workspace & sắp xếp, **Hover Live Preview** qua `DwmRegisterThumbnail`), **chỉ báo Mic/Camera đang dùng** (`ConsentStore`, nhấn trái icon Mic tắt/bật micro, chuột phải mở Quyền riêng tư), tùy chọn Pomodoro & Custom Info Pill, tọa độ âm, căn giữa dọc động (`bar_height` `24–48`), z-order thường để app fullscreen tự đè lên, hỗ trợ **Theme Presets (`frost` / `catppuccin` / `nord` / `gruvbox` / `liquid-glass` Apple Tahoe 26 / `wallpaper`)** kèm `glass_variant`, `glass_appearance`, `theme_schedule` (`"hours" | "windows"`) và `context_rules` (`battery_calm`, `pause_on_fullscreen`).
- **System Tray gốc của Windows** (`systray-util`): bung ngang, cuộn chuột ngang, tooltip, click trái/giữa/phải và tự dọn icon chết.
- **Sóng nhạc WASAPI loopback**: FFT radix-2 256 điểm thuần Rust, 8 cột (Float32 / PCM 16/24/32-bit + chặn `NaN`), vẽ cục bộ `render_viz_only`, tự ngủ khi im lặng, tự phục hồi khi đổi thiết bị phát.
- **Thông số hệ thống & SMTC Media đầy đủ**: CPU, RAM (lịch sử 60s), **giám sát GPU** (PerfLib V2 / DXGI / `D3DKMT*`), **pin thiết bị Bluetooth** (`cfgmgr32.dll`), Pin (báo sạc & ETA tooltip), Wi-Fi SSID/tín hiệu hoặc Ethernet/VPN kèm tốc độ mạng tooltip, chữ chạy `Artist – Title` trên thanh bar (chỉ cuộn khi đang phát và tràn chữ) kèm thanh tiến trình `2px`, ảnh bìa album, tua/shuffle/repeat và chọn phiên phát lưu bền `media_preferred_app` (có fallback `VK_MEDIA_*`).
- **12 popup Direct2D + OSD Pill Direct2D** (popup dùng chung 1 cửa sổ, xả RAM ngay khi đóng): **Lịch** (ghi chú ngày/ghim & điều hướng phím), **Control Center** (2 tab `[Điều khiển | Mixer]` có **âm lượng từng ứng dụng qua `IAudioSessionManager2`**, **dải pin Bluetooth**, **Caffeine chống ngủ màn hình**, DND, Dark/Light, Chụp MH, Thông báo, Bluetooth WinRT, độ sáng WMI, **đổi thật Loa/Mic mặc định qua `IPolicyConfig`**, Power Plan, 4 nút nguồn xác nhận 2 lần bấm), **Hệ thống** (3 tab `CPU & RAM` | `GPU` | `Dung lượng` cố định phía trên danh sách cửa sổ có lọc), **Hình nền** (điều hướng lưới phím, tìm kiếm hỗ trợ **IMM32 IME / tiếng Việt Telex** live & dán `Ctrl+V`, cache JPEG `256×144`, tối đa 36 ảnh trong RAM, tự chuyển `.webp → .png`), **Media** (ảnh bìa, thanh seek, phím tắt, điều khiển phát/shuffle/repeat, chuyển nguồn SMTC), **Command Palette (`Alt+Space`)** (tìm nhanh cửa sổ/lệnh/workspace có tô sáng ký tự khớp DirectWrite, icon app/file thật `18×18` & frecency tự học, **mở ứng dụng Start Menu `.lnk`**, **máy tính khoa học tự động & `=`** kèm `hex`/`bin`, **mở URL/đường dẫn/`%ENV%` gợi ý thư mục & `?` tìm web fallback**, **`$` 33 trang Windows Settings**, **`> inspect` soi cửa sổ & chép JSON `wm.rules`**, **`> audio` / `> diagnostics` / `> power` (Restart/Shutdown xác nhận 2 nhịp) / `> recycle bin` / `> config` / `> theme` / `> color`**, **bookmarks/aliases/custom commands tùy biến**, phím tắt phụ `Ctrl+Shift+Enter`/`Ctrl+O`/`Ctrl+C`/`Del`/`Ctrl+W`, **lịch sử clipboard RAM `@` hỗ trợ ghim `Ctrl+B` / xóa & `palette.snippets`**, hỗ trợ gõ **tiếng Việt Telex IME** trực tiếp), **Bộ chuyển cửa sổ 2 cột (`Alt+Tab` xuyên workspace ở `0 Desk`, opt-in theo workspace đang focus trên workspace thường)** có preview DWM live, nút `×` hover & `Del`/`W` đóng, **Bảng phím tắt Cheatsheet (`Alt+/`)** có lọc live theo `wm.keybindings`, **Cài đặt nhanh (`Alt+,`)**, **Ghi chú nhanh (`Alt+N`, checklist + tìm kiếm + `notes.md` nguyên tử)**, **Tổng quan Workspace (`Alt+Shift+Tab`)**, và **Lịch sử Clipboard (`Alt+Shift+V` / opt-in `Win+V`, văn bản + màu `#HEX`/`rgb()` + tệp `CF_HDROP` + ảnh `PNG`/`CF_DIB` trong RAM)**, kèm **OSD Pill Direct2D (`FrostBarOsd`)** cho Âm lượng / Tắt tiếng / Tắt mic / Độ sáng / Media không cướp focus.
- **CLI/IPC Named Pipe cục bộ, Watchdog cứu hộ, Song ngữ, Hot-Reload & Ẩn Taskbar thông minh**: `frostbar cmd` & `frostbar query --json [--inspect]` qua Named Pipe cục bộ (`\\.\pipe\frostbar-ipc`, gồm `audio-toggle-mic-mute`, `diagnostics`, `gpus`, `bluetooth_devices`, `audio.mic_muted`), watchdog `--guard`/`--restore`, chế độ thử `--try`, tiếng Anh (mặc định) và tiếng Việt, tự tải lại `config.json` mỗi 2 giây (cùng `Alt+Shift+R`) bảo vệ khi JSON lỗi, tự phục hồi sau `TaskbarCreated`, tự dò Nerd Font, 1 file thực thi GNU **`~4.07 MiB`** (ngân sách CI `< 8 MiB`, không phụ thuộc runtime ngoài).

## Phím tắt mặc định

[Hướng dẫn chia ô cửa sổ (tiling, chuyển workspace, nhập nhánh và chỉnh cỡ)](./docs/LAYOUT_GUIDE.md)

| Phím tắt | Chức năng |
|---|---|
| `Alt + 1..6` | Chuyển workspace (`Alt+A`/`S`/`D`: trước / sau / gần nhất) |
| `Alt + Shift + 1..6` | Đẩy cửa sổ sang workspace khác (tự bay chéo màn hình) |
| `Alt + H / J / K / L` *(hoặc mũi tên)* | Đổi focus trái / dưới / trên / phải |
| `Alt + Shift + H / J / K / L` *(hoặc mũi tên)* | Hoán đổi vị trí cửa sổ |
| `Ctrl + Alt + H / J / K / L` *(hoặc mũi tên)* | Đẩy cạnh chỉnh cỡ (`±wm.resize_step`, hỗ trợ BSP/Grid/MasterStack/Floating) |
| `Alt + U / I / O / P` | Chỉnh nhanh rộng / cao (`±2%`) |
| `Alt + R` | Vào chế độ `resize` đa tốc độ (`H/J/K/L`, `Shift` 2×, `Ctrl` 1%, `Esc`/`Enter` thoát) |
| `Alt + G` | Vào chế độ `merge` 1 lần (`H/J/K/L` gộp/đưa lên cạnh, `Esc`/`Enter` hủy) |
| `Alt + V` | Đổi hướng chia cửa sổ (ngang / dọc) |
| `Alt + Shift + Space` / `Alt + T` | Chuyển cửa sổ nổi giữa màn / về chia ô |
| `Alt + Shift + Y` | Ghim / bỏ ghim cửa sổ xuyên workspace (Sticky) |
| `Alt + Shift + O` / `Alt + Shift + I` | Đổi độ mờ cửa sổ (85% / 100%) / ghim lên trên cùng |
| `Alt + F` / `Alt + M` | Toàn màn hình / thu nhỏ |
| `Alt + C` / `Alt + Shift + Q` | Đổi focus vòng tròn / đóng cửa sổ đang chọn |
| `Alt + Enter` | Mở terminal (`wm.terminal`, mặc định `wt`) |
| `Alt + Shift + U` | Nhảy tới workspace đang có chấm thông báo |
| `Alt + Space` | Mở Command Palette (cửa sổ, app `.lnk`, `>` lệnh/`inspect`/`audio`/`power`/`theme`, `#` ws, `$` cài đặt, `?` web, `!` shell, `=`/tự tính, `@` clip, bookmarks/aliases; `Ctrl+Shift+Enter` Admin, `Ctrl+O` thư mục, `Ctrl+C` chép, `Del`/`Ctrl+W` đóng/xóa) |
| `Alt + /` | Mở bảng phím tắt Cheatsheet (phản ánh `wm.keybindings` hiện tại) |
| `Alt + ,` / `Alt + N` | Mở Cài đặt nhanh / Ghi chú nhanh |
| `Alt + Shift + Tab` | Mở Tổng quan Workspace |
| `Alt + Shift + V` *(hoặc opt-in `Win + V`)* | Mở Lịch sử Clipboard (văn bản, swatch màu, tệp, ảnh) |
| `Alt + Shift + C` | Lấy màu tại con trỏ (`#HEX`) |
| `Ctrl + Alt + M` | Tắt/bật micro toàn hệ thống (hoặc nhấn trái icon Mic trên bar) |
| `Alt + Shift + '` / `Alt + '` | Đánh dấu cửa sổ (`a–z`) / nhảy tới dấu (`a–z`) |
| `Alt + W` | Mở popup kho hình nền trên màn đang đứng |
| `Alt + Minus` / `Alt + Shift + Minus` | Bật/tắt scratchpad / đưa cửa sổ đang chọn vào scratchpad |
| `Alt + Shift + G` | Chuyển layout workspace (`Bsp` → `MasterStack` → `Grid` → `Monocle`) |
| `Alt + Shift + M` / `Alt + Shift + B` | Hoán đổi với cửa sổ master / cân bằng cây |
| `Win + D` | Bật/tắt workspace trống `0 Desk` trên mọi màn hình |
| `Alt + Tab` *(khi ở `0 Desk`)* | Mở bộ chuyển cửa sổ MRU xuyên workspace |
| `Alt + Shift + P` | Tạm dừng / tiếp tục WM & phím tắt |
| `Alt + Shift + R` / `Alt + Shift + E` | Tải lại `config.json` / thoát sạch `frostbar` |

## Yêu cầu

- Windows 10 hoặc Windows 11 (x86_64)
- Đã cài [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) (hoặc đổi font khác trong `config.json`)

## Cài đặt nhanh

### Cách 1: Từ GitHub Releases

1. Tải và giải nén `frostbar-windows-x86_64.zip`.
2. Mở PowerShell trong thư mục vừa giải nén:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -Language vi
```

Thêm `-AutoStart` để tự chạy cùng Windows.

### Cách 2: Tự build từ mã nguồn

```powershell
git clone https://github.com/minhnguyenndtm/frostbar.git
cd frostbar
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -Language vi
```

> **Lưu ý (toolchain GNU & máy 8 GB RAM):** `Cargo.lock` đang ghim các bản crate pre-`raw-dylib` để build sạch trên `x86_64-pc-windows-gnu` mà không cần `dlltool.exe`. Nên giữ cờ `-j 1` khi build trên máy ít RAM.

## Cấu hình (`%USERPROFILE%\.config\frostbar\config.json`)

Xem file mẫu tại [presets/config.example.json](./presets/config.example.json):

| Khóa | Kiểu | Mặc định | Ý nghĩa |
|---|---|---:|---|
| `language` | `"en"` \| `"vi"` | `"en"` | Ngôn ngữ giao diện |
| `theme` | string | `"frost"` | Bảng màu UI: `"frost"`, `"catppuccin"`, `"nord"`, `"gruvbox"`, `"liquid-glass"`, hoặc `"wallpaper"` (tự lấy màu từ hình nền) |
| `glass_variant` / `glass_appearance` | string | `"regular"` / `"auto"` | Kiểu kính Liquid Glass (`regular`/`clear`/`tinted`) và tông (`auto`/`light`/`dark`) |
| `theme_schedule` | object | tắt | Tự đổi theme theo giờ hoặc theo Windows (`enabled`, `mode`: `"hours"` \| `"windows"`, `day_start`, `night_start`, `day_theme`, `day_appearance`, `night_theme`, `night_appearance`) |
| `context_rules` | object | tắt | Tự điều chỉnh theo ngữ cảnh chạy (`battery_calm`, `pause_on_fullscreen`) |
| `font_family` | string | `"JetBrainsMono NF"` | Tên font Nerd Font đã cài |
| `wallpaper_dir` | string | `""` | Thư mục hình nền (để trống = `%USERPROFILE%\Pictures\Wallpapers`; hỗ trợ `~/` và `%USERPROFILE%`) |
| `hide_taskbar` | bool | `true` | Tự ẩn taskbar Explorer khi `frostbar` chạy |
| `bar_autohide` / `bar_autohide_mode` | bool / string | `false` / `"always"` | Tự ẩn thanh bar (`"always"` \| `"dodge"`) cho tới khi rê chuột tới mép hoặc hết bị cửa sổ che |
| `bar_position` | `"top"` \| `"bottom"` | `"top"` | Đặt thanh bar ở cạnh trên hoặc dưới màn hình |
| `bar_height` | number | `32` | Chiều cao thanh bar (px, `24–48`) |
| `bar_offset_y` | number | `6` | Khoảng cách mép trên/dưới màn hình (px, `0–32`) |
| `bar_middle_click` | `"close"` \| `"new_window"` | `"close"` | Hành vi nhấn chuột giữa lên icon app trên bar |
| `bar_hover_preview` | bool | `true` | Hiện thẻ xem trước cửa sổ DWM khi rê chuột lên icon app trên bar |
| `media_preferred_app` | string | `""` | ID ứng dụng phát media SMTC ưu tiên (`""` = Tự động theo Windows) |
| `pinned_apps` | array | `[]` | Danh sách app ghim trên đảo trái (`process`, `command`, tùy chọn `label`) |
| `bar_modules` | object | tất cả `true` (trừ `gpu`, `bluetooth_battery`: `false`) | Bật/tắt từng module hiển thị trên thanh bar |
| `clipboard_history` / `clipboard_history_limit` / `clipboard_win_v` | bool / num / bool | `false` / `20` / `false` | Lịch sử clipboard trong RAM (chữ, màu, tệp `CF_HDROP`, ảnh `PNG`/`CF_DIB`) và opt-in bắt `Win+V` |
| `pomodoro` / `custom_pill` | object | tắt | Opt-in pill đếm giờ Pomodoro và 1 pill thông tin tùy biến (`file_path` hoặc `command`) |
| `software_render` | bool | `false` | Opt-in vẽ Direct2D phần mềm (WARP); tự fallback khi HW D2D lỗi |
| `visualizer_enabled` | bool | `true` | Bật/tắt sóng nhạc WASAPI *(hỗ trợ bật/tắt nóng)* |
| `show_workspace_window_count` | bool | `false` | Hiện số cửa sổ cạnh tên workspace trên thanh bar |
| `workspace_app_icons` | bool | `false` | Hiện icon Nerd Font của ứng dụng bên trong pill workspace |
| `palette` | object | Google `search_url`, danh sách rỗng | `search_url` (`{query}`), `snippets`, `bookmarks` (`name`, `url`, `keyword`), `aliases` mở rộng 1 lượt, và `custom_commands` (`name`, `command`, `subtitle`, `admin`) |
| `osd` | object | bật, `bottom_center`, `1500ms` | OSD Pill Direct2D: `enabled`, `position` (`"bottom_center"` \| `"top_center"`), `duration_ms` (`500–5000`) |
| `wm` | object | mặc định preset | Gaps (`inner_gap`, `outer_*`), `smart_gaps`, `smart_borders`, `resize_step`, `scale_with_dpi`, `cursor_jump`, `follow_on_move`, `focus_follows_mouse`, `alt_drag_windows`, `workspace_alt_tab`, `workspaces`, `workspace_monitors`, `workspace_names`, `layout_cycle`, `terminal`, `keybindings`, `rules` (có `sticky`), `scratchpads`, `startup_apps`, thêm rule ignore/floating |
| `borders` | object | Frost Midnight | Viền cửa sổ: `enabled`, `auto_sync_theme` (`false`), `width`, `offset`, `radius` (`"auto"`), `active_colors`, `active_angle_deg`, `inactive_color`, `show_inactive` |

### Ghim workspace & Tùy biến phím tắt

Hỗ trợ `"primary"`, `"secondary"`, chỉ số màn hình (`"0"`, `"1"`), hoặc tên thiết bị (`"DISPLAY2"`, `"\\\\.\\DISPLAY2"`). Khi rút màn phụ, workspace tự quay về `primary`. Ghi đè phím tắt trong `wm.keybindings` (hỗ trợ `toggle-desktop`, `open-wallpapers`, `terminal`), hoặc đặt `""` để gỡ phím mặc định:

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

Thay đổi `config.json` tự động tải lại trong ~2 giây (hoặc nhấn `Alt + Shift + R` ngay). Nếu JSON lỗi, `frostbar` giữ nguyên cấu hình đang chạy và hiện toast cảnh báo. `visualizer_enabled` bật/tắt nóng ngay lập tức không cần khởi động lại.

Có thể khai báo rule cửa sổ trong `wm.rules` (khớp đầu tiên thắng, ưu tiên trước danh sách ignore/floating mặc định). Chế độ layout, cửa sổ đang quản lý (workspace + floating) và scratchpad được lưu nguyên tử vào `%LOCALAPPDATA%\frostbar\session.json` khi thoát sạch và khôi phục ở lần chạy kế tiếp cho các cửa sổ còn mở.

## Cờ dòng lệnh (CLI) & IPC cục bộ

- `frostbar.exe cmd <lệnh> [--out <đường_dẫn>]` — gửi lệnh WM/shell qua Named Pipe cục bộ (`\\.\pipe\frostbar-ipc`), ví dụ `frostbar.exe cmd theme nord`, `frostbar.exe cmd mark-set a`, `frostbar.exe cmd scratchpad-toggle notes`
- `frostbar.exe query [--json] [--inspect] [--out <đường_dẫn>]` — trả về JSON trạng thái trực tiếp (màn hình, workspace, cửa sổ đang chọn, marks, scratchpads, âm thanh/media; thêm `--inspect` để soi cửa sổ đang focus). Trong PowerShell nên pipe (vd `frostbar.exe query --json | Out-String`) hoặc dùng `--out`
- `frostbar.exe --open-palette` — mở Command Palette trên màn hình đang focus (phím `Alt+Space`)
- `frostbar.exe --toggle-desktop` — bật/tắt workspace trống `0 Desk` trên mọi màn hình (phím `Win+D`)
- `frostbar.exe --open-wallpapers` — mở popup hình nền trên màn hình đang focus (phím `Alt+W`)
- `frostbar.exe --try` — chạy thử mà không ẩn taskbar gốc của Windows
- `frostbar.exe --restore` — cứu hộ đầy đủ: hiện lại mọi cửa sổ đang bị WM ẩn và khôi phục taskbar Explorer
- `frostbar.exe --restore-windows` — cứu hộ khẩn cấp: chỉ hiện lại các cửa sổ đang bị WM ẩn
- `frostbar.exe --guard <pid> [--taskbar]` — tiến trình watchdog tự động chạy kèm để cứu hộ khi thoát bất thường
- `frostbar.exe --version` — ghi phiên bản vào `%TEMP%\frostbar-version.txt` rồi thoát

## Chuyển chế độ & Gỡ cài đặt

Chuyển qua lại giữa `frostbar` và taskbar gốc của Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:USERPROFILE\.config\frostbar\switch-mode.ps1" -Mode Toggle
```

Gỡ cài đặt (khôi phục cửa sổ đang ẩn và taskbar gốc):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\uninstall.ps1
```

## Ghi công

- Ghi công mã nguồn mở: [NOTICE](./NOTICE)

## Giấy phép

[MIT](./LICENSE) © 2026 minhnguyenndtm
