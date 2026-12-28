//! A camera low over the ground of another body: one that stands and sees the
//! horizon, and one that flies along a path.

use super::Engine;
use super::scene::Guide;
use crate::camera::{MAX_PITCH, Place, TILE_SIZE};

/// Tilt of a flight, degrees: the horizon is in the upper part of the picture.
const TILT: f64 = 78.0;

/// A place on the way and how high the camera is over the ground there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Waypoint {
    /// Degrees.
    pub lng: f64,
    pub lat: f64,
    /// Metres over the ground, which is `Relief::surface` or a sphere.
    pub altitude: f64,
}

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Between two places on a smooth way through all of them (Catmull, Rom 1974).
fn between(p: [V3; 4], t: f64) -> V3 {
    let v = [0, 1, 2].map(|i| {
        let [a, b, c, d] = p.map(|q| q[i]);
        b + 0.5 * t * (c - a + t * (2.0 * a - 5.0 * b + 4.0 * c - d + t * (3.0 * (b - c) + d - a)))
    });
    let long = dot(v, v).sqrt().max(1e-12);
    v.map(|x| x / long)
}

/// Where the camera is after a part of the way.
struct On {
    at: V3,
    altitude: f64,
}

fn unit(w: &Waypoint) -> V3 {
    let ((sl, cl), (sp, cp)) = (w.lng.to_radians().sin_cos(), w.lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

struct Way {
    points: Vec<(V3, f64)>,
    /// Radians from the beginning to every point.
    ends: Vec<f64>,
}

impl Way {
    fn new(path: &[Waypoint]) -> Self {
        let points: Vec<_> = path.iter().map(|w| (unit(w), w.altitude)).collect();
        let mut ends = vec![0.0];
        for w in points.windows(2) {
            let d = [0, 1, 2].map(|i| w[1].0[i] - w[0].0[i]);
            let way = 2.0 * (dot(d, d).sqrt() / 2.0).min(1.0).asin();
            ends.push(ends.last().unwrap_or(&0.0) + way);
        }
        Self { points, ends }
    }

    fn length(&self) -> f64 {
        self.ends.last().copied().unwrap_or(0.0)
    }

    /// `way` radians from the beginning.
    fn on(&self, way: f64) -> On {
        let last = self.points.len() - 1;
        let i = self
            .ends
            .partition_point(|e| *e <= way)
            .clamp(1, last.max(1))
            - 1;
        let point = |k: i64| self.points[(i as i64 + k).clamp(0, last as i64) as usize];
        let (a, b) = (self.ends[i], self.ends[(i + 1).min(last)]);
        let t = if b > a {
            ((way - a) / (b - a)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (from, to) = (point(0).1, point(1).1);
        On {
            at: between([-1, 0, 1, 2].map(|k| point(k).0), t),
            altitude: from + (to - from) * t * t * (3.0 - 2.0 * t),
        }
    }
}

fn lnglat(v: V3) -> (f64, f64) {
    (
        v[1].atan2(v[0]).to_degrees(),
        v[2].atan2(v[0].hypot(v[1])).to_degrees(),
    )
}

impl Engine {
    /// How long such a flight should take, ms.
    pub fn flight_time(&self, path: &[Waypoint]) -> f64 {
        let way = Way::new(path).length() * self.radius();
        let high = path.iter().map(|p| p.altitude).sum::<f64>() / path.len().max(1) as f64;
        // So many of its heights a second look like a flight from any height.
        (way / (high.max(1.0) * 0.6) * 1000.0).clamp(5000.0, 600_000.0)
    }

    /// The camera at a part of the way, 0..=1, and how high the ground under it
    /// is taken to be: smoothed, or the camera would shake.
    fn flight_pose(&self, path: &[Waypoint], k: f64) -> Option<(Place, f64)> {
        if path.is_empty() || self.planet.is_none() {
            return None;
        }
        let way = Way::new(path);
        let r = self.radius();
        let here = way.length() * k.clamp(0.0, 1.0);
        let on = way.on(here);
        let high = on.altitude.max(1.0);
        // Where it goes: over a stretch as long as it is high.
        let look = (high / r).min(way.length().max(1e-9) / 2.0);
        let (a, b) = (way.on(here - look).at, way.on(here + look).at);
        let mut ahead = [0, 1, 2].map(|i| b[i] - a[i]);
        let up = dot(ahead, on.at);
        ahead = [0, 1, 2].map(|i| ahead[i] - on.at[i] * up);
        let long = dot(ahead, ahead).sqrt();
        let (lng, lat) = lnglat(on.at);
        let mut p = Place {
            lng,
            lat,
            bearing: self.place().bearing,
            pitch: TILT,
            ..self.place()
        };
        if long > 1e-12 {
            let (sl, cl) = lng.to_radians().sin_cos();
            let (sp, cp) = lat.to_radians().sin_cos();
            let east = dot(ahead, [-sl, cl, 0.0]);
            let north = dot(ahead, [-sp * cl, -sp * sl, cp]);
            p.bearing = east.atan2(north).to_degrees();
        }
        let distance = self.view().distance;
        // High up the map does not tilt so far.
        for _ in 0..4 {
            let metres = high / p.pitch.to_radians().cos() / distance;
            p.zoom = (std::f64::consts::TAU * r / TILE_SIZE / metres).log2();
            p.pitch = TILT.min(self.space().max_pitch(p.zoom));
        }
        // The ground over which it is and what comes next.
        let span = 2.0 * high / r;
        let ground = (-2..=4)
            .map(|i| {
                let (lng, lat) = lnglat(way.on(here + span * f64::from(i) / 4.0).at);
                self.ground_at(lng, lat) / 7.0
            })
            .sum::<f64>();
        // It looks at a place in front of it. The plane of the map touches the
        // globe there, and the eye is so far behind and over it:
        let (back, over) = (high * p.pitch.to_radians().tan(), high);
        let whole = r + ground + high;
        let far = (back / whole).min(0.9).asin();
        let (sin, cos) = p.bearing.to_radians().sin_cos();
        let to = p.moved(far.to_degrees() * sin, far.to_degrees() * cos);
        Some((to, whole * far.cos() - r - over))
    }

    /// Metres over the zero of the heights, from any tile that is there.
    fn ground_at(&self, lng: f64, lat: f64) -> f64 {
        let w = self.at(lng, lat);
        let here = self.terrain.as_ref().and_then(|t| t.height(w));
        here.or_else(|| self.elevation_at(lng, lat)).unwrap_or(0.0)
    }

    /// Puts the camera on the way over `path`, `k` of it from 0 to 1. It looks
    /// ahead and keeps its height over the ground. As with [`Engine::travel`]
    /// the map is moving until [`Engine::rest`]. Only over other bodies.
    pub fn fly_over(&mut self, path: &[Waypoint], k: f64) {
        let Some((p, level)) = self.flight_pose(path, if k.is_finite() { k } else { 1.0 }) else {
            return;
        };
        self.animation = None;
        self.voyage = None;
        self.inertia = None;
        self.set_spin(0.0);
        self.follow = true;
        self.airless.level = Some(level);
        self.go(p);
        self.keep_above();
        self.guide = Guide::Moving;
        self.dirty = true;
    }

    /// Where such a flight begins, for the way there.
    pub fn flight_start(&self, path: &[Waypoint]) -> Option<Place> {
        Some(self.flight_pose(path, 0.0)?.0)
    }

    /// Metres from the camera down to the raised ground under it, or to the
    /// plane of the map where nothing is raised.
    pub fn eye_over_ground(&self) -> f64 {
        let view = self.view();
        let (at, up) = view.foot(view.eye());
        let rise = if view.rise > 0.0 {
            view.rise
        } else {
            1.0 / view.meters_per_pixel()
        };
        (up - view.height(at)) / rise
    }

    /// The camera is tilted so far that it stands on the ground.
    pub(super) fn standing(&self) -> bool {
        self.planet.is_some() && self.camera.pitch > MAX_PITCH
    }

    /// The least height of the plane of the centre, metres, with which the eye
    /// is over the ground.
    fn least_base(&self) -> Option<f64> {
        let view = self.view();
        view.ground()?;
        let (e, d) = (view.eye(), view.distance);
        let (_, up) = view.foot(e);
        let room = d * (0.4 * view.camera.pitch.to_radians().cos()).min(super::relief::CLEARANCE);
        let near = d * 0.06;
        let spots = [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)];
        let top = spots.map(|(x, y)| {
            let (p, _) = view.foot([e[0] + x * near, e[1] + y * near, e[2]]);
            view.height(p)
        });
        let top = top.into_iter().fold(f64::MIN, f64::max);
        Some(self.base + (top + room - up) / view.rise.max(1e-12))
    }

    /// Lifts a camera that stands or flies out of the ground at once.
    pub(super) fn keep_above(&mut self) {
        if !self.standing() {
            return;
        }
        // The slope under the eye is another one after a step.
        for _ in 0..3 {
            match self.least_base() {
                Some(least) if least > self.base => {
                    self.base = least;
                    self.dirty = true;
                    self.place_again = true;
                }
                _ => return,
            }
        }
    }

    /// The height that the plane of the centre goes to.
    pub(super) fn goal_level(&self) -> Option<f64> {
        if let Some(l) = self.airless.level {
            return Some(l);
        }
        let ground = self.terrain.as_ref()?.height(self.camera.center)?;
        if !self.standing() {
            return Some(ground);
        }
        // Lower the eye would go into the ground and be lifted again for ever.
        Some(self.least_base().map_or(ground, |l| ground.max(l)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_way_goes_through_its_places_without_a_jump() {
        let at = |lng, lat, altitude| Waypoint { lng, lat, altitude };
        let path = [at(0.0, 0.0, 10.0), at(3.0, 1.0, 20.0), at(3.0, 5.0, 40.0)];
        let w = Way::new(&path);
        for (i, p) in path.iter().enumerate() {
            let on = w.on(w.ends[i]);
            let off = [0, 1, 2].map(|k| on.at[k] - unit(p)[k]);
            assert!(dot(off, off).sqrt() < 1e-9, "{i}");
            assert!((on.altitude - p.altitude).abs() < 1e-9);
        }
        let steps: Vec<V3> = (0..=1000)
            .map(|i| w.on(w.length() * f64::from(i) / 1000.0).at)
            .collect();
        for s in steps.windows(2) {
            let d = [0, 1, 2].map(|i| s[1][i] - s[0][i]);
            assert!(dot(d, d).sqrt() < w.length() / 1000.0 * 1.6);
        }
    }

    #[test]
    fn one_place_is_a_way_as_well() {
        let w = Way::new(&[Waypoint {
            lng: 5.0,
            lat: 5.0,
            altitude: 3.0,
        }]);
        assert_eq!((w.length(), w.on(0.0).altitude), (0.0, 3.0));
    }
}
