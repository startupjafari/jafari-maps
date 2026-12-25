//! The sky, the Sun, the globe that turns, and when the background may move.

use super::{Map, error};
use mapengine::effects::Profile;
use mapengine::effects::sky::{SkyLook, stars};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
impl Map {
    /// `on` false: the usual picture, nothing of the sky is kept.
    pub fn set_sky(&mut self, on: bool, haze: bool, stars: bool) {
        self.engine.set_sky(on.then_some(SkyLook { haze, stars }));
    }

    /// The file that `scripts/stars.mjs` makes. After `set_sky`.
    pub fn set_stars(&mut self, bytes: &[u8]) -> Result<(), JsError> {
        let list = stars(bytes).ok_or_else(|| error("not a list of stars"))?;
        self.engine.set_stars(list);
        Ok(())
    }

    /// Seconds since 1970. `lit`: the Sun shines from where it was then,
    /// otherwise the light is even and only the stars follow. After `set_sky`.
    pub fn set_sun(&mut self, time: f64, lit: bool) {
        self.engine.set_moment(time, lit);
    }

    /// Degrees a second; any other movement of the camera brings it to 0.
    pub fn set_spin(&mut self, speed: f64) {
        self.engine.set_spin(speed);
    }

    pub fn spin(&self) -> f64 {
        self.engine.spin()
    }

    /// False while nobody sees the map.
    pub fn set_background(&mut self, on: bool) {
        self.engine.set_background(on);
    }

    /// The background moves.
    pub fn ambient(&self) -> bool {
        self.engine.ambient()
    }

    /// Something else than the background needs the next frame.
    pub fn changing(&self) -> bool {
        self.engine.changing()
    }

    /// 0 performance, 1 balanced, 2 ultra.
    pub fn set_profile(&mut self, p: u8) {
        self.engine.set_profile(match p {
            0 => Profile::Performance,
            1 => Profile::Balanced,
            _ => Profile::Ultra,
        });
    }
}
