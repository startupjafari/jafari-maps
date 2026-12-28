//! Following a route: where on it the traveller is, how much is left, and
//! whether it is time to ask for another one. Pure functions, no graph.
//! The rules are described in `docs/ROUTING.md`.

use crate::route::Route;
use geocore::{Coord, geodesy};
use serde::{Deserialize, Serialize};

/// One reading of a satellite receiver.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Fix {
    /// `[longitude, latitude]`.
    pub position: [f64; 2],
    /// Direction of movement, degrees clockwise from north.
    #[serde(default)]
    pub bearing: Option<f64>,
    /// Metres per second.
    #[serde(default)]
    pub speed: Option<f64>,
    /// Radius of the likely error, metres.
    #[serde(default)]
    pub accuracy: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    OnRoute,
    /// Beside the route or against it, but it may still be an error of the
    /// receiver.
    Doubtful,
    /// Ask for a new route from here, with the bearing of the fix as
    /// `depart_bearing`.
    OffRoute,
    Arrived,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Progress {
    pub status: Status,
    /// Nearest place of the route.
    pub position: [f64; 2],
    /// Metres from the route.
    pub deviation: f64,
    /// Point of the geometry behind the traveller.
    pub geometry_index: usize,
    /// Metres and seconds to the end of the route.
    pub distance_left: f64,
    pub duration_left: f64,
    pub leg: usize,
    /// The step being travelled; the manoeuvre ahead belongs to the next one.
    pub step: usize,
    /// Metres to the next manoeuvre.
    pub step_left: f64,
    /// Doubtful fixes in a row; carried from one call to the next.
    pub doubts: u32,
}

/// Fixes in a row that must disagree with the route.
const DOUBTS: u32 = 3;
/// A fix this many tolerances away needs no confirmation.
const FAR: f64 = 4.0;
/// Metres from the route that are always forgiven: half of a wide avenue and
/// the usual error of a phone.
const TOLERANCE: f64 = 25.0;
/// Below this speed (m/s) the bearing of a receiver is noise.
const MOVING: f64 = 2.0;
/// Movement against the route, degrees.
const AGAINST: f64 = 110.0;
/// Metres before the end that count as the end.
const ARRIVAL: f64 = 20.0;

/// A route prepared for tracking.
pub struct Tracker {
    line: Vec<[f64; 2]>,
    /// Metres from the start to every point.
    at: Vec<f64>,
    /// Leg, step, first point and seconds of every step.
    steps: Vec<(usize, usize, usize, f64)>,
}

struct Place {
    index: usize,
    along: f64,
    away: f64,
    position: [f64; 2],
}

fn coord(p: [f64; 2]) -> Coord {
    Coord::from_degrees(p[0], p[1])
}

fn turn(a: f64, b: f64) -> f64 {
    crate::import::normalize(a - b).abs()
}

impl Tracker {
    /// `None` when the route has no line to follow.
    pub fn new(route: &Route) -> Option<Self> {
        if route.geometry.len() < 2 {
            return None;
        }
        let mut at = vec![0.0];
        for w in route.geometry.windows(2) {
            at.push(at[at.len() - 1] + geodesy::distance(coord(w[0]), coord(w[1])));
        }
        let mut steps = Vec::new();
        for (l, leg) in route.legs.iter().enumerate() {
            for (s, step) in leg.steps.iter().enumerate() {
                let index = step.geometry_index.min(route.geometry.len() - 1);
                steps.push((l, s, index, step.duration));
            }
        }
        (!steps.is_empty()).then(|| Self {
            line: route.geometry.clone(),
            at,
            steps,
        })
    }

    /// Metres of the route.
    pub fn length(&self) -> f64 {
        self.at[self.at.len() - 1]
    }

    /// Where the fix puts the traveller. `last` is the previous answer for
    /// this route, `None` for the first fix.
    pub fn follow(&self, fix: &Fix, last: Option<&Progress>) -> Progress {
        let [lon, lat] = fix.position;
        // Written so that NaN fails too.
        let real = lon.abs() <= 180.0 && lat.abs() <= 90.0;
        if let (false, Some(l)) = (real, last) {
            return *l; // Not a position: nothing has been learnt.
        }
        let tolerance = TOLERANCE.max(fix.accuracy.unwrap_or(0.0).clamp(0.0, 100.0));
        let bearing = fix
            .bearing
            .filter(|b| b.is_finite() && fix.speed.is_none_or(|v| v >= MOVING));
        let place = self.nearest(fix.position, bearing, last, tolerance);
        let against = bearing.is_some_and(|b| {
            // Near a corner either street will do.
            let around = self.directions(&place, tolerance);
            around.iter().all(|d| turn(*d, b) > AGAINST)
        });
        let left = self.length() - place.along;
        let near = place.away <= tolerance;
        let doubts = match last {
            _ if near && !against => 0,
            Some(l) => l.doubts.saturating_add(1),
            None => 1,
        };
        let status = if near && left <= ARRIVAL {
            Status::Arrived
        } else if doubts == 0 {
            Status::OnRoute
        } else if real && (doubts >= DOUBTS || place.away > tolerance * FAR) {
            Status::OffRoute
        } else {
            Status::Doubtful
        };
        // The last step that has begun; the arrival itself has no length.
        let k = self
            .steps
            .partition_point(|s| self.at[s.2] <= place.along + 0.01)
            .max(1)
            - 1;
        let start = |k: usize| self.steps.get(k).map_or(self.length(), |s| self.at[s.2]);
        let (from, to) = (start(k), start(k + 1));
        let share = if to > from {
            ((to - place.along) / (to - from)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let later: f64 = self.steps[k + 1..].iter().map(|s| s.3).sum();
        Progress {
            status,
            position: place.position,
            deviation: place.away,
            geometry_index: place.index,
            distance_left: left,
            duration_left: later + self.steps[k].3 * share,
            leg: self.steps[k].0,
            step: self.steps[k].1,
            step_left: (to - place.along).max(0.0),
            doubts,
        }
    }

    /// The nearest place of the route. Routes cross and repeat themselves, so
    /// among places about equally near the one that fits the direction of
    /// movement and lies ahead of the last known place is taken.
    fn nearest(
        &self,
        p: [f64; 2],
        bearing: Option<f64>,
        last: Option<&Progress>,
        tolerance: f64,
    ) -> Place {
        let before = last.map(|l| self.length() - l.distance_left);
        let y = geodesy::EARTH_RADIUS.to_radians();
        let x = y * p[1].to_radians().cos();
        let mut best: Option<(f64, Place)> = None;
        for (i, w) in self.line.windows(2).enumerate() {
            let flat = |q: [f64; 2]| [(q[0] - p[0]) * x, (q[1] - p[1]) * y];
            let (a, b) = (flat(w[0]), flat(w[1]));
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let len = dx * dx + dy * dy;
            if len == 0.0 {
                continue;
            }
            let t = (-(a[0] * dx + a[1] * dy) / len).clamp(0.0, 1.0);
            let away = (a[0] + t * dx).hypot(a[1] + t * dy);
            // Not worth the rest of the work, or not a number.
            if !away.is_finite() || best.as_ref().is_some_and(|b| away >= b.0) {
                continue;
            }
            let along = self.at[i] + (self.at[i + 1] - self.at[i]) * t;
            let mut cost = away;
            if let Some(b) = bearing {
                let own = dx.atan2(dy).to_degrees();
                cost += tolerance * (turn(own, b) / 180.0);
            }
            if let Some(d) = before {
                // Going back along the route is unusual, a jump far ahead is
                // too, unless the nearer place is really elsewhere.
                let back = (d - along - tolerance).max(0.0);
                let jump = (along - d - 1000.0).max(0.0);
                cost += tolerance * ((back / 50.0).min(1.0) + (jump / 1000.0).min(1.0));
            }
            if best.as_ref().is_none_or(|b| cost < b.0) {
                let mix = |k: usize| w[0][k] + (w[1][k] - w[0][k]) * t;
                let place = Place {
                    index: i,
                    along,
                    away,
                    position: [mix(0), mix(1)],
                };
                best = Some((cost, place));
            }
        }
        best.map_or(
            // All points are the same, or the fix is not a position.
            Place {
                index: 0,
                along: 0.0,
                away: f64::MAX,
                position: self.line[0],
            },
            |b| b.1,
        )
    }

    /// Directions of the route within `reach` metres of a place.
    fn directions(&self, p: &Place, reach: f64) -> Vec<f64> {
        let from = self.at.partition_point(|m| *m < p.along - reach).max(1) - 1;
        self.line[from..]
            .windows(2)
            .zip(&self.at[from..])
            .take_while(|(_, m)| **m <= p.along + reach)
            .filter(|(w, _)| w[0] != w[1])
            .map(|(w, _)| geodesy::bearing(coord(w[0]), coord(w[1])))
            .collect()
    }
}
