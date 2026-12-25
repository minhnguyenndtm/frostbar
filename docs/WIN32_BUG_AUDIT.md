# Kiểm toán lỗi vòng đời Win32 của WM

Phạm vi: chỉ đọc các file Win32/tree/rules được yêu cầu. Các dòng dưới đây tham chiếu số dòng trong snapshot đã kiểm toán; kiểm tra lại nếu file thay đổi.

## 1. Owned companion, shadow và modal dialog

### WM-01 — P1 — Cửa sổ owned không được ẩn cùng owner
- **Vị trí:** `src/wm/win32/layout_apply.rs:347-373`, `WmRuntime::apply_layout`; điều kiện đưa HWND vào tập quản lý tại `src/wm/win32/helpers.rs:30-33`, `evaluate_window_eligibility`.
- **Nguyên nhân:** Khi đổi workspace, chỉ HWND managed trong `plan.hide_hwnds` bị ẩn. Eligibility chủ động loại window có `GW_OWNER` khác null nếu không có `WS_EX_APPWINDOW`, do đó shadow/dialog companion không nằm trong plan và vẫn hiện khi owner đã ẩn. Khớp với hiện tượng Telegram `PID 13240` để lại bốn `WindowShadow` trỏ `GW_OWNER` tới `Qt6121QWindowIcon` ẩn, và WinUI3 `PID 12912` để lại `800x480 WinUIDesktopWin32WindowClass` owned bởi owner ẩn.
- **Tái hiện:** Mở app sinh owned companion; đưa owner sang workspace khác. Companion không phải `WS_EX_APPWINDOW` tiếp tục hiển thị.
- **Sửa tối thiểu:** Khi ẩn/hiện owner, xử lý riêng danh sách owner/owned window hợp lệ (chỉ cùng PID/quan hệ sở hữu đã kiểm chứng), lưu trạng thái và khôi phục visibility tương ứng. Không dùng quy tắc ẩn mù mọi owned HWND: phải loại HWND 0x0, cửa sổ 0x0 kích thước và `PseudoConsoleWindow` của Windows Terminal.

### WM-02 — P2 — Chỉ theo dõi top-level eligibility nên dialog hợp lệ bị bỏ lỡ
- **Vị trí:** `src/wm/win32/helpers.rs:25-33`, `evaluate_window_eligibility`.
- **Nguyên nhân:** Tất cả owned HWND không mang `WS_EX_APPWINDOW` đều bị loại, không phân biệt modal dialog cần hiện/ẩn theo owner với companion không tương tác. Hậu quả là dialog modal có thể nổi trên workspace khác hoặc không được WM điều phối.
- **Tái hiện:** Mở modal dialog do app tạo khi owner thuộc workspace không hiển thị, rồi chuyển workspace hoặc phát sinh activation.
- **Sửa tối thiểu:** Phân loại owned dialog (ví dụ modal/interactive và cùng process) riêng với shadow/tooltip; áp dụng lifecycle theo owner mà không đưa overlay phụ vào tiling.

## 2. Activation ngoài workspace / tray

### WM-03 — P1 — Owned dialog foreground có thể chuyển workspace ngoài ý muốn
- **Vị trí:** `src/wm/win32/events.rs:70-134`, `WmRuntime::handle_win_event` (`EVENT_SYSTEM_FOREGROUND`); eligibility ở `helpers.rs:30-33`.
- **Nguyên nhân:** Foreground HWND không managed chỉ đi qua nhánh fallback. Nếu một owned dialog bị loại vì owner và có foreground event, logic không xác định owner/managed workspace; `overlay_over_empty_ws` hoặc empty-workspace fallback có thể kích hoạt thay vì điều phối activation theo owner. Trường hợp owner/dialog ẩn cũng có thể không được nhận diện đúng.
- **Tái hiện:** Từ tray hoặc app, kích hoạt dialog owned của cửa sổ nằm workspace khác, nhất là khi workspace đang trống hoặc vừa đổi workspace.
- **Sửa tối thiểu:** Trước fallback, resolve chuỗi `GW_OWNER` tới managed owner và áp chính sách activation nhất quán; không tự focus workspace chỉ vì HWND overlay không managed.

### WM-04 — P2 — Guard 500 ms có thể chặn activation thật sau đổi workspace
- **Vị trí:** `src/wm/win32/events.rs:89-110`, `WmRuntime::handle_win_event`; tạo guard tại `src/wm/win32/layout_apply.rs:5-17` và `:335-343`.
- **Nguyên nhân:** `empty_ws_guard_until` dùng khoảng thời gian cứng 500/350 ms để bỏ qua foreground ngoài focused workspace. Sự kiện activation hợp lệ từ tray/owned dialog tới trong khoảng này bị hiểu là Windows fallback và bị trả foreground về shell, không phân biệt nguồn activation có chủ ý.
- **Tái hiện:** Chuyển sang workspace trống rồi nhấn tray/app notification nhanh; foreground event của cửa sổ hợp lệ đến trước khi guard hết hạn.
- **Sửa tối thiểu:** Chỉ chặn fallback đã nhận diện (ví dụ target HWND đang ẩn hoặc không hợp lệ); khi có activation user-initiated xác thực thì hủy guard. Tránh chỉ tăng/giảm timeout.

### WM-05 — P2 — `EVENT_OBJECT_SHOW`/`UNCLOAKED` thêm cửa sổ mà không kiểm tra workspace activation
- **Vị trí:** `src/wm/win32/events.rs:175-197`, `WmRuntime::handle_win_event`.
- **Nguyên nhân:** Cửa sổ đủ eligibility được thêm ngay khi show/uncloak; nếu `add_window` gán workspace đang hiển thị, `apply_layout` sẽ cho nó xuất hiện dù show xuất phát từ app/tray trên workspace khác. Nhánh này không áp dụng empty-workspace guard như foreground branch.
- **Tái hiện:** Một app hiện/uncloak top-level window do tray/background trong khi WM đang ở workspace khác hoặc `0 Desk`.
- **Sửa tối thiểu:** Phân biệt cửa sổ mới foreground/user-initiated với cửa sổ background; không tự gán và show background window vào workspace hiện tại chỉ dựa trên `EVENT_OBJECT_SHOW`.

## 3. Ledger và ghost windows

### WM-06 — P1 — Persisted HWND stale khi destroy không còn trong tree
- **Vị trí:** `src/wm/win32/events.rs:227-234`, `WmRuntime::handle_win_event`; `src/wm/win32/ledger.rs:21-35,61-72`.
- **Nguyên nhân:** `EVENT_OBJECT_DESTROY` gọi `persist_hidden_windows()` chỉ khi `tree.remove_window(raw)` trả true. Nếu HWND đã bị gỡ khỏi tree trước đó nhưng vẫn còn trong hidden ledger, `unmark_hidden` chỉ sửa RAM và file `frostbar-hidden-windows.json` không được cập nhật. Prune cũng chỉ ghi file khi `changed` ở `events.rs:285-297`; việc `hidden_set().retain(...)` không đánh dấu dirty.
- **Tái hiện:** Ẩn HWND, để nó bị gỡ khỏi tree trước `EVENT_OBJECT_DESTROY` (hoặc bị destroy khi không còn managed), sau đó tiến trình/WM thoát bất thường và khởi chạy `--restore-windows`.
- **Sửa tối thiểu:** Persist khi ledger đổi, độc lập với kết quả `tree.remove_window`; prune cần ghi file nếu `retain` đã xóa phần tử.

### WM-07 — P1 — `unhide_all_tracked` bỏ qua file ledger từ phiên trước
- **Vị trí:** `src/wm/win32/ledger.rs:94-104`, `unhide_all_tracked`; `src/wm/win32/mod.rs:222-230,242-268`, panic/drop cleanup.
- **Nguyên nhân:** Hàm chỉ drain `hidden_set()` trong tiến trình hiện tại rồi xóa file. Sau crash/restart, các HWND chỉ còn trong JSON không được unhide khi panic hook hoặc `WmThreadGuard::drop` gọi hàm này; chỉ `restore_all_windows` đọc file trước.
- **Tái hiện:** WM crash sau khi persist hidden HWND; restart bằng đường chạy bình thường thay vì CLI `--restore-windows`, rồi shutdown/panic.
- **Sửa tối thiểu:** Cho cleanup chung đọc và restore ledger persisted trước khi xóa file; vẫn kiểm tra `IsWindow` và tránh khôi phục HWND tái sử dụng sai.

### WM-08 — P2 — Restore ledger chỉ lưu HWND, có thể show nhầm HWND tái sử dụng
- **Vị trí:** `src/wm/win32/ledger.rs:57-59,74-91,106-115`, `parse_hidden_state`, `unhide_hwnd`, `restore_all_windows`.
- **Nguyên nhân:** JSON chỉ lưu số `HWND`; sau reboot/crash, Windows có thể tái sử dụng handle. `IsWindow` chỉ xác nhận handle hiện tại tồn tại, không xác nhận process/window identity, nên recovery có thể show một cửa sổ không thuộc lần chạy đã ẩn.
- **Tái hiện:** Để ledger tồn tại qua thời gian dài/reboot; một HWND cũ được tái sử dụng trước khi chạy `--restore-windows`.
- **Sửa tối thiểu:** Lưu thêm identity ổn định tối thiểu (PID và creation time/process identity), chỉ restore khi khớp; file cũ cần xử lý tương thích an toàn.

### WM-09 — P2 — UWP cloak/suspend có thể biến cửa sổ thành ghost trong tree
- **Vị trí:** `src/wm/win32/events.rs:217-235,253-297`, `EVENT_OBJECT_CLOAKED` và `prune_dead_windows`.
- **Nguyên nhân:** Cloak được xử lý như hide và gỡ HWND khỏi tree; uncloak sau đó thêm lại qua eligibility. UWP suspend/recreate có thể giữ HWND còn hợp lệ nhưng đổi trạng thái/cloak theo chu kỳ; tree/workspace/session và ledger không dùng identity ứng dụng để nhận diện cửa sổ mới. Nếu lifecycle event bị mất, prune gỡ window rồi app tiếp tục dùng handle/host mới, gây mất workspace association hoặc ghost ledger.
- **Tái hiện:** Suspend/resume một UWP app hoặc chuyển virtual desktop khi cửa sổ bị cloak; làm mất/đến trễ cloak/uncloak event.
- **Sửa tối thiểu:** Đồng bộ lại bằng enumeration/identity sau resume và xác nhận ledger/tree cùng trạng thái; không coi cloak tạm thời tương đương destroy nếu muốn giữ workspace.

### WM-10 — P2 — Minimized/hidden ledger có thể lệch khi restore qua lệnh minimize
- **Vị trí:** `src/wm/win32/commands.rs:183-196`, `ToggleMinimized`; `src/wm/win32/events.rs:236-248`, minimize events.
- **Nguyên nhân:** Bỏ minimize chỉ `unmark_hidden(raw)` nhưng không persist ngay tại command; nếu event `EVENT_SYSTEM_MINIMIZEEND` không đến (hoặc đến trước/suppressed), file có thể giữ HWND cũ. Ngược lại `EVENT_SYSTEM_MINIMIZEEND` gọi `unmark_hidden` nhưng cũng không persist. Tree minimized state và ledger vì vậy có thể lệch tới layout kế tiếp/crash.
- **Tái hiện:** Unminimize bằng WM trong lúc event hook bị trễ/mất, rồi crash trước layout/persist tiếp theo.
- **Sửa tối thiểu:** Persist ledger mỗi lần `unmark_hidden` có hiệu lực, và xác định rõ minimize không phải hidden-by-us; không để restore phụ thuộc event tiếp theo.

## 4. Multi-monitor và geometry

### WM-11 — P1 — Partial failure của `DeferWindowPos` có thể để cửa sổ ngoài sync
- **Vị trí:** `src/wm/win32/layout_apply.rs:224-284`, `WmRuntime::apply_layout`.
- **Nguyên nhân:** Khi một `DeferWindowPos` thất bại, code bỏ batch mà không gọi `EndDeferWindowPos` cho handle hiện có, rồi fallback từng cửa sổ. Với `SetWindowPos` lỗi không phải `ERROR_ACCESS_DENIED`, không đánh dấu `last_placed_rects` dirty và không relayout/retry. Một số cửa sổ có thể đã đổi vị trí, một số chưa, còn cache được ghi trước khi call ở `:218-220`; lần sau có thể coi vị trí chưa áp dụng là unchanged.
- **Tái hiện:** Mixed-integrity/UIPI hoặc ứng dụng từ chối/treo xử lý vị trí trong một batch đa cửa sổ; một lệnh vị trí thất bại không trả `ERROR_ACCESS_DENIED`.
- **Sửa tối thiểu:** Chỉ cập nhật `last_placed_rects` sau khi placement thành công; sau lỗi partial, xóa cache/đánh dấu retry cho HWND đó và kết thúc HDWP hợp lệ nếu API cho phép.

### WM-12 — P2 — Insets hard-coded clamp ±24 không scale theo DPI
- **Vị trí:** `src/wm/win32/window_query.rs:141-163`, `invisible_frame_insets`.
- **Nguyên nhân:** Insets lấy hiệu `GetWindowRect`/DWM frame rồi clamp cố định `-24..24`; ở DPI >100% hoặc custom frame lớn hơn, inset bị cắt, dẫn đến sai kích thước/offset khi đặt cửa sổ và sai min-track conversion.
- **Tái hiện:** Dùng cửa sổ có invisible resize frame trên monitor 150–200% DPI hoặc mixed-DPI, chuyển qua monitor khác.
- **Sửa tối thiểu:** Tính inset theo DPI/window awareness thực tế (hoặc dùng chênh lệch đo được không clamp cố định); kiểm tra lại khi DPI thay đổi.

### WM-13 — P2 — `EVENT_SYSTEM_MOVESIZEEND` không kiểm tra monitor chuyển đến / DPI context
- **Vị trí:** `src/wm/win32/events.rs:34-51`, `EVENT_SYSTEM_MOVESIZEEND`; `src/wm/tree/monitors.rs:164-175`, `monitor_idx_for_rect`.
- **Nguyên nhân:** Floating window chỉ cập nhật rect; tiled window luôn snap về cell cũ. Không đổi `workspace.monitor_id` theo monitor đích sau drag. Điểm giữa nằm ngoài mọi monitor thì fallback focused monitor, không phải monitor gần nhất. Kéo cửa sổ sang monitor khác vì vậy có thể bật về monitor cũ hoặc workspace khác với ý định.
- **Tái hiện:** Kéo floating/tiled window sang monitor thứ hai (đặc biệt negative-coordinate monitor), thả và quan sát workspace/placement.
- **Sửa tối thiểu:** Khi move kết thúc, xác định monitor đích theo vùng giao nhau/điểm gần nhất; cập nhật workspace/monitor theo chính sách rõ ràng rồi relayout. Giữ tọa độ signed `i32`.

### WM-14 — P2 — Display topology đổi có thể giữ layout/rect cũ trong lúc monitor list rỗng
- **Vị trí:** `src/wm/win32/commands.rs:82-90`, `DisplayChanged`; `src/wm/tree/monitors.rs:12-14`, `sync_monitors`.
- **Nguyên nhân:** `sync_monitors` bỏ qua danh sách monitor rỗng; WM giữ topology cũ và tiếp tục layout theo tọa độ/monitor đã detach. `DisplayChanged` không retry khi `enum_monitors` tạm thời trả rỗng.
- **Tái hiện:** Rút/cắm dock hoặc đổi display mode đúng lúc hệ thống trả snapshot rỗng/tạm thời không ổn định.
- **Sửa tối thiểu:** Retry/coalesce display enumeration trước khi commit topology; nếu thật sự không còn monitor, dùng fallback an toàn thay vì giữ geometry stale.

## 5. Eligibility và `rules.rs`

### WM-15 — P1 — IME/host thiếu tên process whitelist có thể bị tiling
- **Vị trí:** `src/wm/rules.rs:154-203`, `legacy_action`; `src/wm/win32/helpers.rs:40-59`, `evaluate_window_eligibility`.
- **Nguyên nhân:** IME chỉ ignore một tập process cụ thể (UniKey/EVKey/TextInputHost và một số shell host); eligibility không có phân loại theo role/accessibility. IME candidate do process/class khác tạo ra lọt qua và bị tile nếu top-level, visible, không owned/toolwindow.
- **Tái hiện:** Bật IME/keyboard candidate UI của provider ngoài danh sách, khi candidate HWND là top-level không owned.
- **Sửa tối thiểu:** Thêm rule theo class/process đã xác minh cho provider bị ảnh hưởng; tránh blacklist class chung nếu có thể là cửa sổ app bình thường.

### WM-16 — P1 — Owned top-level app dialog bị loại trừ hoàn toàn
- **Vị trí:** `src/wm/win32/helpers.rs:25-33`, `evaluate_window_eligibility`; `src/wm/rules.rs:220-235`, rule dialog chỉ bao phủ Explorer/Office.
- **Nguyên nhân:** Owned HWND bị loại trước khi `rules.rs` chạy trừ `WS_EX_APPWINDOW`; nhiều app modal/dialog top-level hợp lệ không có flag đó, kể cả không thuộc Explorer/Office.
- **Tái hiện:** Mở file picker/confirm dialog của app bất kỳ và kích hoạt khi owner không ở workspace đang hiển thị.
- **Sửa tối thiểu:** Thay loại trừ blanket bằng phân loại dialog/owner-aware, không đưa tooltips/dropdowns vào tree.

### WM-17 — P2 — Tool window dạng app window có thể thành false positive
- **Vị trí:** `src/wm/win32/helpers.rs:25-33`, `evaluate_window_eligibility`.
- **Nguyên nhân:** `WS_EX_TOOLWINDOW` chỉ bị loại nếu không có `WS_EX_APPWINDOW`; tool palette/utility có cả hai flag sẽ được quản lý. Tên process/class không có rule chung đủ để chặn trường hợp này.
- **Tái hiện:** App tạo tool palette top-level với cả `WS_EX_TOOLWINDOW | WS_EX_APPWINDOW` và kích hoạt show/foreground.
- **Sửa tối thiểu:** Quyết định theo role/explicit user rule; mặc định loại tool window trừ khi rule người dùng chủ động include.

### WM-18 — P2 — Dropdown/tooltip không owned và không toolwindow có thể lọt vào tiling
- **Vị trí:** `src/wm/win32/helpers.rs:14-33,57-68`, `evaluate_window_eligibility`; `src/wm/rules.rs:183-218`.
- **Nguyên nhân:** Bộ lọc chủ yếu dựa vào `WS_CHILD`, `WS_EX_TOOLWINDOW`, owner, topmost và kích thước 40x40. Popup/dropdown/tooltip không mang các flag đó, hoặc lớn hơn ngưỡng, sẽ bị coi là app window; chỉ một số class shell/PiP cụ thể bị ignore.
- **Tái hiện:** App tạo popup top-level không-owned/no-toolwindow có kích thước ít nhất 40x40.
- **Sửa tối thiểu:** Bổ sung role/class heuristics hẹp hoặc rule cấu hình cho các class tái hiện; không loại mọi popup theo kích thước đơn thuần.

### WM-19 — P2 — PiP detection phụ thuộc title/class cứng
- **Vị trí:** `src/wm/rules.rs:206-211`, `legacy_action`.
- **Nguyên nhân:** Chỉ nhận `Chrome_WidgetWin_1`/`MozillaDialogClass` khi title chứa đúng cụm tiếng Anh picture-in-picture. PiP đổi class/title, bản địa hóa hoặc title trống sẽ bị tiling.
- **Tái hiện:** Dùng Chromium/Firefox build hoặc locale tạo PiP với title khác/ẩn, rồi để eligibility đánh giá.
- **Sửa tối thiểu:** Bổ sung nhận diện dựa trên class/role/known process-version cụ thể, hoặc cung cấp rule cấu hình; đừng dựa duy nhất vào chuỗi title.

### WM-20 — P2 — `ApplicationFrameHost` title heuristic gây cả false positive và false negative
- **Vị trí:** `src/wm/rules.rs:251-255`, `legacy_action`.
- **Nguyên nhân:** Chỉ đưa `ApplicationFrameHost` thành floating khi title chứa `Calculator`/`Settings`; app UWP khác bị tiling, còn cửa sổ bất kỳ mang title đó bị floating. Host UWP có thể đổi title/class/owner trong lifecycle.
- **Tái hiện:** Mở UWP app ngoài Calculator/Settings; hoặc host window/title bị đổi khi suspend/resume.
- **Sửa tối thiểu:** Dùng identity/class cụ thể đã xác minh hoặc user rules, không suy luận loại app chỉ từ substring title.

## Kiểm tra đã audit sạch

- `winevent_proc` lọc `OBJID_WINDOW`, `CHILDID_SELF` và null HWND trước khi dispatch (`src/wm/win32/mod.rs:153-172`); không thấy lỗi lọc callback trong phạm vi này.
- `EVENT_OBJECT_DESTROY` xóa `last_placed_rects`, bỏ hidden marker và gọi relayout khi window còn trong tree (`events.rs:227-234`); lỗi được ghi ở WM-06 là nhánh ledger không đổi tree.
- `apply_layout` bỏ qua HWND không còn `IsWindow`, và không đưa `ignored_uipi` vào placement/hide (`layout_apply.rs:185-189,349-355`).
- `rect_to_wm` giữ nguyên tọa độ signed `i32` (`window_query.rs:39-46`); không phát hiện cast unsigned làm sai negative monitor coordinates trong các file đã đọc.
- `sync_monitors` giữ monitor focus theo ID và gán workspace về primary khi monitor bị tháo (`tree/monitors.rs:16-50,132-152`); lỗi còn lại là snapshot topology rỗng/transition được nêu WM-14.
- `0 Desk` giữ focused HWND rỗng khi bật và các đường thoát desk kiểm tra `any_monitor_on_desk()` (`tree/desktop.rs:28-45,110-149`; `tree/mod.rs:149-165,326-343`); không phát hiện lỗi guard desk trong các đường đã kiểm tra.
- Các class shell/FrostBar, một số Office secondary windows và PiP kiểu phổ biến có rule ignore; đây là coverage hữu ích nhưng chưa đủ tổng quát (WM-15–20).

## Ghi chú xác nhận

Đây là kiểm toán tĩnh, không chạy repro trên máy Windows và không xác minh trực tiếp PID/window tree của Telegram hoặc WinUI3. Các tình huống được user xác nhận được giữ nguyên làm trigger/triệu chứng, không suy diễn thêm dữ liệu runtime. Các đề xuất fix là hướng tối thiểu; cần test trên Windows với mixed DPI, elevated/UIPI và Windows Terminal trước khi triển khai.
