use std::cell::RefCell;
use std::collections::HashMap;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1StrokeStyle, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteInlineObject, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING,
    DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP,
};

use crate::core::theme;

const MAX_TEXT_LAYOUT_CACHE: usize = 96;
const MAX_TEXT_MEASURE_CACHE: usize = 128;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextAlign {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontKind {
    Regular12,
    Semi12,
    Bold12,
    Small11,
    Small10,
    Small10Semi,
    Icon13,
    Icon15,
    Clock22,
    Val16,
    Title13,
}

pub const NERD_FONT_CANDIDATES: &[&str] = &[
    theme::FONT_FAMILY,
    "JetBrainsMono Nerd Font",
    "JetBrainsMono NFM",
    "CaskaydiaCove NF",
    "FiraCode NF",
    "MesloLGS NF",
    "Hack NF",
];

pub fn build_font_probe_list(requested: &str) -> Vec<String> {
    let mut out = Vec::with_capacity(NERD_FONT_CANDIDATES.len() + 1);
    let trimmed = requested.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_string());
    }
    for &cand in NERD_FONT_CANDIDATES {
        if !out.iter().any(|x| x.eq_ignore_ascii_case(cand)) {
            out.push(cand.to_string());
        }
    }
    out
}

unsafe fn resolve_nerd_font(dwrite: &IDWriteFactory, requested: &str) -> (String, bool) {
    let candidates = build_font_probe_list(requested);
    let fallback = candidates
        .first()
        .cloned()
        .unwrap_or_else(|| theme::FONT_FAMILY.to_string());

    let mut collection = None;
    if dwrite
        .GetSystemFontCollection(&mut collection, false)
        .is_err()
    {
        return (fallback, false);
    }
    let Some(collection) = collection else {
        return (fallback, false);
    };

    // Probe for CPU Nerd Font glyph (U+F4BC) so we catch non-NF fonts or typos.
    for cand in &candidates {
        let wide: Vec<u16> = cand.encode_utf16().chain(std::iter::once(0)).collect();
        let mut idx = 0u32;
        let mut exists = false.into();
        if collection
            .FindFamilyName(PCWSTR(wide.as_ptr()), &mut idx, &mut exists)
            .is_ok()
            && exists.as_bool()
        {
            if let Ok(family) = collection.GetFontFamily(idx) {
                if let Ok(font) = family.GetFirstMatchingFont(
                    DWRITE_FONT_WEIGHT_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    DWRITE_FONT_STYLE_NORMAL,
                ) {
                    if font.HasCharacter(0xF4BC).is_ok_and(|b| b.as_bool()) {
                        return (cand.clone(), true);
                    }
                }
            }
        }
    }
    (fallback, false)
}

struct CachedTextLayout {
    text: String,
    kind: FontKind,
    align: TextAlign,
    max_w_bits: u32,
    max_h_bits: u32,
    layout: IDWriteTextLayout,
}

fn hash_text_key(text: &str, kind: FontKind, align: u8, max_w_bits: u32, max_h_bits: u32) -> u64 {
    let mut h = 0xcbf29ce484222325u64;
    for &b in text.as_bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    for v in [
        kind as u32,
        align as u32,
        max_w_bits,
        max_h_bits,
        text.len() as u32,
    ] {
        h ^= v as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

pub struct D2DContext {
    formats: HashMap<FontKind, IDWriteTextFormat>,
    trimming_signs: HashMap<FontKind, IDWriteInlineObject>,
    layout_cache: RefCell<HashMap<u64, CachedTextLayout>>,
    measure_cache: RefCell<HashMap<u64, (String, FontKind, f32)>>,
    pub dashed_stroke: ID2D1StrokeStyle,
    pub round_stroke: ID2D1StrokeStyle,
    pub dwrite: IDWriteFactory,
    pub d2d: ID2D1Factory,
    pub resolved_font: String,
    pub nerd_font_found: bool,
}

type BuiltFormats = (
    HashMap<FontKind, IDWriteTextFormat>,
    HashMap<FontKind, IDWriteInlineObject>,
    String,
    bool,
);

unsafe fn build_text_formats(
    dwrite: &IDWriteFactory,
    font_family: &str,
) -> windows::core::Result<BuiltFormats> {
    let (resolved_font, nerd_font_found) = resolve_nerd_font(dwrite, font_family);

    let mut formats = HashMap::new();
    let mut trimming_signs = HashMap::new();
    let specs = [
        (FontKind::Regular12, 12.0, DWRITE_FONT_WEIGHT_NORMAL),
        (FontKind::Semi12, 12.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        (FontKind::Bold12, 12.0, DWRITE_FONT_WEIGHT_BOLD),
        (FontKind::Small11, 11.0, DWRITE_FONT_WEIGHT_NORMAL),
        (FontKind::Small10, 10.5, DWRITE_FONT_WEIGHT_NORMAL),
        (FontKind::Small10Semi, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
        (FontKind::Icon13, 13.0, DWRITE_FONT_WEIGHT_NORMAL),
        (FontKind::Icon15, 15.0, DWRITE_FONT_WEIGHT_NORMAL),
        (FontKind::Clock22, 22.0, DWRITE_FONT_WEIGHT_BOLD),
        (FontKind::Val16, 16.0, DWRITE_FONT_WEIGHT_BOLD),
        (FontKind::Title13, 12.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
    ];
    let family_w: Vec<u16> = resolved_font
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let locale_w: Vec<u16> = "vi-VN\0".encode_utf16().collect();

    for (kind, size, weight) in specs {
        let fmt = dwrite.CreateTextFormat(
            PCWSTR(family_w.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale_w.as_ptr()),
        )?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetReadingDirection(DWRITE_READING_DIRECTION_LEFT_TO_RIGHT)?;
        if let Ok(sign) = dwrite.CreateEllipsisTrimmingSign(&fmt) {
            trimming_signs.insert(kind, sign);
        }
        formats.insert(kind, fmt);
    }
    let _ = DWRITE_FONT_WEIGHT_MEDIUM;
    Ok((formats, trimming_signs, resolved_font, nerd_font_found))
}

impl D2DContext {
    pub fn new(font_family: &str) -> windows::core::Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;

            let (formats, trimming_signs, resolved_font, nerd_font_found) =
                build_text_formats(&dwrite, font_family)?;

            let dashed_props = D2D1_STROKE_STYLE_PROPERTIES {
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let dashed_stroke = d2d.CreateStrokeStyle(&dashed_props, Some(&[2.2, 2.0]))?;

            let round_props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                ..Default::default()
            };
            let round_stroke = d2d.CreateStrokeStyle(&round_props, None)?;

            Ok(Self {
                d2d,
                dwrite,
                formats,
                trimming_signs,
                layout_cache: RefCell::new(HashMap::new()),
                measure_cache: RefCell::new(HashMap::new()),
                dashed_stroke,
                round_stroke,
                resolved_font,
                nerd_font_found,
            })
        }
    }

    pub fn clear_text_caches(&self) {
        self.layout_cache.borrow_mut().clear();
        self.measure_cache.borrow_mut().clear();
    }

    pub fn reload_font(&mut self, font_family: &str) -> windows::core::Result<()> {
        let (formats, trimming_signs, resolved_font, nerd_font_found) =
            unsafe { build_text_formats(&self.dwrite, font_family)? };
        self.clear_text_caches();
        self.formats = formats;
        self.trimming_signs = trimming_signs;
        self.resolved_font = resolved_font;
        self.nerd_font_found = nerd_font_found;
        Ok(())
    }

    pub fn format(&self, kind: FontKind) -> &IDWriteTextFormat {
        &self.formats[&kind]
    }

    pub fn trimming_sign(&self, kind: FontKind) -> Option<&IDWriteInlineObject> {
        self.trimming_signs.get(&kind)
    }

    /// Creates a fresh device-independent `IDWriteTextLayout` without inserting into the cache.
    pub(crate) fn create_text_layout_uncached(
        &self,
        text: &str,
        kind: FontKind,
        align: TextAlign,
        max_w: f32,
        max_h: f32,
    ) -> Option<IDWriteTextLayout> {
        let mut stack = [0u16; 128];
        let heap: Vec<u16>;
        let wide: &[u16] = if text.len() <= stack.len() {
            let mut n = 0;
            for u in text.encode_utf16() {
                stack[n] = u;
                n += 1;
            }
            &stack[..n]
        } else {
            heap = text.encode_utf16().collect();
            &heap
        };
        unsafe {
            let fmt = self.format(kind);
            let layout: IDWriteTextLayout =
                self.dwrite.CreateTextLayout(wide, fmt, max_w, max_h).ok()?;
            let _ = layout.SetTextAlignment(match align {
                TextAlign::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                TextAlign::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                TextAlign::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            let trim = DWRITE_TRIMMING {
                granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                delimiter: 0,
                delimiterCount: 0,
            };
            let _ = layout.SetTrimming(&trim, self.trimming_sign(kind));
            Some(layout)
        }
    }

    /// Returns a cached device-independent `IDWriteTextLayout` for `(text, kind, align, max_w, max_h)`.
    pub(crate) fn get_or_create_text_layout(
        &self,
        text: &str,
        kind: FontKind,
        align: TextAlign,
        max_w: f32,
        max_h: f32,
    ) -> Option<IDWriteTextLayout> {
        let max_w_bits = max_w.to_bits();
        let max_h_bits = max_h.to_bits();
        let key = hash_text_key(text, kind, align as u8, max_w_bits, max_h_bits);
        if let Some(hit) = self.layout_cache.borrow().get(&key) {
            if hit.kind == kind
                && hit.align == align
                && hit.max_w_bits == max_w_bits
                && hit.max_h_bits == max_h_bits
                && hit.text == text
            {
                return Some(hit.layout.clone());
            }
        }
        let layout = self.create_text_layout_uncached(text, kind, align, max_w, max_h)?;
        let mut cache = self.layout_cache.borrow_mut();
        if cache.len() >= MAX_TEXT_LAYOUT_CACHE {
            cache.clear();
        }
        cache.insert(
            key,
            CachedTextLayout {
                text: text.to_string(),
                kind,
                align,
                max_w_bits,
                max_h_bits,
                layout: layout.clone(),
            },
        );
        Some(layout)
    }

    pub fn measure_text(&self, text: &str, kind: FontKind) -> f32 {
        if text.is_empty() {
            return 0.0;
        }
        let key = hash_text_key(text, kind, 0xFF, 0, 0);
        if let Some((cached_text, cached_kind, width)) = self.measure_cache.borrow().get(&key) {
            if *cached_kind == kind && cached_text == text {
                return *width;
            }
        }
        let mut stack = [0u16; 128];
        let heap: Vec<u16>;
        let wide: &[u16] = if text.len() <= stack.len() {
            let mut n = 0;
            for u in text.encode_utf16() {
                stack[n] = u;
                n += 1;
            }
            &stack[..n]
        } else {
            heap = text.encode_utf16().collect();
            &heap
        };
        let measured = unsafe {
            let Ok(layout) = self
                .dwrite
                .CreateTextLayout(wide, self.format(kind), 4000.0, 200.0)
            else {
                return (text.chars().count() as f32) * 7.2;
            };
            let mut metrics = Default::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.widthIncludingTrailingWhitespace.max(metrics.width)
            } else {
                (text.chars().count() as f32) * 7.2
            }
        };
        let mut cache = self.measure_cache.borrow_mut();
        if cache.len() >= MAX_TEXT_MEASURE_CACHE {
            cache.clear();
        }
        cache.insert(key, (text.to_string(), kind, measured));
        measured
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_layout_and_measure_caches_hit_and_clear_cleanly() {
        let ctx = D2DContext::new("Segoe UI").expect("D2D context");
        let w1 = ctx.measure_text("FrostBar 12:34", FontKind::Regular12);
        let w2 = ctx.measure_text("FrostBar 12:34", FontKind::Regular12);
        assert!(w1 > 0.0);
        assert_eq!(w1, w2);
        assert_eq!(ctx.measure_cache.borrow().len(), 1);

        let l1 = ctx
            .get_or_create_text_layout("Control", FontKind::Title13, TextAlign::Left, 200.0, 24.0)
            .expect("layout 1");
        let l2 = ctx
            .get_or_create_text_layout("Control", FontKind::Title13, TextAlign::Left, 200.0, 24.0)
            .expect("layout 2");
        assert_eq!(l1, l2);
        assert_eq!(ctx.layout_cache.borrow().len(), 1);

        ctx.clear_text_caches();
        assert!(ctx.layout_cache.borrow().is_empty());
        assert!(ctx.measure_cache.borrow().is_empty());
    }
}
