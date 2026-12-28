//! Everything that can be reached from a place in a given time.
//!
//! Dijkstra's algorithm over the roads themselves until the time is over. The
//! cells are of no use here: every street is needed, not only the ways across.
//! Times of arrival are put on a grid around the start, and the outline is
//! drawn between its values (marching squares). Unlike the weights a route is
//! chosen by, the times leave out the dislike of busy roads: the question is
//! what can be reached, not which way is pleasant. A private gate counts for
//! five minutes: what is behind it is not for everybody.

use crate::cancel::Cancel;
use crate::cost::{self, FOOT};
use crate::format::{Damaged, NONE};
use crate::guide;
use crate::heap::Labels;
use crate::phrases::Lang;
use crate::reach::Door;
use crate::route::{Avoid, Cut, Engine, RouteError, RouteRequest, Router, Search, Waypoint, round};
use crate::spread::{Ahead, together};
use crate::vehicle::Vehicle;
use crate::{Profile, over};
use geocore::{Coord, coord::SCALE, geodesy};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub const MAX_MINUTES: u32 = 120;
/// Outlines in one request.
pub const MAX_ZONES: usize = 6;
/// States looked at for one answer: about the roads of a country of Europe.
pub const MAX_STATES: usize = 4_000_000;
/// Cells of the grid from its middle to its edge.
const HALF: i32 = 480;
/// How far from a road a place still belongs to it, in cells.
const ASIDE: f64 = 2.5;
const PATIENCE: u32 = 256;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ZoneRequest {
    pub profile: Profile,
    /// `[longitude, latitude]`.
    pub point: [f64; 2],
    /// One outline for each of them.
    pub minutes: Vec<u32>,
    #[serde(default)]
    pub lang: Lang,
    #[serde(default)]
    pub avoid: Vec<Avoid>,
    /// As in [`crate::RouteRequest`].
    #[serde(default)]
    pub vehicle: Option<Vehicle>,
    #[serde(default)]
    pub avoid_areas: Vec<Vec<[f64; 2]>>,
}

impl ZoneRequest {
    pub fn check(&self) -> Result<(), RouteError> {
        let [lon, lat] = self.point;
        // Written so that NaN fails too.
        if !(lon.abs() <= 180.0 && lat.abs() <= 90.0) {
            return Err(RouteError::BadPoint(0));
        }
        let fits = self.minutes.iter().all(|m| (1..=MAX_MINUTES).contains(m));
        if self.minutes.is_empty() || self.minutes.len() > MAX_ZONES || !fits {
            return Err(RouteError::BadMinutes);
        }
        crate::shut::check(&self.avoid_areas)
    }

    fn longest(&self) -> u32 {
        self.minutes.iter().copied().max().unwrap_or(0)
    }

    fn avoided(&self) -> u32 {
        RouteRequest::mask(&self.avoid)
    }
}

/// What can be reached in so many minutes.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Zone {
    pub minutes: u32,
    /// Square metres.
    pub area: f64,
    pub geometry: Shape,
}

/// A `MultiPolygon` of GeoJSON; empty when nothing can be reached.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Shape {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub coordinates: Vec<Vec<Vec<[f64; 2]>>>,
}

/// Where a search begins.
pub enum Start<'a> {
    Point,
    /// Roads by which it comes from another graph, and when, 0.1 s.
    Doors(&'a [(Door, u32)]),
}

/// Times of arrival around a place, 0.1 s.
pub struct Field {
    origin: Coord,
    /// Metres in a unit of a coordinate.
    unit: [f64; 2],
    /// Metres.
    cell: f64,
    /// From a road to a place beside it, 0.1 s for a cell.
    aside: f64,
    limit: u32,
    time: Vec<u32>,
    /// States that may still be looked at.
    pub left: usize,
}

const WIDTH: usize = HALF as usize * 2 + 1;

impl Field {
    pub fn new(r: &ZoneRequest) -> Self {
        // Usual speeds, metres per second: they give the size of the grid.
        // The fastest roads are less than twice as fast.
        let (usual, aside) = match r.profile {
            Profile::Car => (20.0, 5.0),
            Profile::Truck => (16.0, 5.0),
            Profile::Bicycle => (5.0, 2.5),
            Profile::Foot => (1.4, 1.2),
        };
        let seconds = f64::from(r.longest()) * 60.0;
        let cell = f64::max(usual * seconds / 250.0, 5.0);
        let y = geodesy::EARTH_RADIUS.to_radians() / SCALE;
        let origin = Coord::from_degrees(r.point[0], r.point[1]);
        // At the poles there are no roads.
        let narrow = origin.lat_deg().to_radians().cos().max(0.01);
        Self {
            origin,
            unit: [y * narrow, y],
            cell,
            aside: cell / aside * 10.0,
            limit: r.longest() * 600,
            time: vec![u32::MAX; WIDTH * WIDTH],
            left: MAX_STATES,
        }
    }

    /// Metres between places that the outline tells apart.
    pub fn resolution(&self) -> f64 {
        round(self.cell)
    }

    /// In cells from the start, also over the line of the date.
    fn at(&self, c: Coord) -> [f64; 2] {
        let turn = 360.0 * SCALE;
        let mut x = f64::from(c.lon) - f64::from(self.origin.lon);
        if x.abs() > turn / 2.0 {
            x -= turn * x.signum();
        }
        let y = f64::from(c.lat) - f64::from(self.origin.lat);
        [x * self.unit[0] / self.cell, y * self.unit[1] / self.cell]
    }

    fn degrees(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let six = |v: f64| (v * 1e6).round() / 1e6;
        [
            six(self.origin.lon_deg() + x * self.cell / self.unit[0] / SCALE),
            six(self.origin.lat_deg() + y * self.cell / self.unit[1] / SCALE),
        ]
    }

    /// A road passed from the share `from` of its line to its end; the line
    /// goes the way it is travelled.
    fn mark(&mut self, line: &[Coord], from: f64, begins: f64, ends: f64) {
        let places: Vec<[f64; 2]> = line.iter().map(|c| self.at(*c)).collect();
        let long = |w: &[[f64; 2]]| (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        let whole: f64 = places.windows(2).map(long).sum();
        let pace = (ends - begins) / f64::max((1.0 - from) * whole, 1e-9);
        let mut passed = -from * whole;
        for w in places.windows(2) {
            let own = long(w);
            let steps = (own * 2.0).ceil().max(1.0);
            for i in 0..=steps as u32 {
                let k = f64::from(i) / steps;
                let gone = passed + own * k;
                let t = begins + gone * pace;
                if gone < -1e-6 || t > f64::from(self.limit) {
                    continue;
                }
                let on = |d: usize| (w[0][d] + (w[1][d] - w[0][d]) * k).round() as i32;
                let (x, y) = (on(0), on(1));
                if x.abs() < HALF && y.abs() < HALF {
                    let i = (y + HALF) as usize * WIDTH + (x + HALF) as usize;
                    self.time[i] = self.time[i].min(t as u32);
                }
            }
            passed += own;
        }
    }

    /// Times beside the roads too, on the part of the grid that is not empty
    /// and the edge around it: its first column and row, width and height.
    fn around(&self) -> Option<([usize; 4], Vec<f64>)> {
        let (mut lo, mut hi) = ([usize::MAX; 2], [0; 2]);
        for (i, _) in self.time.iter().enumerate().filter(|t| *t.1 != u32::MAX) {
            for (k, v) in [i % WIDTH, i / WIDTH].into_iter().enumerate() {
                lo[k] = lo[k].min(v);
                hi[k] = hi[k].max(v);
            }
        }
        if lo[0] > hi[0] {
            return None;
        }
        let far = ASIDE as usize + 2;
        let size = [0, 1].map(|k| hi[k] - lo[k] + 1 + far * 2);
        let mut out = vec![f64::INFINITY; size[0] * size[1]];
        let r = ASIDE as i32;
        let near: Vec<(i32, i32, f64)> = (-r..=r)
            .flat_map(|y| (-r..=r).map(move |x| (x, y, f64::from(x).hypot(f64::from(y)))))
            .filter(|n| n.2 <= ASIDE)
            .collect();
        for y in lo[1]..=hi[1] {
            for x in lo[0]..=hi[0] {
                let t = self.time[y * WIDTH + x];
                if t == u32::MAX {
                    continue;
                }
                for (dx, dy, d) in &near {
                    let col = (x - lo[0] + far) as i32 + dx;
                    let row = (y - lo[1] + far) as i32 + dy;
                    let o = &mut out[row as usize * size[0] + col as usize];
                    *o = o.min(f64::from(t) + d * self.aside);
                }
            }
        }
        Some(([lo[0], lo[1], size[0], size[1]], out))
    }

    /// The outlines, in the order they are asked for.
    pub fn zones(&self, minutes: &[u32]) -> Vec<Zone> {
        let around = self.around();
        let far = ASIDE + 2.0;
        let zone = |m: &u32| {
            let mut area = 0.0;
            let mut coordinates = Vec::new();
            if let Some(([x0, y0, w, _], times)) = &around {
                let shift = [x0, y0].map(|v| *v as f64 - far.floor() - f64::from(HALF));
                for polygon in outline(times, *w, f64::from(m * 600), self.aside) {
                    let mut rings = Vec::new();
                    for ring in polygon {
                        area += size_of(&ring);
                        let place = |p: &[f64; 2]| self.degrees([p[0] + shift[0], p[1] + shift[1]]);
                        rings.push(simplify(&ring, 0.3).iter().map(place).collect());
                    }
                    coordinates.push(rings);
                }
            }
            Zone {
                minutes: *m,
                area: (area * self.cell * self.cell).round(),
                geometry: Shape {
                    kind: "MultiPolygon",
                    coordinates,
                },
            }
        };
        minutes.iter().map(zone).collect()
    }
}

type Ring = Vec<[f64; 2]>;

/// Twice counterclockwise is positive; the first point is also the last.
fn size_of(ring: &[[f64; 2]]) -> f64 {
    let cross = |w: &[[f64; 2]]| w[0][0] * w[1][1] - w[1][0] * w[0][1];
    ring.windows(2).map(cross).sum::<f64>() / 2.0
}

fn holds(ring: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut odd = false;
    for w in ring.windows(2) {
        let (a, b) = (w[0], w[1]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            odd = !odd;
        }
    }
    odd
}

/// Polygons of what is not more than `limit`, their holes after the edge.
/// The edge of the grid must be empty.
fn outline(times: &[f64], w: usize, limit: f64, aside: f64) -> Vec<Vec<Ring>> {
    // By the corners inside, from the lower left one against the clock: from
    // which side to which the line goes with the inside on its left.
    const LINES: [&[(usize, usize)]; 16] = [
        &[],
        &[(0, 3)],
        &[(1, 0)],
        &[(1, 3)],
        &[(2, 1)],
        &[(0, 3), (2, 1)],
        &[(2, 0)],
        &[(2, 3)],
        &[(3, 2)],
        &[(0, 2)],
        &[(1, 0), (3, 2)],
        &[(1, 2)],
        &[(3, 1)],
        &[(0, 1)],
        &[(3, 0)],
        &[],
    ];
    let h = times.len() / w;
    // By side: lower sides are even, left ones odd.
    let mut next = vec![NONE; times.len() * 2];
    for y in 0..h - 1 {
        for x in 0..w - 1 {
            let i = y * w + x;
            let corners = [i, i + 1, i + w + 1, i + w];
            let inside = |k: usize| usize::from(times[corners[k]] <= limit) << k;
            let sides = [i * 2, (i + 1) * 2 + 1, (i + w) * 2, i * 2 + 1];
            for (a, b) in LINES[(0..4).map(inside).sum::<usize>()] {
                next[sides[*a]] = sides[*b] as u32;
            }
        }
    }
    let cut = |side: usize| {
        let a = side / 2;
        let b = if side.is_multiple_of(2) { a + 1 } else { a + w };
        // Behind the edge nothing is known: it is not far there.
        let [ta, tb] = [a, b].map(|i| times[i].min(limit + aside));
        let k = ((limit - ta) / (tb - ta)).clamp(0.02, 0.98);
        let (x, y) = ((a % w) as f64, (a / w) as f64);
        if side.is_multiple_of(2) {
            [x + k, y]
        } else {
            [x, y + k]
        }
    };
    let mut out: Vec<(f64, Vec<Ring>)> = Vec::new();
    let mut holes = Vec::new();
    for first in 0..next.len() {
        if next[first] == NONE {
            continue;
        }
        let (mut ring, mut side) = (Vec::new(), first);
        while next[side] != NONE {
            ring.push(cut(side));
            side = std::mem::replace(&mut next[side], NONE) as usize;
        }
        ring.push(ring[0]);
        let size = size_of(&ring);
        if size > 0.0 {
            out.push((size, vec![ring]));
        } else if size < -6.0 {
            holes.push(ring); // Smaller ones are only between two roads.
        }
    }
    // The smallest one that holds it is the right one.
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    for hole in holes {
        if let Some(o) = out.iter_mut().find(|o| holds(&o.1[0], hole[0])) {
            o.1.push(hole);
        }
    }
    out.reverse();
    out.into_iter().map(|o| o.1).collect()
}

/// D. Douglas, T. Peucker, 1973; a ring keeps its first point.
fn simplify(ring: &[[f64; 2]], most: f64) -> Ring {
    let mut keep = vec![false; ring.len()];
    let last = ring.len() - 1;
    // Two halves: from a point to itself there is no line.
    let half = last / 2;
    let mut stack = vec![(0, half), (half, last)];
    for i in [0, half, last] {
        keep[i] = true;
    }
    while let Some((a, b)) = stack.pop() {
        let (p, q) = (ring[a], ring[b]);
        let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
        let long = dx.hypot(dy).max(1e-9);
        let off = |c: [f64; 2]| ((c[0] - p[0]) * dy - (c[1] - p[1]) * dx).abs() / long;
        let far = (a + 1..b).map(|i| (i, off(ring[i])));
        if let Some((i, d)) = far.max_by(|a, b| a.1.total_cmp(&b.1))
            && d > most
        {
            keep[i] = true;
            stack.extend([(a, i), (i, b)]);
        }
    }
    let kept: Ring = ring
        .iter()
        .zip(&keep)
        .filter(|k| *k.1)
        .map(|k| *k.0)
        .collect();
    // The smallest outlines would become lines.
    if kept.len() < 4 { ring.to_vec() } else { kept }
}

/// What the search goes with.
struct Flood<'a, 'e> {
    engine: &'e Engine<'a>,
    field: &'e mut Field,
    labels: Labels,
    doors: HashMap<u32, Vec<(usize, f64)>>,
    passed: Vec<u32>,
    line: Vec<Coord>,
    /// Directed segments it began on, maybe in the middle.
    begun: Vec<u32>,
}

impl Flood<'_, '_> {
    /// 0.1 s for a whole directed segment.
    fn lasts(&self, d: u32) -> Result<f64, Damaged> {
        let e = self.engine;
        let grade = e.view.grade(d, e.profile)?;
        let t = cost::duration(&e.view.seg(d)?, e.profile, (d & 1) as usize, grade);
        Ok(t.ok_or(Damaged)? * 10.0)
    }

    /// Travels a segment from a share of its length on.
    fn pass(&mut self, d: u32, from: f64, begins: f64, ends: f64) -> Result<(), Damaged> {
        self.engine.view.points(d / 2, &mut self.line)?;
        if d & 1 == 1 {
            self.line.reverse();
        }
        self.field.mark(&self.line, from, begins, ends);
        for (n, at) in self.doors.get(&d).into_iter().flatten() {
            if *at >= from {
                let share = (at - from) / f64::max(1.0 - from, 1e-9);
                let t = (begins + (ends - begins) * share).ceil() as u32;
                if t <= self.field.limit {
                    self.passed[*n] = self.passed[*n].min(t);
                }
            }
        }
        Ok(())
    }

    fn begin(&mut self, d: u32, from: f64, cost: u32, own: bool) -> Result<(), Damaged> {
        let ends = f64::from(cost) + self.lasts(d)? * (1.0 - from);
        self.pass(d, from, cost.into(), ends)?;
        self.begun.push(d);
        if let Some(s) = self.engine.first_state(d, own)? {
            self.labels.improve(s, ends.round() as u32, NONE, 0);
        }
        Ok(())
    }
}

impl Router {
    /// Puts on the field what is reached in this graph. `doors`: where the
    /// roads go on in others; when each of them is passed, `u32::MAX`: not in
    /// time. With the road the search began on, if it began here.
    pub fn flood(
        &self,
        r: &ZoneRequest,
        start: &Start,
        doors: &[Door],
        field: &mut Field,
        cancel: &Cancel,
    ) -> Result<(Vec<u32>, Option<Waypoint>), RouteError> {
        r.check()?;
        let mut engine = self.asked(r.profile, r.vehicle)?;
        engine.shut = self.shut(&r.avoid_areas, &[])?;
        let avoid = r.avoided();
        let search = engine.search(avoid, cancel);
        let Search::Cells(over::Search { net, .. }) = &search else {
            // Files of the first versions.
            return Err(RouteError::NoProfile(r.profile));
        };
        let roads = net.roads;
        let mut by: HashMap<u32, Vec<(usize, f64)>> = HashMap::new();
        for (n, (spot, against)) in doors.iter().enumerate() {
            let d = spot.snap.segment * 2 + u32::from(*against);
            let at = Cut::of(&spot.snap).along(d);
            by.entry(d).or_default().push((n, at));
        }
        let limit = field.limit;
        let mut f = Flood {
            engine: &engine,
            field,
            labels: Labels::default(),
            doors: by,
            passed: vec![u32::MAX; doors.len()],
            line: Vec::new(),
            begun: Vec::new(),
        };
        let mut waypoint = None;
        match start {
            Start::Point => {
                // Out of a road that is cut off nobody gets far.
                let mut on = engine.snap(r.point, &[0], false, avoid, cancel)?;
                let islands = on.is_none();
                if islands {
                    on = engine.snap(r.point, &[0], true, avoid, cancel)?;
                }
                let on = on.ok_or(RouteError::PointTooFar(0))?;
                for d in engine.directions(on.segment, 0, islands) {
                    f.begin(d, Cut::of(&on).along(d), 0, true)?;
                }
                let name = engine.view.name(engine.view.seg(on.segment * 2)?.name)?;
                waypoint = Some(Waypoint {
                    position: on.position,
                    distance: round(on.distance),
                    name: guide::localized(&name, r.lang).to_owned(),
                });
            }
            Start::Doors(all) => {
                for ((spot, against), cost) in *all {
                    let d = spot.snap.segment * 2 + u32::from(*against);
                    if engine.passable(d) {
                        f.begin(d, Cut::of(&spot.snap).along(d), *cost, false)?;
                    }
                }
            }
        }
        let mut disk = Ahead::new();
        let mut steps = Vec::new();
        let mut blind = Vec::new();
        let mut patience = 0u32;
        if cancel.is_cancelled() {
            return Err(RouteError::Timeout);
        }
        while let Some((label, dist)) = f.labels.pop() {
            if dist > limit {
                break;
            }
            patience += 1;
            if patience.is_multiple_of(PATIENCE) && cancel.is_cancelled() {
                return Err(RouteError::Timeout);
            }
            f.field.left = f.field.left.checked_sub(1).ok_or(RouteError::TooWide)?;
            disk.begin();
            steps.clear();
            let state = f.labels.get(label).node;
            roads.forward(state, |s| steps.push(s))?;
            for s in &steps {
                if s.segment == NONE {
                    f.labels
                        .improve(s.state, dist.saturating_add(s.weight), label, 0);
                    continue;
                }
                let junction = s.weight.saturating_sub(engine.weight(s.segment)?);
                let begins = dist.saturating_add(junction);
                let ends = f64::from(begins) + f.lasts(s.segment)?;
                let end = (ends.round() as u32).max(dist + 1);
                if begins > limit {
                    continue;
                }
                // Also when its end is reached sooner from the other side:
                // the middle is not. Turning back shows nothing new, but on
                // the first road: a part of it may be behind the start.
                let back = engine.profile != FOOT
                    && roads.key(state)? ^ 1 == s.segment
                    && !f.begun.contains(&(s.segment ^ 1));
                if !back {
                    f.pass(s.segment, 0.0, begins.into(), ends)?;
                }
                if end < f.labels.dist(s.state) {
                    f.labels.improve(s.state, end, label, 0);
                }
            }
            if engine.profile == FOOT {
                // As far as a fence nobody passes one can walk too.
                blind.clear();
                roads.blind(state, |d| blind.push(d))?;
                for d in &blind {
                    let ends = f64::from(dist) + f.lasts(*d)?;
                    f.pass(*d, 0.0, dist.into(), ends)?;
                }
            }
            let next = disk.next(&f.labels);
            if !next.is_empty() {
                // What is damaged the search itself will find.
                let _ = together(&next, &mut Vec::new(), |line, s| {
                    roads.forward(*s, |_| ())?;
                    if engine.profile != FOOT {
                        engine.view.points(roads.key(*s)? / 2, line)?;
                    }
                    Ok::<_, Damaged>(())
                });
            }
        }
        Ok((f.passed, waypoint))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outline_goes_around_and_has_its_holes() {
        // A square of 12 by 12 with a hole of 4 by 4 and one apart from it.
        let w = 24;
        let mut times = vec![f64::INFINITY; w * 20];
        for y in 2..14 {
            for x in 2..14 {
                let hole = (6..10).contains(&x) && (6..10).contains(&y);
                if !hole {
                    times[y * w + x] = 100.0;
                }
            }
        }
        times[4 * w + 18] = 100.0;
        let all = outline(&times, w, 100.5, 1.0);
        assert_eq!(all.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
        assert!((size_of(&all[0][0]) - 136.0).abs() < 1.0);
        let hole = size_of(&all[0][1]);
        assert!((-19.0..-17.0).contains(&hole), "{hole}");
        assert!(holds(&all[1][0], [18.0, 4.0]) && !holds(&all[0][0], [18.0, 4.0]));
        let less = simplify(&all[0][0], 0.3);
        assert!(less.len() < 12, "{less:?}");
        assert!((size_of(&less) - size_of(&all[0][0])).abs() < 2.0);
        assert!(outline(&times, w, 50.0, 1.0).is_empty());
    }
}
