//! One part of a search through several graphs that meet on roads.
//!
//! From where a way enters a graph the search goes to every place where it
//! may leave it, all of them at once: Dijkstra's algorithm over the cells,
//! from which only the cells around those places are looked into. It goes on
//! bit by bit, so that the caller can keep the searches in several graphs at
//! the same cost: together they are one search, and its answer is exact.
//!
//! What lies towards the goal is looked at first (A*: P. Hart, N. Nilsson, B.
//! Raphael, A Formal Basis for the Heuristic Determination of Minimum Cost
//! Paths, 1968): labels hold the cost so far and the least that may remain, a
//! straight line at the speed that nobody exceeds.

use crate::cancel::Cancel;
use crate::cells::Opened;
use crate::format::{Damaged, NONE, TREE, phase, tree_levels};
use crate::heap::Labels;
use crate::over;
use crate::roads::{Roads, phase_of};
use crate::route::{
    Cut, Engine, Graph, Piece, RouteError, RouteRequest, RouteResponse, Router, Search, Waypoint,
    round,
};
use crate::snap::Snap;
use crate::spread::Ahead;
use crate::{Profile, guide};
use geocore::{Coord, geodesy};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Cost of a metre on the way to a road that is not the nearest one, 0.1 s.
const ASIDE: f64 = 10.0;
/// The clock is read once in this many steps.
const PATIENCE: u32 = 64;

/// A place on a road, from [`crate::Road::spot`]. It can be kept, but only
/// for the same file.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Spot {
    pub(crate) snap: Snap,
    /// Junctions at the ends of the road, so that doors that nobody comes
    /// near to cost no reading.
    pub(crate) ends: [u32; 2],
}

impl Spot {
    pub fn position(&self) -> [f64; 2] {
        self.snap.position
    }

    /// Number of the road segment in its graph.
    pub fn segment(&self) -> u32 {
        self.snap.segment
    }
}

/// Where a search may leave the graph: a place and whether the road is
/// travelled against its line.
pub type Door = (Spot, bool);

/// What a search has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Found {
    /// By number.
    Door(usize),
    Goal,
}

/// The goal of the whole way, wherever it is.
#[derive(Clone, Copy, Debug)]
pub struct Aim {
    pub goal: [f64; 2],
    /// Nobody gets nearer to it faster than that, metres per second.
    pub speed: f64,
}

impl Aim {
    /// The least cost from a place to the goal.
    fn rest(&self, from: Coord) -> u32 {
        let goal = Coord::from_degrees(self.goal[0], self.goal[1]);
        (geodesy::distance(from, goal) / self.speed * 10.0) as u32
    }
}

/// Where a way begins: `key` is what the caller knows it by.
#[derive(Clone, Copy)]
struct Entry {
    snap: Snap,
    directed: u32,
    cost: u32,
    key: Option<usize>,
}

struct Target {
    snap: Snap,
    directed: u32,
    what: Found,
    /// More than the way there costs.
    extra: u32,
}

/// The last thing before a target.
#[derive(Clone, Copy)]
enum Last {
    Label(u32),
    /// Nothing but a part of one road.
    Entry(u32),
}

pub struct Reach<'a> {
    engine: Engine<'a>,
    avoid: u32,
    aim: Aim,
    /// Of the cost with `rest`.
    labels: Labels,
    /// By label: the least that remains from there.
    rest: Vec<u32>,
    areas: Areas,
    opened: Opened,
    entries: Vec<Entry>,
    targets: Vec<Target>,
    /// Targets by directed segment, on foot by the junction before.
    by: HashMap<u32, Vec<u32>>,
    /// The least cost, the target and what was before it.
    arrived: HashMap<Found, (u32, u32, Last)>,
    fresh: Vec<(Found, u32)>,
}

impl Router {
    /// Can it be searched together with other graphs? Files up to 0.3 cannot.
    pub fn joins(&self) -> bool {
        self.has_cells()
    }

    /// The junction at the end of a road; for checks.
    #[doc(hidden)]
    pub fn junction(&self, (spot, against): &Door) -> Result<u32, RouteError> {
        let d = spot.snap.segment * 2 + u32::from(*against);
        Ok(self.view()?.ends(d)?.1)
    }

    /// Begins a search that may leave by `doors`. `start` and `goal` are the
    /// ends of the whole way, if they are here. The points of `r` are not
    /// looked at.
    pub fn reach(
        &self,
        r: &RouteRequest,
        doors: &[Door],
        start: Option<[f64; 2]>,
        goal: Option<[f64; 2]>,
        aim: Aim,
        cancel: &Cancel,
    ) -> Result<Reach<'_>, RouteError> {
        if !self.joins() {
            return Err(RouteError::NoRoute);
        }
        let mut engine = self.engine(r.profile, r.vehicle)?;
        engine.shut = self.shut(&r.avoid_areas, &r.booths)?;
        let avoid = r.avoided();
        let foot = r.profile == Profile::Foot;
        let mut targets: Vec<Target> = doors
            .iter()
            .enumerate()
            .map(|(i, (spot, against))| Target {
                snap: spot.snap,
                directed: spot.snap.segment * 2 + u32::from(*against),
                what: Found::Door(i),
                extra: 0,
            })
            .collect();
        let mut entries = Vec::new();
        for (end, point) in [start, goal].into_iter().enumerate() {
            let Some(p) = point else { continue };
            let all = engine.near(p, end, avoid, cancel)?;
            if all.is_empty() {
                return Err(RouteError::PointTooFar(end));
            }
            for (snap, dirs, extra) in all {
                let extra = (extra * ASIDE) as u32;
                for directed in dirs {
                    if end == 1 {
                        targets.push(Target {
                            snap,
                            directed,
                            what: Found::Goal,
                            extra,
                        });
                    } else {
                        entries.push(Entry {
                            snap,
                            directed,
                            cost: extra,
                            key: None,
                        });
                    }
                }
            }
        }
        if let Some(b) = r.depart_bearing {
            let fits = entries
                .iter()
                .map(|e| engine.heads(&e.snap, e.directed, b))
                .collect::<Result<Vec<_>, _>>()?;
            if fits.contains(&true) {
                let mut fits = fits.into_iter();
                entries.retain(|_| fits.next() == Some(true));
            }
        }
        let mut by: HashMap<u32, Vec<u32>> = HashMap::new();
        for (t, i) in targets.iter().zip(0..) {
            let door = doors.get(i as usize).map(|d| d.0.ends);
            let key = if foot {
                match door {
                    Some(ends) => ends[(t.directed & 1) as usize],
                    None => engine.view.ends(t.directed)?.0,
                }
            } else {
                t.directed
            };
            by.entry(key).or_default().push(i);
        }
        // Around both ends of the way there may be zones without through
        // traffic; around doors there are none.
        let (mut from, mut to) = (Vec::new(), Vec::new());
        for e in &entries {
            from.extend(engine.first_state(e.directed, true)?.map(|s| (s, 0)));
        }
        for t in targets.iter().filter(|t| t.what == Found::Goal) {
            let key = if foot {
                engine.view.ends(t.directed)?.0
            } else {
                t.directed
            };
            to.extend(engine.states(key)?.into_iter().map(|(_, s)| (s, 0)));
        }
        let mut steps = 0;
        let mut patience = || {
            steps += 1;
            if steps % PATIENCE == 0 && cancel.is_cancelled() {
                return Err(crate::query::Halt::Stopped);
            }
            Ok(())
        };
        let opened = {
            let Search::Cells(over::Search { net, .. }) = engine.search(avoid, cancel) else {
                return Err(RouteError::NoRoute);
            };
            let mut opened = net.opened(&from, &to, &mut patience)?;
            for (spot, _) in doors {
                for n in spot.ends {
                    opened.open(&net, n)?;
                }
            }
            opened
        };
        let mut out = Reach {
            engine,
            avoid,
            aim,
            labels: Labels::default(),
            rest: Vec::new(),
            areas: Areas::default(),
            opened,
            entries: Vec::new(),
            targets,
            by,
            arrived: HashMap::new(),
            fresh: Vec::new(),
        };
        for e in entries {
            out.begin(e)?;
        }
        Ok(out)
    }
}

impl Reach<'_> {
    /// A way comes in from another graph. `key` names it in [`Reach::way`].
    pub fn enter(
        &mut self,
        (spot, against): &Door,
        cost: u32,
        key: usize,
    ) -> Result<(), RouteError> {
        let directed = spot.snap.segment * 2 + u32::from(*against);
        if !self.engine.passable(directed) {
            return Ok(());
        }
        // Its cells have no costs from the middle of a road. What has gone
        // over them before stays right.
        let cancel = Cancel::default();
        if let Search::Cells(over::Search { net, .. }) = self.engine.search(self.avoid, &cancel) {
            for n in spot.ends {
                self.opened.open(&net, n)?;
            }
        }
        self.begin(Entry {
            snap: spot.snap,
            directed,
            cost,
            key: Some(key),
        })
    }

    fn begin(&mut self, e: Entry) -> Result<(), RouteError> {
        let n = self.entries.len() as u32;
        self.entries.push(e);
        let here = Cut::of(&e.snap).along(e.directed);
        let mut ahead = self.engine.part(e.directed, 1.0 - here)?;
        if e.key.is_some() && self.engine.profile == crate::cost::FOOT {
            // Otherwise a part of the step that is cut here.
            let next = self.engine.view.ends(e.directed)?.1;
            ahead += crate::cost::arrival(self.engine.view.flags(next)?);
        }
        let state = self.engine.first_state(e.directed, e.key.is_none())?;
        if let Some(s) = state {
            let whole = e.cost.saturating_add(ahead);
            let mut goal = Goalward {
                engine: &self.engine,
                aim: self.aim,
                labels: &mut self.labels,
                rest: &mut self.rest,
                areas: &mut self.areas,
            };
            goal.improve(s, whole, NONE, n)?;
        }
        // Ahead on the same road.
        for i in 0..self.targets.len() as u32 {
            let t = &self.targets[i as usize];
            let there = Cut::of(&t.snap).along(t.directed);
            if t.directed == e.directed && there >= here {
                let part = self.engine.part(t.directed, there - here)?;
                self.arrive(i, e.cost.saturating_add(part), Last::Entry(n));
            }
        }
        Ok(())
    }

    fn arrive(&mut self, target: u32, cost: u32, last: Last) {
        let t = &self.targets[target as usize];
        let cost = cost.saturating_add(t.extra);
        let old = self.arrived.get(&t.what);
        if old.is_none_or(|o| cost < o.0) {
            self.arrived.insert(t.what, (cost, target, last));
            self.fresh.push((t.what, cost));
        }
    }

    /// What was reached, or reached at a lower cost than before, since the
    /// last call.
    pub fn found(&mut self) -> Vec<(Found, u32)> {
        std::mem::take(&mut self.fresh)
    }

    /// A way to the goal over anything not found yet costs at least that.
    /// `None`: all is found.
    pub fn front(&mut self) -> Option<u32> {
        self.labels.peek()
    }

    /// Goes on until [`Reach::front`] is above this.
    pub fn run(&mut self, until: u32, cancel: &Cancel) -> Result<(), RouteError> {
        let foot = self.engine.profile == crate::cost::FOOT;
        let mut hits: Vec<(u32, u32, u32)> = Vec::new();
        let mut steps = 0u32;
        let mut disk = Ahead::new();
        loop {
            // Borrowed anew each time: what is found changes `self`.
            hits.clear();
            {
                let Search::Cells(over::Search { net, .. }) =
                    self.engine.search(self.avoid, cancel)
                else {
                    return Err(RouteError::NoRoute);
                };
                while hits.is_empty() {
                    if self.labels.peek().is_none_or(|d| d > until) {
                        return Ok(());
                    }
                    steps += 1;
                    if steps.is_multiple_of(PATIENCE) && cancel.is_cancelled() {
                        return Err(RouteError::Timeout);
                    }
                    let Some((label, d)) = self.labels.pop() else {
                        return Ok(());
                    };
                    disk.begin();
                    let state = self.labels.get(label).node;
                    let d = d - self.rest[label as usize];
                    if foot && let Some(all) = self.by.get(&(state >> 2)) {
                        for &i in all {
                            let t = &self.targets[i as usize];
                            if self
                                .engine
                                .accepts(t.directed, state, t.what == Found::Goal)?
                            {
                                let part = Cut::of(&t.snap).along(t.directed);
                                let part = self.engine.part(t.directed, part)?;
                                hits.push((i, d.saturating_add(part), label));
                            }
                        }
                    }
                    let mut failed = Ok(());
                    let mut goal = Goalward {
                        engine: &self.engine,
                        aim: self.aim,
                        labels: &mut self.labels,
                        rest: &mut self.rest,
                        areas: &mut self.areas,
                    };
                    net.forward(state, &self.opened, |s, c, via| {
                        let cost = d.saturating_add(c);
                        let own = match goal.improve(s, cost, label, via) {
                            Ok(Some(own)) => own,
                            Ok(None) => return,
                            Err(e) => {
                                failed = Err(e);
                                return;
                            }
                        };
                        // The cells before all targets are looked into, so
                        // their roads are come to by road.
                        if foot || via != 0 {
                            return;
                        }
                        let mut add = || -> Result<(), Damaged> {
                            let key = net.roads.key(s)?;
                            for &i in self.by.get(&key).into_iter().flatten() {
                                let t = &self.targets[i as usize];
                                if self.engine.accepts(key, s, t.what == Found::Goal)? {
                                    let rest = 1.0 - Cut::of(&t.snap).along(key);
                                    let rest = self.engine.part(key, rest)?;
                                    hits.push((i, cost.saturating_sub(rest), own));
                                }
                            }
                            Ok(())
                        };
                        if let Err(e) = add() {
                            failed = Err(e);
                        }
                    })?;
                    failed?;
                    let next = disk.next(&self.labels);
                    net.read(&next, &mut self.areas, |areas, state| {
                        let mut to = Vec::new();
                        net.forward(state, &self.opened, |s, _, _| to.push(s))?;
                        for s in to {
                            areas.rest(&self.engine, &self.aim, s)?;
                        }
                        Ok(())
                    });
                }
            }
            for (i, cost, label) in std::mem::take(&mut hits) {
                self.arrive(i, cost, Last::Label(label));
            }
        }
    }

    /// The best way to what was found, and the key of the entry it begins at;
    /// `None`: at the start. `from` and `to`: the points as they were asked
    /// for, which the road may only be near to.
    pub fn way(
        &self,
        what: Found,
        r: &RouteRequest,
        from: impl FnOnce(Option<usize>) -> [f64; 2],
        to: [f64; 2],
        cancel: &Cancel,
    ) -> Result<(Option<usize>, RouteResponse), RouteError> {
        let &(_, target, last) = self.arrived.get(&what).ok_or(RouteError::NoRoute)?;
        let e = &self.engine;
        let t = &self.targets[target as usize];
        let goal = Cut::of(&t.snap);
        let foot = e.profile == crate::cost::FOOT;
        let mut pieces = Vec::new();
        let entry = match last {
            Last::Entry(n) => {
                let entry = &self.entries[n as usize];
                let start = Cut::of(&entry.snap);
                pieces.push(Piece::new(entry.directed, Some(start), Some(goal), 0));
                entry
            }
            Last::Label(l) => {
                let mut moves = Vec::new();
                let spent = |n: u32| self.labels.get(n).dist - self.rest[n as usize];
                let mut n = l;
                let mut l = self.labels.get(l);
                while l.parent != NONE {
                    let p = self.labels.get(l.parent);
                    moves.push((p.node, l.node, l.via, spent(n) - spent(l.parent)));
                    (n, l) = (l.parent, p);
                }
                let entry = &self.entries[l.via as usize];
                let start = Cut::of(&entry.snap);
                pieces.push(Piece::new(entry.directed, Some(start), None, 0));
                let Search::Cells(over::Search { net, .. }) = e.search(self.avoid, cancel) else {
                    return Err(RouteError::NoRoute);
                };
                moves.reverse();
                let steps = net.unpack_all(&mut Labels::default(), &moves, cancel)?;
                for (_, _, s) in steps.iter().flatten().filter(|(_, _, s)| s.segment != NONE) {
                    let junction = s.weight.saturating_sub(e.weight(s.segment)?);
                    pieces.push(Piece::new(s.segment, None, None, junction));
                }
                if foot {
                    pieces.push(Piece::new(t.directed, None, None, 0));
                }
                if let Some(p) = pieces.last_mut() {
                    p.finish(goal);
                }
                entry
            }
        };
        let snaps = [entry.snap, t.snap];
        let ask = RouteRequest {
            points: vec![from(entry.key), to],
            ..r.clone()
        };
        let route = e.assemble(&ask, &[pieces], &snaps, cancel)?;
        let waypoints = snaps
            .iter()
            .map(|s| {
                let name = e.view.name(e.view.seg(s.segment * 2)?.name)?;
                Ok(Waypoint {
                    position: s.position,
                    distance: round(s.distance),
                    name: guide::localized(&name, r.lang).to_owned(),
                })
            })
            .collect::<Result<_, Damaged>>()?;
        Ok((
            entry.key,
            RouteResponse {
                routes: vec![route],
                waypoints,
            },
        ))
    }
}

/// The least that remains from a part of the map, by its number. For the many
/// ways over a cell the places where they end would have to be read from all
/// over the file; boxes of a few hundred roads are few and lie together.
#[derive(Default)]
struct Areas(HashMap<u32, u32>);

impl Areas {
    /// 256 roads, neighbours on the map.
    const LEVEL: usize = 1;

    fn rest(&mut self, e: &Engine, aim: &Aim, state: u32) -> Result<u32, Damaged> {
        let Graph::Cells { rules, .. } = &e.graph else {
            return Err(Damaged);
        };
        let roads = Roads {
            view: e.view,
            profile: e.profile,
            rules,
            avoid: 0,
            fits: &[],
            shut: &crate::shut::OPEN,
        };
        let key = roads.key(state)?;
        if e.profile == crate::cost::FOOT {
            return Ok(aim.rest(e.view.node(key)?));
        }
        let levels = tree_levels(e.view.segs.len());
        let level = Self::LEVEL.min(levels.len().saturating_sub(1));
        let n = key as usize / 2 / TREE.pow(level as u32 + 1);
        if let Some(r) = self.0.get(&(n as u32)) {
            return Ok(*r);
        }
        let first: usize = levels[..level].iter().sum();
        let b = e.view.tree_box(first + n).ok_or(Damaged)?;
        let goal = Coord::from_degrees(aim.goal[0], aim.goal[1]);
        // The box that holds them all has its place nearest to the goal.
        let near = Coord::new(goal.lon.clamp(b[0], b[2]), goal.lat.clamp(b[1], b[3]));
        let rest = aim.rest(near);
        self.0.insert(n as u32, rest);
        Ok(rest)
    }
}

/// Labels of a search that goes towards the goal.
struct Goalward<'s, 'a> {
    engine: &'s Engine<'a>,
    aim: Aim,
    labels: &'s mut Labels,
    rest: &'s mut Vec<u32>,
    areas: &'s mut Areas,
}

impl Goalward<'_, '_> {
    /// Notes a way to a state if it is better than what is known: a label
    /// keeps the way it was reached. Its number then.
    fn improve(
        &mut self,
        state: u32,
        cost: u32,
        parent: u32,
        via: u32,
    ) -> Result<Option<u32>, Damaged> {
        let old = self.labels.find(state);
        let rest = match old {
            Some(l) => self.rest[l as usize],
            None => self.areas.rest(self.engine, &self.aim, state)?,
        };
        let whole = cost.saturating_add(rest);
        if old.is_some_and(|l| self.labels.get(l).dist <= whole) {
            return Ok(None);
        }
        self.labels.improve(state, whole, parent, via);
        if old.is_none() {
            self.rest.push(rest);
        }
        Ok(self.labels.find(state))
    }
}

impl Engine<'_> {
    fn part(&self, d: u32, share: f64) -> Result<u32, Damaged> {
        Ok((f64::from(self.weight(d)?) * share).round() as u32)
    }

    /// The state at the end of a segment on which a way begins, or comes in
    /// from another graph by it: then it passes through.
    pub(crate) fn first_state(&self, d: u32, begins: bool) -> Result<Option<u32>, Damaged> {
        let foot = self.profile == crate::cost::FOOT;
        let phase = if begins && self.view.seg(d)?.restricted(self.profile) {
            phase::START
        } else {
            phase::OPEN
        };
        let all = self.states(if foot { self.view.ends(d)?.1 } else { d })?;
        let mut all = all.into_iter();
        // Of roads the one to begin in is the first.
        let one = all.find(|(p, _)| begins && !foot || *p == phase);
        Ok(one.map(|(_, s)| s))
    }

    /// May a way in this state end on the segment, or leave by it?
    fn accepts(&self, d: u32, state: u32, goal: bool) -> Result<bool, Damaged> {
        let open = phase_of(state) == phase::OPEN;
        if goal && self.profile != crate::cost::FOOT {
            return Ok(true);
        }
        if !goal {
            return Ok(open);
        }
        Ok(self.view.seg(d)?.restricted(self.profile) != open)
    }
}
