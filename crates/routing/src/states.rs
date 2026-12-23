//! The graph a search really runs on: one per profile.
//!
//! For cars and bicycles a state is "has just travelled this directed
//! segment", so every turn is an arc with its own cost. Pedestrians turn for
//! free, and their states are plain junctions, which halves the size.

use crate::cost::{self, FOOT, TRUCK};
use crate::format::{NONE, PHASE_SHIFT, class, flag, node, phase};
use crate::import::{Network, blocked};
use crate::vehicle::Limits;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug)]
pub struct BaseArc {
    pub to: u32,
    pub weight: u32,
    /// Directed segment travelled, or [`NONE`].
    pub segment: u32,
    pub kinds: u32,
    /// Number of the limits of `segment` and the junction before it.
    pub limit: u32,
}

/// Compressed rows: `items[first[i]..first[i + 1]]`.
pub struct Rows<T> {
    pub first: Vec<u32>,
    pub items: Vec<T>,
}

impl<T: Copy + Send + Sync> Rows<T> {
    pub fn build(n: usize, row: impl Fn(u32, &mut Vec<T>) + Sync) -> Self {
        const CHUNK: usize = 1 << 14;
        let parts: Vec<(Vec<u32>, Vec<T>)> = (0..n.div_ceil(CHUNK))
            .into_par_iter()
            .map(|c| {
                let (mut ends, mut items) = (Vec::with_capacity(CHUNK), Vec::new());
                for i in c * CHUNK..((c + 1) * CHUNK).min(n) {
                    row(i as u32, &mut items);
                    ends.push(items.len() as u32);
                }
                items.shrink_to_fit();
                (ends, items)
            })
            .collect();
        let mut first = Vec::with_capacity(n + 1);
        first.push(0);
        let mut items = Vec::with_capacity(parts.iter().map(|p| p.1.len()).sum());
        for (ends, part) in parts {
            let base = items.len() as u32;
            first.extend(ends.iter().map(|e| e + base));
            items.extend_from_slice(&part);
        }
        Self { first, items }
    }

    pub fn count(&self) -> usize {
        self.first.len() - 1
    }

    pub fn row(&self, i: u32) -> &[T] {
        &self.items[self.first[i as usize] as usize..self.first[i as usize + 1] as usize]
    }
}

pub struct Base {
    pub arcs: Rows<BaseArc>,
    /// Key to its first state, `phase << 30 | state`.
    pub map: Vec<u32>,
    /// Other states of a key, sorted.
    pub extra: Vec<[u32; 2]>,
    /// What the numbers in `BaseArc::limit` mean; the first is "none".
    pub limits: Vec<Limits>,
}

/// Turn restrictions prepared for lookups.
struct Forbidden {
    pairs: HashSet<(u32, u32)>,
    long: HashSet<Vec<u32>>,
    /// Beginnings (two or more segments) of the long ones. Having travelled
    /// one of them is part of the state.
    begun: HashMap<Vec<u32>, usize>,
    /// First segments of the long ones.
    first: HashSet<u32>,
}

impl Forbidden {
    fn new(list: &[Vec<u32>]) -> Self {
        let mut f = Self {
            pairs: HashSet::new(),
            long: HashSet::new(),
            begun: HashMap::new(),
            first: HashSet::new(),
        };
        for seq in list {
            if let [a, b] = seq[..] {
                f.pairs.insert((a, b));
            } else if seq.len() > 2 {
                f.first.insert(seq[0]);
                f.long.insert(seq.clone());
                for n in 2..seq.len() {
                    let id = f.begun.len();
                    f.begun.entry(seq[..n].to_vec()).or_insert(id);
                }
            }
        }
        f
    }

    /// `None` — forbidden, else the longest beginning now in progress.
    fn step(&self, history: &[u32], next: u32) -> Option<Option<usize>> {
        let last = history[history.len() - 1];
        if self.pairs.contains(&(last, next)) {
            return None;
        }
        if history.len() == 1 && !self.first.contains(&last) {
            return Some(None);
        }
        let mut seq = history.to_vec();
        seq.push(next);
        if (0..seq.len() - 1).any(|i| self.long.contains(&seq[i..])) {
            return None;
        }
        Some((0..seq.len() - 1).find_map(|i| self.begun.get(&seq[i..]).copied()))
    }
}

struct State {
    segment: u32,
    phase: u32,
    /// Index into the list of begun restrictions.
    begun: Option<usize>,
}

pub fn build(net: &Network, profile: usize) -> Base {
    if profile == FOOT {
        by_junction(net)
    } else {
        by_segment(net, profile)
    }
}

fn by_segment(net: &Network, profile: usize) -> Base {
    let forbidden = Forbidden::new(net.forbidden(profile));
    let mut histories: Vec<&Vec<u32>> = vec![&EMPTY; forbidden.begun.len()];
    static EMPTY: Vec<u32> = Vec::new();
    for (seq, id) in &forbidden.begun {
        histories[*id] = seq;
    }
    let restricted = |d: u32| net.segs[d as usize / 2].restricted(profile);
    // Trucks above some size may use a street only at the ends of a route,
    // the others freely: such a street has states of all three phases.
    let split = |d: u32| profile == TRUCK && net.through.contains_key(&d);
    let phases = |d: u32| -> &'static [u32] {
        if restricted(d) {
            &[phase::START, phase::END]
        } else if split(d) {
            &[phase::START, phase::OPEN, phase::END]
        } else {
            &[phase::OPEN]
        }
    };
    let mut states = Vec::new();
    let mut map = vec![NONE; net.segs.len() * 2];
    let mut extra = Vec::new();
    for d in 0..map.len() as u32 {
        if !net.open(d, profile) {
            continue;
        }
        for (i, &p) in phases(d).iter().enumerate() {
            let v = p << PHASE_SHIFT | states.len() as u32;
            if i == 0 {
                map[d as usize] = v;
            } else {
                extra.push([d, v]);
            }
            states.push(State {
                segment: d,
                phase: p,
                begun: None,
            });
        }
    }
    let mut history_state = HashMap::new();
    for (id, h) in histories.iter().enumerate() {
        let d = h[h.len() - 1];
        if !net.open(d, profile) {
            continue;
        }
        for &p in phases(d) {
            history_state.insert((id, p), states.len() as u32);
            extra.push([d, p << PHASE_SHIFT | states.len() as u32]);
            states.push(State {
                segment: d,
                phase: p,
                begun: Some(id),
            });
        }
    }
    extra.sort_unstable();
    let (limits, entry) = if profile == TRUCK {
        entries(net)
    } else {
        (vec![Limits::NONE], HashMap::new())
    };
    let arcs = Rows::build(states.len(), |i, out| {
        let s = &states[i as usize];
        let a = s.segment;
        let at = net.ends(a).1;
        let roads = net.roads(at, profile);
        for &b in net.leaving(at) {
            let seg = &net.segs[b as usize / 2];
            let Some(w) = net.weight(b, profile) else {
                continue;
            };
            // Streets for residents: out of them at the start of a route,
            // into them at its end, never through them.
            let to_phases: &[u32] = match (s.phase, restricted(b), split(b)) {
                (phase::START, true, _) | (phase::START, _, true) => &[phase::START],
                (_, true, _) | (phase::END, _, true) => &[phase::END],
                (phase::END, false, false) => continue,
                (_, false, true) => &[phase::OPEN, phase::END],
                (_, false, false) => &[phase::OPEN],
            };
            let own = [a];
            let history = s.begun.map_or(&own[..], |i| &histories[i][..]);
            let Some(begun) = forbidden.step(history, b) else {
                continue;
            };
            let Some(turn) = net.turn(profile, a, b, at, roads) else {
                continue;
            };
            for &to_phase in to_phases {
                let to = begun
                    .and_then(|id| history_state.get(&(id, to_phase)).copied())
                    .unwrap_or_else(|| {
                        let first = map[b as usize] & crate::format::STATE_MASK;
                        let at = phases(b).iter().position(|p| *p == to_phase);
                        first + at.unwrap_or(0) as u32
                    });
                let limit = entry.get(&b).map_or(0, |e| {
                    let through = to_phase == phase::OPEN;
                    e[usize::from(through) * 2 + usize::from(a ^ 1 == b)]
                });
                out.push(BaseArc {
                    to,
                    weight: w + turn,
                    segment: b,
                    kinds: seg.kinds(),
                    limit,
                });
            }
        }
    });
    Base {
        arcs,
        map,
        extra,
        limits,
    }
}

/// Limits met when a directed segment is entered, for those that have any:
/// `through * 2 + turning back`. Who turns back at a junction does not pass
/// what stands on it.
fn entries(net: &Network) -> (Vec<Limits>, HashMap<u32, [u32; 4]>) {
    let mut list = net.limits.clone();
    let mut known: HashMap<Limits, u32> = list.iter().copied().zip(0..).collect();
    let mut out = HashMap::new();
    for d in 0..net.segs.len() as u32 * 2 {
        let own = net.segs[d as usize / 2].limit[(d & 1) as usize];
        let through = net.through.get(&d).copied().unwrap_or(0);
        let before = net.passage.get(&net.ends(d).0).copied().unwrap_or(0);
        if own | through | before == 0 {
            continue;
        }
        let get = |i: u32| net.limits[i as usize];
        out.insert(
            d,
            std::array::from_fn(|i| {
                let mut l = get(own);
                if i & 2 != 0 {
                    l = l.and(&get(through));
                }
                if i & 1 == 0 {
                    l = l.and(&get(before));
                }
                *known.entry(l).or_insert_with(|| {
                    list.push(l);
                    list.len() as u32 - 1
                })
            }),
        );
    }
    (list, out)
}

/// Cost of arriving at a junction on foot.
fn arrival(flags: u16) -> u32 {
    let gate = if flags & node::GATE != 0 { 20 } else { 0 };
    let border = if flags & node::BORDER != 0 { 6000 } else { 0 };
    gate + border + cost::gate_weight(flags, FOOT)
}

fn by_junction(net: &Network) -> Base {
    let n = net.nodes.len();
    let mut map = vec![NONE; n];
    let mut extra: Vec<[u32; 2]> = Vec::new();
    // State numbers by phase, NONE when absent.
    let mut ids: Vec<[u32; 3]> = vec![[NONE; 3]; n];
    let mut states: Vec<(u32, u32)> = Vec::new();
    for v in 0..n as u32 {
        let mut has = [false; 2];
        for &d in net.leaving(v) {
            if net.open(d, FOOT) || net.open(d ^ 1, FOOT) {
                has[usize::from(net.segs[d as usize / 2].restricted(FOOT))] = true;
            }
        }
        if blocked(net.node_flags[v as usize], FOOT) {
            continue;
        }
        let mut add = |p: u32| {
            let s = states.len() as u32;
            ids[v as usize][p as usize] = s;
            let value = p << PHASE_SHIFT | s;
            if map[v as usize] == NONE {
                map[v as usize] = value;
            } else {
                extra.push([v, value]);
            }
            states.push((v, p));
        };
        if has[0] {
            add(phase::OPEN);
        }
        if has[1] {
            add(phase::START);
            add(phase::END);
        }
    }
    let arcs = Rows::build(states.len(), |i, out| {
        let (v, p) = states[i as usize];
        let own = &ids[v as usize];
        // Leaving or entering the residents' zone at this junction.
        let next = match p {
            phase::START => own[phase::OPEN as usize],
            phase::OPEN => own[phase::END as usize],
            _ => NONE,
        };
        if next != NONE {
            out.push(BaseArc {
                to: next,
                weight: 0,
                segment: NONE,
                kinds: 0,
                limit: 0,
            });
        }
        let on_land = || {
            net.leaving(v)
                .iter()
                .any(|d| net.segs[*d as usize / 2].class != class::FERRY)
        };
        for &d in net.leaving(v) {
            let seg = &net.segs[d as usize / 2];
            if seg.restricted(FOOT) != (p != phase::OPEN) {
                continue;
            }
            let Some(w) = net.weight(d, FOOT) else {
                continue;
            };
            let u = net.ends(d).1;
            let to = ids[u as usize][p as usize];
            if to == NONE {
                continue;
            }
            let boarding = if seg.flags & flag::FERRY != 0 && on_land() {
                3000
            } else {
                0
            };
            out.push(BaseArc {
                to,
                weight: w + boarding + arrival(net.node_flags[u as usize]),
                segment: d,
                kinds: seg.kinds(),
                limit: 0,
            });
        }
    });
    Base {
        arcs,
        map,
        extra,
        limits: vec![Limits::NONE],
    }
}

// -------------------------------------------------------------- components --

/// Strongly connected parts at least this big belong to the real network.
const LARGE: usize = 500;

/// `(can reach a large component, can be reached from one)` per vertex.
fn connected(g: &Rows<u32>) -> Vec<(bool, bool)> {
    let n = g.count();
    let mut component = vec![NONE; n];
    let mut low = vec![0u32; n];
    let mut order = vec![NONE; n];
    let mut stack = Vec::new();
    let mut calls: Vec<(u32, u32)> = Vec::new();
    let mut time = 0;
    let mut sizes: Vec<usize> = Vec::new();
    // Tarjan's algorithm with an explicit call stack.
    for root in 0..n as u32 {
        if order[root as usize] != NONE {
            continue;
        }
        calls.push((root, 0));
        while let Some((v, i)) = calls.pop() {
            let vi = v as usize;
            if i == 0 {
                order[vi] = time;
                low[vi] = time;
                time += 1;
                stack.push(v);
            }
            if let Some(&w) = g.row(v).get(i as usize) {
                calls.push((v, i + 1));
                if order[w as usize] == NONE {
                    calls.push((w, 0));
                } else if component[w as usize] == NONE {
                    low[vi] = low[vi].min(order[w as usize]);
                }
                continue;
            }
            if low[vi] == order[vi] {
                let mut size = 0;
                while let Some(w) = stack.pop() {
                    component[w as usize] = sizes.len() as u32;
                    size += 1;
                    if w == v {
                        break;
                    }
                }
                sizes.push(size);
            }
            if let Some(&(parent, _)) = calls.last() {
                low[parent as usize] = low[parent as usize].min(low[vi]);
            }
        }
    }
    let large = sizes.iter().copied().max().unwrap_or(0).min(LARGE);
    let mut reach: Vec<bool> = sizes.iter().map(|s| *s >= large).collect();
    let mut reached = reach.clone();
    // Components come out in reverse topological order.
    let mut members: Vec<u32> = (0..n as u32).collect();
    members.sort_unstable_by_key(|v| component[*v as usize]);
    for &v in &members {
        let c = component[v as usize] as usize;
        reach[c] = reach[c]
            || g.row(v)
                .iter()
                .any(|w| reach[component[*w as usize] as usize]);
    }
    for &v in members.iter().rev() {
        if reached[component[v as usize] as usize] {
            for w in g.row(v) {
                reached[component[*w as usize] as usize] = true;
            }
        }
    }
    component
        .iter()
        .map(|c| (reach[*c as usize], reached[*c as usize]))
        .collect()
}

/// Per directed segment: may a route start here, may it end here. Pieces of
/// road cut off from the network by mapping errors are neither.
pub fn usable(net: &Network, profile: usize) -> Vec<(bool, bool)> {
    connection(net, profile, true)
}

/// Streets without any access tag behind a private gate or yard can be
/// reached only through restricted ones. They belong to the same zone:
/// otherwise a route there would have to leave the zone and enter it again.
pub fn enclose(net: &mut Network) {
    for profile in 0..cost::PROFILES {
        let all = connection(net, profile, true);
        let open = connection(net, profile, false);
        for (d, (a, o)) in all.iter().zip(&open).enumerate() {
            if a.0 && !o.0 || a.1 && !o.1 {
                net.segs[d / 2].flags |= flag::restricted(profile);
            }
        }
    }
}

fn connection(net: &Network, profile: usize, restricted: bool) -> Vec<(bool, bool)> {
    let passable = |d: u32| {
        net.open(d, profile) && (restricted || !net.segs[d as usize / 2].restricted(profile))
    };
    let n = net.segs.len() as u32 * 2;
    if profile == FOOT {
        let g = Rows::build(net.nodes.len(), |v, out| {
            if blocked(net.node_flags[v as usize], FOOT) {
                return;
            }
            for &d in net.leaving(v) {
                let u = net.ends(d).1;
                if passable(d) && !blocked(net.node_flags[u as usize], FOOT) {
                    out.push(u);
                }
            }
        });
        let c = connected(&g);
        let free = |v: u32| !blocked(net.node_flags[v as usize], FOOT);
        (0..n)
            .map(|d| {
                let (a, b) = net.ends(d);
                let open = passable(d);
                (
                    open && free(b) && c[b as usize].0,
                    open && free(a) && c[a as usize].1,
                )
            })
            .collect()
    } else {
        let pairs: HashSet<(u32, u32)> = net
            .forbidden(profile)
            .iter()
            .filter(|s| s.len() == 2)
            .map(|s| (s[0], s[1]))
            .collect();
        let g = Rows::build(n as usize, |a, out| {
            if !passable(a) {
                return;
            }
            let at = net.ends(a).1;
            let roads = net.roads(at, profile);
            for &b in net.leaving(at) {
                if passable(b)
                    && !pairs.contains(&(a, b))
                    && net.turn(profile, a, b, at, roads).is_some()
                {
                    out.push(b);
                }
            }
        });
        connected(&g)
            .into_iter()
            .enumerate()
            .map(|(d, (s, e))| {
                let open = passable(d as u32);
                (open && s, open && e)
            })
            .collect()
    }
}
