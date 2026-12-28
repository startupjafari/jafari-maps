//! Satellites, aircraft and ships. The SDK has checked the lists before.

use super::{Map, error};
use mapengine::effects::flyers::{Elements, Heard, Kind};
use wasm_bindgen::prelude::*;

pub(super) fn now() -> f64 {
    js_sys::Date::now() / 1000.0
}

fn kind(n: u8) -> Kind {
    match n {
        0 => Kind::Satellite,
        1 => Kind::Aircraft,
        _ => Kind::Ship,
    }
}

#[wasm_bindgen]
impl Map {
    /// Ten numbers for each: key, epoch in seconds since 1970, revolutions a
    /// day, eccentricity, inclination, node, perigee, anomaly in degrees,
    /// drag, 1 = drawn larger. Four bytes of `colors` for each.
    pub fn set_satellites(&mut self, numbers: &[f64], colors: &[u8]) -> Result<(), JsError> {
        let (rows, colors) = (numbers.as_chunks::<10>().0, colors.as_chunks::<4>().0);
        if rows.len() != colors.len() {
            return Err(error("not satellites"));
        }
        let all: Vec<Elements> = rows
            .iter()
            .zip(colors)
            .map(|(r, color)| Elements {
                key: r[0] as u32,
                epoch: r[1],
                motion: r[2],
                eccentricity: r[3],
                inclination: r[4],
                node: r[5],
                perigee: r[6],
                anomaly: r[7],
                drag: r[8],
                large: r[9] > 0.0,
                color: *color,
            })
            .collect();
        self.engine.set_satellites(&all, now());
        Ok(())
    }

    /// Eight numbers for each: key, time in seconds since 1970, longitude,
    /// latitude, metres, m/s, course in degrees, m/s up.
    pub fn set_aircraft(&mut self, numbers: &[f64], colors: &[u8]) -> Result<(), JsError> {
        let (rows, colors) = (numbers.as_chunks::<8>().0, colors.as_chunks::<4>().0);
        if rows.len() != colors.len() {
            return Err(error("not aircraft"));
        }
        let all: Vec<Heard> = rows
            .iter()
            .zip(colors)
            .map(|(r, color)| Heard {
                key: r[0] as u32,
                time: r[1],
                lng: r[2],
                lat: r[3],
                metres: r[4],
                speed: r[5],
                course: r[6],
                climb: r[7],
                nose: Some(r[6]),
                color: *color,
            })
            .collect();
        self.engine.set_aircraft(&all, now());
        Ok(())
    }

    /// Seven numbers for each: key, time in seconds since 1970, longitude,
    /// latitude, m/s, course and heading in degrees; -1 for what is not known.
    pub fn set_ships(&mut self, numbers: &[f64], colors: &[u8]) -> Result<(), JsError> {
        let (rows, colors) = (numbers.as_chunks::<7>().0, colors.as_chunks::<4>().0);
        if rows.len() != colors.len() {
            return Err(error("not ships"));
        }
        let all: Vec<Heard> = rows
            .iter()
            .zip(colors)
            .map(|(r, color)| Heard {
                key: r[0] as u32,
                time: r[1],
                lng: r[2],
                lat: r[3],
                metres: 0.0,
                speed: if r[5] < 0.0 { 0.0 } else { r[4] },
                course: r[5].max(0.0),
                climb: 0.0,
                nose: [r[6], r[5]].into_iter().find(|v| *v >= 0.0),
                color: *color,
            })
            .collect();
        self.engine.set_ships(&all, now());
        Ok(())
    }

    /// Kind 0 is a satellite, 1 an aircraft, 2 a ship, any other number nothing.
    pub fn choose_flyer(&mut self, of: u8, key: u32) {
        self.engine.choose_flyer((of < 3).then(|| (kind(of), key)));
    }

    pub fn renew_flyers(&mut self) {
        self.engine.renew_flyers();
    }

    /// Kind and key of each, the nearest first.
    pub fn flyers_at(&self, x: f64, y: f64, radius: f64) -> Vec<u32> {
        let all = self.engine.flyers_at([x, y], radius);
        all.into_iter()
            .flat_map(|(k, key)| [k as u32, key])
            .collect()
    }

    /// Longitude, latitude, metres, m/s over the ground; empty: not known.
    pub fn flyer(&self, of: u8, key: u32) -> Vec<f64> {
        let p = self.engine.flyer(kind(of), key);
        p.map_or_else(Vec::new, |p| vec![p.lng, p.lat, p.metres, p.speed])
    }
}
