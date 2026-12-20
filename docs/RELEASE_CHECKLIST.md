# RELEASE_CHECKLIST — frostbar

> Quy trình nghiệm thu 3 bước trước và sau khi phát hành tag `vX.Y.Z`.

## 1. Pre-Tag Gate (Local)
- [ ] Xanh đủ 4 Quality Gates trên nhánh phát hành (xem `docs/TEST_PLAN.md`):
  - `cargo fmt --check` (`0` diff)
  - `cargo clippy --all-targets -j 1 -- -D warnings` (`0` warning/error)
  - `cargo test -j 1` (`38/38` trên máy có `JetBrainsMono NF`; bản CI skip test icon font)
  - `cargo build --release -j 1` (`target\release\frostbar.exe < 4 MiB`)
- [ ] Kiểm tra không còn dữ liệu cá nhân (tên người dùng, đường dẫn máy, token, ảnh dính app riêng tư) trong repo/docs/presets.
- [ ] Đồng bộ version across `Cargo.toml`, `CHANGELOG.md`, `README.md`, `README.vi.md` (nếu có ghi version).
- [ ] Đảm bảo `NOTICE` và `LICENSE` đầy đủ; không lọt file AI workflow local (`GEMINI.md`, `HANDOFF.md`, `.ai-workflow/`) vào Git.
- [ ] Hoàn tất Live E2E (`L01–L16` cho All-in-One + `--restore-windows` + 7 nhóm trong `docs/TEST_PLAN.md`; ghi rõ giới hạn phần cứng nếu có).
- [ ] Tạo commit sạch và gắn tag `git tag vX.Y.Z`, sau đó push nhánh & tag lên remote.

## 2. Post-CI Verification (GitHub Actions)
- [ ] Job `build-and-test` và `release` trong `.github/workflows/ci.yml` đều `PASS`.
- [ ] Tải `frostbar-windows-x86_64.zip` từ GitHub Release và kiểm tra nội dung gói (`frostbar.exe`, `presets/`, `scripts/`, `README.md`, `README.vi.md`, `LICENSE`; *gợi ý `B005`: bổ sung `NOTICE` & checksum `.sha256`*).
- [ ] Kiểm tra dung lượng `frostbar.exe` trong zip `< 4 MiB` và đối chiếu SHA-256 (nếu đã phát hành kèm checksum).
- [ ] Giải nén và chạy thử cài đặt sạch (`scripts/install.ps1`) trong thư mục cô lập với cấu hình mặc định (`language: "en"`, thư mục wallpaper rỗng).

## 3. Field & Packaging Verification (Máy thật)
- [ ] Kiểm tra trên 2 màn hình (bao gồm màn có tọa độ âm) và xác nhận z-order thường (fullscreen che được bar).
- [ ] Kiểm tra scale DPI (`100%` và `125%+` — hoặc xác nhận rõ giới hạn `96 DPI` trong Release Notes).
- [ ] Kiểm tra GlazeWM restart, Sleep/Wake, và `switch-mode.ps1 -Mode Toggle` (không đẻ trùng `tacky-borders`).
- [ ] Kiểm tra `scripts/uninstall.ps1` khôi phục sạch taskbar gốc của Windows và không xóa config GlazeWM của người dùng.
- [ ] Đo lại idle `PrivateMemorySize64` (`< 35 MB`) và mức sau khi mở–đóng popup Wallpapers (`< 30 MB`).
