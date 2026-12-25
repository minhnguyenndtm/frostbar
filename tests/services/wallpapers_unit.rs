use std::sync::Arc;

use frostbar::core::config::Config;
use frostbar::core::state::AppState;
use frostbar::services::wallpapers::{
    decode_supported_image, LruCache, ThumbData, WallpaperManager, MAX_RAM_THUMBS,
};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};

#[test]
fn thumbnail_lru_respects_cap_and_clears() {
    let mut lru = LruCache::new(MAX_RAM_THUMBS);
    for i in 0..(MAX_RAM_THUMBS as u64 + 10) {
        lru.insert(
            i,
            Arc::new(ThumbData {
                width: 1,
                height: 1,
                bgra: vec![0, 0, 0, 255],
            }),
        );
    }
    assert_eq!(lru.len(), MAX_RAM_THUMBS);
    assert!(lru.get(0).is_none());
    assert!(lru.get(MAX_RAM_THUMBS as u64 + 9).is_some());
    lru.clear();
    assert!(lru.is_empty());
}

#[test]
fn decode_supported_image_handles_png_and_rejects_junk() {
    let tmp = std::env::temp_dir();
    let png_path = tmp.join("frostbar-test-valid.png");
    let junk_path = tmp.join("frostbar-test-junk.bin");

    let mut png_bytes = Vec::new();
    PngEncoder::new(&mut png_bytes)
        .write_image(&[12u8, 34, 56], 1, 1, ExtendedColorType::Rgb8)
        .expect("encode 1x1 png");
    std::fs::write(&png_path, &png_bytes).expect("write png");
    std::fs::write(&junk_path, b"not an image").expect("write junk");

    let decoded = decode_supported_image(&png_path).expect("decode valid png");
    assert_eq!(decoded.width(), 1);
    assert_eq!(decoded.height(), 1);
    assert!(decode_supported_image(&junk_path).is_none());

    let _ = std::fs::remove_file(&png_path);
    let _ = std::fs::remove_file(&junk_path);
}

#[test]
fn lru_get_refreshes_recency_and_scan_ignores_non_images_and_empty_dir() {
    let mut lru = LruCache::new(2);
    let d = Arc::new(ThumbData {
        width: 1,
        height: 1,
        bgra: vec![0, 0, 0, 255],
    });
    lru.insert(1, d.clone());
    lru.insert(2, d.clone());
    assert!(lru.get(1).is_some()); // refresh key 1 -> key 2 becomes oldest
    lru.insert(3, d);
    assert!(lru.get(1).is_some());
    assert!(lru.get(2).is_none());
    assert!(lru.get(3).is_some());

    let tmp_base = std::env::temp_dir().join(format!("frostbar-wp-scan-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp_base);
    std::fs::create_dir_all(&tmp_base).expect("create temp wallpaper dir");

    // Empty dir scan returns 0 items safely.
    let empty_cfg = Config {
        wallpaper_dir: tmp_base.to_string_lossy().into_owned(),
        ..Config::default()
    };
    let mgr_empty = WallpaperManager::new(Arc::new(AppState::new(empty_cfg)));
    assert!(mgr_empty.scan(true).items.is_empty());

    // Mixed dir indexes only supported images (.png) and ignores .txt.
    let mut png_bytes = Vec::new();
    PngEncoder::new(&mut png_bytes)
        .write_image(&[1u8, 2, 3], 1, 1, ExtendedColorType::Rgb8)
        .expect("encode png");
    std::fs::write(tmp_base.join("valid.png"), &png_bytes).expect("write png");
    std::fs::write(tmp_base.join("notes.txt"), b"ignore me").expect("write txt");

    let cat = mgr_empty.scan(true);
    assert_eq!(cat.items.len(), 1);
    assert_eq!(cat.items[0].name, "valid.png");

    let _ = std::fs::remove_dir_all(&tmp_base);
}
