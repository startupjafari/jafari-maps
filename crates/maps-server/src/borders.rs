//! Borders of administrative units for a map of values: from the relations of
//! the feature file, with fewer points, and their areas.
//!
//! Neighbours share the line between them, so it is simplified once: a line is
//! cut into arcs where more than two units meet, and every arc gets the same
//! points for both sides. Simplified one by one, they would have gaps.

use crate::catalog::marks::simplify;
use crate::features::FeatureIndex;
use geocore::geodesy::ring_area;
use geocore::{Coord, FeatureId, Geometry, Polygon, SourceKind};
use geoformat::features::FeatureFile;
use std::collections::{HashMap, HashSet};

/// Of the simplified line, in metres.
const TOLERANCE: f64 = 200.0;
/// 1e-7 of a degree in a metre from north to south.
const UNITS: f64 = 90.0;

pub struct Border {
    /// The relation.
    pub id: u64,
    /// Square metres, before anything was simplified.
    pub area: f64,
    pub shape: Vec<Polygon>,
}

pub fn read(
    file: &FeatureFile,
    index: &FeatureIndex,
    relations: impl Iterator<Item = u64>,
) -> geoformat::Result<Vec<Border>> {
    let mut all = Vec::new();
    for id in relations {
        let found = index.find(file, FeatureId::new(SourceKind::Relation, id))?;
        let shape = found.into_iter().find_map(|f| match f.geometry {
            Geometry::Polygons(p) => Some(p),
            _ => None,
        });
        if let Some(shape) = shape {
            let area = shape
                .iter()
                .map(|p| ring_area(&p.outer) - p.holes.iter().map(|h| ring_area(h)).sum::<f64>())
                .sum();
            all.push(Border { id, area, shape });
        }
    }
    thin(&mut all, TOLERANCE);
    Ok(all)
}

type Key = (i32, i32);

fn key(c: Coord) -> Key {
    (c.lon, c.lat)
}

/// Open and without repeated points.
fn clean(ring: &mut Vec<Coord>) {
    ring.dedup();
    while ring.len() > 1 && ring.first() == ring.last() {
        ring.pop();
    }
}

fn rings(all: &mut [Border]) -> impl Iterator<Item = &mut Vec<Coord>> {
    let polygons = all.iter_mut().flat_map(|b| &mut b.shape);
    polygons.flat_map(|p| std::iter::once(&mut p.outer).chain(&mut p.holes))
}

/// Islands and holes smaller than five times `metres` across are not drawn.
pub fn thin(all: &mut [Border], metres: f64) {
    let small = (5.0 * metres).powi(2);
    rings(all).for_each(clean);
    // Points where lines meet: they have more than two neighbours.
    let mut near: HashMap<Key, [Option<Key>; 2]> = HashMap::new();
    let mut ends: HashSet<Key> = HashSet::new();
    for ring in rings(all) {
        for (i, c) in ring.iter().enumerate() {
            let before = ring[(i + ring.len() - 1) % ring.len()];
            let after = ring[(i + 1) % ring.len()];
            let own = near.entry(key(*c)).or_default();
            for n in [key(before), key(after)] {
                if own.contains(&Some(n)) {
                    continue;
                }
                match own.iter_mut().find(|o| o.is_none()) {
                    Some(free) => *free = Some(n),
                    None => {
                        ends.insert(key(*c));
                    }
                }
            }
        }
    }
    drop(near);
    for ring in rings(all) {
        *ring = thin_ring(ring, &ends, metres);
    }
    for b in all {
        b.shape.retain_mut(|p| {
            p.holes.retain(|h| h.len() > 2 && ring_area(h) > small);
            p.outer.len() > 2 && ring_area(&p.outer) > small
        });
    }
}

fn thin_ring(ring: &[Coord], ends: &HashSet<Key>, metres: f64) -> Vec<Coord> {
    if ring.len() < 4 {
        return ring.to_vec();
    }
    // A line nobody else touches is cut in two places every reader finds.
    let mut cuts: Vec<usize> = (0..ring.len())
        .filter(|i| ends.contains(&key(ring[*i])))
        .collect();
    if cuts.len() < 2 {
        let lowest = (0..ring.len()).min_by_key(|i| key(ring[*i]));
        let first = cuts.first().copied().or(lowest).unwrap_or(0);
        let far = |i: &usize| {
            let (a, b) = (ring[first], ring[*i]);
            let (x, y) = (
                i64::from(a.lon) - i64::from(b.lon),
                i64::from(a.lat) - i64::from(b.lat),
            );
            (x * x + y * y, key(b))
        };
        let second = (0..ring.len()).max_by_key(far).unwrap_or(0);
        cuts = vec![first.min(second), first.max(second)];
        cuts.dedup();
    }
    let mut out = Vec::new();
    for (n, &a) in cuts.iter().enumerate() {
        let b = cuts[(n + 1) % cuts.len()];
        let len = (b + ring.len() - a - 1) % ring.len() + 1;
        let mut arc: Vec<Coord> = (0..=len).map(|i| ring[(a + i) % ring.len()]).collect();
        // The neighbour goes along it the other way.
        let turned = arc
            .iter()
            .map(|c| key(*c))
            .gt(arc.iter().rev().map(|c| key(*c)));
        if turned {
            arc.reverse();
        }
        let mut line = arc_thin(&arc, metres);
        if turned {
            line.reverse();
        }
        line.pop();
        out.extend(line);
    }
    out
}

/// Both ends stay.
fn arc_thin(arc: &[Coord], metres: f64) -> Vec<Coord> {
    let (first, last) = (arc[0], arc[arc.len() - 1]);
    let stretch = 1.0 / first.lat_deg().to_radians().cos().max(0.1);
    let mut line = simplify(arc, metres * UNITS, stretch);
    if line.last() != Some(&last) || line.len() < 2 {
        line.push(last);
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A crooked line between two points.
    fn crooked(a: (f64, f64), b: (f64, f64), n: usize) -> Vec<Coord> {
        (0..=n)
            .map(|i| {
                let t = i as f64 / n as f64;
                let off = if i == 0 || i == n {
                    0.0
                } else {
                    (i as f64 * 0.1).sin() * 0.02
                };
                Coord::from_degrees(a.0 + (b.0 - a.0) * t + off, a.1 + (b.1 - a.1) * t + off)
            })
            .collect()
    }

    fn unit(id: u64, sides: &[&[Coord]]) -> Border {
        let outer = sides
            .iter()
            .flat_map(|s| s[..s.len() - 1].to_vec())
            .collect();
        Border {
            id,
            area: 0.0,
            shape: vec![Polygon {
                outer,
                holes: vec![],
            }],
        }
    }

    #[test]
    fn neighbours_stay_together() {
        let (a, b, c, d) = ((70.0, 48.0), (72.0, 48.0), (72.0, 50.0), (70.0, 50.0));
        let (m, n) = ((71.0, 48.0), (71.0, 50.0));
        let line = |a, b| crooked(a, b, 400);
        let (am, mb, bc, cn, nd, da, mn) = (
            line(a, m),
            line(m, b),
            line(b, c),
            line(c, n),
            line(n, d),
            line(d, a),
            line(m, n),
        );
        let mut nm = mn.clone();
        nm.reverse();
        let whole: Vec<&[Coord]> = vec![&am, &mb, &bc, &cn, &nd, &da];
        let mut all = vec![
            unit(1, &[&am, &mn, &nd, &da]),
            // The same line the other way, and the ring begins elsewhere.
            unit(2, &[&bc, &cn, &nm, &mb]),
            unit(3, &whole),
        ];
        thin(&mut all, TOLERANCE);
        let points =
            |i: usize| -> HashSet<Key> { all[i].shape[0].outer.iter().map(|c| key(*c)).collect() };
        let (left, right, both) = (points(0), points(1), points(2));
        assert!(left.len() > 10 && left.len() < 1000, "{}", left.len());
        // The points between are those of both sides.
        let shared: HashSet<_> = mn.iter().map(|c| key(*c)).collect();
        let of = |p: &HashSet<Key>| p.intersection(&shared).copied().collect::<HashSet<_>>();
        assert_eq!(of(&left), of(&right));
        assert!(of(&left).len() > 5);
        // The outline of all is made of the outlines of the parts.
        let parts: HashSet<Key> = left.union(&right).copied().collect();
        assert!(both.is_subset(&parts));
    }

    #[test]
    fn small_and_odd_rings() {
        let dot = vec![Coord::from_degrees(70.0, 48.0); 5];
        let tiny: Vec<Coord> = [
            (70.0, 48.0),
            (70.001, 48.0),
            (70.001, 48.001),
            (70.0, 48.001),
        ]
        .map(|(x, y)| Coord::from_degrees(x, y))
        .to_vec();
        let mut lake = Vec::new();
        for i in 0..500 {
            let t = f64::from(i) / 500.0 * std::f64::consts::TAU;
            lake.push(Coord::from_degrees(
                71.0 + t.cos() * 0.3,
                49.0 + t.sin() * 0.3,
            ));
        }
        let mut turned = lake.clone();
        turned.rotate_left(123);
        turned.reverse();
        let polygon = |outer| Polygon {
            outer,
            holes: vec![],
        };
        let mut all = vec![
            Border {
                id: 1,
                area: 0.0,
                shape: vec![polygon(dot), polygon(tiny), polygon(vec![])],
            },
            Border {
                id: 2,
                area: 0.0,
                shape: vec![polygon(lake)],
            },
            // The hole a city makes in its region.
            Border {
                id: 3,
                area: 0.0,
                shape: vec![polygon(turned)],
            },
        ];
        thin(&mut all, TOLERANCE);
        assert!(all[0].shape.is_empty());
        let set = |b: &Border| {
            b.shape[0]
                .outer
                .iter()
                .map(|c| key(*c))
                .collect::<HashSet<_>>()
        };
        assert!((8..200).contains(&set(&all[1]).len()));
        assert_eq!(set(&all[1]), set(&all[2]));
    }
}
