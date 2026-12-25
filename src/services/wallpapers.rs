use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, RwLock};
use std::thread;
use std::time::UNIX_EPOCH;

use image::codecs::jpeg::{JpegDecoder, JpegEncoder};
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::imageops::FilterType;
use image::{DynamicImage, ExtendedColorType};

use crate::core::state::{AppState, DIRTY_WALLPAPERS};
use crate::surface::rgba_to_premul_bgra;

pub const THUMB_W: u32 = 256;
pub const THUMB_H: u32 = 144;
pub const MAX_RAM_THUMBS: usize = 36;

#[derive(Clone, Debug)]
pub struct WallpaperItem {
    pub rel: String,
    pub folder: String,
    pub name: String,
    pub ext: String,
    pub full_path: PathBuf,
    pub cache_key: u64,
}

#[derive(Clone, Debug, Default)]
pub struct WallpaperCatalog {
    pub folders: Vec<String>,
    pub items: Vec<WallpaperItem>,
}

pub struct ThumbData {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

pub struct LruCache {
    cap: usize,
    entries: VecDeque<(u64, Arc<ThumbData>)>,
}

impl LruCache {
    pub fn new(cap: usize) -> Self {
        Self {
            cap,
            entries: VecDeque::new(),
        }
    }

    pub fn get(&mut self, key: u64) -> Option<Arc<ThumbData>> {
        let pos = self.entries.iter().position(|(k, _)| *k == key)?;
        let item = self.entries.remove(pos)?;
        let data = item.1.clone();
        self.entries.push_back(item);
        Some(data)
    }

    pub fn insert(&mut self, key: u64, data: Arc<ThumbData>) {
        if self.cap == 0 {
            return;
        }
        if let Some(pos) = self.entries.iter().position(|(k, _)| *k == key) {
            self.entries.remove(pos);
        }
        while self.entries.len() >= self.cap {
            self.entries.pop_front();
        }
        self.entries.push_back((key, data));
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

pub struct WallpaperManager {
    root: RwLock<PathBuf>,
    thumb_dir: PathBuf,
    catalog: Mutex<WallpaperCatalog>,
    cache: Mutex<LruCache>,
    in_flight: Mutex<HashSet<u64>>,
    job_tx: mpsc::Sender<WallpaperItem>,
}

impl WallpaperManager {
    pub fn new(state: Arc<AppState>) -> Arc<Self> {
        let root = state.config_snapshot().resolved_wallpaper_dir();
        let thumb_dir = std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("frostbar")
            .join("thumbs");
        let _ = std::fs::create_dir_all(&thumb_dir);

        let (job_tx, job_rx) = mpsc::channel::<WallpaperItem>();
        let shared_rx = Arc::new(Mutex::new(job_rx));

        let mgr = Arc::new(Self {
            root: RwLock::new(root),
            thumb_dir,
            catalog: Mutex::new(WallpaperCatalog::default()),
            cache: Mutex::new(LruCache::new(MAX_RAM_THUMBS)),
            in_flight: Mutex::new(HashSet::new()),
            job_tx,
        });

        // 2 low-priority background thumbnail workers
        for i in 0..2 {
            let rx_c = shared_rx.clone();
            let mgr_c = mgr.clone();
            let st_c = state.clone();
            let _ = thread::Builder::new()
                .name(format!("wp-thumb-{i}"))
                .spawn(move || loop {
                    let item = {
                        let Ok(rx) = rx_c.lock() else { break };
                        rx.recv().ok()
                    };
                    let Some(item) = item else { break };
                    let thumb = load_or_build_thumb(&mgr_c.thumb_dir, &item);
                    if let Ok(mut inf) = mgr_c.in_flight.lock() {
                        inf.remove(&item.cache_key);
                    }
                    if let Some(t) = thumb {
                        if let Ok(mut c) = mgr_c.cache.lock() {
                            c.insert(item.cache_key, Arc::new(t));
                        }
                        st_c.notify(DIRTY_WALLPAPERS);
                    }
                });
        }

        mgr
    }

    pub fn root_display(&self) -> String {
        self.root
            .read()
            .map(|r| r.to_string_lossy().to_string())
            .unwrap_or_default()
    }

    pub fn set_root(&self, new_root: PathBuf) -> bool {
        let changed = if let Ok(mut g) = self.root.write() {
            if *g == new_root {
                false
            } else {
                *g = new_root;
                true
            }
        } else {
            false
        };
        if changed {
            if let Ok(mut c) = self.catalog.lock() {
                *c = WallpaperCatalog::default();
            }
            if let Ok(mut c) = self.cache.lock() {
                c.clear();
            }
            if let Ok(mut inf) = self.in_flight.lock() {
                inf.clear();
            }
        }
        changed
    }

    pub fn scan(&self, force: bool) -> WallpaperCatalog {
        if !force {
            if let Ok(c) = self.catalog.lock() {
                if !c.items.is_empty() {
                    return c.clone();
                }
            }
        }
        let root = self.root.read().map(|r| r.clone()).unwrap_or_default();
        let cat = scan_dir(&root);
        if let Ok(mut c) = self.catalog.lock() {
            *c = cat.clone();
        }
        cat
    }

    pub fn get_or_request_thumb(&self, item: &WallpaperItem) -> Option<Arc<ThumbData>> {
        if let Ok(mut c) = self.cache.lock() {
            if let Some(hit) = c.get(item.cache_key) {
                return Some(hit);
            }
        }
        if let Ok(mut inf) = self.in_flight.lock() {
            if inf.insert(item.cache_key) {
                let _ = self.job_tx.send(item.clone());
            }
        }
        None
    }

    pub fn clear_memory_cache(&self) {
        if let Ok(mut c) = self.cache.lock() {
            c.clear();
        }
    }
}

fn fnv1a64(s: &str) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for b in s.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn scan_dir(root: &Path) -> WallpaperCatalog {
    let mut items = Vec::new();
    let mut folder_set = HashSet::new();

    fn walk(
        root: &Path,
        dir: &Path,
        items: &mut Vec<WallpaperItem>,
        folders: &mut HashSet<String>,
    ) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }
            let full = ent.path();
            if full.is_dir() {
                walk(root, &full, items, folders);
            } else if full.is_file() {
                let ext = full
                    .extension()
                    .map(|e| e.to_string_lossy().to_ascii_lowercase())
                    .unwrap_or_default();
                if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
                    continue;
                }
                let rel = full
                    .strip_prefix(root)
                    .unwrap_or(&full)
                    .to_string_lossy()
                    .replace('\\', "/");
                let folder = rel
                    .split('/')
                    .next()
                    .filter(|_| rel.contains('/'))
                    .unwrap_or("Root")
                    .to_string();
                folders.insert(folder.clone());
                let mtime = ent
                    .metadata()
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let cache_key = fnv1a64(&format!("{rel}:{mtime}"));
                items.push(WallpaperItem {
                    rel,
                    folder,
                    name,
                    ext,
                    full_path: full,
                    cache_key,
                });
            }
        }
    }

    walk(root, root, &mut items, &mut folder_set);
    items.sort_by(|a, b| a.rel.cmp(&b.rel));
    let mut folders: Vec<String> = folder_set.into_iter().collect();
    folders.sort();
    WallpaperCatalog { folders, items }
}

/// Decode PNG, JPEG, or WebP directly without pulling in `image`'s all-format dispatch tables.
pub fn decode_supported_image(path: &Path) -> Option<DynamicImage> {
    let mut file = File::open(path).ok()?;
    let mut magic = [0u8; 12];
    let n = file.read(&mut magic).ok()?;
    file.seek(SeekFrom::Start(0)).ok()?;
    let reader = BufReader::new(file);

    if n >= 8 && magic[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        DynamicImage::from_decoder(PngDecoder::new(reader).ok()?).ok()
    } else if n >= 3 && magic[..3] == [0xFF, 0xD8, 0xFF] {
        DynamicImage::from_decoder(JpegDecoder::new(reader).ok()?).ok()
    } else if n >= 12 && &magic[0..4] == b"RIFF" && &magic[8..12] == b"WEBP" {
        DynamicImage::from_decoder(WebPDecoder::new(reader).ok()?).ok()
    } else {
        None
    }
}

fn load_or_build_thumb(thumb_dir: &Path, item: &WallpaperItem) -> Option<ThumbData> {
    let cache_path = thumb_dir.join(format!("{:016x}.jpg", item.cache_key));
    let cached = if cache_path.exists() {
        let decoded = File::open(&cache_path)
            .ok()
            .and_then(|f| JpegDecoder::new(BufReader::new(f)).ok())
            .and_then(|d| DynamicImage::from_decoder(d).ok());
        if decoded.is_none() {
            // Remove corrupt/truncated cache entry so it rebuilds from source.
            let _ = std::fs::remove_file(&cache_path);
        }
        decoded
    } else {
        None
    };

    let img = if let Some(img) = cached {
        img
    } else {
        let src = decode_supported_image(&item.full_path)?;
        let resized = src.resize_to_fill(THUMB_W, THUMB_H, FilterType::Triangle);
        let rgb = resized.to_rgb8();
        let mut buf = Vec::new();
        let mut enc = JpegEncoder::new_with_quality(&mut buf, 80);
        if enc
            .encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                ExtendedColorType::Rgb8,
            )
            .is_ok()
        {
            let _ = std::fs::write(&cache_path, &buf);
        }
        resized
    };

    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let bgra = rgba_to_premul_bgra(rgba.as_raw());
    Some(ThumbData {
        width: w,
        height: h,
        bgra,
    })
}
