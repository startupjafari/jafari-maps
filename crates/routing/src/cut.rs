//! Cuts the road network into cells with few roads between them.
//!
//! Every cut is a minimum cut between the quarters of the junctions that are
//! the farthest apart in one of four directions ("inertial flow": A. Schild,
//! C. Sommer, On Balanced Separators in Road Networks, SEA 2015). Rivers,
//! railways and empty land are found without knowing about them.
//!
//! The quarters end at round coordinates, so a few new streets do not move
//! them, and a cut depends only on the roads near it: most cells of the next
//! edition of a map are the same.

use rayon::prelude::*;

/// Most junctions in the smallest cells, and how much larger those of every
/// further level are.
#[derive(Clone, Copy)]
pub struct Sizes {
    pub smallest: usize,
    pub growth: usize,
}

pub const SIZES: Sizes = Sizes {
    smallest: 128,
    growth: 16,
};
pub const LEVELS: usize = 6;
/// Between these parts of the junctions on each side is the line behind which
/// nothing is cut apart.
const SIDE: [f64; 2] = [0.2, 0.3];

const NONE: u32 = u32::MAX;

/// Cells of all levels. Cells of a level follow one another and never cross a
/// border of a higher level.
#[derive(Default)]
pub struct Cells {
    /// Junctions, cell after cell.
    pub order: Vec<u32>,
    /// Size of every smallest cell.
    pub sizes: Vec<u32>,
    /// By level from the second one: the first smallest cell of every cell.
    pub starts: [Vec<u32>; LEVELS - 1],
}

impl Cells {
    fn add(&mut self, o: Self) {
        let base = self.sizes.len() as u32;
        self.order.extend(o.order);
        self.sizes.extend(o.sizes);
        for (a, b) in self.starts.iter_mut().zip(o.starts) {
            a.extend(b.into_iter().map(|v| v + base));
        }
    }
}

impl Sizes {
    fn most(self, level: usize) -> usize {
        self.smallest * self.growth.pow(level as u32)
    }
}

/// A part of the network with numbers of its own.
struct Part {
    /// Numbers in the whole network, ascending.
    nodes: Vec<u32>,
    first: Vec<u32>,
    to: Vec<u32>,
}

impl Part {
    fn new(nodes: Vec<u32>, edges: &[[u32; 2]]) -> Self {
        let mut first = vec![0u32; nodes.len() + 1];
        for v in edges.iter().flatten() {
            first[*v as usize + 1] += 1;
        }
        for i in 1..first.len() {
            first[i] += first[i - 1];
        }
        let mut fill = first.clone();
        let mut to = vec![0; edges.len() * 2];
        for &[a, b] in edges {
            for (a, b) in [(a, b), (b, a)] {
                to[fill[a as usize] as usize] = b;
                fill[a as usize] += 1;
            }
        }
        Self { nodes, first, to }
    }

    fn arcs(&self, v: u32) -> std::ops::Range<usize> {
        self.first[v as usize] as usize..self.first[v as usize + 1] as usize
    }

    /// The other direction of every arc.
    fn twins(&self) -> Vec<u32> {
        let mut fill: Vec<u32> = self.first.clone();
        let mut out = vec![0; self.to.len()];
        // Lists of the neighbours are ascending in the number of the owner,
        // so arcs meet their twins in the same order on both sides.
        let mut order: Vec<u32> = vec![0; self.to.len()];
        for v in 0..self.nodes.len() as u32 {
            for a in self.arcs(v) {
                let u = self.to[a] as usize;
                order[fill[u] as usize] = a as u32;
                fill[u] += 1;
            }
        }
        // `order` lists for every junction the arcs that come to it, sorted by
        // owner; pair them with its own arcs sorted by the other end.
        let mut own: Vec<u32> = Vec::new();
        for v in 0..self.nodes.len() as u32 {
            own.clear();
            own.extend(self.arcs(v).map(|a| a as u32));
            own.sort_by_key(|a| self.to[*a as usize]);
            for (a, come) in own.iter().zip(&order[self.arcs(v)]) {
                out[*a as usize] = *come;
            }
        }
        out
    }

    /// The junctions of each side with the roads inside it.
    fn divide(self, left: &[bool]) -> [Self; 2] {
        let mut number = vec![0u32; self.nodes.len()];
        let mut nodes = [Vec::new(), Vec::new()];
        for (v, n) in self.nodes.iter().enumerate() {
            let side = &mut nodes[usize::from(!left[v])];
            number[v] = side.len() as u32;
            side.push(*n);
        }
        let sides = [true, false].map(|own| {
            let (mut first, mut to) = (vec![0u32], Vec::new());
            for v in 0..left.len() as u32 {
                if left[v as usize] != own {
                    continue;
                }
                let near = self.to[self.arcs(v)].iter();
                to.extend(
                    near.filter(|u| left[**u as usize] == own)
                        .map(|u| number[*u as usize]),
                );
                first.push(to.len() as u32);
            }
            (first, to)
        });
        let [a, b] = nodes;
        let [(fa, ta), (fb, tb)] = sides;
        [
            Self {
                nodes: a,
                first: fa,
                to: ta,
            },
            Self {
                nodes: b,
                first: fb,
                to: tb,
            },
        ]
    }
}

/// Maximum flow between two sets, one unit per road. Which flow is found does
/// not matter: the cuts nearest to the source and to the sink are the same for
/// all of them (L. Ford, D. Fulkerson).
struct Flow<'a> {
    g: &'a Part,
    twins: &'a [u32],
    /// By arc: 1 — used, -1 — used the other way.
    used: Vec<i8>,
    /// 1 — source, 2 — sink.
    kind: Vec<u8>,
    /// Steps to the sink while nothing is used.
    ahead: Vec<u32>,
    /// Was the junction reached in this round?
    seen: Vec<bool>,
    next: Vec<u32>,
    queue: Vec<u32>,
}

impl Flow<'_> {
    fn free(&self, arc: usize) -> bool {
        self.used[arc] < 1
    }

    fn look_ahead(&mut self) {
        self.ahead.fill(NONE);
        self.queue.clear();
        for v in 0..self.kind.len() as u32 {
            if self.kind[v as usize] == 2 {
                self.ahead[v as usize] = 0;
                self.queue.push(v);
            }
        }
        let mut i = 0;
        while let Some(&v) = self.queue.get(i) {
            i += 1;
            let d = self.ahead[v as usize] + 1;
            for a in self.g.arcs(v) {
                let u = self.g.to[a];
                if self.ahead[u as usize] == NONE {
                    self.ahead[u as usize] = d;
                    if self.kind[u as usize] == 0 {
                        self.queue.push(u);
                    }
                }
            }
        }
    }

    /// One more path to the sink, straight ahead where that is possible.
    /// Junctions that were seen in this round lead nowhere or are on a path,
    /// so a round looks at every road once.
    fn push(&mut self, from: u32, path: &mut Vec<u32>) -> bool {
        path.clear();
        let mut v = from;
        loop {
            if self.kind[v as usize] == 2 {
                for &a in &*path {
                    self.used[a as usize] += 1;
                    self.used[self.twins[a as usize] as usize] -= 1;
                    // Another path may pass here.
                    let u = self.g.to[a as usize] as usize;
                    (self.seen[u], self.next[u]) = (false, 0);
                }
                return true;
            }
            // First the roads that lead nearer to the sink, then the others.
            let arcs = self.g.arcs(v);
            let count = arcs.len() as u32;
            let mut i = self.next[v as usize];
            let mut found = None;
            while i < count * 2 {
                let a = arcs.start + (i % count) as usize;
                let u = self.g.to[a] as usize;
                i += 1;
                let nearer = self.ahead[u] < self.ahead[v as usize];
                if !self.seen[u] && nearer == (i <= count) && self.used[a] < 1 {
                    found = Some((a, u));
                    break;
                }
            }
            self.next[v as usize] = i;
            match found {
                Some((a, u)) => {
                    // Several paths may end in the same place.
                    self.seen[u] = self.kind[u] != 2;
                    path.push(a as u32);
                    v = u as u32;
                }
                None => {
                    let Some(a) = path.pop() else { return false };
                    v = self.g.to[self.twins[a as usize] as usize];
                }
            }
        }
    }

    /// The size of the cut, `None` when it is not below `limit`. After it
    /// `seen` is the side of the source of the cut nearest to it.
    fn run(&mut self, limit: usize) -> Option<usize> {
        self.look_ahead();
        let mut total = 0;
        let mut path = Vec::new();
        loop {
            let before = total;
            for (s, k) in self.seen.iter_mut().zip(&self.kind) {
                *s = *k == 1;
            }
            self.next.fill(0);
            for v in 0..self.kind.len() as u32 {
                if self.kind[v as usize] == 1 {
                    while self.push(v, &mut path) {
                        total += 1;
                        if total >= limit {
                            return None;
                        }
                    }
                }
            }
            if total == before {
                return Some(total);
            }
        }
    }

    /// Junctions on the side of the sink of the cut nearest to it.
    fn behind(&mut self) -> Vec<bool> {
        let mut seen: Vec<bool> = self.kind.iter().map(|k| *k == 2).collect();
        self.queue.clear();
        self.queue
            .extend((0..seen.len() as u32).filter(|v| seen[*v as usize]));
        while let Some(v) = self.queue.pop() {
            for a in self.g.arcs(v) {
                let u = self.g.to[a] as usize;
                if !seen[u] && self.free(self.twins[a] as usize) {
                    seen[u] = true;
                    self.queue.push(u as u32);
                }
            }
        }
        seen
    }
}

/// The roundest number above `a` and not above `b`.
fn roundest(a: i64, b: i64) -> i64 {
    (0..62)
        .rev()
        .map(|k| b >> k << k)
        .find(|v| *v > a)
        .unwrap_or(b)
}

/// Which junctions go to the first side.
fn bisect(g: &Part, places: &[[i32; 2]]) -> Vec<bool> {
    let n = g.nodes.len();
    let twins = g.twins();
    let middle = places[g.nodes[n / 2] as usize][1];
    let narrow = (f64::from(middle) / 1e7).round().to_radians().cos();
    let part = |p: f64| ((n as f64 * p) as usize).clamp(1, n / 2) - 1;
    let parts = SIDE.map(part);
    let mut flow = Flow {
        g,
        twins: &twins,
        used: vec![0; g.to.len()],
        kind: vec![0; n],
        ahead: vec![0; n],
        seen: vec![false; n],
        next: vec![0; n],
        queue: Vec::new(),
    };
    let mut best: Option<(usize, usize, Vec<bool>)> = None;
    for [a, b] in [[1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, -1.0]] {
        let mut along: Vec<(i64, u32)> = g
            .nodes
            .iter()
            .zip(0..)
            .map(|(v, i)| {
                let [x, y] = places[*v as usize];
                (
                    (a * f64::from(x) * narrow + b * f64::from(y)) as i64,
                    i as u32,
                )
            })
            .collect();
        flow.used.fill(0);
        flow.kind.fill(0);
        let mut at = |i: usize| along.select_nth_unstable(i).1.0;
        let low = roundest(at(parts[0]) - 1, at(parts[1]));
        let high = roundest(at(n - 1 - parts[1]) - 1, at(n - 1 - parts[0]));
        if low >= high {
            continue; // Too many of them in one place.
        }
        for (d, v) in &along {
            flow.kind[*v as usize] = match d {
                d if *d <= low => 1,
                d if *d >= high => 2,
                _ => 0,
            };
        }
        drop(along);
        // An equal cut may still be a better balanced one.
        let limit = best.as_ref().map_or(usize::MAX, |b| b.0 + 1);
        let Some(cut) = flow.run(limit) else { continue };
        let near = flow.seen.clone();
        let far: Vec<bool> = flow.behind().iter().map(|s| !s).collect();
        for side in [near, far] {
            let size = side.iter().filter(|s| **s).count();
            let least = size.min(n - size);
            if best
                .as_ref()
                .is_none_or(|b| (cut, n - least) < (b.0, n - b.1))
            {
                best = Some((cut, least, side));
            }
        }
    }
    let mut side = best.map_or_else(|| (0..n).map(|i| i < n / 2).collect(), |b| b.2);
    // The first junction is in the first part.
    if !side[0] {
        side.iter_mut().for_each(|s| *s = !*s);
    }
    side
}

fn cells(g: Part, places: &[[i32; 2]], parent: usize, sizes: Sizes) -> Cells {
    let n = g.nodes.len();
    let mut out = Cells::default();
    for (level, s) in out.starts.iter_mut().enumerate() {
        let most = sizes.most(level + 1);
        if n <= most && parent > most {
            s.push(0);
        }
    }
    if n <= sizes.smallest {
        out.sizes.push(n as u32);
        out.order = g.nodes;
        return out;
    }
    let side = bisect(&g, places);
    let [a, b] = g.divide(&side);
    drop(side);
    let (a, b) = rayon::join(|| cells(a, places, n, sizes), || cells(b, places, n, sizes));
    out.add(a);
    out.add(b);
    out
}

/// `edges` join junctions given by `places`, which are in the order of a
/// space-filling curve.
pub fn cut(places: &[[i32; 2]], mut edges: Vec<[u32; 2]>, sizes: Sizes) -> Cells {
    edges.retain(|e| e[0] != e[1]);
    edges.par_sort_unstable();
    let g = Part::new((0..places.len() as u32).collect(), &edges);
    drop(edges);
    cells(g, places, usize::MAX, sizes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_river_is_found() {
        // Two dense towns of 20 by 20 with two bridges between them.
        let mut places = Vec::new();
        let mut edges = Vec::new();
        for town in 0..2 {
            for i in 0..400 {
                let (x, y) = (i % 20, i / 20);
                places.push([(x + town * 25) * 1000, y * 1000]);
                let v = (town * 400 + i) as u32;
                if x > 0 {
                    edges.push([v - 1, v]);
                }
                if y > 0 {
                    edges.push([v - 20, v]);
                }
            }
        }
        edges.extend([[19, 400], [399, 780]]);
        let g = Part::new((0..800).collect(), &edges);
        let side = bisect(&g, &places);
        assert!((0..800).all(|v| side[v] == (v < 400)));

        let c = cut(&places, edges, SIZES);
        let mut all = c.order.clone();
        all.sort_unstable();
        assert!(all.into_iter().eq(0..800));
        assert!(
            c.sizes
                .iter()
                .all(|s| *s as usize <= SIZES.smallest && *s > 0)
        );
        assert_eq!(c.sizes.iter().sum::<u32>(), 800);
        assert!(c.starts.iter().all(|s| s[..] == [0]));
    }

    #[test]
    fn separate_and_parallel_roads() {
        let places: Vec<[i32; 2]> = (0..1000).map(|i| [i * 10, i % 3]).collect();
        // Only some are connected, some twice, some to themselves.
        let edges = (0..500).flat_map(|i| [[i, i + 1], [i + 1, i], [i, i]]);
        let c = cut(&places, edges.collect(), SIZES);
        assert_eq!(c.order.len(), 1000);
    }

    /// One path after another by the shortest way, as in a textbook.
    fn plain(g: &Part, twins: &[u32], kind: &[u8]) -> (usize, Vec<bool>, Vec<bool>) {
        let mut used = vec![0i8; g.to.len()];
        let mut total = 0;
        let spread = |used: &[i8], from: u8| {
            let mut by: Vec<Option<usize>> = vec![None; kind.len()];
            let mut seen: Vec<bool> = kind.iter().map(|k| *k == from).collect();
            let mut queue: Vec<usize> = (0..kind.len()).filter(|v| seen[*v]).collect();
            let mut i = 0;
            while i < queue.len() {
                for a in g.arcs(queue[i] as u32) {
                    let u = g.to[a] as usize;
                    let arc = if from == 1 { a } else { twins[a] as usize };
                    if !seen[u] && used[arc] < 1 {
                        (seen[u], by[u]) = (true, Some(a));
                        queue.push(u);
                    }
                }
                i += 1;
            }
            (seen, by)
        };
        loop {
            let (seen, by) = spread(&used, 1);
            let Some(mut v) = (0..kind.len()).find(|v| kind[*v] == 2 && seen[*v]) else {
                return (total, seen, spread(&used, 2).0);
            };
            while let Some(a) = by[v] {
                used[a] += 1;
                used[twins[a] as usize] -= 1;
                v = g.to[twins[a] as usize] as usize;
            }
            total += 1;
        }
    }

    #[test]
    fn cuts_are_the_smallest_ones_nearest_to_both_ends() {
        let mut x = 1u64;
        let mut random = |n: u32| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            (x % u64::from(n)) as u32
        };
        for round in 0..300 {
            let n = 10 + random(120);
            // Streets of a town with holes, and a few roads across it.
            let wide = 3 + random(8);
            let mut edges = Vec::new();
            for v in 0..n {
                for u in [v + 1, v + wide] {
                    if u < n && random(5) > 0 {
                        edges.push([v, u]);
                    }
                }
                if random(12) == 0 {
                    let u = random(n);
                    edges.push([v.min(u), v.max(u)]);
                }
            }
            edges.retain(|e| e[0] != e[1]);
            edges.sort_unstable();
            let g = Part::new((0..n).collect(), &edges);
            let twins = g.twins();
            let kind: Vec<u8> = (0..n)
                .map(|v| match v {
                    v if v < n / 4 => 1,
                    v if v >= n - n / 4 => 2,
                    _ => 0,
                })
                .collect();
            let size = n as usize;
            let mut flow = Flow {
                g: &g,
                twins: &twins,
                used: vec![0; g.to.len()],
                kind: kind.clone(),
                ahead: vec![0; size],
                seen: vec![false; size],
                next: vec![0; size],
                queue: Vec::new(),
            };
            let (total, near, far) = plain(&g, &twins, &kind);
            assert_eq!(flow.run(usize::MAX), Some(total), "{round}");
            assert_eq!(flow.seen, near, "{round}");
            assert_eq!(flow.behind(), far, "{round}");
            flow.used.fill(0);
            assert_eq!(flow.run(total + 1), Some(total));
            flow.used.fill(0);
            let none = (total == 0).then_some(0);
            assert_eq!(flow.run(total), none);
        }
    }
}
