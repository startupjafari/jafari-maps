//! The other world of the pair: a ball beside the globe, and the way there.
//! See "Второй мир" in `docs/MAP_ENGINE.md`.

use super::Engine;
use super::scene::Guide;
use crate::camera::{Arc3, Camera, Padding, Place, View, Viewport, smoothstep, turn};
use crate::effects::orb::Orb;
use crate::effects::world::{Ball, Neighbour};
use crate::worlds::{Portrait, World, between, turned_to};
use geocore::Frame;

/// Radius on the screen of a globe that is seen as a whole, of the shorter side.
const WHOLE: f64 = 0.4;

#[derive(Clone, Copy, Debug)]
pub(super) struct Company {
    world: World,
    /// Seconds since 1970.
    time: f64,
    padding: Padding,
    portrait: Portrait,
    pass: Option<Pass>,
}

/// One moment of the way.
#[derive(Clone, Copy, Debug)]
struct Pass {
    /// What the camera cannot: zooms below the last one, and where the globe
    /// goes on the screen.
    zoom: f64,
    aside: [f64; 2],
    ball: Ball,
    /// What is left of names and signs: soon the globe is too small for them.
    names: f64,
    home: Home,
}

/// The camera before the way, to the last bit: a place is only nearly the same.
#[derive(Clone, Copy, Debug)]
struct Home {
    place: Place,
    camera: Camera,
    frame: Frame,
}

/// Where a body that can be pressed is, CSS pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    pub world: World,
    pub at: [f64; 2],
    pub radius: f64,
    /// It stands at its true place in its true size.
    pub to_scale: bool,
}

/// How a whole globe stands on the screen; the end of the way there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Globe {
    pub at: [f64; 2],
    pub radius: f64,
    /// See [`Ball::near`].
    pub near: f64,
    pub lng: f64,
    pub lat: f64,
    pub bearing: f64,
    /// 0 with a day and a night, 1 without.
    pub even: f64,
}

/// The disc of the globe: its middle, radius and [`Ball::near`].
fn disc(v: &View) -> ([f64; 2], f64, f64) {
    let c = v.turned([0.0, 0.0, -v.radius]);
    let far = c.iter().map(|x| x * x).sum::<f64>().sqrt();
    let sin = (v.radius / far).min(0.999_999);
    let k = v.distance / c[2].max(1e-6);
    let at = [v.origin[0] + c[0] * k, v.origin[1] - c[1] * k];
    (at, far * k * sin / (1.0 - sin * sin).sqrt(), sin)
}

/// Radius of a sphere before the eye whose disc has this one; `d` is the
/// distance of the eye to its nearest place.
fn sphere(disc: f64, d: f64) -> f64 {
    let u = (disc / d).powi(2);
    d * (u + (u * u + u).sqrt())
}

/// Where a ball stands beside the globe: the first corner with enough room, the
/// same one wherever the camera is.
fn corner(world: World, vp: &Viewport, p: &Padding) -> ([f64; 2], f64) {
    let free = [vp.width - p.left - p.right, vp.height - p.top - p.bottom].map(|v| v.max(1.0));
    let base = (free[0].min(free[1]) * 0.075).clamp(18.0, 62.0);
    let r = match world {
        World::Earth => base * 1.3,
        World::Moon => base,
    };
    let q = vp.padding;
    let globe = [
        (vp.width + q.left - q.right) / 2.0,
        (vp.height + q.top - q.bottom) / 2.0,
    ];
    let edge = r + 16.0;
    let (x0, x1) = (p.left + edge, vp.width - p.right - edge);
    let (y0, y1) = (p.top + edge, vp.height - p.bottom - edge);
    let room = |c: &[f64; 2]| {
        (c[0] - globe[0]).hypot(c[1] - globe[1]) - r - WHOLE * vp.width.min(vp.height)
    };
    let all = [[x1, y0], [x0, y0], [x1, y1], [x0, y1]];
    let good = all.iter().find(|c| room(c) >= 8.0);
    let best = all.iter().max_by(|a, b| room(a).total_cmp(&room(b)));
    (*good.or(best).unwrap_or(&all[0]), r)
}

/// The two change places without touching each other.
struct Swap {
    ball: [([f64; 2], f64); 2],
    globe: [([f64; 2], f64); 2],
    /// Across the way of the ball, which goes below; the globe goes above.
    side: [f64; 2],
}

impl Swap {
    fn new(ball: [([f64; 2], f64); 2], globe: [([f64; 2], f64); 2], most: f64) -> Self {
        let [a, b] = ball.map(|b| b.0);
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y).max(1e-6);
        let n = if x < 0.0 { [y, -x] } else { [-y, x] }.map(|v| v / long);
        let mut out = Self {
            ball,
            globe,
            side: [0.0; 2],
        };
        for i in 0..=30 {
            let h = most * f64::from(i) / 30.0;
            out.side = n.map(|v| v * h);
            let free = (0..=24).all(|j| {
                let ((a, r), (b, s)) = out.at(f64::from(j) / 24.0);
                (a[0] - b[0]).hypot(a[1] - b[1]) > (r + s) * 1.03
            });
            if free {
                break;
            }
        }
        out
    }

    /// Places and radii of the ball and of the globe.
    fn at(&self, k: f64) -> (([f64; 2], f64), ([f64; 2], f64)) {
        let bow = (k * std::f64::consts::PI).sin();
        let one = |[(a, r), (b, s)]: [([f64; 2], f64); 2], to: f64| {
            let at = [0, 1].map(|i| a[i] + (b[i] - a[i]) * k + self.side[i] * bow * to);
            (at, r * (s / r).powf(k))
        };
        (one(self.ball, 1.0), one(self.globe, -1.0))
    }
}

impl Company {
    /// The view of a globe that leaves.
    pub(super) fn moved(&self, mut c: Camera, mut vp: Viewport) -> (Camera, Viewport) {
        if let Some(p) = &self.pass {
            c.zoom += p.zoom;
            vp.padding.left += p.aside[0] * 2.0;
            vp.padding.top += p.aside[1] * 2.0;
        }
        (c, vp)
    }

    fn ball(&self, view: &View) -> Option<Ball> {
        if let Some(p) = &self.pass {
            return Some(p.ball);
        }
        let (at, radius) = corner(self.world, &view.viewport, &self.padding);
        let (globe, r, _) = disc(view);
        // The globe comes nearer and hides it: before that it fades away.
        let gap = (at[0] - globe[0]).hypot(at[1] - globe[1]) - r - radius;
        let opacity = smoothstep(-1.2, 0.2, gap / radius) * smoothstep(0.6, 1.0, view.globe);
        (opacity > 0.0).then_some(Ball {
            at,
            radius,
            opacity,
            axes: self.portrait.axes,
            sun: self.portrait.sun,
            near: 0.0,
            even: 0.0,
            air: self.world == World::Earth,
        })
    }
}

impl Engine {
    /// Another world beside the globe, as it stands on the sky at `time`
    /// (seconds since 1970), away from what `padding` tells is covered. It is
    /// seen when its picture is there; `None` takes everything away.
    pub fn set_neighbour(&mut self, n: Option<(World, f64, Padding)>) {
        let Some((world, time, padding)) = n else {
            self.company = None;
            self.drop_effect::<Neighbour>();
            if let Some(o) = self.effects.tell::<Orb>() {
                o.opacity = 1.0;
            }
            self.dirty = true;
            return;
        };
        if self.company.is_some_and(|c| c.world != world) {
            self.drop_effect::<Neighbour>();
        }
        let pass = self.company.and_then(|c| c.pass);
        self.effect(Neighbour::new);
        self.company = Some(Company {
            world,
            time,
            padding,
            portrait: world.portrait(time),
            pass,
        });
    }

    /// See [`Neighbour::set_picture`].
    pub fn set_neighbour_picture(&mut self, side: u32, rgba: &[u8]) -> bool {
        let gpu = self.renderer.gpu();
        let e = self.effects.tell::<Neighbour>();
        let done = e.is_some_and(|e| e.set_picture(gpu, side, rgba));
        self.dirty |= done;
        done
    }

    /// `None`: names and signs are drawn as they are.
    pub(super) fn names_left(&self) -> Option<f64> {
        Some(self.company?.pass?.names)
    }

    pub(super) fn update_company(&mut self, view: &View) {
        let Some(c) = &self.company else { return };
        let ball = c.ball(view);
        let world = c.world.id();
        let Some(e) = self.effects.tell::<Neighbour>() else {
            return;
        };
        e.stand(ball);
        let seen = e.ball().map_or(0.0, |b| b.1);
        // Never two of the same.
        if let Some(o) = self.effects.tell::<Orb>() {
            o.opacity = if o.holds(world) { 1.0 - seen } else { 1.0 };
        }
    }

    /// The other world on the screen as the last frame has drawn it.
    pub fn neighbour(&self) -> Option<Spot> {
        if self.company.is_some_and(|c| c.pass.is_some()) {
            return None;
        }
        let ball = self.effects.peek::<Neighbour>().and_then(|e| e.ball());
        if let (Some(c), Some((b, seen))) = (&self.company, ball)
            && seen >= 0.5
        {
            return Some(Spot {
                world: c.world,
                at: b.at,
                radius: b.radius,
                to_scale: false,
            });
        }
        let orb = self.effects.peek::<Orb>()?;
        let view = self.view();
        let (w, h) = (view.viewport.width, view.viewport.height);
        orb.spots(&view).into_iter().find_map(|(id, [x, y, r])| {
            let on = (-r..w + r).contains(&x) && (-r..h + r).contains(&y);
            // Behind the mountains.
            let hidden = view.ground().is_some() && view.cast([x, y]).is_some();
            (on && !hidden).then_some(Spot {
                world: World::named(id)?,
                at: [x, y],
                radius: r,
                to_scale: true,
            })
        })
    }

    /// The globe on the screen, wherever its edge is; `None` beside a plane.
    pub fn globe(&self) -> Option<Globe> {
        let view = self.view();
        let (at, radius, near) = disc(&view);
        let p = self.place();
        (view.globe >= 1.0).then_some(Globe {
            at,
            radius,
            near,
            lng: p.lng,
            lat: p.lat,
            bearing: p.bearing,
            even: f64::from(u8::from(self.sun.is_none())),
        })
    }

    /// Zooms from a camera to where the whole globe is seen, 0 for one that
    /// sees it.
    pub fn passage_depth(&self, from: Place) -> f64 {
        let v = View::new(self.camera_at(from), self.viewport, self.space());
        (v.radius / self.far_enough(&v)).log2().max(0.0)
    }

    fn far_enough(&self, v: &View) -> f64 {
        sphere(WHOLE * v.viewport.width.min(v.viewport.height), v.distance)
    }

    /// Leads the way to the neighbour: at `s` = 0 everything stands as the camera
    /// `from` sees it, at 1 the neighbour stands as `to` and this globe is a
    /// ball where that one will have it. Back is the same way.
    pub fn passage(&mut self, from: Place, to: &Globe, s: f64) {
        let Some(mut c) = self.company else { return };
        let s = if s.is_finite() {
            s.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let old = c.pass.map(|p| p.home).filter(|h| h.place == from);
        let home = old.unwrap_or_else(|| Home {
            place: from,
            camera: if self.place() == from {
                self.camera
            } else {
                self.camera_at(from)
            },
            frame: self.body_frame(),
        });
        self.animation = None;
        self.voyage = None;
        self.inertia = None;
        self.set_spin(0.0);
        self.airless.level = None;
        self.follow = true;
        self.company = Some(Company { pass: None, ..c });

        let vp = self.viewport;
        let first = View::new(self.camera_at(from), vp, self.space());
        let seen = Company { pass: None, ..c }.ball(&first);
        let seen = seen.map_or(0.0, |b| b.opacity);
        let rest = corner(c.world.other(), &vp, &c.padding);
        let whole = self.far_enough(&first).min(first.radius);
        let last = sphere(rest.1, first.distance).min(whole);
        // Zooms until the globe is seen as a whole, and to the end.
        let (near, all) = (
            (first.radius / whole).log2(),
            (first.radius / last).log2().max(1e-6),
        );
        let gone = s * all;
        let mut k = ((gone - near) / (all - near).max(1e-6)).clamp(0.0, 1.0);
        k += (smoothstep(0.0, 1.0, k) - k) * near.min(1.0);

        let (lng, lat) = c.world.other().facing(c.time);
        let goal = Place {
            lng,
            lat,
            zoom: from.zoom,
            bearing: 0.0,
            pitch: 0.0,
        };
        let (arc, way) = Arc3::between(&from, &goal);
        let (lng, lat, _) = arc.at(way * s);
        self.go(Place {
            lng,
            lat,
            zoom: (from.zoom - gone).max(0.0),
            bearing: from.bearing + turn(from.bearing, 0.0) * s,
            pitch: from.pitch * (1.0 - s),
        });
        let now = View::new(self.camera, vp, self.space());
        let zoom = self.camera.zoom + (first.radius / gone.exp2() / now.radius).log2();
        self.set(Camera {
            zoom: zoom.max(0.0),
            ..self.camera
        });

        let start = corner(c.world, &vp, &c.padding);
        let small = |(at, r): ([f64; 2], f64)| (at, r.max(1.0));
        let swap = Swap::new(
            [start, small((to.at, to.radius))],
            [
                (
                    first.origin,
                    disc(&first).1.min(WHOLE * vp.width.min(vp.height)),
                ),
                small(rest),
            ],
            vp.height.max(vp.width) * 0.4,
        );
        let ((at, radius), (globe, _)) = swap.at(k);
        c.pass = Some(Pass {
            home,
            names: 1.0 - smoothstep(0.0, 0.15, s),
            zoom: zoom.min(0.0),
            aside: [0, 1].map(|i| globe[i] - first.origin[i]),
            ball: Ball {
                at,
                radius,
                opacity: smoothstep(0.0, 0.1, s).max(seen),
                axes: between(
                    c.portrait.axes,
                    turned_to(to.lng, to.lat, to.bearing),
                    smoothstep(0.0, 1.0, k),
                ),
                sun: c.portrait.sun,
                near: to.near * k,
                even: to.even * smoothstep(0.4, 1.0, k),
                air: c.world == World::Earth,
            },
        });
        self.company = Some(c);
        self.clear();
        self.guide = Guide::Moving;
        self.dirty = true;
        self.place_again = true;
    }

    /// Everything as before the way, with the camera there.
    pub fn leave_passage(&mut self, from: Place) {
        let pass = self.company.as_mut().and_then(|c| c.pass.take());
        self.stop();
        self.go(from);
        if let Some(h) = pass.map(|p| p.home)
            && h.place == from
            && h.frame == self.body_frame()
        {
            self.set(h.camera);
        }
        self.clear();
        self.dirty = true;
        self.place_again = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(width: f64, height: f64) -> Viewport {
        Viewport {
            width,
            height,
            ratio: 1.0,
            padding: Padding::default(),
        }
    }

    #[test]
    fn the_ball_is_in_the_picture_and_not_under_panels() {
        let covered = Padding {
            top: 70.0,
            right: 300.0,
            bottom: 40.0,
            left: 0.0,
        };
        for (w, h, p) in [
            (1920.0, 1080.0, Padding::default()),
            (1280.0, 720.0, covered),
            (390.0, 844.0, Padding::default()),
            (844.0, 390.0, Padding::default()),
        ] {
            for world in [World::Earth, World::Moon] {
                let (at, r) = corner(world, &screen(w, h), &p);
                assert!(r >= 18.0);
                assert!(
                    at[0] - r >= p.left && at[0] + r <= w - p.right,
                    "{w} {at:?}"
                );
                assert!(
                    at[1] - r >= p.top && at[1] + r <= h - p.bottom,
                    "{h} {at:?}"
                );
            }
        }
    }

    #[test]
    fn the_two_pass_without_touching() {
        for (w, h) in [(1920.0, 1080.0), (1280.0, 720.0), (390.0, 844.0)] {
            let vp = screen(w, h);
            let p = Padding::default();
            let middle = ([w / 2.0, h / 2.0], WHOLE * w.min(h));
            let swap = Swap::new(
                [corner(World::Moon, &vp, &p), middle],
                [middle, corner(World::Earth, &vp, &p)],
                w.max(h) * 0.4,
            );
            for i in 0..=100 {
                let ((a, r), (b, s)) = swap.at(f64::from(i) / 100.0);
                assert!((a[0] - b[0]).hypot(a[1] - b[1]) > r + s, "{w} {i}");
            }
        }
    }

    #[test]
    fn a_disc_tells_its_sphere() {
        let v = View::new(
            Camera {
                zoom: 1.5,
                ..Camera::default()
            },
            screen(800.0, 600.0),
            crate::camera::Projection::Globe,
        );
        let (at, r, _) = disc(&v);
        assert!((sphere(r, v.distance) - v.radius).abs() < 1e-6);
        assert!((at[0] - 400.0).abs() < 1e-9 && (at[1] - 300.0).abs() < 1e-9);
    }
}
