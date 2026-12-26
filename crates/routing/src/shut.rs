//! Roads that one request may not use because of where they are: inside of
//! an area, or at a toll booth. The costs of cells do not know of them, so
//! the cells that have such roads are looked into.

use crate::cost;
use crate::format::{Damaged, node};
use crate::route::{Avoid, Piece, Route, RouteError, RouteRequest, Router};
use geocore::{BBox, Coord};

pub const MAX_AREAS: usize = 20;
pub const MAX_CORNERS: usize = 200;
/// More roads than that are a country and not a place to go round.
const MAX_ROADS: usize = 200_000;
/// Booths gone round one after another before giving up.
pub const MAX_BOOTHS: usize = 24;

/// Sorted.
#[derive(Debug, Default)]
pub struct Shut {
    segments: Vec<u32>,
    /// At their ends.
    pub junctions: Vec<u32>,
}

/// Nothing is shut.
pub static OPEN: Shut = Shut {
    segments: Vec::new(),
    junctions: Vec::new(),
};

impl Shut {
    pub fn has(&self, segment: u32) -> bool {
        self.segments.binary_search(&segment).is_ok()
    }
}

type Point = [f64; 2];

fn inside(ring: &[Point], p: Point) -> bool {
    let mut odd = false;
    let mut b = ring[ring.len() - 1];
    for a in ring.iter().copied() {
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
        b = a;
    }
    odd
}

fn cross([a, b]: [Point; 2], [c, d]: [Point; 2]) -> bool {
    let side = |a: Point, b: Point, p: Point| {
        (b[0] - a[0]) * (p[1] - a[1]) > (b[1] - a[1]) * (p[0] - a[0])
    };
    side(a, b, c) != side(a, b, d) && side(c, d, a) != side(c, d, b)
}

fn box_of(points: &[Point]) -> [f64; 4] {
    let all = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    points.iter().fold(all, |b, p| {
        [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ]
    })
}

fn apart(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] > b[2] || b[0] > a[2] || a[1] > b[3] || b[1] > a[3]
}

/// Does a road come into an area?
fn enters(line: &[Point], ring: &[Point]) -> bool {
    line.iter().any(|p| inside(ring, *p))
        || line.windows(2).any(|w| {
            let last = [ring[ring.len() - 1], ring[0]];
            let edges = ring.windows(2).map(|e| [e[0], e[1]]);
            edges.chain([last]).any(|e| cross([w[0], w[1]], e))
        })
}

/// What is asked must be areas, and not many.
pub fn check(areas: &[Vec<Point>]) -> Result<(), RouteError> {
    let real = |p: &Point| p[0].abs() <= 180.0 && p[1].abs() <= 90.0;
    let good = |a: &Vec<Point>| (3..=MAX_CORNERS).contains(&a.len()) && a.iter().all(real);
    if areas.len() > MAX_AREAS || !areas.iter().all(good) {
        return Err(RouteError::BadArea);
    }
    Ok(())
}

impl Router {
    /// Finds the roads in these areas and at these booths.
    pub(crate) fn shut(&self, areas: &[Vec<Point>], booths: &[Point]) -> Result<Shut, RouteError> {
        check(areas)?;
        let mut out = Shut::default();
        if areas.is_empty() && booths.is_empty() {
            return Ok(out);
        }
        if !self.joins() {
            // The files of the first versions have no cells to look into.
            return Err(RouteError::BadArea);
        }
        let boxes: Vec<[f64; 4]> = areas.iter().map(|a| box_of(a)).collect();
        let hair = 2e-7;
        let spots: Vec<[f64; 4]> = booths
            .iter()
            .map(|p| [p[0] - hair, p[1] - hair, p[0] + hair, p[1] + hair])
            .collect();
        let look = |b: &BBox| {
            let own = [
                b.min.lon_deg(),
                b.min.lat_deg(),
                b.max.lon_deg(),
                b.max.lat_deg(),
            ];
            boxes.iter().chain(&spots).any(|o| !apart(o, &own))
        };
        self.roads_in(look, |road| {
            if out.segments.len() > MAX_ROADS {
                return;
            }
            let deg = |c: &Coord| [c.lon_deg(), c.lat_deg()];
            let line: Vec<Point> = road.line.iter().map(deg).collect();
            let own = box_of(&line);
            let ends = [line[0], line[line.len() - 1]];
            let booth = |s: &[f64; 4]| ends.iter().any(|e| !apart(s, &box_of(&[*e])));
            let area = areas.iter().zip(&boxes);
            if spots.iter().any(booth)
                || area
                    .into_iter()
                    .any(|(a, b)| !apart(b, &own) && enters(&line, a))
            {
                out.segments.push(road.segment);
                out.junctions.extend(road.ends);
            }
        })?;
        if out.segments.len() > MAX_ROADS {
            return Err(RouteError::BadArea);
        }
        for l in [&mut out.segments, &mut out.junctions] {
            l.sort_unstable();
            l.dedup();
        }
        Ok(out)
    }
}

/// Toll booths passed on a way: those at its very ends are not paid at.
pub(crate) fn booths(
    view: &crate::format::View,
    profile: usize,
    pieces: &[Piece],
) -> Result<Vec<Point>, Damaged> {
    let mut out = Vec::new();
    if !cost::motor(profile) || pieces.is_empty() {
        return Ok(out);
    }
    for p in &pieces[..pieces.len() - 1] {
        let n = view.ends(p.segment)?.1;
        if view.flags(n)? & node::TOLL != 0 {
            let c = view.node(n)?;
            let c = [c.lon_deg(), c.lat_deg()];
            if out.last() != Some(&c) {
                out.push(c);
            }
        }
    }
    Ok(out)
}

/// Goes round the booths that a way meets, one after another. When that is
/// not possible the way with the fewest found so far is given, and it tells
/// of its booths itself.
pub fn free<T, E>(
    r: &RouteRequest,
    mut find: impl FnMut(&RouteRequest) -> Result<T, E>,
    routes: impl Fn(&mut T) -> &mut [Route],
) -> Result<T, E> {
    let mut found = find(r)?;
    if !r.avoid.contains(&Avoid::Toll) {
        return Ok(found);
    }
    let count = |t: &mut T| routes(t).first().map_or(0, |r| r.tolls.len());
    let mut ask = r.clone();
    ask.alternatives = 0;
    let mut now = None;
    loop {
        let seen = now.as_mut().unwrap_or(&mut found);
        let fresh = routes(seen).first().map_or(Vec::new(), |r| r.tolls.clone());
        if fresh.is_empty() || ask.booths.len() + fresh.len() > MAX_BOOTHS {
            break;
        }
        ask.booths.extend(fresh);
        match find(&ask) {
            Ok(next) => now = Some(next),
            // There is no way round.
            Err(_) => break,
        }
    }
    Ok(match now {
        Some(mut n) => {
            if count(&mut n) < count(&mut found) {
                n
            } else {
                found
            }
        }
        None => found,
    })
}
