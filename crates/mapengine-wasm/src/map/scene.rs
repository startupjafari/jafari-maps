//! A camera led by the host, the divider between pictures, mountains made
//! higher and colours of slopes.

use super::{Map, place};
use wasm_bindgen::prelude::*;

/// lng, lat, zoom, bearing, pitch.
pub(super) fn place_of(c: &[f64]) -> mapengine::camera::Place {
    let at = |i: usize| c.get(i).copied().unwrap_or(f64::NAN);
    place(at(0), at(1), at(2), at(3), at(4))
}

#[wasm_bindgen]
impl Map {
    /// Puts the camera on the flight between two of them, `k` of the time.
    pub fn travel(&mut self, from: &[f64], to: &[f64], k: f64) {
        self.engine.travel_to(place_of(from), place_of(to), k);
    }

    /// Five numbers for every camera that will be needed soon: tiles of these
    /// places come at the end of `wanted`.
    pub fn expect(&mut self, cameras: &[f64]) {
        let all: Vec<_> = cameras
            .as_chunks::<5>()
            .0
            .iter()
            .map(|c| self.engine.camera_at(place_of(c)))
            .collect();
        self.engine.expect(&all);
    }

    /// How long that flight should take, ms.
    pub fn travel_time(&self, from: &[f64], to: &[f64]) -> f64 {
        let [a, b] = [from, to].map(|c| self.engine.camera_at(place_of(c)));
        self.engine.travel_time(a, b)
    }

    /// The led camera stands still.
    pub fn rest(&mut self) {
        self.engine.rest();
    }

    /// False when something else has taken the camera since `travel`.
    pub fn guided(&self) -> bool {
        self.engine.guided()
    }

    /// 0..1 of the width, NaN: no divider.
    pub fn set_compare(&mut self, at: f64) {
        self.engine.set_compare((!at.is_nan()).then_some(at));
    }

    pub fn set_exaggeration(&mut self, times: f64) {
        self.engine.set_exaggeration(times);
    }

    pub fn set_slopes(&mut self, on: bool) {
        self.engine.set_slopes(on);
    }
}
