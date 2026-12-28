//! Polygon triangulation with holes.
//!
//! A plane sweep splits the interior into y-monotone chains and triangulates
//! each chain while the sweep advances (Garey, Johnson, Preparata, Tarjan 1978;
//! de Berg et al., "Computational Geometry", ch. 3). The input is a set of
//! edges under the even-odd rule, not a list of rings, so touching rings,
//! repeated points and shared edges need no special treatment. All predicates
//! are exact integer arithmetic. Crossing edges are found by the sweep itself
//! (Shamos, Hoey 1976); such input is split at the crossings and swept again.

use std::cmp::Ordering;

pub type Pt = [i32; 2];

/// Coordinates beyond this are clamped, which keeps every predicate in i64.
pub const LIMIT: i32 = 1 << 24;
const MAX_REPAIRS: usize = 24;

#[derive(Debug, PartialEq, Eq)]
struct NotPlanar;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Side {
    Left,
    Right,
}

/// Twice the signed area of (a, b, c); y grows down.
#[inline]
fn cross(a: Pt, b: Pt, c: Pt) -> i64 {
    (i64::from(b[0]) - i64::from(a[0])) * (i64::from(c[1]) - i64::from(a[1]))
        - (i64::from(b[1]) - i64::from(a[1])) * (i64::from(c[0]) - i64::from(a[0]))
}

#[inline]
fn order(a: &Pt, b: &Pt) -> Ordering {
    (a[1], a[0]).cmp(&(b[1], b[0]))
}

/// Triangles of a polygon given by its outer ring and holes (in any order and
/// direction; the closing point may be repeated). Every triangle is emitted
/// with positive area in y-down coordinates. Returns false when a hopelessly
/// tangled input could not be resolved; nothing is appended then.
pub fn triangulate(rings: &[&[Pt]], points: &mut Vec<Pt>, indices: &mut Vec<u32>) -> bool {
    let clamp = |p: Pt| p.map(|v| v.clamp(-LIMIT, LIMIT));
    if let [ring] = rings
        && convex(ring, points, indices)
    {
        return true;
    }
    let mut edges: Vec<(Pt, Pt)> = Vec::with_capacity(rings.iter().map(|r| r.len()).sum());
    for ring in rings {
        for i in 0..ring.len() {
            let (a, b) = (clamp(ring[i]), clamp(ring[(i + 1) % ring.len()]));
            match order(&a, &b) {
                Ordering::Less => edges.push((a, b)),
                Ordering::Greater => edges.push((b, a)),
                Ordering::Equal => {}
            }
        }
    }
    for _ in 0..MAX_REPAIRS {
        cancel_pairs(&mut edges);
        if edges.is_empty() {
            return true;
        }
        if sweep(&edges, points, indices).is_ok() {
            return true;
        }
        split_at_crossings(&mut edges);
    }
    false
}

/// The most frequent case, a plain building: a fan. False, and nothing is
/// done, for everything that is not small and strictly convex.
fn convex(ring: &[Pt], points: &mut Vec<Pt>, indices: &mut Vec<u32>) -> bool {
    let n = ring.len();
    if !(3..=8).contains(&n) || ring.iter().flatten().any(|v| v.abs() > LIMIT) {
        return false;
    }
    let corner = |i: usize| cross(ring[i], ring[(i + 1) % n], ring[(i + 2) % n]);
    let way = corner(0).signum();
    if way == 0 || (1..n).any(|i| corner(i).signum() != way) {
        return false;
    }
    // Every corner turns the same way, but a star does that too. Going around
    // once, the ring changes between up and down twice; a star more often.
    let steps = (0..n).map(|i| (ring[(i + 1) % n][1] - ring[i][1]).signum());
    let steps: Vec<i32> = steps.filter(|s| *s != 0).collect();
    let changes = (0..steps.len()).filter(|&i| steps[i] != steps[(i + 1) % steps.len()]);
    if changes.count() != 2 {
        return false;
    }
    let base = points.len() as u32;
    points.extend_from_slice(ring);
    for i in 1..n as u32 - 1 {
        let (b, c) = if way > 0 { (i, i + 1) } else { (i + 1, i) };
        indices.extend([base, base + b, base + c]);
    }
    true
}

/// Under the even-odd rule an edge that occurs twice is no boundary.
fn cancel_pairs(edges: &mut Vec<(Pt, Pt)>) {
    edges.sort_unstable_by(|p, q| order(&p.0, &q.0).then_with(|| order(&p.1, &q.1)));
    let mut out = 0;
    let mut i = 0;
    while i < edges.len() {
        let mut j = i + 1;
        while j < edges.len() && edges[j] == edges[i] {
            j += 1;
        }
        if (j - i) % 2 == 1 {
            edges[out] = edges[i];
            out += 1;
        }
        i = j;
    }
    edges.truncate(out);
}

/// The untriangulated reflex part of one monotone polygon.
struct Chain {
    stack: Vec<u32>,
    /// Side of the last vertex.
    side: Side,
}

impl Chain {
    fn new(v: u32) -> Self {
        Self {
            stack: vec![v],
            side: Side::Left,
        }
    }

    fn last(&self) -> u32 {
        self.stack[self.stack.len() - 1]
    }

    fn add(&mut self, v: u32, side: Side, out: &mut Output) {
        if self.stack.len() == 1 {
            self.stack.push(v);
        } else if side != self.side {
            let top = self.last();
            self.finish(v, out);
            self.stack.clear();
            self.stack.extend([top, v]);
        } else {
            while let [.., prev, top] = self.stack[..] {
                let c = cross(
                    out.points[prev as usize],
                    out.points[top as usize],
                    out.points[v as usize],
                );
                // Collinear points stay: dropping them would leave T-junctions.
                if (side == Side::Left && c < 0) || (side == Side::Right && c > 0) {
                    out.triangle(prev, top, v);
                    self.stack.pop();
                } else {
                    break;
                }
            }
            self.stack.push(v);
        }
        self.side = side;
    }

    fn finish(&self, v: u32, out: &mut Output) {
        for w in self.stack.windows(2) {
            out.triangle(w[0], w[1], v);
        }
    }
}

struct Output<'a> {
    points: &'a [Pt],
    triangles: Vec<[u32; 3]>,
}

impl Output<'_> {
    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        let p = |i: u32| self.points[i as usize];
        match cross(p(a), p(b), p(c)).cmp(&0) {
            Ordering::Greater => self.triangles.push([a, b, c]),
            Ordering::Less => self.triangles.push([a, c, b]),
            Ordering::Equal => {}
        }
    }
}

/// Interior between two neighbouring active edges.
struct Span {
    chain: Chain,
    /// After two spans meet, the right one waits here (and `chain` is the left
    /// one) until the next vertex closes the gap between them.
    right: Option<Chain>,
}

impl Span {
    fn new(v: u32) -> Self {
        Self {
            chain: Chain::new(v),
            right: None,
        }
    }

    fn touch(&mut self, v: u32, side: Side, out: &mut Output) {
        if let Some(mut right) = self.right.take() {
            if side == Side::Right {
                right.finish(v, out);
            } else {
                self.chain.finish(v, out);
                std::mem::swap(&mut self.chain, &mut right);
            }
        }
        self.chain.add(v, side, out);
    }

    fn finish(self, v: u32, out: &mut Output) {
        self.chain.finish(v, out);
        if let Some(r) = self.right {
            r.finish(v, out);
        }
    }

    /// A vertex strictly inside: the spans to its left and right.
    fn split(mut self, v: u32, out: &mut Output) -> (Self, Self) {
        let (mut left, mut right);
        if let Some(r) = self.right.take() {
            (left, right) = (self.chain, r);
        } else {
            let helper = self.chain.last();
            if self.chain.side == Side::Left {
                (left, right) = (Chain::new(helper), self.chain);
            } else {
                (left, right) = (self.chain, Chain::new(helper));
            }
        }
        left.add(v, Side::Right, out);
        right.add(v, Side::Left, out);
        let span = |chain| Self { chain, right: None };
        (span(left), span(right))
    }
}

struct Active {
    a: u32,
    b: u32,
    /// The interior to the right; present on every even position.
    span: Option<Span>,
}

fn crosses(p: &[Pt], e: &Active, f: &Active) -> bool {
    let (a, b, c, d) = (
        p[e.a as usize],
        p[e.b as usize],
        p[f.a as usize],
        p[f.b as usize],
    );
    if a == c || b == d {
        return false; // overlaps are caught when the directions are sorted
    }
    let sign = |v: i64| v.signum();
    sign(cross(a, b, c)) * sign(cross(a, b, d)) < 0
        && sign(cross(c, d, a)) * sign(cross(c, d, b)) < 0
}

fn sweep(
    edges: &[(Pt, Pt)],
    points: &mut Vec<Pt>,
    indices: &mut Vec<u32>,
) -> Result<(), NotPlanar> {
    let mut verts: Vec<Pt> = edges.iter().flat_map(|e| [e.0, e.1]).collect();
    verts.sort_unstable_by(order);
    verts.dedup();
    let find = |p: &Pt| verts.binary_search_by(|q| order(q, p)).unwrap_or(0) as u32;
    // Sorted by upper vertex already: those are found in one pass.
    let mut upper = 0;
    let ids: Vec<(u32, u32)> = edges
        .iter()
        .map(|e| {
            while verts[upper] != e.0 {
                upper += 1;
            }
            (upper as u32, find(&e.1))
        })
        .collect();
    let mut out = Output {
        points: &verts,
        triangles: Vec::with_capacity(verts.len()),
    };
    let mut active: Vec<Active> = Vec::new();
    let mut next = 0;
    // Used again for every vertex, most of which have one edge down.
    let mut down: Vec<u32> = Vec::new();
    let mut fresh: Vec<Active> = Vec::new();
    for v in 0..verts.len() as u32 {
        let pv = verts[v as usize];
        let side = |e: &Active| cross(verts[e.a as usize], verts[e.b as usize], pv);
        let i = active.partition_point(|e| side(e) < 0);
        let mut j = i;
        while j < active.len() && active[j].b == v {
            j += 1;
        }
        if j < active.len() && side(&active[j]) == 0 {
            return Err(NotPlanar);
        }
        let first = next;
        while next < ids.len() && ids[next].0 == v {
            next += 1;
        }
        down.clear();
        down.extend(ids[first..next].iter().map(|e| e.1));
        let dir = |b: u32| {
            let q = verts[b as usize];
            [
                i64::from(q[0]) - i64::from(pv[0]),
                i64::from(q[1]) - i64::from(pv[1]),
            ]
        };
        let turn = |a: u32, b: u32| {
            let (p, q) = (dir(a), dir(b));
            p[0] * q[1] - p[1] * q[0]
        };
        down.sort_by(|&a, &b| turn(a, b).cmp(&0));
        if down.windows(2).any(|w| turn(w[0], w[1]) == 0) || (j - i + down.len()) % 2 == 1 {
            return Err(NotPlanar);
        }

        // Spans above that end here, and the ones that continue on each side.
        let (mut left, mut right) = (None, None);
        if i == j {
            if i % 2 == 1 {
                let span = active[i - 1].span.take().ok_or(NotPlanar)?;
                let (l, r) = span.split(v, &mut out);
                (left, right) = (Some(l), Some(r));
            }
        } else {
            if i % 2 == 1 {
                let mut s = active[i - 1].span.take().ok_or(NotPlanar)?;
                s.touch(v, Side::Right, &mut out);
                left = Some(s);
            }
            for (k, edge) in active.iter_mut().enumerate().take(j).skip(i) {
                if k % 2 == 0 {
                    let mut s = edge.span.take().ok_or(NotPlanar)?;
                    if k + 1 < j {
                        s.finish(v, &mut out);
                    } else {
                        s.touch(v, Side::Left, &mut out);
                        right = Some(s);
                    }
                }
            }
        }

        let n = down.len();
        fresh.extend(down.iter().map(|&b| Active {
            a: v,
            b,
            span: None,
        }));
        if n == 0 {
            if let (Some(mut l), Some(r)) = (left, right) {
                // Both have just been touched, so neither waits for a merge.
                l.right = Some(r.chain);
                active[i - 1].span = Some(l);
            }
        } else {
            for (k, e) in fresh.iter_mut().enumerate() {
                if (i + k) % 2 == 0 {
                    e.span = if k + 1 == n {
                        right.take()
                    } else {
                        Some(Span::new(v))
                    };
                }
            }
            if let Some(l) = left {
                active[i - 1].span = Some(l);
            }
        }
        if j - i == n {
            // Nothing moves: the usual case, an edge that goes on.
            for (old, new) in active[i..j].iter_mut().zip(fresh.drain(..)) {
                *old = new;
            }
        } else {
            active.splice(i..j, fresh.drain(..));
        }
        let check =
            |k: usize| k == 0 || k >= active.len() || !crosses(&verts, &active[k - 1], &active[k]);
        if !(check(i) && check(i + n)) {
            return Err(NotPlanar);
        }
    }
    let base = points.len() as u32;
    let triangles = out.triangles;
    points.extend_from_slice(&verts);
    indices.extend(triangles.iter().flatten().map(|i| base + i));
    Ok(())
}

/// Splits every edge where another one crosses or touches it. Crossings are
/// rounded to the grid, which can create new ones: the caller repeats.
fn split_at_crossings(edges: &mut Vec<(Pt, Pt)>) {
    // Sorted by upper y; only edges whose y ranges overlap are compared.
    let mut cuts: Vec<Vec<Pt>> = vec![Vec::new(); edges.len()];
    let mut open: Vec<usize> = Vec::new();
    for i in 0..edges.len() {
        let (a, b) = edges[i];
        open.retain(|&j| edges[j].1[1] >= a[1]);
        for &j in &open {
            let (c, d) = edges[j];
            if a[0].max(b[0]) < c[0].min(d[0]) || c[0].max(d[0]) < a[0].min(b[0]) {
                continue;
            }
            let (o1, o2) = (cross(a, b, c), cross(a, b, d));
            let (o3, o4) = (cross(c, d, a), cross(c, d, b));
            // Lexicographic order along a line equals order of positions on it.
            let on = |p: &Pt, s: &Pt, e: &Pt| order(s, p).is_lt() && order(p, e).is_lt();
            for (o, p) in [(o1, c), (o2, d)] {
                if o == 0 && on(&p, &a, &b) {
                    cuts[i].push(p);
                }
            }
            for (o, p) in [(o3, a), (o4, b)] {
                if o == 0 && on(&p, &c, &d) {
                    cuts[j].push(p);
                }
            }
            if o1.signum() * o2.signum() < 0 && o3.signum() * o4.signum() < 0 {
                let t = o3 as f64 / (o3 as f64 - o4 as f64);
                let at = |k: usize| {
                    (f64::from(a[k]) + (f64::from(b[k]) - f64::from(a[k])) * t).round() as i32
                };
                let p = [at(0), at(1)];
                cuts[i].push(p);
                cuts[j].push(p);
            }
        }
        open.push(i);
    }
    let mut out = Vec::with_capacity(edges.len() + 16);
    for (e, mut cut) in edges.iter().zip(cuts) {
        cut.extend([e.0, e.1]);
        // Order by projection on the edge: rounded points may leave the line.
        let d = [
            i64::from(e.1[0]) - i64::from(e.0[0]),
            i64::from(e.1[1]) - i64::from(e.0[1]),
        ];
        cut.sort_unstable_by_key(|p| {
            (i64::from(p[0]) - i64::from(e.0[0])) * d[0]
                + (i64::from(p[1]) - i64::from(e.0[1])) * d[1]
        });
        for w in cut.windows(2) {
            match order(&w[0], &w[1]) {
                Ordering::Less => out.push((w[0], w[1])),
                Ordering::Greater => out.push((w[1], w[0])),
                Ordering::Equal => {}
            }
        }
    }
    *edges = out;
}

/// Cuts triangles until no edge is longer than `max` units, so that large
/// polygons can follow a curved surface. Shared edges are cut at the same
/// point, so no gaps appear.
pub fn subdivide(points: &mut Vec<Pt>, indices: &mut Vec<u32>, max: i32) {
    let limit = i64::from(max) * i64::from(max);
    let mut mid = std::collections::HashMap::new();
    let mut work: Vec<[u32; 3]> = indices.as_chunks::<3>().0.to_vec();
    indices.clear();
    while let Some(t) = work.pop() {
        let len = |k: usize| {
            let (a, b) = (points[t[k] as usize], points[t[(k + 1) % 3] as usize]);
            let d = [0, 1].map(|i| i64::from(a[i]) - i64::from(b[i]));
            d[0] * d[0] + d[1] * d[1]
        };
        // Ties are broken by position so that neighbours agree.
        let k = (0..3)
            .max_by_key(|&k| {
                let (a, b) = (points[t[k] as usize], points[t[(k + 1) % 3] as usize]);
                (len(k), a.min(b), a.max(b))
            })
            .unwrap_or(0);
        if len(k) <= limit {
            indices.extend(t);
            continue;
        }
        let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
        let m = *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
            let (p, q) = (points[a as usize], points[b as usize]);
            points.push([(p[0] + q[0]).div_euclid(2), (p[1] + q[1]).div_euclid(2)]);
            points.len() as u32 - 1
        });
        work.push([a, m, c]);
        work.push([m, b, c]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(rings: &[&[Pt]]) -> (Vec<Pt>, Vec<u32>) {
        let (mut p, mut i) = (Vec::new(), Vec::new());
        assert!(triangulate(rings, &mut p, &mut i));
        (p, i)
    }

    fn area(p: &[Pt], idx: &[u32]) -> i64 {
        idx.chunks(3)
            .map(|t| {
                let a = cross(p[t[0] as usize], p[t[1] as usize], p[t[2] as usize]);
                assert!(a > 0);
                a
            })
            .sum()
    }

    fn ring_area(r: &[Pt]) -> i64 {
        geoformat::tile::signed_area(r).abs()
    }

    fn inside(rings: &[&[Pt]], x: f64, y: f64) -> bool {
        let mut odd = false;
        for r in rings {
            for i in 0..r.len() {
                let (a, b) = (r[i].map(f64::from), r[(i + 1) % r.len()].map(f64::from));
                if (a[1] > y) != (b[1] > y) && x < (b[0] - a[0]) * (y - a[1]) / (b[1] - a[1]) + a[0]
                {
                    odd = !odd;
                }
            }
        }
        odd
    }

    /// Every sample point is covered once inside the polygon and never outside.
    fn check_cover(rings: &[&[Pt]], p: &[Pt], idx: &[u32], size: i32) {
        for sy in 0..60 {
            for sx in 0..60 {
                // Irrational-looking offsets keep samples off the diagonals.
                let q = [(sx, 0.5123), (sy, 0.4371)]
                    .map(|(v, o)| (f64::from(v) + o) * f64::from(size) / 60.0);
                let mut hits = 0;
                for t in idx.chunks(3) {
                    let c = [0, 1, 2].map(|k| p[t[k] as usize].map(f64::from));
                    let s = |a: [f64; 2], b: [f64; 2]| {
                        (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0])
                    };
                    if s(c[0], c[1]) > 0.0 && s(c[1], c[2]) > 0.0 && s(c[2], c[0]) > 0.0 {
                        hits += 1;
                    }
                }
                assert_eq!(hits, i32::from(inside(rings, q[0], q[1])), "{q:?}");
            }
        }
    }

    #[test]
    fn small_rings_with_and_without_the_short_way() {
        let mut x = 1u32;
        let mut taken = 0;
        for i in 0..4000 {
            let ring: Vec<Pt> = (0..3 + i % 5)
                .map(|_| {
                    [0, 1].map(|_| {
                        x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                        (x >> 16) as i32 % 100
                    })
                })
                .collect();
            let (mut p, mut idx) = (vec![[7, 7]], vec![]);
            if convex(&ring, &mut p, &mut idx) {
                taken += 1;
                assert_eq!(area(&p, &idx), ring_area(&ring));
                check_cover(&[&ring], &p, &idx, 100);
            } else {
                assert_eq!((p.len(), idx.len()), (1, 0));
            }
        }
        assert!(taken > 500, "{taken}");
        // Every corner of a star turns the same way.
        let star: [Pt; 5] = [[50, 0], [80, 95], [2, 35], [98, 35], [20, 95]];
        assert!(!convex(&star, &mut vec![], &mut vec![]));
    }

    #[test]
    fn square_with_hole() {
        let outer = [[0, 0], [100, 0], [100, 100], [0, 100]];
        let hole = [[20, 20], [20, 60], [60, 60], [60, 20]];
        let (p, i) = run(&[&outer, &hole]);
        assert_eq!(area(&p, &i), 2 * (10_000 - 1600));
        check_cover(&[&outer, &hole], &p, &i, 100);
    }

    #[test]
    fn degenerate_rings() {
        for r in [
            &[][..],
            &[[1, 1]],
            &[[1, 1], [5, 5]],
            &[[1, 1], [1, 1], [1, 1]],
            &[[0, 0], [5, 0], [10, 0], [3, 0]],
        ] {
            assert!(run(&[r]).1.is_empty());
        }
        // Repeated points, a spike and a closing point.
        let r = [
            [0, 0],
            [10, 0],
            [10, 0],
            [30, 0],
            [10, 0],
            [10, 10],
            [0, 10],
            [0, 0],
        ];
        let (p, i) = run(&[&r]);
        assert_eq!(area(&p, &i), 200);
    }

    #[test]
    fn holes_touching_the_ring_and_each_other() {
        let outer = [[0, 0], [60, 0], [60, 60], [0, 60]];
        let a = [[0, 30], [20, 20], [20, 40]];
        let b = [[20, 20], [40, 10], [40, 30]];
        let c = [[40, 30], [20, 40], [50, 50]];
        let rings: [&[Pt]; 4] = [&outer, &a, &b, &c];
        let (p, i) = run(&rings);
        assert_eq!(
            area(&p, &i),
            ring_area(&outer) - ring_area(&a) - ring_area(&b) - ring_area(&c)
        );
        check_cover(&rings, &p, &i, 60);
    }

    #[test]
    fn self_crossing_follows_even_odd() {
        let bow = [[0, 0], [100, 100], [100, 0], [0, 100]];
        let (p, i) = run(&[&bow]);
        assert_eq!(area(&p, &i), 10_000);
        // Pentagram: the centre is a hole under the even-odd rule.
        let star =
            [[500, 0], [794, 905], [24, 345], [976, 345], [206, 905]].map(|p| p.map(|v| v * 1000));
        let (p, i) = run(&[&star]);
        check_cover(&[&star], &p, &i, 1_000_000);
    }

    /// Small deterministic generator, enough for tests.
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: i32) -> i32 {
            self.0 = self
                .0
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((self.0 >> 33) % n as u64) as i32
        }
    }

    #[test]
    fn random_star_polygons_with_holes() {
        let mut rng = Rng(7);
        for round in 0..300 {
            let n = 3 + rng.next(60) as usize;
            let ring = |rng: &mut Rng, r0: i32, r1: i32| -> Vec<Pt> {
                (0..n)
                    .map(|k| {
                        let a = k as f64 / n as f64 * std::f64::consts::TAU;
                        let r = f64::from(r0 + rng.next(r1 - r0));
                        [
                            (2000.0 + r * a.cos()).round() as i32,
                            (2000.0 + r * a.sin()).round() as i32,
                        ]
                    })
                    .collect()
            };
            let outer = ring(&mut rng, 1200, 1990);
            let hole = ring(&mut rng, 100, 500);
            let rings: [&[Pt]; 2] = [&outer, &hole];
            let (p, i) = run(&rings);
            if n > 12 {
                assert_eq!(
                    area(&p, &i),
                    ring_area(&outer) - ring_area(&hole),
                    "round {round}"
                );
            }
            if round % 10 == 0 {
                check_cover(&rings, &p, &i, 4000);
            }
        }
    }

    #[test]
    fn random_garbage_terminates_and_never_overlaps() {
        let mut rng = Rng(99);
        for _ in 0..400 {
            let n = 3 + rng.next(24) as usize;
            let ring: Vec<Pt> = (0..n).map(|_| [rng.next(16), rng.next(16)]).collect();
            let (p, i) = run(&[&ring]);
            assert!(area(&p, &i) <= 2 * 16 * 16);
        }
    }

    #[test]
    fn subdivision_keeps_area() {
        let r = [[0, 0], [4096, 0], [4096, 4096], [0, 4096]];
        let (mut p, mut i) = run(&[&r]);
        subdivide(&mut p, &mut i, 512);
        assert_eq!(area(&p, &i), 2 * 4096 * 4096);
        for t in i.chunks(3) {
            for k in 0..3 {
                let (a, b) = (p[t[k] as usize], p[t[(k + 1) % 3] as usize]);
                assert!((a[0] - b[0]).pow(2) + (a[1] - b[1]).pow(2) <= 512 * 512);
            }
        }
    }
}
