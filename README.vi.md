# frostbar

Desktop shell **all-in-one viết bằng Rust thuần** (thanh trạng thái + 4 popup + tiling WM BSP nội bộ + viền cửa sổ Direct2D) cho **Windows 10/11**.

Vẽ trực tiếp bằng **Win32 + Direct2D / DirectWrite** — không Electron, không WebView2, không Node.js bridge, không spawn PowerShell định kỳ, không cần cài riêng GlazeWM hay `tacky-borders` (vẫn giữ fallback `wm_mode: "glazewm"`).

[English](./README.md) | **Tiếng Việt**

## Vì sao nên dùng frostbar?

Đo thực tế trên Windows 10 Pro 22H2 (2 màn hình, 8 GB RAM):

| Thành phần | Bộ thanh bar WebView2 cũ | frostbar |
|---|---:|---:|
| Bar + 4 popup + systray | ~829 MB Private (14 tiến trình) | **~17.5 MB Private (1 tiến trình)** |
| Bridge cục bộ (`node`) | ~39 MB | 0 MB (tích hợp sẵn) |
| Taskbar guard | ~16 MB | 0 MB (tích hợp sẵn) |
| Sóng nhạc (`cava`) | ~3 MB | 0 MB (WASAPI FFT tích hợp) |
| **Tổng** | **~887 MB** | **~17.5 MB (giảm ~98% RAM)** |

## Giao diện

![Thanh bar frostbar](./docs/assets/bar.png)

| Lịch | Control Center | Kho hình nền |
| :---: | :---: | :---: |
| ![Popup Lịch](./docs/assets/popup-calendar.png) | ![Popup Control Center](./docs/assets/popup-control.png) | ![Popup Hình nền](./docs/assets/popup-wallpapers.png) |

## Tính năng chính

- **Thanh bar 3 đảo nổi trên nhiều màn hình**: hỗ trợ **Per-Monitor DPI v2**, tọa độ âm, căn giữa dọc động (`bar_height` `24–48`), z-order thường để app fullscreen tự đè lên
- **Tiling WM BSP & Viền cửa sổ tích hợp sẵn (`wm_mode: "builtin"`, mặc định)**: không cần cài WM ngoài — cây chia BSP với gap theo DPI, workspace `1..6` + `0 Desk`, phím tắt toàn cục (`Alt+H/J/K/L`, `Alt+1..6`, `Alt+R` resize, `Alt+Shift+R` reload, `Win+D`, `Alt+W`), rules ignore/floating, cứu hộ `--restore-windows`, và viền màu gradient Direct2D (non-topmost click-through, tự nhận bo góc Win10/11). Vẫn giữ fallback WebSocket `wm_mode: "glazewm"`.
- **System Tray gốc của Windows** (`systray-util`): bung ngang giới hạn rộng, cuộn chuột ngang, tooltip khi di chuột, click trái/giữa/phải và tự dọn icon chết
- **Sóng nhạc WASAPI loopback**: FFT radix-2 256 điểm thuần Rust, 8 cột (Float32 / PCM 16/24/32-bit + chặn `NaN`), tự ngủ khi im lặng, tự phục hồi khi đổi thiết bị phát
- **Thông số hệ thống native**: CPU, RAM (lịch sử 60s), Pin (báo sạc), Wi-Fi SSID/tín hiệu hoặc Ethernet/VPN, điều khiển nhạc SMTC (có fallback `VK_MEDIA_*`)
- **4 popup Direct2D dùng chung 1 cửa sổ** (tự xả bộ nhớ ngay khi đóng):
  - **Lịch**: đồng hồ trực tiếp, chuyển tháng, nút *Hôm nay*
  - **Control Center**: DND, Dark/Light, Chụp MH, Thông báo (`Win+A`), Cài đặt, chuyển về Windows, bật/tắt Bluetooth (WinRT), thanh trượt độ sáng (WMI), âm lượng & **đổi thật thiết bị Loa/Mic mặc định của Windows (`IPolicyConfig`)**, Power Plan, và 4 nút nguồn xác nhận 2 lần bấm
  - **Hệ thống & Cửa sổ**: biểu đồ vùng CPU/RAM 60s + danh sách cửa sổ nhóm theo workspace
  - **Hình nền**: quét thư mục ảnh đệ quy, **tìm kiếm hỗ trợ Unicode/IME & dán `Ctrl+V`**, lọc theo thư mục con, cache thumbnail JPEG `256×144` trên ổ cứng (tối đa 36 ảnh trong RAM, đóng popup là xả sạch), tự chuyển `.webp → .png` khi đặt hình nền
- **Ẩn Taskbar thông minh**: chỉ ẩn `Shell_TrayWnd` của `explorer.exe` khi GlazeWM chạy và tự khôi phục khi thoát
- **Song ngữ & Tự dò Nerd Font**: tiếng Anh (mặc định) và tiếng Việt qua `config.json`, tự dò Nerd Font đã cài và hiện cảnh báo 1 lần nếu thiếu; file chạy release **`~1.73 MiB`**

## Yêu cầu

- Windows 10 hoặc Windows 11 (x86_64)
- Đã cài [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) (hoặc đổi font khác trong `config.json`)
- *(Tùy chọn fallback)* [GlazeWM v3](https://github.com/glzr-io/glazewm) nếu đặt `"wm_mode": "glazewm"`

## Cài đặt nhanh

### Cách 1: Từ GitHub Releases

1. Tải và giải nén `frostbar-windows-x86_64.zip`.
2. Mở PowerShell trong thư mục vừa giải nén:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -ApplyGlazeConfig -Language vi
```

Thêm `-AutoStart` nếu muốn tự chạy cùng Windows.

### Cách 2: Tự build từ mã nguồn

```powershell
git clone https://github.com/minhnguyenndtm/frostbar.git
cd frostbar
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\install.ps1 -ApplyGlazeConfig -Language vi
```

> **Lưu ý (toolchain GNU & máy 8 GB RAM):** `Cargo.lock` đang ghim các bản crate không dùng `raw-dylib` (`tokio 1.45.1`, `tungstenite 0.24`, `uuid 1.11`, `windows-sys 0.52/0.59`) để build sạch trên `x86_64-pc-windows-gnu` mà không cần `dlltool.exe`. Nên giữ cờ `-j 1` khi build trên máy ít RAM.

## Cấu hình (`%USERPROFILE%\.config\frostbar\config.json`)

Xem file mẫu tại [presets/config.example.json](./presets/config.example.json):

| Khóa | Kiểu | Mặc định | Ý nghĩa |
|---|---|---:|---|
| `language` | `"en"` \| `"vi"` | `"en"` | Ngôn ngữ giao diện |
| `font_family` | string | `"JetBrainsMono NF"` | Tên font Nerd Font đã cài |
| `wallpaper_dir` | string | `""` | Thư mục hình nền (để trống = `%USERPROFILE%\Pictures\Wallpapers`; hỗ trợ `~/` và `%USERPROFILE%`) |
| `hide_taskbar` | bool | `true` | Tự ẩn taskbar Explorer khi GlazeWM chạy |
| `glazewm_port` | number | `6123` | Cổng WebSocket IPC của GlazeWM |
| `bar_height` | number | `32` | Chiều cao thanh bar (px, `24–48`) |
| `bar_offset_y` | number | `6` | Khoảng cách mép trên màn hình (px, `0–32`) |
| `visualizer_enabled` | bool | `true` | Bật/tắt sóng nhạc WASAPI |
| `wm_mode` | `"builtin"` \| `"glazewm"` | `"builtin"` | Backend quản lý cửa sổ (`builtin` không cần cài GlazeWM) |
| `wm` | object | mặc định preset | Gaps (`inner_gap`, `outer_*`), `scale_with_dpi`, `cursor_jump`, `workspaces`, `workspace_monitors` (vd: `{"1":"secondary","5":"primary"}`), `terminal`, thêm rule ignore/floating |
| `borders` | object | Frost Midnight | Viền cửa sổ: `enabled`, `width`, `offset`, `radius` (`"auto"`), `active_colors`, `active_angle_deg`, `inactive_color`, `show_inactive` |

## Cờ dòng lệnh (CLI)

- `frostbar.exe --toggle-desktop` — bật/tắt workspace trống `0 Desk` trên mọi màn hình (phím `Win+D`)
- `frostbar.exe --open-wallpapers` — mở popup hình nền trên màn hình đang focus (phím `Alt+W`)
- `frostbar.exe --restore-windows` — cứu hộ khẩn cấp: hiện lại mọi cửa sổ đang bị WM ẩn và khôi phục taskbar Explorer
- `frostbar.exe --version` — ghi phiên bản vào `%TEMP%\frostbar-version.txt` rồi thoát

## Chuyển chế độ & Gỡ cài đặt

Chuyển qua lại giữa GlazeWM + frostbar và taskbar gốc của Windows:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File "$env:USERPROFILE\.config\frostbar\switch-mode.ps1" -Mode Toggle
```

Gỡ cài đặt (khôi phục taskbar gốc, giữ nguyên config GlazeWM):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\scripts\uninstall.ps1
```

## Kiểm thử & Ghi công

- Quality gates, integration tests và checklist E2E: [docs/TEST_PLAN.md](./docs/TEST_PLAN.md) (`16` test tự động Rust + `14/14` kiểm thử chuột thật live)
- Quy trình phát hành: [docs/RELEASE_CHECKLIST.md](./docs/RELEASE_CHECKLIST.md)
- Ghi công mã nguồn mở: [NOTICE](./NOTICE)

## Giấy phép

[MIT](./LICENSE) © 2026 minhnguyenndtm
