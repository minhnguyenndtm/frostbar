// Nerd Font v3 glyphs (verified against installed JetBrainsMono NF by unit test)
pub const SWAP_H: &str = "\u{F04E1}";
pub const SWAP_V: &str = "\u{F04E2}";
pub const CLOCK: &str = "\u{F0150}";
pub const PREV: &str = "\u{F04AE}";
pub const NEXT: &str = "\u{F04AD}";
pub const PLAY: &str = "\u{F040A}";
pub const PAUSE: &str = "\u{F03E4}";
pub const VOL_OFF: &str = "\u{F0581}";
pub const VOL_LOW: &str = "\u{F057F}";
pub const VOL_MED: &str = "\u{F0580}";
pub const VOL_HIGH: &str = "\u{F057E}";
pub const ETHERNET: &str = "\u{F0200}";
pub const VPN: &str = "\u{F0CC4}";
pub const WIFI_4: &str = "\u{F0928}";
pub const WIFI_3: &str = "\u{F0925}";
pub const WIFI_2: &str = "\u{F0922}";
pub const WIFI_1: &str = "\u{F091F}";
pub const WIFI_0: &str = "\u{F092B}";
pub const WIFI_OFF: &str = "\u{F092E}";
pub const CPU: &str = "\u{F4BC}";
pub const RAM: &str = "\u{F035B}";
pub const GPU: &str = "\u{F061A}";
pub const BOLT: &str = "\u{F140B}";
pub const BAT_4: &str = "\u{F240}";
pub const BAT_3: &str = "\u{F241}";
pub const BAT_2: &str = "\u{F242}";
pub const BAT_1: &str = "\u{F243}";
pub const BAT_0: &str = "\u{F244}";
pub const CHEV_L: &str = "\u{F0141}";
pub const CHEV_R: &str = "\u{F0142}";
pub const BT: &str = "\u{F00AF}";
pub const BT_OFF: &str = "\u{F00B2}";
pub const BT_MOUSE: &str = "\u{F037D}";
pub const BT_KEYB: &str = "\u{F030C}";
pub const BT_HEAD: &str = "\u{F02CB}";
pub const BT_SPEAK: &str = "\u{F04C3}";
pub const BT_GAME: &str = "\u{F0297}";
pub const BT_PHONE: &str = "\u{F011C}";

pub const fn bt_device_icon(kind: crate::core::state::BtDeviceKind) -> &'static str {
    use crate::core::state::BtDeviceKind;
    match kind {
        BtDeviceKind::Mouse => BT_MOUSE,
        BtDeviceKind::Keyboard => BT_KEYB,
        BtDeviceKind::Headphones => BT_HEAD,
        BtDeviceKind::Speaker => BT_SPEAK,
        BtDeviceKind::Gamepad => BT_GAME,
        BtDeviceKind::Phone => BT_PHONE,
        BtDeviceKind::Other => BT,
    }
}
pub const IMG: &str = "\u{F02EB}";
pub const UPLOAD: &str = "\u{F0552}";
pub const TUNE: &str = "\u{F1542}";
pub const BELL: &str = "\u{F009C}";
pub const BELL_OFF: &str = "\u{F0A91}";
pub const COFFEE: &str = "\u{F0176}";
pub const CLOSE: &str = "\u{F0156}";
pub const REFRESH: &str = "\u{F0450}";
pub const MOON: &str = "\u{F0594}";
pub const SUN: &str = "\u{F05A8}";
pub const CROP: &str = "\u{F019E}";
pub const COG: &str = "\u{F08BB}";
pub const WIN: &str = "\u{F05B3}";
pub const BRIGHT: &str = "\u{F00DF}";
pub const MIC: &str = "\u{F036C}";
pub const MIC_OFF: &str = "\u{F036D}";
pub const CHECK_CIRCLE: &str = "\u{F05E0}";
pub const CIRCLE_O: &str = "\u{F0766}";
pub const LOCK: &str = "\u{F0341}";
pub const SLEEP: &str = "\u{F0904}";
pub const RESTART: &str = "\u{F0709}";
pub const POWER: &str = "\u{F0425}";
pub const CHEV_DOWN: &str = "\u{F0140}";
pub const APP_WEB: &str = "\u{F059F}";
pub const APP_TERM: &str = "\u{F018D}";
pub const APP_CODE: &str = "\u{F0174}";
pub const APP_CHAT: &str = "\u{F0361}";
pub const APP_MUSIC: &str = "\u{F075A}";
pub const APP_FOLDER: &str = "\u{F024B}";
pub const APP_VIDEO: &str = "\u{F0567}";
pub const APP_MAIL: &str = "\u{F01EE}";
pub const APP_DOC: &str = "\u{F0219}";
pub const APP_DEFAULT: &str = "\u{F05AF}";

pub const ALL: &[(&str, &str)] = &[
    ("SWAP_H", SWAP_H),
    ("SWAP_V", SWAP_V),
    ("CLOCK", CLOCK),
    ("PREV", PREV),
    ("NEXT", NEXT),
    ("PLAY", PLAY),
    ("PAUSE", PAUSE),
    ("VOL_OFF", VOL_OFF),
    ("VOL_LOW", VOL_LOW),
    ("VOL_MED", VOL_MED),
    ("VOL_HIGH", VOL_HIGH),
    ("ETHERNET", ETHERNET),
    ("VPN", VPN),
    ("WIFI_4", WIFI_4),
    ("WIFI_3", WIFI_3),
    ("WIFI_2", WIFI_2),
    ("WIFI_1", WIFI_1),
    ("WIFI_0", WIFI_0),
    ("WIFI_OFF", WIFI_OFF),
    ("CPU", CPU),
    ("RAM", RAM),
    ("GPU", GPU),
    ("BOLT", BOLT),
    ("BAT_4", BAT_4),
    ("BAT_3", BAT_3),
    ("BAT_2", BAT_2),
    ("BAT_1", BAT_1),
    ("BAT_0", BAT_0),
    ("CHEV_L", CHEV_L),
    ("CHEV_R", CHEV_R),
    ("BT", BT),
    ("BT_OFF", BT_OFF),
    ("BT_MOUSE", BT_MOUSE),
    ("BT_KEYB", BT_KEYB),
    ("BT_HEAD", BT_HEAD),
    ("BT_SPEAK", BT_SPEAK),
    ("BT_GAME", BT_GAME),
    ("BT_PHONE", BT_PHONE),
    ("IMG", IMG),
    ("UPLOAD", UPLOAD),
    ("TUNE", TUNE),
    ("BELL", BELL),
    ("BELL_OFF", BELL_OFF),
    ("COFFEE", COFFEE),
    ("CLOSE", CLOSE),
    ("REFRESH", REFRESH),
    ("MOON", MOON),
    ("SUN", SUN),
    ("CROP", CROP),
    ("COG", COG),
    ("WIN", WIN),
    ("BRIGHT", BRIGHT),
    ("MIC", MIC),
    ("MIC_OFF", MIC_OFF),
    ("CHECK_CIRCLE", CHECK_CIRCLE),
    ("CIRCLE_O", CIRCLE_O),
    ("LOCK", LOCK),
    ("SLEEP", SLEEP),
    ("RESTART", RESTART),
    ("POWER", POWER),
    ("CHEV_DOWN", CHEV_DOWN),
    ("APP_WEB", APP_WEB),
    ("APP_TERM", APP_TERM),
    ("APP_CODE", APP_CODE),
    ("APP_CHAT", APP_CHAT),
    ("APP_MUSIC", APP_MUSIC),
    ("APP_FOLDER", APP_FOLDER),
    ("APP_VIDEO", APP_VIDEO),
    ("APP_MAIL", APP_MAIL),
    ("APP_DOC", APP_DOC),
    ("APP_DEFAULT", APP_DEFAULT),
];

/// Map a process name (with optional case-insensitive `.exe` suffix) to a workspace app icon.
pub fn process_app_icon(process_name: &str) -> &'static str {
    let lower = process_name.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    match stem {
        "msedge" | "chrome" | "firefox" | "brave" | "vivaldi" | "opera" | "zen" | "arc" => APP_WEB,
        "windowsterminal" | "wt" | "cmd" | "powershell" | "pwsh" | "alacritty" | "wezterm"
        | "kitty" | "mintty" => APP_TERM,
        "code" | "cursor" | "antigravity" | "windsurf" | "devenv" | "idea64" | "rider64"
        | "rustrover64" | "zed" | "sublime_text" | "notepad++" => APP_CODE,
        "telegram" | "discord" | "slack" | "teams" | "ms-teams" | "whatsapp" | "zalo"
        | "signal" => APP_CHAT,
        "spotify" | "foobar2000" | "musicbee" | "aimp" => APP_MUSIC,
        "explorer" | "files" | "totalcmd" => APP_FOLDER,
        "vlc" | "mpv" | "obs64" | "potplayermini64" => APP_VIDEO,
        "outlook" | "olk" | "thunderbird" => APP_MAIL,
        "obsidian" | "notion" | "winword" | "excel" | "powerpnt" | "notepad" | "acrobat"
        | "sumatrapdf" => APP_DOC,
        "systemsettings" => COG,
        _ => APP_DEFAULT,
    }
}
