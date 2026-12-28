//! The sky around the globe, and the globe that turns by itself.

use super::Engine;
use crate::effects::sky::{Sky, SkyLook, Star};
use crate::sun;

impl Engine {
    /// `None`: the usual picture, and nothing of the sky is kept.
    pub fn set_sky(&mut self, look: Option<SkyLook>) {
        match look {
            Some(look) => self.effect(Sky::new).set(look),
            None => self.drop_effect::<Sky>(),
        }
        self.turn_sky();
    }

    /// For a sky that is there.
    pub fn set_stars(&mut self, list: Vec<Star>) {
        if self.has_effect::<Sky>() {
            self.effect(Sky::new).set_stars(list);
        }
    }

    /// How the stars stand and, with `lit`, where the Sun is. Seconds since
    /// 1970. Without `lit` the light is even.
    pub fn set_moment(&mut self, time: f64, lit: bool) {
        let time = if time.is_finite() { time } else { 0.0 };
        // The formulas are those of the Earth.
        if self.planet.is_none() {
            self.set_sun(lit.then(|| sun::position(time)));
        }
        if self.has_effect::<Sky>() {
            self.effect(Sky::new).turn_to(time);
        }
    }

    /// Degrees a second to the east, as the Earth turns: the camera goes
    /// west. Any other movement of the camera ends it. It is a part of the
    /// background and works on the globe only.
    pub fn set_spin(&mut self, speed: f64) {
        let speed = if speed.is_finite() {
            speed.clamp(-90.0, 90.0)
        } else {
            0.0
        };
        if speed != self.spin {
            self.spin = speed;
            self.dirty = true;
        }
    }

    pub fn spin(&self) -> f64 {
        self.spin
    }

    pub(super) fn spins(&self) -> bool {
        self.spin != 0.0 && self.background_runs() && self.view_is_round()
    }

    fn view_is_round(&self) -> bool {
        crate::camera::View::new(self.camera, self.viewport, self.space()).globe > 0.0
    }

    pub(super) fn turn(&mut self, ms: f64) {
        if self.spins() {
            if self.planet.is_some() {
                let mut p = self.place();
                p.lng -= self.spin * ms / 1000.0;
                return self.go(p);
            }
            let mut c = self.camera;
            c.center.x -= self.spin * ms / 1000.0 / 360.0;
            self.set(c);
        }
    }
}
