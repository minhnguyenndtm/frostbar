use super::{fuzzy_score, PaletteAction, PaletteEntry, PaletteMode};
use crate::core::i18n::Lang;

pub struct SettingsItem {
    pub uri: &'static str,
    pub title_en: &'static str,
    pub title_vi: &'static str,
    pub aliases: &'static str,
}

pub const WINDOWS_SETTINGS: &[SettingsItem] = &[
    SettingsItem {
        uri: "ms-settings:display",
        title_en: "Settings: Display",
        title_vi: "Cài đặt: Màn hình",
        aliases: "display screen resolution monitor scaling man hinh do phan giai",
    },
    SettingsItem {
        uri: "ms-settings:sound",
        title_en: "Settings: Sound",
        title_vi: "Cài đặt: Âm thanh",
        aliases: "sound audio volume speaker mic am thanh loa",
    },
    SettingsItem {
        uri: "ms-settings:network-wifi",
        title_en: "Settings: Wi-Fi",
        title_vi: "Cài đặt: Wi-Fi",
        aliases: "wifi wireless network mang khong day",
    },
    SettingsItem {
        uri: "ms-settings:network-status",
        title_en: "Settings: Network & Internet",
        title_vi: "Cài đặt: Mạng & Internet",
        aliases: "network internet status mang",
    },
    SettingsItem {
        uri: "ms-settings:network-ethernet",
        title_en: "Settings: Ethernet",
        title_vi: "Cài đặt: Ethernet",
        aliases: "ethernet lan wired mang day",
    },
    SettingsItem {
        uri: "ms-settings:network-vpn",
        title_en: "Settings: VPN",
        title_vi: "Cài đặt: VPN",
        aliases: "vpn virtual private network",
    },
    SettingsItem {
        uri: "ms-settings:network-proxy",
        title_en: "Settings: Proxy",
        title_vi: "Cài đặt: Proxy",
        aliases: "proxy",
    },
    SettingsItem {
        uri: "ms-settings:bluetooth",
        title_en: "Settings: Bluetooth & Devices",
        title_vi: "Cài đặt: Bluetooth & Thiết bị",
        aliases: "bluetooth devices thiet bi",
    },
    SettingsItem {
        uri: "ms-settings:appsfeatures",
        title_en: "Settings: Installed Apps",
        title_vi: "Cài đặt: Ứng dụng đã cài",
        aliases: "apps features uninstall programs ung dung go cai dat",
    },
    SettingsItem {
        uri: "ms-settings:defaultapps",
        title_en: "Settings: Default Apps",
        title_vi: "Cài đặt: Ứng dụng mặc định",
        aliases: "default apps browser mac dinh",
    },
    SettingsItem {
        uri: "ms-settings:startupapps",
        title_en: "Settings: Startup Apps",
        title_vi: "Cài đặt: Ứng dụng khởi động",
        aliases: "startup apps boot khoi dong",
    },
    SettingsItem {
        uri: "ms-settings:windowsupdate",
        title_en: "Settings: Windows Update",
        title_vi: "Cài đặt: Windows Update",
        aliases: "update windows cap nhat",
    },
    SettingsItem {
        uri: "ms-settings:powersleep",
        title_en: "Settings: Power & Sleep",
        title_vi: "Cài đặt: Nguồn & Ngủ",
        aliases: "power sleep screen timeout nguon ngu",
    },
    SettingsItem {
        uri: "ms-settings:batterysaver",
        title_en: "Settings: Battery",
        title_vi: "Cài đặt: Pin",
        aliases: "battery saver energy pin tiet kiem pin",
    },
    SettingsItem {
        uri: "ms-settings:storagesense",
        title_en: "Settings: Storage",
        title_vi: "Cài đặt: Lưu trữ",
        aliases: "storage disk space cleanup o dia luu tru",
    },
    SettingsItem {
        uri: "ms-settings:personalization",
        title_en: "Settings: Personalization",
        title_vi: "Cài đặt: Cá nhân hóa",
        aliases: "personalization theme appearance ca nhan hoa giao dien",
    },
    SettingsItem {
        uri: "ms-settings:personalization-background",
        title_en: "Settings: Background",
        title_vi: "Cài đặt: Hình nền",
        aliases: "background wallpaper hinh nen",
    },
    SettingsItem {
        uri: "ms-settings:colors",
        title_en: "Settings: Colors & Theme",
        title_vi: "Cài đặt: Màu sắc",
        aliases: "colors dark light accent mau sac sang toi",
    },
    SettingsItem {
        uri: "ms-settings:lockscreen",
        title_en: "Settings: Lock Screen",
        title_vi: "Cài đặt: Màn hình khóa",
        aliases: "lock screen man hinh khoa",
    },
    SettingsItem {
        uri: "ms-settings:taskbar",
        title_en: "Settings: Taskbar",
        title_vi: "Cài đặt: Taskbar",
        aliases: "taskbar thanh tac vu",
    },
    SettingsItem {
        uri: "ms-settings:dateandtime",
        title_en: "Settings: Date & Time",
        title_vi: "Cài đặt: Ngày & Giờ",
        aliases: "date time clock timezone ngay gio mui gio",
    },
    SettingsItem {
        uri: "ms-settings:regionlanguage",
        title_en: "Settings: Language & Region",
        title_vi: "Cài đặt: Ngôn ngữ & Vùng",
        aliases: "language region locale ngon ngu vung",
    },
    SettingsItem {
        uri: "ms-settings:typing",
        title_en: "Settings: Typing & Keyboard",
        title_vi: "Cài đặt: Bàn phím & Gõ chữ",
        aliases: "keyboard typing input ime ban phim bo go",
    },
    SettingsItem {
        uri: "ms-settings:mousetouchpad",
        title_en: "Settings: Mouse & Touchpad",
        title_vi: "Cài đặt: Chuột & Touchpad",
        aliases: "mouse touchpad pointer cursor chuot",
    },
    SettingsItem {
        uri: "ms-settings:privacy",
        title_en: "Settings: Privacy & Security",
        title_vi: "Cài đặt: Quyền riêng tư",
        aliases: "privacy security quyen rieng tu bao mat",
    },
    SettingsItem {
        uri: "ms-settings:privacy-microphone",
        title_en: "Settings: Microphone Privacy",
        title_vi: "Cài đặt: Quyền Micro",
        aliases: "microphone mic privacy micro",
    },
    SettingsItem {
        uri: "ms-settings:privacy-webcam",
        title_en: "Settings: Camera Privacy",
        title_vi: "Cài đặt: Quyền Camera",
        aliases: "camera webcam privacy may anh",
    },
    SettingsItem {
        uri: "ms-settings:notifications",
        title_en: "Settings: Notifications",
        title_vi: "Cài đặt: Thông báo",
        aliases: "notifications alerts thong bao",
    },
    SettingsItem {
        uri: "ms-settings:quiethours",
        title_en: "Settings: Focus / Do Not Disturb",
        title_vi: "Cài đặt: Không làm phiền",
        aliases: "focus dnd quiet hours do not disturb khong lam phien",
    },
    SettingsItem {
        uri: "ms-settings:clipboard",
        title_en: "Settings: Clipboard",
        title_vi: "Cài đặt: Clipboard",
        aliases: "clipboard history bo nho tam",
    },
    SettingsItem {
        uri: "ms-settings:multitasking",
        title_en: "Settings: Multitasking",
        title_vi: "Cài đặt: Đa nhiệm",
        aliases: "multitasking snap alt tab da nhiem",
    },
    SettingsItem {
        uri: "ms-settings:gaming-gamemode",
        title_en: "Settings: Game Mode",
        title_vi: "Cài đặt: Game Mode",
        aliases: "gaming game mode choi game",
    },
    SettingsItem {
        uri: "ms-settings:about",
        title_en: "Settings: About System",
        title_vi: "Cài đặt: Thông tin máy",
        aliases: "about system specs ram cpu version thong tin may",
    },
];

pub(super) fn push_settings_entries(
    out: &mut Vec<PaletteEntry>,
    term: &str,
    lang: Lang,
    score_offset: i32,
) {
    for item in WINDOWS_SETTINGS {
        let title = if lang == Lang::Vi {
            item.title_vi
        } else {
            item.title_en
        };
        let matched = fuzzy_score(term, title)
            .or_else(|| {
                if lang == Lang::Vi {
                    fuzzy_score(term, item.title_en).map(|(s, _)| (s, Vec::new()))
                } else {
                    None
                }
            })
            .or_else(|| fuzzy_score(term, item.aliases).map(|(s, _)| (s - 2, Vec::new())));
        if let Some((score, match_indices)) = matched {
            out.push(PaletteEntry {
                mode: PaletteMode::Settings,
                title: title.to_string(),
                subtitle: item.uri.to_string(),
                badge: "SET".into(),
                action: PaletteAction::OpenTarget(item.uri.to_string()),
                score: score + score_offset,
                match_indices,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_items_have_ms_settings_uris_and_match_en_vi() {
        assert!(WINDOWS_SETTINGS.len() >= 30);
        assert!(WINDOWS_SETTINGS
            .iter()
            .all(|s| s.uri.starts_with("ms-settings:")));

        let mut en = Vec::new();
        push_settings_entries(&mut en, "display", Lang::En, 0);
        assert!(en
            .iter()
            .any(|e| e.action == PaletteAction::OpenTarget("ms-settings:display".into())));

        let mut vi = Vec::new();
        push_settings_entries(&mut vi, "man hinh", Lang::Vi, 0);
        assert!(vi
            .iter()
            .any(|e| e.action == PaletteAction::OpenTarget("ms-settings:display".into())));
    }
}
