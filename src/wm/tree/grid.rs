use super::{bsp, Rect};

pub(super) fn try_layout_grid<M: Fn(isize) -> (i32, i32)>(
    usable: Rect,
    g: i32,
    leaves: &[isize],
    min_of: &M,
) -> Option<Vec<(isize, Rect, bool)>> {
    let n = leaves.len();
    if n == 0 {
        return Some(Vec::new());
    }
    let portrait = usable.height() > usable.width();
    let rows = if portrait {
        (n as f32).sqrt().ceil() as usize
    } else {
        let cols = (n as f32).sqrt().ceil() as usize;
        n.div_ceil(cols)
    };
    let base = n / rows;
    let extra = n % rows;
    let mut row_slices: Vec<&[isize]> = Vec::with_capacity(rows);
    let mut start = 0usize;
    for r in 0..rows {
        let rc = base + usize::from(r < extra);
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

    let row_heights = bsp::allocate_1d(
        (uh - g * (rows as i32 - 1)).max(0),
        &vec![1.0f32; rows],
        &row_min_hs,
    );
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
        let col_widths = bsp::allocate_1d(
            (uw - g * (rc as i32 - 1)).max(0),
            &vec![1.0f32; rc],
            &col_min_ws,
        );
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
