//! Satellites and aircraft where they are now, at their height over the globe,
//! and ships on its surface. Orbits are followed by the model SGP4 from mean
//! elements; aircraft and ships go on as they went when they were last heard.

use super::parts::{fit, sized};
use super::{Context, Effect, Profile, Pulse, Stage};
use crate::camera::{View, World, smoothstep};
use crate::render::{Depth, Frame, Gpu, Paint, Stream};
use bytemuck::{Pod, Zeroable, cast_slice};
use sgp4::{Constants, MinutesSinceEpoch, Orbit, WGS72};
use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use wgpu::BufferUsages;

type V = [f64; 3];

/// Metres, of the sphere of the map.
const EARTH: f64 = 6_378_137.0;
const FLATTENING: f64 = 1.0 / 298.257_223_563;
const J2000: f64 = 946_728_000.0;
/// A satellite goes on in a straight line for so many seconds, then its place
/// is found anew: 2° at most, less than a kilometre beside its way.
const LEG: f64 = 30.0;
/// Places found in one frame: a millisecond or two in a browser.
const BUDGET: usize = 700;
/// An aircraft not heard for longer is not guessed any further.
const GUESS: f64 = 1200.0;
/// A ship turns in ports and straits: soon it is where it was heard.
const GUESS_SHIP: f64 = 300.0;
/// What a new report corrects is made up for in so many seconds.
const CATCH_UP: f64 = 1.5;
/// Places on the way of the chosen satellite.
const WAY: usize = 1100;
const WAY_FOR: f64 = 120.0;
/// Heard places of an aircraft that are kept.
const TRAIL: usize = 90;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Satellite,
    Aircraft,
    Ship,
}

/// Mean elements of an orbit as they are published, degrees.
#[derive(Clone, Copy, Debug)]
pub struct Elements {
    pub key: u32,
    /// Seconds since 1970, like every time here.
    pub epoch: f64,
    /// Revolutions a day.
    pub motion: f64,
    pub eccentricity: f64,
    pub inclination: f64,
    pub node: f64,
    pub perigee: f64,
    pub anomaly: f64,
    pub drag: f64,
    pub color: [u8; 4],
    /// Drawn larger.
    pub large: bool,
}

/// An aircraft or a ship as it was heard.
#[derive(Clone, Copy, Debug)]
pub struct Heard {
    pub key: u32,
    pub time: f64,
    pub lng: f64,
    pub lat: f64,
    pub metres: f64,
    /// m/s over the ground, degrees from the north, m/s up.
    pub speed: f64,
    pub course: f64,
    pub climb: f64,
    /// Where the nose is, degrees; `None`: not known, as of many ships at
    /// anchor.
    pub nose: Option<f64>,
    pub color: [u8; 4],
}

/// Where one is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lng: f64,
    pub lat: f64,
    pub metres: f64,
    /// m/s over the ground below it.
    pub speed: f64,
}

struct Item {
    key: u32,
    color: [u8; 4],
    large: bool,
    /// Of a satellite.
    orbit: Option<(Box<Constants>, f64)>,
    /// From one time to the other; both 0: not known yet.
    from: f64,
    to: f64,
    a: V,
    b: V,
    /// Where the nose is; of none it is not known.
    ahead: V,
    /// Goes on for so many seconds.
    most: f64,
    /// What is still wrong with the place, and since when.
    off: V,
    since: f64,
    trail: Vec<V>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
struct Spot {
    at: [f32; 2],
    /// Of the unit vector ahead on the screen.
    turn: [f32; 2],
    size: f32,
    shape: f32,
    fade: f32,
    color: [u8; 4],
}

const DOT: f32 = 0.0;
const PROBE: f32 = 1.0;
const PLANE: f32 = 2.0;
const STEP: f32 = 3.0;
const RING: f32 = 4.0;
const HULL: f32 = 5.0;

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn long(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn plus(a: V, b: V, k: f64) -> V {
    [0, 1, 2].map(|i| a[i] + b[i] * k)
}
fn times(a: V, k: f64) -> V {
    a.map(|v| v * k)
}

/// A place over the globe; the radius is 1. x to 0° N 0° E, z to the north.
fn over(lng: f64, lat: f64, metres: f64) -> V {
    let (sin, cos) = lat.to_radians().sin_cos();
    let (y, x) = lng.to_radians().sin_cos();
    times([cos * x, cos * y, sin], 1.0 + metres / EARTH)
}

fn place(v: V, speed: f64) -> Place {
    let r = long(v);
    Place {
        lng: v[1].atan2(v[0]).to_degrees(),
        lat: (v[2] / r).clamp(-1.0, 1.0).asin().to_degrees(),
        metres: (r - 1.0) * EARTH,
        speed,
    }
}

/// Unit vectors to the east and to the north.
fn axes(v: V) -> (V, V) {
    let flat = v[0].hypot(v[1]).max(1e-9);
    let east = [-v[1] / flat, v[0] / flat, 0.0];
    let n = times(v, 1.0 / long(v));
    let north = [
        n[1] * east[2] - n[2] * east[1],
        n[2] * east[0] - n[0] * east[2],
        n[0] * east[1] - n[1] * east[0],
    ];
    (east, north)
}

/// From kilometres that do not turn with the Earth to the globe of the map.
fn settle(p: V, time: f64) -> V {
    let turn = sgp4::iau_epoch_to_sidereal_time((time - J2000) / (365.25 * 86400.0));
    let (sin, cos) = turn.sin_cos();
    let [x, y, z] = times(p, 1000.0);
    let (x, y) = (x * cos + y * sin, y * cos - x * sin);
    // The Earth is flattened and the globe is not: latitude and height have to
    // be those that maps use.
    let e2 = FLATTENING * (2.0 - FLATTENING);
    let flat = x.hypot(y);
    let mut lat = z.atan2(flat * (1.0 - e2));
    let mut n = EARTH;
    for _ in 0..3 {
        let s = lat.sin();
        n = EARTH / (1.0 - e2 * s * s).sqrt();
        lat = (z + e2 * n * s).atan2(flat);
    }
    let (s, c) = lat.sin_cos();
    let metres = flat * c + z * s - EARTH * EARTH / n;
    over(y.atan2(x).to_degrees(), lat.to_degrees(), metres)
}

fn orbit(e: &Elements) -> Option<Constants> {
    let numbers = [
        e.epoch,
        e.motion,
        e.eccentricity,
        e.inclination,
        e.node,
        e.perigee,
        e.anomaly,
        e.drag,
    ];
    if numbers.iter().any(|v| !v.is_finite()) || !(0.0..1.0).contains(&e.eccentricity) {
        return None;
    }
    let orbit = Orbit::from_kozai_elements(
        &WGS72,
        e.inclination.to_radians(),
        e.node.to_radians(),
        e.eccentricity,
        e.perigee.to_radians(),
        e.anomaly.to_radians(),
        e.motion * PI / 720.0,
    )
    .ok()?;
    Constants::new(
        WGS72,
        sgp4::afspc_epoch_to_sidereal_time,
        (e.epoch - J2000) / (365.25 * 86400.0),
        e.drag,
        orbit,
    )
    .ok()
}

/// `None`: the model ends here, the satellite has probably come down.
fn follow(c: &Constants, epoch: f64, time: f64) -> Option<V> {
    let p = c.propagate(MinutesSinceEpoch((time - epoch) / 60.0)).ok()?;
    let v = settle(p.position, time);
    // Under the ground there is nothing to see.
    (v.iter().all(|x| x.is_finite()) && long(v) > 1.0).then_some(v)
}

impl Item {
    fn known(&self) -> bool {
        self.to > self.from
    }

    fn at(&self, now: f64) -> V {
        let t = (now - self.from).clamp(0.0, self.most) / (self.to - self.from);
        let v = plus(times(self.a, 1.0 - t), self.b, t);
        let r = long(self.a) * (1.0 - t) + long(self.b) * t;
        let v = times(v, r / long(v).max(1e-9));
        let left = 1.0 - (now - self.since) / CATCH_UP;
        if left <= 0.0 {
            return v;
        }
        plus(v, self.off, left.min(1.0).powi(2))
    }

    fn speed(&self) -> f64 {
        let (a, b) = (long(self.a), long(self.b));
        let cos = dot(self.a, self.b) / (a * b);
        // The chord: acos is blind for small angles.
        (2.0 * (1.0 - cos.min(1.0))).max(0.0).sqrt() * EARTH / (self.to - self.from)
    }

    /// False: it is gone.
    fn renew(&mut self, now: f64) -> bool {
        let Some((c, epoch)) = &self.orbit else {
            return true;
        };
        // Whoever comes first gets a shorter leg, so that not all are due at once.
        let part = f64::from(self.key.wrapping_mul(2_654_435_761) >> 20) / 4096.0;
        let leg = if self.known() {
            LEG
        } else {
            LEG * (0.3 + 0.7 * part)
        };
        let next = |t| follow(c, *epoch, t);
        let a = if self.known() && now - self.to < 1.0 {
            Some((self.to, self.b))
        } else {
            next(now).map(|v| (now, v))
        };
        let Some(((from, a), b)) = a.and_then(|a| Some((a, next(a.0 + leg)?))) else {
            return false;
        };
        (self.from, self.to, self.a, self.b) = (from, from + leg, a, b);
        let way = plus(b, a, -1.0);
        self.ahead = times(way, 1.0 / long(way).max(1e-12));
        true
    }
}

pub struct Flyers {
    satellites: Vec<Item>,
    aircraft: Vec<Item>,
    ships: Vec<Item>,
    now: f64,
    /// Where the search for those that are due goes on.
    next: usize,
    chosen: Option<(Kind, u32)>,
    way: Vec<V>,
    way_since: f64,
    spots: Vec<Spot>,
    /// On the screen in the last frame.
    seen: Vec<(Kind, u32, [f32; 2], f32)>,
    buffer: Option<Stream>,
    pipeline: wgpu::RenderPipeline,
}

/// What is needed again and again to put a place on the screen.
struct Eye<'a> {
    view: &'a View,
    up: V,
    east: V,
    north: V,
    eye: V,
    /// Square of the way to the edge of the globe.
    c: f64,
}

impl<'a> Eye<'a> {
    fn new(view: &'a View) -> Self {
        let (lng, _) = view.camera.center.to_lnglat();
        let lat = view.sin_lat.asin().to_degrees();
        let up = over(lng, lat, 0.0);
        let (east, north) = axes(up);
        let [x, y, z] = view.eye();
        let r = view.radius;
        let eye = [x, y, z + r];
        Self {
            view,
            up,
            east,
            north,
            eye,
            c: dot(eye, eye) - r * r,
        }
    }

    /// Place on the screen and how much of it is seen; `None`: not seen.
    fn see(&self, v: V) -> Option<([f64; 2], f64)> {
        let view = self.view;
        let (g, r) = (view.globe, view.radius);
        let mut q = [0.0; 3];
        if g > 0.0 {
            q = [
                dot(v, self.east) * r,
                -dot(v, self.north) * r,
                dot(v, self.up) * r - r,
            ];
            if g > 0.5 {
                let d = [
                    q[0] - self.eye[0],
                    q[1] - self.eye[1],
                    q[2] + r - self.eye[2],
                ];
                let (a, b) = (dot(d, d), dot(self.eye, d));
                let disc = b * b - a * self.c;
                if b < 0.0 && disc > 0.0 && (-b - disc.sqrt()) / a < 0.9999 {
                    return None;
                }
            }
        }
        let mut left = 1.0;
        if g < 1.0 {
            // Most of the world is far from a map of streets.
            let away = dot(v, self.up) / long(v);
            if away < 0.0 {
                return None;
            }
            let at = place(v, 0.0);
            let p = view.local(World::from_lnglat(at.lng, at.lat.clamp(-85.0, 85.0)));
            let far = view.distance;
            if p[0].hypot(p[1]) > far * 12.0 {
                return None;
            }
            let mut h = at.metres / view.meters_per_pixel();
            if let Some(ground) = view.ground() {
                h = (h - ground.base * view.rise).max(view.height(p));
            }
            // What would fly behind the eye is shown over its foot.
            h *= 1.0 - smoothstep(0.12, 0.45, h.abs() / far);
            let flat = [p[0], p[1], h];
            q = [0, 1, 2].map(|i| flat[i] + (q[i] - flat[i]) * g);
        }
        let [x, y, w] = view.to_screen(q);
        if w < view.distance * 0.03 {
            return None;
        }
        if g < 1.0 {
            left = 1.0 - view.haze(w);
        }
        let room = 40.0;
        let inside = x > -room
            && y > -room
            && x < view.viewport.width + room
            && y < view.viewport.height + room;
        (inside && left > 0.01).then_some(([x, y], left))
    }

    fn turn(&self, v: V, ahead: V, at: [f64; 2]) -> [f32; 2] {
        // A few pixels further.
        let step = 6.0 / self.view.radius;
        let Some((to, _)) = self.see(plus(v, ahead, step)) else {
            return [0.0, 1.0];
        };
        let d = [to[0] - at[0], at[1] - to[1]];
        let l = d[0].hypot(d[1]);
        if l < 1e-6 {
            return [0.0, 1.0];
        }
        d.map(|v| (v / l) as f32)
    }
}

/// Half the size on the screen, by the zoom.
fn size(kind: Kind, zoom: f64) -> f32 {
    let steps: &[(f64, f64)] = match kind {
        Kind::Satellite => &[(0.0, 1.0), (2.0, 1.5), (4.0, 3.2), (6.0, 7.0), (9.0, 11.0)],
        Kind::Aircraft => &[
            (1.0, 3.5),
            (3.0, 5.0),
            (5.0, 8.0),
            (8.0, 11.5),
            (12.0, 15.0),
        ],
        Kind::Ship => &[(1.0, 1.7), (3.0, 2.4), (6.0, 5.0), (9.0, 8.0), (14.0, 13.0)],
    };
    let last = steps[steps.len() - 1].1;
    let mut out = if zoom < steps[0].0 { steps[0].1 } else { last };
    for s in steps.windows(2) {
        if (s[0].0..s[1].0).contains(&zoom) {
            out = s[0].1 + (s[1].1 - s[0].1) * (zoom - s[0].0) / (s[1].0 - s[0].0);
        }
    }
    out as f32
}

/// Those that were there go on from where they are.
fn heard(old: Vec<Item>, all: &[Heard], most: f64, now: f64) -> Vec<Item> {
    let mut old: HashMap<u32, Item> = old.into_iter().map(|i| (i.key, i)).collect();

    all.iter()
        .filter(|h| {
            [h.time, h.lng, h.lat, h.metres, h.speed, h.course, h.climb]
                .iter()
                .all(|v| v.is_finite())
                && h.lat.abs() <= 90.0
        })
        .map(|h| {
            let a = over(h.lng, h.lat, h.metres.clamp(-500.0, 40_000.0));
            let (east, north) = axes(a);
            let toward = |degrees: f64| {
                let (sin, cos) = degrees.to_radians().sin_cos();
                plus(times(east, sin), north, cos)
            };
            let ahead = toward(h.course);
            // A minute of level flight and of the climb.
            let b = plus(a, ahead, h.speed * 60.0 / EARTH);
            let r = long(a) + h.climb * 60.0 / EARTH;
            let b = times(b, r.max(1.0) / long(b));
            let mut i = Item {
                key: h.key,
                color: h.color,
                large: false,
                orbit: None,
                from: h.time,
                to: h.time + 60.0,
                a,
                b,
                ahead: h.nose.map_or([0.0; 3], toward),
                most,
                off: [0.0; 3],
                since: 0.0,
                trail: Vec::new(),
            };
            if let Some(o) = old.remove(&h.key) {
                let was = o.at(now);
                i.trail = o.trail;
                if h.time > o.from {
                    i.trail.push(o.a);
                    if i.trail.len() > TRAIL {
                        i.trail.remove(0);
                    }
                }
                let off = plus(was, i.at(now), -1.0);
                // 40 km: that is another one, or a mistake.
                if long(off) < 0.006 {
                    (i.off, i.since) = (off, now);
                }
            }
            i
        })
        .collect()
}

impl Flyers {
    pub fn new(gpu: &Gpu) -> Self {
        let shader = gpu.shader(include_str!("../shaders/flyers.wgsl"));
        let attributes = wgpu::vertex_attr_array![
            0 => Float32x4, 1 => Float32x3, 2 => Unorm8x4];
        let pipeline = gpu.pipeline(&Paint {
            shader: &shader,
            vs: "vs_flyer",
            fs: "fs_flyer",
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<Spot>() as u64,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &attributes,
            })],
            own: None,
            stage: Stage::Above,
            depth: Depth::Ignore,
            blend: wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        });
        Self {
            satellites: Vec::new(),
            aircraft: Vec::new(),
            ships: Vec::new(),
            now: 0.0,
            next: 0,
            chosen: None,
            way: Vec::new(),
            way_since: 0.0,
            spots: Vec::new(),
            seen: Vec::new(),
            buffer: None,
            pipeline,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.satellites.is_empty() && self.aircraft.is_empty() && self.ships.is_empty()
    }

    /// The clock of the host, seconds since 1970.
    pub fn clock(&mut self, now: f64) {
        self.now = now;
    }

    pub fn set_satellites(&mut self, all: &[Elements]) {
        let mut old: HashMap<u32, Item> = self.satellites.drain(..).map(|i| (i.key, i)).collect();
        self.satellites = all
            .iter()
            .filter_map(|e| {
                let orbit = Some((Box::new(orbit(e)?), e.epoch));
                // It stays where it is until its leg ends.
                let old = old.remove(&e.key);
                Some(Item {
                    orbit,
                    color: e.color,
                    large: e.large,
                    ..old.unwrap_or(Item {
                        key: e.key,
                        color: e.color,
                        large: false,
                        orbit: None,
                        from: 0.0,
                        to: 0.0,
                        a: [0.0; 3],
                        b: [0.0; 3],
                        ahead: [0.0; 3],
                        most: LEG * 2.0,
                        off: [0.0; 3],
                        since: 0.0,
                        trail: Vec::new(),
                    })
                })
            })
            .collect();
        self.next = 0;
        self.way.clear();
    }

    pub fn set_aircraft(&mut self, all: &[Heard]) {
        self.aircraft = heard(std::mem::take(&mut self.aircraft), all, GUESS, self.now);
    }

    pub fn set_ships(&mut self, all: &[Heard]) {
        self.ships = heard(std::mem::take(&mut self.ships), all, GUESS_SHIP, self.now);
    }

    /// Shows its way and draws a ring around it.
    pub fn choose(&mut self, which: Option<(Kind, u32)>) {
        if which != self.chosen {
            self.chosen = which;
            self.way.clear();
        }
    }

    fn item(&self, kind: Kind, key: u32) -> Option<&Item> {
        let all = match kind {
            Kind::Satellite => &self.satellites,
            Kind::Aircraft => &self.aircraft,
            Kind::Ship => &self.ships,
        };
        all.iter().find(|i| i.key == key && i.known())
    }

    pub fn place(&self, kind: Kind, key: u32) -> Option<Place> {
        let i = self.item(kind, key)?;
        Some(place(i.at(self.now), i.speed()))
    }

    /// Near a place of the screen, the nearest first.
    pub fn at(&self, at: [f64; 2], radius: f64) -> Vec<(Kind, u32)> {
        let mut out: Vec<(bool, f64, Kind, u32)> = self
            .seen
            .iter()
            .filter_map(|(kind, key, p, size)| {
                let d = (f64::from(p[0]) - at[0]).hypot(f64::from(p[1]) - at[1]);
                let size = f64::from(*size);
                // What flies lies over the ships of a crowded port.
                let below = *kind == Kind::Ship || d > size;
                (d <= radius + size).then_some((below, d, *kind, *key))
            })
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        out.into_iter().map(|(_, _, k, i)| (k, i)).collect()
    }

    /// Finds the places that are due; true while there are more of them.
    fn renew(&mut self) -> bool {
        let n = self.satellites.len();
        let (mut done, mut gone) = (0, false);
        for _ in 0..n {
            if done == BUDGET {
                break;
            }
            self.next = (self.next + 1) % n;
            let i = &mut self.satellites[self.next];
            // The clock may have been put back.
            if !i.known() || self.now >= i.to || self.now < i.from - LEG {
                done += 1;
                if !i.renew(self.now) {
                    i.orbit = None;
                    gone = true;
                }
            }
        }
        if gone {
            self.satellites.retain(|i| i.orbit.is_some());
        }
        done == BUDGET
    }

    fn find_way(&mut self) {
        let Some((kind, key)) = self.chosen else {
            return;
        };
        if !self.way.is_empty() && (self.now - self.way_since).abs() < WAY_FOR {
            return;
        }
        let Some(i) = self.item(kind, key) else {
            return;
        };
        if let Some((c, epoch)) = &i.orbit {
            let turn = |from: V, to: V| dot(from, to) / long(from) / long(to);
            // One revolution as the Earth turns below: from the speed of the
            // leg it is not known for a long orbit, so by its period.
            let minutes = i.period().unwrap_or(1440.0).min(1450.0);
            let mut way: Vec<V> = Vec::with_capacity(WAY);
            for n in 0..WAY {
                let t = self.now + minutes * 60.0 * n as f64 / (WAY - 1) as f64;
                let Some(v) = follow(c, *epoch, t) else { break };
                // One that stands over its place has no way.
                if way.last().is_none_or(|l| turn(*l, v) < 1.0 - 1e-12) {
                    way.push(v);
                }
            }
            (self.way, self.way_since) = (way, self.now);
        }
    }

    fn look(&mut self, view: &View) {
        let eye = Eye::new(view);
        let zoom = view.camera.zoom;
        let (spots, seen) = (&mut self.spots, &mut self.seen);
        spots.clear();
        seen.clear();
        let step = |spots: &mut Vec<Spot>, v: V, fade: f64, color| {
            if let Some((at, left)) = eye.see(v) {
                spots.push(Spot {
                    at: at.map(|v| v as f32),
                    turn: [0.0, 1.0],
                    size: 1.1,
                    shape: STEP,
                    fade: (fade * left) as f32,
                    color,
                });
            }
        };
        let mut last = None;
        for (kind, all) in [
            (Kind::Ship, &self.ships),
            (Kind::Satellite, &self.satellites),
            (Kind::Aircraft, &self.aircraft),
        ] {
            let usual = size(kind, zoom);
            for i in all.iter().filter(|i| i.known()) {
                let chosen = self.chosen == Some((kind, i.key));
                let v = i.at(self.now);
                if chosen {
                    let n = self.way.len() as f64;
                    for (k, p) in self.way.iter().enumerate() {
                        step(spots, *p, 0.95 - 0.75 * k as f64 / n, i.color);
                    }
                    let ends = i.trail.iter().chain([&i.a, &v]);
                    let ends: Vec<V> = ends.copied().collect();
                    for p in ends.windows(2).filter(|_| kind != Kind::Satellite) {
                        for k in 0..24 {
                            let t = f64::from(k) / 24.0;
                            step(spots, plus(times(p[0], 1.0 - t), p[1], t), 0.8, i.color);
                        }
                    }
                }
                let Some((at, left)) = eye.see(v) else {
                    continue;
                };
                let mut size = usual;
                if i.large {
                    size = size * 1.5 + 1.5;
                }
                // A circle is wider than a hull of the same length.
                if kind == Kind::Ship && i.ahead == [0.0; 3] {
                    size *= 0.6;
                }
                if chosen {
                    size = size * 1.25 + 1.5;
                }
                let shape = match kind {
                    Kind::Aircraft => PLANE,
                    Kind::Ship if size < 4.0 || i.ahead == [0.0; 3] => DOT,
                    Kind::Ship => HULL,
                    Kind::Satellite if size < 5.0 => DOT,
                    Kind::Satellite => PROBE,
                };
                let turn = if shape == DOT {
                    [0.0, 1.0]
                } else {
                    eye.turn(v, i.ahead, at)
                };
                let at = at.map(|v| v as f32);
                let spot = Spot {
                    at,
                    turn,
                    size,
                    shape,
                    fade: left as f32,
                    color: i.color,
                };
                seen.push((kind, i.key, at, size));
                if chosen {
                    last = Some(spot);
                } else {
                    spots.push(spot);
                }
            }
        }
        // Over all others.
        if let Some(s) = last {
            spots.push(Spot {
                size: s.size + 7.0,
                shape: RING,
                ..s
            });
            spots.push(s);
        }
    }
}

impl Item {
    /// Of a revolution, minutes: from the height and the speed (vis-viva).
    fn period(&self) -> Option<f64> {
        const GM: f64 = 3.986_004_418e14;
        let (c, epoch) = self.orbit.as_ref()?;
        let p = c
            .propagate(MinutesSinceEpoch((self.from - epoch) / 60.0))
            .ok()?;
        let r = long(p.position) * 1000.0;
        let v = long(p.velocity) * 1000.0;
        let a = 1.0 / (2.0 / r - v * v / GM);
        (a > 0.0).then(|| TAU * (a * a * a / GM).sqrt() / 60.0)
    }
}

impl Effect for Flyers {
    fn rank(&self) -> i32 {
        60
    }

    fn step(&mut self, c: &Context, _: f32) -> Pulse {
        if self.renew() {
            return Pulse::Busy;
        }
        self.find_way();
        if self.is_empty() || c.reduced_motion || c.profile == Profile::Performance {
            Pulse::Still
        } else {
            Pulse::Ambient
        }
    }

    fn prepare(&mut self, gpu: &Gpu, _: &mut wgpu::CommandEncoder, f: &Frame) {
        self.look(f.view);
        fit(
            gpu,
            &mut self.buffer,
            BufferUsages::VERTEX,
            cast_slice(&self.spots),
        );
    }

    fn draw(&self, stage: Stage, pass: &mut wgpu::RenderPass, _: &Frame) {
        let (Stage::Above, Some(b)) = (stage, &self.buffer) else {
            return;
        };
        pass.set_pipeline(&self.pipeline);
        pass.set_vertex_buffer(0, b.buffer.slice(..));
        pass.draw(0..6, 0..self.spots.len() as u32);
    }

    fn bytes(&self) -> usize {
        sized(&[&self.buffer])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Projection, Viewport};

    /// The ISS on 12 July 2020, the example of the crate.
    const ISS: Elements = Elements {
        key: 25544,
        epoch: 1_594_588_570.0,
        motion: 15.495_078_96,
        eccentricity: 0.000_141_3,
        inclination: 51.6461,
        node: 221.2784,
        perigee: 89.1723,
        anomaly: 280.4612,
        drag: -0.31515e-4,
        color: [255; 4],
        large: true,
    };

    #[test]
    fn a_satellite_stays_at_its_height_and_below_its_inclination() {
        let c = orbit(&ISS).unwrap();
        let mut top = 0f64;
        for m in 0..100 {
            let at = place(
                follow(&c, ISS.epoch, ISS.epoch + f64::from(m) * 60.0).unwrap(),
                0.0,
            );
            assert!((405e3..445e3).contains(&at.metres), "{at:?}");
            top = top.max(at.lat);
        }
        assert!((51.0..52.0).contains(&top), "{top}");
    }

    #[test]
    fn one_that_stands_over_the_equator_stands() {
        let still = Elements {
            motion: 1.002_737_9,
            eccentricity: 0.0001,
            inclination: 0.02,
            drag: 0.0,
            ..ISS
        };
        let c = orbit(&still).unwrap();
        let [a, b] = [0.0, 6.0].map(|h| {
            place(
                follow(&c, still.epoch, still.epoch + h * 3600.0).unwrap(),
                0.0,
            )
        });
        assert!((a.lng - b.lng).abs() < 0.3, "{a:?} {b:?}");
        assert!((35_600e3..35_950e3).contains(&a.metres), "{a:?}");
    }

    #[test]
    fn wrong_elements_are_left_out() {
        assert!(
            orbit(&Elements {
                eccentricity: 1.2,
                ..ISS
            })
            .is_none()
        );
        assert!(
            orbit(&Elements {
                motion: f64::NAN,
                ..ISS
            })
            .is_none()
        );
        assert!(
            orbit(&Elements {
                motion: -1.0,
                ..ISS
            })
            .is_none()
        );
    }

    #[test]
    fn the_globe_hides_what_is_behind_it() {
        let camera = Camera {
            center: World::from_lnglat(70.0, 48.0),
            zoom: 1.5,
            bearing: 0.0,
            pitch: 0.0,
        };
        let screen = Viewport {
            width: 1000.0,
            height: 800.0,
            ratio: 1.0,
            padding: Default::default(),
        };
        let view = View::new(camera, screen, Projection::Globe);
        let eye = Eye::new(&view);
        let (at, _) = eye.see(over(70.0, 48.0, 400e3)).unwrap();
        assert!((at[0] - 500.0).hypot(at[1] - 400.0) < 0.1, "{at:?}");
        // On the ground it is where the map has the place.
        let p = view.project(World::from_lnglat(90.0, 30.0)).unwrap();
        let (at, _) = eye.see(over(90.0, 30.0, 1.0)).unwrap();
        assert!((at[0] - p[0]).hypot(at[1] - p[1]) < 0.1, "{at:?} {p:?}");
        assert!(eye.see(over(-110.0, -48.0, 400e3)).is_none());
    }

    #[test]
    fn a_flat_map_has_them_over_their_places() {
        let camera = Camera {
            center: World::from_lnglat(8.5, 50.0),
            zoom: 9.0,
            bearing: 30.0,
            pitch: 0.0,
        };
        let screen = Viewport {
            width: 1000.0,
            height: 800.0,
            ratio: 1.0,
            padding: Default::default(),
        };
        let view = View::new(camera, screen, Projection::Globe);
        let eye = Eye::new(&view);
        let w = World::from_lnglat(8.7, 50.1);
        let p = view.project(w).unwrap();
        // One from high above would be behind the eye.
        let (at, _) = eye.see(over(8.7, 50.1, 550e3)).unwrap();
        assert!((at[0] - p[0]).hypot(at[1] - p[1]) < 0.5, "{at:?} {p:?}");
        // To the north: 30° to the left of the top.
        let (_, north) = axes(over(8.7, 50.1, 0.0));
        let turn = eye.turn(
            over(8.7, 50.1, 9e3),
            north,
            eye.see(over(8.7, 50.1, 9e3)).unwrap().0,
        );
        assert!((turn[0] + 0.5).abs() < 0.02 && turn[1] > 0.8, "{turn:?}");
    }

    #[test]
    fn a_ship_goes_on_for_a_while_and_then_waits() {
        let ship = |speed, nose| Heard {
            key: 1,
            time: 1000.0,
            lng: 20.0,
            lat: 59.0,
            metres: 0.0,
            speed,
            course: 90.0,
            climb: 0.0,
            nose,
            color: [255; 4],
        };
        let all = heard(Vec::new(), &[ship(10.0, Some(0.0))], GUESS_SHIP, 1000.0);
        let at = |t: f64| place(all[0].at(t), 0.0);
        let metres = |t: f64| (at(t).lng - 20.0).to_radians() * EARTH * 59f64.to_radians().cos();
        assert!((metres(1060.0) - 600.0).abs() < 1.0, "{}", metres(1060.0));
        assert!((metres(9000.0) - 3000.0).abs() < 5.0, "{}", metres(9000.0));
        assert!(at(9000.0).metres.abs() < 2.0);
        assert!((all[0].speed() - 10.0).abs() < 0.1);
        // It drifts to the east with the bow to the north.
        assert!(all[0].ahead[2] > 0.5);
        let still = heard(Vec::new(), &[ship(0.0, None)], GUESS_SHIP, 1000.0);
        assert!(still[0].known() && still[0].ahead == [0.0; 3]);
    }
}
