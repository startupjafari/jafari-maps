//! Camera animations: easing, flights and inertia after a gesture.

use crate::camera::{Arc3, Camera, Place, World, turn};

#[derive(Clone, Copy, Debug)]
enum Path {
    /// Constant ground speed with the zoom changing evenly.
    Ease,
    /// van Wijk & Nuij, "Smooth and efficient zooming and panning" (2003):
    /// zoom out, move, zoom in along the perceptually shortest path.
    Fly { u: f64, r0: f64, s: f64, w0: f64 },
}

#[derive(Clone, Copy, Debug)]
pub struct Animation {
    from: Camera,
    to: Camera,
    delta: [f64; 2],
    start: f64,
    duration: f64,
    /// Of the way as people see it: one unit makes the picture 2.7 times
    /// larger, or moves it by about its own width.
    length: f64,
    path: Path,
}

const RHO: f64 = 1.35;

impl Path {
    /// The way `u` and the widths of the view at both ends are in widths of the
    /// world. Also tells the length as in [`Animation::length`].
    fn fly(u: f64, w0: f64, w1: f64) -> (Self, f64) {
        if u < 1e-9 || u < w0.min(w1) * 0.05 {
            return (Self::Ease, (w1 / w0).ln().abs() / RHO);
        }
        let r2 = RHO * RHO;
        let b =
            |w: f64, sign: f64| (w1 * w1 - w0 * w0 + sign * r2 * r2 * u * u) / (2.0 * w * r2 * u);
        let r = |b: f64| (-b + (b * b + 1.0).sqrt()).ln();
        let (r0, r1) = (r(b(w0, 1.0)), r(b(w1, -1.0)));
        let s = (r1 - r0) / RHO;
        (Self::Fly { u, r0, s, w0 }, s)
    }

    /// Part of the way and zoom after `k` of the time.
    fn at(self, k: f64, from: f64, to: f64) -> (f64, f64) {
        match self {
            Path::Ease => {
                // Move so that the fixed point of the zoom stays fixed.
                let dz = to - from;
                let zoom = from + dz * k;
                let part = if dz.abs() < 1e-6 {
                    k
                } else {
                    (1.0 - (-dz * k).exp2()) / (1.0 - (-dz).exp2())
                };
                (part, zoom)
            }
            Path::Fly { u, r0, s, w0 } => {
                let at = s * k;
                let w = w0 * r0.cosh() / (RHO * at + r0).cosh();
                let d = w0 / (RHO * RHO) * (r0.cosh() * (RHO * at + r0).tanh() - r0.sinh());
                (d / u, from + (w0 / w).log2())
            }
        }
    }
}

/// Duration of a flight of this length, ms.
fn quick(length: f64) -> f64 {
    (length * 700.0).clamp(300.0, 3500.0)
}

/// ... that is there to be watched.
fn slow(length: f64, bearing: f64, pitch: f64) -> f64 {
    let (turned, tilted) = (bearing.abs() / 90.0, pitch.abs() / 45.0);
    (length.max(turned).max(tilted) * 1100.0).clamp(600.0, 9000.0)
}

/// An [`Animation`] over a sphere: along the great circle, over a pole as over
/// any other place.
#[derive(Clone, Copy, Debug)]
pub struct Voyage {
    from: Place,
    to: Place,
    arc: Arc3,
    /// Radians.
    way: f64,
    /// Bearings at both ends relative to the way.
    turns: [f64; 2],
    start: f64,
    duration: f64,
    length: f64,
    path: Path,
}

impl Voyage {
    pub fn ease(from: Place, to: Place, now: f64, duration: f64) -> Self {
        let (arc, way) = Arc3::between(&from, &to);
        let first = turn(arc.at(0.0).2, from.bearing);
        Self {
            from,
            to,
            arc,
            way,
            turns: [first, first + turn(first, turn(arc.at(way).2, to.bearing))],
            start: now,
            duration: duration.max(0.0),
            length: 0.0,
            path: Path::Ease,
        }
    }

    /// `width` is the viewport width in CSS pixels.
    pub fn fly(from: Place, to: Place, now: f64, width: f64) -> Self {
        let mut v = Self::ease(from, to, now, 0.0);
        let world = |z: f64| width / (512.0 * z.exp2());
        let u = v.way / std::f64::consts::TAU;
        (v.path, v.length) = Path::fly(u, world(from.zoom), world(to.zoom));
        v.duration = quick(v.length);
        v
    }

    pub fn leisure(&self) -> f64 {
        slow(
            self.length,
            self.turns[1] - self.turns[0],
            self.to.pitch - self.from.pitch,
        )
    }

    pub fn part(&self, k: f64) -> Place {
        if k >= 1.0 {
            return self.to;
        }
        self.at(self.start + self.duration * k.max(0.0))
    }

    pub fn finished(&self, now: f64) -> bool {
        now >= self.start + self.duration
    }

    pub fn target(&self) -> Place {
        self.to
    }

    pub fn at(&self, now: f64) -> Place {
        if self.finished(now) {
            return self.to;
        }
        let k = ease(((now - self.start) / self.duration).clamp(0.0, 1.0));
        let (f, t) = (&self.from, &self.to);
        let (part, zoom) = self.path.at(k, f.zoom, t.zoom);
        let (lng, lat, heading) = self.arc.at(self.way * part);
        Place {
            lng,
            lat,
            zoom,
            bearing: turn(
                0.0,
                heading + self.turns[0] + (self.turns[1] - self.turns[0]) * k,
            ),
            pitch: f.pitch + (t.pitch - f.pitch) * k,
        }
    }
}

fn ease(t: f64) -> f64 {
    // Quick start, long soft landing; at rest at both ends.
    let u = 1.0 - (1.0 - t).powf(1.7);
    u * u * (3.0 - 2.0 * u)
}

fn shortest(from: World, to: World) -> [f64; 2] {
    let dx = to.x - from.x;
    [dx - dx.round(), to.y - from.y]
}

impl Animation {
    pub fn ease(from: Camera, to: Camera, now: f64, duration: f64) -> Self {
        Self {
            from,
            to,
            delta: shortest(from.center, to.center),
            start: now,
            duration: duration.max(0.0),
            length: 0.0,
            path: Path::Ease,
        }
    }

    /// `width` is the viewport width in CSS pixels.
    pub fn fly(from: Camera, to: Camera, now: f64, width: f64) -> Self {
        let delta = shortest(from.center, to.center);
        let world = |z: f64| width / (512.0 * z.exp2());
        let (w0, w1) = (world(from.zoom), world(to.zoom));
        let u = delta[0].hypot(delta[1]);
        let mut a = Self::ease(from, to, now, 0.0);
        (a.path, a.length) = Path::fly(u, w0, w1);
        a.duration = quick(a.length);
        a
    }

    /// How long a flight takes that is there to be watched, ms.
    pub fn leisure(&self) -> f64 {
        slow(
            self.length,
            turn(self.from.bearing, self.to.bearing),
            self.to.pitch - self.from.pitch,
        )
    }

    /// The camera at a part of the time, 0..=1.
    pub fn part(&self, k: f64) -> Camera {
        if k >= 1.0 {
            return self.to;
        }
        self.at(self.start + self.duration * k.max(0.0))
    }

    pub fn finished(&self, now: f64) -> bool {
        now >= self.start + self.duration
    }

    pub fn target(&self) -> Camera {
        self.to
    }

    pub fn at(&self, now: f64) -> Camera {
        if self.finished(now) {
            return self.to;
        }
        let k = ease(((now - self.start) / self.duration).clamp(0.0, 1.0));
        let (f, t) = (&self.from, &self.to);
        let mix = |a: f64, b: f64| a + (b - a) * k;
        let (part, zoom) = self.path.at(k, f.zoom, t.zoom);
        Camera {
            center: World {
                x: f.center.x + self.delta[0] * part,
                y: f.center.y + self.delta[1] * part,
            },
            zoom,
            bearing: f.bearing + turn(f.bearing, t.bearing) * k,
            pitch: mix(f.pitch, t.pitch),
        }
    }
}

/// Exponentially decaying motion after the fingers leave the screen.
#[derive(Clone, Copy, Debug)]
pub struct Inertia {
    /// CSS pixels per millisecond.
    pub pan: [f64; 2],
    /// Zoom levels per millisecond around `anchor` (screen).
    pub zoom: f64,
    pub anchor: [f64; 2],
    /// Degrees per millisecond.
    pub bearing: f64,
    pub last: f64,
}

impl Inertia {
    const DECAY: f64 = 1.0 / 260.0;

    /// Motion since the last call: (pan, zoom, bearing); `None` when at rest.
    pub fn step(&mut self, now: f64) -> Option<([f64; 2], f64, f64)> {
        let dt = (now - self.last).clamp(0.0, 100.0);
        self.last = now;
        let k = (-dt * Self::DECAY).exp();
        let area = (1.0 - k) / Self::DECAY;
        let out = (
            self.pan.map(|v| v * area),
            self.zoom * area,
            self.bearing * area,
        );
        self.pan = self.pan.map(|v| v * k);
        self.zoom *= k;
        self.bearing *= k;
        let still = self.pan[0].hypot(self.pan[1]) < 0.01
            && self.zoom.abs() < 2e-5
            && self.bearing.abs() < 2e-3;
        (!still).then_some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(lng: f64, lat: f64, zoom: f64) -> Camera {
        Camera {
            center: World::from_lnglat(lng, lat),
            zoom,
            bearing: 170.0,
            pitch: 0.0,
        }
    }

    #[test]
    fn animations_start_and_end_exactly() {
        let (a, mut b) = (cam(76.9, 43.2, 14.0), cam(71.4, 51.1, 12.0));
        b.bearing = -170.0;
        for an in [
            Animation::ease(a, b, 100.0, 500.0),
            Animation::fly(a, b, 100.0, 1000.0),
        ] {
            let s = an.at(100.0);
            assert!((s.center.x - a.center.x).abs() < 1e-9 && (s.zoom - a.zoom).abs() < 1e-9);
            let e = an.at(100.0 + an.duration - 1e-7);
            assert!((e.center.x - b.center.x).abs() < 1e-9 && (e.zoom - b.zoom).abs() < 1e-6);
            assert_eq!(an.at(1e9), b);
            // The short way over 180 degrees.
            assert!(an.at(100.0 + an.duration / 2.0).bearing > 169.0);
        }
    }

    #[test]
    fn a_long_flight_zooms_out() {
        let an = Animation::fly(cam(76.9, 43.2, 14.0), cam(71.4, 51.1, 14.0), 0.0, 1000.0);
        let low = (0..100)
            .map(|i| an.at(an.duration * f64::from(i) / 100.0).zoom)
            .fold(99.0, f64::min);
        assert!(low < 7.0, "{low}");
    }

    #[test]
    fn a_path_can_be_walked_at_any_pace() {
        let (globe, city) = (cam(20.0, 30.0, 1.5), cam(76.9, 43.2, 14.0));
        let an = Animation::fly(globe, city, 0.0, 1000.0);
        assert_eq!(an.part(1.0), city);
        assert_eq!(an.part(2.0), city);
        assert!((an.part(0.0).zoom - 1.5).abs() < 1e-9);
        assert_eq!(an.part(0.5), an.at(an.duration / 2.0));
        assert!(
            (4000.0..=9000.0).contains(&an.leisure()),
            "{}",
            an.leisure()
        );
        // No step of it is a jump: 60 frames a second.
        let n = (an.leisure() / 16.7) as usize;
        let path: Vec<Camera> = (0..=n).map(|i| an.part(i as f64 / n as f64)).collect();
        for w in path.windows(2) {
            let shift = (w[1].center.x - w[0].center.x).hypot(w[1].center.y - w[0].center.y);
            assert!((w[1].zoom - w[0].zoom).abs() < 0.12);
            assert!(shift * 512.0 * w[0].zoom.exp2() < 60.0);
        }
        // Turning on the spot takes time as well.
        let turned = Camera {
            bearing: -10.0,
            ..city
        };
        assert!(Animation::fly(city, turned, 0.0, 1000.0).leisure() >= 2000.0);
    }

    #[test]
    fn easing_is_monotone() {
        let v: Vec<f64> = (0..=1000).map(|i| ease(f64::from(i) / 1000.0)).collect();
        assert!(v[0] == 0.0 && (v[1000] - 1.0).abs() < 1e-12);
        assert!(v.windows(2).all(|w| w[1] >= w[0] && w[1] - w[0] < 0.004));
    }

    #[test]
    fn inertia_stops() {
        let mut i = Inertia {
            pan: [2.0, 0.0],
            zoom: 0.0,
            anchor: [0.0; 2],
            bearing: 0.0,
            last: 0.0,
        };
        let (mut now, mut sum) = (0.0, 0.0);
        while let Some((p, ..)) = i.step(now) {
            sum += p[0];
            now += 16.0;
            assert!(now < 5000.0);
        }
        assert!((sum - 520.0).abs() < 10.0, "{sum}");
    }
}
