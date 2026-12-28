//! Cutting geometry into tiles by repeated halving of the tile range.
//!
//! Each half-plane cut is Sutherland and Hodgman's. A concave ring may come
//! out with edges running back and forth along the cut; [`crate::clean`]
//! turns that into proper polygons.

use geoformat::tile::{BUFFER, EXTENT};

pub type P = [f64; 2];

/// Tile columns and rows, end exclusive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Range {
    pub min: [i64; 2],
    pub max: [i64; 2],
}

impl Range {
    pub fn is_empty(&self) -> bool {
        self.min[0] >= self.max[0] || self.min[1] >= self.max[1]
    }

    pub fn intersect(&self, o: &Self) -> Self {
        Self {
            min: [0, 1].map(|i| self.min[i].max(o.min[i])),
            max: [0, 1].map(|i| self.max[i].min(o.max[i])),
        }
    }

    fn single(&self) -> bool {
        self.max[0] - self.min[0] == 1 && self.max[1] - self.min[1] == 1
    }

    /// Area covered with the buffer, in grid units.
    fn window(&self) -> (P, P) {
        let (e, b) = (i64::from(EXTENT), i64::from(BUFFER));
        (
            self.min.map(|v| (v * e - b) as f64),
            self.max.map(|v| (v * e + b) as f64),
        )
    }

    fn halves(&self) -> [Self; 2] {
        let axis = usize::from(self.max[1] - self.min[1] > self.max[0] - self.min[0]);
        let mid = (self.min[axis] + self.max[axis]) / 2;
        let (mut a, mut b) = (*self, *self);
        a.max[axis] = mid;
        b.min[axis] = mid;
        [a, b]
    }

    /// Tiles whose buffered area touches the box of the points.
    pub fn covering(points: impl Iterator<Item = P>) -> Self {
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in points {
            for i in 0..2 {
                lo[i] = lo[i].min(p[i]);
                hi[i] = hi[i].max(p[i]);
            }
        }
        if lo[0] > hi[0] {
            return Self {
                min: [0; 2],
                max: [0; 2],
            };
        }
        let (e, b) = (f64::from(EXTENT), f64::from(BUFFER));
        Self {
            min: lo.map(|v| ((v - b) / e).floor() as i64),
            max: hi.map(|v| ((v + b) / e).floor() as i64 + 1),
        }
    }
}

fn cross(a: P, b: P, axis: usize, at: f64) -> P {
    let t = (at - a[axis]) / (b[axis] - a[axis]);
    let mut p = [0.0; 2];
    p[axis] = at;
    p[1 - axis] = a[1 - axis] + t * (b[1 - axis] - a[1 - axis]);
    p
}

/// Keeps the part of a ring on one side of `at`: `sign` 1 keeps smaller
/// coordinates, -1 larger.
pub(crate) fn cut_ring(ring: &[P], axis: usize, at: f64, sign: f64) -> Vec<P> {
    let mut out = Vec::with_capacity(ring.len() + 4);
    let Some(mut a) = ring.last().copied() else {
        return out;
    };
    let inside = |p: P| (at - p[axis]) * sign >= 0.0;
    for &b in ring {
        if inside(a) != inside(b) {
            let c = cross(a, b, axis, at);
            if out.last() != Some(&c) {
                out.push(c);
            }
        }
        if inside(b) && out.last() != Some(&b) {
            out.push(b);
        }
        a = b;
    }
    if out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

pub(crate) fn cut_line(line: &[P], axis: usize, at: f64, sign: f64, out: &mut Vec<Vec<P>>) {
    let inside = |p: P| (at - p[axis]) * sign >= 0.0;
    let mut cur: Vec<P> = Vec::new();
    for (i, &b) in line.iter().enumerate() {
        if i > 0 && inside(line[i - 1]) != inside(b) {
            let c = cross(line[i - 1], b, axis, at);
            if cur.last() != Some(&c) {
                cur.push(c);
            }
            if !inside(b) {
                out.push(std::mem::take(&mut cur));
            }
        }
        if inside(b) && cur.last() != Some(&b) {
            cur.push(b);
        }
    }
    out.push(cur);
    out.retain(|l| l.len() >= 2);
}

/// Stretches a ring along one axis: `edge` tells where a coordinate that lies
/// on an edge goes. The rest of the ring keeps its place and its directions.
pub(crate) fn beyond(ring: &[P], axis: usize, edge: impl Fn(f64) -> Option<f64>) -> Vec<P> {
    let n = ring.len();
    let mut out = Vec::with_capacity(n + 4);
    for (i, p) in ring.iter().enumerate() {
        let Some(to) = edge(p[axis]) else {
            out.push(*p);
            continue;
        };
        let along = |i: usize| edge(ring[i % n][axis]) == Some(to);
        let mut moved = *p;
        moved[axis] = to;
        match (along(i + n - 1), along(i + 1)) {
            (true, true) => out.push(moved),
            (false, true) => out.extend([*p, moved]),
            (true, false) => out.extend([moved, *p]),
            (false, false) => out.push(*p),
        }
    }
    out
}

fn cut(parts: &[Vec<P>], area: bool, r: &Range) -> Vec<Vec<P>> {
    let (lo, hi) = r.window();
    let mut parts: Vec<Vec<P>> = parts.to_vec();
    for axis in 0..2 {
        for (at, sign) in [(hi[axis], 1.0), (lo[axis], -1.0)] {
            if parts.iter().flatten().all(|p| (at - p[axis]) * sign >= 0.0) {
                continue;
            }
            parts = if area {
                parts
                    .iter()
                    .map(|p| cut_ring(p, axis, at, sign))
                    .filter(|p| p.len() >= 3)
                    .collect()
            } else {
                let mut out = Vec::new();
                parts
                    .iter()
                    .for_each(|p| cut_line(p, axis, at, sign, &mut out));
                out
            };
        }
    }
    parts
}

fn is_full(parts: &[Vec<P>], r: &Range) -> bool {
    let (lo, hi) = r.window();
    let corner = |p: &P| (0..2).all(|i| p[i] == lo[i] || p[i] == hi[i]);
    if parts.len() != 1 || parts[0].len() != 4 || !parts[0].iter().all(corner) {
        return false;
    }
    // A ring that only passes around the window also comes out as corners,
    // but walks back and forth and has no surface.
    let r = &parts[0];
    let twice: f64 = (0..4)
        .map(|i| r[i][0] * r[(i + 1) % 4][1] - r[(i + 1) % 4][0] * r[i][1])
        .sum();
    twice.abs() == 2.0 * (hi[0] - lo[0]) * (hi[1] - lo[1])
}

/// Calls `emit` for every tile of `range` that the geometry reaches, with the
/// geometry cut to the buffered tile, in grid units. `parts` are rings of one
/// polygon when `area` is set, else lines.
pub fn split(
    parts: Vec<Vec<P>>,
    area: bool,
    range: Range,
    emit: &mut impl FnMut([i64; 2], &[Vec<P>]),
) {
    split_for(None, parts, area, range, emit);
}

/// [`split`] for one tile only. The cuts on the way to it are the same, so its
/// piece is the same to the last digit.
pub fn split_for(
    only: Option<[i64; 2]>,
    parts: Vec<Vec<P>>,
    area: bool,
    range: Range,
    emit: &mut impl FnMut([i64; 2], &[Vec<P>]),
) {
    let wanted =
        |r: &Range| only.is_none_or(|t| (0..2).all(|i| r.min[i] <= t[i] && t[i] < r.max[i]));
    let reach = Range::covering(parts.iter().flatten().copied());
    let range = range.intersect(&reach);
    if range.is_empty() || parts.is_empty() || !wanted(&range) {
        return;
    }
    let parts = cut(&parts, area, &range);
    if parts.is_empty() {
        return;
    }
    if range.single() {
        emit(range.min, &parts);
    } else if area && is_full(&parts, &range) {
        // Inside of a large area: no need to go down to single tiles.
        let whole = only.map_or(range, |t| Range {
            min: t,
            max: t.map(|v| v + 1),
        });
        for y in whole.min[1]..whole.max[1] {
            for x in whole.min[0]..whole.max[0] {
                let one = Range {
                    min: [x, y],
                    max: [x + 1, y + 1],
                };
                let (lo, hi) = one.window();
                let ring = vec![lo, [hi[0], lo[1]], hi, [lo[0], hi[1]]];
                emit([x, y], &[ring]);
            }
        }
    } else {
        match range.halves() {
            [a, b] if !wanted(&a) => split_for(only, parts, area, b, emit),
            [a, b] if !wanted(&b) => split_for(only, parts, area, a, emit),
            [a, b] => {
                split_for(only, parts.clone(), area, a, emit);
                split_for(only, parts, area, b, emit);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    const ALL: Range = Range {
        min: [0, 0],
        max: [16, 16],
    };

    fn area(r: &[P]) -> f64 {
        (0..r.len())
            .map(|i| {
                let (a, b) = (r[i], r[(i + 1) % r.len()]);
                a[0] * b[1] - b[0] * a[1]
            })
            .sum::<f64>()
            / 2.0
    }

    #[test]
    fn large_polygon_covers_tiles_exactly() {
        let e = 4096.0;
        let ring = vec![[e, e], [e * 9.0, e], [e * 9.0, e * 9.0], [e, e * 9.0]];
        let hole = vec![
            [e * 4.0, e * 4.0],
            [e * 4.0, e * 5.0],
            [e * 5.0, e * 5.0],
            [e * 5.0, e * 4.0],
        ];
        let mut tiles = BTreeMap::new();
        split(vec![ring, hole], true, ALL, &mut |t, parts| {
            let sum: f64 = parts.iter().map(|p| area(p)).sum();
            assert!(tiles.insert(t, sum).is_none(), "{t:?} twice");
        });
        assert_eq!(tiles.len(), 10 * 10); // the buffer reaches the neighbours
        let full = (4096.0 + 256.0f64).powi(2);
        assert_eq!(tiles[&[2, 2]], full);
        assert_eq!(tiles[&[7, 7]], full);
        // The hole tile keeps only the buffer frame.
        assert_eq!(tiles[&[4, 4]], full - 4096.0 * 4096.0);
    }

    #[test]
    fn a_ring_around_a_window_does_not_fill_it() {
        // A C shape around the tiles in the middle, open to the west.
        let e = 4096.0;
        let c = [
            [0.0, 0.0],
            [16.0, 0.0],
            [16.0, 16.0],
            [0.0, 16.0],
            [0.0, 15.0],
            [15.0, 15.0],
            [15.0, 1.0],
            [0.0, 1.0],
        ];
        let ring = c.map(|p| p.map(|v| v * e)).to_vec();
        split(vec![ring], true, ALL, &mut |t, parts| {
            let inner = |v: i64| (2..14).contains(&v);
            let sum: f64 = parts.iter().map(|p| area(p)).sum();
            assert!(!(inner(t[0]) && inner(t[1])) || sum == 0.0, "{t:?}");
        });
    }

    #[test]
    fn line_leaves_and_returns() {
        let line = vec![
            [100.0, 100.0],
            [5000.0, 100.0],
            [5000.0, 300.0],
            [100.0, 300.0],
        ];
        let mut got = BTreeMap::new();
        split(vec![line], false, ALL, &mut |t, parts| {
            got.insert(t, parts.to_vec());
        });
        assert_eq!(got.len(), 2);
        assert_eq!(got[&[0, 0]].len(), 2);
        assert_eq!(got[&[0, 0]][0], [[100.0, 100.0], [4224.0, 100.0]]);
        assert_eq!(got[&[1, 0]].len(), 1);
    }
}
