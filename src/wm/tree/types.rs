#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }
    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }
    pub fn center(self) -> (i32, i32) {
        (self.left + self.width() / 2, self.top + self.height() / 2)
    }
    pub fn contains_point(self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
    pub fn centered(self, w: i32, h: i32) -> Self {
        let cw = w.min(self.width()).max(120);
        let ch = h.min(self.height()).max(80);
        let left = self.left + (self.width() - cw) / 2;
        let top = self.top + (self.height() - ch) / 2;
        Self {
            left,
            top,
            right: left + cw,
            bottom: top + ch,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonitorRect {
    pub id: String,
    pub device_name: String,
    pub rect: Rect,
    pub dpi: f32,
    pub is_primary: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitDir {
    #[default]
    Horizontal,
    Vertical,
}

impl SplitDir {
    pub fn as_str(self) -> &'static str {
        match self {
            SplitDir::Horizontal => "horizontal",
            SplitDir::Vertical => "vertical",
        }
    }

    pub fn toggled(self) -> Self {
        match self {
            SplitDir::Horizontal => SplitDir::Vertical,
            SplitDir::Vertical => SplitDir::Horizontal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapPreset {
    Left,
    Right,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Center,
    Pip,
}

impl SnapPreset {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "top-left" => Some(Self::TopLeft),
            "top-right" => Some(Self::TopRight),
            "bottom-left" => Some(Self::BottomLeft),
            "bottom-right" => Some(Self::BottomRight),
            "center" => Some(Self::Center),
            "pip" => Some(Self::Pip),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::Center => "center",
            Self::Pip => "pip",
        }
    }
}

/// Computes the target floating rectangle inside `usable` for a snap preset,
/// respecting `inner_gap`, `dpi_scale`, and signed multi-monitor coordinates.
pub fn compute_snap_rect(usable: Rect, inner_gap: i32, dpi_scale: f32, preset: SnapPreset) -> Rect {
    let w = usable.width();
    let h = usable.height();
    let gx = inner_gap.max(0).min((w - 2).max(0));
    let gy = inner_gap.max(0).min((h - 2).max(0));
    let left_w = (w - gx).max(0) / 2;
    let right_x = (usable.left + left_w + gx).min(usable.right);
    let top_h = (h - gy).max(0) / 2;
    let bottom_y = (usable.top + top_h + gy).min(usable.bottom);

    match preset {
        SnapPreset::Left => Rect {
            left: usable.left,
            top: usable.top,
            right: usable.left + left_w,
            bottom: usable.bottom,
        },
        SnapPreset::Right => Rect {
            left: right_x,
            top: usable.top,
            right: usable.right,
            bottom: usable.bottom,
        },
        SnapPreset::TopLeft => Rect {
            left: usable.left,
            top: usable.top,
            right: usable.left + left_w,
            bottom: usable.top + top_h,
        },
        SnapPreset::TopRight => Rect {
            left: right_x,
            top: usable.top,
            right: usable.right,
            bottom: usable.top + top_h,
        },
        SnapPreset::BottomLeft => Rect {
            left: usable.left,
            top: bottom_y,
            right: usable.left + left_w,
            bottom: usable.bottom,
        },
        SnapPreset::BottomRight => Rect {
            left: right_x,
            top: bottom_y,
            right: usable.right,
            bottom: usable.bottom,
        },
        SnapPreset::Center => usable.centered(
            (w as f32 * 0.70).round() as i32,
            (h as f32 * 0.75).round() as i32,
        ),
        SnapPreset::Pip => {
            let scale = dpi_scale.max(0.5);
            let min_w = (320.0 * scale).round() as i32;
            let min_h = (180.0 * scale).round() as i32;
            let pw = ((w as f32 * 0.28).round() as i32).max(min_w).min(w);
            let ph = ((h as f32 * 0.28).round() as i32).max(min_h).min(h);
            Rect {
                left: usable.right - pw,
                top: usable.bottom - ph,
                right: usable.right,
                bottom: usable.bottom,
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowMode {
    Tiling,
    Floating(Rect),
    Fullscreen,
    Minimized,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowClickOutcome {
    Restored,
    Focused,
    Minimized,
}

pub const MIN_OPACITY_PCT: u8 = 30;
pub const MAX_OPACITY_PCT: u8 = 100;
pub const TOGGLE_OPACITY_PCT: u8 = 85;

pub fn opacity_pct_to_alpha(pct: u8) -> u8 {
    ((pct.clamp(MIN_OPACITY_PCT, MAX_OPACITY_PCT) as u32 * 255 + 50) / 100) as u8
}

#[derive(Clone, Debug)]
pub struct ManagedWindow {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
    pub process_name: String,
    pub workspace_id: String,
    pub mode: WindowMode,
    pub prev_non_fs_mode: Option<WindowMode>,
    pub prev_non_min_mode: Option<WindowMode>,
    /// Minimum visible frame size `(width, height)` derived from `WM_GETMINMAXINFO`.
    pub min_size: (i32, i32),
    pub sticky: bool,
    pub opacity_pct: u8,
    pub topmost: bool,
    pub has_notification: bool,
    pub border_override: Option<bool>,
}
