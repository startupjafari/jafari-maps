//! Where roads pass the borders of countries and their regions.
//!
//! The roads of a country are cut out of the world with whole ways, so a road
//! over a border is in the files of both sides. The two points of the way
//! next to the border become junctions in both graphs: whoever joins the
//! graphs finds the same stretch of road by the numbers these points have in
//! OpenStreetMap.

use crate::Profile;
use crate::format::{Damaged, tag};
use crate::route::{RouteError, Router};
use geocore::Coord;
use geosource::pbf::{Member, MemberKind, Tags};
use std::collections::{HashMap, HashSet};

/// Countries and their largest parts, by which large countries are cut into
/// files.
const LEVELS: [&str; 2] = ["2", "4"];
/// Side of a square of the index, 0.05°.
const SQUARE: i32 = 500_000;

fn is_border(t: Tags) -> bool {
    t.get("boundary") == Some("administrative")
        && t.get("admin_level").is_some_and(|l| LEVELS.contains(&l))
}

/// Border lines while the source is read: first relations, then ways, then
/// points.
#[derive(Default)]
pub struct Lines {
    ways: HashSet<i64>,
    lines: Vec<Vec<i64>>,
    places: Vec<(i64, Option<Coord>)>,
}

impl Lines {
    pub fn relation(&mut self, t: Tags, members: &[Member]) {
        if is_border(t) {
            let ways = members.iter().filter(|m| m.kind == MemberKind::Way);
            self.ways.extend(ways.map(|m| m.id));
        }
    }

    pub fn way(&mut self, id: i64, t: Tags, line: &[i64]) {
        if self.ways.contains(&id) || is_border(t) {
            self.lines.push(line.to_vec());
        }
    }

    /// All ways are known.
    pub fn sort(&mut self) {
        let mut ids: Vec<i64> = self.lines.concat();
        ids.sort_unstable();
        ids.dedup();
        self.places = ids.into_iter().map(|id| (id, None)).collect();
    }

    pub fn node(&mut self, id: i64, at: Coord) {
        if let Ok(i) = self.places.binary_search_by_key(&id, |p| p.0) {
            self.places[i].1 = Some(at);
        }
    }

    pub fn index(self) -> Index {
        let mut out = Index::default();
        let place = |id: &i64| {
            let i = self.places.binary_search_by_key(id, |p| p.0).ok()?;
            self.places[i].1
        };
        for line in &self.lines {
            for w in line.windows(2) {
                let (Some(a), Some(b)) = (place(&w[0]), place(&w[1])) else {
                    continue; // Outside of the extract.
                };
                out.ends.extend([[a.lon, a.lat], [b.lon, b.lat]]);
                for s in squares(a, b) {
                    out.squares.entry(s).or_default().push([a, b]);
                }
            }
        }
        out
    }
}

fn squares(a: Coord, b: Coord) -> impl Iterator<Item = (i32, i32)> {
    let range = |a: i32, b: i32| a.min(b).div_euclid(SQUARE)..=a.max(b).div_euclid(SQUARE);
    let ys = range(a.lat, b.lat);
    range(a.lon, b.lon).flat_map(move |x| ys.clone().map(move |y| (x, y)))
}

#[derive(Default)]
pub struct Index {
    ends: HashSet<[i32; 2]>,
    squares: HashMap<(i32, i32), Vec<[Coord; 2]>>,
}

impl Index {
    /// Does a stretch of road between two points pass a border? A road drawn
    /// along it does not.
    pub fn crossed(&self, a: Coord, b: Coord) -> bool {
        let on = [a, b].map(|c| self.ends.contains(&[c.lon, c.lat]));
        if on[0] || on[1] {
            return on[0] != on[1];
        }
        let left = |a: Coord, b: Coord, p: Coord| {
            let d = |a: i32, b: i32| i128::from(b) - i128::from(a);
            d(a.lon, b.lon) * d(a.lat, p.lat) - d(a.lat, b.lat) * d(a.lon, p.lon) >= 0
        };
        squares(a, b)
            .filter_map(|s| self.squares.get(&s))
            .flatten()
            .any(|&[p, q]| left(p, q, a) != left(p, q, b) && left(a, b, p) != left(a, b, q))
    }
}

/// A stretch of road that passes a border.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gate {
    /// Its two ends in OpenStreetMap: the same in the graphs of both sides.
    pub nodes: [i64; 2],
    /// `[longitude, latitude]` of the ends. The road between is straight.
    pub positions: [[f64; 2]; 2],
    /// By profile: open from the first end to the second and back.
    pub open: [[bool; 2]; 4],
    /// From 0, a motorway, to 15, a ferry.
    pub class: u8,
    /// Its number in this file.
    pub segment: u32,
}

impl Gate {
    pub fn is_open(&self, p: Profile, back: bool) -> bool {
        self.open[p as usize][usize::from(back)]
    }
}

impl Router {
    /// Roads that pass the borders of countries and their regions, by the
    /// numbers of the ends. Files written before 1.0.0 do not tell: empty.
    pub fn gates(&self) -> Result<Vec<Gate>, RouteError> {
        let file = self.file();
        if !file.has(tag::GATES) {
            return Ok(Vec::new());
        }
        let segments: &[u32] = file.array(tag::GATES)?;
        let nodes: &[[i64; 2]] = file.array(tag::GATE_NODES)?;
        if segments.len() != nodes.len() {
            return Err(Damaged.into());
        }
        let view = self.view()?;
        let mut out = Vec::with_capacity(nodes.len());
        for (&segment, &nodes) in segments.iter().zip(nodes) {
            let s = view.seg(segment.checked_mul(2).ok_or(Damaged)?)?;
            let at = |n: u32| view.node(n).map(|c| [c.lon_deg(), c.lat_deg()]);
            out.push(Gate {
                nodes,
                positions: [at(s.from)?, at(s.to)?],
                open: std::array::from_fn(|p| [0, 1].map(|d| s.speed[p * 2 + d] > 0)),
                class: s.class,
                segment,
            });
        }
        out.sort_unstable_by_key(|g| g.nodes);
        Ok(out)
    }
}
