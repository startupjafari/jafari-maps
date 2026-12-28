//! Valid polygons on the integer grid of a tile.
//!
//! Rounding, simplification and clipping may leave rings that touch, overlap
//! or cross. Most polygons pass a quick check. The others are rebuilt: edges
//! are split where they meet (iterated snap rounding), edges that occur an
//! even number of times cancel, every remaining edge learns by ray casting
//! on which side the surface lies, and rings are traced along the surface.

use geoformat::tile::signed_area;
use std::collections::HashMap;

pub type P = [i32; 2];
pub type Edge = (P, P);

fn cross(o: P, a: P, b: P) -> i64 {
    let d = |p: P, i: usize| i64::from(p[i]) - i64::from(o[i]);
    d(a, 0) * d(b, 1) - d(a, 1) * d(b, 0)
}

/// Drops repeated points, points on straight edges, and spikes.
fn tidy(ring: &mut Vec<P>) {
    loop {
        let n = ring.len();
        if n < 3 {
            ring.clear();
            return;
        }
        let mut out: Vec<P> = Vec::with_capacity(n);
        for i in 0..n {
            let p = ring[i];
            let a = *out.last().unwrap_or(&ring[n - 1]);
            let b = ring[(i + 1) % n];
            if p != a && cross(a, p, b) != 0 {
                out.push(p);
            }
        }
        // The ends were judged by neighbours that may have gone since.
        let same = out.len() == n;
        *ring = out;
        if same {
            return;
        }
    }
}

fn on_segment(p: P, a: P, b: P) -> bool {
    cross(a, b, p) == 0
        && (a[0].min(b[0])..=a[0].max(b[0])).contains(&p[0])
        && (a[1].min(b[1])..=a[1].max(b[1])).contains(&p[1])
}

/// Visits pairs of edges whose boxes meet, until `f` returns `false`.
fn pairs(edges: &[Edge], mut f: impl FnMut(usize, usize) -> bool) {
    let lo = |e: &Edge| e.0[0].min(e.1[0]);
    let hi = |e: &Edge| e.0[0].max(e.1[0]);
    let mut order: Vec<usize> = (0..edges.len()).collect();
    order.sort_unstable_by_key(|&i| lo(&edges[i]));
    for (k, &i) in order.iter().enumerate() {
        let e = &edges[i];
        let (y0, y1) = (e.0[1].min(e.1[1]), e.0[1].max(e.1[1]));
        for &j in &order[k + 1..] {
            let o = &edges[j];
            if lo(o) > hi(e) {
                break;
            }
            if o.0[1].min(o.1[1]) <= y1 && o.0[1].max(o.1[1]) >= y0 && !f(i, j) {
                return;
            }
        }
    }
}

/// Do two edges meet anywhere except in a shared end?
fn conflict(a: &Edge, b: &Edge) -> bool {
    let shared = [a.0, a.1]
        .iter()
        .filter(|p| **p == b.0 || **p == b.1)
        .count();
    match shared {
        2 => true,
        1 => {
            // They conflict only when one lies along the other.
            let (o, p) = if a.0 == b.0 || a.0 == b.1 {
                (a.0, a.1)
            } else {
                (a.1, a.0)
            };
            let q = if b.0 == o { b.1 } else { b.0 };
            on_segment(p, o, q) || on_segment(q, o, p)
        }
        _ => {
            let (d1, d2) = (cross(a.0, a.1, b.0), cross(a.0, a.1, b.1));
            let (d3, d4) = (cross(b.0, b.1, a.0), cross(b.0, b.1, a.1));
            (d1.signum() * d2.signum() < 0 && d3.signum() * d4.signum() < 0)
                || on_segment(b.0, a.0, a.1)
                || on_segment(b.1, a.0, a.1)
                || on_segment(a.0, b.0, b.1)
                || on_segment(a.1, b.0, b.1)
        }
    }
}

pub fn edges_of(rings: &[Vec<P>]) -> Vec<Edge> {
    rings
        .iter()
        .flat_map(|r| (0..r.len()).map(move |i| (r[i], r[(i + 1) % r.len()])))
        .collect()
}

/// 1 inside, 0 on the edge, -1 outside.
fn locate(p: P, ring: &[P]) -> i8 {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
        if on_segment(p, a, b) {
            return 0;
        }
        if (a[1] <= p[1]) != (b[1] <= p[1]) {
            let (lo, hi) = if a[1] < b[1] { (a, b) } else { (b, a) };
            if cross(lo, hi, p) > 0 {
                inside = !inside;
            }
        }
    }
    if inside { 1 } else { -1 }
}

fn ring_inside(a: &[P], b: &[P]) -> bool {
    if let Some(side) = a.iter().map(|&p| locate(p, b)).find(|s| *s != 0) {
        return side > 0;
    }
    // All vertices touch `b`: use the middles of the edges, doubled to stay
    // on the integer grid.
    let b2: Vec<P> = b.iter().map(|p| p.map(|v| v * 2)).collect();
    (0..a.len())
        .map(|i| {
            let (p, q) = (a[i], a[(i + 1) % a.len()]);
            locate([p[0] + q[0], p[1] + q[1]], &b2)
        })
        .find(|s| *s != 0)
        .is_some_and(|s| s > 0)
}

/// Is this a valid tile polygon list: simple rings without shared edges or
/// crossings, outer rings positive, each followed by its holes?
pub fn is_valid(rings: &[Vec<P>]) -> bool {
    let mut outer: Option<&[P]> = None;
    for r in rings {
        let a = signed_area(r);
        if r.len() < 3 || a == 0 {
            return false;
        }
        if a > 0 {
            outer = Some(r);
        } else if !outer.is_some_and(|o| ring_inside(r, o)) {
            return false;
        }
    }
    let edges = edges_of(rings);
    let mut ok = true;
    pairs(&edges, |i, j| {
        let (a, b) = (&edges[i], &edges[j]);
        // Rings may touch in a point; edges may not cross or overlap.
        let (d1, d2) = (cross(a.0, a.1, b.0), cross(a.0, a.1, b.1));
        let (d3, d4) = (cross(b.0, b.1, a.0), cross(b.0, b.1, a.1));
        let crossing = d1.signum() * d2.signum() < 0 && d3.signum() * d4.signum() < 0;
        let along = d1 == 0 && d2 == 0 && {
            let axis = usize::from(a.0[0] == a.1[0]);
            let r = |e: &Edge| (e.0[axis].min(e.1[axis]), e.0[axis].max(e.1[axis]));
            r(a).0.max(r(b).0) < r(a).1.min(r(b).1)
        };
        ok = !crossing && !along;
        ok
    });
    ok
}

/// Rings of one polygon, outer first, in any orientation, to valid polygons.
/// Overlaps follow the even-odd rule. `None` if the geometry cannot be put
/// in order, which has not been seen on real data.
pub fn polygon(mut rings: Vec<Vec<P>>) -> Option<Vec<Vec<P>>> {
    rings.iter_mut().for_each(tidy);
    if rings.first().is_none_or(Vec::is_empty) {
        // The outer ring is gone; so are its holes.
        return Some(Vec::new());
    }
    rings.retain(|r| !r.is_empty());
    let edges = edges_of(&rings);
    let mut clean = true;
    if edges.len() > 3 {
        pairs(&edges, |i, j| {
            clean = !conflict(&edges[i], &edges[j]);
            clean
        });
    }
    if clean && rings[1..].iter().all(|h| locate(h[0], &rings[0]) > 0) {
        for (i, r) in rings.iter_mut().enumerate() {
            if (signed_area(r) > 0) != (i == 0) {
                r.reverse();
            }
        }
        return Some(rings);
    }
    rebuild(edges)
}

/// Edges up to which [`join`] works: its time grows with their square.
const JOIN_EDGES: usize = 4000;

/// Makes one surface of valid polygons that adjoin each other. They stay as
/// they are if they are too many or cannot be put in order.
pub fn join(rings: &mut Vec<Vec<P>>) {
    if rings.len() < 2 {
        return;
    }
    let mut edges: Vec<(Edge, ())> = edges_of(rings).into_iter().map(|e| (e, ())).collect();
    cancel(&mut edges);
    let edges: Vec<Edge> = edges.into_iter().map(|e| e.0).collect();
    if edges.len() <= JOIN_EDGES
        && let Some(whole) = rebuild(edges)
    {
        *rings = whole;
        rings.iter_mut().for_each(tidy);
        rings.retain(|r| !r.is_empty());
    }
}

/// Splits edges until they meet only in their ends. A label tells what an
/// edge belongs to; equal edges cancel only within one label.
fn node<L: Copy + Ord>(edges: Vec<(Edge, L)>) -> Option<Vec<(Edge, L)>> {
    let (mut edges, mut labels): (Vec<Edge>, Vec<L>) = edges.into_iter().unzip();
    for _ in 0..32 {
        let mut cuts: Vec<Vec<P>> = vec![Vec::new(); edges.len()];
        let mut any = false;
        pairs(&edges, |i, j| {
            let (a, b) = (edges[i], edges[j]);
            let mut meet = |p: P| {
                for (k, e) in [(i, a), (j, b)] {
                    if p != e.0 && p != e.1 {
                        cuts[k].push(p);
                        any = true;
                    }
                }
            };
            let (d1, d2) = (cross(a.0, a.1, b.0), cross(a.0, a.1, b.1));
            let (d3, d4) = (cross(b.0, b.1, a.0), cross(b.0, b.1, a.1));
            if d1.signum() * d2.signum() < 0 && d3.signum() * d4.signum() < 0 {
                let t = d3 as f64 / (d3 - d4) as f64;
                let at = |k: usize| {
                    let (u, v) = (f64::from(a.0[k]), f64::from(a.1[k]));
                    (u + t * (v - u)).round() as i32
                };
                meet([at(0), at(1)]);
            } else {
                for p in [b.0, b.1] {
                    if on_segment(p, a.0, a.1) {
                        meet(p);
                    }
                }
                for p in [a.0, a.1] {
                    if on_segment(p, b.0, b.1) {
                        meet(p);
                    }
                }
            }
            true
        });
        if !any {
            return Some(edges.into_iter().zip(labels).collect());
        }
        let mut next = Vec::with_capacity(edges.len() + 8);
        for ((e, l), mut c) in edges.iter().zip(&labels).zip(cuts) {
            let along = |p: &P| {
                let d = |i: usize| i64::from(p[i]) - i64::from(e.0[i]);
                d(0) * d(0) + d(1) * d(1)
            };
            c.sort_unstable_by_key(along);
            c.dedup();
            let mut from = e.0;
            for p in c.into_iter().chain([e.1]) {
                if p != from {
                    next.push(((from, p), *l));
                }
                from = p;
            }
        }
        cancel(&mut next);
        (edges, labels) = next.into_iter().unzip();
    }
    None
}

/// Removes pairs of equal edges: the surface is the same on both sides.
fn cancel<L: Copy + Ord>(edges: &mut Vec<(Edge, L)>) {
    for (e, _) in edges.iter_mut() {
        if e.0 > e.1 {
            *e = (e.1, e.0);
        }
    }
    edges.sort_unstable();
    let mut out: Vec<(Edge, L)> = Vec::with_capacity(edges.len());
    for e in edges.drain(..) {
        if out.last() == Some(&e) {
            out.pop();
        } else {
            out.push(e);
        }
    }
    *edges = out;
}

/// Turns every edge so that the surface is on its right on the screen,
/// which makes outer rings positive.
fn direct(edges: &[Edge]) -> Vec<Edge> {
    let rays = Rays::new(edges.iter());
    edges
        .iter()
        .map(|&(a, b)| {
            // Edges are normalised: a < b, so x grows, or x is equal and y
            // grows. Count edges crossed on the way out from the middle, up
            // for slanted edges and to the left for vertical ones.
            let axis = usize::from(a[0] == b[0]);
            let m = [a[0] + b[0], a[1] + b[1]]; // doubled
            let crossed = |i: &&u32| before(m, axis, edges[**i as usize]);
            let n = rays.near(m, axis).iter().filter(crossed).count();
            let surface_before = n % 2 == 1; // above, or to the left
            if surface_before == (axis == 1) {
                (a, b)
            } else {
                (b, a)
            }
        })
        .collect()
}

fn rebuild(edges: Vec<Edge>) -> Option<Vec<Vec<P>>> {
    let mut edges: Vec<(Edge, ())> = edges.into_iter().map(|e| (e, ())).collect();
    cancel(&mut edges);
    let edges: Vec<Edge> = node(edges)?.into_iter().map(|e| e.0).collect();
    trace(direct(&edges))
}

/// What lies on both sides of every edge of several overlapping surfaces.
/// Surfaces are closed sets of edges under the even-odd rule, one per label.
/// `at` turns the labels around a point into what is wanted there; edges with
/// the same on both sides are left out. The first value is for the side
/// above, or left of a vertical edge.
pub fn overlay<T: PartialEq>(
    mut edges: Vec<(Edge, u16)>,
    at: impl Fn(&[bool]) -> T,
) -> Option<Vec<(Edge, T, T)>> {
    let labels = edges.iter().map(|e| usize::from(e.1) + 1).max()?;
    cancel(&mut edges);
    let edges = node(edges)?;
    let rays = Rays::new(edges.iter().map(|(e, _)| e));
    let mut out = Vec::new();
    let mut inside = vec![false; labels];
    for same in edges.chunk_by(|a, b| a.0 == b.0) {
        let (a, b) = same[0].0;
        let axis = usize::from(a[0] == b[0]);
        let m = [a[0] + b[0], a[1] + b[1]]; // doubled
        inside.fill(false);
        for &i in rays.near(m, axis) {
            let (e, label) = edges[i as usize];
            if before(m, axis, e) {
                inside[usize::from(label)] ^= true;
            }
        }
        let first = at(&inside);
        for &(_, label) in same {
            inside[usize::from(label)] ^= true;
        }
        let second = at(&inside);
        if first != second {
            out.push(((a, b), first, second));
        }
    }
    Some(out)
}

/// The common part of a polygon (rings under the even-odd rule) and an area
/// given by its edges, as valid polygons.
pub fn intersect(rings: &[Vec<P>], area: &[Edge]) -> Option<Vec<Vec<P>>> {
    let own = edges_of(rings).into_iter().map(|e| (e, 0));
    let mut edges: Vec<(Edge, u16)> = own.chain(area.iter().map(|e| (*e, 1))).collect();
    edges.retain(|((a, b), _)| a != b);
    if edges.is_empty() {
        return Some(Vec::new());
    }
    let sides = overlay(edges, |i| i[0] && i.get(1) == Some(&true))?;
    let directed = sides
        .into_iter()
        .map(|((a, b), first, _)| {
            if first == (a[0] == b[0]) {
                (a, b)
            } else {
                (b, a)
            }
        })
        .collect();
    trace(directed)
}

/// Does the ray up from the doubled point `m` (to the left when `axis` is 1)
/// cross the edge?
fn before(m: P, axis: usize, (c, d): Edge) -> bool {
    let (c, d) = if c[axis] <= d[axis] { (c, d) } else { (d, c) };
    if 2 * c[axis] > m[axis] || m[axis] >= 2 * d[axis] {
        return false;
    }
    // Is the middle strictly beyond this edge?
    let (dc, dp) = (
        [i64::from(d[0] - c[0]), i64::from(d[1] - c[1])],
        [i64::from(m[0] - 2 * c[0]), i64::from(m[1] - 2 * c[1])],
    );
    let o = 1 - axis;
    dp[o] * dc[axis] > dc[o] * dp[axis]
}

/// Finds the edges that a ray may cross, see [`before`], without a look at
/// all of them: by strips across each axis.
struct Rays([Strips; 2]);

struct Strips {
    from: i32,
    width: i32,
    edges: Vec<Vec<u32>>,
}

impl Rays {
    fn new<'a>(edges: impl Iterator<Item = &'a Edge> + Clone) -> Self {
        Self([0, 1].map(|axis| {
            let span = |e: &Edge| (e.0[axis].min(e.1[axis]), e.0[axis].max(e.1[axis]));
            let (n, from, to) = edges
                .clone()
                .map(span)
                .fold((0usize, i32::MAX, i32::MIN), |(n, from, to), (a, b)| {
                    (n + 1, from.min(a), to.max(b))
                });
            if n == 0 {
                return Strips {
                    from: 0,
                    width: 1,
                    edges: vec![],
                };
            }
            let long = i64::from(to) - i64::from(from) + 1;
            let strips = (n as i64 / 4).clamp(1, 2048);
            let width = (long / strips + 1).min(i64::from(i32::MAX)) as i32;
            let place = |v: i32| ((i64::from(v) - i64::from(from)) / i64::from(width)) as usize;
            let mut all = vec![Vec::new(); place(to) + 1];
            for (i, e) in edges.clone().enumerate() {
                let (a, b) = span(e);
                // A ray never crosses an edge along it.
                if a < b {
                    for strip in &mut all[place(a)..=place(b)] {
                        strip.push(i as u32);
                    }
                }
            }
            Strips {
                from,
                width,
                edges: all,
            }
        }))
    }

    /// Positions of edges, in their order, for the doubled point `m`.
    fn near(&self, m: P, axis: usize) -> &[u32] {
        let s = &self.0[axis];
        let at = i64::from(m[axis].div_euclid(2)) - i64::from(s.from);
        let strip = usize::try_from(at.div_euclid(i64::from(s.width))).ok();
        strip
            .and_then(|n| s.edges.get(n))
            .map_or(&[], Vec::as_slice)
    }
}

/// Rings along the edges, which have the surface on their right.
fn trace(edges: Vec<Edge>) -> Option<Vec<Vec<P>>> {
    let mut out_of: HashMap<P, Vec<usize>> = HashMap::with_capacity(edges.len());
    for (i, e) in edges.iter().enumerate() {
        out_of.entry(e.0).or_default().push(i);
    }
    let branches: std::collections::HashSet<P> = out_of
        .iter()
        .filter(|(_, v)| v.len() > 1)
        .map(|(p, _)| *p)
        .collect();
    let angle = |a: P, b: P| f64::from(b[1] - a[1]).atan2(f64::from(b[0] - a[0]));
    let mut used = vec![false; edges.len()];
    let mut loops: Vec<Vec<P>> = Vec::new();
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        let mut walk = Vec::new();
        let mut i = start;
        loop {
            used[i] = true;
            let (from, at) = edges[i];
            walk.push(from);
            if at == edges[start].0 && {
                // Back at the start; go on only if the surface does.
                let back = angle(at, from);
                next_edge(&edges, &used, out_of.get(&at)?, back, angle).is_none_or(|n| {
                    turn(back, angle(at, edges[n].1)) > turn(back, angle(at, edges[start].1))
                })
            } {
                break;
            }
            i = next_edge(&edges, &used, out_of.get(&at)?, angle(at, from), angle)?;
        }
        split_loops(&walk, &mut loops);
    }
    for r in &mut loops {
        // Points added by splitting are noise unless another ring uses them.
        let n = r.len();
        let keep: Vec<bool> = (0..n)
            .map(|i| {
                branches.contains(&r[i]) || cross(r[(i + n - 1) % n], r[i], r[(i + 1) % n]) != 0
            })
            .collect();
        let mut k = keep.iter();
        r.retain(|_| k.next() == Some(&true));
    }
    loops.retain(|r| r.len() >= 3 && signed_area(r) != 0);
    let (mut outers, holes): (Vec<_>, Vec<_>) = loops.into_iter().partition(|r| signed_area(r) > 0);
    outers.sort_by_key(|r| signed_area(r));
    let mut groups: Vec<Vec<Vec<P>>> = outers.into_iter().map(|r| vec![r]).collect();
    for h in holes {
        // The smallest outer ring around the hole owns it.
        if let Some(g) = groups.iter_mut().find(|g| ring_inside(&h, &g[0])) {
            g.push(h);
        }
    }
    Some(groups.into_iter().rev().flatten().collect())
}

/// Angle swept from `back` against the direction of growing angles.
fn turn(back: f64, to: f64) -> f64 {
    let t = (back - to).rem_euclid(std::f64::consts::TAU);
    if t < 1e-12 { std::f64::consts::TAU } else { t }
}

/// The next edge around the same piece of surface.
fn next_edge(
    edges: &[Edge],
    used: &[bool],
    from: &[usize],
    back: f64,
    angle: impl Fn(P, P) -> f64,
) -> Option<usize> {
    from.iter().copied().filter(|&i| !used[i]).min_by(|&i, &j| {
        let t = |i: usize| turn(back, angle(edges[i].0, edges[i].1));
        t(i).total_cmp(&t(j))
    })
}

/// Cuts a closed walk where it touches itself.
fn split_loops(walk: &[P], out: &mut Vec<Vec<P>>) {
    let mut at: HashMap<P, usize> = HashMap::with_capacity(walk.len());
    let mut path: Vec<P> = Vec::with_capacity(walk.len());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adjoining_polygons_become_one() {
        let sq = |x, y| vec![[x, y], [x + 10, y], [x + 10, y + 10], [x, y + 10]];
        let mut r = vec![sq(0, 0), sq(10, 0), sq(0, 10), sq(10, 10), sq(50, 0)];
        join(&mut r);
        assert!(is_valid(&r));
        assert_eq!(
            r.iter().map(|r| (signed_area(r), r.len())).max(),
            Some((800, 4))
        );
        assert_eq!(r.len(), 2);
        // Around a hole; one side of a common edge has a point more.
        let mut r = vec![sq(0, 0), sq(10, 0), sq(20, 0), sq(0, 10), sq(20, 10)];
        r.push(vec![[0, 20], [15, 20], [30, 20], [30, 30], [0, 30]]);
        join(&mut r);
        assert!(is_valid(&r));
        assert_eq!(r.iter().map(|r| signed_area(r)).sum::<i64>(), 2 * 800);
        assert_eq!(r.len(), 2);
    }

    fn area(r: &[Vec<P>]) -> i64 {
        r.iter().map(|r| signed_area(r)).sum()
    }
    fn sq(x: i32, y: i32, s: i32) -> Vec<P> {
        vec![[x, y], [x + s, y], [x + s, y + s], [x, y + s]]
    }
    fn check(rings: Vec<Vec<P>>, polygons: usize, area2: i64) -> Vec<Vec<P>> {
        let r = polygon(rings).unwrap();
        assert!(is_valid(&r), "{r:?}");
        assert_eq!(
            r.iter().filter(|r| signed_area(r) > 0).count(),
            polygons,
            "{r:?}"
        );
        assert_eq!(area(&r), area2, "{r:?}");
        r
    }

    #[test]
    fn rays_miss_no_edge() {
        let mut seed = 7u64;
        let mut next = |n: u64| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((seed >> 33) % n) as i32
        };
        for (count, side) in [(1, 9), (3, 5), (40, 30), (400, 4400), (9000, 700)] {
            let mut p = || [next(side) - 128, next(side) - 128];
            let edges: Vec<Edge> = (0..count).map(|_| (p(), p())).collect();
            let rays = Rays::new(edges.iter());
            for _ in 0..300 {
                let (a, b) = (p(), p());
                let m = [a[0] + b[0], a[1] + b[1]];
                for axis in [0, 1] {
                    let all =
                        (0..edges.len() as u32).filter(|i| before(m, axis, edges[*i as usize]));
                    let near = rays.near(m, axis).iter().copied();
                    let found = near.filter(|i| before(m, axis, edges[*i as usize]));
                    assert!(all.eq(found), "{m:?} {axis} of {count}");
                }
            }
        }
        assert!(Rays::new([].iter()).near([0, 0], 0).is_empty());
    }

    #[test]
    fn valid_input_only_gets_oriented() {
        let mut o = sq(0, 0, 10);
        o.reverse();
        let r = check(vec![o, sq(2, 2, 3)], 1, 200 - 18);
        assert_eq!(r.len(), 2);
        assert!(
            polygon(vec![vec![[0, 0], [5, 0], [9, 0]]])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn bow_tie_becomes_two_triangles() {
        check(vec![vec![[0, 0], [10, 10], [10, 0], [0, 10]]], 2, 100);
    }

    #[test]
    fn bridges_along_the_cut_disappear() {
        // A comb clipped at x = 0: two teeth joined by a double edge.
        let comb = vec![
            [0, 0],
            [10, 0],
            [10, 10],
            [0, 10],
            [0, 20],
            [10, 20],
            [10, 30],
            [0, 30],
        ];
        check(vec![comb], 2, 400);
        // A hole that reaches the edge of the outer ring opens it.
        let r = check(
            vec![sq(0, 0, 30), vec![[0, 10], [0, 20], [10, 20], [10, 10]]],
            1,
            1600,
        );
        assert_eq!(r.len(), 1);
        // A hole as large as the outer ring leaves nothing.
        assert!(polygon(vec![sq(0, 0, 9), sq(0, 0, 9)]).unwrap().is_empty());
    }

    #[test]
    fn touching_holes_stay_separate_rings() {
        let r = check(
            vec![sq(0, 0, 40), vec![[0, 20], [10, 10], [10, 30]]],
            1,
            3200 - 200,
        );
        assert_eq!(r.len(), 2);
        // Two holes that share a corner, two that share an edge.
        let r = check(
            vec![sq(0, 0, 40), sq(5, 5, 5), sq(10, 10, 5)],
            1,
            3200 - 100,
        );
        assert_eq!(r.len(), 3);
        let r = check(vec![sq(0, 0, 40), sq(5, 5, 5), sq(10, 5, 5)], 1, 3200 - 100);
        assert_eq!(r.len(), 2);
        // A diamond hole that touches all four sides leaves four corners.
        check(
            vec![sq(0, 0, 10), vec![[5, 0], [10, 5], [5, 10], [0, 5]]],
            4,
            100,
        );
    }

    #[test]
    fn common_part_of_two_areas() {
        let cut = |p: &[Vec<P>], a: &[Vec<P>]| {
            let r = intersect(p, &edges_of(a)).unwrap();
            assert!(is_valid(&r), "{r:?}");
            area(&r)
        };
        let big = sq(0, 0, 40);
        assert_eq!(cut(std::slice::from_ref(&big), &[sq(10, 10, 10)]), 200);
        assert_eq!(cut(&[sq(10, 10, 10)], std::slice::from_ref(&big)), 200);
        assert_eq!(cut(&[sq(0, 0, 20)], &[sq(10, 10, 20)]), 200);
        assert_eq!(cut(&[sq(0, 0, 20)], &[sq(20, 0, 20)]), 0);
        assert_eq!(
            cut(std::slice::from_ref(&big), std::slice::from_ref(&big)),
            3200
        );
        // Holes on either side stay out.
        assert_eq!(cut(&[big.clone(), sq(5, 5, 10)], &[sq(0, 0, 10)]), 200 - 50);
        assert_eq!(cut(&[sq(0, 0, 10)], &[big, sq(5, 5, 10)]), 200 - 50);
        assert_eq!(cut(&[sq(0, 0, 10)], &[]), 0);
    }

    /// Two areas that share an edge divide a surface without rest or overlap,
    /// up to the rounding of crossings.
    #[test]
    fn a_divided_surface_adds_up() {
        let line = [[-10, 57], [23, 41], [48, 66], [77, 12], [210, 90]];
        let mut up = line.to_vec();
        up.extend([[210, -20], [-10, -20]]);
        let mut down = line.to_vec();
        down.extend([[210, 220], [-10, 220]]);
        let shape = vec![[0, 0], [200, 30], [140, 200], [90, 60], [20, 190]];
        let part = |a: &Vec<P>| {
            let r = intersect(
                std::slice::from_ref(&shape),
                &edges_of(std::slice::from_ref(a)),
            );
            area(&r.unwrap())
        };
        let (a, b) = (part(&up), part(&down));
        let whole = signed_area(&shape).abs();
        assert!(
            a > 0 && b > 0 && (a + b - whole).abs() < 500,
            "{a} {b} {whole}"
        );
    }

    #[test]
    fn random_garbage_becomes_valid() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        let mut rnd = |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            (s % n) as i32
        };
        let mut rebuilt = 0;
        for size in [8, 40, 4000] {
            for n in 3..40 {
                for _ in 0..60 {
                    let mut ring =
                        |n: usize| -> Vec<P> { (0..n).map(|_| [rnd(size), rnd(size)]).collect() };
                    let rings = vec![ring(n), ring(3 + n / 4)];
                    let r = polygon(rings).expect("cleaned");
                    assert!(is_valid(&r), "{r:?}");
                    rebuilt += usize::from(!r.is_empty());
                }
            }
        }
        assert!(rebuilt > 5000);
    }
}
