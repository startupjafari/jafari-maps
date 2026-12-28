//! Searches in a contraction hierarchy, which files up to 0.3 have: the
//! shortest path, its expansion to road segments, and alternatives. Files that
//! are written now have cells instead, see `over.rs`.

use crate::cancel::Cancel;
use crate::format::{Arc, Damaged, Hierarchy, NONE, View};
use crate::heap::Labels;
use crate::vehicle::Limits;
use std::collections::{HashMap, HashSet};

/// Working memory of a request.
#[derive(Default)]
pub struct Space {
    pub forward: Labels,
    pub backward: Labels,
    pub checks: [Labels; 2],
    pub inner: Labels,
    top: Vec<[Reach; 2]>,
}

/// Why a search has no answer at all.
#[derive(Debug)]
pub enum Halt {
    Damaged,
    Stopped,
}

impl From<Damaged> for Halt {
    fn from(_: Damaged) -> Self {
        Self::Damaged
    }
}

/// A state where a search begins, with the cost already spent there.
pub type Seed = (u32, u32);

/// One original arc of a path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hop {
    pub from: u32,
    pub to: u32,
    /// Directed segment, or [`NONE`].
    pub segment: u32,
    pub weight: u32,
}

#[derive(Clone, Debug)]
pub struct Path {
    /// First state: tells which seed was used.
    pub first: u32,
    pub last: u32,
    /// Includes the costs of both seeds.
    pub cost: u32,
    pub hops: Vec<Hop>,
}

struct Meeting {
    state: u32,
    cost: u32,
    /// Which arc of the state is used when the path returns to it.
    cycle: Option<u32>,
}

/// How a state of the top is reached from the start (or reaches the finish).
#[derive(Clone, Copy)]
struct Reach {
    dist: u32,
    /// The state before (after) it, or [`NONE`]: then see the label.
    next: u32,
    /// Number of the arc, stored at this state.
    arc: u32,
    /// Cost of the part shared with the best path at that end.
    shared: u32,
}

/// Alternatives may be this much longer than the best route.
pub const STRETCH: f64 = 1.3;
/// ... may share this much of it,
pub const SHARE: f64 = 0.72;
/// ... and must be shortest paths themselves over this part of its length on
/// both sides of the point where they were found.
const LOCAL: f64 = 0.2;
/// Candidates expanded per request.
const TRIES: usize = 40;
/// ... and among those found over the top, where a try takes longer.
const LONG_TRIES: usize = 48;
/// There the part that differs from the best route may be this much longer
/// than what it replaces.
const DETOUR: f64 = 1.75;
/// Side of the squares that tell one corridor from another: this part of the
/// size of the best route.
const SQUARES: i64 = 24;
/// Trips from this many road segments on are long.
pub const LONG: usize = 400;
/// The clock is read once in this many steps.
pub const PATIENCE: usize = 64;

/// More hops than any real route has; damaged files may loop.
const MAX_HOPS: usize = 1 << 22;

pub struct Search<'a> {
    pub graph: Hierarchy<'a>,
    /// Road kinds not to use, see `Seg::kinds`.
    pub avoid: u32,
    /// Keys are junctions and not directed segments.
    pub by_junction: bool,
    /// Whether the vehicle fits, by the number of limits; 0 always does.
    pub fits: &'a [bool],
    pub view: View<'a>,
    pub cancel: &'a Cancel,
}

fn stretched(cost: u32) -> u32 {
    (f64::from(cost) * STRETCH) as u32
}

/// Segments travelled more than once, in either direction.
pub fn repeated(p: &Path) -> impl Iterator<Item = u32> {
    let mut seen = HashSet::new();
    p.hops
        .iter()
        .filter(|h| h.segment != NONE)
        .map(|h| h.segment / 2)
        .filter(move |s| !seen.insert(*s))
}

impl Search<'_> {
    fn usable(&self, a: &Arc) -> bool {
        a.kinds() & self.avoid == 0
            && (a.limit == 0 || self.fits.get(a.limit as usize) == Some(&true))
    }

    fn patience(&self, steps: &mut usize) -> Result<(), Halt> {
        *steps += 1;
        if steps.is_multiple_of(PATIENCE) && self.cancel.is_cancelled() {
            return Err(Halt::Stopped);
        }
        Ok(())
    }

    /// Bidirectional upward search. `cycle_at`: start and finish are the same
    /// state with the finish behind, so standing still is not an answer.
    fn meet(
        &self,
        [fwd, bwd]: [&mut Labels; 2],
        from: &[Seed],
        to: &[Seed],
        cycle_at: Option<u32>,
        wide: bool,
    ) -> Result<Option<Meeting>, Halt> {
        fwd.clear();
        bwd.clear();
        for &(s, c) in from {
            fwd.improve(s, c, NONE, NONE);
        }
        for &(s, c) in to {
            bwd.improve(s, c, NONE, NONE);
        }
        let mut best: Option<Meeting> = None;
        let mut arcs = Vec::new();
        let mut steps = 0;
        if let Some(s) = cycle_at {
            self.graph.arcs_of(s, &mut arcs)?;
            for (a, i) in arcs.iter().zip(0..) {
                if a.to == s && a.has(Arc::FORWARD) && self.usable(a) {
                    let cost = fwd
                        .dist(s)
                        .saturating_add(bwd.dist(s))
                        .saturating_add(a.weight());
                    if best.as_ref().is_none_or(|b| cost < b.cost) {
                        best = Some(Meeting {
                            state: s,
                            cost,
                            cycle: Some(i),
                        });
                    }
                }
            }
        }
        loop {
            self.patience(&mut steps)?;
            let limit = best
                .as_ref()
                .map_or(u32::MAX, |b| if wide { stretched(b.cost) } else { b.cost });
            let (f, b) = (
                fwd.peek().filter(|d| *d < limit),
                bwd.peek().filter(|d| *d < limit),
            );
            let forward = match (f, b) {
                (None, None) => return Ok(best),
                (Some(f), Some(b)) => f <= b,
                (f, _) => f.is_some(),
            };
            let (own, other, out, back) = if forward {
                (&mut *fwd, &*bwd, Arc::FORWARD, Arc::BACKWARD)
            } else {
                (&mut *bwd, &*fwd, Arc::BACKWARD, Arc::FORWARD)
            };
            let Some((label, d)) = own.pop() else {
                return Ok(best);
            };
            let l = own.get(label);
            let u = l.node;
            if let Some(o) = other.find(u) {
                let o = other.get(o);
                let still = cycle_at == Some(u) && l.parent == NONE && o.parent == NONE;
                let cost = d.saturating_add(o.dist);
                if !still && best.as_ref().is_none_or(|b| cost < b.cost) {
                    best = Some(Meeting {
                        state: u,
                        cost,
                        cycle: None,
                    });
                }
            }
            self.graph.arcs_of(u, &mut arcs)?;
            // A shorter way here through a higher state means that no
            // shortest path goes up from here ("stall on demand").
            if !wide
                && arcs
                    .iter()
                    .filter(|a| a.has(back) && self.usable(a))
                    .any(|a| own.dist(a.to).saturating_add(a.weight()) < d)
            {
                continue;
            }
            for (a, i) in arcs.iter().zip(0..) {
                if a.has(out) && self.usable(a) && a.to != u {
                    own.improve(a.to, d.saturating_add(a.weight()), label, i);
                }
            }
        }
    }

    pub fn shortest(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        cycle_at: Option<u32>,
    ) -> Result<Option<Path>, Halt> {
        let sides = [&mut space.forward, &mut space.backward];
        match self.meet(sides, from, to, cycle_at, false)? {
            Some(m) => self.path(space, &m).map(|p| Some(p.0)),
            None => Ok(None),
        }
    }

    /// Cost only; used for checks.
    fn check(&self, sides: &mut [Labels; 2], from: u32, to: u32) -> Result<Option<u32>, Halt> {
        let [f, b] = sides;
        let m = self.meet([f, b], &[(from, 0)], &[(to, 0)], None, false)?;
        Ok(m.map(|m| m.cost))
    }

    /// The path through a meeting state, and how many of its hops precede it.
    fn path(&self, space: &Space, m: &Meeting) -> Result<(Path, usize), Halt> {
        let mut hops = Vec::new();
        let (Some(f), Some(b)) = (space.forward.find(m.state), space.backward.find(m.state)) else {
            return Err(Halt::Damaged);
        };
        let first = self.climb(&space.forward, f, &mut hops)?;
        let middle = hops.len();
        if let Some(arc) = m.cycle {
            self.expand((m.state, arc), m.state, m.state, false, &mut hops)?;
        }
        let last = self.descend(&space.backward, b, &mut hops)?;
        Ok((
            Path {
                first,
                last,
                cost: m.cost,
                hops,
            },
            middle,
        ))
    }

    /// From the start to a label of the forward search; returns the start.
    fn climb(&self, labels: &Labels, label: u32, hops: &mut Vec<Hop>) -> Result<u32, Halt> {
        let mut up = vec![labels.get(label)];
        while let Some(l) = up.last()
            && l.parent != NONE
        {
            up.push(labels.get(l.parent));
        }
        for w in up.windows(2).rev() {
            self.expand((w[1].node, w[0].via), w[1].node, w[0].node, false, hops)?;
        }
        Ok(up[up.len() - 1].node)
    }

    /// From a label of the backward search to the finish.
    fn descend(&self, labels: &Labels, label: u32, hops: &mut Vec<Hop>) -> Result<u32, Halt> {
        let mut l = labels.get(label);
        while l.parent != NONE {
            let p = labels.get(l.parent);
            self.expand((p.node, l.via), l.node, p.node, true, hops)?;
            l = p;
        }
        Ok(l.node)
    }

    /// Replaces an arc, given by its owner and number, by the original arcs
    /// inside. `backward`: the owner is `to`.
    fn expand(
        &self,
        (owner, arc): (u32, u32),
        from: u32,
        to: u32,
        backward: bool,
        out: &mut Vec<Hop>,
    ) -> Result<(), Halt> {
        let mut arcs = Vec::new();
        self.graph.arcs_of(owner, &mut arcs)?;
        let first = *arcs.get(arc as usize).ok_or(Damaged)?;
        let mut stack = vec![(first, from, to, backward)];
        let set = |a: &Arc| {
            self.view
                .limits
                .get(a.limit as usize)
                .unwrap_or(&Limits::NONE)
        };
        let mut steps = 0;
        while let Some((a, from, to, backward)) = stack.pop() {
            self.patience(&mut steps)?;
            if !a.has(Arc::SHORTCUT) {
                let segment = match a.mid {
                    NONE => NONE,
                    // A shared record names the segment as travelled forward.
                    s if backward && a.has(Arc::FORWARD) => s ^ 1,
                    s => s,
                };
                out.push(Hop {
                    from,
                    to,
                    segment,
                    weight: a.weight(),
                });
                if out.len() > MAX_HOPS {
                    return Err(Halt::Damaged);
                }
                continue;
            }
            // Strictly descending, so the expansion always ends.
            if a.mid >= from.min(to) {
                return Err(Halt::Damaged);
            }
            self.graph.arcs_of(a.mid, &mut arcs)?;
            let halves = arcs
                .iter()
                .filter(|x| x.to == from && x.has(Arc::BACKWARD))
                .find_map(|x| {
                    arcs.iter()
                        .find(|y| {
                            y.to == to
                                && y.has(Arc::FORWARD)
                                && x.weight() + y.weight() == a.weight()
                                && x.kinds() | y.kinds() == a.kinds()
                                && (x.limit | y.limit | a.limit == 0
                                    || set(x).and(set(y)) == *set(&a))
                        })
                        .map(|y| (*x, *y))
                });
            let (x, y) = halves.ok_or(Damaged)?;
            stack.push((y, a.mid, to, false));
            stack.push((x, from, a.mid, true));
        }
        Ok(())
    }

    /// The shortest path and up to `more` alternatives.
    ///
    /// Every state seen from both ends gives a "single via" path; those that
    /// are short, different and locally optimal are what drivers accept as
    /// alternatives (Abraham, Delling, Goldberg, Werneck, 2013).
    pub fn with_alternatives(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        more: usize,
    ) -> Result<Vec<Path>, Halt> {
        let sides = [&mut space.forward, &mut space.backward];
        let Some(m) = self.meet(sides, from, to, None, true)? else {
            return Ok(Vec::new());
        };
        let (best, _) = self.path(space, &m)?;
        let mark = |l: &Labels| -> HashSet<u32> {
            let mut on = HashSet::new();
            let mut at = l.find(m.state).unwrap_or(NONE);
            while at != NONE {
                on.insert(at);
                at = l.get(at).parent;
            }
            on
        };
        let on_best = [mark(&space.forward), mark(&space.backward)];
        // Where a candidate leaves (joins) the best path.
        let fork = |l: &Labels, on: &HashSet<u32>, mut at: u32| -> Option<u32> {
            while !on.contains(&at) {
                at = l.get(at).parent;
                if at == NONE {
                    return None;
                }
            }
            Some(at)
        };
        let limit = stretched(best.cost);
        let mut candidates = Vec::new();
        for (i, f) in space.forward.all().iter().enumerate() {
            let Some(b) = space.backward.find(f.node) else {
                continue;
            };
            let cost = f.dist.saturating_add(space.backward.get(b).dist);
            if cost > limit || on_best[0].contains(&(i as u32)) && on_best[1].contains(&b) {
                continue;
            }
            let a = fork(&space.forward, &on_best[0], i as u32);
            let z = fork(&space.backward, &on_best[1], b);
            let shared = a.map_or(0, |a| space.forward.get(a).dist)
                + z.map_or(0, |z| space.backward.get(z).dist);
            if f64::from(shared) <= SHARE * f64::from(best.cost) {
                candidates.push((cost + shared / 2, cost, a, z, f.node));
            }
        }
        candidates.sort_unstable();
        // States of one path come together with equal costs.
        candidates.dedup_by_key(|c| (c.0, c.1, c.2, c.3));
        let long = best.hops.len() >= LONG;
        let twice: HashSet<u32> = repeated(&best).collect();
        let mut out = vec![best];
        let mut used: Vec<HashSet<u32>> = Vec::new();
        for &(_, cost, _, _, state) in candidates.iter().take(TRIES) {
            if out.len() > more {
                break;
            }
            let (p, middle) = self.path(
                space,
                &Meeting {
                    state,
                    cost,
                    cycle: None,
                },
            )?;
            let checks = &mut space.checks;
            if acceptable(&p, middle, 0, &out, &mut used, &twice, false, |a, b| {
                self.check(checks, a, b)
            })? {
                out.push(p);
            }
        }
        if out.len() <= more && long && self.graph.top > 0 {
            self.over_top(space, &mut out, &mut used, &twice, more)?;
        }
        Ok(out)
    }

    /// More alternatives for long trips.
    ///
    /// The two searches meet only at states that lie on some shortest path up
    /// the hierarchy; a second corridor across the country usually has none.
    /// So the exact costs from the start and to the finish are found for all
    /// the most important states of the map, wherever they are: these form a
    /// graph of their own, and one pass from the highest to the lowest does it
    /// (as in PHAST: Delling, Goldberg, Nowatzyk, Werneck, 2011).
    fn over_top(
        &self,
        space: &mut Space,
        out: &mut Vec<Path>,
        used: &mut Vec<HashSet<u32>>,
        twice: &HashSet<u32>,
        more: usize,
    ) -> Result<(), Halt> {
        let limit = stretched(out[0].cost);
        let base = self.graph.count() as u32 - self.graph.top;
        // Cost from the start (to the finish) by state of the best path.
        let mut on_best = HashMap::from([(out[0].first, 0)]);
        let mut done = 0;
        for h in &out[0].hops {
            done += h.weight;
            on_best.insert(h.to, done);
        }
        let whole = done;
        let nowhere = Reach {
            dist: u32::MAX,
            next: NONE,
            arc: 0,
            shared: 0,
        };
        let mut top = std::mem::take(&mut space.top);
        top.clear();
        top.resize(self.graph.top as usize, [nowhere; 2]);
        let mut arcs = Vec::new();
        let mut steps = 0;
        for i in (0..top.len()).rev() {
            self.patience(&mut steps)?;
            let state = base + i as u32;
            self.graph.arcs_of(state, &mut arcs)?;
            let on = on_best.get(&state);
            for (side, labels) in [&space.forward, &space.backward].into_iter().enumerate() {
                let own = labels.find(state);
                let mut r = Reach {
                    dist: own.map_or(u32::MAX, |l| labels.get(l).dist),
                    ..nowhere
                };
                let dir = [Arc::BACKWARD, Arc::FORWARD][side];
                for (a, k) in arcs.iter().zip(0..) {
                    if !a.has(dir) || a.to == state || !self.usable(a) {
                        continue;
                    }
                    let next = a.to.checked_sub(base).ok_or(Damaged)?;
                    let d = top[next as usize][side].dist.saturating_add(a.weight());
                    if d < r.dist {
                        (r.dist, r.next, r.arc) = (d, a.to, k);
                    }
                }
                if r.dist > limit {
                    continue;
                }
                r.shared = if let Some(&d) = on {
                    [d, whole - d][side]
                } else if r.next != NONE {
                    top[(r.next - base) as usize][side].shared
                } else {
                    let mut at = own.unwrap_or(NONE);
                    loop {
                        if at == NONE {
                            break 0;
                        }
                        let l = labels.get(at);
                        if let Some(&d) = on_best.get(&l.node) {
                            break [d, whole - d][side];
                        }
                        at = l.parent;
                    }
                };
                top[i][side] = r;
            }
        }
        // Thousands of states lie near the best path or in one and the same
        // corridor. The map is cut into squares; where the best path or one
        // already looked at goes, there is nothing new to find.
        // Where a hop ends.
        let road = |h: &Hop| {
            let (_, end) = self.view.ends(h.segment).ok()?;
            self.view.node(end).ok().map(|c| [c.lon, c.lat])
        };
        let (mut low, mut high) = ([i32::MAX; 2], [i32::MIN; 2]);
        for p in out[0].hops.iter().filter_map(road) {
            for k in 0..2 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
        let size = (0..2).map(|k| i64::from(high[k]) - i64::from(low[k])).max();
        let side = (size.unwrap_or(0) / SQUARES).max(1);
        let square = |p: [i32; 2]| p.map(|v| i64::from(v).div_euclid(side));
        let mut seen: HashSet<[i64; 2]> = out[0].hops.iter().filter_map(road).map(square).collect();
        let mut candidates: Vec<(u32, u32)> = Vec::new();
        for (r, state) in top.iter().zip(base..) {
            let cost = r[0].dist.saturating_add(r[1].dist);
            let shared = r[0].shared + r[1].shared;
            if cost <= limit && f64::from(shared) <= SHARE * f64::from(whole) {
                candidates.push((cost, state));
            }
        }
        candidates.sort_unstable();
        let mut tries = 0;
        for (cost, state) in candidates {
            if out.len() > more || tries >= LONG_TRIES {
                break;
            }
            if self.place(state).is_none_or(|p| seen.contains(&square(p))) {
                continue;
            }
            tries += 1;
            let mut hops = Vec::new();
            // Up to the label where the pass took over, and back.
            let chain = |side: usize| {
                let mut list = vec![state];
                let mut at = state;
                while let r = top[(at - base) as usize][side]
                    && r.next != NONE
                {
                    list.push(r.next);
                    at = r.next;
                }
                list
            };
            let arc = |state: u32, side: usize| (state, top[(state - base) as usize][side].arc);
            let up = chain(0);
            let label = space.forward.find(up[up.len() - 1]).ok_or(Damaged)?;
            let first = self.climb(&space.forward, label, &mut hops)?;
            for w in up.windows(2).rev() {
                self.expand(arc(w[0], 0), w[1], w[0], true, &mut hops)?;
            }
            let down = chain(1);
            for w in down.windows(2) {
                self.expand(arc(w[0], 1), w[0], w[1], false, &mut hops)?;
            }
            let label = space.backward.find(down[down.len() - 1]).ok_or(Damaged)?;
            let last = self.descend(&space.backward, label, &mut hops)?;
            seen.extend(hops.iter().filter_map(road).map(square));
            // All the states where this path is the best through them ("a
            // plateau") are equally good to have started from, but the check
            // needs the middle one.
            let via = |h: &Hop| {
                let r = h.to.checked_sub(base).map(|i| &top[i as usize]);
                r.is_some_and(|r| r[0].dist.saturating_add(r[1].dist) == cost)
            };
            let (mut from, mut to, mut done) = (None, 0u64, 0u64);
            for h in &hops {
                done += u64::from(h.weight);
                if via(h) {
                    from.get_or_insert(done);
                    to = done;
                }
            }
            let center = u64::midpoint(from.unwrap_or(0), to);
            let mut done = 0;
            let middle = hops
                .iter()
                .position(|h| {
                    done += u64::from(h.weight);
                    done >= center
                })
                .map_or(hops.len(), |i| i + 1);
            let p = Path {
                first,
                last,
                cost,
                hops,
            };
            let checks = &mut space.checks;
            if acceptable(&p, middle, 0, out, used, twice, true, |a, b| {
                self.check(checks, a, b)
            })? {
                out.push(p);
            }
        }
        space.top = top;
        Ok(())
    }

    /// Where a state of the top is on the map.
    fn place(&self, state: u32) -> Option<[i32; 2]> {
        let key = self.graph.top_key(state)?;
        let junction = if self.by_junction {
            key
        } else {
            self.view.ends(key).ok()?.1
        };
        let c = self.view.node(junction).ok()?;
        Some([c.lon, c.lat])
    }
}

/// Is a path through `middle` worth offering next to the chosen ones?
/// `certain`: so much of it on both sides of the middle is known to be the
/// shortest; `cost` finds the shortest between two states.
#[allow(clippy::too_many_arguments)]
pub fn acceptable(
    p: &Path,
    middle: usize,
    certain: u64,
    chosen: &[Path],
    used: &mut Vec<HashSet<u32>>,
    twice: &HashSet<u32>,
    long: bool,
    cost: impl FnOnce(u32, u32) -> Result<Option<u32>, Halt>,
) -> Result<bool, Halt> {
    for c in &chosen[used.len()..] {
        used.push(c.hops.iter().map(|h| h.segment).collect());
    }
    // The same street twice is a detour, not an alternative, unless the
    // best path does it too: one may have to turn round at the start.
    if repeated(p).any(|s| !twice.contains(&s)) {
        return Ok(false);
    }
    let total: u64 = p.hops.iter().map(|h| u64::from(h.weight)).sum();
    let mut reach = (f64::from(chosen[0].cost) * LOCAL) as u64;
    for (i, u) in used.iter().enumerate() {
        let shared: u64 = p
            .hops
            .iter()
            .filter(|h| u.contains(&h.segment))
            .map(|h| u64::from(h.weight))
            .sum();
        if shared as f64 > SHARE * total as f64 {
            return Ok(false);
        }
        // Across a country two whole corridors are rarely equal for a
        // fifth of the trip. There the detour itself is the measure.
        if long && i == 0 {
            let own = (total - shared) as f64;
            let best: u64 = chosen[0].hops.iter().map(|h| u64::from(h.weight)).sum();
            if own > DETOUR * best.saturating_sub(shared) as f64 {
                return Ok(false);
            }
            reach = (own * LOCAL) as u64;
        }
    }
    let (mut a, mut z, mut before, mut after) = (middle, middle, 0u64, 0u64);
    // Whole segments that fit: a road longer than the window cannot be
    // cut shorter inside it.
    while a > 0 && before + u64::from(p.hops[a - 1].weight) <= reach {
        a -= 1;
        before += u64::from(p.hops[a].weight);
    }
    while z < p.hops.len() && after + u64::from(p.hops[z].weight) <= reach {
        after += u64::from(p.hops[z].weight);
        z += 1;
    }
    if a == z {
        return Ok(true);
    }
    let (x, y) = (p.hops[a].from, p.hops[z - 1].to);
    if x == y {
        return Ok(false);
    }
    if before.max(after) <= certain {
        return Ok(true);
    }
    let shortest = cost(x, y)?;
    Ok(shortest.map(u64::from) == Some(before + after))
}
