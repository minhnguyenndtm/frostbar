use std::cell::Cell;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use super::{ThemePalette, ThemePreset};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GlassVariant {
    Regular = 0,
    Clear = 1,
    Tinted = 2,
}

impl GlassVariant {
    pub fn parse_strict(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "regular" => Some(Self::Regular),
            "clear" => Some(Self::Clear),
            "tinted" => Some(Self::Tinted),
            _ => None,
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::parse_strict(name).unwrap_or(Self::Regular)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Regular => "regular",
            Self::Clear => "clear",
            Self::Tinted => "tinted",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Regular => Self::Clear,
            Self::Clear => Self::Tinted,
            Self::Tinted => Self::Regular,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Clear,
            2 => Self::Tinted,
            _ => Self::Regular,
        }
    }

    pub fn blur_sigma(self) -> f32 {
        match self {
            Self::Clear => 2.4,
            Self::Regular => 5.8,
            Self::Tinted => 9.2,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GlassAppearance {
    Auto = 0,
    Light = 1,
    Dark = 2,
}

impl GlassAppearance {
    pub fn parse_strict(name: &str) -> Option<Self> {
        match name.trim().to_ascii_lowercase().as_str() {
            "auto" => Some(Self::Auto),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            _ => None,
        }
    }

    pub fn parse(name: &str) -> Self {
        Self::parse_strict(name).unwrap_or(Self::Auto)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::Light,
            Self::Light => Self::Dark,
            Self::Dark => Self::Auto,
        }
    }

    pub fn as_u8(self) -> u8 {
        self as u8
    }

    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::Auto,
        }
    }
}

pub struct GlassBackdrop {
    pub rev: u64,
    /// Clean unblurred wallpaper slice (<= 480px wide/tall) for Apple Liquid Glass optical lensing.
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
    /// Mean perceived luminance (`0.0..=1.0`) of top band (drives top Bar adaptive tone).
    pub top_luma: f32,
    /// Mean perceived luminance (`0.0..=1.0`) of bottom band (drives bottom Bar adaptive tone).
    pub bottom_luma: f32,
    /// Mean perceived luminance (`0.0..=1.0`) of full wallpaper (drives Popup/OSD/Tooltip tone).
    pub avg_luma: f32,
}

static GLASS_BACKDROP: OnceLock<RwLock<Option<Arc<GlassBackdrop>>>> = OnceLock::new();
static GLASS_BACKDROP_REV: AtomicU64 = AtomicU64::new(0);
static GLASS_VARIANT: AtomicU8 = AtomicU8::new(GlassVariant::Regular as u8);
static GLASS_APPEARANCE: AtomicU8 = AtomicU8::new(GlassAppearance::Auto as u8);

thread_local! {
    static SURFACE_PALETTE_OVERRIDE: Cell<Option<ThemePalette>> = const { Cell::new(None) };
}

struct SurfaceToneGuard(Option<ThemePalette>);

impl Drop for SurfaceToneGuard {
    fn drop(&mut self) {
        SURFACE_PALETTE_OVERRIDE.with(|c| c.set(self.0));
    }
}

pub fn glass_variant() -> GlassVariant {
    GlassVariant::from_u8(GLASS_VARIANT.load(Ordering::Acquire))
}

pub fn set_glass_variant(variant: GlassVariant) {
    GLASS_VARIANT.store(variant.as_u8(), Ordering::Release);
}

pub fn glass_appearance() -> GlassAppearance {
    GlassAppearance::from_u8(GLASS_APPEARANCE.load(Ordering::Acquire))
}

pub fn set_glass_appearance(appearance: GlassAppearance) {
    GLASS_APPEARANCE.store(appearance.as_u8(), Ordering::Release);
    if active_base().liquid_glass {
        let next = match appearance {
            GlassAppearance::Light => ThemePalette::apple_liquid_light(),
            GlassAppearance::Dark | GlassAppearance::Auto => ThemePalette::apple_liquid_dark(),
        };
        set_active(next);
    }
}

/// Hysteresis-guarded light/dark selection for an Apple Liquid Glass surface.
pub fn resolve_surface_is_light(luma: f32, prev_is_light: Option<bool>) -> bool {
    match glass_appearance() {
        GlassAppearance::Light => true,
        GlassAppearance::Dark => false,
        GlassAppearance::Auto => {
            let l = luma.clamp(0.0, 1.0);
            match prev_is_light {
                Some(true) => l > 0.49,
                Some(false) => l >= 0.57,
                None => l >= 0.53,
            }
        }
    }
}

/// Temporarily overrides `theme::active()` with the matching Light or Dark Apple crystal ink
/// palette for the duration of `f`. Restores safely on panic/unwind and supports nesting.
pub fn with_surface_tone<R>(is_light: bool, f: impl FnOnce() -> R) -> R {
    if !active_base().liquid_glass {
        return f();
    }
    let next = if is_light {
        ThemePalette::apple_liquid_light()
    } else {
        ThemePalette::apple_liquid_dark()
    };
    let prev = SURFACE_PALETTE_OVERRIDE.with(|c| c.replace(Some(next)));
    let _guard = SurfaceToneGuard(prev);
    f()
}

fn glass_backdrop_slot() -> &'static RwLock<Option<Arc<GlassBackdrop>>> {
    GLASS_BACKDROP.get_or_init(|| RwLock::new(None))
}

pub fn set_glass_backdrop(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    top_luma: f32,
    avg_luma: f32,
) -> u64 {
    set_glass_backdrop_bands(width, height, bgra, top_luma, avg_luma, avg_luma)
}

pub fn set_glass_backdrop_bands(
    width: u32,
    height: u32,
    bgra: Vec<u8>,
    top_luma: f32,
    bottom_luma: f32,
    avg_luma: f32,
) -> u64 {
    let rev = GLASS_BACKDROP_REV.fetch_add(1, Ordering::AcqRel) + 1;
    if let Ok(mut guard) = glass_backdrop_slot().write() {
        *guard = Some(Arc::new(GlassBackdrop {
            rev,
            width,
            height,
            bgra,
            top_luma: top_luma.clamp(0.0, 1.0),
            bottom_luma: bottom_luma.clamp(0.0, 1.0),
            avg_luma: avg_luma.clamp(0.0, 1.0),
        }));
    }
    rev
}

pub fn clear_glass_backdrop() {
    GLASS_BACKDROP_REV.fetch_add(1, Ordering::AcqRel);
    if let Ok(mut guard) = glass_backdrop_slot().write() {
        *guard = None;
    }
}

pub fn glass_backdrop() -> Option<Arc<GlassBackdrop>> {
    glass_backdrop_slot().read().ok().and_then(|g| g.clone())
}

pub fn glass_backdrop_rev() -> u64 {
    GLASS_BACKDROP_REV.load(Ordering::Acquire)
}

static ACTIVE_PALETTE: OnceLock<RwLock<ThemePalette>> = OnceLock::new();

fn active_slot() -> &'static RwLock<ThemePalette> {
    ACTIVE_PALETTE.get_or_init(|| RwLock::new(ThemePalette::frost()))
}

pub fn active_base() -> ThemePalette {
    active_slot()
        .read()
        .map(|guard| *guard)
        .unwrap_or_else(|_| ThemePalette::frost())
}

pub fn active() -> ThemePalette {
    SURFACE_PALETTE_OVERRIDE
        .with(|c| c.get())
        .unwrap_or_else(active_base)
}

pub fn set_active(palette: ThemePalette) {
    if let Ok(mut guard) = active_slot().write() {
        *guard = palette;
    }
}

pub fn apply_preset(name: &str) -> ThemePreset {
    let preset = ThemePreset::parse(name);
    let palette = match preset {
        ThemePreset::Frost => Some(ThemePalette::frost()),
        ThemePreset::Catppuccin => Some(ThemePalette::catppuccin()),
        ThemePreset::Nord => Some(ThemePalette::nord()),
        ThemePreset::Gruvbox => Some(ThemePalette::gruvbox()),
        ThemePreset::Wallpaper => None,
        ThemePreset::LiquidGlass => Some(match glass_appearance() {
            GlassAppearance::Light => ThemePalette::apple_liquid_light(),
            GlassAppearance::Dark | GlassAppearance::Auto => ThemePalette::apple_liquid_dark(),
        }),
    };
    if let Some(palette) = palette {
        set_active(palette);
    }
    if !preset.uses_glass() {
        clear_glass_backdrop();
    }
    preset
}
