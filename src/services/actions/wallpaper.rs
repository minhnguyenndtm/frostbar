use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_GETDESKWALLPAPER,
    SPI_SETDESKWALLPAPER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::core::i18n::{strings, Lang};

pub(super) fn current_desktop_wallpaper() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            buf.len() as u32,
            Some(buf.as_mut_ptr() as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if ok.is_err() {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    if path.as_os_str().is_empty() || !path.exists() {
        None
    } else {
        Some(path)
    }
}

pub(super) fn apply_wallpaper(path: &PathBuf, lang: Lang) -> Result<String, String> {
    let s = strings(lang);
    if !path.exists() {
        return Err(s.toast_wp_missing.into());
    }
    let display_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "wallpaper".into());

    let ext = path
        .extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();

    let target_path = if ext == "webp" {
        use image::ImageEncoder;
        let file =
            std::fs::File::open(path).map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let dec = image::codecs::webp::WebPDecoder::new(std::io::BufReader::new(file))
            .map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let img = image::DynamicImage::from_decoder(dec)
            .map_err(|e| format!("{}: {e}", s.toast_wp_webp_err))?;
        let base = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("frostbar");
        let _ = std::fs::create_dir_all(&base);
        let out_png = base.join("current-wallpaper.png");
        let rgb = img.to_rgb8();
        let out_file =
            std::fs::File::create(&out_png).map_err(|e| format!("{}: {e}", s.toast_wp_png_err))?;
        image::codecs::png::PngEncoder::new(std::io::BufWriter::new(out_file))
            .write_image(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )
            .map_err(|e| format!("{}: {e}", s.toast_wp_png_err))?;
        out_png
    } else {
        path.clone()
    };

    let wide: Vec<u16> = target_path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(wide.as_ptr() as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
    };
    if ok.is_ok() {
        Ok(display_name)
    } else {
        Err(s.toast_wp_api_err.into())
    }
}
