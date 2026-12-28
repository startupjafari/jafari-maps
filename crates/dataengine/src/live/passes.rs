//! When satellites pass over a place: by SGP4 from the same elements the map
//! draws them from, without refraction and without hills around the place.
//! How bright one is nobody publishes, so it is not said.

use super::{Kind, Satellite};
use crate::engine::Core;
use crate::store::lock;
use crate::{Error, Result};
use serde::Serialize;
use sgp4::{Constants, MinutesSinceEpoch, Orbit, WGS72};
use std::collections::HashMap;
use std::f64::consts::PI;
use std::sync::{Arc, Mutex};

type V = [f64; 3];

/// Lower than this, degrees, houses and trees are in the way.
pub const ABOVE: f64 = 10.0;
/// The Sun so far below the horizon leaves the sky dark enough for a station.
const DARK: f64 = -6.0;
const DAY: f64 = 86400.0;
/// How far ahead: of those that are told of by themselves, and of one that was asked for.
const AHEAD: f64 = 2.0 * DAY;
const AHEAD_OF_ONE: f64 = 5.0 * DAY;
/// Elements tell nothing exact for longer: air slows a low satellite.
const LOW_FOR: f64 = 7.0 * DAY;
const HIGH_FOR: f64 = 30.0 * DAY;
/// Between two looks. A shorter pass has its highest point between them and is found by it.
const STEP: f64 = 60.0;
/// Beyond the window a pass that has begun or not ended is followed for so long.
const BEYOND: f64 = DAY;
/// Less light than this is no sight.
const GLIMPSE: f64 = 30.0;
/// Of those told of by themselves; there are fewer than ten now.
const MOST: usize = 40;
/// An answer is good for so many seconds, and so many are kept.
const KEPT_FOR: i64 = 600;
const KEPT: usize = 256;

const J2000: f64 = 946_728_000.0;
/// Kilometres.
const EARTH: f64 = 6378.137;
const FLATTENING: f64 = 1.0 / 298.257_223_563;

/// Where to look at a moment, degrees; the azimuth from the north through the east.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub time: f64,
    pub azimuth: f64,
    pub elevation: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stretch {
    pub start: Look,
    pub highest: Look,
    pub end: Look,
}

#[derive(Clone, Debug)]
pub struct Pass {
    pub satellite: u32,
    /// `None`: longer than a day before or after the window.
    pub start: Option<Look>,
    pub highest: Look,
    pub end: Option<Look>,
    /// While the Sun shines on it and the sky is dark at the place.
    pub lit: Option<Stretch>,
}

/// Which satellite a pass is of.
#[derive(Clone, Debug, Serialize)]
pub struct Who {
    pub id: u32,
    pub name: String,
    pub kind: Kind,
}

#[derive(Debug)]
pub struct Passes {
    /// When the elements came.
    pub fetched: i64,
    pub from: f64,
    pub to: f64,
    pub satellites: Vec<Who>,
    /// In the order of their beginning.
    pub passes: Vec<Pass>,
    /// Those that do not set, with where they are now.
    pub always: Vec<(u32, Look)>,
    /// Too old to compute anything from.
    pub outdated: Vec<u32>,
}

/// Elements, hundredths of a degree, satellite, owner.
type Key = (i64, [i32; 2], Option<u32>, Option<String>);
#[derive(Default)]
pub struct Told(Mutex<HashMap<Key, Arc<Passes>>>);

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sidereal(time: f64) -> f64 {
    sgp4::iau_epoch_to_sidereal_time((time - J2000) / (365.25 * DAY))
}

/// From axes that stand still to those that turn with the Earth.
fn turned([x, y, z]: V, time: f64) -> V {
    let (sin, cos) = sidereal(time).sin_cos();
    [x * cos + y * sin, y * cos - x * sin, z]
}

/// Towards the Sun. Low precision formulas of the Astronomical Almanac, 0.01°, as in the map.
fn sun(time: f64) -> V {
    let n = (time - J2000) / DAY;
    let anomaly = (357.528 + 0.985_600_3 * n).to_radians();
    let along = 280.460 + 0.985_647_4 * n + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin();
    let (sin, cos) = along.to_radians().sin_cos();
    let (s, c) = (23.439 - 0.000_000_4 * n).to_radians().sin_cos();
    turned([cos, c * sin, s * sin], time)
}

/// Whether the middle of the Sun is seen from there over the edge of the Earth.
fn sunlit(at: V, sun: V) -> bool {
    // Stretched so that the Earth is a ball.
    let k = 1.0 / (1.0 - FLATTENING);
    let (p, s) = ([at[0], at[1], at[2] * k], [sun[0], sun[1], sun[2] * k]);
    let along = dot(p, s) / dot(s, s).sqrt();
    along > 0.0 || dot(p, p) - along * along > EARTH * EARTH
}

struct Observer {
    at: V,
    east: V,
    north: V,
    up: V,
}

impl Observer {
    fn new([lon, lat]: [f64; 2]) -> Self {
        let (s, c) = lat.to_radians().sin_cos();
        let (y, x) = lon.to_radians().sin_cos();
        let e2 = FLATTENING * (2.0 - FLATTENING);
        let n = EARTH / (1.0 - e2 * s * s).sqrt();
        Self {
            at: [n * c * x, n * c * y, n * (1.0 - e2) * s],
            east: [-y, x, 0.0],
            north: [-s * x, -s * y, c],
            up: [c * x, c * y, s],
        }
    }

    fn look(&self, p: V, time: f64) -> Look {
        let d = [0, 1, 2].map(|i| p[i] - self.at[i]);
        let azimuth = dot(d, self.east).atan2(dot(d, self.north)).to_degrees();
        Look {
            time,
            azimuth: azimuth.rem_euclid(360.0),
            elevation: (dot(d, self.up) / dot(d, d).sqrt()).asin().to_degrees(),
        }
    }

    fn dark(&self, sun: V) -> bool {
        dot(sun, self.up) < DARK.to_radians().sin()
    }
}

fn constants(s: &Satellite) -> Option<Constants> {
    let orbit = Orbit::from_kozai_elements(
        &WGS72,
        s.inclination.to_radians(),
        s.node.to_radians(),
        s.eccentricity,
        s.perigee.to_radians(),
        s.anomaly.to_radians(),
        s.motion * PI / 720.0,
    )
    .ok()?;
    let years = (s.epoch - J2000) / (365.25 * DAY);
    Constants::new(
        WGS72,
        sgp4::afspc_epoch_to_sidereal_time,
        years,
        s.drag,
        orbit,
    )
    .ok()
}

struct Track<'a> {
    constants: Constants,
    epoch: f64,
    observer: &'a Observer,
}

impl Track<'_> {
    /// Kilometres, axes of the Earth. `None`: the model ends here.
    fn at(&self, time: f64) -> Option<V> {
        let t = MinutesSinceEpoch((time - self.epoch) / 60.0);
        let p = self.constants.propagate(t).ok()?.position;
        (p.iter().all(|x| x.is_finite()) && dot(p, p) > EARTH * EARTH).then(|| turned(p, time))
    }

    fn look(&self, time: f64) -> Look {
        self.at(time).map_or(
            Look {
                time,
                azimuth: 0.0,
                elevation: -90.0,
            },
            |p| self.observer.look(p, time),
        )
    }

    fn up(&self, time: f64) -> bool {
        self.look(time).elevation >= ABOVE
    }

    /// Seen by the light of the Sun out of the dark.
    fn lit(&self, time: f64) -> bool {
        let s = sun(time);
        self.observer.dark(s) && self.at(time).is_some_and(|p| sunlit(p, s))
    }

    /// Highest between two times with one highest point between them.
    fn highest(&self, mut a: f64, mut b: f64) -> Look {
        while b - a > 0.2 {
            let third = (b - a) / 3.0;
            if self.look(a + third).elevation < self.look(b - third).elevation {
                a += third;
            } else {
                b -= third;
            }
        }
        self.look((a + b) / 2.0)
    }

    /// The highest of a stretch, looked for in steps.
    fn top(&self, a: f64, b: f64) -> Look {
        let n = ((b - a) / STEP).ceil().max(4.0);
        let step = (b - a) / n;
        let best = (0..=n as usize)
            .map(|i| self.look(a + step * i as f64))
            .max_by(|x, y| x.elevation.total_cmp(&y.elevation));
        let t = best.map_or(a, |l| l.time);
        let fine = self.highest((t - step).max(a), (t + step).min(b));
        // At an end of the stretch the fine search stops a little before it.
        best.filter(|l| l.elevation > fine.elevation)
            .unwrap_or(fine)
    }

    /// The first time to the back or to the front at which it is not up.
    fn leaves(&self, from: f64, step: f64) -> Option<f64> {
        let n = (BEYOND / STEP) as usize;
        let i = (1..=n).find(|i| !self.up(from + step * *i as f64))?;
        let (down, up) = (from + step * i as f64, from + step * (i - 1) as f64);
        Some(change(up, down, |t| self.up(t)))
    }

    fn light(&self, a: f64, b: f64) -> Option<Stretch> {
        let n = ((b - a) / 5.0).clamp(4.0, 300.0).floor();
        let at = |i: usize| a + (b - a) * i as f64 / n;
        let n = n as usize;
        let mut best: Option<(f64, f64)> = None;
        let mut since = self.lit(a).then_some(a);
        for i in 1..=n {
            match (since, self.lit(at(i))) {
                (None, true) => since = Some(change(at(i), at(i - 1), |t| self.lit(t))),
                (Some(s), lit) if !lit || i == n => {
                    let e = if lit {
                        b
                    } else {
                        change(at(i - 1), at(i), |t| self.lit(t))
                    };
                    if best.is_none_or(|(x, y)| e - s > y - x) {
                        best = Some((s, e));
                    }
                    since = None;
                }
                _ => {}
            }
        }
        let (a, b) = best.filter(|(a, b)| b - a >= GLIMPSE)?;
        Some(Stretch {
            start: self.look(a),
            highest: self.top(a, b),
            end: self.look(b),
        })
    }

    /// `None`: it is up all the time.
    fn passes(&self, id: u32, from: f64, to: f64) -> Option<Vec<Pass>> {
        let mut out = Vec::new();
        let n = ((to - from) / STEP).ceil() as usize;
        let at = |i: usize| from + STEP * i as f64;
        let mut before = self.look(at(0)).elevation;
        let mut now = self.look(at(1)).elevation;
        // Since when it is up; the inner `None`: from before all that is looked at.
        let mut since = (before >= ABOVE).then(|| self.leaves(from, -STEP));
        let mut tell = |start: Option<f64>, end: Option<f64>| {
            let (a, b) = (start.unwrap_or(from), end.unwrap_or(to));
            out.push(Pass {
                satellite: id,
                start: start.map(|t| self.look(t)),
                highest: self.top(a, b),
                end: end.map(|t| self.look(t)),
                lit: self.light(a, b),
            });
        };
        for i in 1..=n {
            let after = self.look(at(i + 1)).elevation;
            if let Some(start) = since {
                if now < ABOVE {
                    tell(start, Some(change(at(i - 1), at(i), |t| self.up(t))));
                    since = None;
                }
            } else if now >= ABOVE {
                since = Some(Some(change(at(i), at(i - 1), |t| self.up(t))));
            } else if now > before && now >= after && now > ABOVE - 15.0 && after < ABOVE {
                let top = self.highest(at(i - 1), at(i + 1));
                if top.elevation >= ABOVE && top.time < to {
                    let edge = |t| change(top.time, t, |t| self.up(t));
                    tell(Some(edge(at(i - 1))), Some(edge(at(i + 1))));
                }
            }
            (before, now) = (now, after);
        }
        if let Some(start) = since {
            let end = self.leaves(at(n), STEP);
            if end.is_none() && start.is_none_or(|t| t < from) {
                return None;
            }
            tell(start, end);
        }
        Some(out)
    }
}

/// Where `f` stops being true on the way from `yes` to `no`.
fn change(mut yes: f64, mut no: f64, f: impl Fn(f64) -> bool) -> f64 {
    while (yes - no).abs() > 0.05 {
        let t = (yes + no) / 2.0;
        *(if f(t) { &mut yes } else { &mut no }) = t;
    }
    yes
}

/// Whether it is of the country; a station is that of its crews.
fn of(s: &Satellite, owner: &str) -> bool {
    s.owner == owner && s.kind != Kind::Station
}

fn compute(
    all: &[&Satellite],
    place: [f64; 2],
    from: f64,
    ahead: f64,
    fetched: i64,
    national: Option<&str>,
) -> Passes {
    let observer = Observer::new(place);
    let mut out = Passes {
        fetched,
        from,
        to: from,
        satellites: Vec::new(),
        passes: Vec::new(),
        always: Vec::new(),
        outdated: Vec::new(),
    };
    for s in all {
        let good = if s.motion > 11.0 { LOW_FOR } else { HIGH_FOR };
        let to = (from + ahead).min(s.epoch + good);
        out.satellites.push(Who {
            id: s.id,
            name: s.name.clone(),
            kind: if national.is_some_and(|c| of(s, c)) {
                Kind::National
            } else {
                s.kind
            },
        });
        let Some(constants) = constants(s).filter(|_| to - from > STEP) else {
            out.outdated.push(s.id);
            continue;
        };
        out.to = out.to.max(to);
        let track = Track {
            constants,
            epoch: s.epoch,
            observer: &observer,
        };
        match track.passes(s.id, from, to) {
            Some(p) => out.passes.extend(p),
            None => out.always.push((s.id, track.look(from))),
        }
    }
    let begins = |p: &Pass| p.start.map_or(0.0, |l| l.time);
    out.passes.sort_by(|a, b| begins(a).total_cmp(&begins(b)));
    out
}

/// Stations and satellites of a country. Parts of a station have its orbit:
/// the first of them stands for all. Of a country with thousands, those that
/// give internet are left out and the newest are told of.
fn notable<'a>(all: &'a [Satellite], owner: Option<&str>) -> Vec<&'a Satellite> {
    let mut out: Vec<&Satellite> = Vec::new();
    for s in all.iter().filter(|s| s.kind == Kind::Station) {
        let same = |o: &&Satellite| {
            (o.epoch, o.motion, o.node, o.anomaly) == (s.epoch, s.motion, s.node, s.anomaly)
        };
        if !out.iter().any(same) {
            out.push(s);
        }
    }
    if let Some(owner) = owner {
        let mut own: Vec<_> = all.iter().filter(|s| of(s, owner)).collect();
        if own.len() > MOST {
            own.retain(|s| s.kind != Kind::Internet);
        }
        // Numbers of the catalogue grow with time.
        own.sort_by_key(|s| std::cmp::Reverse(s.id));
        out.extend(own);
    }
    out.truncate(MOST);
    out
}

impl Core {
    /// Over a longitude and latitude, of one satellite or of the stations and
    /// those of an owner, by its code in the catalogue.
    pub fn passes(
        &self,
        id: &str,
        place: [f64; 2],
        one: Option<u32>,
        owner: Option<&str>,
    ) -> Result<Arc<Passes>> {
        let list = self.satellites(id)?;
        let now = self.now();
        // A kilometre changes nothing that is told.
        let place = place.map(|v| (v * 100.0).round() as i32);
        let owner = owner.filter(|_| one.is_none());
        let key = (list.fetched, place, one, owner.map(str::to_owned));
        let good = |p: &Passes| (0..KEPT_FOR).contains(&(now - p.from as i64));
        if let Some(p) = lock(&self.sky.passes.0).get(&key).filter(|p| good(p)) {
            return Ok(p.clone());
        }
        let (all, ahead) = match one {
            None => (notable(&list.all, owner), AHEAD),
            Some(n) => {
                let s = list.all.iter().find(|s| s.id == n);
                (vec![s.ok_or(Error::NotFound)?], AHEAD_OF_ONE)
            }
        };
        let place = place.map(|v| f64::from(v) / 100.0);
        let p = Arc::new(compute(&all, place, now as f64, ahead, list.fetched, owner));
        let mut kept = lock(&self.sky.passes.0);
        if kept.len() >= KEPT {
            kept.retain(|k, p| k.0 == list.fetched && good(p));
        }
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, p.clone());
        Ok(p)
    }
}

#[cfg(test)]
mod tests;
