use frostbar::core::theme::{icons, process_app_icon, FONT_FAMILY};
use windows::core::PCWSTR;
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_NORMAL,
};

#[test]
fn all_icons_exist_in_jetbrains_mono_nf() {
    unsafe {
        let factory: IDWriteFactory =
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).expect("DWriteCreateFactory");
        let mut collection = None;
        factory
            .GetSystemFontCollection(&mut collection, false)
            .expect("GetSystemFontCollection");
        let collection = collection.expect("system font collection");
        let wide: Vec<u16> = FONT_FAMILY
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut idx = 0u32;
        let mut exists = false.into();
        collection
            .FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
            .expect("FindFamilyName");
        if !exists.as_bool() {
            // CI runners (e.g. windows-latest) do not preinstall Nerd Fonts.
            eprintln!(
                "skipping glyph check: font '{}' is not installed",
                FONT_FAMILY
            );
            return;
        }

        let family = collection.GetFontFamily(idx).expect("GetFontFamily");
        let font = family
            .GetFirstMatchingFont(
                DWRITE_FONT_WEIGHT_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                DWRITE_FONT_STYLE_NORMAL,
            )
            .expect("GetFirstMatchingFont");

        let mut missing = Vec::new();
        for (name, glyph) in icons::ALL {
            let ch = glyph.chars().next().unwrap() as u32;
            let has = font.HasCharacter(ch).expect("HasCharacter");
            if !has.as_bool() {
                missing.push(format!("{name} (U+{ch:04X})"));
            }
        }
        assert!(
            missing.is_empty(),
            "Missing glyphs in {}: {}",
            FONT_FAMILY,
            missing.join(", ")
        );
    }
}

#[test]
fn process_app_icon_maps_known_and_unknown() {
    assert_eq!(process_app_icon("MSEDGE.EXE"), icons::APP_WEB);
    assert_eq!(process_app_icon("wt.exe"), icons::APP_TERM);
    assert_eq!(process_app_icon("code"), icons::APP_CODE);
    assert_eq!(process_app_icon("Telegram.EXE"), icons::APP_CHAT);
    assert_eq!(process_app_icon("spotify.exe"), icons::APP_MUSIC);
    assert_eq!(process_app_icon("explorer.exe"), icons::APP_FOLDER);
    assert_eq!(process_app_icon("vlc.exe"), icons::APP_VIDEO);
    assert_eq!(process_app_icon("outlook.exe"), icons::APP_MAIL);
    assert_eq!(process_app_icon("Obsidian.exe"), icons::APP_DOC);
    assert_eq!(process_app_icon("unknown.exe"), icons::APP_DEFAULT);
    assert_eq!(process_app_icon(""), icons::APP_DEFAULT);
}
