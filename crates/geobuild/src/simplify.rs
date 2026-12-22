//! Line simplification by effective area (Visvalingam and Whyatt, 1993) that
//! keeps shared boundaries shared.
//!
//! The result for a chain of points does not depend on its direction, and
//! polygons are cut into chains at junctions ([`crate::topology`]), so two
//! neighbours always simplify their common border in the same way.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// World coordinates: 2^32 units around the Earth, x to the east, y south.
pub type World = [i64; 2];

/// Zoom at which one tile unit equals one world unit.
pub const WORLD_ZOOM: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Vertex {
    pub at: World,
    /// Never removed: another boundary branches off here.
    pub fixed: bool,
}

/// Rounds to the tile grid of a zoom.
pub fn grid(p: World, zoom: u8) -> World {
    let s = WORLD_ZOOM - zoom;
    p.map(|v| (v + ((1i64 << s) >> 1)) >> s)
}

/// Twice the area of a triangle.
fn triangle(a: World, b: World, c: World) -> u64 {
    ((b[0] - a[0]) * (c[1] - a[1]) - (c[0] - a[0]) * (b[1] - a[1])).unsigned_abs()
}

/// Merges neighbours that fall on the same grid point. The survivor does not
/// depend on the direction.
fn merge_equal(line: &mut Vec<Vertex>, zoom: u8) {
    line.dedup_by(|b, a| {
        let same = grid(a.at, zoom) == grid(b.at, zoom);
        if same && (b.fixed, Reverse(b.at)) > (a.fixed, Reverse(a.at)) {
            *a = *b;
        }
        same
    });
}

/// Which points of an open chain survive; the ends always do. `tolerance` is
/// twice the area, in squared grid units, below which a point is dropped.
fn survivors(points: &[World], tolerance: u64) -> Vec<bool> {
    let n = points.len();
    let mut keep = vec![true; n];
    if n < 3 || tolerance == 0 {
        return keep;
    }
    let mut prev: Vec<u32> = (0..n as u32).map(|i| i.saturating_sub(1)).collect();
    let mut next: Vec<u32> = (1..=n as u32).collect();
    let mut area = vec![u64::MAX; n];
    // Ties are broken by position on the map, not in the chain.
    let mut heap = BinaryHeap::new();
    for i in 1..n - 1 {
        area[i] = triangle(points[i - 1], points[i], points[i + 1]);
        if area[i] < tolerance {
            heap.push(Reverse((area[i], points[i], i as u32)));
        }
    }
    while let Some(Reverse((a, _, i))) = heap.pop() {
        let i = i as usize;
        if !keep[i] || a != area[i] {
            continue;
        }
        keep[i] = false;
        let (p, q) = (prev[i] as usize, next[i] as usize);
        next[p] = q as u32;
        prev[q] = p as u32;
        for j in [p, q] {
            if j == 0 || j == n - 1 {
                continue;
            }
            // Never below the area just removed: otherwise a gentle curve
            // would be eaten point by point.
            area[j] = triangle(
                points[prev[j] as usize],
                points[j],
                points[next[j] as usize],
            )
            .max(a);
            if area[j] < tolerance {
                heap.push(Reverse((area[j], points[j], j as u32)));
            }
        }
    }
    keep
}

/// Simplifies an open line in place.
pub fn line(line: &mut Vec<Vertex>, zoom: u8, tolerance: u64) {
    merge_equal(line, zoom);
    chain(line, zoom, tolerance);
}

fn chain(line: &mut Vec<Vertex>, zoom: u8, tolerance: u64) {
    let points: Vec<World> = line.iter().map(|v| grid(v.at, zoom)).collect();
    let mut keep = survivors(&points, tolerance).into_iter();
    line.retain(|_| keep.next() == Some(true));
}

/// Simplifies an open ring in place; fewer than three points mean it is gone.
pub fn ring(ring: &mut Vec<Vertex>, zoom: u8, tolerance: u64) {
    merge_equal(ring, zoom);
    while ring.len() > 1
        && let (Some(a), Some(b)) = (ring.first().copied(), ring.last().copied())
        && grid(a.at, zoom) == grid(b.at, zoom)
    {
        ring.pop();
        if (b.fixed, Reverse(b.at)) > (a.fixed, Reverse(a.at)) {
            ring[0] = b;
        }
    }
    if ring.len() < 3 || tolerance == 0 {
        return;
    }
    // Chains need two fixed ends. A ring without junctions gets them at its
    // extreme points, which are the same for whoever else owns the ring.
    let start = ring
        .iter()
        .position(|v| v.fixed)
        .or_else(|| (0..ring.len()).min_by_key(|&i| ring[i].at))
        .unwrap_or(0);
    ring.rotate_left(start);
    let mut cuts: Vec<usize> = (0..ring.len())
        .filter(|&i| i == 0 || ring[i].fixed)
        .collect();
    if cuts.len() == 1 {
        let o = ring[0].at;
        let far = (1..ring.len()).max_by_key(|&i| {
            let d = [0, 1].map(|k| i128::from(ring[i].at[k] - o[k]));
            (d[0] * d[0] + d[1] * d[1], ring[i].at)
        });
        cuts.extend(far);
    }
    cuts.push(ring.len());
    let first = ring[0];
    let mut out = Vec::with_capacity(ring.len());
    for w in cuts.windows(2) {
        let mut piece = ring[w[0]..w[1]].to_vec();
        piece.push(*ring.get(w[1]).unwrap_or(&first));
        chain(&mut piece, zoom, tolerance);
        piece.pop();
        out.extend(piece);
    }
    *ring = out;
}

/// The same reduction for a line that is already in tile units.
pub fn tile_line(points: &mut Vec<[i32; 2]>, tolerance: u64) {
    points.dedup();
    let wide: Vec<World> = points.iter().map(|p| p.map(i64::from)).collect();
    let n = wide.len();
    if n < 3 {
        return;
    }
    let mut keep = if wide[0] == wide[n - 1] {
        // Two carriageways of one road joined at both ends make a loop with
        // hardly any area. Its far end must stay, or the road disappears.
        let far = (1..n - 1)
            .max_by_key(|&i| {
                let d = [0, 1].map(|k| wide[i][k] - wide[0][k]);
                (d[0] * d[0] + d[1] * d[1], wide[i])
            })
            .unwrap_or(1);
        let mut first = survivors(&wide[..=far], tolerance);
        first.pop();
        first.extend(survivors(&wide[far..], tolerance));
        first
    } else {
        survivors(&wide, tolerance)
    }
    .into_iter();
    points.retain(|_| keep.next() == Some(true));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wavy(n: i64) -> Vec<Vertex> {
        (0..n)
            .map(|i| Vertex {
                at: [i * 700, (i * i * 7919) % 3001],
                fixed: false,
            })
            .collect()
    }

    #[test]
    fn direction_does_not_matter() {
        for zoom in [6, 10, 13] {
            let (mut a, mut b) = (wavy(400), wavy(400));
            b.reverse();
            line(&mut a, zoom, 48);
            line(&mut b, zoom, 48);
            b.reverse();
            assert_eq!(a, b, "zoom {zoom}");
            assert!(a.len() < 400);
        }
    }

    #[test]
    fn neighbours_keep_a_common_border() {
        // Two polygons on both sides of a wavy line between two junctions.
        let mut border = wavy(300);
        let n = border.len();
        border[0].fixed = true;
        border[n - 1].fixed = true;
        let side = |y: i64| {
            [[300 * 700, y], [150 * 700, y * 2], [-700, y]].map(|at| Vertex { at, fixed: false })
        };
        let mut below: Vec<_> = border.iter().copied().chain(side(200_000)).collect();
        let mut above: Vec<_> = border.iter().copied().chain(side(-200_000)).collect();
        above.reverse();
        above.rotate_left(77);
        for zoom in (8..=14).rev() {
            ring(&mut below, zoom, 48);
            ring(&mut above, zoom, 48);
            let shared = |r: &[Vertex]| {
                let mut v: Vec<World> = r
                    .iter()
                    .map(|v| v.at)
                    .filter(|p| p[1].abs() <= 3001)
                    .collect();
                v.sort_unstable();
                v
            };
            assert_eq!(shared(&below), shared(&above), "zoom {zoom}");
        }
        assert!(below.len() < 250);
    }

    #[test]
    fn a_thin_loop_keeps_its_length() {
        let mut l = vec![[0, 0], [500, 1], [1000, 0], [500, -1], [0, 0]];
        tile_line(&mut l, 1200);
        assert_eq!(l, [[0, 0], [1000, 0], [0, 0]]);
    }

    #[test]
    fn straight_points_go_corners_stay() {
        let mut r: Vec<Vertex> = [[0, 0], [500, 0], [1000, 0], [1000, 1000], [0, 1000]]
            .map(|at| Vertex { at, fixed: false })
            .to_vec();
        ring(&mut r, 20, 1);
        assert_eq!(r.len(), 4);
        ring(&mut r, 4, 48);
        assert!(r.len() < 3);
    }
}
