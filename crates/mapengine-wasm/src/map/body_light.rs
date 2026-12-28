//! Another body under its Sun: light, shadows, what stands on its sky, and
//! flights over it. All of it does nothing on the Earth.

use super::Map;
use mapengine::axes::Turn;
use mapengine::effects::orb::Distant;
use mapengine::engine::Waypoint;
use mapengine::sun::Sun;
use wasm_bindgen::prelude::*;

/// lng, lat, metres over the ground.
fn way(path: &[f64]) -> Vec<Waypoint> {
    let points = path.as_chunks::<3>().0.iter();
    points
        .map(|&[lng, lat, altitude]| Waypoint { lng, lat, altitude })
        .collect()
}

#[wasm_bindgen]
impl Map {
    /// Where the Sun is overhead, degrees; NaN: the light is even. `time` is in
    /// seconds since 1970 and turns the stars; NaN, or a body whose axis is not
    /// known here: there are none.
    pub fn set_sun_vector(&mut self, body: &str, lng: f64, lat: f64, time: f64) {
        if !self.engine.of_body() {
            return;
        }
        let known = lng.is_finite() && lat.is_finite();
        self.engine.set_sun(known.then_some(Sun { lng, lat }));
        let turn = time.is_finite().then(|| Turn::of(body, time)).flatten();
        self.engine.set_turn(turn);
    }

    pub fn set_relief_shadows(&mut self, on: bool) {
        self.engine.set_relief_shadows(on);
    }

    /// Overhead at `lng`, `lat`; `size` is its diameter in degrees, `phase` the
    /// lit share, `distance` metres from the centre or NaN.
    pub fn set_body_in_sky(
        &mut self,
        id: &str,
        lng: f64,
        lat: f64,
        size: f64,
        phase: f64,
        distance: f64,
    ) {
        let b = Distant {
            lng,
            lat,
            size,
            phase,
            distance: distance.is_finite().then_some(distance),
        };
        self.engine.set_body_in_sky(id, Some(b));
    }

    pub fn remove_body_in_sky(&mut self, id: &str) {
        self.engine.set_body_in_sky(id, None);
    }

    /// Three numbers for every point: lng, lat, metres over the ground. `k` is
    /// the part of the way, 0..1.
    pub fn fly_over(&mut self, path: &[f64], k: f64) {
        self.engine.fly_over(&way(path), k);
    }

    /// How long that should take, ms.
    pub fn flight_time(&self, path: &[f64]) -> f64 {
        self.engine.flight_time(&way(path))
    }

    /// Longitude, latitude, zoom, bearing and pitch of its beginning.
    pub fn flight_start(&self, path: &[f64]) -> Vec<f64> {
        let p = self.engine.flight_start(&way(path));
        p.map_or(Vec::new(), |p| {
            vec![p.lng, p.lat, p.zoom, p.bearing, p.pitch]
        })
    }
}
