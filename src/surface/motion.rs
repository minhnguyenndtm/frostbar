use std::sync::atomic::{AtomicU8, Ordering};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use super::GlassPointer;

const A11Y_INITIALIZED: u8 = 1 << 0;
const A11Y_REDUCE_MOTION: u8 = 1 << 1;
const A11Y_REDUCE_TRANSPARENCY: u8 = 1 << 2;
const A11Y_HIGH_CONTRAST: u8 = 1 << 3;

static A11Y_CACHE: AtomicU8 = AtomicU8::new(0);

fn query_accessibility_flags() -> u8 {
    let mut flags = A11Y_INITIALIZED;

    let mut animations_enabled: i32 = 1;
    let anim_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut animations_enabled as *mut i32 as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if anim_ok.is_ok() && animations_enabled == 0 {
        flags |= A11Y_REDUCE_MOTION;
    }

    let mut transparency_val: u32 = 1;
    let mut size = std::mem::size_of::<u32>() as u32;
    let tp_status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("EnableTransparency"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut transparency_val as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    if tp_status == ERROR_SUCCESS && transparency_val == 0 {
        flags |= A11Y_REDUCE_TRANSPARENCY;
    }

    let mut hc = HIGHCONTRASTW {
        cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let hc_ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut HIGHCONTRASTW as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    if hc_ok.is_ok() && (hc.dwFlags.0 & HCF_HIGHCONTRASTON.0) != 0 {
        flags |= A11Y_HIGH_CONTRAST;
    }

    flags
}

/// Re-reads Windows accessibility preferences (call at startup and on `WM_SETTINGCHANGE`).
pub fn refresh_system_accessibility() {
    A11Y_CACHE.store(query_accessibility_flags(), Ordering::Release);
}

fn accessibility_flags() -> u8 {
    let cached = A11Y_CACHE.load(Ordering::Acquire);
    if cached & A11Y_INITIALIZED != 0 {
        return cached;
    }
    let fresh = query_accessibility_flags();
    A11Y_CACHE.store(fresh, Ordering::Release);
    fresh
}

static CALM_MOTION_OVERRIDE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Enables or disables runtime calm-motion override (e.g. battery saver context rule).
pub fn set_calm_motion_override(calm: bool) {
    CALM_MOTION_OVERRIDE.store(calm, Ordering::Release);
}

pub fn calm_motion_override() -> bool {
    CALM_MOTION_OVERRIDE.load(Ordering::Acquire)
}

/// Honors Windows' "Show animations in Windows" accessibility setting (`Reduce Motion`)
/// and any active runtime calm-motion context rule.
pub fn system_reduce_motion() -> bool {
    (accessibility_flags() & A11Y_REDUCE_MOTION != 0)
        || CALM_MOTION_OVERRIDE.load(Ordering::Acquire)
}

/// Honors Windows' "Transparency effects" setting (`EnableTransparency == 0`).
pub fn system_reduce_transparency() -> bool {
    accessibility_flags() & A11Y_REDUCE_TRANSPARENCY != 0
}

/// Honors Windows' Contrast Themes setting (`SPI_GETHIGHCONTRAST`).
pub fn system_high_contrast() -> bool {
    accessibility_flags() & A11Y_HIGH_CONTRAST != 0
}

/// Active `.interactive()` touch/click expansion & specular flash payload passed to Direct2D.
#[derive(Clone, Copy, Debug)]
pub struct GlassPress {
    pub rect: D2D_RECT_F,
    pub inflate_px: f32,
    pub glow: f32,
}

/// Smooth `.interactive()` press pulse (brief liquid expand + specular flash, then viscous settle).
#[derive(Clone, Copy, Debug, Default)]
pub struct PressPulse {
    rect: Option<D2D_RECT_F>,
    started_at: Option<Instant>,
    duration_ms: u64,
}

impl PressPulse {
    pub fn trigger(&mut self, rect: D2D_RECT_F) {
        self.rect = Some(rect);
        self.started_at = Some(Instant::now());
        self.duration_ms = 240;
    }

    pub fn clear(&mut self) {
        self.rect = None;
        self.started_at = None;
    }

    pub fn is_active(&self) -> bool {
        self.started_at.is_some()
    }

    /// Sample current press state at `now`. Automatically clears once settled.
    pub fn sample(&mut self, now: Instant) -> Option<GlassPress> {
        let (rect, started) = (self.rect?, self.started_at?);
        let elapsed = now.saturating_duration_since(started);
        let dur = Duration::from_millis(self.duration_ms.max(1));
        if elapsed >= dur {
            self.clear();
            return None;
        }
        let t = (elapsed.as_secs_f32() / dur.as_secs_f32()).clamp(0.0, 1.0);
        // Fast organic swell (0..0.32), then slow viscous settle back (0.32..1.0).
        let envelope = if t < 0.32 {
            let p = t / 0.32;
            1.0 - (1.0 - p) * (1.0 - p)
        } else {
            let p = (t - 0.32) / 0.68;
            (1.0 - p).powi(3)
        };
        let inflate_max = 1.75;
        Some(GlassPress {
            rect,
            inflate_px: inflate_max * envelope,
            glow: 0.32 * envelope,
        })
    }
}

/// Viscous critically-damped liquid droplet physics for smooth workspace pill sliding.
#[derive(Clone, Copy, Debug, Default)]
pub struct LiquidDroplet {
    pub x: f32,
    pub w: f32,
    pub vx: f32,
    pub vw: f32,
    pub target_x: f32,
    pub target_w: f32,
    pub active: bool,
    pub visible: bool,
}

impl LiquidDroplet {
    pub fn clear(&mut self) {
        self.visible = false;
        self.active = false;
        self.vx = 0.0;
        self.vw = 0.0;
    }

    pub fn snap_to(&mut self, x: f32, w: f32) {
        self.x = x;
        self.w = w;
        self.vx = 0.0;
        self.vw = 0.0;
        self.target_x = x;
        self.target_w = w;
        self.visible = true;
        self.active = false;
    }

    pub fn set_target(&mut self, x: f32, w: f32) {
        if !self.visible {
            self.x = x;
            self.w = w;
            self.vx = 0.0;
            self.vw = 0.0;
            self.target_x = x;
            self.target_w = w;
            self.visible = true;
            self.active = false;
            return;
        }
        if (self.target_x - x).abs() > 0.25 || (self.target_w - w).abs() > 0.25 {
            self.target_x = x;
            self.target_w = w;
            self.active = true;
        }
    }

    /// Advance the viscous liquid spring by `dt` seconds. Returns true while still moving.
    pub fn step(&mut self, dt: f32) -> bool {
        if !self.visible || !self.active {
            return false;
        }
        // Sub-step in <= 1/60s slices so busy-GPU stalls keep identical spring timing and stability.
        const MAX_SUB_DT: f32 = 1.0 / 60.0;
        let mut rem = dt.clamp(0.001, 0.25);
        // Apple elastic fluid curve: brisker, gently buoyant droplet settle.
        let (omega, zeta) = (12.5f32, 0.80f32);
        let k = omega * omega;
        let c = 2.0 * zeta * omega;

        while rem > 1e-6 {
            let h = rem.min(MAX_SUB_DT);
            rem -= h;

            let ax = (self.target_x - self.x) * k - self.vx * c;
            self.vx += ax * h;
            self.x += self.vx * h;

            let aw = (self.target_w - self.w) * k - self.vw * c;
            self.vw += aw * h;
            self.w += self.vw * h;

            let done = (self.target_x - self.x).abs() < 0.08
                && self.vx.abs() < 0.20
                && (self.target_w - self.w).abs() < 0.08
                && self.vw.abs() < 0.20;
            if done {
                self.x = self.target_x;
                self.w = self.target_w;
                self.vx = 0.0;
                self.vw = 0.0;
                self.active = false;
                return false;
            }
        }
        true
    }

    /// Compute the droplet rect with subtle trailing liquid stretch and vertical neck pinch.
    pub fn render_rect(&self, top: f32, bottom: f32) -> Option<D2D_RECT_F> {
        if !self.visible || self.w <= 1.0 {
            return None;
        }
        let speed = self.vx.abs();
        let stretch = (speed * 0.036).min(15.0);
        let (left_ext, right_ext) = if self.vx >= 0.0 {
            // Trailing tail lags softly behind; leading edge reaches gently forward.
            (stretch * 0.72, stretch * 0.28)
        } else {
            (stretch * 0.28, stretch * 0.72)
        };
        let h = (bottom - top).max(2.0);
        let pinch = (speed * 0.0042).min((h * 0.10).min(1.8));
        Some(D2D_RECT_F {
            left: self.x - left_ext,
            top: top + pinch,
            right: self.x + self.w + right_ext,
            bottom: bottom - pinch,
        })
    }

    /// Vertical variant of `render_rect` for list selection rows (Palette / Switcher).
    pub fn render_rect_vertical(&self, left: f32, right: f32) -> Option<D2D_RECT_F> {
        if !self.visible || self.w <= 1.0 {
            return None;
        }
        let speed = self.vx.abs();
        let stretch = (speed * 0.024).min(10.0);
        let (top_ext, bot_ext) = if self.vx >= 0.0 {
            (stretch * 0.72, stretch * 0.28)
        } else {
            (stretch * 0.28, stretch * 0.72)
        };
        let w = (right - left).max(4.0);
        let pinch = (speed * 0.003).min((w * 0.015).min(2.5));
        Some(D2D_RECT_F {
            left: left + pinch,
            top: self.x - top_ext,
            right: right - pinch,
            bottom: self.x + self.w + bot_ext,
        })
    }
}

/// Viscous pointer inertia for glass specular spotlight and refractive rim lighting.
#[derive(Clone, Copy, Debug, Default)]
pub struct SmoothPointer {
    pub x: f32,
    pub y: f32,
    pub target_x: f32,
    pub target_y: f32,
    pub intensity: f32,
    pub target_intensity: f32,
    pub has_pos: bool,
    pub active: bool,
}

impl SmoothPointer {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_target(&mut self, x: f32, y: f32) {
        if !self.has_pos || self.intensity < 0.02 {
            self.x = x;
            self.y = y;
            self.has_pos = true;
        }
        self.target_x = x;
        self.target_y = y;
        self.target_intensity = 1.0;
        self.active = true;
    }

    pub fn clear_target(&mut self) {
        if self.intensity > 0.005 || self.target_intensity > 0.0 {
            self.target_intensity = 0.0;
            self.active = true;
        }
    }

    pub fn step(&mut self, dt: f32) -> bool {
        if !self.active {
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        // Slow smooth liquid chase for pointer glow + gentle fade out on leave.
        let pos_blend = 1.0 - (-7.8 * dt).exp();
        let int_rate = if self.target_intensity > self.intensity {
            8.5
        } else {
            5.8
        };
        let int_blend = 1.0 - (-int_rate * dt).exp();

        self.x += (self.target_x - self.x) * pos_blend;
        self.y += (self.target_y - self.y) * pos_blend;
        self.intensity += (self.target_intensity - self.intensity) * int_blend;

        let settled = (self.target_x - self.x).abs() < 0.15
            && (self.target_y - self.y).abs() < 0.15
            && (self.target_intensity - self.intensity).abs() < 0.008;
        if settled {
            self.x = self.target_x;
            self.y = self.target_y;
            self.intensity = self.target_intensity;
            if self.intensity <= 0.008 {
                self.intensity = 0.0;
                self.has_pos = false;
            }
            self.active = false;
            false
        } else {
            true
        }
    }

    pub fn glass_pointer(&self) -> Option<GlassPointer> {
        if self.has_pos && self.intensity > 0.008 {
            Some(GlassPointer {
                x: self.x,
                y: self.y,
                intensity: self.intensity.clamp(0.0, 1.0),
            })
        } else {
            None
        }
    }
}

/// Smooth ease-out entrance animation (position drift + alpha fade) for Popup and OSD windows.
#[derive(Clone, Copy, Debug, Default)]
pub struct FlowEntrance {
    started_at: Option<Instant>,
    duration_ms: u64,
    dy_start_px: f32,
}

impl FlowEntrance {
    pub fn start(&mut self, dy_start_px: f32, duration_ms: u64) {
        self.started_at = Some(Instant::now());
        self.duration_ms = duration_ms.max(1);
        self.dy_start_px = dy_start_px;
    }

    pub fn clear(&mut self) {
        self.started_at = None;
    }

    pub fn is_active(&self) -> bool {
        self.started_at.is_some()
    }

    /// Sample `(offset_y_px, alpha_u8, still_running)`.
    pub fn sample(&mut self, now: Instant) -> (i32, u8, bool) {
        let Some(started) = self.started_at else {
            return (0, 255, false);
        };
        let elapsed = now.saturating_duration_since(started);
        let dur = Duration::from_millis(self.duration_ms);
        if elapsed >= dur {
            self.started_at = None;
            return (0, 255, false);
        }
        let t = (elapsed.as_secs_f32() / dur.as_secs_f32()).clamp(0.0, 1.0);
        // Ease-out quartic: silky slow deceleration like a settling water droplet.
        let eased = 1.0 - (1.0 - t).powi(4);
        let dy = (self.dy_start_px * (1.0 - eased)).round() as i32;
        let alpha = (28.0 + 227.0 * eased).round().clamp(28.0, 255.0) as u8;
        (dy, alpha, true)
    }
}

/// Per-island smoothed horizontal pointer for macOS Dock-style magnification waves.
#[derive(Clone, Copy, Debug, Default)]
struct IslandDock {
    x: f32,
    target_x: f32,
    intensity: f32,
    target_intensity: f32,
    has_pos: bool,
    active: bool,
}

impl IslandDock {
    fn set_target(&mut self, x: f32) {
        if self.has_pos
            && !self.active
            && (self.x - x).abs() < 0.12
            && (self.intensity - 1.0).abs() < 0.006
        {
            return;
        }
        if !self.has_pos || self.intensity < 0.02 {
            self.x = x;
            self.has_pos = true;
        }
        self.target_x = x;
        self.target_intensity = 1.0;
        self.active = true;
    }

    fn clear_target(&mut self) {
        if self.intensity > 0.005 || self.target_intensity > 0.0 {
            self.target_intensity = 0.0;
            self.active = true;
        }
    }

    fn step(&mut self, dt: f32) -> bool {
        if !self.active {
            return false;
        }
        let dt = dt.clamp(0.001, 0.05);
        let pos_blend = 1.0 - (-18.0 * dt).exp();
        let int_rate = if self.target_intensity > self.intensity {
            16.0
        } else {
            11.0
        };
        let int_blend = 1.0 - (-int_rate * dt).exp();

        self.x += (self.target_x - self.x) * pos_blend;
        self.intensity += (self.target_intensity - self.intensity) * int_blend;

        let settled = (self.target_x - self.x).abs() < 0.12
            && (self.target_intensity - self.intensity).abs() < 0.006;
        if settled {
            self.x = self.target_x;
            self.intensity = self.target_intensity;
            if self.intensity <= 0.006 {
                self.intensity = 0.0;
                self.has_pos = false;
            }
            self.active = false;
            false
        } else {
            true
        }
    }

    /// Continuous Gaussian dock wave weight (`0.0..=1.0`) for an item rect on this island.
    fn weight_for(&self, rect: D2D_RECT_F) -> f32 {
        if !self.has_pos || self.intensity <= 0.005 {
            return 0.0;
        }
        let rw = (rect.right - rect.left).max(1.0);
        // Inset core lets narrow icons peak at center while wide capsules peak across their body.
        let inset = (rw * 0.5).min(12.0);
        let core_l = rect.left + inset;
        let core_r = rect.right - inset;
        let d = if self.x < core_l {
            core_l - self.x
        } else if self.x > core_r {
            self.x - core_r
        } else {
            0.0
        };
        if d >= 66.0 {
            return 0.0;
        }
        let sigma = 19.0f32;
        let g = (-0.5 * (d / sigma).powi(2)).exp();
        let tail = (1.0 - (d / 66.0).powi(4)).clamp(0.0, 1.0);
        (g * tail * self.intensity).clamp(0.0, 1.0)
    }
}

/// Independent macOS Dock hover wave state for the 3 floating bar islands (0=left, 1=center, 2=right).
#[derive(Clone, Copy, Debug, Default)]
pub struct DockHover {
    islands: [IslandDock; 3],
}

impl DockHover {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn set_target(&mut self, island_idx: usize, x: f32) {
        for (i, isl) in self.islands.iter_mut().enumerate() {
            if i == island_idx {
                isl.set_target(x);
            } else {
                isl.clear_target();
            }
        }
    }

    pub fn clear_all(&mut self) {
        for isl in &mut self.islands {
            isl.clear_target();
        }
    }

    pub fn is_active(&self) -> bool {
        self.islands.iter().any(|isl| isl.active)
    }

    pub fn step(&mut self, dt: f32) -> bool {
        let mut any = false;
        for isl in &mut self.islands {
            if isl.step(dt) {
                any = true;
            }
        }
        any
    }

    pub fn island_intensity(&self, island_idx: usize) -> f32 {
        self.islands
            .get(island_idx)
            .map_or(0.0, |isl| isl.intensity.clamp(0.0, 1.0))
    }

    pub fn weight_for(&self, island_idx: usize, rect: D2D_RECT_F) -> f32 {
        self.islands
            .get(island_idx)
            .map_or(0.0, |isl| isl.weight_for(rect))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: f32, right: f32) -> D2D_RECT_F {
        D2D_RECT_F {
            left,
            top: 5.0,
            right,
            bottom: 27.0,
        }
    }

    #[test]
    fn dock_hover_gaussian_wave_and_settle() {
        let mut dock = DockHover::default();
        assert!(!dock.is_active());

        // Hover icon center at x=31 inside left island (idx 0)
        dock.set_target(0, 31.0);
        assert!(dock.is_active());
        for _ in 0..45 {
            dock.step(0.016);
        }
        assert!(!dock.is_active(), "must settle to 0% idle CPU");
        assert!((dock.island_intensity(0) - 1.0).abs() < 0.01);
        assert_eq!(dock.island_intensity(1), 0.0);

        let hovered = dock.weight_for(0, rect(20.0, 42.0));
        let neighbor = dock.weight_for(0, rect(45.0, 67.0));
        let far = dock.weight_for(0, rect(140.0, 162.0));
        assert!(hovered > 0.99, "hovered={hovered}");
        assert!(
            neighbor > 0.30 && neighbor < 0.55,
            "neighbor should lift gently: {neighbor}"
        );
        assert_eq!(far, 0.0);

        // Wide capsule (120px) stays at peak across its interior
        dock.set_target(1, 520.0);
        for _ in 0..45 {
            dock.step(0.016);
        }
        assert!(dock.weight_for(1, rect(500.0, 620.0)) > 0.99);
        assert_eq!(
            dock.island_intensity(0),
            0.0,
            "previous island settled cleanly"
        );

        // Stationary duplicate move must not wake animation timer
        dock.set_target(1, 520.0);
        assert!(!dock.is_active());

        // Leave settles back to zero
        dock.clear_all();
        assert!(dock.is_active());
        for _ in 0..60 {
            dock.step(0.016);
        }
        assert!(!dock.is_active());
        assert_eq!(dock.island_intensity(1), 0.0);
    }
}
