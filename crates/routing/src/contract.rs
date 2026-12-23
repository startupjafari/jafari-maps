//! Contraction hierarchies.
//!
//! Vertices are removed in the order of their importance; a shortcut `u → w`
//! replaces a path `u → v → w` unless another path is as good ("witness").
//! Arcs carry the set of avoidable road kinds on them, and a witness counts
//! only if it adds no kind: one hierarchy then answers queries for every
//! combination of `avoid` exactly (Geisberger, Rice, Sanders, Tsotras, 2012).
//! Truck limits work the same way: an arc carries the smallest limits on it,
//! and a witness counts only if every vehicle that fits the shortcut fits the
//! witness too. Limits are kept as numbers of distinct sets; 0 is "none".

use crate::format::{Arc, NONE};
use crate::heap::Labels;
use crate::states::{Base, BaseArc, Rows};
use crate::vehicle::Limits;
use rayon::prelude::*;
use std::collections::HashMap;

#[derive(Clone, Copy, Default)]
struct Dyn {
    to: u32,
    /// As in [`Arc::packed`].
    packed: u32,
    mid: u32,
    /// Original arcs inside.
    hops: u32,
    limit: u32,
}

/// Numbers of distinct limits.
struct Sets {
    list: Vec<Limits>,
    known: HashMap<Limits, u32>,
}

impl Sets {
    fn new(list: &[Limits]) -> Self {
        // Numbers used by the network stay as they are.
        let known = list.iter().copied().zip(0..).collect();
        Self {
            list: list.to_vec(),
            known,
        }
    }

    fn number(&mut self, l: Limits) -> u32 {
        *self.known.entry(l).or_insert_with(|| {
            self.list.push(l);
            self.list.len() as u32 - 1
        })
    }
}

/// Does everything that passes limits `b` pass `a`?
fn wider(sets: &[Limits], a: u32, b: u32) -> bool {
    a == 0 || a == b || sets[a as usize].covers(&sets[b as usize])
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
    fn insert(&mut self, v: u32, d: Dyn, sets: &[Limits]) {
        let dir = Arc::FORWARD | Arc::BACKWARD;
        let same = |o: &Dyn| o.to == d.to && (o.packed ^ d.packed) & dir == 0;
        let covers = |a: Dyn, b: Dyn| {
            a.weight() <= b.weight() && a.kinds() & !b.kinds() == 0 && wider(sets, a.limit, b.limit)
        };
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
    /// In the order of removal; see `row`.
    arcs: Rows<Arc>,
    /// Order of removal to the final number, and back.
    order: Vec<u32>,
    back: Vec<u32>,
    /// State of the base graph to the final number; arcs lead from lower
    /// numbers to higher ones.
    pub number: Vec<u32>,
    /// This many last states are the most important ones.
    pub top: u32,
    /// Meaning of `Arc::limit`.
    pub limits: Vec<Limits>,
    pub shortcuts: usize,
}

impl Contracted {
    pub fn arcs(&self) -> usize {
        self.arcs.items.len()
    }

    /// Arcs of a state, both in final numbers.
    pub fn row(&self, v: u32, out: &mut Vec<Arc>) {
        out.clear();
        let number = |v: u32| self.order[v as usize];
        out.extend(self.arcs.row(self.back[v as usize]).iter().map(|a| Arc {
            to: number(a.to),
            mid: if a.has(Arc::SHORTCUT) {
                number(a.mid)
            } else {
                a.mid
            },
            ..*a
        }));
    }
}

struct Found {
    from: u32,
    to: u32,
    weight: u32,
    kinds: u32,
    hops: u32,
    limit: Limits,
}

/// What the searches of a round share.
struct Round<'a> {
    g: &'a Pool,
    /// Vertices removed in this round: witnesses must not use them.
    gone: &'a [bool],
    sets: &'a [Limits],
}

/// Shortcuts needed to remove `v`.
fn shortcuts(
    r: &Round,
    v: u32,
    settle: usize,
    loops: bool,
    space: &mut Labels,
    out: &mut Vec<Found>,
) {
    let list = r.g.list(v);
    let both = |a: &Dyn, b: &Dyn| match (a.limit, b.limit) {
        (0, 0) => Limits::NONE,
        (x, y) => r.sets[x as usize].and(&r.sets[y as usize]),
    };
    let mut classes: Vec<(u32, Limits)> = Vec::new();
    for a in list.iter().filter(|a| a.is(Arc::BACKWARD) && a.to != v) {
        let onward = || {
            list.iter()
                .filter(|b| b.is(Arc::FORWARD) && b.to != v && (b.to != a.to || loops))
        };
        // One search per distinct set of kinds and limits.
        classes.clear();
        for b in onward() {
            let class = (a.kinds() | b.kinds(), both(a, b));
            if !classes.contains(&class) {
                classes.push(class);
            }
        }
        classes.sort_by_key(|c| c.0);
        for class in &classes {
            let same = |b: &&Dyn| (a.kinds() | b.kinds(), both(a, b)) == *class;
            let max = onward()
                .filter(same)
                .filter(|b| b.to != a.to)
                .map(|b| a.weight() + b.weight())
                .max();
            space.clear();
            if let Some(max) = max {
                witness(r, v, a.to, class, max, settle, space);
            }
            for b in onward().filter(same) {
                let w = a.weight() + b.weight();
                if w > Arc::MAX_WEIGHT || (b.to != a.to && space.dist(b.to) <= w) {
                    continue;
                }
                out.push(Found {
                    from: a.to,
                    to: b.to,
                    weight: w,
                    kinds: class.0,
                    hops: a.hops + b.hops,
                    limit: class.1,
                });
            }
        }
    }
}

fn witness(
    r: &Round,
    v: u32,
    from: u32,
    (kinds, limit): &(u32, Limits),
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
        for a in r.g.list(u) {
            if a.is(Arc::FORWARD)
                && a.kinds() & !kinds == 0
                && a.to != v
                && d + a.weight() <= max
                && !r.gone[a.to as usize]
                && (a.limit == 0 || r.sets[a.limit as usize].covers(limit))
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
    let mut sets = Sets::new(&base.limits);
    let mut g = initial(&base.arcs, &sets.list);
    let mut level = vec![0u32; n];
    let mut gone = vec![false; n];
    let mut done = vec![false; n];
    let mut score = vec![0u32; n];
    let mut rank = vec![NONE; n];
    let mut next_rank = 0u32;
    let mut out = Rows {
        first: Vec::with_capacity(n + 1),
        items: Vec::with_capacity(base.arcs.items.len() * 2),
    };
    let mut left: Vec<u32> = (0..n as u32).collect();
    let mut dirty = left.clone();
    out.first.push(0);
    while !left.is_empty() {
        // Scores of vertices whose surroundings have changed.
        let round = Round {
            g: &g,
            gone: &gone,
            sets: &sets.list,
        };
        let fresh: Vec<u32> = dirty
            .par_iter()
            .with_min_len(64)
            .map_init(
                || (Labels::default(), Vec::new()),
                |(space, found), &v| {
                    found.clear();
                    shortcuts(&round, v, 60, false, space, found);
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
        let round = Round {
            g: &g,
            gone: &gone,
            sets: &sets.list,
        };
        let found: Vec<Vec<Found>> = set
            .par_iter()
            .with_min_len(16)
            .map_init(Labels::default, |space, &v| {
                let mut found = Vec::new();
                shortcuts(&round, v, 1000, loops, space, &mut found);
                found
            })
            .collect();
        dirty.clear();
        for (&v, found) in set.iter().zip(&found) {
            rank[v as usize] = next_rank;
            next_rank += 1;
            flush(g.list(v), &mut out.items);
            out.first.push(out.items.len() as u32);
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
                    limit: sets.number(f.limit),
                };
                g.insert(f.from, d, &sets.list);
                if f.from != f.to {
                    d.to = f.from;
                    d.packed = packed | Arc::BACKWARD;
                    g.insert(f.to, d, &sets.list);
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
    out.items.par_iter_mut().for_each(|a| {
        a.to = rank[a.to as usize];
        if a.has(Arc::SHORTCUT) {
            a.mid = rank[a.mid as usize];
        }
    });
    let shortcuts = out.items.iter().filter(|a| a.has(Arc::SHORTCUT)).count();
    let top = TOP.min(n as u32);
    let order = arrange(&out, top);
    rank.iter_mut().for_each(|r| *r = order[*r as usize]);
    let mut back = vec![0u32; n];
    for (v, i) in order.iter().zip(0..) {
        back[*v as usize] = i;
    }
    Contracted {
        arcs: out,
        order,
        back,
        number: rank,
        top,
        limits: sets.list,
        shortcuts,
    }
}

/// States where long alternatives may meet, see `Search::over_top`.
const TOP: u32 = 1 << 14;

/// New numbers of states given in the order of removal. Any order works in
/// which arcs lead upwards. This one goes through the hierarchy as through a
/// tree, a state right after what lies below it, so that numbers met together
/// are close: they take fewer bytes and share cache lines. The `top` most
/// important states stay together at the end.
fn arrange(arcs: &Rows<Arc>, top: u32) -> Vec<u32> {
    let n = arcs.count() as u32;
    let mut above = vec![0u32; n as usize];
    let mut first = vec![0u32; n as usize + 1];
    for v in 0..n {
        for a in arcs.row(v).iter().filter(|a| a.to != v) {
            above[v as usize] += 1;
            first[a.to as usize + 1] += 1;
        }
    }
    for i in 0..n as usize {
        first[i + 1] += first[i];
    }
    let mut fill = first.clone();
    let mut below = vec![0u32; first[n as usize] as usize];
    for v in 0..n {
        for a in arcs.row(v).iter().filter(|a| a.to != v) {
            below[fill[a.to as usize] as usize] = v;
            fill[a.to as usize] += 1;
        }
    }
    drop(fill);
    let mut order = vec![NONE; n as usize];
    let mut next = n;
    let mut stack: Vec<u32> = (0..n - top).filter(|v| above[*v as usize] == 0).collect();
    let mut freed = Vec::new();
    let mut give = |v: u32, stack: &mut Vec<u32>| {
        next -= 1;
        order[v as usize] = next;
        freed.clear();
        for &u in &below[first[v as usize] as usize..first[v as usize + 1] as usize] {
            above[u as usize] -= 1;
            if above[u as usize] == 0 && u < n - top {
                freed.push(u);
            }
        }
        // `below` is sorted; the least important goes first, having less
        // underneath.
        stack.extend(freed.iter().rev());
    };
    for v in (n - top..n).rev() {
        give(v, &mut stack);
    }
    while let Some(v) = stack.pop() {
        give(v, &mut stack);
    }
    order
}

fn initial(arcs: &Rows<BaseArc>, sets: &[Limits]) -> Pool {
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
                limit: a.limit,
            };
            g.insert(v, d, sets);
            if a.to != v {
                d.to = v;
                d.packed = packed | Arc::BACKWARD;
                g.insert(a.to, d, sets);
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
            o.to == d.to && mids && o.packed ^ d.packed == other && o.limit == d.limit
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
                limit: d.limit,
            }),
        }
    }
}
