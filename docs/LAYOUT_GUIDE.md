# Hướng dẫn chia ô cửa sổ

## 1. Bảng phím tắt thống nhất

Tay trái giữ phím chế độ/bổ trợ; tay phải bấm mũi tên `← ↑ ↓ →`. Có thể dùng `H J K L` thay mũi tên: `H` trái, `J` xuống, `K` lên, `L` phải.

| Phím | Tác dụng |
|---|---|
| `Alt + ← ↑ ↓ →` (`H J K L`) | Chuyển focus sang ô theo hướng đó |
| `Alt + Shift + ← ↑ ↓ →` (`H J K L`) | Đổi chỗ cửa sổ hiện tại với cửa sổ theo hướng đó |
| `Alt + G`, rồi `← ↑ ↓ →` (`H J K L`) | Nhập/tách nhánh theo hướng; thao tác một nhịp. `Esc` hoặc `Alt + G` để hủy |
| `Ctrl + Alt + ← ↑ ↓ →` (`H J K L`) | Chỉnh cỡ ngay `5%` theo hướng |
| `Ctrl + Alt + Shift + ← ↑ ↓ →` (`H J K L`) | Chỉnh cỡ ngay `10%` theo hướng |
| `Alt + R` | Bật/tắt chế độ Resize: mũi tên chỉnh `5%`, giữ `Shift` chỉnh `10%`, giữ `Ctrl` chỉnh `1%`. `Alt + R`, `Esc` hoặc `Enter` để thoát |
| `Alt + Shift + B` | Cân bằng đều layout `BSP` hoặc đặt lại tỉ lệ/ô phụ của `MasterStack`; `Grid` chia đều theo mặc định |
| `Alt + V` | Đổi hướng chia |
| `Alt + Shift + G` | Chuyển vòng layout theo thứ tự đã cấu hình (`BSP` → `MasterStack` → `Grid` → `Monocle` mặc định) |

## 2. Chuyển một cửa sổ từ `ws2` sang `ws1` để thành `2|2`

Giả sử `ws1` ban đầu có hai cửa sổ xếp ngang (`1|2`), còn `ws2` có cửa sổ cần chuyển. Sơ đồ dưới đây nhìn từ trên xuống; mỗi chữ là một cửa sổ.

**Trước:**

```text
ws1                 ws2
+-------+-------+   +---------------+
|   A   |   B   |   |       C       |
+-------+-------+   +---------------+
   1       2             cửa sổ
```

### Cách 1: đổi hướng trước khi chuyển

1. Ở `ws1`, chọn ô trái (`A`).
2. Bấm `Alt + V` để chuyển sang chia dọc.
3. Bấm `Alt + 2` để sang `ws2`.
4. Bấm `Alt + Shift + 1` để đẩy cửa sổ đang chọn sang `ws1`.

**Sau:**

```text
ws1
+-------+-------+
|   A   |   B   |
+-------+-------+
|   C   |       |
+-------+-------+
```

### Cách 2: chuyển trước, rồi nhập nhánh

1. Đứng ở `ws2`, bấm `Alt + Shift + 1`. Cửa sổ `C` được đưa sang `ws1`, tạo bố cục `1|3`.
2. Bấm `Alt + G`, rồi bấm `←`. `C` tách khỏi cột phải và nhập vào cột trái theo chiều chia dọc.

Kết quả là `2|2` (`2×2`):

```text
+-------+-------+
|   A   |   B   |
+-------+-------+
|   C   |       |
+-------+-------+
```

## 3. Nhập và tách nhánh

Bấm `Alt + G`, sau đó bấm một hướng (`← ↑ ↓ →`, hoặc `H J K L`). Hướng chỉ được nhận một lần; bấm `Esc` hoặc `Alt + G` để hủy trước khi chọn hướng.

- Đẩy ngang vào ô bên cạnh: cửa sổ nhập vào ô đó và xếp chồng theo chiều dọc.
- Đẩy dọc vào ô phía trên hoặc dưới: cửa sổ nhập vào ô đó và xếp cạnh theo chiều ngang.
- Khi đang ở nhánh lồng nhau, đẩy tiếp ra biên ngoài sẽ tách nhánh thành một cột hoặc hàng độc lập.

Ví dụ: tách `D` khỏi nhánh có `B` và `C`, rồi đặt thành cột riêng:

```text
Trước:                 Sau:
+-------+-------+      +-------+-------+-------+
|   A   |   D   |      |   D   |   A   |   B   |
+-------+   B   |  →   +-------+-------+---+---+
|       |   C   |                      |   C   |
+-------+-------+                      +-------+
```

Có thể đọc kết quả là `D | A | (B/C)`: `D`, `A` là các cột độc lập; `B` và `C` nằm trong một nhánh xếp dọc.

> Nhập nhánh chỉ thay đổi cấu trúc trong `BSP`. Ở layout khác, `Alt + G` rồi chọn hướng sẽ hoán đổi cửa sổ với ô lân cận.

## 4. Chỉnh cỡ ngang/dọc

Các thao tác chỉnh cỡ áp dụng trong cả `BSP`, `Grid`, `MasterStack` và `Floating`:

- `BSP`/`Grid`: mũi tên dịch vách ngăn theo hướng bấm; mũi tên ngang đổi bề rộng, mũi tên dọc đổi chiều cao.
- `MasterStack`: chỉnh được vách ngăn giữa cột chính và cột phụ; khi focus một ô phụ, có thể chỉnh chiều cao ô đó bằng mũi tên lên/xuống.
- `Floating`: mũi tên ngang chỉnh bề rộng, mũi tên dọc chỉnh chiều cao của cửa sổ đang chọn.

Chỉnh ngay bằng `Ctrl + Alt + mũi tên` (`5%`) hoặc thêm `Shift` (`10%`). Trong chế độ Resize (`Alt + R`), giữ `Shift` để chỉnh `10%`, giữ `Ctrl` để chỉnh `1%`; mặc định mỗi lần chỉnh là `5%`. Mũi tên dịch vách ngăn theo hướng đã bấm; thao tác ngược chiều sẽ đưa vách ngăn trở lại.

Trong `BSP`, mũi tên dịch vách ngăn gần nhất phù hợp hướng đó; không có vách ngăn cùng hướng thì không đổi. Trong `MasterStack`, trái/phải chỉnh bề rộng cột chính và cột phụ, lên/xuống chỉnh chiều cao tương đối giữa ô phụ đang chọn và ô phụ kề bên. `Grid` chỉnh hàng/cột chứa cửa sổ đang chọn; nếu mọi hàng có cùng số ô thì thay đổi bề rộng áp dụng cho cả lưới. Với `Floating`, cửa sổ đổi cỡ quanh tâm hiện tại.

Có thể đổi bước chỉnh trong `%USERPROFILE%\.config\frostbar\config.json`:

```json
{
  "wm": {
    "resize_step": 5.0
  }
}
```

Giá trị mặc định là `5.0`; giá trị được giới hạn trong khoảng `1..=25`. Có thể tùy chỉnh thứ tự layout khi bấm `Alt + Shift + G` bằng `wm.layout_cycle`, ví dụ ` ["bsp", "masterstack", "grid"]`. Cả hai thay đổi được tự tải lại khi lưu `config.json`.
