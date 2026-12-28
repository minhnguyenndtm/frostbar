use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};

use crate::core::theme;
use crate::surface::{DockHover, LayeredSurface};

/// Transparent vertical bleed around the bar surface so lifted items & shadows never clip.
pub const BAR_BLEED_TOP: i32 = 6;
pub const BAR_BLEED_BOTTOM: i32 = 6;

pub fn bleed_top(bar_offset_y: i32) -> i32 {
    bar_offset_y.clamp(0, BAR_BLEED_TOP)
}

pub fn bleed_top_for(bar_offset_y: i32, bar_bottom: bool) -> i32 {
    if bar_bottom {
        BAR_BLEED_TOP
    } else {
        bleed_top(bar_offset_y)
    }
}

pub fn bleed_bottom_for(bar_offset_y: i32, bar_bottom: bool) -> i32 {
    if bar_bottom {
        bar_offset_y.clamp(0, BAR_BLEED_BOTTOM)
    } else {
        BAR_BLEED_BOTTOM
    }
}

#[derive(Clone, Copy)]
pub(super) struct DockCtx {
    pub(super) dock: DockHover,
    pub(super) island_idx: usize,
    pub(super) max_lift: f32,
    pub(super) clip_top: f32,
    pub(super) clip_bottom: f32,
}

impl DockCtx {
    pub(super) fn weight(self, rect: D2D_RECT_F) -> f32 {
        self.dock.weight_for(self.island_idx, rect)
    }

    pub(super) fn lift(
        self,
        surf: &LayeredSurface,
        rect: D2D_RECT_F,
        radius: f32,
        draw_shadow: bool,
        f: impl FnOnce(),
    ) {
        let w = self.weight(rect);
        with_dock_lift(surf, rect, w, radius, self.max_lift, draw_shadow, f);
    }

    pub(super) fn lift_with_floor(
        self,
        surf: &LayeredSurface,
        rect: D2D_RECT_F,
        min_weight: f32,
        radius: f32,
        draw_shadow: bool,
        f: impl FnOnce(),
    ) {
        let w = self.weight(rect).max(min_weight);
        with_dock_lift(surf, rect, w, radius, self.max_lift, draw_shadow, f);
    }
}

/// Draws `f` with a macOS Dock-style isotropic magnification + subtle upward lift around `rect`.
/// When `draw_shadow` is true, renders a soft two-layer elevation shadow beneath the lifted control.
pub(super) fn with_dock_lift(
    surf: &LayeredSurface,
    rect: D2D_RECT_F,
    weight: f32,
    radius: f32,
    max_lift: f32,
    draw_shadow: bool,
    f: impl FnOnce(),
) {
    if weight <= 0.005 {
        f();
        return;
    }
    let rw = (rect.right - rect.left).max(1.0);
    let cx = (rect.left + rect.right) * 0.5;
    let cy = (rect.top + rect.bottom) * 0.5;
    // Cap horizontal growth to <= 2.5px/side so wide capsules never collide with neighbors.
    let scale = 1.0 + (0.11_f32.min(5.0 / rw.max(20.0))) * weight;
    let dy = -max_lift * weight;

    if draw_shadow && weight > 0.06 {
        let is_light = theme::active().is_light;
        let spread = 1.3 * weight;
        let outer = D2D_RECT_F {
            left: rect.left - spread,
            top: rect.top + 1.1 * weight,
            right: rect.right + spread,
            bottom: rect.bottom + 2.4 * weight,
        };
        let inner = D2D_RECT_F {
            left: rect.left - 0.3 * weight,
            top: rect.top + 0.5 * weight,
            right: rect.right + 0.3 * weight,
            bottom: rect.bottom + 1.3 * weight,
        };
        surf.fill_rounded_rect(
            outer,
            radius + 1.5,
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (if is_light { 0.08 } else { 0.14 }) * weight,
            },
        );
        surf.fill_rounded_rect(
            inner,
            radius + 0.5,
            D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: (if is_light { 0.11 } else { 0.18 }) * weight,
            },
        );
    }

    let prev = surf.get_transform();
    let item_m = Matrix3x2 {
        M11: scale,
        M12: 0.0,
        M21: 0.0,
        M22: scale,
        M31: cx * (1.0 - scale),
        M32: cy * (1.0 - scale) + dy,
    };
    let composed = Matrix3x2 {
        M11: item_m.M11 * prev.M11 + item_m.M12 * prev.M21,
        M12: item_m.M11 * prev.M12 + item_m.M12 * prev.M22,
        M21: item_m.M21 * prev.M11 + item_m.M22 * prev.M21,
        M22: item_m.M21 * prev.M12 + item_m.M22 * prev.M22,
        M31: item_m.M31 * prev.M11 + item_m.M32 * prev.M21 + prev.M31,
        M32: item_m.M31 * prev.M12 + item_m.M32 * prev.M22 + prev.M32,
    };
    surf.set_transform(composed);
    f();
    if draw_shadow && weight > 0.12 && !theme::active().liquid_glass {
        surf.stroke_rounded_rect(
            rect,
            radius,
            D2D1_COLOR_F {
                r: 1.0,
                g: 1.0,
                b: 1.0,
                a: 0.14 * weight,
            },
            1.0,
            None,
        );
    }
    surf.set_transform(prev);
}

/// Centered vertical (top, bottom) coordinates within a bar of logical height `bar_h`.
/// At `bar_h = 32.0`, this matches the original pixel layout exactly.
pub fn vband(bar_h: f32, box_h: f32) -> (f32, f32) {
    let top = ((bar_h - box_h) * 0.5).max(1.0);
    let bottom = (top + box_h).min(bar_h - 1.0);
    (top, bottom)
}
