use std::collections::{HashSet, VecDeque};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, Once, RwLock};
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
    cache: Arc<Mutex<LruCache>>,
    in_flight: Arc<Mutex<HashSet<u64>>>,
    job_tx: mpsc::Sender<WallpaperItem>,
    job_rx: Mutex<Option<mpsc::Receiver<WallpaperItem>>>,
    workers_once: Once,
    state: Arc<AppState>,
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

        Arc::new(Self {
            root: RwLock::new(root),
            thumb_dir,
            catalog: Mutex::new(WallpaperCatalog::default()),
            cache: Arc::new(Mutex::new(LruCache::new(MAX_RAM_THUMBS))),
            in_flight: Arc::new(Mutex::new(HashSet::new())),
            job_tx,
            job_rx: Mutex::new(Some(job_rx)),
            workers_once: Once::new(),
            state,
        })
    }

    fn ensure_workers_started(&self) {
        self.workers_once.call_once(|| {
            let rx = self.job_rx.lock().ok().and_then(|mut g| g.take());
            let Some(rx) = rx else { return };
            let shared_rx = Arc::new(Mutex::new(rx));
            // Lazy-spawn 2 thumbnail workers only when Wallpapers popup is actually opened.
            for i in 0..2 {
                let rx_c = shared_rx.clone();
                let thumb_dir = self.thumb_dir.clone();
                let cache_c = self.cache.clone();
                let inf_c = self.in_flight.clone();
                let st_c = self.state.clone();
                let _ = thread::Builder::new()
                    .name(format!("wp-thumb-{i}"))
                    .spawn(move || loop {
                        let item = {
                            let Ok(rx) = rx_c.lock() else { break };
                            rx.recv().ok()
                        };
                        let Some(item) = item else { break };
                        let thumb = load_or_build_thumb(&thumb_dir, &item);
                        if let Ok(mut inf) = inf_c.lock() {
                            inf.remove(&item.cache_key);
                        }
                        if let Some(t) = thumb {
                            if let Ok(mut c) = cache_c.lock() {
                                c.insert(item.cache_key, Arc::new(t));
                            }
                            st_c.notify(DIRTY_WALLPAPERS);
                        }
                    });
            }
        });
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
        self.ensure_workers_started();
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

fn splitmix64(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e3779b97f4a7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}

/// Returns true when the wallpaper slideshow is enabled and enough time has elapsed.
pub fn is_slideshow_due(interval_mins: u32, elapsed_secs: u64) -> bool {
    interval_mins > 0 && elapsed_secs >= u64::from(interval_mins) * 60
}

/// Picks the next slideshow index (sequential wrap or deterministic shuffle without
/// immediately repeating `current_idx`). Returns `None` when fewer than 2 items exist.
pub fn next_slideshow_index(
    len: usize,
    current_idx: Option<usize>,
    shuffle: bool,
    seed: u64,
) -> Option<usize> {
    if len <= 1 {
        return None;
    }
    if !shuffle {
        return Some(current_idx.map_or(0, |i| (i + 1) % len));
    }
    let mix = splitmix64(seed) as usize;
    match current_idx.filter(|&i| i < len) {
        Some(cur) => {
            let r = mix % (len - 1);
            Some(if r >= cur { r + 1 } else { r })
        }
        None => Some(mix % len),
    }
}

/// Selects the next wallpaper item from `items` for slideshow playback.
pub fn select_next_wallpaper<'a>(
    items: &'a [WallpaperItem],
    current: Option<&Path>,
    shuffle: bool,
    seed: u64,
) -> Option<&'a WallpaperItem> {
    let current_idx = current.and_then(|cur| items.iter().position(|it| it.full_path == cur));
    let next_idx = next_slideshow_index(items.len(), current_idx, shuffle, seed)?;
    items.get(next_idx)
}

const MAX_WALLPAPER_SCAN_DEPTH: usize = 16;

fn scan_dir(root: &Path) -> WallpaperCatalog {
    let mut items = Vec::new();
    let mut folder_set = HashSet::new();
    let mut visited = HashSet::new();

    fn walk(
        root: &Path,
        dir: &Path,
        depth: usize,
        visited: &mut HashSet<PathBuf>,
        items: &mut Vec<WallpaperItem>,
        folders: &mut HashSet<String>,
    ) {
        if depth >= MAX_WALLPAPER_SCAN_DEPTH {
            return;
        }
        let Ok(canon) = std::fs::canonicalize(dir) else {
            return;
        };
        if !visited.insert(canon) {
            return;
        }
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
                walk(root, &full, depth + 1, visited, items, folders);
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

    walk(root, root, 0, &mut visited, &mut items, &mut folder_set);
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

/// Downscaled clean wallpaper buffer (<= 480px) plus top/bottom/average luminance for Apple Liquid Glass.
pub struct BlurredBackdrop {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    pub top_luma: f32,
    pub bottom_luma: f32,
    pub avg_luma: f32,
}

/// Downscale a wallpaper into a clean premultiplied BGRA buffer (<= 480px) for Apple Liquid Glass
/// optical lensing and measure top-band / bottom-band / full-image perceived luminance.
pub fn build_blurred_backdrop_from_image(img: &DynamicImage) -> Option<BlurredBackdrop> {
    let (src_w, src_h) = (img.width(), img.height());
    if src_w == 0 || src_h == 0 {
        return None;
    }
    const MAX_DIM: u32 = 480;
    let scale = (MAX_DIM as f32 / src_w.max(src_h) as f32).min(1.0);
    let w = ((src_w as f32 * scale).round() as u32).max(1);
    let h = ((src_h as f32 * scale).round() as u32).max(1);
    let mut rgba = img.resize_exact(w, h, FilterType::Triangle).to_rgba8();
    let band_rows = ((h as f32 * 0.14).ceil() as u32).clamp(1, h);
    let bottom_start = h.saturating_sub(band_rows);
    let mut top_sum = 0.0f64;
    let mut top_cnt = 0u64;
    let mut bot_sum = 0.0f64;
    let mut bot_cnt = 0u64;
    let mut all_sum = 0.0f64;
    let mut all_cnt = 0u64;
    for (y, row) in rgba.rows_mut().enumerate() {
        let yu = y as u32;
        let in_top = yu < band_rows;
        let in_bottom = yu >= bottom_start;
        for px in row {
            let lum_norm =
                (0.299 * px[0] as f64 + 0.587 * px[1] as f64 + 0.114 * px[2] as f64) / 255.0;
            all_sum += lum_norm;
            all_cnt += 1;
            if in_top {
                top_sum += lum_norm;
                top_cnt += 1;
            }
            if in_bottom {
                bot_sum += lum_norm;
                bot_cnt += 1;
            }
            px[3] = 255;
        }
    }
    let bgra = rgba_to_premul_bgra(rgba.as_raw());
    let avg_luma = if all_cnt > 0 {
        (all_sum / all_cnt as f64) as f32
    } else {
        0.25
    };
    let top_luma = if top_cnt > 0 {
        (top_sum / top_cnt as f64) as f32
    } else {
        avg_luma
    };
    let bottom_luma = if bot_cnt > 0 {
        (bot_sum / bot_cnt as f64) as f32
    } else {
        avg_luma
    };
    Some(BlurredBackdrop {
        width: w,
        height: h,
        bgra,
        top_luma,
        bottom_luma,
        avg_luma,
    })
}

pub fn build_blurred_backdrop(path: &Path) -> Option<BlurredBackdrop> {
    let img = decode_supported_image(path)?;
    build_blurred_backdrop_from_image(&img)
}

const FROST_FALLBACK: ([u8; 3], [u8; 3], [u8; 3]) =
    ([125, 207, 255], [129, 140, 248], [10, 13, 22]);

fn rgb_to_hsv(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        ((g - b) / d).rem_euclid(6.0) * 60.0
    } else if max == g {
        ((b - r) / d + 2.0) * 60.0
    } else {
        ((r - g) / d + 4.0) * 60.0
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
    let m = v - c;
    let (r1, g1, b1) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}

fn vivid_accent(rgb: [u8; 3]) -> [u8; 3] {
    let (h, s, v) = rgb_to_hsv(rgb);
    hsv_to_rgb(h, s.max(0.62), v.max(0.90))
}

fn hue_distance(a: usize, b: usize) -> usize {
    let diff = a.abs_diff(b);
    diff.min(12 - diff)
}

/// Extract `(primary, secondary, bg_tint)` accent colors from RGB pixels.
pub fn extract_colors_from_rgb(pixels: &[[u8; 3]]) -> ([u8; 3], [u8; 3], [u8; 3]) {
    let mut weights = [0.0f32; 12];
    let mut sums = [[0.0f32; 3]; 12];
    let mut total = [0.0f64; 3];
    let mut count = 0u64;

    for px in pixels {
        let rgb = [px[0] as f32, px[1] as f32, px[2] as f32];
        total[0] += rgb[0] as f64;
        total[1] += rgb[1] as f64;
        total[2] += rgb[2] as f64;
        count += 1;

        let (h, s, v) = rgb_to_hsv(*px);
        if !(0.18..=0.94).contains(&v) || s < 0.15 {
            continue;
        }
        let bucket = ((h / 30.0).floor() as usize).min(11);
        weights[bucket] += s;
        sums[bucket][0] += rgb[0] * s;
        sums[bucket][1] += rgb[1] * s;
        sums[bucket][2] += rgb[2] * s;
    }

    if count == 0 {
        return FROST_FALLBACK;
    }

    let mut best = 0usize;
    for i in 1..12 {
        if weights[i] > weights[best] {
            best = i;
        }
    }
    if weights[best] <= 0.0 {
        return FROST_FALLBACK;
    }

    let avg = |bucket: usize| -> [u8; 3] {
        let w = weights[bucket].max(1e-6);
        [
            (sums[bucket][0] / w).round().clamp(0.0, 255.0) as u8,
            (sums[bucket][1] / w).round().clamp(0.0, 255.0) as u8,
            (sums[bucket][2] / w).round().clamp(0.0, 255.0) as u8,
        ]
    };

    let primary = vivid_accent(avg(best));

    let mut second = None;
    let mut second_weight = 0.0f32;
    for (i, &weight) in weights.iter().enumerate() {
        if hue_distance(i, best) >= 2 && weight > second_weight {
            second_weight = weight;
            second = Some(i);
        }
    }
    let secondary = match second {
        Some(i) => vivid_accent(avg(i)),
        None => {
            let (h, s, v) = rgb_to_hsv(primary);
            hsv_to_rgb(h + 150.0, s.max(0.62), v.max(0.90))
        }
    };

    let avg_rgb = [
        (total[0] / count as f64) as f32,
        (total[1] / count as f64) as f32,
        (total[2] / count as f64) as f32,
    ];
    let lum = 0.299 * avg_rgb[0] + 0.587 * avg_rgb[1] + 0.114 * avg_rgb[2];
    let mut bg_tint = [0u8; 3];
    for i in 0..3 {
        let desat = avg_rgb[i] * 0.4 + lum * 0.6;
        bg_tint[i] = (desat * 0.2).round().clamp(10.0, 28.0) as u8;
    }

    (primary, secondary, bg_tint)
}

/// Decode a wallpaper thumbnail and extract its accent palette.
pub fn extract_wallpaper_colors(path: &Path) -> Option<([u8; 3], [u8; 3], [u8; 3])> {
    let img = decode_supported_image(path)?.thumbnail(64, 64).to_rgb8();
    let pixels: Vec<[u8; 3]> = img.pixels().map(|p| p.0).collect();
    Some(extract_colors_from_rgb(&pixels))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extract_colors_picks_vivid_blue_and_orange() {
        let mut pixels = Vec::new();
        pixels.extend(std::iter::repeat_n([30, 110, 235], 200));
        pixels.extend(std::iter::repeat_n([240, 120, 25], 100));
        let (primary, secondary, bg_tint) = extract_colors_from_rgb(&pixels);
        assert!(
            primary[2] > primary[0],
            "primary should be blue: {primary:?}"
        );
        assert!(
            secondary[0] > secondary[2],
            "secondary should be orange: {secondary:?}"
        );
        for channel in bg_tint {
            assert!(
                (10..=28).contains(&channel),
                "bg tint out of range: {bg_tint:?}"
            );
        }
    }

    #[test]
    fn extract_colors_falls_back_on_empty_and_gray() {
        assert_eq!(extract_colors_from_rgb(&[]), FROST_FALLBACK);
        let gray: Vec<[u8; 3]> = std::iter::repeat_n([128, 128, 128], 50).collect();
        assert_eq!(extract_colors_from_rgb(&gray), FROST_FALLBACK);
    }

    #[test]
    fn scan_dir_respects_max_depth() {
        let base = std::env::temp_dir().join(format!("frostbar-wp-depth-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mut cur = base.clone();
        for depth in 0..=MAX_WALLPAPER_SCAN_DEPTH + 2 {
            cur = cur.join("d");
            std::fs::create_dir_all(&cur).unwrap();
            if depth == 0 || depth == MAX_WALLPAPER_SCAN_DEPTH + 1 {
                std::fs::write(cur.join("w.png"), b"").unwrap();
            }
        }
        let cat = scan_dir(&base);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(cat.items.len(), 1);
        assert_eq!(cat.items[0].rel, "d/w.png");
    }
}
