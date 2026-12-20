# frostbar

Thanh trạng thái và bộ popup siêu nhẹ viết bằng **Rust thuần** cho **Windows 10/11 + [GlazeWM](https://github.com/glzr-io/glazewm)**.

Vẽ trực tiếp bằng **Win32 + Direct2D / DirectWrite** — không Electron, không WebView2, không Node.js bridge, không spawn PowerShell định kỳ.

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

## Tính năng chính

- **Thanh bar 3 đảo nổi trên nhiều màn hình** (hỗ trợ tọa độ âm, z-order thường để app fullscreen tự đè lên)
- **Kết nối trực tiếp GlazeWM v3** qua WebSocket: pill workspace (click / cuộn / chấm tím workspace trước), badge `PAUSED` & binding mode, nút đổi hướng chia cửa sổ, pill cửa sổ, và `--toggle-desktop` (`Win+D`)
- **System Tray gốc của Windows** (`systray-util`): bung ngang giới hạn rộng, cuộn chuột ngang, tooltip khi di chuột, click trái/giữa/phải và tự dọn icon chết
- **Sóng nhạc WASAPI loopback**: FFT radix-2 256 điểm thuần Rust, 8 cột, tự ngủ khi im lặng, tự phục hồi khi đổi thiết bị phát
- **Thông số hệ thống native**: CPU, RAM (lịch sử 60s), Pin (báo sạc), Wi-Fi SSID/tín hiệu hoặc Ethernet/VPN, điều khiển nhạc SMTC
- **4 popup Direct2D dùng chung 1 cửa sổ** (tự xả bộ nhớ ngay khi đóng):
  - **Lịch**: đồng hồ trực tiếp, chuyển tháng, nút *Hôm nay*
  - **Control Center**: DND, Dark/Light, Chụp MH, Thông báo (`Win+A`), Cài đặt, chuyển về Windows, bật/tắt Bluetooth (WinRT), thanh trượt độ sáng (WMI), âm lượng & chọn thiết bị Loa/Mic (CoreAudio), Power Plan, và 4 nút nguồn xác nhận 2 lần bấm
  - **Hệ thống & Cửa sổ**: biểu đồ vùng CPU/RAM 60s + danh sách cửa sổ nhóm theo workspace
  - **Hình nền**: quét thư mục ảnh đệ quy, tìm kiếm & lọc theo thư mục con, cache thumbnail JPEG `256×144` trên ổ cứng (tối đa 36 ảnh trong RAM, đóng popup là xả sạch), tự chuyển `.webp → .png` khi đặt hình nền
- **Ẩn Taskbar thông minh**: chỉ ẩn `Shell_TrayWnd` của `explorer.exe` khi GlazeWM chạy và tự khôi phục khi thoát
- **Song ngữ**: tiếng Anh (mặc định) và tiếng Việt qua `config.json`

## Yêu cầu

- Windows 10 hoặc Windows 11 (x86_64)
- [GlazeWM v3](https://github.com/glzr-io/glazewm)
- Đã cài [JetBrainsMono Nerd Font](https://www.nerdfonts.com/) (hoặc đổi font khác trong `config.json`)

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

## Cờ dòng lệnh (CLI)

- `frostbar.exe --toggle-desktop` — bật/tắt workspace trống `0 Desk` trên mọi màn hình (phím `Win+D`)
- `frostbar.exe --open-wallpapers` — mở popup hình nền trên màn hình đang focus (phím `Alt+W`)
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

## Giấy phép

[MIT](./LICENSE) © 2026 minhnguyenndtm
