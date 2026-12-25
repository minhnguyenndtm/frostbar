//! BSP (binary space partition) tree node mutations and queries.

mod layout;
pub(crate) use layout::{allocate_1d, push_overflow_cascade};

use super::SplitDir;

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

    fn insert_before_inner(
        &mut self,
        target: isize,
        new_hwnd: isize,
        dir: SplitDir,
    ) -> (bool, bool) {
        match self {
            BspNode::Leaf(h) if *h == target => {
                let first = Box::new(BspNode::Leaf(new_hwnd));
                let second = Box::new(BspNode::Leaf(*h));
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
                let (ins_f, reb_f) = first.insert_before_inner(target, new_hwnd, dir);
                let (inserted, reb) = if ins_f {
                    (true, reb_f)
                } else {
                    second.insert_before_inner(target, new_hwnd, dir)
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

    pub fn insert_before(&mut self, target: isize, new_hwnd: isize, dir: SplitDir) -> bool {
        let (inserted, reb) = self.insert_before_inner(target, new_hwnd, dir);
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

    pub fn balance_ratios(&mut self) {
        if let BspNode::Split {
            dir,
            ratio,
            first,
            second,
        } = self
        {
            first.balance_ratios();
            second.balance_ratios();
            let c1 = first.leaf_count_in_dir(*dir);
            let c2 = second.leaf_count_in_dir(*dir);
            *ratio = (c1 as f32 / (c1 + c2) as f32).clamp(0.15, 0.85);
        }
    }

    pub fn swap_with_first(&mut self, target: isize) -> bool {
        let mut leaves = Vec::new();
        self.collect_leaves(&mut leaves);
        let Some(&first) = leaves.first() else {
            return false;
        };
        if first == target || !self.contains(target) {
            return false;
        }
        self.swap_leaves(first, target);
        true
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

    pub fn collect_visible_leaves<F: Fn(isize) -> bool>(&self, include: &F, out: &mut Vec<isize>) {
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

    /// Adjusts the closest ancestor split matching `dir` that contains `target`.
    pub fn is_outermost_edge(&self, target: isize, dir: super::Direction) -> bool {
        match (self, dir) {
            (
                BspNode::Split {
                    dir: SplitDir::Horizontal,
                    first,
                    ..
                },
                super::Direction::Left,
            ) => matches!(first.as_ref(), BspNode::Leaf(h) if *h == target),
            (
                BspNode::Split {
                    dir: SplitDir::Horizontal,
                    second,
                    ..
                },
                super::Direction::Right,
            ) => matches!(second.as_ref(), BspNode::Leaf(h) if *h == target),
            (
                BspNode::Split {
                    dir: SplitDir::Vertical,
                    first,
                    ..
                },
                super::Direction::Up,
            ) => matches!(first.as_ref(), BspNode::Leaf(h) if *h == target),
            (
                BspNode::Split {
                    dir: SplitDir::Vertical,
                    second,
                    ..
                },
                super::Direction::Down,
            ) => matches!(second.as_ref(), BspNode::Leaf(h) if *h == target),
            _ => false,
        }
    }

    pub fn promote_to_edge(
        root_opt: &mut Option<BspNode>,
        target: isize,
        dir: super::Direction,
    ) -> bool {
        let Some(root) = root_opt.as_ref() else {
            return false;
        };
        let mut leaves = Vec::new();
        root.collect_leaves(&mut leaves);
        if !root.contains(target) || leaves.len() < 2 || root.is_outermost_edge(target, dir) {
            return false;
        }
        Self::remove(root_opt, target);
        let Some(rest) = root_opt.take() else {
            return false;
        };
        let split_dir = match dir {
            super::Direction::Left | super::Direction::Right => SplitDir::Horizontal,
            _ => SplitDir::Vertical,
        };
        let leaf = Box::new(BspNode::Leaf(target));
        let rest = Box::new(rest);
        let (first, second) = match dir {
            super::Direction::Left | super::Direction::Up => (leaf, rest),
            _ => (rest, leaf),
        };
        let mut rebuilt = BspNode::Split {
            dir: split_dir,
            ratio: 0.5,
            first,
            second,
        };
        rebuilt.rebalance_dir_run(split_dir);
        *root_opt = Some(rebuilt);
        true
    }

    fn resize_ancestor_edge_inner(
        &mut self,
        target: isize,
        dir: SplitDir,
        delta: f32,
    ) -> Option<bool> {
        match self {
            BspNode::Leaf(_) => None,
            BspNode::Split {
                dir: split_dir,
                ratio,
                first,
                second,
            } => {
                let in_first = first.contains(target);
                let in_second = !in_first && second.contains(target);
                if !in_first && !in_second {
                    return None;
                }
                let handled = if in_first {
                    first.resize_ancestor_edge_inner(target, dir, delta)
                } else {
                    second.resize_ancestor_edge_inner(target, dir, delta)
                };
                if handled.is_some() {
                    return handled;
                }
                if *split_dir != dir {
                    return None;
                }
                let prev = *ratio;
                let next = (prev + delta).clamp(0.15, 0.85);
                *ratio = next;
                Some((next - prev).abs() > f32::EPSILON)
            }
        }
    }

    /// Adjusts the closest ancestor split matching `dir` containing `target` without flipping
    /// sign by which side `target` sits on. Returns `true` only when the ratio changed.
    pub fn resize_ancestor_edge(&mut self, target: isize, dir: SplitDir, delta: f32) -> bool {
        self.resize_ancestor_edge_inner(target, dir, delta)
            .unwrap_or(false)
    }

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
