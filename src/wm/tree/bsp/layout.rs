//! BSP layout allocation, minimum-size reflow, and overflow cascade.

use super::BspNode;
use crate::wm::tree::{Rect, SplitDir};

impl BspNode {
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
        push_overflow_cascade(area, overflow, min_of, out);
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
            .map(|(node, _)| {
                let (w, h) = node.min_size_filtered(g, include, min_of);
                (w.max(1), h.max(1))
            })
            .collect();
        let (area_p, area_c) = axis_pair(dir, (area.width(), area.height()));
        let total_min_p = item_mins
            .iter()
            .map(|&m| axis_pair(dir, m).0)
            .fold(0i32, |acc, v| acc.saturating_add(v))
            .saturating_add(g.saturating_mul(items.len() as i32 - 1));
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

/// Places overflowing windows as temp-floating centered rects cascaded inside `area`.
pub(crate) fn push_overflow_cascade<M: Fn(isize) -> (i32, i32)>(
    area: Rect,
    overflow: Vec<isize>,
    min_of: &M,
    out: &mut Vec<(isize, Rect, bool)>,
) {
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

/// Distributes `avail` pixels across items using water-filling so items under
/// `mins[i]` are locked at their minimum and borrow slack from unlocked siblings.
pub(crate) fn allocate_1d(avail: i32, weights: &[f32], mins: &[i32]) -> Vec<i32> {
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
