//! The other world of the pair: a ball beside the globe, and the way there.
//! See "Второй мир" in `docs/MAP_ENGINE.md`.

use super::Engine;
use super::scene::Guide;
use crate::camera::{Camera, Padding, Place, View, Viewport, smoothstep};
use crate::effects::orb::Orb;
use crate::effects::world::{Ball, Guest, Neighbour};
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
    /// How much of the picture that the other map has sent is seen, 0..=1.
    arrival: f64,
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
    /// How much of the picture of this world lies over its globe.
    own: f64,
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

type Disc = ([f64; 2], f64);

/// Pixels of a disc beyond the edges of the screen.
fn beyond((at, r): Disc, screen: [f64; 2]) -> f64 {
    let side = |i: usize| (r - at[i]).max(at[i] + r - screen[i]);
    side(0).max(side(1)).max(0.0)
}

/// The largest value up to `most` for which all is well, if it is at 0.
fn largest(most: f64, well: impl Fn(f64) -> bool) -> f64 {
    if well(most) {
        return most;
    }
    let (mut lo, mut hi) = (0.0, most);
    for _ in 0..18 {
        let m = (lo + hi) / 2.0;
        if well(m) { lo = m } else { hi = m }
    }
    lo
}

/// The two change places without touching each other, and the globe stays on
/// the screen.
struct Swap {
    ball: [Disc; 2],
    globe: [Disc; 2],
    /// Across the way of the ball, which goes below; the globe goes above.
    side: [f64; 2],
    /// How far each of them goes there.
    bows: [f64; 2],
}

impl Swap {
    const STEPS: usize = 32;

    fn new(ball: [Disc; 2], globe: [Disc; 2], screen: [f64; 2]) -> Self {
        let [a, b] = ball.map(|b| b.0);
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        let long = x.hypot(y).max(1e-6);
        let mut out = Self {
            ball,
            globe,
            side: if x < 0.0 { [y, -x] } else { [-y, x] }.map(|v| v / long),
            bows: [0.0; 2],
        };
        let most = screen[0].max(screen[1]);
        let all = |s: &Self, well: &dyn Fn(f64, Disc, Disc) -> bool| {
            (0..=Self::STEPS).all(|j| {
                let k = j as f64 / Self::STEPS as f64;
                let (b, g) = s.at(k);
                well(k, b, g)
            })
        };
        let with = |ball: f64, globe: f64| Self {
            bows: [ball, globe],
            ..out
        };
        // What the straight way has beyond the edges it may have.
        let straight = with(0.0, 0.0);
        let high = largest(most, |h| {
            all(&with(0.0, h), &|k, _, g| {
                beyond(g, screen) <= beyond(straight.at(k).1, screen) + 0.5
            })
        });
        let low = largest(most, |h| {
            all(&with(h, 0.0), &|k, b, _| {
                beyond(b, screen) <= beyond(straight.at(k).0, screen) + 0.5
            })
        });
        // As little as is enough: half each, and what one of them cannot do is
        // done by the other one.
        let shared = |h: f64| {
            let up = (h / 2.0).min(high);
            let down = (h - up).min(low);
            [down, (h - down).min(high)]
        };
        let near = largest(high + low, |h| {
            let [down, up] = shared(high + low - h);
            all(&with(down, up), &|_, (a, r), (b, s)| {
                (a[0] - b[0]).hypot(a[1] - b[1]) >= (r + s) * 1.04
            })
        });
        out.bows = shared(high + low - near);
        out
    }

    /// Places and radii of the ball and of the globe.
    fn at(&self, k: f64) -> (Disc, Disc) {
        let bow = (k * std::f64::consts::PI).sin();
        let one = |[(a, r), (b, s)]: [Disc; 2], to: f64| {
            let at = [0, 1].map(|i| a[i] + (b[i] - a[i]) * k + self.side[i] * bow * to);
            (at, r * (s / r).powf(k))
        };
        (one(self.ball, self.bows[0]), one(self.globe, -self.bows[1]))
    }
}

/// How a camera has to stand to see a world along these axes.
fn seen_along([_, up, out]: [[f64; 3]; 3]) -> (f64, f64, f64) {
    let flat = out[0].hypot(out[1]);
    let lng = out[1].atan2(out[0]);
    let (s, c) = lng.sin_cos();
    let east = up[1] * c - up[0] * s;
    let north = up[2] * flat - out[2] * (up[0] * c + up[1] * s);
    (
        lng.to_degrees(),
        out[2].atan2(flat).to_degrees(),
        east.atan2(north).to_degrees(),
    )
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
            guest: None,
        })
    }

    /// The picture of this world over the globe that leaves.
    fn cover(&self, view: &View) -> Option<Ball> {
        let p = self.pass.filter(|p| p.own > 0.0)?;
        let own = self.world.other();
        let (at, radius, near) = disc(view);
        let frame = view.space.frame.unwrap_or(Frame::Main);
        let c = Place::of(view.camera, frame, view.exact());
        Some(Ball {
            at,
            // Its edge hides that of the globe.
            radius: radius + 0.5,
            opacity: p.own,
            axes: turned_to(c.lng, c.lat, c.bearing),
            sun: own.portrait(self.time).sun,
            near,
            even: 0.0,
            air: own == World::Earth,
            guest: None,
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
        let arrival = self.company.map_or(0.0, |c| c.arrival);
        self.effect(Neighbour::new);
        self.company = Some(Company {
            world,
            time,
            padding,
            portrait: world.portrait(time),
            arrival,
            pass,
        });
    }

    /// See [`Neighbour::set_picture`].
    pub fn set_neighbour_picture(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.tell_neighbour(|e, gpu| e.set_picture(gpu, false, side, rgba))
    }

    /// The same of the world of this map: on the way there it lies over the
    /// globe that leaves, which so becomes the ball of the other map.
    pub fn set_own_picture(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.tell_neighbour(|e, gpu| e.set_picture(gpu, true, side, rgba))
    }

    /// The globe that the way leads to as its own map draws it, see
    /// [`Neighbour::set_guest`].
    pub fn set_arrival(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.tell_neighbour(|e, gpu| e.set_guest(gpu, side, Some(rgba)))
    }

    /// How much of that is seen on the ball, 0..=1.
    pub fn show_arrival(&mut self, part: f64) {
        if let Some(c) = &mut self.company {
            c.arrival = part.clamp(0.0, 1.0);
            if let Some(Pass { ball, .. }) = &mut c.pass
                && let Some(g) = &mut ball.guest
            {
                g.part = c.arrival;
            }
            self.dirty = true;
        }
    }

    fn tell_neighbour(
        &mut self,
        f: impl FnOnce(&mut Neighbour, &crate::render::Gpu) -> bool,
    ) -> bool {
        let gpu = self.renderer.gpu();
        let done = self.effects.tell::<Neighbour>().is_some_and(|e| f(e, gpu));
        self.dirty |= done;
        done
    }

    /// `None`: names and signs are drawn as they are.
    pub(super) fn names_left(&self) -> Option<f64> {
        Some(self.company?.pass?.names)
    }

    pub(super) fn update_company(&mut self, view: &View) {
        let Some(c) = &self.company else { return };
        let (ball, own) = (c.ball(view), c.cover(view));
        let world = c.world.id();
        let Some(e) = self.effects.tell::<Neighbour>() else {
            return;
        };
        e.stand(ball, own);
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

        let own = c.world.other().portrait(c.time).axes;
        // From near the ground the camera first rises and looks straight down;
        // the world turns when it is seen as a whole. It ends as the ball that
        // the other map has beside its globe.
        let level = (gone / near.max(1.0)).min(1.0);
        let start = turned_to(from.lng, from.lat, from.bearing);
        let (lng, lat, bearing) = seen_along(between(start, own, smoothstep(0.0, 1.0, k)));
        self.go(Place {
            lng,
            lat,
            zoom: from.zoom - gone,
            bearing,
            pitch: from.pitch * (1.0 - smoothstep(0.0, 1.0, level)),
        });
        let now = View::new(self.camera, vp, self.space());
        let zoom = self.camera.zoom + (first.radius / gone.exp2() / now.radius).log2();
        // The smallest that a camera may have here; the rest is only seen.
        let least = self.space().sag(self.camera.center.y);
        self.set(Camera {
            zoom: zoom.max(least),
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
            [vp.width, vp.height],
        );
        let ((at, radius), (globe, _)) = swap.at(k);
        c.pass = Some(Pass {
            home,
            own: smoothstep(0.45, 0.95, k),
            names: 1.0 - smoothstep(0.0, 0.15, s),
            zoom: (zoom - least).min(0.0),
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
                guest: Some(Guest {
                    axes: turned_to(to.lng, to.lat, to.bearing),
                    near: to.near,
                    part: c.arrival,
                }),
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
        let pass = self.company.as_mut().and_then(|c| {
            c.arrival = 0.0;
            c.pass.take()
        });
        self.tell_neighbour(|e, gpu| e.set_guest(gpu, 0, None));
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
                [w, h],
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
