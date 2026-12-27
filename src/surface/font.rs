use std::collections::HashMap;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Factory, ID2D1StrokeStyle, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_CUSTOM, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_LINE_JOIN_ROUND,
    D2D1_STROKE_STYLE_PROPERTIES,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteInlineObject, IDWriteTextFormat,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_BOLD, DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL,
    DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_READING_DIRECTION_LEFT_TO_RIGHT, DWRITE_WORD_WRAPPING_NO_WRAP,
};

use crate::core::theme;

#[derive(Clone, Copy, Debug)]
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

pub struct D2DContext {
    formats: HashMap<FontKind, IDWriteTextFormat>,
    trimming_signs: HashMap<FontKind, IDWriteInlineObject>,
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
                dashed_stroke,
                round_stroke,
                resolved_font,
                nerd_font_found,
            })
        }
    }

    pub fn reload_font(&mut self, font_family: &str) -> windows::core::Result<()> {
        let (formats, trimming_signs, resolved_font, nerd_font_found) =
            unsafe { build_text_formats(&self.dwrite, font_family)? };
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

    pub fn measure_text(&self, text: &str, kind: FontKind) -> f32 {
        if text.is_empty() {
            return 0.0;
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
        unsafe {
            let Ok(layout) = self
                .dwrite
                .CreateTextLayout(wide, self.format(kind), 4000.0, 200.0)
            else {
                return (text.chars().count() as f32) * 7.2;
            };
            let _ = layout.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
            let mut metrics = Default::default();
            if layout.GetMetrics(&mut metrics).is_ok() {
                metrics.widthIncludingTrailingWhitespace.max(metrics.width)
            } else {
                (text.chars().count() as f32) * 7.2
            }
        }
    }
}
