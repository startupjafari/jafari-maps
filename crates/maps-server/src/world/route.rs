//! Routes through several countries. Every country has a road graph of its
//! own; they are joined where a road passes the line between the
//! territories: the point is on that road in both graphs. All countries on
//! the way are searched at the same time, as if they were one graph, so the
//! way is the fastest of all over the roads that may be used.

use super::World;
use super::border::Way;
use geocore::{Coord, geodesy};
use routing::{
    Aim, Cancel, Door, Found, Lang, Maneuver, Matrix, MatrixRequest, Modifier, Profile, Reach,
    Route, RouteError, RouteRequest, RouteResponse, Step, Waypoint,
};
use serde::Serialize;
use std::collections::btree_map::{BTreeMap, Entry};

/// How far the search in one country may go ahead of the others, 0.1 s: they
/// take turns less often, and little is searched in vain.
const AHEAD: u32 = 6_000;

/// So near to an end of the way all roads over a border are looked at,
/// farther only the main ones, metres.
const NEAR: f64 = 50_000.0;

/// Where a route passes from one country to another.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Crossing {
    position: [f64; 2],
    /// Datasets.
    from: String,
    to: String,
    /// Whether the map shows a checkpoint on this road. Whether it is open,
    /// and for whom, is not known.
    checkpoint: bool,
    /// Which part of the route, from 0.
    leg: usize,
}

pub enum Trouble {
    /// The point has no country with a road graph.
    NoRoads(usize),
    /// No way over the borders.
    NoWay,
    /// The dataset is needed to tell about damage.
    Route(Option<usize>, RouteError),
}

fn degrees(c: Coord) -> [f64; 2] {
    [c.lon_deg(), c.lat_deg()]
}

fn coord(p: [f64; 2]) -> Coord {
    Coord::from_degrees(p[0], p[1])
}

fn apart(a: [f64; 2], b: [f64; 2]) -> f64 {
    geodesy::distance(coord(a), coord(b))
}

/// Nobody comes nearer to the goal faster, metres per second. Those who walk
/// are faster on ferries, but no walk is long enough for that to matter much.
fn fastest(p: Profile) -> f64 {
    match p {
        Profile::Car => 36.0,
        Profile::Truck => 25.0,
        Profile::Bicycle => 8.0,
        Profile::Foot => 3.0,
    }
}

/// One stretch inside a country.
struct Hop {
    set: usize,
    answer: RouteResponse,
    /// The road it leaves by; `None`: it ends at the goal.
    exit: Option<Way>,
}

/// The search in one of the countries.
struct Part<'a> {
    reach: Reach<'a>,
    /// By the number of the door.
    ways: Vec<&'a Way>,
}

fn end_bearing(r: &Route) -> Option<f64> {
    let mut back = r.geometry.windows(2).rev();
    let w = back.find(|w| apart(w[0], w[1]) > 1.0)?;
    Some(geodesy::bearing(coord(w[0]), coord(w[1])).rem_euclid(360.0))
}

/// The parts of an answer; one for the whole route.
pub struct Joined {
    pub route: Route,
    pub waypoints: Vec<Waypoint>,
    pub crossings: Vec<Crossing>,
    /// Datasets whose roads were used.
    pub sets: Vec<usize>,
}

impl World {
    /// The dataset whose roads are used at a place: the one that answers for
    /// it, or a neighbour that covers it too when that one has no graph.
    pub fn roads_at(&self, c: Coord) -> Option<usize> {
        let mut sets = self.partition.sets_at(c).into_iter();
        sets.find(|n| self.members[*n].router.is_some())
    }

    /// Is it certain that no roads lead from one country to the other, as from
    /// Europe to America? Otherwise a search would look at all the roads of a
    /// continent to find that out.
    fn apart(&self, [from, to]: [usize; 2], p: Profile) -> bool {
        let mut seen = vec![false; self.members.len()];
        let mut queue = vec![from];
        while let Some(set) = queue.pop() {
            if set == to {
                return false;
            }
            if std::mem::replace(&mut seen[set], true) {
                continue;
            }
            let Some(ways) = self.known_ways(set) else {
                return false; // not certain yet
            };
            let open = ways.iter().filter(|w| w.open[p as usize]);
            queue.extend(open.map(|w| w.to).filter(|n| !seen[*n]));
        }
        true
    }

    /// Begins the search in a country.
    fn part<'a>(
        &'a self,
        r: &RouteRequest,
        set: usize,
        [start, goal]: [Option<[f64; 2]>; 2],
        all: bool,
        cancel: &Cancel,
    ) -> Result<Part<'a>, RouteError> {
        let Some(router) = &self.members[set].router else {
            return Err(RouteError::NoRoute);
        };
        let drives = matches!(r.profile, Profile::Car | Profile::Truck);
        let ways: Vec<&Way> = self
            .ways(set, cancel)?
            .iter()
            .filter(|w| w.open[r.profile as usize])
            .filter(|w| w.checkpoint || w.through || !drives)
            .filter(|w| {
                let near = |p: &[f64; 2]| apart(degrees(w.at), *p) < NEAR;
                all || w.main[usize::from(!drives)] || r.points.iter().any(near)
            })
            .collect();
        let aim = Aim {
            goal: r.points[1],
            speed: fastest(r.profile),
        };
        let doors: Vec<Door> = ways.iter().map(|w| w.out).collect();
        Ok(Part {
            reach: router.reach(r, &doors, start, goal, aim, cancel)?,
            ways,
        })
    }

    /// The way between two points in any countries.
    fn pair(
        &self,
        r: &RouteRequest,
        points: [[f64; 2]; 2],
        sets: [usize; 2],
        bearing: Option<f64>,
        cancel: &Cancel,
    ) -> Result<Vec<Hop>, Trouble> {
        let ask = RouteRequest {
            points: points.to_vec(),
            alternatives: 0,
            depart_bearing: bearing,
            ..r.clone()
        };
        let damaged = |n: usize| move |e| Trouble::Route(Some(n), e);
        if sets[0] == sets[1]
            && let Some(router) = &self.members[sets[0]].router
        {
            // Nobody leaves the country without need.
            match router.route_with(&ask, cancel) {
                Err(RouteError::NoRoute) => {}
                done => {
                    return Ok(vec![Hop {
                        set: sets[0],
                        answer: done.map_err(damaged(sets[0]))?,
                        exit: None,
                    }]);
                }
            }
        }
        if !sets.iter().all(|s| self.joins(*s)) || self.apart(sets, r.profile) {
            return Err(Trouble::NoWay);
        }
        match self.seek(&ask, points, sets, false, cancel) {
            // Before that is said, the small roads too.
            Err(Trouble::NoWay) => self.seek(&ask, points, sets, true, cancel),
            done => done,
        }
    }

    /// The search over borders. `all`: also by small roads far from both ends.
    fn seek(
        &self,
        ask: &RouteRequest,
        points: [[f64; 2]; 2],
        sets: [usize; 2],
        all: bool,
        cancel: &Cancel,
    ) -> Result<Vec<Hop>, Trouble> {
        let damaged = |n: usize| move |e| Trouble::Route(Some(n), e);
        let ends = |set: usize| [0, 1].map(|i| (sets[i] == set).then_some(points[i]));
        let mut parts: BTreeMap<usize, Part> = BTreeMap::new();
        for s in sets {
            if let Entry::Vacant(v) = parts.entry(s) {
                v.insert(
                    self.part(ask, s, ends(s), all, cancel)
                        .map_err(damaged(s))?,
                );
            }
        }
        // Where ways passed from country to country: from which, by which door.
        let mut passed: Vec<(usize, usize)> = Vec::new();
        let mut best = u32::MAX;
        let mut turn = sets[0];
        loop {
            // What was found leads into the neighbours, and there perhaps
            // over the next border at once.
            let mut fresh = vec![turn];
            while let Some(set) = fresh.pop() {
                let Some(part) = parts.get_mut(&set) else {
                    continue;
                };
                for (what, cost) in part.reach.found() {
                    let door = match what {
                        Found::Goal => {
                            best = best.min(cost);
                            continue;
                        }
                        Found::Door(n) => n,
                    };
                    if cost >= best {
                        continue;
                    }
                    let way = parts[&set].ways[door];
                    let next = match parts.entry(way.to) {
                        Entry::Occupied(o) => o.into_mut(),
                        Entry::Vacant(v) => v.insert(
                            self.part(ask, way.to, [None; 2], all, cancel)
                                .map_err(damaged(way.to))?,
                        ),
                    };
                    let key = passed.len();
                    passed.push((set, door));
                    let entered = next.reach.enter(&way.into, cost, key);
                    entered.map_err(damaged(way.to))?;
                    fresh.push(way.to);
                }
            }
            // The country that is behind goes on until it is ahead.
            let mut fronts: Vec<(u32, usize)> = parts
                .iter_mut()
                .filter_map(|(s, p)| Some((p.reach.front()?, *s)))
                .collect();
            fronts.sort_unstable();
            let Some(&(least, set)) = fronts.first() else {
                break;
            };
            if least >= best {
                break;
            }
            let until = fronts.get(1).map_or(least, |f| f.0);
            let until = until.saturating_add(AHEAD).min(best);
            if let Some(p) = parts.get_mut(&set) {
                p.reach.run(until, cancel).map_err(damaged(set))?;
            }
            turn = set;
        }
        if best == u32::MAX {
            return Err(Trouble::NoWay);
        }
        // Back from the goal.
        let mut hops = Vec::new();
        let (mut set, mut what) = (sets[1], Found::Goal);
        loop {
            let part = &parts[&set];
            let exit = match what {
                Found::Goal => None,
                Found::Door(n) => Some(part.ways[n].clone()),
            };
            let to = exit.as_ref().map_or(points[1], |w| degrees(w.at));
            let from = |key: Option<usize>| match key {
                None => points[0],
                Some(k) => degrees(parts[&passed[k].0].ways[passed[k].1].at),
            };
            let answer = part.reach.way(what, ask, from, to, cancel);
            let (key, answer) = answer.map_err(damaged(set))?;
            hops.push(Hop { set, answer, exit });
            let Some(k) = key else { break };
            // Costs only fall on the way back, so it ends.
            set = passed[k].0;
            what = Found::Door(passed[k].1);
        }
        hops.reverse();
        Ok(hops)
    }

    /// A route through all points, over borders where needed. `sets` are the
    /// countries of the points, from [`World::roads_at`].
    pub fn route(
        &self,
        r: &RouteRequest,
        sets: &[usize],
        cancel: &Cancel,
    ) -> Result<Joined, Trouble> {
        let once = |r: &RouteRequest| self.route_once(r, sets, cancel);
        routing::free(r, once, |j| std::slice::from_mut(&mut j.route))
    }

    fn route_once(
        &self,
        r: &RouteRequest,
        sets: &[usize],
        cancel: &Cancel,
    ) -> Result<Joined, Trouble> {
        let mut out: Option<Joined> = None;
        let mut bearing = r.depart_bearing;
        for (i, w) in r.points.windows(2).enumerate() {
            let hops = self
                .pair(r, [w[0], w[1]], [sets[i], sets[i + 1]], bearing, cancel)
                .map_err(|t| match t {
                    Trouble::Route(s, RouteError::PointTooFar(n)) => {
                        Trouble::Route(s, RouteError::PointTooFar(n + i))
                    }
                    t => t,
                })?;
            let part = self.join(hops, r.lang, i);
            bearing = end_bearing(&part.route);
            out = Some(match out {
                None => part,
                Some(all) => append(all, part),
            });
        }
        out.ok_or(Trouble::Route(None, RouteError::TooFewPoints))
    }

    /// Times between many places, in one country or in several. A place that
    /// has no roads is left without numbers.
    pub fn matrix(&self, r: &MatrixRequest, cancel: &Cancel) -> Result<Matrix, Trouble> {
        let sets: Vec<_> = r.points.iter().map(|p| self.roads_at(coord(*p))).collect();
        let rows = r.rows();
        let mut out = Matrix::empty(rows.len(), r.points.len());
        let mut all: Vec<usize> = sets.iter().flatten().copied().collect();
        all.sort_unstable();
        all.dedup();
        for set in all {
            let Some(router) = &self.members[set].router else {
                continue;
            };
            let own: Vec<usize> = (0..sets.len()).filter(|i| sets[*i] == Some(set)).collect();
            let from: Vec<usize> = (0..rows.len())
                .filter(|n| own.contains(&rows[*n]))
                .collect();
            // One point alone still has to be put on its road.
            let mut points: Vec<_> = own.iter().map(|i| r.points[*i]).collect();
            if points.len() < 2 {
                points.push(points[0]);
            }
            let place = |n: &usize| own.iter().position(|i| *i == rows[*n]);
            let part = MatrixRequest {
                points,
                sources: Some(from.iter().filter_map(place).collect()),
                ..r.clone()
            };
            let found = router
                .matrix(&part, cancel)
                .map_err(|e| Trouble::Route(Some(set), e))?;
            for ((n, times), metres) in from.iter().zip(found.durations).zip(found.distances) {
                for (k, i) in own.iter().enumerate() {
                    out.durations[*n][*i] = times[k];
                    out.distances[*n][*i] = metres[k];
                }
            }
            for (i, w) in own.iter().zip(found.waypoints) {
                out.waypoints[*i] = w;
            }
        }
        // What is left goes over a border, or around through a neighbour.
        for (n, from) in rows.iter().enumerate() {
            for to in 0..sets.len() {
                let (Some(a), Some(b)) = (sets[*from], sets[to]) else {
                    continue;
                };
                let known = out.durations[n][to].is_some();
                if known || out.waypoints[*from].is_none() || out.waypoints[to].is_none() {
                    continue;
                }
                let ask = RouteRequest {
                    profile: r.profile,
                    points: vec![r.points[*from], r.points[to]],
                    alternatives: 0,
                    lang: r.lang,
                    avoid: Vec::new(),
                    depart_bearing: None,
                    vehicle: r.vehicle,
                    avoid_areas: Vec::new(),
                    booths: Vec::new(),
                };
                match self.route(&ask, &[a, b], cancel) {
                    Ok(found) => {
                        out.durations[n][to] = Some(found.route.duration);
                        out.distances[n][to] = Some(found.route.distance);
                    }
                    Err(Trouble::Route(_, e)) if e.status() != 404 => {
                        return Err(Trouble::Route(Some(a), e));
                    }
                    Err(_) => {}
                }
            }
        }
        Ok(out)
    }

    /// One leg of stretches in several countries.
    fn join(&self, hops: Vec<Hop>, lang: Lang, leg: usize) -> Joined {
        let mut crossings = Vec::new();
        let mut all: Option<(Route, Vec<Waypoint>)> = None;
        let mut sets = Vec::new();
        let mut before: Option<(usize, Way)> = None;
        for h in hops {
            let mut next = h.answer.routes.into_iter().next().unwrap_or(EMPTY);
            let border = before.take().and_then(|(from, e)| {
                // Parts of one country.
                let to = self.countries(h.set);
                if self.countries(from).iter().any(|c| to.contains(c)) {
                    return None;
                }
                let (a, b) = (&self.members[from], &self.members[h.set]);
                crossings.push(Crossing {
                    position: degrees(e.at),
                    from: a.manifest.id.clone(),
                    to: b.manifest.id.clone(),
                    checkpoint: e.checkpoint,
                    leg,
                });
                Some(phrase(name(a, lang), name(b, lang), lang))
            });
            sets.push(h.set);
            before = h.exit.map(|e| (h.set, e));
            all = Some(match all {
                None => (next, h.answer.waypoints),
                Some((mut route, mut points)) => {
                    seam(&mut route, &mut next, border);
                    points.pop();
                    points.extend(h.answer.waypoints.into_iter().next_back());
                    (route, points)
                }
            });
        }
        let (route, waypoints) = all.unwrap_or((EMPTY, Vec::new()));
        Joined {
            route,
            waypoints,
            crossings,
            sets,
        }
    }
}

const EMPTY: Route = Route {
    distance: 0.0,
    duration: 0.0,
    geometry: Vec::new(),
    bbox: [0.0; 4],
    legs: Vec::new(),
    structures: Vec::new(),
    tolls: Vec::new(),
};

fn name(d: &crate::data::Dataset, lang: Lang) -> &str {
    let key = match lang {
        Lang::Kk => "kk",
        Lang::Ru => "ru",
        Lang::En => "en",
    };
    let names = &d.manifest.names;
    names.get(key).unwrap_or(&d.manifest.id)
}

fn phrase(from: &str, to: &str, lang: Lang) -> String {
    match lang {
        Lang::Kk => format!("Шекарадан өтіңіз: {from} → {to}"),
        Lang::Ru => format!("Пересеките границу: {from} → {to}"),
        Lang::En => format!("Cross the border: {from} → {to}"),
    }
}

/// Makes the last leg of `a` go on with the only leg of `b`. `border` is said
/// at the seam.
fn seam(a: &mut Route, b: &mut Route, border: Option<String>) {
    let shift = put_geometry(a, b);
    let Some(leg) = b.legs.pop() else { return };
    let Some(last) = a.legs.last_mut() else {
        return;
    };
    last.steps.pop(); // arrival at the border
    last.distance = round(last.distance + leg.distance);
    last.duration = round(last.duration + leg.duration);
    let mut steps = leg.steps.into_iter();
    if let Some(mut first) = steps.next() {
        first.geometry_index += shift;
        match (border, last.steps.last_mut()) {
            (None, Some(s)) => {
                s.distance += first.distance;
                s.duration += first.duration;
            }
            (border, _) => last.steps.push(Step {
                maneuver: Maneuver::Continue,
                modifier: Some(Modifier::Straight),
                instruction: border.unwrap_or_default(),
                ..first
            }),
        }
    }
    last.steps.extend(steps.map(|mut s| {
        s.geometry_index += shift;
        s
    }));
}

fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// Adds the line, length and time of `b`; how far its indexes move.
fn put_geometry(a: &mut Route, b: &mut Route) -> usize {
    // The first point of `b` is the last one of `a`.
    let shift = a.geometry.len().saturating_sub(1);
    a.geometry.pop();
    a.geometry.append(&mut b.geometry);
    a.distance = round(a.distance + b.distance);
    a.duration = round(a.duration + b.duration);
    for i in 0..2 {
        a.bbox[i] = a.bbox[i].min(b.bbox[i]);
        a.bbox[i + 2] = a.bbox[i + 2].max(b.bbox[i + 2]);
    }
    let moved = b.structures.iter();
    let moved = moved.map(|(x, y)| (x + shift as u32, y + shift as u32));
    a.structures.extend(moved);
    a.tolls.append(&mut b.tolls);
    shift
}

/// Makes `b` the next legs of `a`.
fn append(mut a: Joined, mut b: Joined) -> Joined {
    let shift = put_geometry(&mut a.route, &mut b.route);
    a.route.legs.extend(b.route.legs.into_iter().map(|mut l| {
        for s in &mut l.steps {
            s.geometry_index += shift;
        }
        l
    }));
    a.waypoints.extend(b.waypoints.into_iter().skip(1));
    a.crossings.extend(b.crossings);
    a.sets.extend(b.sets);
    a
}
