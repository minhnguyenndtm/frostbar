use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

use crate::config::WmConfig;
use crate::state::{GlazeMonitor, GlazeState, GlazeWindow, GlazeWorkspace};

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
}

#[derive(Clone, Debug)]
pub enum BspNode {
    Leaf(isize),
    Split {
        dir: SplitDir,
        ratio: f32,
        first: Box<BspNode>,
        second: Box<BspNode>,
    },
}

impl BspNode {
    fn leaf_count_in_dir(&self, dir: SplitDir) -> usize {
        match self {
            BspNode::Split {
                dir: d,
                first,
                second,
                ..
            } if *d == dir => first.leaf_count_in_dir(dir) + second.leaf_count_in_dir(dir),
            _ => 1,
        }
    }

    fn rebalance_dir_run(&mut self, dir: SplitDir) {
        if let BspNode::Split {
            dir: d,
            ratio,
            first,
            second,
        } = self
        {
            if *d == dir {
                first.rebalance_dir_run(dir);
                second.rebalance_dir_run(dir);
                let c1 = first.leaf_count_in_dir(dir);
                let c2 = second.leaf_count_in_dir(dir);
                *ratio = (c1 as f32) / ((c1 + c2) as f32);
            }
        }
    }

    fn insert_after_inner(
        &mut self,
        target: isize,
        new_hwnd: isize,
        dir: SplitDir,
    ) -> (bool, bool) {
        match self {
            BspNode::Leaf(h) if *h == target => {
                let first = Box::new(BspNode::Leaf(*h));
                let second = Box::new(BspNode::Leaf(new_hwnd));
                *self = BspNode::Split {
                    dir,
                    ratio: 0.5,
                    first,
                    second,
                };
                (true, true)
            }
            BspNode::Leaf(_) => (false, false),
            BspNode::Split {
                dir: d,
                first,
                second,
                ..
            } => {
                let (ins_f, reb_f) = first.insert_after_inner(target, new_hwnd, dir);
                let (inserted, reb) = if ins_f {
                    (true, reb_f)
                } else {
                    second.insert_after_inner(target, new_hwnd, dir)
                };
                if inserted && reb && *d != dir {
                    if ins_f {
                        first.rebalance_dir_run(dir);
                    } else {
                        second.rebalance_dir_run(dir);
                    }
                    return (true, false);
                }
                (inserted, reb)
            }
        }
    }

    pub fn insert_after(&mut self, target: isize, new_hwnd: isize, dir: SplitDir) -> bool {
        let (inserted, reb) = self.insert_after_inner(target, new_hwnd, dir);
        if inserted && reb {
            self.rebalance_dir_run(dir);
        }
        inserted
    }

    fn insert_rightmost_inner(&mut self, new_hwnd: isize, dir: SplitDir) -> bool {
        match self {
            BspNode::Leaf(h) => {
                let first = Box::new(BspNode::Leaf(*h));
                let second = Box::new(BspNode::Leaf(new_hwnd));
                *self = BspNode::Split {
                    dir,
                    ratio: 0.5,
                    first,
                    second,
                };
                true
            }
            BspNode::Split { dir: d, second, .. } => {
                let reb = second.insert_rightmost_inner(new_hwnd, dir);
                if reb && *d != dir {
                    second.rebalance_dir_run(dir);
                    return false;
                }
                reb
            }
        }
    }

    pub fn insert_rightmost(&mut self, new_hwnd: isize, dir: SplitDir) {
        if self.insert_rightmost_inner(new_hwnd, dir) {
            self.rebalance_dir_run(dir);
        }
    }

    fn remove_inner(node_opt: &mut Option<BspNode>, target: isize) -> (bool, Option<SplitDir>) {
        let Some(node) = node_opt.take() else {
            return (false, None);
        };
        match node {
            BspNode::Leaf(h) => {
                if h == target {
                    *node_opt = None;
                    (true, None)
                } else {
                    *node_opt = Some(BspNode::Leaf(h));
                    (false, None)
                }
            }
            BspNode::Split {
                dir,
                ratio,
                first,
                second,
            } => {
                let mut f = Some(*first);
                let mut s = Some(*second);
                let (rem_f, col_f) = Self::remove_inner(&mut f, target);
                let (removed, collapsed_dir) = if rem_f {
                    (true, col_f)
                } else {
                    Self::remove_inner(&mut s, target)
                };
                match (f, s) {
                    (Some(first), Some(second)) => {
                        let mut rebuilt = BspNode::Split {
                            dir,
                            ratio,
                            first: Box::new(first),
                            second: Box::new(second),
                        };
                        let propagate = if removed && collapsed_dir == Some(dir) {
                            rebuilt.rebalance_dir_run(dir);
                            Some(dir)
                        } else {
                            None
                        };
                        *node_opt = Some(rebuilt);
                        (removed, propagate)
                    }
                    (Some(only), None) | (None, Some(only)) => {
                        let mut only = only;
                        only.rebalance_dir_run(dir);
                        *node_opt = Some(only);
                        (removed, Some(dir))
                    }
                    (None, None) => {
                        *node_opt = None;
                        (removed, None)
                    }
                }
            }
        }
    }

    /// Removes `target` from the subtree. Returns `true` if `target` was found and removed.
    pub fn remove(node_opt: &mut Option<BspNode>, target: isize) -> bool {
        Self::remove_inner(node_opt, target).0
    }

    pub fn swap_leaves(&mut self, a: isize, b: isize) {
        match self {
            BspNode::Leaf(h) => {
                if *h == a {
                    *h = b;
                } else if *h == b {
                    *h = a;
                }
            }
            BspNode::Split { first, second, .. } => {
                first.swap_leaves(a, b);
                second.swap_leaves(a, b);
            }
        }
    }

    pub fn collect_leaves(&self, out: &mut Vec<isize>) {
        match self {
            BspNode::Leaf(h) => out.push(*h),
            BspNode::Split { first, second, .. } => {
                first.collect_leaves(out);
                second.collect_leaves(out);
            }
        }
    }

    pub fn contains(&self, target: isize) -> bool {
        match self {
            BspNode::Leaf(h) => *h == target,
            BspNode::Split { first, second, .. } => {
                first.contains(target) || second.contains(target)
            }
        }
    }

    pub fn has_visible<F: Fn(isize) -> bool>(&self, include: &F) -> bool {
        match self {
            BspNode::Leaf(h) => include(*h),
            BspNode::Split { first, second, .. } => {
                first.has_visible(include) || second.has_visible(include)
            }
        }
    }

    fn collect_visible_leaves<F: Fn(isize) -> bool>(&self, include: &F, out: &mut Vec<isize>) {
        match self {
            BspNode::Leaf(h) => {
                if include(*h) {
                    out.push(*h);
                }
            }
            BspNode::Split { first, second, .. } => {
                first.collect_visible_leaves(include, out);
                second.collect_visible_leaves(include, out);
            }
        }
    }

    fn min_size_filtered<F: Fn(isize) -> bool, M: Fn(isize) -> (i32, i32)>(
        &self,
        gap: i32,
        include: &F,
        min_of: &M,
    ) -> (i32, i32) {
        match self {
            BspNode::Leaf(h) => {
                if include(*h) {
                    let (mw, mh) = min_of(*h);
                    (mw.max(0), mh.max(0))
                } else {
                    (0, 0)
                }
            }
            BspNode::Split {
                dir, first, second, ..
            } => match (first.has_visible(include), second.has_visible(include)) {
                (true, true) => {
                    let (w1, h1) = first.min_size_filtered(gap, include, min_of);
                    let (w2, h2) = second.min_size_filtered(gap, include, min_of);
                    let g = gap.max(0);
                    match dir {
                        SplitDir::Horizontal => {
                            let w = if w1 > 0 || w2 > 0 { w1 + g + w2 } else { 0 };
                            (w, h1.max(h2))
                        }
                        SplitDir::Vertical => {
                            let h = if h1 > 0 || h2 > 0 { h1 + g + h2 } else { 0 };
                            (w1.max(w2), h)
                        }
                    }
                }
                (true, false) => first.min_size_filtered(gap, include, min_of),
                (false, true) => second.min_size_filtered(gap, include, min_of),
                (false, false) => (0, 0),
            },
        }
    }

    fn collect_visible_run<'a, F: Fn(isize) -> bool>(
        node: &'a BspNode,
        dir: SplitDir,
        weight: f32,
        include: &F,
        out: &mut Vec<(&'a BspNode, f32)>,
    ) {
        if !node.has_visible(include) {
            return;
        }
        match node {
            BspNode::Split {
                dir: d,
                ratio,
                first,
                second,
            } if *d == dir => {
                // Keep exact 1/n shares for wide runs (resize_ancestor still clamps to 0.15..0.85).
                let r = ratio.clamp(0.01, 0.99);
                Self::collect_visible_run(first, dir, weight * r, include, out);
                Self::collect_visible_run(second, dir, weight * (1.0 - r), include, out);
            }
            _ => out.push((node, weight)),
        }
    }

    pub fn layout_with_mins<F: Fn(isize) -> bool, M: Fn(isize) -> (i32, i32)>(
        &self,
        area: Rect,
        inner_gap: i32,
        include: &F,
        min_of: &M,
        out: &mut Vec<(isize, Rect, bool)>,
    ) {
        let mut overflow = Vec::new();
        self.layout_run_with_mins(area, inner_gap.max(0), include, min_of, out, &mut overflow);
        if overflow.is_empty() {
            return;
        }
        // Only a lone overflowing window stays tiled at `area`; extra overflow windows float centered.
        if out.is_empty() && overflow.len() == 1 {
            out.push((overflow[0], area, false));
            return;
        }
        let aw = area.width();
        let ah = area.height();
        for (i, hwnd) in overflow.into_iter().enumerate() {
            let (mw, mh) = min_of(hwnd);
            let fw = mw.max((aw as f32 * 0.6).round() as i32);
            let fh = mh.max((ah as f32 * 0.65).round() as i32);
            let mut r = area.centered(fw, fh);
            let off = ((i as i32) % 6) * 24;
            let max_dx = (area.right - r.right).max(0);
            let max_dy = (area.bottom - r.bottom).max(0);
            let dx = off.min(max_dx);
            let dy = off.min(max_dy);
            r.left += dx;
            r.right += dx;
            r.top += dy;
            r.bottom += dy;
            out.push((hwnd, r, true));
        }
    }

    fn layout_run_with_mins<F: Fn(isize) -> bool, M: Fn(isize) -> (i32, i32)>(
        &self,
        area: Rect,
        g: i32,
        include: &F,
        min_of: &M,
        out: &mut Vec<(isize, Rect, bool)>,
        overflow: &mut Vec<isize>,
    ) {
        let (dir, mut items) = match self {
            BspNode::Leaf(h) => {
                if include(*h) {
                    out.push((*h, area, false));
                }
                return;
            }
            BspNode::Split { dir, .. } => {
                let mut run = Vec::new();
                Self::collect_visible_run(self, *dir, 1.0, include, &mut run);
                (*dir, run)
            }
        };

        if items.is_empty() {
            return;
        }
        if items.len() == 1 {
            items[0]
                .0
                .layout_run_with_mins(area, g, include, min_of, out, overflow);
            return;
        }

        let item_mins: Vec<(i32, i32)> = items
            .iter()
            .map(|(node, _)| node.min_size_filtered(g, include, min_of))
            .collect();
        let (area_p, area_c) = axis_pair(dir, (area.width(), area.height()));
        let total_min_p = item_mins.iter().map(|&m| axis_pair(dir, m).0).sum::<i32>()
            + g * (items.len() as i32 - 1);
        let max_min_c = item_mins
            .iter()
            .map(|&m| axis_pair(dir, m).1)
            .max()
            .unwrap_or(0);

        if total_min_p <= area_p && max_min_c <= area_c {
            let weights: Vec<f32> = items.iter().map(|(_, w)| *w).collect();
            let mins_p: Vec<i32> = item_mins.iter().map(|&m| axis_pair(dir, m).0).collect();
            let avail_p = area_p - g * (items.len() as i32 - 1);
            let sizes = allocate_1d(avail_p, &weights, &mins_p);
            let mut cursor = match dir {
                SplitDir::Horizontal => area.left,
                SplitDir::Vertical => area.top,
            };
            for ((node, _), size) in items.drain(..).zip(sizes) {
                let sub = sub_rect(area, dir, cursor, size);
                node.layout_run_with_mins(sub, g, include, min_of, out, overflow);
                cursor += size + g;
            }
            return;
        }

        // Reflow overflow temporarily into orthogonal strips (non-destructive to the BSP tree).
        type Strip<'a> = (Vec<(&'a BspNode, f32, i32)>, i32);
        let mut strips: Vec<Strip<'_>> = Vec::new();
        let mut used_c = 0i32;
        for ((node, weight), min_sz) in items.into_iter().zip(item_mins) {
            let (mp, mc) = axis_pair(dir, min_sz);
            if mp > area_p || mc > area_c {
                node.collect_visible_leaves(include, overflow);
                continue;
            }
            let fits_last = strips.last().is_some_and(|(cur, cur_c)| {
                let cur_p =
                    cur.iter().map(|x| x.2).sum::<i32>() + g * (cur.len().saturating_sub(1) as i32);
                let next_p = cur_p + g + mp;
                let next_c = (*cur_c).max(mc);
                let other_c = used_c - *cur_c;
                next_p <= area_p && other_c + next_c <= area_c
            });
            if fits_last {
                let (cur, cur_c) = strips.last_mut().expect("checked");
                let next_c = (*cur_c).max(mc);
                used_c += next_c - *cur_c;
                *cur_c = next_c;
                cur.push((node, weight, mp));
            } else {
                let gap_c = if strips.is_empty() { 0 } else { g };
                if used_c + gap_c + mc <= area_c {
                    used_c += gap_c + mc;
                    strips.push((vec![(node, weight, mp)], mc));
                } else {
                    node.collect_visible_leaves(include, overflow);
                }
            }
        }

        if strips.is_empty() {
            return;
        }
        let cross_dir = dir.toggled();
        let strip_weights = vec![1.0f32; strips.len()];
        let strip_mins: Vec<i32> = strips.iter().map(|(_, mc)| *mc).collect();
        let avail_c = area_c - g * (strips.len() as i32 - 1);
        let strip_sizes = allocate_1d(avail_c, &strip_weights, &strip_mins);
        let mut cursor_c = match cross_dir {
            SplitDir::Horizontal => area.left,
            SplitDir::Vertical => area.top,
        };
        for ((strip_items, _), strip_sz) in strips.into_iter().zip(strip_sizes) {
            let strip_rect = sub_rect(area, cross_dir, cursor_c, strip_sz);
            let weights: Vec<f32> = strip_items.iter().map(|x| x.1).collect();
            let mins_p: Vec<i32> = strip_items.iter().map(|x| x.2).collect();
            let avail_p = area_p - g * (strip_items.len() as i32 - 1);
            let sizes = allocate_1d(avail_p, &weights, &mins_p);
            let mut cursor_p = match dir {
                SplitDir::Horizontal => strip_rect.left,
                SplitDir::Vertical => strip_rect.top,
            };
            for ((node, _, _), sz) in strip_items.into_iter().zip(sizes) {
                let sub = sub_rect(strip_rect, dir, cursor_p, sz);
                node.layout_run_with_mins(sub, g, include, min_of, out, overflow);
                cursor_p += sz + g;
            }
            cursor_c += strip_sz + g;
        }
    }

    pub fn layout_filtered<F: Fn(isize) -> bool>(
        &self,
        area: Rect,
        inner_gap: i32,
        include: &F,
        out: &mut Vec<(isize, Rect)>,
    ) {
        let mut tmp = Vec::new();
        self.layout_with_mins(area, inner_gap, include, &|_| (0, 0), &mut tmp);
        out.extend(tmp.into_iter().map(|(h, r, _)| (h, r)));
    }

    pub fn layout(&self, area: Rect, inner_gap: i32, out: &mut Vec<(isize, Rect)>) {
        self.layout_filtered(area, inner_gap, &|_| true, out);
    }

    /// Adjusts the closest ancestor split matching `dir` that contains `target`.
    pub fn resize_ancestor(&mut self, target: isize, dir: SplitDir, delta: f32) -> bool {
        match self {
            BspNode::Leaf(_) => false,
            BspNode::Split {
                dir: split_dir,
                ratio,
                first,
                second,
            } => {
                let in_first = first.contains(target);
                let in_second = !in_first && second.contains(target);
                if !in_first && !in_second {
                    return false;
                }
                let handled = if in_first {
                    first.resize_ancestor(target, dir, delta)
                } else {
                    second.resize_ancestor(target, dir, delta)
                };
                if handled {
                    return true;
                }
                if *split_dir == dir {
                    let sign = if in_first { 1.0 } else { -1.0 };
                    *ratio = (*ratio + delta * sign).clamp(0.15, 0.85);
                    true
                } else {
                    false
                }
            }
        }
    }
}

fn axis_pair(dir: SplitDir, pair: (i32, i32)) -> (i32, i32) {
    match dir {
        SplitDir::Horizontal => pair,
        SplitDir::Vertical => (pair.1, pair.0),
    }
}

fn sub_rect(area: Rect, dir: SplitDir, start: i32, size: i32) -> Rect {
    match dir {
        SplitDir::Horizontal => Rect {
            left: start,
            top: area.top,
            right: start + size,
            bottom: area.bottom,
        },
        SplitDir::Vertical => Rect {
            left: area.left,
            top: start,
            right: area.right,
            bottom: start + size,
        },
    }
}

/// Distributes `avail` pixels across items using water-filling so items under
/// `mins[i]` are locked at their minimum and borrow slack from unlocked siblings.
fn allocate_1d(avail: i32, weights: &[f32], mins: &[i32]) -> Vec<i32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![avail.max(1)];
    }
    let mut locked = vec![false; n];
    let mut sizes = vec![0i32; n];

    loop {
        let locked_sum: i32 = (0..n).filter(|&i| locked[i]).map(|i| sizes[i]).sum();
        let remaining = (avail - locked_sum).max(0);
        let unlocked: Vec<usize> = (0..n).filter(|&i| !locked[i]).collect();
        if unlocked.is_empty() {
            break;
        }
        let weight_sum: f32 = unlocked.iter().map(|&i| weights[i].max(0.0)).sum();
        let use_uniform = weight_sum <= f32::EPSILON;
        let raw_of = |i: usize| -> f32 {
            let frac = if use_uniform {
                1.0 / (unlocked.len() as f32)
            } else {
                weights[i].max(0.0) / weight_sum
            };
            (remaining as f32) * frac
        };

        let mut locked_any = false;
        for &i in &unlocked {
            let min_i = mins[i];
            if raw_of(i) < (min_i as f32) {
                sizes[i] = min_i;
                locked[i] = true;
                locked_any = true;
            }
        }
        if locked_any {
            continue;
        }

        let mut used = 0i32;
        let mut remainders: Vec<(f32, usize)> = Vec::with_capacity(unlocked.len());
        for &i in &unlocked {
            let raw = raw_of(i);
            let floored = raw.floor() as i32;
            let val = floored.max(mins[i]);
            sizes[i] = val;
            used += val;
            remainders.push((raw - (floored as f32), i));
        }
        let mut left = remaining - used;
        remainders.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut k = 0usize;
        while left > 0 && !remainders.is_empty() {
            let idx = remainders[k % remainders.len()].1;
            sizes[idx] += 1;
            left -= 1;
            k += 1;
        }
        break;
    }
    sizes
}

#[derive(Clone, Debug)]
pub struct Workspace {
    pub name: String,
    pub display_name: Option<String>,
    pub monitor_id: String,
    pub keep_alive: bool,
    pub root: Option<BspNode>,
    pub floating_order: Vec<isize>,
    pub last_focused: Option<isize>,
}

impl Workspace {
    pub fn new(
        name: String,
        display_name: Option<String>,
        monitor_id: String,
        keep_alive: bool,
    ) -> Self {
        Self {
            name,
            display_name,
            monitor_id,
            keep_alive,
            root: None,
            floating_order: Vec::new(),
            last_focused: None,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.root.is_none() && self.floating_order.is_empty()
    }

    pub fn all_hwnds(&self) -> Vec<isize> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.collect_leaves(&mut out);
        }
        out.extend(self.floating_order.iter().copied());
        out
    }

    pub fn contains_hwnd(&self, hwnd: isize) -> bool {
        self.root.as_ref().is_some_and(|r| r.contains(hwnd)) || self.floating_order.contains(&hwnd)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct DesktopToggleState {
    pub focused_monitor_id: Option<String>,
    #[serde(default)]
    pub workspaces: HashMap<String, String>,
}

#[derive(Clone, Debug)]
pub struct WindowPlacement {
    pub hwnd: isize,
    pub rect: Rect,
    pub visible: bool,
    pub is_floating: bool,
    pub is_fullscreen: bool,
    pub is_minimized: bool,
    pub monitor_dpi: f32,
}

#[derive(Clone, Debug, Default)]
pub struct LayoutPlan {
    pub placements: Vec<WindowPlacement>,
    pub show_hwnds: Vec<isize>,
    pub hide_hwnds: Vec<isize>,
    pub focus_hwnd: Option<isize>,
}

pub fn desk_name(i: usize) -> String {
    if i == 0 {
        "0".to_string()
    } else {
        format!("0-{}", i + 1)
    }
}

pub fn is_desk_name(name: &str) -> bool {
    name == "0"
        || name
            .strip_prefix("0-")
            .is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}

fn natural_ws_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    match (a.parse::<u32>(), b.parse::<u32>()) {
        (Ok(na), Ok(nb)) => na.cmp(&nb),
        _ => a.cmp(b),
    }
}

/// Resolves a monitor selector (`"primary"`, `"secondary"`, `"0"`, `"DISPLAY2"`, `"\\\\.\\DISPLAY2"`)
/// against the currently attached monitors. Falls back to the primary monitor when unmatched.
pub fn resolve_monitor_target(target: &str, monitors: &[MonitorRect]) -> Option<String> {
    if monitors.is_empty() {
        return None;
    }
    let primary = monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())?;
    let trimmed = target.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("primary") {
        return Some(primary.id.clone());
    }
    if trimmed.eq_ignore_ascii_case("secondary") {
        return Some(
            monitors
                .iter()
                .find(|m| !m.is_primary)
                .unwrap_or(primary)
                .id
                .clone(),
        );
    }
    if let Ok(idx) = trimmed.parse::<usize>() {
        return Some(monitors.get(idx).unwrap_or(primary).id.clone());
    }
    if let Some(m) = monitors.iter().find(|m| {
        m.id.eq_ignore_ascii_case(trimmed)
            || m.device_name.eq_ignore_ascii_case(trimmed)
            || m.device_name
                .rsplit('\\')
                .next()
                .is_some_and(|tail| tail.eq_ignore_ascii_case(trimmed))
            || m.id
                .rsplit('\\')
                .next()
                .is_some_and(|tail| tail.eq_ignore_ascii_case(trimmed))
    }) {
        return Some(m.id.clone());
    }
    Some(primary.id.clone())
}

pub struct WmTree {
    pub monitors: Vec<MonitorRect>,
    pub displayed_ws: HashMap<String, String>, // monitor_id -> workspace_name
    pub workspaces: HashMap<String, Workspace>,
    pub windows: HashMap<isize, ManagedWindow>,
    pub focused_monitor_idx: usize,
    pub focused_hwnd: Option<isize>,
    pub tiling_direction: SplitDir,
    pub paused: bool,
    pub binding_mode: Option<String>,
    pub prev_workspace: Option<String>,
    pub desktop_toggle: DesktopToggleState,
    configured_workspaces: Vec<String>,
    workspace_monitors: BTreeMap<String, String>,
}

impl WmTree {
    pub fn new(monitors: Vec<MonitorRect>, cfg: &WmConfig) -> Self {
        let mut tree = Self {
            monitors: Vec::new(),
            displayed_ws: HashMap::new(),
            workspaces: HashMap::new(),
            windows: HashMap::new(),
            focused_monitor_idx: 0,
            focused_hwnd: None,
            tiling_direction: SplitDir::Horizontal,
            paused: false,
            binding_mode: None,
            prev_workspace: None,
            desktop_toggle: DesktopToggleState::default(),
            configured_workspaces: cfg.workspaces.clone(),
            workspace_monitors: cfg.workspace_monitors.clone(),
        };
        tree.sync_monitors(monitors);
        tree
    }

    pub fn update_config(&mut self, cfg: &WmConfig) {
        self.configured_workspaces = cfg.workspaces.clone();
        self.workspace_monitors = cfg.workspace_monitors.clone();
        let mons = self.monitors.clone();
        self.sync_monitors(mons);
    }

    fn primary_monitor_id(&self) -> Option<&str> {
        self.monitors
            .iter()
            .find(|m| m.is_primary)
            .or_else(|| self.monitors.first())
            .map(|m| m.id.as_str())
    }

    pub fn sync_monitors(&mut self, monitors: Vec<MonitorRect>) {
        if monitors.is_empty() {
            return;
        }
        let prev_focused_id = self
            .monitors
            .get(self.focused_monitor_idx)
            .map(|m| m.id.clone());

        self.monitors = monitors;
        let primary_id = self
            .primary_monitor_id()
            .expect("non-empty monitors")
            .to_string();

        // Ensure configured keep-alive workspaces exist and honour pinned monitor rules.
        for name in &self.configured_workspaces {
            let target_mon = self
                .workspace_monitors
                .get(name)
                .and_then(|sel| resolve_monitor_target(sel, &self.monitors))
                .unwrap_or_else(|| primary_id.clone());
            self.workspaces
                .entry(name.clone())
                .or_insert_with(|| Workspace::new(name.clone(), None, target_mon, true));
        }

        let valid_ids: Vec<String> = self.monitors.iter().map(|m| m.id.clone()).collect();
        for (name, ws) in self.workspaces.iter_mut() {
            if let Some(sel) = self.workspace_monitors.get(name) {
                if let Some(target_mon) = resolve_monitor_target(sel, &self.monitors) {
                    ws.monitor_id = target_mon;
                    continue;
                }
            }
            if !valid_ids.contains(&ws.monitor_id) {
                ws.monitor_id = primary_id.clone();
            }
        }
        self.displayed_ws.retain(|mid, _| valid_ids.contains(mid));

        // Drop displayed assignments that no longer belong to the monitor.
        let mismatched: Vec<String> = self
            .displayed_ws
            .iter()
            .filter_map(|(mid, wn)| {
                let ok = self
                    .workspaces
                    .get(wn)
                    .is_some_and(|w| w.monitor_id == *mid);
                if ok {
                    None
                } else {
                    Some(mid.clone())
                }
            })
            .collect();
        for mid in mismatched {
            self.displayed_ws.remove(&mid);
        }

        // Ensure every monitor has a displayed workspace belonging to that monitor.
        for mon in &self.monitors {
            let needs_ws = self.displayed_ws.get(&mon.id).is_none_or(|wn| {
                !self
                    .workspaces
                    .get(wn)
                    .is_some_and(|w| w.monitor_id == mon.id)
            });
            if needs_ws {
                let existing = self
                    .workspaces
                    .values()
                    .filter(|w| {
                        w.monitor_id == mon.id
                            && !self.displayed_ws.values().any(|dw| dw == &w.name)
                    })
                    .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                    .map(|w| w.name.clone());
                let chosen = existing
                    .or_else(|| {
                        // Reuse an unpinned, undisplayed keep-alive workspace before synthesizing a new number.
                        let movable = self
                            .workspaces
                            .values()
                            .filter(|w| {
                                w.keep_alive
                                    && !self.workspace_monitors.contains_key(&w.name)
                                    && !self.displayed_ws.values().any(|dw| dw == &w.name)
                            })
                            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                            .map(|w| w.name.clone());
                        if let Some(name) = movable {
                            if let Some(ws) = self.workspaces.get_mut(&name) {
                                ws.monitor_id = mon.id.clone();
                            }
                            return Some(name);
                        }
                        None
                    })
                    .unwrap_or_else(|| {
                        let mut n = 1usize;
                        loop {
                            let cand = n.to_string();
                            if !self.workspaces.contains_key(&cand) {
                                self.workspaces.insert(
                                    cand.clone(),
                                    Workspace::new(cand.clone(), None, mon.id.clone(), true),
                                );
                                break cand;
                            }
                            n += 1;
                        }
                    });
                self.displayed_ws.insert(mon.id.clone(), chosen);
            }
        }

        self.focused_monitor_idx = prev_focused_id
            .and_then(|id| self.monitors.iter().position(|m| m.id == id))
            .or_else(|| self.monitors.iter().position(|m| m.is_primary))
            .unwrap_or(0);
    }

    pub fn focused_monitor(&self) -> Option<&MonitorRect> {
        self.monitors.get(self.focused_monitor_idx)
    }

    pub fn focused_workspace_name(&self) -> Option<String> {
        let mid = &self.focused_monitor()?.id;
        self.displayed_ws.get(mid).cloned()
    }

    pub fn monitor_idx_for_rect(&self, rect: Rect) -> usize {
        let (cx, cy) = rect.center();
        if let Some(i) = self
            .monitors
            .iter()
            .position(|m| m.rect.contains_point(cx, cy))
        {
            return i;
        }
        self.focused_monitor_idx
            .min(self.monitors.len().saturating_sub(1))
    }

    pub fn usable_area(&self, mon: &MonitorRect, cfg: &WmConfig) -> Rect {
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        let top = ((cfg.outer_top as f32) * scale).round() as i32;
        let right = ((cfg.outer_right as f32) * scale).round() as i32;
        let bottom = ((cfg.outer_bottom as f32) * scale).round() as i32;
        let left = ((cfg.outer_left as f32) * scale).round() as i32;
        Rect {
            left: mon.rect.left + left,
            top: mon.rect.top + top,
            right: (mon.rect.right - right).max(mon.rect.left + left + 100),
            bottom: (mon.rect.bottom - bottom).max(mon.rect.top + top + 80),
        }
    }

    pub fn scaled_inner_gap(&self, mon: &MonitorRect, cfg: &WmConfig) -> i32 {
        let scale = if cfg.scale_with_dpi {
            (mon.dpi / 96.0).max(0.5)
        } else {
            1.0
        };
        ((cfg.inner_gap as f32) * scale).round() as i32
    }

    pub fn add_window(
        &mut self,
        hwnd: isize,
        title: String,
        process_name: String,
        current_rect: Rect,
        floating: bool,
        workspace_override: Option<&str>,
    ) -> bool {
        if self.windows.contains_key(&hwnd) {
            return false;
        }
        let ws_name = if let Some(name) = workspace_override {
            name.to_string()
        } else {
            let midx = self.monitor_idx_for_rect(current_rect);
            let mid = self
                .monitors
                .get(midx)
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.displayed_ws
                .get(&mid)
                .cloned()
                .or_else(|| self.focused_workspace_name())
                .unwrap_or_else(|| "1".into())
        };

        if !self.workspaces.contains_key(&ws_name) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.workspaces.insert(
                ws_name.clone(),
                Workspace::new(ws_name.clone(), None, mid, true),
            );
        }

        let mode = if floating {
            WindowMode::Floating(current_rect)
        } else {
            WindowMode::Tiling
        };

        let insert_target = self.focused_hwnd.filter(|fh| {
            self.workspaces
                .get(&ws_name)
                .is_some_and(|ws| ws.root.as_ref().is_some_and(|r| r.contains(*fh)))
        });

        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            if floating {
                ws.floating_order.push(hwnd);
            } else if let Some(ref mut root) = ws.root {
                let inserted = insert_target
                    .is_some_and(|t| root.insert_after(t, hwnd, self.tiling_direction));
                if !inserted {
                    root.insert_rightmost(hwnd, self.tiling_direction);
                }
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
            ws.last_focused = Some(hwnd);
        }

        self.windows.insert(
            hwnd,
            ManagedWindow {
                hwnd,
                title,
                process_name,
                workspace_id: ws_name,
                mode,
                prev_non_fs_mode: None,
                prev_non_min_mode: None,
                min_size: (0, 0),
            },
        );
        self.focused_hwnd = Some(hwnd);
        true
    }

    fn first_non_minimized(
        ws: &Workspace,
        windows: &HashMap<isize, ManagedWindow>,
    ) -> Option<isize> {
        ws.all_hwnds()
            .into_iter()
            .find(|&h| !matches!(windows.get(&h).map(|m| m.mode), Some(WindowMode::Minimized)))
    }

    pub fn remove_window(&mut self, hwnd: isize) -> bool {
        let Some(win) = self.windows.remove(&hwnd) else {
            return false;
        };
        let mut prune_ws = false;
        let mut fallback_focus = None;
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
            fallback_focus = ws.last_focused;
            let is_displayed = self.displayed_ws.values().any(|d| d == &win.workspace_id);
            prune_ws = !ws.keep_alive && ws.is_empty() && !is_displayed;
        }
        if prune_ws {
            self.workspaces.remove(&win.workspace_id);
        }
        if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = fallback_focus;
        }
        true
    }

    pub fn update_title(&mut self, hwnd: isize, title: String) -> bool {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if w.title != title {
                w.title = title;
                return true;
            }
        }
        false
    }

    pub fn set_min_size(&mut self, hwnd: isize, min_w: i32, min_h: i32) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        let next = (min_w.max(0), min_h.max(0));
        if w.min_size != next {
            w.min_size = next;
            true
        } else {
            false
        }
    }

    pub fn update_floating_rect(&mut self, hwnd: isize, rect: Rect) {
        if let Some(w) = self.windows.get_mut(&hwnd) {
            if matches!(w.mode, WindowMode::Floating(_)) {
                w.mode = WindowMode::Floating(rect);
            }
        }
    }

    pub fn set_focus(&mut self, hwnd: isize) -> bool {
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let Some(mon_id) = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.monitor_id.clone())
        else {
            return false;
        };
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.last_focused = Some(hwnd);
        }
        if let Some(midx) = self.monitors.iter().position(|m| m.id == mon_id) {
            self.focused_monitor_idx = midx;
        }
        if self.displayed_ws.get(&mon_id).map(String::as_str) != Some(ws_name.as_str()) {
            self.focus_workspace(&ws_name);
        }
        self.focused_hwnd = Some(hwnd);
        true
    }

    pub fn toggle_tiling_dir(&mut self) {
        self.tiling_direction = self.tiling_direction.toggled();
    }

    pub fn toggle_pause(&mut self) {
        self.paused = !self.paused;
    }

    pub fn set_binding_mode(&mut self, mode: Option<String>) {
        self.binding_mode = mode;
    }

    pub fn toggle_floating(&mut self, centered: bool, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        let mon_rect = self
            .workspaces
            .get(&win.workspace_id)
            .and_then(|ws| self.monitors.iter().find(|m| m.id == ws.monitor_id))
            .map(|m| self.usable_area(m, cfg))
            .unwrap_or(Rect {
                left: 0,
                top: 46,
                right: 1280,
                bottom: 720,
            });

        match win.mode {
            WindowMode::Tiling => {
                let float_rect = if centered {
                    mon_rect.centered(
                        (mon_rect.width() as f32 * 0.65).round() as i32,
                        (mon_rect.height() as f32 * 0.7).round() as i32,
                    )
                } else {
                    mon_rect.centered(
                        (mon_rect.width() as f32 * 0.6).round() as i32,
                        (mon_rect.height() as f32 * 0.6).round() as i32,
                    )
                };
                if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                    BspNode::remove(&mut ws.root, hwnd);
                    if !ws.floating_order.contains(&hwnd) {
                        ws.floating_order.push(hwnd);
                    }
                }
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.mode = WindowMode::Floating(float_rect);
                }
                true
            }
            WindowMode::Floating(_) => {
                if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
                    ws.floating_order.retain(|&h| h != hwnd);
                    if let Some(ref mut root) = ws.root {
                        root.insert_rightmost(hwnd, self.tiling_direction);
                    } else {
                        ws.root = Some(BspNode::Leaf(hwnd));
                    }
                }
                if let Some(w) = self.windows.get_mut(&hwnd) {
                    w.mode = WindowMode::Tiling;
                }
                true
            }
            _ => false,
        }
    }

    pub fn set_tiling(&mut self) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(win) = self.windows.get(&hwnd).cloned() else {
            return false;
        };
        if matches!(win.mode, WindowMode::Tiling) {
            return false;
        }
        if let Some(ws) = self.workspaces.get_mut(&win.workspace_id) {
            ws.floating_order.retain(|&h| h != hwnd);
            if !ws.root.as_ref().is_some_and(|r| r.contains(hwnd)) {
                if let Some(ref mut root) = ws.root {
                    root.insert_rightmost(hwnd, self.tiling_direction);
                } else {
                    ws.root = Some(BspNode::Leaf(hwnd));
                }
            }
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.mode = WindowMode::Tiling;
            w.prev_non_fs_mode = None;
            w.prev_non_min_mode = None;
        }
        true
    }

    pub fn toggle_fullscreen(&mut self) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        if matches!(w.mode, WindowMode::Minimized) {
            return false;
        }
        if matches!(w.mode, WindowMode::Fullscreen) {
            let restore = w.prev_non_fs_mode.take().unwrap_or(WindowMode::Tiling);
            w.mode = restore;
        } else {
            w.prev_non_fs_mode = Some(w.mode);
            w.mode = WindowMode::Fullscreen;
        }
        true
    }

    pub fn set_minimized(&mut self, hwnd: isize, minimized: bool) -> bool {
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return false;
        };
        if minimized && !matches!(w.mode, WindowMode::Minimized) {
            let ws_name = w.workspace_id.clone();
            w.prev_non_min_mode = Some(w.mode);
            w.mode = WindowMode::Minimized;
            if self.focused_hwnd == Some(hwnd)
                || self
                    .workspaces
                    .get(&ws_name)
                    .is_some_and(|ws| ws.last_focused == Some(hwnd))
            {
                let next = self.workspaces.get(&ws_name).and_then(|ws| {
                    ws.all_hwnds().into_iter().find(|&h| {
                        h != hwnd
                            && !matches!(
                                self.windows.get(&h).map(|m| m.mode),
                                Some(WindowMode::Minimized)
                            )
                    })
                });
                if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                    ws.last_focused = next;
                }
                if self.focused_hwnd == Some(hwnd) {
                    self.focused_hwnd = next;
                }
            }
            return true;
        }
        if !minimized && matches!(w.mode, WindowMode::Minimized) {
            let restore = w.prev_non_min_mode.take().unwrap_or(WindowMode::Tiling);
            w.mode = restore;
            return true;
        }
        false
    }

    pub fn toggle_minimized_focused(&mut self) -> Option<(isize, bool)> {
        if let Some(hwnd) = self.focused_hwnd {
            let currently_min = matches!(self.windows.get(&hwnd)?.mode, WindowMode::Minimized);
            self.set_minimized(hwnd, !currently_min);
            if currently_min {
                self.set_focus(hwnd);
            }
            return Some((hwnd, !currently_min));
        }
        let ws_name = self.focused_workspace_name()?;
        let target = self.workspaces.get(&ws_name).and_then(|ws| {
            ws.all_hwnds().into_iter().rev().find(|&h| {
                matches!(
                    self.windows.get(&h).map(|w| w.mode),
                    Some(WindowMode::Minimized)
                )
            })
        })?;
        self.set_minimized(target, false);
        self.set_focus(target);
        Some((target, false))
    }

    pub fn resize_focused(&mut self, dw_pct: f32, dh_pct: f32) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let Some(ws) = self.workspaces.get_mut(&ws_name) else {
            return false;
        };
        let Some(root) = ws.root.as_mut() else {
            return false;
        };
        let mut changed = false;
        if dw_pct.abs() > f32::EPSILON {
            changed |= root.resize_ancestor(hwnd, SplitDir::Horizontal, dw_pct / 100.0);
        }
        if dh_pct.abs() > f32::EPSILON {
            changed |= root.resize_ancestor(hwnd, SplitDir::Vertical, dh_pct / 100.0);
        }
        changed
    }

    fn layout_workspace_tiled(
        &self,
        ws: &Workspace,
        usable: Rect,
        gap: i32,
    ) -> Vec<(isize, Rect, bool)> {
        let mut out = Vec::new();
        if let Some(root) = &ws.root {
            let is_visible = |h: isize| {
                !matches!(
                    self.windows.get(&h).map(|w| w.mode),
                    Some(WindowMode::Minimized)
                )
            };
            let min_of = |h: isize| self.windows.get(&h).map(|w| w.min_size).unwrap_or((0, 0));
            root.layout_with_mins(usable, gap, &is_visible, &min_of, &mut out);
        }
        out
    }

    fn current_tiled_rects(&self, ws_name: &str, cfg: &WmConfig) -> Vec<(isize, Rect)> {
        let Some(ws) = self.workspaces.get(ws_name) else {
            return Vec::new();
        };
        let Some(mon) = self.monitors.iter().find(|m| m.id == ws.monitor_id) else {
            return Vec::new();
        };
        let area = self.usable_area(mon, cfg);
        let gap = self.scaled_inner_gap(mon, cfg);
        self.layout_workspace_tiled(ws, area, gap)
            .into_iter()
            .map(|(h, r, _)| (h, r))
            .collect()
    }

    fn find_neighbor_from_rect(
        rects: &[(isize, Rect)],
        cur: Rect,
        exclude: Option<isize>,
        dir: Direction,
    ) -> Option<isize> {
        let (cx, cy) = cur.center();
        let mut best: Option<(i64, isize)> = None;
        for &(h, r) in rects {
            if exclude == Some(h) {
                continue;
            }
            let (nx, ny) = r.center();
            let dx = nx - cx;
            let dy = ny - cy;
            let valid = match dir {
                Direction::Left => dx < -2,
                Direction::Right => dx > 2,
                Direction::Up => dy < -2,
                Direction::Down => dy > 2,
            };
            if !valid {
                continue;
            }
            let (primary, secondary) = match dir {
                Direction::Left | Direction::Right => (dx.abs() as i64, dy.abs() as i64),
                Direction::Up | Direction::Down => (dy.abs() as i64, dx.abs() as i64),
            };
            let score = primary * 4 + secondary * 6;
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, h));
            }
        }
        best.map(|(_, h)| h)
    }

    fn find_neighbor(rects: &[(isize, Rect)], focused: isize, dir: Direction) -> Option<isize> {
        let &(_, cur) = rects.iter().find(|(h, _)| *h == focused)?;
        Self::find_neighbor_from_rect(rects, cur, Some(focused), dir)
    }

    fn find_monitor_neighbor(&self, dir: Direction) -> Option<usize> {
        let cur = self.monitors.get(self.focused_monitor_idx)?;
        let (cx, cy) = cur.rect.center();
        let mut best: Option<(i64, usize)> = None;
        for (i, m) in self.monitors.iter().enumerate() {
            if i == self.focused_monitor_idx {
                continue;
            }
            let (nx, ny) = m.rect.center();
            let dx = nx - cx;
            let dy = ny - cy;
            let valid = match dir {
                Direction::Left => dx < -10,
                Direction::Right => dx > 10,
                Direction::Up => dy < -10,
                Direction::Down => dy > 10,
            };
            if !valid {
                continue;
            }
            let score = (dx.abs() as i64) + (dy.abs() as i64);
            if best.is_none_or(|(bs, _)| score < bs) {
                best = Some((score, i));
            }
        }
        best.map(|(_, i)| i)
    }

    pub fn focus_direction(&mut self, dir: Direction, cfg: &WmConfig) -> bool {
        let mut floating_fallback: Option<(String, isize)> = None;
        if let Some(hwnd) = self.focused_hwnd {
            if let Some(win) = self.windows.get(&hwnd) {
                let ws_name = win.workspace_id.clone();
                let mode = win.mode;
                let rects = self.current_tiled_rects(&ws_name, cfg);
                let target = match mode {
                    WindowMode::Floating(float_rect) => {
                        let found =
                            Self::find_neighbor_from_rect(&rects, float_rect, Some(hwnd), dir);
                        if found.is_none() {
                            let (cx, cy) = float_rect.center();
                            floating_fallback = rects
                                .iter()
                                .min_by_key(|(_, r)| {
                                    let (nx, ny) = r.center();
                                    (nx - cx).abs() as i64 + (ny - cy).abs() as i64
                                })
                                .map(|&(h, _)| (ws_name.clone(), h));
                        }
                        found
                    }
                    _ => Self::find_neighbor(&rects, hwnd, dir),
                };
                if let Some(target) = target {
                    self.focused_hwnd = Some(target);
                    if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                        ws.last_focused = Some(target);
                    }
                    return true;
                }
            }
        }
        if let Some(next_mon) = self.find_monitor_neighbor(dir) {
            self.focused_monitor_idx = next_mon;
            let mid = self.monitors[next_mon].id.clone();
            if let Some(ws_name) = self.displayed_ws.get(&mid).cloned() {
                self.focused_hwnd = self.workspaces.get(&ws_name).and_then(|ws| {
                    ws.last_focused
                        .or_else(|| Self::first_non_minimized(ws, &self.windows))
                });
            }
            return true;
        }
        if let Some((ws_name, target)) = floating_fallback {
            self.focused_hwnd = Some(target);
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                ws.last_focused = Some(target);
            }
            return true;
        }
        false
    }

    pub fn move_direction(&mut self, dir: Direction, cfg: &WmConfig) -> bool {
        let Some(hwnd) = self.focused_hwnd else {
            return false;
        };
        let Some(ws_name) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        let rects = self.current_tiled_rects(&ws_name, cfg);
        if let Some(target) = Self::find_neighbor(&rects, hwnd, dir) {
            if let Some(ws) = self.workspaces.get_mut(&ws_name) {
                if let Some(root) = ws.root.as_mut() {
                    root.swap_leaves(hwnd, target);
                    return true;
                }
            }
        }
        if let Some(next_mon) = self.find_monitor_neighbor(dir) {
            let mid = self.monitors[next_mon].id.clone();
            if let Some(target_ws) = self.displayed_ws.get(&mid).cloned() {
                return self.move_window_to_workspace(hwnd, &target_ws, true);
            }
        }
        false
    }

    pub fn cycle_focus(&mut self) -> bool {
        let Some(ws_name) = self.focused_workspace_name() else {
            return false;
        };
        let list = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.all_hwnds())
            .unwrap_or_default();
        if list.len() < 2 {
            return false;
        }
        let next = match self
            .focused_hwnd
            .and_then(|h| list.iter().position(|&x| x == h))
        {
            Some(i) => list[(i + 1) % list.len()],
            None => list[0],
        };
        self.focused_hwnd = Some(next);
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.last_focused = Some(next);
        }
        true
    }

    pub fn focus_workspace(&mut self, target_name: &str) -> bool {
        let cur_ws = self.focused_workspace_name();
        let target_name = target_name.trim();
        if target_name.is_empty() {
            return false;
        }
        if !self.workspaces.contains_key(target_name) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            let display = if is_desk_name(target_name) {
                Some("0 Desk".to_string())
            } else {
                None
            };
            self.workspaces.insert(
                target_name.to_string(),
                Workspace::new(
                    target_name.to_string(),
                    display,
                    mid,
                    !is_desk_name(target_name),
                ),
            );
        }

        let target_mon_id = self.workspaces[target_name].monitor_id.clone();
        let prev_displayed = self.displayed_ws.get(&target_mon_id).cloned();

        // Update prev workspace tracking before switching.
        if let Some(cur) = cur_ws {
            if cur != target_name {
                self.prev_workspace = Some(cur);
            }
        }

        self.displayed_ws
            .insert(target_mon_id.clone(), target_name.to_string());
        if let Some(midx) = self.monitors.iter().position(|m| m.id == target_mon_id) {
            self.focused_monitor_idx = midx;
        }

        // Remove empty non-keep-alive workspace that just became hidden.
        if let Some(prev) = prev_displayed {
            if prev != target_name {
                let drop_prev = self
                    .workspaces
                    .get(&prev)
                    .is_some_and(|w| !w.keep_alive && w.is_empty());
                if drop_prev {
                    self.workspaces.remove(&prev);
                }
            }
        }

        self.focused_hwnd = self.workspaces.get(target_name).and_then(|ws| {
            ws.last_focused
                .or_else(|| Self::first_non_minimized(ws, &self.windows))
        });
        true
    }

    pub fn active_workspace_names_sorted(&self) -> Vec<String> {
        let mut names: Vec<String> = self
            .workspaces
            .values()
            .filter(|w| w.keep_alive || !w.is_empty())
            .map(|w| w.name.clone())
            .collect();
        names.sort_by(|a, b| natural_ws_cmp(a, b));
        names
    }

    pub fn focus_relative_active_workspace(&mut self, step: isize) -> bool {
        let names = self.active_workspace_names_sorted();
        if names.is_empty() {
            return false;
        }
        let cur = self.focused_workspace_name().unwrap_or_default();
        let idx = names.iter().position(|n| n == &cur).unwrap_or(0) as isize;
        let next = (idx + step).rem_euclid(names.len() as isize) as usize;
        self.focus_workspace(&names[next])
    }

    pub fn focus_recent_workspace(&mut self) -> bool {
        if let Some(prev) = self.prev_workspace.clone() {
            return self.focus_workspace(&prev);
        }
        false
    }

    fn recenter_floating_to_monitor(&mut self, hwnd: isize, mon_id: &str) {
        let Some(mon_rect) = self
            .monitors
            .iter()
            .find(|m| m.id == mon_id)
            .map(|m| m.rect)
        else {
            return;
        };
        let Some(w) = self.windows.get_mut(&hwnd) else {
            return;
        };
        if let WindowMode::Floating(r) = w.mode {
            w.mode = WindowMode::Floating(mon_rect.centered(r.width(), r.height()));
        }
        if let Some(WindowMode::Floating(r)) = w.prev_non_fs_mode {
            w.prev_non_fs_mode = Some(WindowMode::Floating(
                mon_rect.centered(r.width(), r.height()),
            ));
        }
        if let Some(WindowMode::Floating(r)) = w.prev_non_min_mode {
            w.prev_non_min_mode = Some(WindowMode::Floating(
                mon_rect.centered(r.width(), r.height()),
            ));
        }
    }

    pub fn move_window_to_workspace(&mut self, hwnd: isize, target_ws: &str, follow: bool) -> bool {
        let Some(old_ws) = self.windows.get(&hwnd).map(|w| w.workspace_id.clone()) else {
            return false;
        };
        if old_ws == target_ws {
            return false;
        }
        let in_floating = self
            .workspaces
            .get(&old_ws)
            .is_some_and(|ws| ws.floating_order.contains(&hwnd));
        let old_mon_id = self
            .workspaces
            .get(&old_ws)
            .map(|ws| ws.monitor_id.clone())
            .unwrap_or_default();

        if !self.workspaces.contains_key(target_ws) {
            let mid = self
                .focused_monitor()
                .map(|m| m.id.clone())
                .unwrap_or_default();
            self.workspaces.insert(
                target_ws.to_string(),
                Workspace::new(target_ws.to_string(), None, mid, !is_desk_name(target_ws)),
            );
        }
        let target_mon_id = self
            .workspaces
            .get(target_ws)
            .map(|ws| ws.monitor_id.clone())
            .unwrap_or_default();

        if let Some(ws) = self.workspaces.get_mut(&old_ws) {
            BspNode::remove(&mut ws.root, hwnd);
            ws.floating_order.retain(|&h| h != hwnd);
            if ws.last_focused == Some(hwnd) {
                ws.last_focused = Self::first_non_minimized(ws, &self.windows);
            }
        }
        if let Some(ws) = self.workspaces.get_mut(target_ws) {
            if in_floating {
                ws.floating_order.push(hwnd);
            } else if let Some(ref mut root) = ws.root {
                root.insert_rightmost(hwnd, self.tiling_direction);
            } else {
                ws.root = Some(BspNode::Leaf(hwnd));
            }
            ws.last_focused = Some(hwnd);
        }
        if let Some(w) = self.windows.get_mut(&hwnd) {
            w.workspace_id = target_ws.to_string();
        }
        if old_mon_id != target_mon_id {
            self.recenter_floating_to_monitor(hwnd, &target_mon_id);
        }
        if follow {
            self.focus_workspace(target_ws);
            self.focused_hwnd = Some(hwnd);
        } else if self.focused_hwnd == Some(hwnd) {
            self.focused_hwnd = self.workspaces.get(&old_ws).and_then(|w| w.last_focused);
        }
        true
    }

    pub fn move_workspace_direction(&mut self, dir: Direction) -> bool {
        let Some(target_mon_idx) = self.find_monitor_neighbor(dir) else {
            return false;
        };
        let Some(ws_name) = self.focused_workspace_name() else {
            return false;
        };
        let cur_mon_id = self.monitors[self.focused_monitor_idx].id.clone();
        let target_mon_id = self.monitors[target_mon_idx].id.clone();
        let other_displayed = self.displayed_ws.get(&target_mon_id).cloned();

        let moved_floats = self
            .workspaces
            .get(&ws_name)
            .map(|ws| ws.floating_order.clone())
            .unwrap_or_default();
        if let Some(ws) = self.workspaces.get_mut(&ws_name) {
            ws.monitor_id = target_mon_id.clone();
        }
        self.displayed_ws
            .insert(target_mon_id.clone(), ws_name.clone());
        for fh in moved_floats {
            self.recenter_floating_to_monitor(fh, &target_mon_id);
        }

        if let Some(other) = other_displayed {
            let other_floats = self
                .workspaces
                .get(&other)
                .map(|ws| ws.floating_order.clone())
                .unwrap_or_default();
            if let Some(ws) = self.workspaces.get_mut(&other) {
                ws.monitor_id = cur_mon_id.clone();
            }
            self.displayed_ws.insert(cur_mon_id.clone(), other);
            for fh in other_floats {
                self.recenter_floating_to_monitor(fh, &cur_mon_id);
            }
        }
        self.focused_monitor_idx = target_mon_idx;
        true
    }

    pub fn toggle_desktop(&mut self) -> bool {
        if self.monitors.is_empty() {
            return false;
        }
        let all_on_desk = self.monitors.iter().all(|m| {
            self.displayed_ws
                .get(&m.id)
                .is_some_and(|wn| is_desk_name(wn))
        });

        if !all_on_desk {
            let mut saved_ws = self.desktop_toggle.workspaces.clone();
            for mon in &self.monitors {
                if let Some(cur) = self.displayed_ws.get(&mon.id) {
                    if !is_desk_name(cur) {
                        saved_ws.insert(mon.id.clone(), cur.clone());
                    }
                }
            }
            self.desktop_toggle = DesktopToggleState {
                focused_monitor_id: Some(self.monitors[self.focused_monitor_idx].id.clone()),
                workspaces: saved_ws,
            };
            let focused_idx = self.focused_monitor_idx;
            for (i, mon) in self.monitors.clone().iter().enumerate() {
                let target = desk_name(i);
                self.workspaces
                    .entry(target.clone())
                    .or_insert_with(|| {
                        Workspace::new(target.clone(), Some("0 Desk".into()), mon.id.clone(), false)
                    })
                    .monitor_id = mon.id.clone();
                self.displayed_ws.insert(mon.id.clone(), target);
            }
            self.focused_monitor_idx = focused_idx;
            self.focused_hwnd = None;
        } else {
            let restore_idx = self
                .desktop_toggle
                .focused_monitor_id
                .as_ref()
                .and_then(|id| self.monitors.iter().position(|m| &m.id == id))
                .unwrap_or(self.focused_monitor_idx);
            let mon_list = self.monitors.clone();
            for mon in &mon_list {
                let target = self
                    .desktop_toggle
                    .workspaces
                    .get(&mon.id)
                    .filter(|n| {
                        !is_desk_name(n)
                            && self.workspaces.contains_key(*n)
                            && !self.displayed_ws.values().any(|d| d == *n)
                    })
                    .cloned()
                    .or_else(|| {
                        self.workspaces
                            .values()
                            .filter(|w| w.monitor_id == mon.id && !is_desk_name(&w.name))
                            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                            .map(|w| w.name.clone())
                    })
                    .or_else(|| {
                        self.workspaces
                            .values()
                            .filter(|w| {
                                !is_desk_name(&w.name)
                                    && !self.displayed_ws.values().any(|d| d == &w.name)
                            })
                            .min_by(|a, b| natural_ws_cmp(&a.name, &b.name))
                            .map(|w| w.name.clone())
                    });
                if let Some(name) = target {
                    // sync_monitors can re-home a saved workspace to another monitor while
                    // the desk is shown; re-home it here so a displayed workspace always
                    // belongs to the monitor showing it.
                    if let Some(ws) = self.workspaces.get_mut(&name) {
                        ws.monitor_id = mon.id.clone();
                    }
                    self.displayed_ws.insert(mon.id.clone(), name);
                }
            }
            // Drop empty desk workspaces.
            self.workspaces.retain(|name, ws| {
                if is_desk_name(name) && ws.is_empty() {
                    !self.displayed_ws.values().any(|d| d == name)
                } else {
                    true
                }
            });
            self.focused_monitor_idx = restore_idx;
            let mid = self.monitors[restore_idx].id.clone();
            self.focused_hwnd = self
                .displayed_ws
                .get(&mid)
                .and_then(|wn| self.workspaces.get(wn))
                .and_then(|ws| {
                    ws.last_focused
                        .or_else(|| Self::first_non_minimized(ws, &self.windows))
                });
        }
        true
    }

    pub fn compute_layout(&self, cfg: &WmConfig) -> LayoutPlan {
        let mut plan = LayoutPlan::default();
        for mon in &self.monitors {
            let Some(displayed) = self.displayed_ws.get(&mon.id) else {
                continue;
            };
            let usable = self.usable_area(mon, cfg);
            let gap = self.scaled_inner_gap(mon, cfg);
            if let Some(ws) = self.workspaces.get(displayed) {
                let tiled_rects = self.layout_workspace_tiled(ws, usable, gap);
                let mut all_leaves = Vec::new();
                if let Some(root) = &ws.root {
                    root.collect_leaves(&mut all_leaves);
                }
                for hwnd in all_leaves {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    if matches!(w.mode, WindowMode::Minimized) {
                        plan.placements.push(WindowPlacement {
                            hwnd,
                            rect: usable,
                            visible: false,
                            is_floating: false,
                            is_fullscreen: false,
                            is_minimized: true,
                            monitor_dpi: mon.dpi,
                        });
                    }
                }
                for (hwnd, rect, temp_floating) in tiled_rects {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    match w.mode {
                        WindowMode::Minimized => {}
                        WindowMode::Fullscreen => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: mon.rect,
                                visible: true,
                                is_floating: false,
                                is_fullscreen: true,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        _ => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect,
                                visible: true,
                                is_floating: temp_floating,
                                is_fullscreen: false,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                    }
                }
                for &hwnd in &ws.floating_order {
                    let Some(w) = self.windows.get(&hwnd) else {
                        continue;
                    };
                    match w.mode {
                        WindowMode::Minimized => {
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: usable,
                                visible: false,
                                is_floating: true,
                                is_fullscreen: false,
                                is_minimized: true,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Fullscreen => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: mon.rect,
                                visible: true,
                                is_floating: true,
                                is_fullscreen: true,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Floating(r) => {
                            plan.show_hwnds.push(hwnd);
                            plan.placements.push(WindowPlacement {
                                hwnd,
                                rect: r,
                                visible: true,
                                is_floating: true,
                                is_fullscreen: false,
                                is_minimized: false,
                                monitor_dpi: mon.dpi,
                            });
                        }
                        WindowMode::Tiling => {}
                    }
                }
            }
        }

        // Hide every managed window on non-displayed workspaces.
        for (name, ws) in &self.workspaces {
            let is_displayed = self
                .displayed_ws
                .get(&ws.monitor_id)
                .is_some_and(|d| d == name);
            if !is_displayed {
                for hwnd in ws.all_hwnds() {
                    if !matches!(
                        self.windows.get(&hwnd).map(|w| w.mode),
                        Some(WindowMode::Minimized)
                    ) {
                        plan.hide_hwnds.push(hwnd);
                    }
                }
            }
        }

        plan.focus_hwnd = self.focused_hwnd.filter(|h| plan.show_hwnds.contains(h));
        plan
    }

    pub fn to_glaze_state(&self) -> GlazeState {
        let mut monitors_out = Vec::with_capacity(self.monitors.len());
        let focused_mon_id = self.focused_monitor().map(|m| m.id.as_str());
        for mon in &self.monitors {
            let displayed = self.displayed_ws.get(&mon.id).map(String::as_str);
            let mon_focus = focused_mon_id == Some(mon.id.as_str());
            let mut ws_list: Vec<&Workspace> = self
                .workspaces
                .values()
                .filter(|w| w.monitor_id == mon.id)
                .collect();
            ws_list.sort_by(|a, b| natural_ws_cmp(&a.name, &b.name));

            let workspaces_out = ws_list
                .into_iter()
                .map(|ws| {
                    let is_displayed = displayed == Some(ws.name.as_str());
                    let ws_focus = mon_focus && is_displayed;
                    let windows = ws
                        .all_hwnds()
                        .into_iter()
                        .filter_map(|hwnd| self.windows.get(&hwnd))
                        .map(|w| GlazeWindow {
                            id: w.hwnd.to_string(),
                            handle: w.hwnd,
                            title: w.title.clone(),
                            process_name: w.process_name.clone(),
                            has_focus: self.focused_hwnd == Some(w.hwnd),
                            is_minimized: matches!(w.mode, WindowMode::Minimized),
                        })
                        .collect();
                    GlazeWorkspace {
                        name: ws.name.clone(),
                        display_name: ws.display_name.clone(),
                        has_focus: ws_focus,
                        is_displayed,
                        windows,
                    }
                })
                .collect();

            monitors_out.push(GlazeMonitor {
                id: mon.id.clone(),
                device_name: mon.device_name.clone(),
                x: mon.rect.left,
                y: mon.rect.top,
                has_focus: mon_focus,
                workspaces: workspaces_out,
            });
        }

        let binding_modes = self
            .binding_mode
            .iter()
            .map(|m| (m.clone(), Some(m.clone())))
            .collect();

        GlazeState {
            connected: true,
            paused: self.paused,
            tiling_direction: self.tiling_direction.as_str().to_string(),
            binding_modes,
            monitors: monitors_out,
            prev_workspace: self.prev_workspace.clone(),
            last_focused_ws: self.focused_workspace_name(),
        }
    }
}
