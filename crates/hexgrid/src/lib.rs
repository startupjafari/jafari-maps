//! The hexagons that H3 divides the globe into, with the same indexes.
//!
//! An own implementation by the published description: twenty faces of an
//! icosahedron, a plane of hexagons on each, seven times as many cells with
//! every resolution, twelve pentagons at the corners. Positions are vectors
//! and places on a face are pairs of whole numbers ([`ij::Ij`]).
//! `docs/ANALYTICS.md` tells what it was compared with.

mod cover;
mod ij;
mod outline;
mod tables;
mod vector;

pub use cover::cover;
pub use outline::{Boundary, unroll};

use geocore::Coord;
use ij::{Ij, LEFT, RIGHT, STEPS};
use std::collections::HashSet;
use std::fmt;
use tables::{BASE, FACES, HOME, NEXT, PENTAGONS};
use vector::{Vector, dot, sum, unit};

/// The finest resolution.
pub const FINEST: u8 = 15;
/// Side between the middles of two cells of resolution 0 on the plane of a
/// face, in radii of the globe: the golden ratio is in it.
const SIDE: f64 = 0.381_966_011_250_105;
/// Radius of the sphere with the area of the ellipsoid WGS 84.
const EARTH_KM: f64 = 6_371.007_180_918_475;
/// The grid of an odd resolution is turned by atan(√3 / 5).
const TURN: [f64; 2] = [0.944_911_182_523_068, 0.327_326_835_353_988_6];

const RESOLUTION_AT: u32 = 52;
const BASE_AT: u32 = 45;
/// The mode of a cell with every digit unused.
const EMPTY: u64 = (1 << 59) | ((1 << BASE_AT) - 1);

/// A hexagon or one of the pentagons: a valid index of H3.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cell(u64);

/// A place on a face.
#[derive(Clone, Copy)]
struct Spot {
    face: usize,
    at: Ij,
}

impl Spot {
    /// Moves a place beyond an edge to the next face; `false`: it is on its
    /// own. The grid is one of an even resolution with `unit` steps in one of
    /// resolution 0.
    fn over(&mut self, unit: i32, missing: bool) -> bool {
        let most = 2 * unit;
        let [i, j, k] = self.at.ijk();
        if i + j + k <= most {
            return false;
        }
        let edge = match (j > 0, k > 0) {
            (_, false) => 0,
            (false, true) => 1,
            (true, true) => 2,
        };
        if missing && edge == 1 {
            // Around a pentagon, whose sixth part is not there.
            let middle = Ij(most, 0);
            self.at = self.at.minus(middle).right().plus(middle);
        }
        let (face, turns, middle) = NEXT[self.face][edge];
        self.face = face.into();
        for _ in 0..turns {
            self.at = self.at.left();
        }
        self.at = self.at.plus(middle.times(unit));
        true
    }

    /// On the plane that touches the globe in the middle of the face; `step`
    /// is the side of the grid there.
    fn plane(&self, step: f64, turned: bool) -> Vector {
        let [mut x, mut y] = self.at.xy();
        if turned {
            let [c, s] = TURN;
            (x, y) = (x * c - y * s, x * s + y * c);
        }
        let [middle, a, b] = FACES[self.face];
        sum(&[(1.0, middle), (x * step, a), (y * step, b)])
    }
}

/// √7 to the power of a resolution.
fn scale(resolution: u8) -> f64 {
    let whole = 7f64.powi(i32::from(resolution / 2));
    if resolution % 2 == 1 {
        whole * 7f64.sqrt()
    } else {
        whole
    }
}

/// Whether the grid of a resolution is turned.
fn odd(resolution: u8) -> bool {
    resolution % 2 == 1
}

impl Cell {
    /// The cell a point is in; `None`: there is no such resolution.
    pub fn at(p: Coord, resolution: u8) -> Option<Self> {
        let p = vector::of(p.lon_deg(), p.lat_deg());
        (resolution <= FINEST).then(|| Self::with(p, resolution))
    }

    /// Of a point on the unit sphere.
    fn with(p: Vector, resolution: u8) -> Self {
        let (mut face, mut near) = (0, f64::MIN);
        for (n, [middle, ..]) in FACES.iter().enumerate() {
            let d = dot(p, *middle);
            if d > near {
                (face, near) = (n, d);
            }
        }
        let [_, a, b] = FACES[face];
        let k = scale(resolution) / (SIDE * near);
        let (mut x, mut y) = (dot(p, a) * k, dot(p, b) * k);
        if odd(resolution) {
            let [c, s] = TURN;
            (x, y) = (x * c + y * s, y * c - x * s);
        }
        Self::on(face, Ij::containing([x, y]), resolution)
    }

    fn on(face: usize, mut at: Ij, resolution: u8) -> Self {
        let mut cell = Self(EMPTY | u64::from(resolution) << RESOLUTION_AT);
        for r in (1..=resolution).rev() {
            let up = at.up(r);
            let step = at.minus(up.down(r));
            let digit = STEPS.iter().position(|s| *s == step);
            debug_assert!(digit.is_some());
            cell.set(r, digit.unwrap_or(0) as u8);
            at = up;
        }
        // A point of a face is never more than two cells from its middle.
        let [i, j, k] = at.ijk().map(|v| v.min(2) as usize);
        let (base, turns) = BASE[face][i][j][k];
        cell.0 |= u64::from(base) << BASE_AT;
        match pentagon(base) {
            None => {
                for _ in 0..turns {
                    cell.turn(&LEFT);
                }
            }
            Some(clockwise) => {
                if cell.leading() == 1 {
                    let back = clockwise.contains(&(face as u8));
                    cell.turn(if back { &RIGHT } else { &LEFT });
                }
                for _ in 0..turns {
                    cell.turn(&LEFT);
                    // The missing part is stepped over.
                    if cell.leading() == 1 {
                        cell.turn(&LEFT);
                    }
                }
            }
        }
        cell
    }

    /// The index as a number, if it is one of a cell.
    pub fn new(index: u64) -> Option<Self> {
        let c = Self(index);
        let r = c.resolution();
        let ok = index >> 56 == 0b1000
            && usize::from(c.base()) < HOME.len()
            && (1..=FINEST).all(|n| (c.digit(n) == 7) == (n > r))
            && !(c.leading() == 1 && pentagon(c.base()).is_some());
        ok.then_some(c)
    }

    /// The index as H3 writes it, hexadecimal; only of a cell.
    pub fn parse(s: &str) -> Option<Self> {
        let digits = (1..=16).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_hexdigit());
        digits
            .then(|| u64::from_str_radix(s, 16).ok())
            .flatten()
            .and_then(Self::new)
    }

    pub fn index(self) -> u64 {
        self.0
    }

    pub fn resolution(self) -> u8 {
        (self.0 >> RESOLUTION_AT & 15) as u8
    }

    fn base(self) -> u8 {
        (self.0 >> BASE_AT & 127) as u8
    }

    fn digit(self, resolution: u8) -> u8 {
        (self.0 >> (3 * u32::from(FINEST - resolution)) & 7) as u8
    }

    fn set(&mut self, resolution: u8, digit: u8) {
        let at = 3 * u32::from(FINEST - resolution);
        self.0 = self.0 & !(7 << at) | u64::from(digit) << at;
    }

    /// The first digit that is not zero; 0: all are.
    fn leading(self) -> u8 {
        let all = (1..=self.resolution()).map(|r| self.digit(r));
        all.into_iter().find(|d| *d != 0).unwrap_or(0)
    }

    fn turn(&mut self, to: &[u8; 7]) {
        for r in 1..=self.resolution() {
            self.set(r, to[usize::from(self.digit(r))]);
        }
    }

    pub fn is_pentagon(self) -> bool {
        self.leading() == 0 && pentagon(self.base()).is_some()
    }

    /// Where the middle is, in the grid of this resolution.
    fn spot(self) -> Spot {
        let resolution = self.resolution();
        let (home, start) = HOME[usize::from(self.base())];
        let five = pentagon(self.base()).is_some();
        let mut c = self;
        if five && c.leading() == 5 {
            c.turn(&RIGHT);
        }
        let mut s = Spot {
            face: home.into(),
            at: start,
        };
        for r in 1..=resolution {
            s.at = s.at.down(r).plus(STEPS[usize::from(c.digit(r))]);
        }
        // The edges of the faces lie on the grids of the even resolutions.
        let even = resolution.next_multiple_of(2);
        let mut on = s;
        if even != resolution {
            on.at = on.at.down(even);
        }
        let unit = 7i32.pow(u32::from(even / 2));
        if !on.over(unit, five && c.leading() == 4) {
            return s;
        }
        while five && on.over(unit, false) {}
        if even != resolution {
            on.at = on.at.up(even);
        }
        on
    }

    fn middle(self) -> Vector {
        let r = self.resolution();
        unit(self.spot().plane(SIDE / scale(r), odd(r)))
    }

    pub fn center(self) -> Coord {
        vector::coord(self.middle())
    }

    /// The cell of a coarser resolution whose index begins this one. Its
    /// children do not fill it exactly: some of their points lie in its
    /// neighbours. `None`: that resolution is finer.
    pub fn parent(self, resolution: u8) -> Option<Self> {
        let own = self.resolution();
        (resolution <= own).then(|| {
            let unused = (1 << (3 * u32::from(FINEST - resolution))) - 1;
            let r = u64::from(resolution) << RESOLUTION_AT;
            Self(self.0 & !(15 << RESOLUTION_AT) | r | unused)
        })
    }

    /// All cells with this ancestor in the order of their indexes; none for a
    /// coarser resolution and beyond the finest.
    pub fn children(self, resolution: u8) -> impl Iterator<Item = Self> {
        let own = self.resolution();
        let mut left = self.children_count(resolution);
        let mut next = self;
        if left > 0 {
            next.0 = next.0 & !(15 << RESOLUTION_AT) | u64::from(resolution) << RESOLUTION_AT;
            for r in own + 1..=resolution {
                next.set(r, 0);
            }
        }
        let five = self.is_pentagon();
        std::iter::from_fn(move || {
            left = left.checked_sub(1)?;
            let now = next;
            let mut r = resolution;
            while left > 0 && next.digit(r) == 6 {
                next.set(r, 0);
                r -= 1;
            }
            if left > 0 {
                next.set(r, next.digit(r) + 1);
                if five && next.leading() == 1 {
                    next.set(r, 2);
                }
            }
            Some(now)
        })
    }

    /// How many there are of [`Cell::children`].
    pub fn children_count(self, resolution: u8) -> u64 {
        match resolution.checked_sub(self.resolution()) {
            Some(n) if resolution <= FINEST => {
                let all = 7u64.pow(n.into());
                if self.is_pentagon() {
                    1 + 5 * (all - 1) / 6
                } else {
                    all
                }
            }
            _ => 0,
        }
    }

    /// Where among all the parts of its parent of `resolution` this cell is:
    /// three bits for each resolution between, in the order of the indexes.
    pub fn place_in(self, resolution: u8) -> u64 {
        let own = self.resolution();
        let bits = 3 * u32::from(own.saturating_sub(resolution));
        self.0 >> (3 * u32::from(FINEST - own)) & ((1 << bits) - 1)
    }

    /// The cell with this [`Cell::place_in`]; `None`: there is none. Much
    /// quicker than reading an index.
    pub fn part_at(self, resolution: u8, place: u64) -> Option<Self> {
        /// The lowest bit of every digit.
        const ONES: u64 = 0o111_111_111_111_111;
        let own = self.resolution();
        let steps = resolution
            .checked_sub(own)
            .filter(|_| resolution <= FINEST)?;
        let bits = 3 * u32::from(steps);
        if place >> bits != 0 || place & place >> 1 & place >> 2 & ONES != 0 {
            return None; // 7 is no digit
        }
        // The first digit of a part of a pentagon is never 1.
        let first = (u64::BITS - place.leading_zeros()).saturating_sub(1) / 3 * 3;
        if place >> first == 1 && self.is_pentagon() {
            return None;
        }
        let at = 3 * u32::from(FINEST - resolution);
        let digits = ((1 << bits) - 1) << at;
        let cleared = self.0 & !(15 << RESOLUTION_AT) & !digits;
        Some(Self(
            cleared | u64::from(resolution) << RESOLUTION_AT | place << at,
        ))
    }

    /// The five or six cells that share an edge with this one.
    pub fn neighbors(self) -> impl Iterator<Item = Self> {
        let (middle, r) = (self.middle(), self.resolution());
        let c = outline::corners(self);
        (0..c.len()).map(move |n| {
            // The middle, reflected in the edge, is well inside of the next
            // cell, whatever the faces and their turns are.
            let edge = unit(sum(&[(1.0, c[n]), (1.0, c[(n + 1) % c.len()])]));
            let over = sum(&[(2.0 * dot(edge, middle), edge), (-1.0, middle)]);
            Self::with(over, r)
        })
    }

    /// The cells that are at most `k` steps away, the nearest first: up to
    /// 1 + 3k(k + 1) of them.
    pub fn disk(self, k: u32) -> Vec<Self> {
        let mut out = vec![self];
        let mut seen = HashSet::from([self]);
        let mut from = 0;
        for _ in 0..k {
            let to = out.len();
            for i in from..to {
                for c in out[i].neighbors() {
                    if seen.insert(c) {
                        out.push(c);
                    }
                }
            }
            if out.len() == to {
                break;
            }
            from = to;
        }
        out
    }

    /// Of the spherical polygon.
    pub fn area_km2(self) -> f64 {
        let (middle, ring) = (self.middle(), outline::points(self));
        let next = ring.iter().cycle().skip(1);
        let all = ring.iter().zip(next);
        all.map(|(a, b)| vector::area(middle, *a, *b)).sum::<f64>() * EARTH_KM * EARTH_KM
    }
}

/// How many cells a resolution has on the whole globe.
pub fn count(resolution: u8) -> u64 {
    2 + 120 * 7u64.pow(resolution.min(FINEST).into())
}

/// Side of a mean hexagon of a resolution, radians.
pub fn side(resolution: u8) -> f64 {
    // The area of a hexagon is 3√3/2 of its side squared.
    let area = 4.0 * std::f64::consts::PI / count(resolution) as f64;
    (area / (1.5 * 3f64.sqrt())).sqrt()
}

/// No cell of a resolution is wider, radians.
pub fn widest(resolution: u8) -> f64 {
    2.5 * side(resolution)
}

/// The faces of [`PENTAGONS`] if this base cell is one.
fn pentagon(base: u8) -> Option<[u8; 2]> {
    // Asked for every point.
    const ALL: [bool; 128] = {
        let mut out = [false; 128];
        let mut i = 0;
        while i < PENTAGONS.len() {
            out[PENTAGONS[i].0 as usize] = true;
            i += 1;
        }
        out
    };
    if !ALL[usize::from(base & 127)] {
        return None;
    }
    PENTAGONS.iter().find(|p| p.0 == base).map(|p| p.1)
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{:x}", self.0)
    }
}

impl fmt::Debug for Cell {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Cell({self})")
    }
}
