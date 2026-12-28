//! What bodies without air look like: a sharp light of the Sun, shadows of
//! mountains, a black sky. All of it is for [`Engine::set_body`] only.

use super::Engine;
use crate::axes::Turn;
use crate::camera::{Camera, View, Viewport};
use crate::effects::Profile;
use crate::effects::orb::{Distant, Orb};
use crate::effects::sky::Sky;
use crate::relief::{Slot, Store};
use crate::render::{High, ROOM, Shadows, Sunlight};
use crate::shade::{self, Limits, Nets};
use crate::sun::Sun;
use geocore::TileId;
use std::hash::{DefaultHasher, Hash, Hasher};

/// Mountains are looked for up to a whole number of these over the valleys,
/// metres: the net must not change with every new tile.
const FLOOR: f64 = 2000.0;

#[derive(Default)]
pub(super) struct Airless {
    pub(super) shadows: bool,
    nets: Option<Nets>,
    /// Tiles of the heights under both of them.
    under: [Vec<TileId>; 2],
    /// The view they were last compared with.
    compared: Option<(Camera, Viewport, Limits)>,
    /// Camera and Sun of the last frame.
    last: Option<(Camera, Option<Sun>)>,
    /// The picture changes by itself or by a hand; a little longer than that.
    pub(super) moving: bool,
    /// The last time that it did, ms.
    moved_at: f64,
    /// Height of the plane of the centre in a flight, metres.
    pub(super) level: Option<f64>,
    turn: Option<Turn>,
}

impl Engine {
    /// Whether the map is of another body than the Earth.
    pub fn of_body(&self) -> bool {
        self.planet.is_some()
    }

    /// Mountains and rims of craters throw shadows. They need a Sun
    /// ([`Engine::set_sun`]) and heights; [`Profile::Performance`] has none.
    pub fn set_relief_shadows(&mut self, on: bool) {
        if on != self.airless.shadows {
            self.airless.shadows = on;
            self.airless.nets = None;
            self.edition += 1;
            self.dirty = true;
        }
    }

    /// Another body on the sky, for example the Earth over the Moon; `None`
    /// takes it away.
    pub fn set_body_in_sky(&mut self, id: &str, b: Option<Distant>) {
        if self.planet.is_none() || b.is_none() && !self.has_effect::<Orb>() {
            return;
        }
        let radius = self.radius();
        self.effect(|gpu| Orb::new(gpu, radius));
        let gpu = self.renderer.gpu();
        let left = self
            .effects
            .tell::<Orb>()
            .is_some_and(|o| o.set(gpu, id, b));
        if !left {
            self.drop_effect::<Orb>();
        }
    }

    /// How this body stands under the stars, see [`Turn::of`]; `None`: no stars.
    pub fn set_turn(&mut self, turn: Option<Turn>) {
        self.airless.turn = turn;
        self.turn_sky();
    }

    pub(super) fn turn_sky(&mut self) {
        let turn = self.airless.turn;
        if self.planet.is_some() && self.has_effect::<Sky>() {
            self.effect(Sky::new).set_turn(turn);
        }
    }

    /// The body has no air, and the light of the Sun falls on it as it is.
    pub(super) fn sunlit(&self) -> bool {
        self.planet.is_some() && self.sun.is_some()
    }

    pub(super) fn casts(&self) -> bool {
        self.sunlit()
            && self.airless.shadows
            && self.profile != Profile::Performance
            && self.terrain.is_some()
    }

    /// Chooses where shadows are looked for and asks for the heights there;
    /// after [`Engine::update_relief`].
    pub(super) fn update_shades(&mut self, view: &View) {
        let sun = self.light();
        let (true, Some(sun)) = (self.casts(), sun) else {
            self.airless.nets = None;
            return;
        };
        let radius = self.radius();
        let frame = self.frame;
        let Some(store) = &mut self.terrain else {
            return;
        };
        let (mut lo, mut hi) = (0f64, 0f64);
        for s in store.tiles.values() {
            if let Slot::Ready(h) = s {
                lo = lo.min(f64::from(h.tile.range[0]));
                hi = hi.max(f64::from(h.tile.range[1]));
            }
        }
        // Half as fine in motion: a quarter of the work.
        let (side, wide_side) = Self::sides(self.profile);
        let side = if self.airless.moving { side / 2 } else { side };
        let limits = Limits {
            side,
            wide_side,
            range: ((hi - lo) / FLOOR).ceil().max(1.0) * FLOOR / radius,
            zoom: store.data.max_zoom,
        };
        let now = Some((view.camera, view.viewport, limits));
        let same = self.airless.compared == now;
        self.airless.compared = now;
        let kept =
            (self.airless.nets).filter(|n| same && n.sun == sun || n.serve(view, sun, &limits));
        if kept.is_none() {
            self.airless.nets = Nets::new(view, sun, &limits);
            let nets = self.airless.nets.as_ref();
            let nets = [nets.map(|n| &n.near), nets.and_then(|n| n.wide.as_ref())];
            self.airless.under =
                nets.map(|n| n.map_or(Vec::new(), |n| shade::tiles(sun, n, limits.zoom)));
        }
        if self.airless.nets.is_none() {
            return;
        }
        let under = self.airless.under.iter().flatten();
        let places: Vec<_> = under.map(|id| shade::nearest(view, *id)).collect();
        for id in store.wanted(&places) {
            if !self.terrain_wanted.contains(&id) {
                self.terrain_wanted.push(id);
            }
        }
        for p in &places {
            if let Some(id) = store.source(p.id) {
                self.edition += u64::from(store.attach(&self.renderer, id, true, frame));
            }
        }
    }

    /// Between two movements of a finger the map stands for a moment.
    pub(super) fn note_motion(&mut self, now: f64) {
        const REST: f64 = 90.0;
        if self.planet.is_none() {
            return;
        }
        let state = (self.camera, self.sun);
        let moved = self.airless.last.replace(state).is_some_and(|l| l != state);
        if moved || self.moving() {
            self.airless.moved_at = now;
        }
        self.airless.moving = moved || self.moving() || {
            let was = self.airless.moving;
            was && (0.0..REST).contains(&(now - self.airless.moved_at))
        };
        self.dirty |= self.airless.moving;
    }

    /// What tiles are chosen for: over another body a moving camera needs those
    /// beside the picture as well, see `render/draped.rs`.
    pub(super) fn seen_from(&self, view: &View) -> View {
        if self.airless.moving && view.ground().is_some() && view.exact() {
            view.wider(ROOM)
        } else {
            view.clone()
        }
    }

    fn sides(p: Profile) -> (u32, u32) {
        (if p == Profile::Ultra { 1536 } else { 1024 }, 512)
    }

    /// What does not come from the heights, for [`Airless::sunlight`].
    pub(super) fn sunlit_body(&self) -> Option<Lamp> {
        Some(Lamp {
            sun: self.light().filter(|_| self.sunlit())?,
            radius: self.radius(),
            frame: self.body_frame() as u8,
            sides: Self::sides(self.profile),
        })
    }
}

/// The Sun over a body of this radius, in this frame.
#[derive(Clone, Copy)]
pub(super) struct Lamp {
    sun: Sun,
    radius: f64,
    frame: u8,
    sides: (u32, u32),
}

impl Airless {
    /// For the renderer, after [`Engine::update_shades`].
    pub(super) fn sunlight<'a>(
        &'a self,
        lamp: Lamp,
        store: Option<&'a Store>,
        view: &View,
    ) -> Sunlight<'a> {
        let sun = lamp.sun;
        let shadows = self.nets.as_ref().zip(store);
        let shadows = shadows.map(|(nets, store)| {
            let mut h = DefaultHasher::new();
            let around = shade::Around::new(view, nets.sun);
            let mut list = |ids: &[TileId]| -> Vec<High> {
                let one = |id: &TileId| {
                    let p = shade::nearest(view, *id);
                    let plot = store.plot(p);
                    (p.id, store.source(p.id)).hash(&mut h);
                    High {
                        around: around.of(p.id),
                        plot,
                    }
                };
                ids.iter().map(one).collect()
            };
            let near = list(&self.under[0]);
            let wide = list(&self.under[1]);
            for n in [Some(&nets.near), nets.wide.as_ref()].into_iter().flatten() {
                n.from.map(f64::to_bits).hash(&mut h);
                n.step.map(f64::to_bits).hash(&mut h);
            }
            [sun.lng, sun.lat].map(f64::to_bits).hash(&mut h);
            Shadows {
                nets,
                near,
                wide,
                side: lamp.sides.0,
                wide_side: lamp.sides.1,
                key: h.finish(),
                frame: lamp.frame,
                moving: self.moving,
            }
        });
        Sunlight {
            radius: lamp.radius,
            shadows,
        }
    }
}
