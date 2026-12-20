# TEST_PLAN — frostbar

> Ma trận kiểm thử tự động, Quality Gates và checklist E2E thực địa cho `frostbar`.
> Lưu ý RAM thấp (8 GB): luôn thêm `-j 1` cho các lệnh `cargo` chạy cục bộ để tránh OOM khi biên dịch `windows 0.58`.

## 1. Lệnh chạy Quality Gates (bắt buộc trước khi commit / push)

| Cổng | Lệnh | Ngưỡng đạt | Trạng thái baseline (`2026-12-20`) |
|---|---|---|---|
| Format | `cargo fmt --check` | `0` diff | `PASS` (exit `0`) |
| Lint | `cargo clippy --all-targets -j 1 -- -D warnings` | `0` warning/error | `PASS` (exit `0`) |
| Unit Test (CI / không có Nerd Font) | `cargo test -j 1 -- --skip all_icons_exist_in_jetbrains_mono_nf` | `0` failed | `PASS` (`37 passed; 0 failed; 1 filtered out`) |
| Unit Test (máy có `JetBrainsMono NF`) | `cargo test -j 1` | `38/38` passed | `PASS` (`38 passed; 0 failed`) |
| Release Build & Size Budget | `cargo build --release -j 1` | Thành công & `frostbar.exe < 4 MiB` | `PASS` (`1,810,944` bytes ≈ **`1.73 MiB`**) |

Ngân sách runtime mục tiêu:
- Idle `PrivateMemorySize64`: `< 35 MB` (hiện `~17.5–17.7 MB`).
- Sau khi mở–đóng Wallpaper Gallery: quay về `~20 MB` (`< 30 MB`).

## 2. Danh mục Unit Test hiện có

*(Hướng chuẩn hóa sau này — xem Backlog `B010`: tách dần unit test ra `tests/unit/` và đặt integration suite theo feature ID `f01_*`, `f02_*`...)*

| Test | Vị trí | Nhóm tính năng | Ghi chú |
|---|---|---|---|
| `parses_partial_json_and_expands_paths` | `src/config.rs:119` | `F08.1` Config | JSON từng phần + mở rộng `~/` và `%USERPROFILE%` |
| `parse_monitors_and_toggle_desktop_logic` | `src/glazewm.rs:474` | `F02.2` GlazeWM | Parse monitor & logic `--toggle-desktop` |
| `en_and_vi_strings_non_empty` | `src/i18n.rs:333` | `F08.2` i18n | Đảm bảo không chuỗi nào rỗng ở cả `en` và `vi` |
| `all_icons_exist_in_jetbrains_mono_nf` | `src/theme.rs:196` | `F01.5` Font | Skip trên CI (`windows-latest` thiếu `JetBrainsMono NF`) |
| `fft_detects_tone_band` | `src/visualizer.rs:279` | `F04.3` Visualizer | 256-pt radix-2 FFT + peak theo dải tần |
| `thumbnail_lru_respects_cap_and_clears` | `tests/unit/wallpapers.rs` | `F06.3` Wallpapers | Giới hạn LRU 36 mục và xả cache |
| `f11_wm_tree` (16 tests) | `tests/f11_wm_tree.rs` | `F11` Built-in WM | BSP split/remove/gaps/DPI, `workspace_monitors`, cross-monitor move, focus/move 4 hướng, resize clamp, workspace/desk, parser, rules |
| `f12_hotkeys` (3 tests) | `tests/f12_hotkeys.rs` | `F12` Global Hotkeys | Khớp preset GlazeWM, resize mode, pause pass-through |
| `f13_borders` (3 tests) | `tests/f13_borders.rs` | `F13` Window Borders | Hex color parser, auto radius Win10/Win11, overlay rect/offset |

## 3. Checklist E2E thực địa trên máy thật (7 nhóm bắt buộc trước khi tag release)

> Khi khởi chạy `frostbar.exe` hoặc `glazewm.exe` từ shell tự động ngắn hạn, dùng WMI `Win32_Process.Create` để tách khỏi Job Object (tránh bị giết tiến trình con để lại taskbar ẩn).

1. **Hiển thị, đa màn hình & DPI (`F01`):**
   - Kiểm tra cả 2 màn hình (kể cả màn đặt ở tọa độ âm).
   - Cắm/rút màn hình nóng (`WM_DISPLAYCHANGE`).
   - Mở video/game fullscreen kiểm tra bar bị che đúng z-order thường (không `TOPMOST`).
   - Thử scale `125%` (hoặc ghi rõ giới hạn hiện tại `96 DPI` nếu chưa làm `B004`).
2. **GlazeWM IPC & phục hồi (`F02`):**
   - Click & cuộn chuột đổi workspace.
   - Thử `Alt+V` (tiling direction), `Alt+R` (`Resize` badge), `Alt+Shift+P` (`PAUSED`), `Alt+Shift+R` reload.
   - Restart hẳn GlazeWM kiểm tra `frostbar` tự nối lại WebSocket.
3. **System Tray (`F03`):**
   - Bung/thu gọn (`‹`/`›`), cuộn ngang, di chuột xem tooltip.
   - Click trái/giữa/phải trên app Win32, Electron và UWP.
   - Tắt 1 app kiểm tra icon biến mất sau `≤ 5s`.
4. **Control Center & phần cứng (`F05`, `F06.2`):**
   - Kéo thanh trượt độ sáng WMI.
   - Bật/tắt Bluetooth WinRT.
   - Chỉnh âm lượng/Mute & đổi thiết bị Loa/Mic CoreAudio.
   - Đổi Power Plan; bật/tắt DND & Dark/Light.
   - Bấm `Chụp MH` / `Thông báo (Win+A)` / `Cài đặt`.
   - Kiểm tra nút nguồn xác nhận 2 lần (`Chắc?` hết hạn sau `4s`).
5. **WASAPI Visualizer & Media (`F04`):**
   - Phát nhạc kiểm tra 8 cột sóng nhảy & nút Prev/Play-Pause/Next.
   - Dừng nhạc `> 1s` kiểm tra CPU tụt về `~0%`.
   - Chuyển sang tai nghe Bluetooth kiểm tra sóng nhạc tự phục hồi.
6. **Wallpaper Gallery & rò rỉ tài nguyên (`F06.3`):**
   - Bấm `Alt+W` trên từng màn hình, gõ tìm kiếm, lọc thư mục, bấm *Xem thêm*.
   - Đặt thử cả `.png`/`.jpg` và `.webp`.
   - Mở–cuộn–đóng lặp lại **5 lần**, đo `PrivateMemorySize64`, `HandleCount`, GDI/USER objects: không tăng dần và tụt về `< 30 MB` sau khi đóng.
7. **Sleep/Wake, Mode Switch, Crash & Install/Uninstall (`F07`, `F09`):**
   - Cho máy Sleep rồi Wake kiểm tra bar + GlazeWM + audio vẫn hoạt động.
   - Test `Win+D` (`--toggle-desktop`) nhiều lần.
   - Test `switch-mode.ps1 -Mode Toggle` (kiểm tra không sinh trùng 2 tiến trình `tacky-borders`).
   - Giả lập `taskkill /IM frostbar.exe /F` rồi chạy `switch-mode.ps1 -Mode Windows` xác nhận taskbar gốc khôi phục.
   - Test `scripts/install.ps1` (mặc định `language: "en"`, thư mục `Pictures\Wallpapers` rỗng) và `scripts/uninstall.ps1`.

## 4. Trạng thái E2E hiện tại (`cycle-001`, `2026-12-20`)
- Đã hoàn tất kiểm thử chuột thật live (`T01–T14`): **`PASS` 14/14** (đa màn hình âm, cursor `IDC_ARROW`, click-through, workspace scroll, system tray, 4 popup, `BUG-13` 5 đường đóng, `IPolicyConfig`, DND/Theme/Brightness/Audio/BT, 2-step confirm, Media Prev/Play-Pause/Next & WASAPI stop/resume `16→86→16→86`, Wallpaper `Ctrl+V`/Unicode/apply/5x leak `21.15 → 28.73 MB`, `--toggle-desktop`, GlazeWM restart reconnect, `switch-mode.ps1 Toggle` `1` `tacky-borders`, `0` crash sau khi vá `BUG-17`).
- Chưa chạy tự động (`NOT RUN`): rút/cắm nóng màn phụ (`WM_DISPLAYCHANGE`), Sleep/Wake thật, scale `125%`, đổi tai nghe Bluetooth vật lý, và `scripts/uninstall.ps1`.
