//! Contraction hierarchies.
//!
//! Vertices are removed in the order of their importance; a shortcut `u → w`
//! replaces a path `u → v → w` unless another path is as good ("witness").
//! Arcs carry the set of avoidable road kinds on them, and a witness counts
//! only if it adds no kind: one hierarchy then answers queries for every
//! combination of `avoid` exactly (Geisberger, Rice, Sanders, Tsotras, 2012).

use crate::format::{Arc, NONE};
use crate::heap::Labels;
use crate::states::{Base, Rows};
use rayon::prelude::*;

#[derive(Clone, Copy, Default)]
struct Dyn {
    to: u32,
    /// As in [`Arc::packed`].
    packed: u32,
    mid: u32,
    /// Original arcs inside.
    hops: u32,
}

impl Dyn {
    fn weight(self) -> u32 {
        self.packed >> Arc::BITS
    }
    fn kinds(self) -> u32 {
        (self.packed >> Arc::KIND_SHIFT) & 7
    }
    fn is(self, bit: u32) -> bool {
        self.packed & bit != 0
    }
}

/// Adjacency lists in one array. A list that outgrows its place moves to the
/// end; the array is compacted when most of it is garbage.
struct Pool {
    at: Vec<(u32, u32, u32)>, // start, length, capacity
    data: Vec<Dyn>,
    live: usize,
}

impl Pool {
    fn list(&self, v: u32) -> &[Dyn] {
        let (s, n, _) = self.at[v as usize];
        &self.data[s as usize..(s + n) as usize]
    }

    fn push(&mut self, v: u32, d: Dyn) {
        let (s, n, cap) = self.at[v as usize];
        if n == cap {
            let new = self.data.len() as u32;
            let cap = (cap * 2).max(4);
            self.data.extend_from_within(s as usize..(s + n) as usize);
            self.data
                .resize(new as usize + cap as usize, Dyn::default());
            self.at[v as usize] = (new, n, cap);
        }
        let (s, n, _) = self.at[v as usize];
        self.data[(s + n) as usize] = d;
        self.at[v as usize].1 += 1;
        self.live += 1;
    }

    fn retain(&mut self, v: u32, keep: impl Fn(&Dyn) -> bool) {
        let (s, n, cap) = self.at[v as usize];
        let mut m = s;
        for i in s..s + n {
            let d = self.data[i as usize];
            if keep(&d) {
                self.data[m as usize] = d;
                m += 1;
            }
        }
        self.at[v as usize] = (s, m - s, cap);
        self.live -= (n - (m - s)) as usize;
    }

    /// Adds an arc unless a parallel one is as good; drops those it beats.
    fn insert(&mut self, v: u32, d: Dyn) {
        let dir = Arc::FORWARD | Arc::BACKWARD;
        let same = |o: &Dyn| o.to == d.to && (o.packed ^ d.packed) & dir == 0;
        let covers = |a: Dyn, b: Dyn| a.weight() <= b.weight() && a.kinds() & !b.kinds() == 0;
        if self.list(v).iter().any(|o| same(o) && covers(*o, d)) {
            return;
        }
        if self.list(v).iter().any(|o| same(o) && covers(d, *o)) {
            self.retain(v, |o| !(same(o) && covers(d, *o)));
        }
        self.push(v, d);
    }

    fn clear(&mut self, v: u32) {
        self.live -= self.at[v as usize].1 as usize;
        self.at[v as usize] = (0, 0, 0);
    }

    fn compact(&mut self) {
        if self.data.len() < 1 << 20 || self.live * 3 > self.data.len() {
            return;
        }
        let mut data = Vec::with_capacity(self.live + self.live / 4);
        for at in &mut self.at {
            let (s, n, _) = *at;
            let new = data.len() as u32;
            data.extend_from_slice(&self.data[s as usize..(s + n) as usize]);
            *at = (new, n, n);
        }
        self.data = data;
    }
}

pub struct Contracted {
    pub index: Vec<u32>,
    pub arcs: Vec<Arc>,
    /// Old state to new state; new numbers grow with importance.
    pub rank: Vec<u32>,
    pub shortcuts: usize,
}

struct Found {
    from: u32,
    to: u32,
    weight: u32,
    kinds: u32,
    hops: u32,
}

/// Shortcuts needed to remove `v`. Vertices with `gone` set are not used by
/// witnesses: they are removed in the same round.
fn shortcuts(
    g: &Pool,
    gone: &[bool],
    v: u32,
    settle: usize,
    loops: bool,
    space: &mut Labels,
    out: &mut Vec<Found>,
) {
    let list = g.list(v);
    for a in list.iter().filter(|a| a.is(Arc::BACKWARD) && a.to != v) {
        for avoid_set in 0..8u32 {
            // One search per distinct set of kinds.
            let mut max = 0;
            let mut targets = 0;
            for b in list.iter().filter(|b| b.is(Arc::FORWARD) && b.to != v) {
                if a.kinds() | b.kinds() == avoid_set && (b.to != a.to || loops) {
                    if b.to != a.to {
                        max = max.max(a.weight() + b.weight());
                    }
                    targets += 1;
                }
            }
            if targets == 0 {
                continue;
            }
            space.clear();
            if max > 0 {
                witness(g, gone, v, a.to, avoid_set, max, settle, space);
            }
            for b in list.iter().filter(|b| b.is(Arc::FORWARD) && b.to != v) {
                if a.kinds() | b.kinds() != avoid_set || (b.to == a.to && !loops) {
                    continue;
                }
                let w = a.weight() + b.weight();
                if w > Arc::MAX_WEIGHT || (b.to != a.to && space.dist(b.to) <= w) {
                    continue;
                }
                out.push(Found {
                    from: a.to,
                    to: b.to,
                    weight: w,
                    kinds: avoid_set,
                    hops: a.hops + b.hops,
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn witness(
    g: &Pool,
    gone: &[bool],
    v: u32,
    from: u32,
    kinds: u32,
    max: u32,
    settle: usize,
    space: &mut Labels,
) {
    space.improve(from, 0, NONE, NONE);
    let mut settled = 0;
    while let Some((label, d)) = space.pop() {
        if d > max || settled >= settle {
            break;
        }
        settled += 1;
        let u = space.get(label).node;
        for a in g.list(u) {
            if a.is(Arc::FORWARD)
                && a.kinds() & !kinds == 0
                && a.to != v
                && d + a.weight() <= max
                && !gone[a.to as usize]
            {
                space.improve(a.to, d + a.weight(), label, NONE);
            }
        }
    }
}

/// Low values go first.
fn priority(g: &Pool, v: u32, level: u32, found: &[Found]) -> u32 {
    let (mut arcs, mut hops) = (0u32, 0u32);
    for a in g.list(v).iter().filter(|a| a.to != v) {
        arcs += 1;
        hops += a.hops;
    }
    let real = || found.iter().filter(|f| f.from != f.to);
    let added = real().count() as u32;
    let added_hops: u32 = real().map(|f| f.hops).sum();
    level * 1000 + 1000 * added / arcs.max(1) + 1000 * added_hops / hops.max(1)
}

/// Mixes the number so that ties do not follow the map.
fn scramble(v: u32) -> u32 {
    let mut x = v.wrapping_mul(0x9e37_79b9);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85eb_ca6b);
    x ^ (x >> 13)
}

/// `loops`: keep the best cycle through a vertex even if the vertex is its
/// most important one; needed when start and finish share a segment.
pub fn contract(base: &Base, loops: bool, progress: &(dyn Fn(f32) + Sync)) -> Contracted {
    let n = base.arcs.count();
    let mut g = initial(&base.arcs);
    let mut level = vec![0u32; n];
    let mut gone = vec![false; n];
    let mut done = vec![false; n];
    let mut score = vec![0u32; n];
    let mut rank = vec![NONE; n];
    let mut next_rank = 0u32;
    let mut out: Vec<Arc> = Vec::with_capacity(base.arcs.items.len() * 2);
    let mut counts: Vec<u32> = Vec::with_capacity(n + 1);
    let mut left: Vec<u32> = (0..n as u32).collect();
    let mut dirty = left.clone();
    counts.push(0);
    while !left.is_empty() {
        // Scores of vertices whose surroundings have changed.
        let fresh: Vec<u32> = dirty
            .par_iter()
            .with_min_len(64)
            .map_init(
                || (Labels::default(), Vec::new()),
                |(space, found), &v| {
                    found.clear();
                    shortcuts(&g, &gone, v, 60, false, space, found);
                    priority(&g, v, level[v as usize], found)
                },
            )
            .collect();
        for (v, s) in dirty.iter().zip(fresh) {
            score[*v as usize] = s;
        }
        // An independent set of local minima can go at once.
        let key = |v: u32| (score[v as usize], scramble(v), v);
        let set: Vec<u32> = left
            .par_iter()
            .copied()
            .filter(|&v| {
                let k = key(v);
                g.list(v).iter().all(|a| a.to == v || k < key(a.to))
            })
            .collect();
        for &v in &set {
            gone[v as usize] = true;
        }
        let found: Vec<Vec<Found>> = set
            .par_iter()
            .with_min_len(16)
            .map_init(Labels::default, |space, &v| {
                let mut found = Vec::new();
                shortcuts(&g, &gone, v, 1000, loops, space, &mut found);
                found
            })
            .collect();
        dirty.clear();
        for (&v, found) in set.iter().zip(&found) {
            rank[v as usize] = next_rank;
            next_rank += 1;
            flush(g.list(v), &mut out);
            counts.push(out.len() as u32);
            let around: Vec<u32> = g.list(v).iter().map(|a| a.to).filter(|u| *u != v).collect();
            for u in around {
                g.retain(u, |a| a.to != v);
                level[u as usize] = level[u as usize].max(level[v as usize] + 1);
                dirty.push(u);
            }
            g.clear(v);
            done[v as usize] = true;
            for f in found {
                let packed = f.weight << Arc::BITS | f.kinds << Arc::KIND_SHIFT | Arc::SHORTCUT;
                let mut d = Dyn {
                    to: f.to,
                    packed: packed | Arc::FORWARD,
                    mid: v,
                    hops: f.hops,
                };
                g.insert(f.from, d);
                if f.from != f.to {
                    d.to = f.from;
                    d.packed = packed | Arc::BACKWARD;
                    g.insert(f.to, d);
                }
            }
        }
        dirty.sort_unstable();
        dirty.dedup();
        left.retain(|v| !done[*v as usize]);
        g.compact();
        progress(1.0 - left.len() as f32 / n as f32);
    }
    drop(g);
    out.par_iter_mut().for_each(|a| {
        a.to = rank[a.to as usize];
        if a.has(Arc::SHORTCUT) {
            a.mid = rank[a.mid as usize];
        }
    });
    let shortcuts = out.iter().filter(|a| a.has(Arc::SHORTCUT)).count();
    Contracted {
        index: counts,
        arcs: out,
        rank,
        shortcuts,
    }
}

fn initial(arcs: &Rows<crate::states::BaseArc>) -> Pool {
    let n = arcs.count();
    let mut size = vec![0u32; n];
    for v in 0..n as u32 {
        for a in arcs.row(v) {
            size[v as usize] += 1;
            size[a.to as usize] += u32::from(a.to != v);
        }
    }
    let mut at = Vec::with_capacity(n);
    let mut total = 0u32;
    for s in size {
        at.push((total, 0, s));
        total += s;
    }
    let mut g = Pool {
        at,
        data: vec![Dyn::default(); total as usize],
        live: 0,
    };
    for v in 0..n as u32 {
        for a in arcs.row(v) {
            let packed = a.weight.min(Arc::MAX_WEIGHT) << Arc::BITS | a.kinds << Arc::KIND_SHIFT;
            let mut d = Dyn {
                to: a.to,
                packed: packed | Arc::FORWARD,
                mid: a.segment,
                hops: 1,
            };
            g.insert(v, d);
            if a.to != v {
                d.to = v;
                d.packed = packed | Arc::BACKWARD;
                g.insert(a.to, d);
            }
        }
    }
    g
}

/// Writes the arcs of a removed vertex; two directions of the same thing
/// share one record.
fn flush(list: &[Dyn], out: &mut Vec<Arc>) {
    let from = out.len();
    for d in list {
        let other = Arc::FORWARD | Arc::BACKWARD;
        let twin = out[from..].iter_mut().find(|o| {
            let mids = if d.is(Arc::SHORTCUT) {
                o.mid == d.mid
            } else {
                o.mid != NONE && o.mid ^ 1 == d.mid
            };
            o.to == d.to && mids && o.packed ^ d.packed == other
        });
        match twin {
            Some(o) => {
                // The segment is the one travelled forward.
                if !d.is(Arc::SHORTCUT) && d.is(Arc::FORWARD) {
                    o.mid = d.mid;
                }
                o.packed |= other;
            }
            None => out.push(Arc {
                to: d.to,
                packed: d.packed,
                mid: d.mid,
            }),
        }
    }
}
