mod apple_panel;
mod glass_controls;
mod primitives;

use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;

pub const TAHOE_VALUE_W: f32 = 42.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassKind {
    Bar,
    Popup,
    PopupText,
    Osd,
    Tooltip,
}

/// Apple Liquid Glass button/control tiers (`.glass`, `.glassProminent`, `.interactive()`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GlassControlStyle {
    Regular,
    Hover,
    Prominent,
    Danger,
    DangerProminent,
    Warn,
    Accent,
    Container,
}

/// Smoothed pointer position (surface logical DIPs) driving glass specular spotlight & rim angle.
#[derive(Clone, Copy, Debug)]
pub struct GlassPointer {
    pub x: f32,
    pub y: f32,
    pub intensity: f32,
}

fn pointer_proximity(rect: D2D_RECT_F, pt: GlassPointer, falloff_px: f32) -> f32 {
    if pt.intensity <= 0.005 || falloff_px <= 0.0 {
        return 0.0;
    }
    let dx = if pt.x < rect.left {
        rect.left - pt.x
    } else if pt.x > rect.right {
        pt.x - rect.right
    } else {
        0.0
    };
    let dy = if pt.y < rect.top {
        rect.top - pt.y
    } else if pt.y > rect.bottom {
        pt.y - rect.bottom
    } else {
        0.0
    };
    let dist = (dx * dx + dy * dy).sqrt();
    let near = (1.0 - dist / falloff_px).clamp(0.0, 1.0);
    // Smoothstep distance falloff for silky transitions between islands.
    let smooth = near * near * (3.0 - 2.0 * near);
    smooth * pt.intensity.clamp(0.0, 1.0)
}

fn blend_angle_deg(base: f32, target: f32, t: f32) -> f32 {
    let mut diff = (target - base) % 360.0;
    if diff > 180.0 {
        diff -= 360.0;
    } else if diff < -180.0 {
        diff += 360.0;
    }
    base + diff * t.clamp(0.0, 1.0)
}

/// Normalized position of a drawn surface rect within its monitor (0.0..=1.0).
#[derive(Clone, Copy, Debug)]
pub struct ScreenRegion {
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    pub mon_aspect: f32,
}

impl ScreenRegion {
    #[allow(clippy::too_many_arguments)]
    pub fn from_phys_rect(
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
        mon_left: i32,
        mon_top: i32,
        mon_right: i32,
        mon_bottom: i32,
    ) -> Option<Self> {
        let mw = (mon_right - mon_left) as f32;
        let mh = (mon_bottom - mon_top) as f32;
        if mw <= 1.0 || mh <= 1.0 || right <= left || bottom <= top {
            return None;
        }
        Some(Self {
            u0: ((left - mon_left) as f32 / mw).clamp(0.0, 1.0),
            v0: ((top - mon_top) as f32 / mh).clamp(0.0, 1.0),
            u1: ((right - mon_left) as f32 / mw).clamp(0.0, 1.0),
            v1: ((bottom - mon_top) as f32 / mh).clamp(0.0, 1.0),
            mon_aspect: mw / mh,
        })
    }

    /// Computes the exact monitor UV sub-region for a child rect inside a parent surface.
    pub fn sub_region(&self, parent_w: f32, parent_h: f32, child: D2D_RECT_F) -> Option<Self> {
        if parent_w <= 1.0
            || parent_h <= 1.0
            || child.right <= child.left
            || child.bottom <= child.top
        {
            return None;
        }
        let f_l = (child.left / parent_w).clamp(0.0, 1.0);
        let f_r = (child.right / parent_w).clamp(0.0, 1.0);
        let f_t = (child.top / parent_h).clamp(0.0, 1.0);
        let f_b = (child.bottom / parent_h).clamp(0.0, 1.0);
        if f_r <= f_l || f_b <= f_t {
            return None;
        }
        let du = self.u1 - self.u0;
        let dv = self.v1 - self.v0;
        Some(Self {
            u0: self.u0 + du * f_l,
            v0: self.v0 + dv * f_t,
            u1: self.u0 + du * f_r,
            v1: self.v0 + dv * f_b,
            mon_aspect: self.mon_aspect,
        })
    }
}
