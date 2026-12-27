//! The graph a search runs on, computed from the file while it runs.
//!
//! For cars, trucks and bicycles a state is "has just travelled this directed
//! segment", so that every turn has a cost of its own. Pedestrians turn for
//! free, and their states are junctions. The number of a state is
//! `segment or junction << 2 | phase`; after the beginning of a forbidden
//! sequence of segments it is `HISTORY | number of the beginning << 2 | phase`.
//!
//! `states.rs` builds the same graph in memory; tests compare the two.

use crate::cost::{self, FOOT, TRUCK};
use crate::format::{Damaged, NONE, Seg, View, class, flag, node, phase};
use crate::import::normalize;
use crate::shut::Shut;
use crate::states::Forbidden;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub const HISTORY: u32 = 1 << 31;

pub fn phase_of(state: u32) -> u32 {
    state & 3
}

/// Turn restrictions and limits of one profile, prepared for lookups.
pub struct Rules {
    forbidden: Forbidden,
    /// Beginnings of long restrictions by their number, and the numbers by
    /// the last segment.
    histories: Vec<Vec<u32>>,
    ending: HashMap<u32, Vec<u32>>,
    /// Trucks: who may pass through a directed segment and not only come to
    /// an address there; who fits through what stands at a junction.
    through: HashMap<u32, u32>,
    passage: HashMap<u32, u32>,
}

impl Rules {
    pub fn new(list: &[Vec<u32>], through: &[[u32; 2]], passage: &[[u32; 2]]) -> Self {
        let forbidden = Forbidden::new(list);
        let mut histories = vec![Vec::new(); forbidden.begun.len()];
        let mut ending: HashMap<u32, Vec<u32>> = HashMap::new();
        for (seq, id) in &forbidden.begun {
            histories[*id].clone_from(seq);
        }
        for (seq, id) in histories.iter().zip(0..) {
            ending.entry(seq[seq.len() - 1]).or_default().push(id);
        }
        let map = |l: &[[u32; 2]]| l.iter().map(|v| (v[0], v[1])).collect();
        Self {
            forbidden,
            histories,
            ending,
            through: map(through),
            passage: map(passage),
        }
    }
}

/// Going from one state to the next.
#[derive(Clone, Copy, Debug)]
pub struct Step {
    /// The other state: the next one, or the one before.
    pub state: u32,
    pub weight: u32,
    /// Directed segment travelled, or [`NONE`].
    pub segment: u32,
    pub kinds: u32,
    /// Numbers of the limits met; 0 — none.
    pub limits: [u32; 3],
}

#[derive(Clone, Copy)]
pub struct Roads<'a> {
    pub view: View<'a>,
    pub profile: usize,
    pub rules: &'a Rules,
    /// Road kinds not to use, see `Seg::kinds`.
    pub avoid: u32,
    /// Whether the vehicle fits, by the number of limits; empty: always.
    pub fits: &'a [bool],
    /// Roads not to use because of where they are.
    pub shut: &'a Shut,
}

/// A junction, read once for all the turns there.
struct Around {
    /// Roads leaving it, and bearings there in degrees.
    roads: Vec<(u32, Seg, f64)>,
    flags: u16,
}

impl Around {
    fn iter(&self) -> impl Iterator<Item = (u32, &Seg)> {
        self.roads.iter().map(|(d, s, _)| (*d, s))
    }

    fn get(&self, d: u32) -> Result<(&Seg, f64), Damaged> {
        let r = self.roads.iter().find(|r| r.0 == d).ok_or(Damaged)?;
        Ok((&r.1, r.2))
    }
}

/// Junctions read last: a search comes to each by several roads. They are kept
/// by file and number.
type Recent = Vec<Option<((u64, u32), Rc<Around>)>>;
const RECENT: usize = 256;

thread_local! {
    static AROUND: RefCell<Recent> = RefCell::new(vec![None; RECENT]);
}

impl Roads<'_> {
    fn fit(&self, limit: u32) -> bool {
        limit == 0 || self.fits.is_empty() || self.fits.get(limit as usize) == Some(&true)
    }

    /// Junction or directed segment of a state.
    pub fn key(&self, state: u32) -> Result<u32, Damaged> {
        if state & HISTORY == 0 {
            return Ok(state >> 2);
        }
        let h = self.rules.histories.get(((state ^ HISTORY) >> 2) as usize);
        h.and_then(|h| h.last().copied()).ok_or(Damaged)
    }

    /// The junction where a state is.
    pub fn at(&self, state: u32) -> Result<u32, Damaged> {
        let key = self.key(state)?;
        if self.profile == FOOT {
            return Ok(key);
        }
        Ok(self.view.ends(key)?.1)
    }

    /// The junction passed just before (not on foot).
    pub fn before(&self, state: u32) -> Result<u32, Damaged> {
        Ok(self.view.ends(self.key(state)?)?.0)
    }

    fn split(&self, d: u32, s: &Seg) -> bool {
        self.profile == TRUCK && s.flags & flag::THROUGH != 0 && self.rules.through.contains_key(&d)
    }

    fn phases(&self, d: u32, s: &Seg) -> &'static [u32] {
        if s.restricted(self.profile) {
            &[phase::START, phase::END]
        } else if self.split(d, s) {
            &[phase::START, phase::OPEN, phase::END]
        } else {
            &[phase::OPEN]
        }
    }

    fn open(&self, d: u32, s: &Seg) -> bool {
        s.speed[self.profile * 2 + (d & 1) as usize] > 0
    }

    fn around(&self, n: u32) -> Result<Rc<Around>, Damaged> {
        let key = (self.view.id, n);
        let place = n as usize % RECENT;
        AROUND.with_borrow_mut(|recent| {
            if let Some((k, a)) = &recent[place]
                && *k == key
            {
                return Ok(a.clone());
            }
            let read = |d| Ok((d, self.view.seg(d)?, self.view.bearing(d)?));
            let a = Rc::new(Around {
                roads: self.view.leaving(n)?.map(read).collect::<Result<_, _>>()?,
                flags: self.view.flags(n)?,
            });
            recent[place] = Some((key, a.clone()));
            Ok(a)
        })
    }

    /// All states of a segment or junction, the one to start in first.
    pub fn states(&self, key: u32) -> Result<Vec<u32>, Damaged> {
        if self.profile == FOOT {
            if self.view.flags(key)? & node::block(FOOT) != 0 {
                return Ok(Vec::new());
            }
            let [mut open, mut closed] = [false; 2];
            for (d, s) in self.around(key)?.iter() {
                if self.open(d, s) || self.open(d ^ 1, s) {
                    let zone = s.restricted(FOOT);
                    (open, closed) = (open | !zone, closed | zone);
                }
            }
            let list = [
                (open, phase::OPEN),
                (closed, phase::START),
                (closed, phase::END),
            ];
            return Ok(list
                .iter()
                .filter(|p| p.0)
                .map(|p| key << 2 | p.1)
                .collect());
        }
        let s = self.view.seg(key)?;
        if !self.open(key, &s) {
            return Ok(Vec::new());
        }
        let phases = self.phases(key, &s);
        let mut out: Vec<u32> = phases.iter().map(|p| key << 2 | p).collect();
        for id in self.rules.ending.get(&key).into_iter().flatten() {
            out.extend(phases.iter().map(|p| HISTORY | id << 2 | p));
        }
        Ok(out)
    }

    /// The phases in which `b` is travelled after a state of phase `from`.
    fn next_phases(&self, from: u32, b: u32, s: &Seg) -> &'static [u32] {
        let closed = s.restricted(self.profile);
        // Streets for residents: out of them at the start of a route, into
        // them at its end, never through them.
        match (from, closed, self.split(b, s)) {
            (phase::START, true, _) | (phase::START, _, true) => &[phase::START],
            (_, true, _) | (phase::END, _, true) => &[phase::END],
            (phase::END, false, false) => &[],
            (_, false, true) => &[phase::OPEN, phase::END],
            (_, false, false) => &[phase::OPEN],
        }
    }

    /// From a state on `a` to the segment `b` at the junction `n`.
    #[allow(clippy::too_many_arguments)]
    fn turn(
        &self,
        state: u32,
        (a, sa): (u32, &Seg),
        (b, sb): (u32, &Seg),
        n: u32,
        around: &Around,
        out: &mut impl FnMut(Step),
    ) -> Result<(), Damaged> {
        if !self.open(b, sb) || sb.kinds() & self.avoid != 0 || self.shut.has(b / 2) {
            return Ok(());
        }
        let flags = around.flags;
        let phases = self.next_phases(phase_of(state), b, sb);
        if phases.is_empty() {
            return Ok(());
        }
        let begun = if state & HISTORY != 0 {
            let h = &self.rules.histories[((state ^ HISTORY) >> 2) as usize];
            self.rules.forbidden.step(h, b)
        } else if flags & node::RULE != 0 {
            self.rules.forbidden.step(&[a], b)
        } else {
            Some(None)
        };
        let Some(begun) = begun else { return Ok(()) };
        let reverse = a ^ 1 == b;
        let own = sb.limit[(b & 1) as usize];
        let before = if flags & node::PASSAGE != 0 && !reverse && self.profile == TRUCK {
            self.rules.passage.get(&n).copied().unwrap_or(0)
        } else {
            0
        };
        let own = if self.profile == TRUCK { own } else { 0 };
        if !self.fit(own) || !self.fit(before) {
            return Ok(());
        }
        let used = |s: &Seg| s.speed[self.profile * 2] > 0 || s.speed[self.profile * 2 + 1] > 0;
        let turn = cost::turn(
            self.profile,
            &cost::Turn {
                from: sa,
                from_dir: (a & 1) as usize,
                to: sb,
                reverse,
                angle: normalize(around.get(b)?.1 - around.get(a ^ 1)?.1 - 180.0),
                node: flags,
                roads: around.iter().filter(|(_, s)| used(s)).count(),
                dead_end: reverse
                    && (flags & node::block(self.profile) != 0
                        || !around.iter().any(|(d, s)| d != b && self.open(d, s))),
            },
        );
        let Some(turn) = turn else { return Ok(()) };
        let grade = self.view.grade(b, self.profile)?;
        let Some(w) = cost::weight(sb, self.profile, (b & 1) as usize, grade) else {
            return Ok(());
        };
        for &p in phases {
            let through = if p == phase::OPEN && self.split(b, sb) {
                self.rules.through[&b]
            } else {
                0
            };
            if !self.fit(through) {
                continue;
            }
            out(Step {
                state: match begun {
                    Some(id) => HISTORY | (id as u32) << 2 | p,
                    None => b << 2 | p,
                },
                weight: w + turn,
                segment: b,
                kinds: sb.kinds(),
                limits: [own, before, through],
            });
        }
        Ok(())
    }

    pub fn forward(&self, state: u32, mut out: impl FnMut(Step)) -> Result<(), Damaged> {
        let key = self.key(state)?;
        if self.profile == FOOT {
            return self.walk(state, false, &mut out);
        }
        let n = self.view.ends(key)?.1;
        let around = self.around(n)?;
        let sa = around.get(key ^ 1)?.0;
        for (b, sb) in around.iter() {
            self.turn(state, (key, sa), (b, sb), n, &around, &mut out)?;
        }
        Ok(())
    }

    pub fn backward(&self, state: u32, mut out: impl FnMut(Step)) -> Result<(), Damaged> {
        let b = self.key(state)?;
        if self.profile == FOOT {
            return self.walk(state, true, &mut out);
        }
        let n = self.view.ends(b)?.0;
        let around = self.around(n)?;
        let sb = around.get(b)?.0;
        for (o, sa) in around.iter() {
            let a = o ^ 1;
            if !self.open(a, sa) {
                continue;
            }
            let histories = self.rules.ending.get(&a).map_or(&[][..], |v| v);
            for &p in self.phases(a, sa) {
                let all = histories.iter().map(|id| HISTORY | id << 2 | p);
                for from in std::iter::once(a << 2 | p).chain(all) {
                    self.turn(from, (a, sa), (b, sb), n, &around, &mut |s| {
                        if s.state == state {
                            out(Step { state: from, ..s });
                        }
                    })?;
                }
            }
        }
        Ok(())
    }

    /// Both directions of a search on foot.
    /// Paths from here whose other end cannot be passed on foot.
    pub fn blind(&self, state: u32, mut out: impl FnMut(u32)) -> Result<(), Damaged> {
        let around = self.around(state >> 2)?;
        let own = phase_of(state) != phase::OPEN;
        for (d, s) in around.iter() {
            let u = if d & 1 == 0 { s.to } else { s.from };
            if s.restricted(FOOT) == own
                && s.kinds() & self.avoid == 0
                && self.open(d, s)
                && !self.shut.has(d / 2)
                && self.view.flags(u)? & node::block(FOOT) != 0
            {
                out(d);
            }
        }
        Ok(())
    }

    fn walk(&self, state: u32, back: bool, out: &mut impl FnMut(Step)) -> Result<(), Damaged> {
        let (v, p) = (state >> 2, phase_of(state));
        // Leaving or entering the residents' zone at this junction.
        let next = match (p, back) {
            (phase::START, false) | (phase::END, true) => Some(phase::OPEN),
            (phase::OPEN, false) => Some(phase::END),
            (phase::OPEN, true) => Some(phase::START),
            _ => None,
        };
        if let Some(p) = next {
            out(Step {
                state: v << 2 | p,
                weight: 0,
                segment: NONE,
                kinds: 0,
                limits: [0; 3],
            });
        }
        let around = self.around(v)?;
        let flags = around.flags;
        for (o, s) in around.iter() {
            let d = if back { o ^ 1 } else { o };
            if s.restricted(FOOT) != (p != phase::OPEN)
                || s.kinds() & self.avoid != 0
                || !self.open(d, s)
                || self.shut.has(d / 2)
            {
                continue;
            }
            let u = if o & 1 == 0 { s.to } else { s.from };
            let there = self.view.flags(u)?;
            if there & node::block(FOOT) != 0 {
                continue;
            }
            let grade = self.view.grade(d, FOOT)?;
            let Some(w) = cost::weight(s, FOOT, (d & 1) as usize, grade) else {
                continue;
            };
            let boards = s.flags & flag::FERRY != 0 && {
                let land = |l: &Around| l.iter().any(|(_, s)| s.class != class::FERRY);
                if back {
                    land(&*self.around(u)?)
                } else {
                    land(&around)
                }
            };
            let arrival = cost::arrival(if back { flags } else { there });
            out(Step {
                state: u << 2 | p,
                weight: w + if boards { 3000 } else { 0 } + arrival,
                segment: d,
                kinds: s.kinds(),
                limits: [0; 3],
            });
        }
        Ok(())
    }
}
