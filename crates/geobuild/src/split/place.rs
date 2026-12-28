//! Which regions a point lies in, for billions of points.
//!
//! Most cells of a grid of 0.1° lie in the same regions as a whole. In the
//! others the point is compared with the few edges that cross its row.

use geocore::{Coord, Polygon};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

/// Sets of regions by number. A planet has a few thousand of them, however
/// many objects it has. Set 0 is empty.
pub struct Sets(RwLock<Inner>);

struct Inner {
    list: Vec<Arc<[u16]>>,
    numbers: HashMap<Arc<[u16]>, u32>,
}

impl Sets {
    /// `known` in the order of their numbers, as [`Sets::all`] gives them.
    pub fn new(known: &[Vec<u16>]) -> Self {
        let sets = Self(RwLock::new(Inner {
            list: Vec::new(),
            numbers: HashMap::new(),
        }));
        sets.number(&[]);
        for s in known {
            sets.number(s);
        }
        sets
    }

    pub fn all(&self) -> Vec<Vec<u16>> {
        let inner = self.0.read().expect("no panics");
        inner.list.iter().map(|s| s.to_vec()).collect()
    }

    /// `regions` in ascending order.
    pub fn number(&self, regions: &[u16]) -> u32 {
        if let Some(n) = self.0.read().expect("no panics").numbers.get(regions) {
            return *n;
        }
        let mut inner = self.0.write().expect("no panics");
        if let Some(n) = inner.numbers.get(regions) {
            return *n;
        }
        let (n, set): (_, Arc<[u16]>) = (inner.list.len() as u32, regions.into());
        inner.list.push(set.clone());
        inner.numbers.insert(set, n);
        n
    }

    pub fn regions(&self, set: u32) -> Arc<[u16]> {
        self.0.read().expect("no panics").list[set as usize].clone()
    }

    pub fn union(&self, a: u32, b: u32) -> u32 {
        if a == b || b == 0 {
            return a;
        }
        if a == 0 {
            return b;
        }
        let mut all: Vec<u16> = [&self.regions(a)[..], &self.regions(b)[..]].concat();
        all.sort_unstable();
        all.dedup();
        self.number(&all)
    }
}

const CELL: i64 = 1_000_000;
const COLUMNS: usize = 3600;
const ROWS: usize = 1800;
const MIXED: u32 = 1 << 31;

type Edge = [i64; 4];

struct Outline {
    first_row: usize,
    /// Edges that touch each row.
    rows: Vec<Vec<Edge>>,
}

impl Outline {
    /// Crossings of the parallel of a point to the west of it.
    fn contains(&self, x: i64, y: i64, row: usize) -> bool {
        let edges = row
            .checked_sub(self.first_row)
            .and_then(|r| self.rows.get(r));
        let west = |e: &&Edge| {
            let [ax, ay, bx, by] = **e;
            if (ay <= y) == (by <= y) {
                return false;
            }
            // x > ax + (y - ay) * (bx - ax) / (by - ay)
            let side =
                i128::from(x - ax) * i128::from(by - ay) - i128::from(y - ay) * i128::from(bx - ax);
            (side > 0) == (by > ay) && side != 0
        };
        edges.is_some_and(|l| l.iter().filter(west).count() % 2 == 1)
    }
}

struct Mixed {
    inside: Vec<u16>,
    /// Regions whose outline crosses the cell.
    ask: Vec<u16>,
}

pub struct Places {
    cells: Vec<u32>,
    mixed: Vec<Mixed>,
    outlines: Vec<Outline>,
    /// Regions that have only what no other region has.
    last: Vec<bool>,
}

fn cell(c: Coord) -> (usize, usize) {
    let x = (i64::from(c.lon) + 1_800_000_000) / CELL;
    let y = (i64::from(c.lat) + 900_000_000) / CELL;
    (
        x.clamp(0, COLUMNS as i64 - 1) as usize,
        y.clamp(0, ROWS as i64 - 1) as usize,
    )
}

impl Places {
    /// `last[i]`: region i has only what no other one has.
    pub fn new(regions: &[&[Polygon]], last: Vec<bool>, sets: &Sets) -> Self {
        let mut crossed: HashMap<usize, Vec<u16>> = HashMap::new();
        let mut within: HashMap<usize, Vec<u16>> = HashMap::new();
        let mut outlines = Vec::new();
        for (n, polys) in regions.iter().enumerate() {
            let n = n as u16;
            let edges: Vec<Edge> = polys
                .iter()
                .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
                .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
                .map(|(a, b)| [a.lon, a.lat, b.lon, b.lat].map(i64::from))
                .collect();
            let row = |y: i64| ((y + 900_000_000) / CELL).clamp(0, ROWS as i64 - 1) as usize;
            let first_row = edges.iter().map(|e| row(e[1])).min().unwrap_or(0);
            let end = edges.iter().map(|e| row(e[1]) + 1).max().unwrap_or(0);
            let mut o = Outline {
                first_row,
                rows: vec![Vec::new(); end.saturating_sub(first_row)],
            };
            let mut here = HashSet::new();
            for e in &edges {
                let [ax, ay, bx, by] = *e;
                for r in row(ay.min(by))..=row(ay.max(by)) {
                    o.rows[r - first_row].push(*e);
                    // Columns of the part in this row, one more on each side.
                    let edge = |y: i64| {
                        let y = y.clamp(ay.min(by), ay.max(by));
                        if ay == by {
                            return ax;
                        }
                        ax + ((bx - ax) as f64 * ((y - ay) as f64 / (by - ay) as f64)) as i64
                    };
                    let low = r as i64 * CELL - 900_000_000;
                    let mut x = [edge(low), edge(low + CELL)];
                    if ay == by {
                        x = [ax, bx];
                    }
                    let col = |x: i64| (x + 1_800_000_000).div_euclid(CELL);
                    let from = (col(x[0].min(x[1])) - 1).max(0) as usize;
                    let to = (col(x[0].max(x[1])) + 1).min(COLUMNS as i64 - 1) as usize;
                    here.extend((from..=to).map(|c| r * COLUMNS + c));
                }
            }
            for (k, _) in o.rows.iter().enumerate() {
                let r = first_row + k;
                let y = r as i64 * CELL - 900_000_000 + CELL / 2;
                // Outside of a run of cells without the outline nothing
                // changes, but asking each cell is quick enough too.
                let mut inside = None;
                for c in 0..COLUMNS {
                    let at = r * COLUMNS + c;
                    if here.contains(&at) {
                        inside = None;
                        continue;
                    }
                    let x = c as i64 * CELL - 1_800_000_000 + CELL / 2;
                    if *inside.get_or_insert_with(|| o.contains(x, y, r)) {
                        within.entry(at).or_default().push(n);
                    }
                }
            }
            for at in here {
                crossed.entry(at).or_default().push(n);
            }
            outlines.push(o);
        }
        let mut out = Self {
            cells: vec![0; COLUMNS * ROWS],
            mixed: Vec::new(),
            outlines,
            last,
        };
        for (at, ask) in crossed {
            out.cells[at] = MIXED | out.mixed.len() as u32;
            let inside = within.remove(&at).unwrap_or_default();
            out.mixed.push(Mixed { inside, ask });
        }
        for (at, mut inside) in within {
            out.settle(&mut inside);
            out.cells[at] = sets.number(&inside);
        }
        out
    }

    fn settle(&self, regions: &mut Vec<u16>) {
        regions.sort_unstable();
        if regions.len() > 1 && regions.iter().any(|r| self.last[usize::from(*r)]) {
            regions.retain(|r| !self.last[usize::from(*r)]);
        }
    }

    /// Number of the set of regions with this point.
    pub fn at(&self, c: Coord, sets: &Sets, buf: &mut Vec<u16>) -> u32 {
        let (col, row) = cell(c);
        let v = self.cells[row * COLUMNS + col];
        if v & MIXED == 0 {
            return v;
        }
        let m = &self.mixed[(v & !MIXED) as usize];
        buf.clear();
        buf.extend(&m.inside);
        let (x, y) = (i64::from(c.lon), i64::from(c.lat));
        buf.extend(
            m.ask
                .iter()
                .filter(|r| self.outlines[usize::from(**r)].contains(x, y, row)),
        );
        self.settle(buf);
        sets.number(buf)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rings;

    #[test]
    fn the_grid_says_what_the_outlines_say() {
        let ring = |l: &[(f64, f64)]| -> Vec<Coord> {
            l.iter().map(|p| Coord::from_degrees(p.0, p.1)).collect()
        };
        // Slanted, with a hole, next to the end of the world, very small.
        let regions = [
            vec![Polygon {
                outer: ring(&[(10.0, 10.0), (14.03, 11.17), (12.5, 15.01), (9.7, 13.0)]),
                holes: vec![ring(&[(11.0, 12.0), (12.0, 12.0), (11.5, 13.0)])],
            }],
            vec![Polygon {
                outer: ring(&[(11.9, 9.0), (16.0, 9.0), (16.0, 14.0), (11.9, 14.0)]),
                holes: vec![],
            }],
            vec![Polygon {
                outer: ring(&[(178.0, -5.0), (180.0, -5.0), (180.0, 90.0), (178.5, 90.0)]),
                holes: vec![],
            }],
            vec![Polygon {
                outer: ring(&[(12.31, 12.32), (12.33, 12.32), (12.32, 12.34)]),
                holes: vec![],
            }],
        ];
        let refs: Vec<&[Polygon]> = regions.iter().map(|r| &r[..]).collect();
        let sets = Sets::new(&[]);
        let places = Places::new(&refs, vec![false; 4], &sets);
        let shy = Places::new(&refs, vec![false, true, false, false], &sets);
        let (mut buf, mut n) = (Vec::new(), 1u64);
        let mut seen = HashSet::new();
        for i in 0..200_000 {
            n = n.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(99);
            let r = |k: u32| (n >> k) % 1_000_000;
            let (dx, dy) = (r(20) as f64 / 1e6, r(40) as f64 / 1e6);
            let c = match i % 3 {
                0 => Coord::from_degrees(9.0 + 8.0 * dx, 8.0 + 8.0 * dy),
                1 => Coord::from_degrees(177.0 + 3.0 * dx, -10.0 + 100.0 * dy),
                _ => Coord::from_degrees(12.3 + 0.04 * dx, 12.31 + 0.04 * dy),
            };
            let mut want: Vec<u16> = (0..4u16)
                .filter(|r| rings_contain(&regions[usize::from(*r)], c))
                .collect();
            assert_eq!(*sets.regions(places.at(c, &sets, &mut buf)), want, "{c:?}");
            seen.insert(want.clone());
            if want.len() > 1 {
                want.retain(|r| *r != 1);
            }
            assert_eq!(*sets.regions(shy.at(c, &sets, &mut buf)), want);
        }
        assert!(seen.len() >= 6, "{seen:?}");
        // The numbers are the same after a restart.
        let again = Sets::new(&sets.all());
        assert_eq!(again.all(), sets.all());
    }

    fn rings_contain(p: &[Polygon], c: Coord) -> bool {
        p.iter().any(|p| rings::contains(p, c))
    }
}
