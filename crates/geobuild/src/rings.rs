//! Rings and polygons from ways, and exact predicates on them.

use geocore::{BBox, Coord, Polygon};
use std::collections::HashMap;

/// Twice the signed area in squared units; positive when counter-clockwise.
pub fn area2(ring: &[Coord]) -> i128 {
    let mut sum = 0i128;
    let mut a = match ring.last() {
        Some(p) => *p,
        None => return 0,
    };
    for &b in ring {
        // Each product fits i64: both factors are below 2^32 / 2.
        sum += i128::from(i64::from(a.lon) * i64::from(b.lat))
            - i128::from(i64::from(b.lon) * i64::from(a.lat));
        a = b;
    }
    sum
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Inside,
    Outside,
    Edge,
}

/// Exact point-in-ring test (even-odd).
pub fn locate(p: Coord, ring: &[Coord]) -> Side {
    let mut inside = false;
    let Some(mut a) = ring.last().copied() else {
        return Side::Outside;
    };
    for &b in ring {
        let (lo, hi) = if a.lat <= b.lat { (a, b) } else { (b, a) };
        if p.lat >= lo.lat && p.lat <= hi.lat {
            if lo.lat == hi.lat {
                if p.lon >= lo.lon.min(hi.lon) && p.lon <= lo.lon.max(hi.lon) {
                    return Side::Edge;
                }
            } else {
                let d = |x: i32, y: i32| i128::from(i64::from(x) - i64::from(y));
                // > 0 when p is to the left of the upward edge.
                let c = d(hi.lon, lo.lon) * d(p.lat, lo.lat) - d(p.lon, lo.lon) * d(hi.lat, lo.lat);
                if c == 0 {
                    return Side::Edge;
                }
                if c > 0 && p.lat < hi.lat {
                    inside = !inside;
                }
            }
        }
        a = b;
    }
    if inside { Side::Inside } else { Side::Outside }
}

pub fn contains(poly: &Polygon, p: Coord) -> bool {
    locate(p, &poly.outer) == Side::Inside
        && poly.holes.iter().all(|h| locate(p, h) == Side::Outside)
}

/// Splits a closed walk at repeated points into simple loops. Spikes and
/// repeated points disappear.
pub fn simple_loops(walk: &[Coord], out: &mut Vec<Vec<Coord>>) {
    let mut at: HashMap<Coord, usize> = HashMap::with_capacity(walk.len());
    let mut path: Vec<Coord> = Vec::with_capacity(walk.len());
    for &p in walk.iter().chain(walk.first()) {
        if let Some(&i) = at.get(&p) {
            if path.len() - i >= 3 {
                out.push(path[i..].to_vec());
            }
            path.drain(i + 1..).for_each(|q| {
                at.remove(&q);
            });
        } else {
            at.insert(p, path.len());
            path.push(p);
        }
    }
}

/// Joins ways into closed loops. Returns the loops and the number of ways
/// left over because their chains do not close.
pub fn join(ways: &[Vec<Coord>]) -> (Vec<Vec<Coord>>, usize) {
    let mut loops = Vec::new();
    let mut ends: HashMap<Coord, Vec<usize>> = HashMap::new();
    let mut used = vec![false; ways.len()];
    for (i, w) in ways.iter().enumerate() {
        let (Some(a), Some(b)) = (w.first(), w.last()) else {
            used[i] = true;
            continue;
        };
        if a == b {
            used[i] = true;
            simple_loops(&w[..w.len() - 1], &mut loops);
        } else {
            ends.entry(*a).or_default().push(i);
            ends.entry(*b).or_default().push(i);
        }
    }
    let mut left = 0;
    for start in 0..ways.len() {
        if used[start] {
            continue;
        }
        // A walk along unused ways. When it meets itself, the loop is cut
        // off; at a dead end the last way is dropped.
        used[start] = true;
        let mut path = vec![(start, false)];
        let mut joints = HashMap::from([(ways[start][0], 0usize)]);
        let from = |&(i, rev): &(usize, bool)| {
            let w = &ways[i];
            if rev { w[w.len() - 1] } else { w[0] }
        };
        let to = |&(i, rev): &(usize, bool)| {
            let w = &ways[i];
            if rev { w[0] } else { w[w.len() - 1] }
        };
        while let Some(last) = path.last() {
            let end = to(last);
            if let Some(&k) = joints.get(&end) {
                let mut walk = Vec::new();
                for step in path.drain(k..) {
                    joints.remove(&from(&step));
                    let (i, rev) = step;
                    let w = &ways[i];
                    let n = w.len() - 1;
                    if rev {
                        walk.extend(w[1..].iter().rev());
                    } else {
                        walk.extend_from_slice(&w[..n]);
                    }
                }
                simple_loops(&walk, &mut loops);
                continue;
            }
            match ends[&end].iter().copied().find(|&i| !used[i]) {
                Some(i) => {
                    used[i] = true;
                    joints.insert(end, path.len());
                    path.push((i, ways[i][0] != end));
                }
                None => {
                    left += 1;
                    joints.remove(&from(last));
                    path.pop();
                }
            }
        }
    }
    (loops, left)
}

/// The 180th meridian…
pub const EDGE: i32 = 1_800_000_000;
/// …and how far from it a point on it may be.
pub const NEAR_EDGE: i32 = 5;

/// What closes borders at the 180th meridian. An area that goes over it is cut
/// there in the source, and the cut itself may be missing: nobody has it inside
/// of an outline. Dangling ends on one side of it belong together in pairs.
pub fn seams(ways: &[Vec<Coord>]) -> Vec<Vec<Coord>> {
    let mut ends: Vec<Coord> = ways
        .iter()
        .filter(|w| w.first() != w.last())
        .flat_map(|w| [w.first(), w.last()])
        .flatten()
        .copied()
        .filter(|c| c.lon.abs() >= EDGE - NEAR_EDGE)
        .collect();
    ends.sort_unstable_by_key(|c| (c.lon > 0, c.lat, c.lon));
    let mut open: Vec<Coord> = Vec::new();
    for c in ends {
        // Two ways that meet need nothing.
        if open.last() == Some(&c) {
            open.pop();
        } else {
            open.push(c);
        }
    }
    let mut out = Vec::new();
    for side in open.chunk_by(|a, b| (a.lon > 0) == (b.lon > 0)) {
        if side.len() % 2 == 0 {
            out.extend(side.as_chunks::<2>().0.iter().map(|p| p.to_vec()));
        }
    }
    out
}

/// Is ring `a` inside ring `b`? Rings may touch but not cross.
fn ring_inside(a: &[Coord], b: &[Coord]) -> bool {
    for &p in a {
        match locate(p, b) {
            Side::Inside => return true,
            Side::Outside => return false,
            Side::Edge => {}
        }
    }
    // Every vertex of `a` lies on `b`: look at a point inside `a`.
    interior_point(a, &[]).is_some_and(|p| locate(p, b) == Side::Inside)
}

/// Builds polygons from loops by nesting: outer, hole, island in the hole…
/// Outer rings come out counter-clockwise, holes clockwise.
pub fn nest(mut loops: Vec<Vec<Coord>>) -> Vec<Polygon> {
    loops.retain(|r| area2(r) != 0);
    loops.sort_by_cached_key(|r| std::cmp::Reverse(area2(r).abs()));
    let boxes: Vec<BBox> = loops.iter().map(|r| BBox::of(r.iter().copied())).collect();
    let mut depth = vec![0usize; loops.len()];
    let mut parent = vec![usize::MAX; loops.len()];
    for i in 1..loops.len() {
        // Larger rings come first; the last one that contains us is closest.
        for j in (0..i).rev() {
            if boxes[j].contains(boxes[i].min)
                && boxes[j].contains(boxes[i].max)
                && ring_inside(&loops[i], &loops[j])
            {
                depth[i] = depth[j] + 1;
                parent[i] = j;
                break;
            }
        }
    }
    let mut polys: Vec<Polygon> = Vec::new();
    let mut slot = vec![usize::MAX; loops.len()];
    for (i, mut r) in loops.into_iter().enumerate() {
        let outer = depth[i].is_multiple_of(2);
        if (area2(&r) > 0) != outer {
            r.reverse();
        }
        if outer {
            slot[i] = polys.len();
            polys.push(Polygon {
                outer: r,
                holes: Vec::new(),
            });
        } else {
            polys[slot[parent[i]]].holes.push(r);
        }
    }
    polys
}

/// Longest horizontal chord inside the polygon at the given latitudes.
fn chord(outer: &[Coord], holes: &[Vec<Coord>], lat: f64) -> Option<(f64, f64)> {
    let mut xs = Vec::new();
    for ring in std::iter::once(outer).chain(holes.iter().map(Vec::as_slice)) {
        let mut a = *ring.last()?;
        for &b in ring {
            let (ay, by) = (f64::from(a.lat), f64::from(b.lat));
            if (ay <= lat) != (by <= lat) {
                let t = (lat - ay) / (by - ay);
                xs.push(f64::from(a.lon) + t * (f64::from(b.lon) - f64::from(a.lon)));
            }
            a = b;
        }
    }
    xs.sort_by(f64::total_cmp);
    xs.as_chunks::<2>()
        .0
        .iter()
        .map(|c| (c[1] - c[0], (c[0] + c[1]) / 2.0))
        .max_by(|a, b| a.0.total_cmp(&b.0))
}

/// A point strictly inside, near the middle. `None` only when no point with
/// integer coordinates was found (slivers a few centimetres wide).
pub fn interior_point(outer: &[Coord], holes: &[Vec<Coord>]) -> Option<Coord> {
    let ok = |p: Coord| {
        locate(p, outer) == Side::Inside && holes.iter().all(|h| locate(p, h) == Side::Outside)
    };
    if let Some(c) = centroid(outer).filter(|&c| ok(c)) {
        return Some(c);
    }
    let b = BBox::of(outer.iter().copied());
    let (lo, hi) = (f64::from(b.min.lat), f64::from(b.max.lat));
    let mut best: Option<(f64, Coord)> = None;
    for n in [8, 64, 512] {
        for i in 0..n {
            // Half steps avoid the vertices, which tend to sit on round spots.
            let lat = (lo + (hi - lo) * (f64::from(i) + 0.5) / f64::from(n)).round();
            if let Some((w, lon)) = chord(outer, holes, lat) {
                let p = Coord::new(lon.round() as i32, lat as i32);
                if best.is_none_or(|b| w > b.0) && ok(p) {
                    best = Some((w, p));
                }
            }
        }
        if let Some((_, p)) = best {
            return Some(p);
        }
    }
    None
}

fn centroid(ring: &[Coord]) -> Option<Coord> {
    let o = *ring.first()?;
    let (mut a2, mut x, mut y) = (0.0, 0.0, 0.0);
    let rel = |p: Coord| {
        (
            f64::from(p.lon) - f64::from(o.lon),
            f64::from(p.lat) - f64::from(o.lat),
        )
    };
    for w in ring.windows(2) {
        let (a, b) = (rel(w[0]), rel(w[1]));
        let c = a.0 * b.1 - b.0 * a.1;
        a2 += c;
        x += (a.0 + b.0) * c;
        y += (a.1 + b.1) * c;
    }
    if a2 == 0.0 {
        return None;
    }
    Some(Coord::new(
        (f64::from(o.lon) + x / (3.0 * a2)).round() as i32,
        (f64::from(o.lat) + y / (3.0 * a2)).round() as i32,
    ))
}

/// A label point for a multipolygon: inside its largest part.
pub fn label_point(polys: &[Polygon]) -> Option<Coord> {
    let p = polys.iter().max_by_key(|p| area2(&p.outer).abs())?;
    interior_point(&p.outer, &p.holes).or_else(|| p.outer.first().copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(p: &[(i32, i32)]) -> Vec<Coord> {
        p.iter().map(|&(x, y)| Coord::new(x, y)).collect()
    }
    fn square(x: i32, y: i32, s: i32) -> Vec<Coord> {
        ring(&[(x, y), (x + s, y), (x + s, y + s), (x, y + s)])
    }
    fn closed(mut r: Vec<Coord>) -> Vec<Coord> {
        r.push(r[0]);
        r
    }
    fn total(p: &[Polygon]) -> i128 {
        p.iter()
            .map(|p| area2(&p.outer) + p.holes.iter().map(|h| area2(h)).sum::<i128>())
            .sum()
    }

    #[test]
    fn joins_pieces_in_any_order_and_direction() {
        let ways = [
            ring(&[(0, 0), (10, 0), (10, 5)]),
            ring(&[(0, 10), (10, 10), (10, 5)]),
            ring(&[(0, 0), (0, 10)]),
            closed(square(2, 2, 3)),
        ];
        let (loops, left) = join(&ways);
        assert_eq!((loops.len(), left), (2, 0));
        let p = nest(loops);
        assert_eq!((p.len(), p[0].holes.len()), (1, 1));
        assert_eq!(total(&p), 2 * (100 - 9));
        assert!(area2(&p[0].outer) > 0 && area2(&p[0].holes[0]) < 0);
    }

    /// Fiji: the west has its cut at the meridian, the east lost it.
    #[test]
    fn a_cut_at_the_date_line_closes_what_it_parts() {
        const E: i32 = EDGE;
        let west = ring(&[(E, 10), (E - 50, 10), (E - 50, 90), (E, 90)]);
        let cut = ring(&[(E, 90), (E, 10)]);
        let east = [
            ring(&[(-E, 10), (50 - E, 10), (50 - E, 40), (-E, 40)]),
            ring(&[(-E, 60), (50 - E, 60)]),
            ring(&[(50 - E, 60), (50 - E, 90), (-E, 90)]),
        ];
        let ways = [vec![west.clone(), cut], east.to_vec()].concat();
        assert_eq!(join(&ways).1, 3);
        let more = seams(&ways);
        assert_eq!(
            more,
            [ring(&[(-E, 10), (-E, 40)]), ring(&[(-E, 60), (-E, 90)])]
        );
        let (loops, left) = join(&[ways, more].concat());
        assert_eq!((loops.len(), left), (3, 0));
        // One end alone: what it belongs to is not here.
        assert!(seams(&east[1..2]).is_empty());
        assert!(seams(&[ring(&[(0, 0), (5, 5)])]).is_empty());
    }

    #[test]
    fn island_in_a_lake_in_an_island() {
        let p = nest(vec![
            square(3, 3, 2),
            square(0, 0, 100),
            square(1, 1, 50),
            square(2, 2, 20),
        ]);
        assert_eq!(p.len(), 2);
        assert_eq!(total(&p), 2 * (10_000 - 2500 + 400 - 4));
    }

    #[test]
    fn touching_rings_and_spikes() {
        // Two squares that meet in a corner, drawn as four open ways.
        let ways = [
            ring(&[(0, 0), (10, 0), (10, 10)]),
            ring(&[(10, 10), (0, 10), (0, 0)]),
            ring(&[(10, 10), (20, 10), (20, 20)]),
            ring(&[(20, 20), (10, 20), (10, 10)]),
        ];
        let (loops, left) = join(&ways);
        assert_eq!((left, total(&nest(loops))), (0, 400));
        // The same as one self-touching way, with a spike.
        let mut out = Vec::new();
        simple_loops(
            &ring(&[
                (0, 0),
                (10, 0),
                (10, 10),
                (20, 10),
                (20, 20),
                (30, 30),
                (20, 20),
                (10, 20),
                (10, 10),
                (0, 10),
            ]),
            &mut out,
        );
        assert_eq!((out.len(), total(&nest(out))), (2, 400));
        // A hole that touches the outer ring from inside.
        let p = nest(vec![square(0, 0, 10), ring(&[(0, 5), (4, 3), (4, 7)])]);
        assert_eq!((p.len(), p[0].holes.len()), (1, 1));
    }

    #[test]
    fn open_chain_is_reported_not_closed() {
        let ways = [
            ring(&[(0, 0), (10, 0)]),
            ring(&[(10, 0), (10, 10)]),
            closed(square(50, 50, 5)),
        ];
        let (loops, left) = join(&ways);
        assert_eq!((loops.len(), left), (1, 2));
    }

    #[test]
    fn interior_point_is_strictly_inside() {
        // A thin U: the centroid is outside.
        let u = ring(&[
            (0, 0),
            (100, 0),
            (100, 100),
            (90, 100),
            (90, 10),
            (10, 10),
            (10, 100),
            (0, 100),
        ]);
        let p = interior_point(&u, &[]).unwrap();
        assert_eq!(locate(p, &u), Side::Inside);
        // A hole over the centroid.
        let (o, h) = (square(0, 0, 100), square(20, 20, 60));
        let p = interior_point(&o, std::slice::from_ref(&h)).unwrap();
        assert!(contains(
            &Polygon {
                outer: o,
                holes: vec![h]
            },
            p
        ));
        assert_eq!(interior_point(&ring(&[(0, 0), (1, 0), (1, 1)]), &[]), None);
    }
}
