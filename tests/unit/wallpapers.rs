use std::sync::Arc;

use frostbar::wallpapers::{decode_supported_image, LruCache, ThumbData, MAX_RAM_THUMBS};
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
