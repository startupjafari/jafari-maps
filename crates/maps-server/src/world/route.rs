//! Routes through several countries. Every country has a road graph of its
//! own; they are joined where a road passes the line between the
//! territories: the point is on that road in both graphs. The way is the
//! fastest one over such points among those that were tried.

use super::World;
use geobuild::compose;
use geocore::{BBox, Coord, geodesy};
use routing::{
    Cancel, Lang, Maneuver, Modifier, Profile, Route, RouteError, RouteRequest, RouteResponse,
    Step, Waypoint,
};
use serde::Serialize;
use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashSet};
use std::rc::Rc;

/// Searches in the graphs of countries for one pair of points.
const CALLS: usize = 64;
/// Roads out of a country that are tried from one place.
const TRIED: usize = 8;
/// A checkpoint this near belongs to the road, metres.
const CHECKPOINT: f64 = 3_000.0;
/// Of roads that leave a country so close together one is enough, metres.
const TOGETHER: f64 = 500.0;
/// The road must be this near to its own point in the other graph, metres.
const SAME_ROAD: f64 = 60.0;

/// A road out of a country.
#[derive(Clone, Debug)]
pub struct Exit {
    at: Coord,
    to: usize,
    class: u8,
    through: bool,
    /// The data show a border checkpoint on this road.
    checkpoint: bool,
    open: [bool; 4],
}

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

/// Nobody is faster on a straight line, metres per second.
fn fastest(p: Profile) -> f64 {
    match p {
        Profile::Car => 36.0,
        Profile::Truck => 25.0,
        Profile::Bicycle => 8.0,
        Profile::Foot => 1.6,
    }
}

/// One stretch inside a country.
struct Hop {
    set: usize,
    answer: RouteResponse,
    /// The road it leaves by; `None`: it ends at the goal.
    exit: Option<Exit>,
}

/// How a place was reached.
struct Trip {
    at: [f64; 2],
    set: usize,
    spent: f64,
    last: Option<(Rc<Trip>, Hop)>,
}

impl Trip {
    fn visited(&self, set: usize) -> bool {
        self.set == set || self.last.as_ref().is_some_and(|(t, _)| t.visited(set))
    }

    fn bearing(&self) -> Option<f64> {
        let (_, hop) = self.last.as_ref()?;
        end_bearing(hop.answer.routes.first()?)
    }
}

fn end_bearing(r: &Route) -> Option<f64> {
    let mut back = r.geometry.windows(2).rev();
    let w = back.find(|w| apart(w[0], w[1]) > 1.0)?;
    Some(geodesy::bearing(coord(w[0]), coord(w[1])).rem_euclid(360.0))
}

/// Something to try next: the least total time first.
struct Try {
    total: f64,
    from: Rc<Trip>,
    exit: Option<Exit>,
    answer: Option<RouteResponse>,
}

impl PartialEq for Try {
    fn eq(&self, o: &Self) -> bool {
        self.cmp(o).is_eq()
    }
}
impl Eq for Try {}
impl PartialOrd for Try {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Try {
    fn cmp(&self, o: &Self) -> Ordering {
        o.total.total_cmp(&self.total)
    }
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

    /// Roads out of a country. The first time all its border is looked
    /// through.
    fn exits(&self, set: usize) -> Result<&[Exit], RouteError> {
        if let Some(e) = self.exits[set].get() {
            return Ok(e);
        }
        let found = self.find_exits(set)?;
        Ok(self.exits[set].get_or_init(|| found))
    }

    fn find_exits(&self, set: usize) -> Result<Vec<Exit>, RouteError> {
        let Some(router) = &self.members[set].router else {
            return Ok(Vec::new());
        };
        let mut checkpoints = router.checkpoints()?;
        // Where the territories do not meet nothing has to be read.
        let border = |b: &BBox| self.partition.sets_in(b).len() > 1;
        let mut out: Vec<Exit> = Vec::new();
        router.roads_in(border, |road| {
            for (at, a, b) in compose::crossing(&self.partition, road.line) {
                let (to, against) = match (a == set, b == set) {
                    (true, _) => (b, false),
                    (_, true) => (a, true),
                    _ => continue,
                };
                let open = Profile::ALL.map(|p| road.open(p, against));
                if self.members[to].router.is_some() && open.contains(&true) {
                    out.push(Exit {
                        at,
                        to,
                        class: road.class,
                        through: road.through(),
                        checkpoint: false,
                        open,
                    });
                }
            }
        })?;
        for n in out.iter().map(|e| e.to).collect::<HashSet<_>>() {
            if let Some(r) = &self.members[n].router {
                checkpoints.extend(r.checkpoints()?);
            }
        }
        checkpoints.sort_unstable_by_key(|c| c.lat);
        // Millionths of a degree or finer: never less than the real reach.
        let reach = (CHECKPOINT / 110_000.0 * geocore::coord::SCALE) as i32;
        for e in &mut out {
            let first = checkpoints.partition_point(|c| c.lat < e.at.lat.saturating_sub(reach));
            e.checkpoint = checkpoints[first..]
                .iter()
                .take_while(|c| c.lat <= e.at.lat.saturating_add(reach))
                .any(|c| geodesy::distance(*c, e.at) <= CHECKPOINT);
        }
        // The better road of those that are side by side.
        out.sort_by_key(|e| (!e.checkpoint, e.class, e.at.lon, e.at.lat));
        let mut kept: Vec<Exit> = Vec::new();
        for e in out {
            let known = kept.iter().any(|k| {
                k.to == e.to
                    && (0..4).all(|p| k.open[p] || !e.open[p])
                    && geodesy::distance(k.at, e.at) < TOGETHER
            });
            if !known {
                kept.push(e);
            }
        }
        Ok(kept)
    }

    /// Roads worth trying. Where a border has checkpoints only roads with
    /// one count: the others are tracks nobody may use to pass.
    fn worth(&self, t: &Trip, goal: [f64; 2], p: Profile) -> Result<Vec<Exit>, RouteError> {
        let all = self.exits(t.set)?;
        let guarded: HashSet<usize> = all.iter().filter(|e| e.checkpoint).map(|e| e.to).collect();
        let drives = matches!(p, Profile::Car | Profile::Truck);
        let mut list: Vec<(f64, &Exit)> = all
            .iter()
            .filter(|e| e.open[p as usize] && !t.visited(e.to))
            .filter(|e| e.checkpoint || !guarded.contains(&e.to))
            .filter(|e| e.checkpoint || e.through || !drives)
            .map(|e| {
                let at = degrees(e.at);
                (apart(t.at, at) + apart(at, goal), e)
            })
            .collect();
        list.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The nearest ones may all lead to one country.
        let mut per = std::collections::HashMap::new();
        list.retain(|(_, e)| {
            let n = per.entry(e.to).or_insert(0);
            *n += 1;
            *n <= TRIED / 2 + 1
        });
        list.truncate(TRIED);
        Ok(list.into_iter().map(|(_, e)| e.clone()).collect())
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
        let [start, goal] = points;
        let speed = fastest(r.profile);
        let mut queue = BinaryHeap::new();
        let first = Rc::new(Trip {
            at: start,
            set: sets[0],
            spent: 0.0,
            last: None,
        });
        let mut done: HashSet<(usize, i32, i32)> = HashSet::new();
        let damaged = |n: usize| move |e| Trouble::Route(Some(n), e);
        let expand = |queue: &mut BinaryHeap<Try>, t: &Rc<Trip>| -> Result<(), Trouble> {
            if t.set == sets[1] {
                queue.push(Try {
                    total: t.spent + apart(t.at, goal) / speed,
                    from: t.clone(),
                    exit: None,
                    answer: None,
                });
            }
            // A country is left only to get to another one.
            if t.set == sets[1] && t.last.is_some() {
                return Ok(());
            }
            for e in self.worth(t, goal, r.profile).map_err(damaged(t.set))? {
                let at = degrees(e.at);
                queue.push(Try {
                    total: t.spent + (apart(t.at, at) + apart(at, goal)) / speed,
                    from: t.clone(),
                    exit: Some(e),
                    answer: None,
                });
            }
            Ok(())
        };
        expand(&mut queue, &first)?;
        let mut calls = 0;
        let mut why = Trouble::NoWay;
        while let Some(t) = queue.pop() {
            let set = t.from.set;
            let Some(answer) = t.answer else {
                if calls == CALLS {
                    break;
                }
                calls += 1;
                let Some(router) = &self.members[set].router else {
                    continue;
                };
                let to = t.exit.as_ref().map_or(goal, |e| degrees(e.at));
                let ask = RouteRequest {
                    points: vec![t.from.at, to],
                    alternatives: 0,
                    depart_bearing: t
                        .from
                        .bearing()
                        .or(bearing.filter(|_| t.from.last.is_none())),
                    ..r.clone()
                };
                let answer = match router.route_with(&ask, cancel) {
                    Ok(a) => a,
                    Err(e) => {
                        let hopeless = match &e {
                            // Which end of the whole way it is.
                            RouteError::PointTooFar(0) => t.from.last.is_none(),
                            RouteError::PointTooFar(_) => {
                                if t.exit.is_none() {
                                    why = Trouble::Route(None, RouteError::PointTooFar(1));
                                }
                                false
                            }
                            RouteError::NoRoute => false,
                            _ => true,
                        };
                        if hopeless {
                            return Err(Trouble::Route(Some(set), e));
                        }
                        continue;
                    }
                };
                let near = |i: usize| answer.waypoints[i].distance <= SAME_ROAD;
                if t.from.last.is_some() && !near(0) || t.exit.is_some() && !near(1) {
                    continue; // not the same road in this graph
                }
                let took = answer.routes[0].duration;
                queue.push(Try {
                    total: t.from.spent + took + apart(to, goal) / speed,
                    answer: Some(answer),
                    ..t
                });
                continue;
            };
            let hop = Hop {
                set,
                exit: t.exit.clone(),
                answer,
            };
            let Some(e) = t.exit else {
                queue.clear();
                let mut hops = vec![hop];
                let mut trip = t.from;
                // The queue held the only other references.
                while let Some((before, hop)) = Rc::into_inner(trip).and_then(|t| t.last) {
                    hops.push(hop);
                    trip = before;
                }
                hops.reverse();
                return Ok(hops);
            };
            if !done.insert((e.to, e.at.lon, e.at.lat)) {
                continue;
            }
            let trip = Rc::new(Trip {
                at: degrees(e.at),
                set: e.to,
                spent: t.from.spent + hop.answer.routes[0].duration,
                last: Some((t.from, hop)),
            });
            expand(&mut queue, &trip)?;
        }
        Err(why)
    }

    /// A route through all points, over borders where needed. `sets` are the
    /// countries of the points, from [`World::roads_at`].
    pub fn route(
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

    /// One leg of stretches in several countries.
    fn join(&self, hops: Vec<Hop>, lang: Lang, leg: usize) -> Joined {
        let mut crossings = Vec::new();
        let mut all: Option<(Route, Vec<Waypoint>)> = None;
        let mut sets = Vec::new();
        let mut before: Option<(usize, Exit)> = None;
        for h in hops {
            let mut next = h.answer.routes.into_iter().next().unwrap_or(EMPTY);
            let border = before.take().and_then(|(from, e)| {
                let (a, b) = (&self.members[from], &self.members[h.set]);
                let one = |d: &crate::data::Dataset| {
                    d.territory
                        .as_ref()
                        .map_or_else(Vec::new, |t| t.countries.clone())
                };
                // Parts of one country.
                if one(a).iter().any(|c| one(b).contains(c)) {
                    return None;
                }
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
