//! Corners of the cells.

use crate::ij::Ij;
use crate::vector::{Vector, coord, dot, sum, unit};
use crate::{Cell, FACES, NEXT, SIDE, Spot, odd, scale};
use geocore::Coord;
use std::ops::Deref;

/// Corners from the middle of a cell on a grid with a third of its side; of
/// an odd resolution, on the grid of the next one with a third of that.
/// A pentagon has no last one.
const EVEN: [Ij; 6] = [
    Ij(2, 1),
    Ij(1, 2),
    Ij(-1, 1),
    Ij(-2, -1),
    Ij(-1, -2),
    Ij(1, -1),
];
const ODD: [Ij; 6] = [
    Ij(5, 4),
    Ij(1, 5),
    Ij(-4, 1),
    Ij(-5, -4),
    Ij(-1, -5),
    Ij(4, -1),
];

struct Corners {
    middle: Spot,
    /// As if the face of the middle went on.
    flat: Vec<Spot>,
    /// On the faces that they are on.
    on: Vec<Spot>,
    unit: i32,
    step: f64,
}

impl Corners {
    fn of(cell: Cell) -> Self {
        let r = cell.resolution();
        let even = r.next_multiple_of(2);
        let mut middle = cell.spot();
        middle.at = middle.at.times(3);
        if even != r {
            middle.at = middle.at.down(even);
        }
        let five = cell.is_pentagon();
        let unit = 3 * 7i32.pow(u32::from(even / 2));
        let all = if odd(r) { &ODD } else { &EVEN };
        let flat = all.iter().take(if five { 5 } else { 6 });
        let flat: Vec<Spot> = flat
            .map(|c| Spot {
                at: middle.at.plus(*c),
                ..middle
            })
            .collect();
        let on = flat.iter().map(|s| {
            let mut s = *s;
            // Those of a pentagon go around it over several faces.
            while s.over(unit, false) && five {}
            s
        });
        Self {
            middle,
            on: on.collect(),
            flat,
            unit,
            step: SIDE / scale(even) / 3.0,
        }
    }

    fn point(&self, n: usize) -> Vector {
        unit(self.on[n].plane(self.step, false))
    }

    /// Where the edge after a corner crosses that of the icosahedron: the
    /// planes of the faces meet there, and the edge is bent.
    fn bend(&self, n: usize) -> Option<Vector> {
        let m = (n + 1) % self.on.len();
        let (a, b) = (self.on[n], self.on[m]);
        if a.face == b.face {
            return None;
        }
        // Both ends on the plane of one face.
        let (from, to, other) = if self.on.len() == 6 {
            let other = if a.face == self.middle.face { b } else { a };
            (self.flat[n], self.flat[m], other.face)
        } else {
            let mut to = b;
            let back = NEXT[b.face].iter().find(|x| usize::from(x.0) == a.face)?;
            for _ in 0..back.1 {
                to.at = to.at.left();
            }
            to.at = to.at.plus(back.2.times(self.unit));
            to.face = a.face;
            (a, to, b.face)
        };
        let (p, q) = (from.plane(self.step, false), to.plane(self.step, false));
        // The edge of two faces is as far from the middle of one as from that
        // of the other.
        let across = sum(&[(1.0, FACES[from.face][0]), (-1.0, FACES[other][0])]);
        let (u, v) = (dot(across, p), dot(across, q));
        let t = u / (u - v);
        // A corner on that edge is no bend.
        (t > 1e-6 && t < 1.0 - 1e-6).then(|| unit(sum(&[(1.0 - t, p), (t, q)])))
    }
}

/// The five or six corners without the bends.
pub fn corners(cell: Cell) -> Vec<Vector> {
    let c = Corners::of(cell);
    (0..c.on.len()).map(|n| c.point(n)).collect()
}

/// Counterclockwise, not closed.
pub fn points(cell: Cell) -> Vec<Vector> {
    let c = Corners::of(cell);
    let bent = odd(cell.resolution());
    let mut out = Vec::with_capacity(MOST);
    for n in 0..c.on.len() {
        out.push(c.point(n));
        out.extend(bent.then(|| c.bend(n)).flatten());
    }
    out
}

const MOST: usize = 10;

/// The outline of a cell, counterclockwise and not closed: 5 to 10 corners,
/// for an edge that goes over one of the icosahedron is bent there. Over the
/// 180th meridian the longitudes jump, see [`Boundary::ring`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Boundary {
    all: [Coord; MOST],
    n: u8,
    middle: Coord,
}

impl Deref for Boundary {
    type Target = [Coord];

    fn deref(&self) -> &[Coord] {
        &self.all[..usize::from(self.n)]
    }
}

impl Boundary {
    /// The outline for a flat map, in degrees and not closed: longitudes go
    /// on beyond 180 instead of jumping, and are within half a turn of the
    /// middle. Around a pole the ring goes along it, a whole turn wide.
    pub fn ring(&self) -> Vec<[f64; 2]> {
        let all = self.iter().map(|c| [c.lon_deg(), c.lat_deg()]);
        unroll(all, [self.middle.lon_deg(), self.middle.lat_deg()])
    }
}

/// The nearest to `to` of the same longitudes.
fn near(lon: f64, to: f64) -> f64 {
    lon - 360.0 * ((lon - to) / 360.0).round()
}

/// Points around a cell for a flat map, see [`Boundary::ring`]. Around a pole
/// three points more close the ring along it.
pub fn unroll(all: impl Iterator<Item = [f64; 2]>, middle: [f64; 2]) -> Vec<[f64; 2]> {
    let mut out: Vec<[f64; 2]> = Vec::new();
    for [lon, lat] in all {
        let before = out.last().map_or(middle[0], |p| p[0]);
        out.push([near(lon, before), lat]);
    }
    let (Some(first), Some(last)) = (out.first().copied(), out.last().copied()) else {
        return out;
    };
    let end = near(first[0], last[0]);
    if (end - first[0]).abs() > 180.0 {
        let pole = 90f64.copysign(middle[1]);
        out.extend([[end, first[1]], [end, pole], [first[0], pole]]);
    }
    out
}

impl Cell {
    pub fn boundary(self) -> Boundary {
        let points = points(self);
        let mut all = [Coord::default(); MOST];
        for (to, p) in all.iter_mut().zip(&points) {
            *to = coord(*p);
        }
        Boundary {
            all,
            n: points.len() as u8,
            middle: self.center(),
        }
    }
}
