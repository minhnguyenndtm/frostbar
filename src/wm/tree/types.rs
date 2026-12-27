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
}
