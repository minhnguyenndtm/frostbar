use std::sync::Arc;

use windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties;
use windows::Storage::Streams::DataReader;

const MAX_ART_BYTES: u64 = 8 * 1024 * 1024;
const ART_MAX_DIM: u32 = 96;

#[derive(PartialEq, Eq)]
pub(super) struct ArtKey {
    pub(super) source_app: String,
    pub(super) title: String,
    pub(super) artist: String,
    pub(super) album: String,
}

struct ArtData {
    hash: u64,
    width: u32,
    height: u32,
    bgra: Vec<u8>,
}

#[derive(Default)]
pub(super) struct ArtCache {
    key: Option<ArtKey>,
    hash: u64,
    width: u32,
    height: u32,
    bgra: Arc<[u8]>,
}

impl ArtCache {
    pub(super) fn resolve(
        &mut self,
        key: ArtKey,
        props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> (u64, u32, u32, Arc<[u8]>) {
        if self.key.as_ref() != Some(&key) {
            self.key = Some(key);
            match load_album_art(props) {
                Some(art) => {
                    self.hash = art.hash;
                    self.width = art.width;
                    self.height = art.height;
                    self.bgra = Arc::from(art.bgra);
                }
                None => {
                    self.hash = 0;
                    self.width = 0;
                    self.height = 0;
                    self.bgra = Arc::default();
                }
            }
        }
        (self.hash, self.width, self.height, Arc::clone(&self.bgra))
    }
}

fn load_album_art(
    props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<ArtData> {
    let thumbnail = props.Thumbnail().ok()?;
    let stream = thumbnail.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > MAX_ART_BYTES {
        return None;
    }
    let len = u32::try_from(size).ok()?;
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    let loaded = reader.LoadAsync(len).ok()?.get().ok()?;
    if loaded != len {
        return None;
    }
    let mut bytes = vec![0u8; len as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    let _ = reader.Close();

    let decoded = image::load_from_memory(&bytes).ok()?;
    let rgba = decoded.to_rgba8();
    let (src_w, src_h) = rgba.dimensions();
    if src_w == 0 || src_h == 0 {
        return None;
    }
    let (dst_w, dst_h) = fit_dimensions(src_w, src_h, ART_MAX_DIM);
    let resized = if (dst_w, dst_h) == (src_w, src_h) {
        rgba
    } else {
        image::imageops::resize(&rgba, dst_w, dst_h, image::imageops::FilterType::Triangle)
    };
    let bgra = crate::surface::rgba_to_premul_bgra(resized.as_raw());
    if bgra.is_empty() {
        return None;
    }
    Some(ArtData {
        hash: fnv1a64(&bgra),
        width: dst_w,
        height: dst_h,
        bgra,
    })
}

fn fit_dimensions(width: u32, height: u32, max_dim: u32) -> (u32, u32) {
    let longest = width.max(height);
    if longest <= max_dim || longest == 0 {
        return (width, height);
    }
    let scaled_w = ((u64::from(width) * u64::from(max_dim)) / u64::from(longest)) as u32;
    let scaled_h = ((u64::from(height) * u64::from(max_dim)) / u64::from(longest)) as u32;
    (scaled_w.max(1), scaled_h.max(1))
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fit_dimensions_keeps_aspect_within_bound() {
        assert_eq!(fit_dimensions(192, 108, 96), (96, 54));
        assert_eq!(fit_dimensions(64, 32, 96), (64, 32));
        assert_eq!(fit_dimensions(1, 1000, 96), (1, 96));
    }

    #[test]
    fn fnv_hash_differs_for_different_art() {
        assert_ne!(fnv1a64(&[1, 2, 3]), fnv1a64(&[1, 2, 4]));
    }
}
