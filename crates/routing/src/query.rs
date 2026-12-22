//! Searches in a contraction hierarchy: the shortest path, its expansion to
//! road segments, and alternatives.

use crate::format::{Arc, Damaged, Hierarchy, NONE};
use crate::heap::Labels;
use std::collections::HashSet;

/// Working memory of a request.
#[derive(Default)]
pub struct Space {
    pub forward: Labels,
    pub backward: Labels,
    pub checks: [Labels; 2],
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
    /// Index of the cycle arc used when the path returns to its only state.
    cycle: Option<usize>,
}

/// Alternatives may be this much longer than the best route.
const STRETCH: f64 = 1.3;
/// ... may share this much of it,
const SHARE: f64 = 0.72;
/// ... and must be shortest paths themselves over this part of its length on
/// both sides of the point where they were found.
const LOCAL: f64 = 0.2;
/// Candidates expanded per request.
const TRIES: usize = 40;

/// More hops than any real route has; damaged files may loop.
const MAX_HOPS: usize = 1 << 22;

pub struct Search<'a> {
    pub graph: Hierarchy<'a>,
    /// Road kinds not to use, see `Seg::kinds`.
    pub avoid: u32,
}

fn stretched(cost: u32) -> u32 {
    (f64::from(cost) * STRETCH) as u32
}

impl Search<'_> {
    /// Bidirectional upward search. `cycle_at`: start and finish are the same
    /// state with the finish behind, so standing still is not an answer.
    fn meet(
        &self,
        [fwd, bwd]: [&mut Labels; 2],
        from: &[Seed],
        to: &[Seed],
        cycle_at: Option<u32>,
        wide: bool,
    ) -> Result<Option<Meeting>, Damaged> {
        fwd.clear();
        bwd.clear();
        for &(s, c) in from {
            fwd.improve(s, c, NONE, NONE);
        }
        for &(s, c) in to {
            bwd.improve(s, c, NONE, NONE);
        }
        let mut best: Option<Meeting> = None;
        if let Some(s) = cycle_at {
            let (at, arcs) = self.graph.arcs_of(s)?;
            for (i, a) in arcs.iter().enumerate() {
                if a.to == s && a.has(Arc::FORWARD) && a.kinds() & self.avoid == 0 {
                    let cost = fwd
                        .dist(s)
                        .saturating_add(bwd.dist(s))
                        .saturating_add(a.weight());
                    if best.as_ref().is_none_or(|b| cost < b.cost) {
                        best = Some(Meeting {
                            state: s,
                            cost,
                            cycle: Some(at + i),
                        });
                    }
                }
            }
        }
        loop {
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
            let (at, arcs) = self.graph.arcs_of(u)?;
            let usable = |a: &&Arc| a.kinds() & self.avoid == 0;
            // A shorter way here through a higher state means that no
            // shortest path goes up from here ("stall on demand").
            if !wide
                && arcs
                    .iter()
                    .filter(usable)
                    .any(|a| a.has(back) && own.dist(a.to).saturating_add(a.weight()) < d)
            {
                continue;
            }
            for (i, a) in arcs.iter().enumerate() {
                if a.has(out) && a.kinds() & self.avoid == 0 && a.to != u {
                    own.improve(a.to, d.saturating_add(a.weight()), label, (at + i) as u32);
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
    ) -> Result<Option<Path>, Damaged> {
        let sides = [&mut space.forward, &mut space.backward];
        match self.meet(sides, from, to, cycle_at, false)? {
            Some(m) => self.path(space, &m).map(|p| Some(p.0)),
            None => Ok(None),
        }
    }

    /// Cost only; used for checks.
    pub fn cost(
        &self,
        sides: [&mut Labels; 2],
        from: &[Seed],
        to: &[Seed],
    ) -> Result<Option<u32>, Damaged> {
        Ok(self.meet(sides, from, to, None, false)?.map(|m| m.cost))
    }

    /// The path through a meeting state, and how many of its hops precede it.
    fn path(&self, space: &Space, m: &Meeting) -> Result<(Path, usize), Damaged> {
        let mut hops = Vec::new();
        let (Some(f), Some(b)) = (space.forward.find(m.state), space.backward.find(m.state)) else {
            return Err(Damaged);
        };
        let mut up = vec![space.forward.get(f)];
        while let Some(l) = up.last()
            && l.parent != NONE
        {
            up.push(space.forward.get(l.parent));
        }
        let first = up[up.len() - 1].node;
        for w in up.windows(2).rev() {
            self.expand(w[0].via, w[1].node, w[0].node, false, &mut hops)?;
        }
        let middle = hops.len();
        if let Some(arc) = m.cycle {
            self.expand(arc as u32, m.state, m.state, false, &mut hops)?;
        }
        let mut l = space.backward.get(b);
        while l.parent != NONE {
            let p = space.backward.get(l.parent);
            self.expand(l.via, l.node, p.node, true, &mut hops)?;
            l = p;
        }
        Ok((
            Path {
                first,
                last: l.node,
                cost: m.cost,
                hops,
            },
            middle,
        ))
    }

    /// Replaces an arc by the original arcs inside. `backward`: the arc is
    /// stored at `to`.
    fn expand(
        &self,
        arc: u32,
        from: u32,
        to: u32,
        backward: bool,
        out: &mut Vec<Hop>,
    ) -> Result<(), Damaged> {
        let first = *self.graph.arcs.get(arc as usize).ok_or(Damaged)?;
        let mut stack = vec![(first, from, to, backward)];
        while let Some((a, from, to, backward)) = stack.pop() {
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
                    return Err(Damaged);
                }
                continue;
            }
            // Strictly descending, so the expansion always ends.
            if a.mid >= from.min(to) {
                return Err(Damaged);
            }
            let (_, arcs) = self.graph.arcs_of(a.mid)?;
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
    ) -> Result<Vec<Path>, Damaged> {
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
            while used.len() < out.len() {
                used.push(out[used.len()].hops.iter().map(|h| h.segment).collect());
            }
            if self.acceptable(&mut space.checks, &p, middle, &out[0], &used)? {
                out.push(p);
            }
        }
        Ok(out)
    }

    fn acceptable(
        &self,
        checks: &mut [Labels; 2],
        p: &Path,
        middle: usize,
        best: &Path,
        used: &[HashSet<u32>],
    ) -> Result<bool, Damaged> {
        let mut seen = HashSet::new();
        for h in p.hops.iter().filter(|h| h.segment != NONE) {
            // The same street twice is a detour, not an alternative.
            if !seen.insert(h.segment / 2) {
                return Ok(false);
            }
        }
        let total: u64 = p.hops.iter().map(|h| u64::from(h.weight)).sum();
        for u in used {
            let shared: u64 = p
                .hops
                .iter()
                .filter(|h| u.contains(&h.segment))
                .map(|h| u64::from(h.weight))
                .sum();
            if shared as f64 > SHARE * total as f64 {
                return Ok(false);
            }
        }
        let reach = (f64::from(best.cost) * LOCAL) as u64;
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
        let [f, b] = checks;
        let shortest = self.cost([f, b], &[(x, 0)], &[(y, 0)])?;
        Ok(shortest.map(u64::from) == Some(before + after))
    }
}
