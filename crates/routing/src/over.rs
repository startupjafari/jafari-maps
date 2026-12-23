//! Routes over the cells: the shortest path and alternatives to it.

use crate::cancel::Cancel;
use crate::cells::{Move, Net, Opened};
use crate::format::{Damaged, NONE};
use crate::heap::Labels;
use crate::query::{self, Halt, Hop, PATIENCE, Path, SHARE, STRETCH, Seed, Space};
use crate::roads::Step;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

/// Alternatives checked for a request.
const TRIES: usize = 40;

pub struct Search<'a> {
    pub net: Net<'a>,
    pub cancel: &'a Cancel,
}

/// A stretch where the shortest ways from the start and to the finish run
/// together ("plateau"), as costs from the start.
#[derive(Clone, Copy)]
struct Plateau {
    from: u32,
    to: u32,
    last: u32,
}

impl Search<'_> {
    fn patience(&self) -> impl FnMut() -> Result<(), Halt> + use<'_> {
        let mut steps = 0usize;
        move || {
            steps += 1;
            if steps.is_multiple_of(PATIENCE) && self.cancel.is_cancelled() {
                return Err(Halt::Stopped);
            }
            Ok(())
        }
    }

    fn meet(
        &self,
        sides: [&mut Labels; 2],
        from: &[Seed],
        to: &[Seed],
        opened: &Opened,
        wide: Option<f64>,
    ) -> Result<Option<(u32, u32)>, Halt> {
        let [fwd, bwd] = sides;
        fwd.clear();
        bwd.clear();
        for &(s, c) in from {
            fwd.improve(s, c, NONE, 0);
        }
        for &(s, c) in to {
            bwd.improve(s, c, NONE, 0);
        }
        self.net
            .meet([fwd, bwd], opened, wide, &mut self.patience())
    }

    pub fn shortest(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        cycle_at: Option<u32>,
    ) -> Result<Option<Path>, Halt> {
        let opened = self.net.opened(from, to, &mut self.patience())?;
        let mut seeds = from.to_vec();
        // The finish is just behind the start: go on by one step first.
        let mut first: HashMap<u32, (u32, Step)> = HashMap::new();
        if cycle_at.is_some() {
            seeds.clear();
            for &(s, c) in from {
                self.net.roads.forward(s, |x| {
                    let cost = c.saturating_add(x.weight);
                    let old = first.entry(x.state).or_insert((s, x));
                    if x.weight <= old.1.weight {
                        *old = (s, x);
                    }
                    seeds.push((x.state, cost));
                })?;
            }
        }
        let sides = [&mut space.forward, &mut space.backward];
        let Some((state, cost)) = self.meet(sides, &seeds, to, &opened, None)? else {
            return Ok(None);
        };
        let mut p = self.path(space, &mut HashMap::new(), state, cost)?;
        if let Some((s, x)) = first.get(&p.first) {
            p.hops.insert(0, hop(*s, x.state, x));
            p.first = *s;
        }
        Ok(Some(p))
    }

    /// Cost only; used for checks.
    fn cost(&self, sides: &mut [Labels; 2], from: u32, to: u32) -> Result<Option<u32>, Halt> {
        let (from, to) = ([(from, 0)], [(to, 0)]);
        let opened = self.net.opened(&from, &to, &mut self.patience())?;
        let [f, b] = sides;
        let m = self.meet([f, b], &from, &to, &opened, None)?;
        Ok(m.map(|m| m.1))
    }

    /// The path through a state seen from both ends.
    /// `known`: moves of other ways, which often have the same.
    fn path(
        &self,
        space: &mut Space,
        known: &mut HashMap<Move, Vec<Hop>>,
        state: u32,
        cost: u32,
    ) -> Result<Path, Halt> {
        let mut moves = Vec::new();
        let start = |l: &Labels| l.find(state).ok_or(Damaged);
        let mut l = space.forward.get(start(&space.forward)?);
        while l.parent != NONE {
            let p = space.forward.get(l.parent);
            moves.push((p.node, l.node, l.via, l.dist - p.dist));
            l = p;
        }
        let first = l.node;
        moves.reverse();
        let mut l = space.backward.get(start(&space.backward)?);
        while l.parent != NONE {
            let p = space.backward.get(l.parent);
            moves.push((l.node, p.node, l.via, l.dist - p.dist));
            l = p;
        }
        let mut hops = Vec::new();
        let mut steps = Vec::new();
        let mut patience = self.patience();
        for m in moves {
            let own = match known.entry(m) {
                Entry::Occupied(o) => o.into_mut(),
                Entry::Vacant(v) => {
                    steps.clear();
                    self.net
                        .unpack(&mut space.inner, m, &mut steps, &mut patience)?;
                    v.insert(steps.iter().map(|(a, b, s)| hop(*a, *b, s)).collect())
                }
            };
            hops.extend_from_slice(own);
        }
        Ok(Path {
            first,
            last: l.node,
            cost,
            hops,
        })
    }

    /// The shortest path and up to `more` alternatives.
    ///
    /// Every state seen from both ends gives a way through it. Those that are
    /// short, different from the others and shortest over long stretches are
    /// what drivers accept as alternatives (I. Abraham, D. Delling, A.
    /// Goldberg, R. Werneck, 2013); the stretches are seen in the two trees.
    pub fn with_alternatives(
        &self,
        space: &mut Space,
        from: &[Seed],
        to: &[Seed],
        more: usize,
    ) -> Result<Vec<Path>, Halt> {
        if more == 0 {
            return Ok(self.shortest(space, from, to, None)?.into_iter().collect());
        }
        let opened = self.net.opened(from, to, &mut self.patience())?;
        let sides = [&mut space.forward, &mut space.backward];
        let Some((state, cost)) = self.meet(sides, from, to, &opened, Some(STRETCH))? else {
            return Ok(Vec::new());
        };
        let mut known = HashMap::new();
        let best = self.path(space, &mut known, state, cost)?;
        let moves = moves(space, state);
        let shared = [
            shared(&space.forward, &moves, false),
            shared(&space.backward, &moves, true),
        ];
        let limit = (f64::from(cost) * STRETCH) as u32;
        let (fwd, bwd) = (&space.forward, &space.backward);
        let mut order: Vec<u32> = (0..fwd.all().len() as u32).collect();
        order.sort_unstable_by_key(|l| fwd.get(*l).dist);
        // The plateau of every state, by its first label.
        let mut root = vec![NONE; order.len()];
        let mut plateaus: HashMap<u32, Plateau> = HashMap::new();
        for i in order {
            let l = fwd.get(i);
            let Some(b) = bwd.find(l.node) else { continue };
            if l.dist.saturating_add(bwd.get(b).dist) > limit {
                continue;
            }
            let joined = l.parent != NONE
                && root[l.parent as usize] != NONE
                && bwd.find(fwd.get(l.parent).node).is_some_and(|p| {
                    let next = bwd.get(p).parent;
                    next != NONE && bwd.get(next).node == l.node
                });
            root[i as usize] = if joined { root[l.parent as usize] } else { i };
            plateaus
                .entry(root[i as usize])
                .and_modify(|p| (p.to, p.last) = (l.dist, i))
                .or_insert(Plateau {
                    from: l.dist,
                    to: l.dist,
                    last: i,
                });
        }
        let mut candidates = Vec::new();
        for p in plateaus.into_values() {
            let l = fwd.get(p.last);
            let b = bwd.find(l.node).ok_or(Damaged)?;
            let own = l.dist + bwd.get(b).dist;
            let common = shared[0][p.last as usize].saturating_add(shared[1][b as usize]);
            if f64::from(common) <= SHARE * f64::from(cost) {
                let rank = i64::from(own) + i64::from(common / 2) - i64::from((p.to - p.from) / 2);
                candidates.push((rank, l.node, own, p));
            }
        }
        candidates.sort_unstable_by_key(|c| (c.0, c.1));
        let long = best.hops.len() >= query::LONG;
        let twice: HashSet<u32> = query::repeated(&best).collect();
        let mut out = vec![best];
        let mut used: Vec<HashSet<u32>> = Vec::new();
        for (_, state, cost, plateau) in candidates.into_iter().take(TRIES) {
            if out.len() > more {
                break;
            }
            let p = self.path(space, &mut known, state, cost)?;
            let begin = from.iter().find(|s| s.0 == p.first).map_or(0, |s| s.1);
            let middle = u32::midpoint(plateau.from, plateau.to);
            let mut done = begin;
            let at = p.hops.iter().position(|h| {
                done += h.weight;
                done >= middle
            });
            let at = at.map_or(p.hops.len(), |i| i + 1);
            let checks = &mut space.checks;
            let certain = u64::from(plateau.to - plateau.from) / 2;
            if query::acceptable(&p, at, certain, &out, &mut used, &twice, long, |a, b| {
                self.cost(checks, a, b)
            })? {
                out.push(p);
            }
        }
        Ok(out)
    }
}

fn hop(from: u32, to: u32, s: &Step) -> Hop {
    Hop {
        from,
        to,
        segment: s.segment,
        weight: s.weight,
    }
}

/// Moves of the best way, which goes through `state`. Its ends are moves from
/// and to nowhere.
fn moves(space: &Space, state: u32) -> HashSet<(u32, u32)> {
    let mut out = HashSet::new();
    for (labels, back) in [(&space.forward, false), (&space.backward, true)] {
        let mut at = labels.find(state).unwrap_or(NONE);
        while at != NONE {
            out.insert(own(labels, at, back));
            at = labels.get(at).parent;
        }
    }
    out
}

/// The last move of a label in the direction of travel.
fn own(labels: &Labels, i: u32, back: bool) -> (u32, u32) {
    let l = labels.get(i);
    let p = match l.parent {
        NONE => NONE,
        p => labels.get(p).node,
    };
    if back { (l.node, p) } else { (p, l.node) }
}

/// By label: the cost of the part of its way that the best way has too.
fn shared(labels: &Labels, best: &HashSet<(u32, u32)>, back: bool) -> Vec<u32> {
    let all = labels.all();
    let mut order: Vec<u32> = (0..all.len() as u32).collect();
    // On foot some moves cost nothing.
    order.sort_by_key(|l| (all[*l as usize].dist, *l));
    let mut out = vec![0; all.len()];
    for i in order {
        let l = all[i as usize];
        let (before, common) = match l.parent {
            NONE => (0, 0),
            p => (all[p as usize].dist, out[p as usize]),
        };
        let mine = best.contains(&own(labels, i, back));
        out[i as usize] = common + if mine { l.dist - before } else { 0 };
    }
    out
}
