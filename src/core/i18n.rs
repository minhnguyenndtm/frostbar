#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Vi,
}

impl Lang {
    pub const fn toggle(self) -> Self {
        match self {
            Self::En => Self::Vi,
            Self::Vi => Self::En,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }
}

pub struct Strings {
    pub ws_prev_tip: &'static str,
    pub wm_resume_tip: &'static str,
    pub mode_exit_tip: &'static str,
    pub tiling_toggle_tip: &'static str,
    pub more_windows_tip: &'static str,
    pub minimized_tag: &'static str,
    pub audio_playing_tag: &'static str,
    pub open_calendar_tip: &'static str,
    pub media_prev_tip: &'static str,
    pub media_pause_tip: &'static str,
    pub media_play_tip: &'static str,
    pub media_next_tip: &'static str,
    pub media_open_tip: &'static str,
    pub media_shuffle_tip: &'static str,
    pub media_repeat_tip: &'static str,
    pub media_no_media: &'static str,
    pub media_seek_tip: &'static str,
    pub media_hint: &'static str,
    pub bt_on_tip: &'static str,
    pub bt_off_tip: &'static str,
    pub bt_toggle_tip: &'static str,
    pub wallpapers_tip: &'static str,
    pub control_tip: &'static str,
    pub notif_tip: &'static str,
    pub tray_collapse_tip: &'static str,
    pub cpu_tip: &'static str,
    pub gpu_tip: &'static str,
    pub vol_tip: &'static str,
    pub app_fallback: &'static str,
    pub today: &'static str,
    pub dow_headers: [&'static str; 7],
    pub cal_notes_empty: &'static str,
    pub cal_notes_placeholder: &'static str,
    pub cal_note_add_tip: &'static str,
    pub cal_note_delete_tip: &'static str,
    pub cal_nav_hint: &'static str,
    pub control_title: &'static str,
    pub quick_controls: &'static str,
    pub dnd: &'static str,
    pub caffeine: &'static str,
    pub caffeine_tip: &'static str,
    pub dark: &'static str,
    pub light: &'static str,
    pub screenshot: &'static str,
    pub notifications: &'static str,
    pub settings: &'static str,
    pub windows_mode: &'static str,
    pub bt_status_on: &'static str,
    pub bt_status_off: &'static str,
    pub bt_label: &'static str,
    pub brightness_label: &'static str,
    pub playback_label: &'static str,
    pub mic_label: &'static str,
    pub power_plan_label: &'static str,
    pub power_section: &'static str,
    pub lock: &'static str,
    pub sleep: &'static str,
    pub restart: &'static str,
    pub shutdown: &'static str,
    pub confirm: &'static str,
    pub sys_tab_perf: &'static str,
    pub sys_tab_gpu: &'static str,
    pub sys_tab_storage: &'static str,
    pub gpu_unavailable: &'static str,
    pub sys_title: &'static str,
    pub no_windows: &'static str,
    pub sys_search_placeholder: &'static str,
    pub sys_no_matches: &'static str,
    pub sys_hint: &'static str,
    pub wp_all: &'static str,
    pub wp_uploads: &'static str,
    pub wp_upload_tip: &'static str,
    pub wp_upload_btn: &'static str,
    pub wp_search_placeholder: &'static str,
    pub wp_empty_hint: &'static str,
    pub wp_uploads_empty_hint: &'static str,
    pub wp_nav_hint: &'static str,
    pub wp_search_hint: &'static str,
    pub palette_placeholder: &'static str,
    pub palette_empty: &'static str,
    pub palette_hint: &'static str,
    pub switcher_hint: &'static str,
    pub palette_mode_all: &'static str,
    pub palette_mode_win: &'static str,
    pub palette_mode_cmd: &'static str,
    pub palette_mode_ws: &'static str,
    pub palette_mode_shell: &'static str,
    pub palette_mode_calc: &'static str,
    pub palette_mode_clip: &'static str,
    pub palette_mode_web: &'static str,
    pub palette_mode_settings: &'static str,
    pub palette_confirm_hint: &'static str,
    pub palette_rename_workspace: &'static str,
    pub palette_clear_workspace_name: &'static str,
    pub toast_recycle_emptied: &'static str,
    pub toast_bt_on: &'static str,
    pub toast_bt_off: &'static str,
    pub toast_bt_err: &'static str,
    pub toast_bt_missing: &'static str,
    pub toast_dnd_on: &'static str,
    pub toast_dnd_off: &'static str,
    pub toast_theme: &'static str,
    pub toast_theme_applied: &'static str,
    pub toast_wp_missing: &'static str,
    pub toast_wp_webp_err: &'static str,
    pub toast_wp_png_err: &'static str,
    pub toast_wp_api_err: &'static str,
    pub toast_wp_upload_err: &'static str,
    pub toast_font_missing: &'static str,
    pub toast_cfg_reloaded: &'static str,
    pub toast_cfg_err: &'static str,
    pub toast_cfg_bad_keys: &'static str,
    pub toast_caffeine_on: &'static str,
    pub toast_caffeine_off: &'static str,
    pub toast_caffeine_err: &'static str,
    pub toast_copied: &'static str,
    pub toast_color_err: &'static str,
    pub toast_clip_cleared: &'static str,
    pub toast_audio_switched: &'static str,
    pub tab_controls: &'static str,
    pub tab_mixer: &'static str,
    pub control_tab_hint: &'static str,
    pub mixer_empty: &'static str,
    pub mixer_hint: &'static str,
    pub cheatsheet_title: &'static str,
    pub cheatsheet_hint: &'static str,
    pub cheatsheet_unbound: &'static str,
    pub cheatsheet_search_placeholder: &'static str,
    pub cheatsheet_empty: &'static str,
    pub overview_search_placeholder: &'static str,
    pub overview_search_active_placeholder: &'static str,
    pub overview_no_matches: &'static str,
    pub overview_hint: &'static str,
    pub overview_search_hint: &'static str,
    pub notes_title: &'static str,
    pub notes_placeholder: &'static str,
    pub notes_hint: &'static str,
    pub notes_search_placeholder: &'static str,
    pub notes_search_hint: &'static str,
    pub notes_copy: &'static str,
    pub notes_saved: &'static str,
    pub notes_unsaved: &'static str,
    pub notes_save_err: &'static str,
    pub clip_title: &'static str,
    pub clip_search_placeholder: &'static str,
    pub clip_clear: &'static str,
    pub clip_empty: &'static str,
    pub clip_no_matches: &'static str,
    pub clip_disabled_hint: &'static str,
    pub clip_hint: &'static str,
    pub osd_muted: &'static str,
    pub osd_mic_muted: &'static str,
    pub osd_mic_live: &'static str,
    pub no_mic_device: &'static str,
    pub settings_title: &'static str,
    pub settings_tab_general: &'static str,
    pub settings_tab_bar: &'static str,
    pub settings_tab_wm: &'static str,
    pub settings_hint: &'static str,
    pub toast_try_mode: &'static str,
    pub pinned_launch_tip: &'static str,
    pub pinned_running_hint: &'static str,
    pub pin_app_hint: &'static str,
    pub pomodoro_tip: &'static str,
    pub muted_short: &'static str,
    pub clip_color_badge: &'static str,
    pub opt_top: &'static str,
    pub opt_bottom: &'static str,
    pub opt_auto: &'static str,
}

static EN: Strings = Strings {
    ws_prev_tip: "Previous workspace (Alt+D)",
    wm_resume_tip: "Resume FrostWM",
    mode_exit_tip: "Exit binding mode",
    tiling_toggle_tip: "Toggle tiling direction (Alt+V)",
    more_windows_tip: "View all open windows",
    minimized_tag: "Minimized",
    audio_playing_tag: "Playing audio",
    open_calendar_tip: "Open calendar",
    media_prev_tip: "Previous track",
    media_pause_tip: "Pause",
    media_play_tip: "Play",
    media_next_tip: "Next track",
    media_open_tip: "Open media player",
    media_shuffle_tip: "Shuffle",
    media_repeat_tip: "Repeat",
    media_no_media: "No media playing",
    media_seek_tip: "Click or scroll (±5s) to seek",
    media_hint: "Space Play · ←→ Track · Shift+←→ ±5s · S/R",
    bt_on_tip: "Bluetooth: On",
    bt_off_tip: "Bluetooth: Off",
    bt_toggle_tip: "Toggle Bluetooth",
    wallpapers_tip: "Wallpapers (Alt+W)",
    control_tip: "Control Center",
    notif_tip: "Notifications (Win+A)",
    tray_collapse_tip: "Collapse system tray",
    cpu_tip: "CPU & open windows",
    gpu_tip: "GPU & open windows",
    vol_tip: "Click: Mute · Scroll: ±5%",
    app_fallback: "App",
    today: "Today",
    dow_headers: ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"],
    cal_notes_empty: "No notes for this day",
    cal_notes_placeholder: "Add note (Enter)...",
    cal_note_add_tip: "Add note",
    cal_note_delete_tip: "Delete note",
    cal_nav_hint: "↑↓←→ Day · PgUp/Dn Month · Home Today",
    control_title: "Control",
    quick_controls: "QUICK CONTROLS",
    dnd: "DND",
    caffeine: "Caffeine",
    caffeine_tip: "Caffeine on — click to allow sleep",
    dark: "Dark",
    light: "Light",
    screenshot: "Capture",
    notifications: "Alerts",
    settings: "Settings",
    windows_mode: "Windows",
    bt_status_on: "Bluetooth · On",
    bt_status_off: "Bluetooth · Off",
    bt_label: "Bluetooth",
    brightness_label: "DISPLAY BRIGHTNESS",
    playback_label: "OUTPUT DEVICE",
    mic_label: "MICROPHONE",
    power_plan_label: "POWER PLAN",
    power_section: "POWER (CLICK TWICE TO CONFIRM)",
    lock: "Lock",
    sleep: "Sleep",
    restart: "Reboot",
    shutdown: "Power",
    confirm: "Sure?",
    sys_tab_perf: "CPU & RAM",
    sys_tab_gpu: "GPU",
    sys_tab_storage: "Storage",
    gpu_unavailable: "No hardware GPU detected",
    sys_title: "System & Open Windows",
    no_windows: "No open windows",
    sys_search_placeholder: "Filter windows by title, app, or workspace...",
    sys_no_matches: "No matching windows",
    sys_hint: "Tab Switch · Type filter · ↑↓ Select · Enter Focus · Esc Clear/Close",
    wp_all: "All",
    wp_uploads: "Uploads",
    wp_upload_tip: "Upload images",
    wp_upload_btn: "Upload Images",
    wp_search_placeholder: "Search wallpapers...",
    wp_empty_hint: "No images found. Add .png, .jpg, or .webp files to:",
    wp_uploads_empty_hint: "No uploaded images yet. Files are saved to:",
    wp_nav_hint: "/ Search · ↑↓←→ Select · Home/End · Enter Apply · Esc",
    wp_search_hint: "Type to filter · ↑↓←→ Select · Enter Apply · Esc Clear",
    palette_placeholder: "Search apps, > cmd, # ws, $ set, ? web, ! run, = calc, @ clip",
    palette_empty: "No matching results",
    palette_hint: "↑↓ · Enter Run · ^⇧↵ Admin · ^O Folder · ^C Copy · Esc",
    switcher_hint:
        "Type filter · Tab/↑↓ Select · Ctrl+Tab Scope · Del/W Close · Enter Switch · Esc",
    palette_mode_all: "All",
    palette_mode_win: "Win",
    palette_mode_cmd: "Cmd",
    palette_mode_ws: "WS",
    palette_mode_shell: "Run",
    palette_mode_calc: "Calc",
    palette_mode_clip: "Clip",
    palette_mode_web: "Web",
    palette_mode_settings: "Set",
    palette_confirm_hint: "Press Enter again to confirm · Esc cancel",
    palette_rename_workspace: "Rename workspace",
    palette_clear_workspace_name: "Clear workspace name",
    toast_recycle_emptied: "Recycle Bin emptied",
    toast_bt_on: "Bluetooth enabled",
    toast_bt_off: "Bluetooth disabled",
    toast_bt_err: "Bluetooth error",
    toast_bt_missing: "Bluetooth adapter not found",
    toast_dnd_on: "Do Not Disturb on",
    toast_dnd_off: "Do Not Disturb off",
    toast_theme: "Theme toggled",
    toast_theme_applied: "Theme updated",
    toast_wp_missing: "Image file not found",
    toast_wp_webp_err: "Failed to decode WEBP",
    toast_wp_png_err: "Failed to save PNG",
    toast_wp_api_err: "Windows API failed to set wallpaper",
    toast_wp_upload_err: "Failed to upload wallpapers",
    toast_font_missing: "Nerd Font not found — install JetBrainsMono NF",
    toast_cfg_reloaded: "Config reloaded",
    toast_cfg_err: "Invalid config.json — kept previous settings",
    toast_cfg_bad_keys: "Config reloaded (some keybindings ignored)",
    toast_caffeine_on: "Caffeine on: display stays awake",
    toast_caffeine_off: "Caffeine off",
    toast_caffeine_err: "Caffeine failed",
    toast_copied: "Copied to clipboard",
    toast_color_err: "Failed to pick color",
    toast_clip_cleared: "Clipboard history cleared",
    toast_audio_switched: "Audio output switched",
    tab_controls: "Controls",
    tab_mixer: "Mixer",
    control_tab_hint: "Tab / 1-2 Switch tab · Esc Close",
    mixer_empty: "No active audio apps",
    mixer_hint: "Scroll: ±5% · Mid-click: Mute · Tab: Controls",
    cheatsheet_title: "Keybind Cheatsheet",
    cheatsheet_hint: "Type to filter · Alt+/ or Esc to close · Scroll to view all",
    cheatsheet_unbound: "unbound",
    cheatsheet_search_placeholder: "Filter shortcuts (e.g. alt+shift, focus, workspace)...",
    cheatsheet_empty: "No matching shortcuts",
    overview_search_placeholder: "Press / or Ctrl+F to filter windows or workspaces...",
    overview_search_active_placeholder: "Filter by title, app, workspace, or monitor...",
    overview_no_matches: "No matching windows or workspaces",
    overview_hint:
        "/ Filter · Arrows/Tab/HJKL: Navigate · Enter: Focus · Del: Close · 1-9: WS · Esc",
    overview_search_hint: "Type to filter · Arrows/Tab: Navigate · Enter: Focus · Esc: Clear",
    notes_title: "Quick Notes",
    notes_placeholder: "Start typing... (Vietnamese Telex IME supported)",
    notes_hint: "^F Find · ^↵ Check · ^S Save",
    notes_search_placeholder: "Find in notes...",
    notes_search_hint: "Enter/F3 Next · Shift Prev · Esc Done",
    notes_copy: "Copy",
    notes_saved: "Saved",
    notes_unsaved: "Saving…",
    notes_save_err: "Save failed",
    clip_title: "Clipboard History",
    clip_search_placeholder: "Filter clipboard entries...",
    clip_clear: "Clear",
    clip_empty: "No clipboard entries yet",
    clip_no_matches: "No matching entries",
    clip_disabled_hint: "Disabled — set \"clipboard_history\": true in config.json",
    clip_hint: "Enter/Click Paste · Ctrl+B Pin · Del Remove · Esc Close",
    osd_muted: "Muted",
    osd_mic_muted: "Mic Muted",
    osd_mic_live: "Mic Active",
    no_mic_device: "No microphone found",
    settings_title: "Quick Settings",
    settings_tab_general: "General",
    settings_tab_bar: "Bar Modules",
    settings_tab_wm: "Window Mgr",
    settings_hint: "1-3 / Tab Switch · ↑↓ / Scroll · Click Toggle · Esc Close",
    toast_try_mode: "Try mode (--try): taskbar kept, config & session read-only",
    pinned_launch_tip: "Click to launch · Right-click to unpin",
    pinned_running_hint: "Right-click to unpin",
    pin_app_hint: "Right-click to pin",
    pomodoro_tip: "Pomodoro: Click start/pause · Right-click reset",
    muted_short: "Mute",
    clip_color_badge: "COLOR",
    opt_top: "Top",
    opt_bottom: "Bottom",
    opt_auto: "Auto",
};

static VI: Strings = Strings {
    ws_prev_tip: "Workspace trước (Alt+D)",
    wm_resume_tip: "Tiếp tục FrostWM",
    mode_exit_tip: "Thoát chế độ",
    tiling_toggle_tip: "Đổi hướng tiling (Alt+V)",
    more_windows_tip: "Xem tất cả cửa sổ",
    minimized_tag: "Đang thu nhỏ",
    audio_playing_tag: "Đang phát âm thanh",
    open_calendar_tip: "Mở lịch",
    media_prev_tip: "Bài trước",
    media_pause_tip: "Tạm dừng",
    media_play_tip: "Phát",
    media_next_tip: "Bài tiếp",
    media_open_tip: "Mở trình phát media",
    media_shuffle_tip: "Trộn bài",
    media_repeat_tip: "Lặp lại",
    media_no_media: "Không có nhạc đang phát",
    media_seek_tip: "Click hoặc cuộn (±5s) để tua",
    media_hint: "Space Phát · ←→ Bài · Shift+←→ ±5s · S/R",
    bt_on_tip: "Bluetooth: Đang bật",
    bt_off_tip: "Bluetooth: Đang tắt",
    bt_toggle_tip: "Bật/tắt Bluetooth",
    wallpapers_tip: "Hình nền (Alt+W)",
    control_tip: "Trung tâm điều khiển",
    notif_tip: "Thông báo Windows (Win+A)",
    tray_collapse_tip: "Thu gọn khay hệ thống",
    cpu_tip: "CPU & danh sách cửa sổ",
    gpu_tip: "GPU & danh sách cửa sổ",
    vol_tip: "Click: Tắt tiếng · Cuộn: ±5%",
    app_fallback: "Ứng dụng",
    today: "Hôm nay",
    dow_headers: ["T2", "T3", "T4", "T5", "T6", "T7", "CN"],
    cal_notes_empty: "Chưa có ghi chú cho ngày này",
    cal_notes_placeholder: "Thêm ghi chú (Enter)...",
    cal_note_add_tip: "Thêm ghi chú",
    cal_note_delete_tip: "Xóa ghi chú",
    cal_nav_hint: "↑↓←→ Ngày · PgUp/Dn Tháng · Home Hôm nay",
    control_title: "Điều khiển",
    quick_controls: "ĐIỀU KHIỂN NHANH",
    dnd: "DND",
    caffeine: "Caffeine",
    caffeine_tip: "Đang chống ngủ — bấm để tắt",
    dark: "Tối",
    light: "Sáng",
    screenshot: "Chụp MH",
    notifications: "Thông báo",
    settings: "Cài đặt",
    windows_mode: "Windows",
    bt_status_on: "Bluetooth · Bật",
    bt_status_off: "Bluetooth · Tắt",
    bt_label: "Bluetooth",
    brightness_label: "ĐỘ SÁNG MÀN HÌNH LAPTOP",
    playback_label: "LOA / TAI NGHE",
    mic_label: "MICROPHONE",
    power_plan_label: "CHẾ ĐỘ NGUỒN",
    power_section: "NGUỒN (BẤM 2 LẦN ĐỂ XÁC NHẬN)",
    lock: "Khóa",
    sleep: "Ngủ",
    restart: "Khởi lại",
    shutdown: "Tắt",
    confirm: "Chắc?",
    sys_tab_perf: "CPU & RAM",
    sys_tab_gpu: "GPU",
    sys_tab_storage: "Dung lượng",
    gpu_unavailable: "Không phát hiện GPU phần cứng",
    sys_title: "Hệ thống & Cửa sổ đang mở",
    no_windows: "Không có cửa sổ nào đang mở",
    sys_search_placeholder: "Lọc cửa sổ theo tiêu đề, ứng dụng, workspace...",
    sys_no_matches: "Không có cửa sổ phù hợp",
    sys_hint: "Tab Đổi · Gõ lọc · ↑↓ Chọn · Enter Mở · Esc",
    wp_all: "Tất cả",
    wp_uploads: "Tải lên",
    wp_upload_tip: "Tải ảnh lên",
    wp_upload_btn: "Tải ảnh lên",
    wp_search_placeholder: "Tìm tên ảnh...",
    wp_empty_hint: "Không tìm thấy ảnh. Hãy thêm .png, .jpg, .webp vào:",
    wp_uploads_empty_hint: "Chưa có ảnh tải lên. Ảnh sẽ được lưu vào:",
    wp_nav_hint: "/ Tìm · ↑↓←→ Chọn · Home/End · Enter Áp dụng · Esc",
    wp_search_hint: "Gõ để lọc · ↑↓←→ Chọn · Enter Áp dụng · Esc Xóa lọc",
    palette_placeholder: "Tìm app, > lệnh, # ws, $ cài đặt, ? web, ! chạy, = tính, @ clip",
    palette_empty: "Không có kết quả phù hợp",
    palette_hint: "↑↓ · Enter Chạy · ^⇧↵ Admin · ^O Thư mục · ^C Chép · Esc",
    switcher_hint: "Gõ lọc · Tab/↑↓ Chọn · Ctrl+Tab Phạm vi · Del/W Đóng · Enter Chuyển · Esc",
    palette_mode_all: "Tất cả",
    palette_mode_win: "Cửa sổ",
    palette_mode_cmd: "Lệnh",
    palette_mode_ws: "WS",
    palette_mode_shell: "Chạy",
    palette_mode_calc: "Tính",
    palette_mode_clip: "Clip",
    palette_mode_web: "Web",
    palette_mode_settings: "Cài đặt",
    palette_confirm_hint: "Nhấn Enter lần nữa để xác nhận · Esc hủy",
    palette_rename_workspace: "Đổi tên workspace",
    palette_clear_workspace_name: "Xóa tên workspace",
    toast_recycle_emptied: "Đã dọn thùng rác",
    toast_bt_on: "Đã bật Bluetooth",
    toast_bt_off: "Đã tắt Bluetooth",
    toast_bt_err: "Bluetooth lỗi",
    toast_bt_missing: "Không tìm thấy Bluetooth",
    toast_dnd_on: "Đã bật DND",
    toast_dnd_off: "Đã tắt DND",
    toast_theme: "Đã đổi giao diện",
    toast_theme_applied: "Đã đổi giao diện",
    toast_wp_missing: "Không tìm thấy file ảnh",
    toast_wp_webp_err: "Lỗi đọc WEBP",
    toast_wp_png_err: "Lỗi chuyển PNG",
    toast_wp_api_err: "Windows API không đặt được hình nền",
    toast_wp_upload_err: "Lỗi tải hình nền lên",
    toast_font_missing: "Thiếu Nerd Font — hãy cài JetBrainsMono NF",
    toast_cfg_reloaded: "Đã tải lại cấu hình",
    toast_cfg_err: "config.json lỗi — giữ cấu hình cũ",
    toast_cfg_bad_keys: "Đã tải lại config (bỏ qua phím sai cú pháp)",
    toast_caffeine_on: "Đã bật chống ngủ màn hình",
    toast_caffeine_off: "Đã tắt chống ngủ",
    toast_caffeine_err: "Không bật được chống ngủ",
    toast_copied: "Đã sao chép",
    toast_color_err: "Không lấy được màu",
    toast_clip_cleared: "Đã xóa lịch sử clipboard",
    toast_audio_switched: "Đã đổi thiết bị âm thanh",
    tab_controls: "Điều khiển",
    tab_mixer: "Âm lượng",
    control_tab_hint: "Tab / 1-2 Đổi tab · Esc Đóng",
    mixer_empty: "Không có ứng dụng phát âm thanh",
    mixer_hint: "Cuộn ±5% · Giữa: Tắt tiếng · Tab: ĐK",
    cheatsheet_title: "Bảng phím tắt",
    cheatsheet_hint: "Gõ để lọc · Alt+/ hoặc Esc để đóng · Cuộn để xem hết",
    cheatsheet_unbound: "đã tắt",
    cheatsheet_search_placeholder: "Lọc phím tắt (vd: alt+shift, cửa sổ, workspace)...",
    cheatsheet_empty: "Không tìm thấy phím tắt phù hợp",
    overview_search_placeholder: "Nhấn / hoặc Ctrl+F để lọc cửa sổ hoặc workspace...",
    overview_search_active_placeholder: "Lọc theo tiêu đề, ứng dụng, workspace hoặc màn hình...",
    overview_no_matches: "Không có cửa sổ hoặc workspace phù hợp",
    overview_hint: "/ Lọc · Mũi tên/Tab/HJKL: Chọn · Enter: Mở · Del: Đóng · 1-9: WS · Esc",
    overview_search_hint: "Gõ để lọc · Mũi tên/Tab: Chọn · Enter: Mở · Esc: Xóa lọc",
    notes_title: "Ghi chú nhanh",
    notes_placeholder: "Nhập ghi chú... (Hỗ trợ gõ tiếng Việt Telex)",
    notes_hint: "^F Tìm · ^↵ Tick · ^S Lưu",
    notes_search_placeholder: "Tìm trong ghi chú...",
    notes_search_hint: "Enter/F3 Tiếp · Shift Trước · Esc Xong",
    notes_copy: "Chép",
    notes_saved: "Đã lưu",
    notes_unsaved: "Đang lưu…",
    notes_save_err: "Lỗi lưu",
    clip_title: "Lịch sử clipboard",
    clip_search_placeholder: "Lọc mục clipboard...",
    clip_clear: "Xóa hết",
    clip_empty: "Chưa có mục clipboard nào",
    clip_no_matches: "Không có mục phù hợp",
    clip_disabled_hint: "Đang tắt — bật \"clipboard_history\": true trong config.json",
    clip_hint: "Enter/Click Dán · Ctrl+B Ghim · Del Xóa · Esc Đóng",
    osd_muted: "Tắt tiếng",
    osd_mic_muted: "Đã tắt mic",
    osd_mic_live: "Đã bật mic",
    no_mic_device: "Không tìm thấy micro",
    settings_title: "Cài đặt nhanh",
    settings_tab_general: "Chung",
    settings_tab_bar: "Thanh Bar",
    settings_tab_wm: "Cửa sổ (WM)",
    settings_hint: "1-3 / Tab Đổi mục · ↑↓ / Cuộn · Click Bật/tắt · Esc Đóng",
    toast_try_mode: "Chế độ thử (--try): giữ taskbar, không ghi config/session",
    pinned_launch_tip: "Click để mở · Chuột phải để bỏ ghim",
    pinned_running_hint: "Chuột phải để bỏ ghim",
    pin_app_hint: "Chuột phải để ghim",
    pomodoro_tip: "Pomodoro: Click chạy/dừng · Chuột phải đặt lại",
    muted_short: "Tắt",
    clip_color_badge: "MÀU",
    opt_top: "Trên",
    opt_bottom: "Dưới",
    opt_auto: "Tự động",
};

pub fn strings(lang: Lang) -> &'static Strings {
    match lang {
        Lang::En => &EN,
        Lang::Vi => &VI,
    }
}

pub fn dow_short(lang: Lang, w_day_of_week: u16) -> &'static str {
    match lang {
        Lang::En => match w_day_of_week {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            6 => "Sat",
            _ => "",
        },
        Lang::Vi => match w_day_of_week {
            0 => "CN",
            1 => "T2",
            2 => "T3",
            3 => "T4",
            4 => "T5",
            5 => "T6",
            6 => "T7",
            _ => "",
        },
    }
}

pub fn dow_long(lang: Lang, w_day_of_week: u16) -> &'static str {
    match lang {
        Lang::En => match w_day_of_week {
            0 => "Sunday",
            1 => "Monday",
            2 => "Tuesday",
            3 => "Wednesday",
            4 => "Thursday",
            5 => "Friday",
            6 => "Saturday",
            _ => "",
        },
        Lang::Vi => match w_day_of_week {
            0 => "Chủ nhật",
            1 => "Thứ hai",
            2 => "Thứ ba",
            3 => "Thứ tư",
            4 => "Thứ năm",
            5 => "Thứ sáu",
            6 => "Thứ bảy",
            _ => "",
        },
    }
}

pub fn format_date_long(lang: Lang, dow: u16, day: u16, month: u16, year: u16) -> String {
    const EN_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    match lang {
        Lang::En => {
            let m = EN_MONTHS
                .get(month.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("");
            format!("{}, {} {:02}, {}", dow_long(lang, dow), m, day, year)
        }
        Lang::Vi => format!(
            "{}, {:02} tháng {}, {}",
            dow_long(lang, dow),
            day,
            month,
            year
        ),
    }
}

pub fn format_month_year(lang: Lang, month: u32, year: i32) -> String {
    const EN_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    match lang {
        Lang::En => {
            let m = EN_MONTHS
                .get(month.saturating_sub(1) as usize)
                .copied()
                .unwrap_or("");
            format!("{m} {year}")
        }
        Lang::Vi => format!("Tháng {month}, {year}"),
    }
}

pub fn format_open_windows(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En => format!("OPEN WINDOWS ({count})"),
        Lang::Vi => format!("CỬA SỔ ĐANG MỞ ({count})"),
    }
}

pub fn format_storage_header(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En => format!("STORAGE ({count})"),
        Lang::Vi => format!("Ổ ĐĨA ({count})"),
    }
}

pub fn format_cal_notes_count(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En => {
            if count == 1 {
                "1 note".into()
            } else {
                format!("{count} notes")
            }
        }
        Lang::Vi => format!("{count} ghi chú"),
    }
}

pub fn format_notes_stats(lang: Lang, lines: usize, chars: usize) -> String {
    match lang {
        Lang::En => format!(
            "{lines} {} · {chars} {}",
            if lines == 1 { "line" } else { "lines" },
            if chars == 1 { "char" } else { "chars" },
        ),
        Lang::Vi => format!("{lines} dòng · {chars} ký tự"),
    }
}

pub fn format_wp_title(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En => format!("Wallpapers ({count})"),
        Lang::Vi => format!("Hình nền ({count} ảnh)"),
    }
}

pub fn format_load_more(lang: Lang, rem: usize) -> String {
    match lang {
        Lang::En => format!("Load more ({rem} remaining)"),
        Lang::Vi => format!("Xem thêm ({rem} ảnh còn lại)"),
    }
}

pub fn format_tray_tip(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En => format!("System tray ({count})"),
        Lang::Vi => format!("Khay hệ thống ({count})"),
    }
}

pub fn format_wp_applied(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Wallpaper set: {name}"),
        Lang::Vi => format!("Đã đổi hình nền: {name}"),
    }
}

pub fn format_wp_uploaded(lang: Lang, count: usize) -> String {
    match lang {
        Lang::En if count == 1 => "Uploaded 1 wallpaper".into(),
        Lang::En => format!("Uploaded {count} wallpapers"),
        Lang::Vi => format!("Đã tải lên {count} hình nền"),
    }
}

pub fn format_color_picked(lang: Lang, color: &str) -> String {
    match lang {
        Lang::En => format!("Copied color: {color}"),
        Lang::Vi => format!("Đã chép màu: {color}"),
    }
}

pub fn format_audio_switched(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Audio output: {name}"),
        Lang::Vi => format!("Đã chuyển loa: {name}"),
    }
}

pub fn audio_mute_msg(lang: Lang, muted: bool) -> &'static str {
    match (lang, muted) {
        (Lang::En, true) => "Audio muted",
        (Lang::En, false) => "Audio unmuted",
        (Lang::Vi, true) => "Đã tắt tiếng",
        (Lang::Vi, false) => "Đã bật tiếng",
    }
}

pub fn audio_mic_mute_msg(lang: Lang, muted: bool) -> &'static str {
    match (lang, muted) {
        (Lang::En, true) => "Mic muted",
        (Lang::En, false) => "Mic unmuted",
        (Lang::Vi, true) => "Đã tắt micro",
        (Lang::Vi, false) => "Đã bật lại micro",
    }
}

pub fn audio_single_output_msg(lang: Lang) -> &'static str {
    match lang {
        Lang::En => "No other audio output",
        Lang::Vi => "Không có thiết bị âm thanh khác",
    }
}

pub fn format_layout_saved(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Layout saved: {name}"),
        Lang::Vi => format!("Đã lưu bố cục: {name}"),
    }
}

pub fn format_layout_loaded(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Layout loaded: {name}"),
        Lang::Vi => format!("Đã tải bố cục: {name}"),
    }
}

pub fn format_layout_missing(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Layout not found: {name}"),
        Lang::Vi => format!("Không tìm thấy bố cục: {name}"),
    }
}

pub fn format_layout_save_err(lang: Lang, name: &str) -> String {
    match lang {
        Lang::En => format!("Failed to save layout: {name}"),
        Lang::Vi => format!("Lỗi lưu bố cục: {name}"),
    }
}

pub fn format_rule_saved(lang: Lang, target: &str, updated: bool) -> String {
    match (lang, updated) {
        (Lang::En, false) => format!("Rule added: {target}"),
        (Lang::En, true) => format!("Rule updated: {target}"),
        (Lang::Vi, false) => format!("Đã thêm rule: {target}"),
        (Lang::Vi, true) => format!("Đã cập nhật rule: {target}"),
    }
}

pub fn format_rule_save_err(lang: Lang, reason: &str) -> String {
    match lang {
        Lang::En => format!("Failed to save rule: {reason}"),
        Lang::Vi => format!("Lỗi lưu rule: {reason}"),
    }
}

pub fn format_net_speed(bps: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = 1024.0 * 1024.0;
    if bps < 1024 {
        format!("{bps} B/s")
    } else if bps < 1024 * 1024 {
        format!("{:.1} KB/s", bps as f64 / KIB)
    } else {
        format!("{:.1} MB/s", bps as f64 / MIB)
    }
}

pub fn format_battery_remaining(lang: Lang, secs: u32) -> String {
    let total_mins = (secs / 60).max(1);
    let hours = total_mins / 60;
    let mins = total_mins % 60;
    match (lang, hours) {
        (Lang::En, 0) => format!("{mins}m"),
        (Lang::En, h) => format!("{h}h {mins}m"),
        (Lang::Vi, 0) => format!("{mins}p"),
        (Lang::Vi, h) => format!("{h}g {mins}p"),
    }
}

pub fn format_net_tooltip(
    lang: Lang,
    kind: crate::core::state::NetworkKind,
    ssid: &str,
    wifi_signal: u8,
    rx_bps: u64,
    tx_bps: u64,
) -> String {
    use crate::core::state::NetworkKind;
    let label = match kind {
        NetworkKind::Offline => {
            return match lang {
                Lang::En => "Offline".into(),
                Lang::Vi => "Ngoại tuyến".into(),
            }
        }
        NetworkKind::Ethernet => "Ethernet".into(),
        NetworkKind::Vpn => "VPN".into(),
        NetworkKind::Wifi => {
            if !ssid.is_empty() {
                format!("{ssid} ({wifi_signal}%)")
            } else {
                format!("Wi-Fi ({wifi_signal}%)")
            }
        }
    };
    format!(
        "{label} · ↓ {}  ↑ {}",
        format_net_speed(rx_bps),
        format_net_speed(tx_bps)
    )
}

pub fn format_pinned_toast(lang: Lang, label: &str, pinned: bool) -> String {
    match (lang, pinned) {
        (Lang::En, true) => format!("Pinned to bar: {label}"),
        (Lang::En, false) => format!("Unpinned from bar: {label}"),
        (Lang::Vi, true) => format!("Đã ghim lên bar: {label}"),
        (Lang::Vi, false) => format!("Đã bỏ ghim: {label}"),
    }
}

pub fn format_privacy_tooltip(lang: Lang, is_camera: bool, apps: &[String]) -> String {
    let prefix = match (lang, is_camera) {
        (Lang::En, false) => "Mic in use",
        (Lang::En, true) => "Camera in use",
        (Lang::Vi, false) => "Mic đang dùng",
        (Lang::Vi, true) => "Camera đang dùng",
    };
    if apps.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}: {}", apps.join(", "))
    }
}

pub fn format_mic_bar_tooltip(
    lang: Lang,
    mic_in_use: bool,
    mic_muted: bool,
    apps: &[String],
) -> String {
    match (lang, mic_in_use, mic_muted) {
        (Lang::En, false, true) => "Mic muted · Click to unmute · Right-click: Privacy".to_string(),
        (Lang::Vi, false, true) => {
            "Micro đang tắt · Nhấn để bật · Chuột phải: Quyền riêng tư".to_string()
        }
        (Lang::En, true, true) => {
            if apps.is_empty() {
                "Mic muted (in use) · Click to unmute · Right-click: Privacy".to_string()
            } else {
                format!(
                    "Mic muted (in use: {}) · Click to unmute · Right-click: Privacy",
                    apps.join(", ")
                )
            }
        }
        (Lang::Vi, true, true) => {
            if apps.is_empty() {
                "Micro đang tắt (đang dùng) · Nhấn để bật · Chuột phải: Quyền riêng tư".to_string()
            } else {
                format!(
                    "Micro đang tắt (đang dùng: {}) · Nhấn để bật · Chuột phải: Quyền riêng tư",
                    apps.join(", ")
                )
            }
        }
        (Lang::En, _, false) => format!(
            "{} · Click: Mute · Right-click: Privacy",
            format_privacy_tooltip(lang, false, apps)
        ),
        (Lang::Vi, _, false) => format!(
            "{} · Nhấn: Tắt mic · Chuột phải: Quyền riêng tư",
            format_privacy_tooltip(lang, false, apps)
        ),
    }
}

pub fn format_battery_tooltip(
    lang: Lang,
    pct: u8,
    is_charging: bool,
    secs_left: Option<u32>,
) -> String {
    match lang {
        Lang::En => {
            if is_charging {
                format!("Battery {pct}% · Charging")
            } else if let Some(secs) = secs_left {
                format!(
                    "Battery {pct}% · {} left",
                    format_battery_remaining(lang, secs)
                )
            } else {
                format!("Battery {pct}%")
            }
        }
        Lang::Vi => {
            if is_charging {
                format!("Pin {pct}% · Đang sạc")
            } else if let Some(secs) = secs_left {
                format!("Pin {pct}% · Còn {}", format_battery_remaining(lang, secs))
            } else {
                format!("Pin {pct}%")
            }
        }
    }
}
