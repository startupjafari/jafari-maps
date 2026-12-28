//! Times and distances between many places at once: what an order of visits
//! is chosen by. Every number is that of the exact way between two of them,
//! only without its line and its words.

use crate::Profile;
use crate::cancel::Cancel;
use crate::guide;
use crate::phrases::Lang;
use crate::query::Space;
use crate::route::{Engine, RouteError, Router, SPACE, Waypoint, round};
use crate::snap::Snap;
use crate::vehicle::Vehicle;
use serde::{Deserialize, Serialize};

/// Points in one request.
pub const MAX_PLACES: usize = 30;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MatrixRequest {
    pub profile: Profile,
    /// `[longitude, latitude]`.
    pub points: Vec<[f64; 2]>,
    /// From which of the points, by number; without it from all of them.
    #[serde(default)]
    pub sources: Option<Vec<usize>>,
    #[serde(default)]
    pub lang: Lang,
    /// As in [`crate::RouteRequest`].
    #[serde(default)]
    pub vehicle: Option<Vehicle>,
}

impl MatrixRequest {
    /// The numbers of the points that ways begin at.
    pub fn rows(&self) -> Vec<usize> {
        let all = || (0..self.points.len()).collect();
        self.sources.clone().unwrap_or_else(all)
    }

    pub fn check(&self) -> Result<(), RouteError> {
        if self.points.len() < 2 {
            return Err(RouteError::TooFewPoints);
        }
        let rows = self.sources.as_ref().map_or(1, Vec::len);
        if self.points.len() > MAX_PLACES || rows > MAX_PLACES {
            return Err(RouteError::TooManyPlaces);
        }
        for (i, [lon, lat]) in self.points.iter().enumerate() {
            // Written so that NaN fails too.
            if !(lon.abs() <= 180.0 && lat.abs() <= 90.0) {
                return Err(RouteError::BadPoint(i));
            }
        }
        let wrong = |n: &&usize| **n >= self.points.len();
        match self.sources.iter().flatten().find(wrong) {
            Some(n) => Err(RouteError::BadPoint(*n)),
            None => Ok(()),
        }
    }
}

/// By source and then by point; `None`: there is no way.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Matrix {
    /// Seconds.
    pub durations: Vec<Vec<Option<f64>>>,
    /// Metres.
    pub distances: Vec<Vec<Option<f64>>>,
    /// Where on a road the points are; `None`: too far from all of them.
    pub waypoints: Vec<Option<Waypoint>>,
}

impl Matrix {
    pub fn empty(rows: usize, points: usize) -> Self {
        Self {
            durations: vec![vec![None; points]; rows],
            distances: vec![vec![None; points]; rows],
            waypoints: vec![None; points],
        }
    }
}

impl Router {
    /// Gives up with [`RouteError::Timeout`] when told to. A point without a
    /// road is not an error: it has no waypoint and no ways.
    pub fn matrix(&self, r: &MatrixRequest, cancel: &Cancel) -> Result<Matrix, RouteError> {
        r.check()?;
        let engine = self.asked(r.profile, r.vehicle)?;
        SPACE.with_borrow_mut(|space| engine.matrix(space, r, cancel))
    }
}

impl Engine<'_> {
    fn matrix(
        &self,
        space: &mut Space,
        r: &MatrixRequest,
        cancel: &Cancel,
    ) -> Result<Matrix, RouteError> {
        // As the points in the middle of a route: one comes and goes on.
        let snapped = |islands: bool| {
            let snap = |p: &[f64; 2]| self.snap(*p, &[0, 1], islands, 0, cancel);
            r.points.iter().map(snap).collect::<Result<Vec<_>, _>>()
        };
        let (mut snaps, any) = (snapped(false)?, snapped(true)?);
        // All of them on roads that are cut off from the network, as on a
        // small island, may still have ways to each other.
        let islands = snaps.iter().zip(&any).all(|(main, any)| match (main, any) {
            (None, Some(_)) => true,
            (Some(m), Some(a)) => m.distance > a.distance + 20.0,
            _ => false,
        });
        if islands {
            snaps = any;
        }
        let rows = r.rows();
        let mut out = Matrix::empty(rows.len(), snaps.len());
        for (s, w) in snaps.iter().zip(&mut out.waypoints) {
            let Some(s) = s else { continue };
            let name = self.view.name(self.view.seg(s.segment * 2)?.name)?;
            *w = Some(Waypoint {
                position: s.position,
                distance: round(s.distance),
                name: guide::localized(&name, r.lang).to_owned(),
            });
        }
        for (row, from) in rows.into_iter().enumerate() {
            let Some(a) = &snaps[from] else { continue };
            for (to, b) in snaps.iter().enumerate() {
                let Some(b) = b else { continue };
                if from != to && cancel.is_cancelled() {
                    return Err(RouteError::Timeout);
                }
                let way = match from == to {
                    true => Some((0.0, 0.0)),
                    false => self.measure(space, a, b, islands, cancel)?,
                };
                out.distances[row][to] = way.map(|w| w.0);
                out.durations[row][to] = way.map(|w| w.1);
            }
        }
        Ok(out)
    }

    /// Metres and seconds of the best way.
    fn measure(
        &self,
        space: &mut Space,
        a: &Snap,
        b: &Snap,
        islands: bool,
        cancel: &Cancel,
    ) -> Result<Option<(f64, f64)>, RouteError> {
        let from = self.directions(a.segment, 0, islands);
        let to = self.directions(b.segment, 1, islands);
        let search = self.search(0, cancel);
        let found = self.leg(space, &search, a, &from, b, &to, 0)?;
        let Some(pieces) = found.first() else {
            return Ok(None);
        };
        let (mut metres, mut seconds) = (0.0, 0.0);
        for p in pieces {
            metres += self.view.seg(p.segment)?.metres() * p.part();
            seconds += self.seconds(p)?;
        }
        Ok(Some((round(metres), round(seconds))))
    }
}
