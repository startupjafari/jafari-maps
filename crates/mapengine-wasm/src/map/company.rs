//! The other world beside the globe, and the way there.

use super::Map;
use super::scene::place_of;
use mapengine::camera::Padding;
use mapengine::engine::Globe;
use mapengine::worlds::World;
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Map {
    /// `earth` or `moon`, seconds since 1970, CSS pixels that are covered; any
    /// other name takes it away.
    pub fn set_neighbour(
        &mut self,
        world: &str,
        time: f64,
        top: f64,
        right: f64,
        bottom: f64,
        left: f64,
    ) {
        let padding = Padding {
            top,
            right,
            bottom,
            left,
        };
        let n = World::named(world).map(|w| (w, time, padding));
        self.engine.set_neighbour(n);
    }

    /// Its picture: a plate carrée of `side` × `side` / 2 pixels, RGBA. False
    /// for anything else.
    pub fn set_neighbour_picture(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.engine.set_neighbour_picture(side, rgba)
    }

    /// The same picture of the world of this map: it lies over the globe that
    /// leaves, so that it becomes the ball of the other map.
    pub fn set_own_picture(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.engine.set_own_picture(side, rgba)
    }

    /// The globe of the other map as it is on the screen there, `side` × `side`
    /// pixels, RGBA, with a margin of 1 / 50 of its radius.
    pub fn set_arrival(&mut self, side: u32, rgba: &[u8]) -> bool {
        self.engine.set_arrival(side, rgba)
    }

    /// How much of that is seen on the ball, 0..1.
    pub fn show_arrival(&mut self, part: f64) {
        self.engine.show_arrival(part);
    }

    /// The body that can be pressed: x, y, radius, 1 if it is to scale, 0 the
    /// Earth or 1 the Moon. Empty: none.
    pub fn neighbour(&self) -> Vec<f64> {
        self.engine.neighbour().map_or(Vec::new(), |s| {
            vec![
                s.at[0],
                s.at[1],
                s.radius,
                f64::from(u8::from(s.to_scale)),
                f64::from(u8::from(s.world == World::Moon)),
            ]
        })
    }

    /// Of the whole globe on the screen: x, y, radius, the same in distances to
    /// the eye, longitude, latitude, bearing, 1 without a Sun. Empty beside a
    /// plane.
    pub fn globe(&self) -> Vec<f64> {
        self.engine.globe().map_or(Vec::new(), |g| {
            vec![
                g.at[0], g.at[1], g.radius, g.near, g.lng, g.lat, g.bearing, g.even,
            ]
        })
    }

    /// Zooms from a camera to where the globe is seen as a whole.
    pub fn passage_depth(&self, from: &[f64]) -> f64 {
        self.engine.passage_depth(place_of(from))
    }

    /// Leads the way to the neighbour, which ends where `to`, see
    /// [`Map::globe`], tells. `s` is the part of the way, 0..1.
    pub fn passage(&mut self, from: &[f64], to: &[f64], s: f64) {
        let &[x, y, radius, near, lng, lat, bearing, even] = to else {
            return;
        };
        let to = Globe {
            at: [x, y],
            radius,
            near: near.clamp(0.0, 0.99),
            lng,
            lat,
            bearing,
            even,
        };
        self.engine.passage(place_of(from), &to, s);
    }

    /// Ends it: everything is as before.
    pub fn leave_passage(&mut self, from: &[f64]) {
        self.engine.leave_passage(place_of(from));
    }
}
