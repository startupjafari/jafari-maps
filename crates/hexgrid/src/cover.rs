//! Cells and boxes of degrees.

use crate::vector::{Vector, degrees, dot, sum, unit};
use crate::{Cell, FINEST, count, outline};
use geocore::Coord;
use std::collections::HashSet;

/// Parts of an edge of a cell between which it is taken for a straight line
/// of the flat map.
const PARTS: usize = 8;

/// West, south, east, north; a box over the 180th meridian ends west of where
/// it begins.
type Box = [f64; 4];

fn sound([w, s, e, n]: Box) -> bool {
    [w, e].iter().all(|v| (-180.0..=180.0).contains(v)) && -90.0 <= s && s <= n && n <= 90.0
}

impl Cell {
    /// Whether some of the cell is in the box. A cell that ends within a
    /// millionth of its size from it may be taken for one that does.
    pub fn touches(self, bbox: Box) -> bool {
        if !sound(bbox) {
            return false;
        }
        let corners = outline::points(self);
        let next = corners.iter().cycle().skip(1);
        let pairs = corners.iter().zip(next);
        let part = |a: Vector, b: Vector, n: usize| {
            let t = n as f64 / PARTS as f64;
            degrees(unit(sum(&[(1.0 - t, a), (t, b)])))
        };
        let ring = pairs.flat_map(|(a, b)| (0..PARTS).map(move |n| part(*a, *b, n)));
        let middle = degrees(self.middle());
        let ring = outline::unroll(ring, middle);
        // An arc and its chord on the map are so far apart.
        let side = dot(corners[0], corners[1]).min(1.0).acos() / PARTS as f64;
        let far = ring.iter().fold(0f64, |m, p| m.max(p[1].abs())).min(89.9);
        let away = (side * side * far.to_radians().tan()).to_degrees() + 1e-7;
        let wide = away / far.to_radians().cos();
        let [w, s, mut e, n] = bbox;
        if e < w {
            e += 360.0;
        }
        [-360.0, 0.0, 360.0].iter().any(|turn| {
            let b = [w + turn - wide, s - away, e + turn + wide, n + away];
            meets(&ring, b)
        })
    }
}

/// Whether a ring and a box have a common point.
fn meets(ring: &[[f64; 2]], b: Box) -> bool {
    let next = ring.iter().cycle().skip(1);
    let mut inside = false;
    for (p, q) in ring.iter().zip(next) {
        if crosses(*p, *q, b) {
            return true;
        }
        // No edge is in the box: all of it is in the ring, or nothing.
        let [x, y] = [b[0], b[1]];
        if (p[1] > y) != (q[1] > y) {
            let at = p[0] + (y - p[1]) / (q[1] - p[1]) * (q[0] - p[0]);
            inside ^= x < at;
        }
    }
    inside
}

/// Liang and Barsky, "A new concept and method for line clipping", 1984.
fn crosses(p: [f64; 2], q: [f64; 2], b: Box) -> bool {
    let (mut from, mut to) = (0f64, 1f64);
    for i in 0..2 {
        let d = q[i] - p[i];
        for (step, room) in [(-d, p[i] - b[i]), (d, b[i + 2] - p[i])] {
            if step == 0.0 {
                if room < 0.0 {
                    return false;
                }
            } else if step < 0.0 {
                from = from.max(room / step);
            } else {
                to = to.min(room / step);
            }
        }
    }
    from <= to
}

/// The cells that together cover a box, in the order of their indexes: all
/// that have a part in it. A box over the 180th meridian ends west of where
/// it begins. `None`: they are more than `limit`. Nothing for what is not a
/// box or a resolution.
pub fn cover(bbox: Box, resolution: u8, limit: usize) -> Option<Vec<Cell>> {
    if !sound(bbox) || resolution > FINEST {
        return Some(Vec::new());
    }
    let [w, s, e, n] = bbox;
    let turn = if e < w { 360.0 } else { 0.0 };
    let middle = (w + e + turn) / 2.0;
    let middle = if middle > 180.0 {
        middle - 360.0
    } else {
        middle
    };
    let first = Cell::at(Coord::from_degrees(middle, (s + n) / 2.0), resolution)?;
    let mut seen = HashSet::from([first]);
    let mut out = vec![first];
    let mut i = 0;
    while let Some(c) = out.get(i).copied() {
        if out.len() > limit {
            return None;
        }
        i += 1;
        for c in c.neighbors() {
            if seen.insert(c) && c.touches(bbox) {
                out.push(c);
            }
        }
    }
    debug_assert!(out.len() as u64 <= count(resolution));
    out.sort_unstable();
    Some(out)
}
