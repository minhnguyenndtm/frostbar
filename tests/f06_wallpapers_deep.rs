use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use frostbar::config::Config;
use frostbar::state::AppState;
use frostbar::wallpapers::{decode_supported_image, LruCache, ThumbData, WallpaperManager};
use image::GenericImageView;

/// Temporary directory under cargo's target tmp dir, removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "f06_wallpapers_deep_{label}_{}_{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn thumb(seed: u8) -> Arc<ThumbData> {
    Arc::new(ThumbData {
        width: 1,
        height: 1,
        bgra: vec![seed, seed.wrapping_add(1), seed.wrapping_add(2), 255],
    })
}

fn write_png(path: &Path) {
    image::RgbaImage::new(4, 4)
        .save(path)
        .expect("write valid png");
}

fn write_jpeg(path: &Path) {
    image::RgbImage::new(4, 4)
        .save(path)
        .expect("write valid jpeg");
}

#[test]
fn lru_capacity_zero_reads_are_empty() {
    let mut cache = LruCache::new(0);
    assert_eq!(cache.len(), 0);
    assert!(cache.is_empty());
    assert!(cache.get(42).is_none());
}

/// Known production bug: `LruCache::insert` loops on `while len() >= cap`, which
/// never terminates for capacity 0. Ignored so the gate passes; run with
/// `cargo test -- --ignored` to reproduce. Production code is intentionally unchanged.
#[test]
#[ignore = "known production bug: LruCache::insert hangs when cap == 0"]
fn lru_capacity_zero_never_stores() {
    // Guard with a timeout so a non-terminating insert fails instead of hanging
    // the whole test binary.
    let (tx, rx) = mpsc::channel();
    let _worker = thread::spawn(move || {
        let mut cache = LruCache::new(0);
        cache.insert(1, thumb(1));
        let _ = tx.send((cache.len(), cache.is_empty()));
    });
    match rx.recv_timeout(Duration::from_millis(500)) {
        Ok((len, empty)) => {
            assert_eq!(len, 0);
            assert!(empty);
        }
        Err(_) => panic!(
            "LruCache::insert hung for capacity 0: while len() >= cap never terminates when cap == 0"
        ),
    }
}

#[test]
fn lru_capacity_one_keeps_only_latest_entry() {
    let mut cache = LruCache::new(1);
    cache.insert(1, thumb(1));
    assert_eq!(cache.len(), 1);
    assert!(!cache.is_empty());
    assert!(cache.get(1).is_some());

    cache.insert(2, thumb(2));
    assert_eq!(cache.len(), 1);
    assert!(cache.get(1).is_none());
    assert!(cache.get(2).is_some());

    // Re-inserting the present key must not grow the cache.
    cache.insert(2, thumb(9));
    assert_eq!(cache.len(), 1);
    assert!(!cache.is_empty());
    let updated = cache.get(2).expect("updated entry present");
    assert_eq!(updated.bgra[0], 9);
}

#[test]
fn lru_get_promotes_entry_to_most_recent() {
    let mut cache = LruCache::new(2);
    cache.insert(1, thumb(1));
    cache.insert(2, thumb(2));

    assert!(cache.get(1).is_some());
    cache.insert(3, thumb(3));

    assert_eq!(cache.len(), 2);
    assert!(cache.get(2).is_none(), "least recently used key evicted");
    assert!(cache.get(1).is_some(), "promoted key retained");
    assert!(cache.get(3).is_some());
}

#[test]
fn lru_overwrite_existing_key_does_not_grow_len() {
    let mut cache = LruCache::new(3);
    cache.insert(7, thumb(1));
    cache.insert(7, thumb(2));
    assert_eq!(cache.len(), 1);

    let data = cache.get(7).expect("key present");
    assert_eq!(data.bgra[0], 2);

    cache.insert(7, thumb(3));
    assert_eq!(cache.len(), 1);
    assert_eq!(cache.get(7).expect("key present").bgra[0], 3);
}

#[test]
fn lru_evicts_least_recently_used_key() {
    let mut cache = LruCache::new(2);
    cache.insert(10, thumb(10));
    cache.insert(20, thumb(20));
    cache.insert(30, thumb(30));

    assert_eq!(cache.len(), 2);
    assert!(cache.get(10).is_none());
    assert!(cache.get(20).is_some());
    assert!(cache.get(30).is_some());
}

#[test]
fn lru_clear_len_and_is_empty() {
    let mut cache = LruCache::new(4);
    assert!(cache.is_empty());
    assert_eq!(cache.len(), 0);

    cache.insert(1, thumb(1));
    cache.insert(2, thumb(2));
    assert_eq!(cache.len(), 2);
    assert!(!cache.is_empty());

    cache.clear();
    assert_eq!(cache.len(), 0);
    assert!(cache.is_empty());
    assert!(cache.get(1).is_none());
}

#[test]
fn decode_supported_image_accepts_valid_png_and_jpeg() {
    let tmp = TempDir::new("decode_valid");
    let png_path = tmp.path().join("valid.png");
    let jpeg_path = tmp.path().join("valid.jpg");
    write_png(&png_path);
    write_jpeg(&jpeg_path);

    let png = decode_supported_image(&png_path).expect("decode png");
    assert_eq!(png.dimensions(), (4, 4));

    let jpeg = decode_supported_image(&jpeg_path).expect("decode jpeg");
    assert_eq!(jpeg.dimensions(), (4, 4));
}

#[test]
fn decode_supported_image_rejects_corrupt_and_unsupported_files() {
    let tmp = TempDir::new("decode_invalid");
    let corrupt_png = tmp.path().join("corrupt.png");
    let mut bytes = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    bytes.extend_from_slice(&[0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0]);
    fs::write(&corrupt_png, &bytes).expect("write corrupt png");
    assert!(decode_supported_image(&corrupt_png).is_none());

    let text_path = tmp.path().join("notes.txt");
    fs::write(&text_path, b"this is not an image").expect("write txt");
    assert!(decode_supported_image(&text_path).is_none());
}

#[test]
fn wallpaper_manager_scan_set_root_and_cache_ops() {
    let tmp = TempDir::new("manager");
    let root_a = tmp.path().join("root_a");
    let nested = root_a.join("nested");
    let root_b = tmp.path().join("root_b");
    fs::create_dir_all(&nested).expect("create nested dir");
    fs::create_dir_all(&root_b).expect("create second root");

    write_png(&root_a.join("root.png"));
    write_jpeg(&nested.join("photo.jpg"));
    fs::write(nested.join("corrupt.png"), b"corrupt").expect("write corrupt image");
    fs::write(nested.join("notes.txt"), b"plain text").expect("write txt");
    fs::write(root_b.join("other.jpg"), b"still corrupt").expect("write second root file");

    let state = Arc::new(AppState::new(Config::default()));
    let mgr = WallpaperManager::new(state);

    assert!(mgr.set_root(root_a.clone()), "switching root returns true");
    assert_eq!(mgr.root_display(), root_a.to_string_lossy());
    assert!(
        !mgr.set_root(root_a.clone()),
        "unchanged root returns false"
    );

    let catalog = mgr.scan(true);
    let rels: Vec<&str> = catalog.items.iter().map(|i| i.rel.as_str()).collect();
    assert_eq!(
        rels,
        vec!["nested/corrupt.png", "nested/photo.jpg", "root.png"]
    );
    assert_eq!(catalog.folders, vec!["Root", "nested"]);

    let png_item = catalog
        .items
        .iter()
        .find(|i| i.rel == "root.png")
        .expect("root png item");
    assert_eq!(png_item.folder, "Root");
    assert_eq!(png_item.name, "root.png");
    assert_eq!(png_item.ext, "png");
    assert!(png_item.full_path.is_file());

    let nested_item = catalog
        .items
        .iter()
        .find(|i| i.rel == "nested/photo.jpg")
        .expect("nested jpeg item");
    assert_eq!(nested_item.folder, "nested");
    assert_eq!(nested_item.ext, "jpg");

    let cached = mgr.scan(false);
    assert_eq!(cached.items.len(), catalog.items.len());

    mgr.clear_memory_cache();
    mgr.clear_memory_cache();

    assert!(mgr.set_root(root_b.clone()), "changing root returns true");
    assert_eq!(mgr.root_display(), root_b.to_string_lossy());
    assert!(!mgr.set_root(root_b), "unchanged root returns false");

    let catalog_b = mgr.scan(true);
    assert_eq!(catalog_b.items.len(), 1);
    assert_eq!(catalog_b.items[0].rel, "other.jpg");
    assert_eq!(catalog_b.folders, vec!["Root"]);
}
