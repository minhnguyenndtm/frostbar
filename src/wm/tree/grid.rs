use super::{bsp, Rect};

pub(super) fn grid_row_counts(n: usize, usable: Rect) -> Vec<usize> {
    if n == 0 {
        return Vec::new();
    }
    let rows = if usable.height() > usable.width() {
        (n as f32).sqrt().ceil() as usize
    } else {
        let cols = (n as f32).sqrt().ceil() as usize;
        n.div_ceil(cols)
    };
    let base = n / rows;
    let extra = n % rows;
    (0..rows).map(|r| base + usize::from(r < extra)).collect()
}

pub(super) fn try_layout_grid<M: Fn(isize) -> (i32, i32)>(
    usable: Rect,
    g: i32,
    leaves: &[isize],
    min_of: &M,
    row_weights: &[f32],
    col_weights: &[Vec<f32>],
) -> Option<Vec<(isize, Rect, bool)>> {
    let n = leaves.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let row_counts = grid_row_counts(n, usable);
    let rows = row_counts.len();
    let default_row_w = vec![1.0f32; rows];
    let row_w = if row_weights.len() == rows {
        row_weights
    } else {
        &default_row_w
    };
    let mut row_slices: Vec<&[isize]> = Vec::with_capacity(rows);
    let mut start = 0usize;
    for rc in row_counts {
        row_slices.push(&leaves[start..start + rc]);
        start += rc;
    }

    let uw = usable.width();
    let uh = usable.height();
    let row_min_hs: Vec<i32> = row_slices
        .iter()
        .map(|row| row.iter().map(|&h| min_of(h).1).max().unwrap_or(0))
        .collect();
    let total_min_h = row_min_hs
        .iter()
        .copied()
        .fold(0i32, i32::saturating_add)
        .saturating_add(g.saturating_mul(rows as i32 - 1));
    if total_min_h > uh {
        return None;
    }
    for row in &row_slices {
        let total_min_w = row
            .iter()
            .map(|&h| min_of(h).0)
            .fold(0i32, i32::saturating_add)
            .saturating_add(g.saturating_mul(row.len() as i32 - 1));
        if total_min_w > uw {
            return None;
        }
    }

    let row_heights = bsp::allocate_1d((uh - g * (rows as i32 - 1)).max(0), row_w, &row_min_hs);
    let mut out = Vec::with_capacity(n);
    let mut y = usable.top;
    for (ri, (row, rh)) in row_slices.into_iter().zip(row_heights).enumerate() {
        let bottom = if ri + 1 == rows {
            usable.bottom
        } else {
            (y + rh).min(usable.bottom)
        };
        let rc = row.len();
        let col_min_ws: Vec<i32> = row.iter().map(|&h| min_of(h).0).collect();
        let default_col_w = vec![1.0f32; rc];
        let col_w = col_weights
            .get(ri)
            .filter(|w| w.len() == rc)
            .map(Vec::as_slice)
            .unwrap_or(&default_col_w);
        let col_widths = bsp::allocate_1d((uw - g * (rc as i32 - 1)).max(0), col_w, &col_min_ws);
        let mut x = usable.left;
        for (ci, (&h, cw)) in row.iter().zip(col_widths).enumerate() {
            let right = if ci + 1 == rc {
                usable.right
            } else {
                (x + cw).min(usable.right)
            };
            out.push((
                h,
                Rect {
                    left: x,
                    top: y,
                    right,
                    bottom,
                },
                false,
            ));
            x = right + g;
        }
        y = bottom + g;
    }
    Some(out)
}
