//! Satellites, aircraft and ships.

use super::Engine;
use crate::effects::flyers::{Elements, Flyers, Heard, Kind, Place};

impl Engine {
    /// The clock of the host, seconds since 1970: before every frame and
    /// before new aircraft.
    pub fn set_flyers_clock(&mut self, now: f64) {
        if let Some(f) = self.effects.tell::<Flyers>() {
            f.clock(now);
        }
    }

    /// Those that were there go on; an empty list removes them.
    pub fn set_satellites(&mut self, all: &[Elements], now: f64) {
        self.change_flyers(all.is_empty(), now, |f| f.set_satellites(all));
    }

    pub fn set_aircraft(&mut self, all: &[Heard], now: f64) {
        self.change_flyers(all.is_empty(), now, |f| f.set_aircraft(all));
    }

    pub fn set_ships(&mut self, all: &[Heard], now: f64) {
        self.change_flyers(all.is_empty(), now, |f| f.set_ships(all));
    }

    fn change_flyers(&mut self, nothing: bool, now: f64, change: impl FnOnce(&mut Flyers)) {
        if nothing && !self.has_effect::<Flyers>() {
            return;
        }
        let f = self.effect(Flyers::new);
        f.clock(now);
        change(f);
        if f.is_empty() {
            self.drop_effect::<Flyers>();
        }
    }

    /// Its way is shown as well.
    pub fn choose_flyer(&mut self, which: Option<(Kind, u32)>) {
        if self.has_effect::<Flyers>() {
            self.effect(Flyers::new).choose(which);
        }
    }

    /// They have moved on although nothing moves by itself.
    pub fn renew_flyers(&mut self) {
        self.dirty |= self.has_effect::<Flyers>();
    }

    /// Near a place of the screen as it was drawn last, the nearest first.
    pub fn flyers_at(&self, at: [f64; 2], radius: f64) -> Vec<(Kind, u32)> {
        let f = self.effects.peek::<Flyers>();
        f.map_or_else(Vec::new, |f| f.at(at, radius))
    }

    pub fn flyer(&self, kind: Kind, key: u32) -> Option<Place> {
        self.effects.peek::<Flyers>()?.place(kind, key)
    }
}
