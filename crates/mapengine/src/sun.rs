//! Where the Sun stands, for shaders and effects.
//!
//! The formulas of low precision of the Astronomical Almanac ("Low precision
//! formulas for the Sun's coordinates"): 0.01° from 1950 to 2050, without
//! refraction. `packages/maps-sdk/src/atmosphere.ts` has the same ones, and
//! both are checked against `tests/data/sun.json`.

use crate::camera::{World, smoothstep, turn};

/// Sine of 18 degrees: farther below the horizon the Sun gives no light.
pub const TWILIGHT: f64 = 0.309_016_994_374_947_4;

/// The place that has the Sun overhead, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    pub lng: f64,
    pub lat: f64,
}

/// Days from noon of 1 January 2000 to a moment in seconds since 1970. The
/// minute between universal and terrestrial time does not matter here.
fn days(unix: f64) -> f64 {
    unix / 86_400.0 - 10_957.5
}

/// How far the Earth has turned under the stars, degrees: the right ascension
/// over longitude 0.
pub fn sidereal(unix: f64) -> f64 {
    (280.460_618_37 + 360.985_647_366_29 * days(unix)).rem_euclid(360.0)
}

/// The Sun at a moment, seconds since 1970. `lat` is its declination, `-lng`
/// its hour angle in Greenwich.
pub fn position(unix: f64) -> Sun {
    let n = days(unix);
    let mean = 280.460 + 0.985_647_4 * n;
    let anomaly = (357.528 + 0.985_600_3 * n).to_radians();
    let along = mean + 1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin();
    let tilt = (23.439 - 0.000_000_4 * n).to_radians();
    let (sin, cos) = along.to_radians().sin_cos();
    let ascension = (tilt.cos() * sin).atan2(cos).to_degrees();
    Sun {
        lng: turn(sidereal(unix), ascension),
        lat: (tilt.sin() * sin).asin().to_degrees(),
    }
}

impl From<World> for Sun {
    /// The Sun that stands over a place.
    fn from(w: World) -> Self {
        let (lng, lat) = w.to_lnglat();
        Self { lng, lat }
    }
}

impl Sun {
    /// Axes of the Earth: x to 0° N 0° E, y to 0° N 90° E, z to the North Pole.
    pub fn globe(self) -> [f64; 3] {
        let (sin, cos) = self.lat.to_radians().sin_cos();
        let (s, c) = self.lng.to_radians().sin_cos();
        [cos * c, cos * s, sin]
    }

    /// Axes of the map at a place: x east, y south, z up.
    pub fn local(self, at: World) -> [f64; 3] {
        let [x, y, z] = self.globe();
        let (lng, lat) = at.to_lnglat();
        let (sin, cos) = lat.to_radians().sin_cos();
        let (s, c) = lng.to_radians().sin_cos();
        let out = x * c + y * s;
        [y * c - x * s, out * sin - z * cos, out * cos + z * sin]
    }

    /// Light at a place: 0 in the night, 1 in the day.
    pub fn daylight(self, at: World) -> f64 {
        smoothstep(-TWILIGHT, 0.0, self.local(at)[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-9), "{a:?} {b:?}");
    }

    #[test]
    fn the_sun_stands_where_it_should() {
        let noon = Sun { lng: 0.0, lat: 0.0 };
        let at = |lng, lat| World::from_lnglat(lng, lat);
        near(noon.local(at(0.0, 0.0)), [0.0, 0.0, 1.0]);
        // Evening in the east, morning in the west.
        near(noon.local(at(90.0, 0.0)), [-1.0, 0.0, 0.0]);
        near(noon.local(at(-90.0, 0.0)), [1.0, 0.0, 0.0]);
        // In the south of a northern place.
        let h = 0.5f64.sqrt();
        near(noon.local(at(0.0, 45.0)), [0.0, h, h]);
        near(
            Sun {
                lng: 90.0,
                lat: 0.0,
            }
            .globe(),
            [0.0, 1.0, 0.0],
        );
    }

    /// Computed by JPL Horizons (DE441, no refraction).
    const KNOWN: &str = include_str!("../tests/data/sun.json");

    /// Seconds since 1970 of `2026-12-25T06:00Z`.
    fn moment(s: &str) -> f64 {
        let n = |r: std::ops::Range<usize>| s[r].parse::<i64>().unwrap();
        let (y, m, d) = (n(0..4), n(5..7), n(8..10));
        // Years begin in March: the odd day is the last one.
        let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
        let day = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + d - 719_469;
        (day * 86_400 + n(11..13) * 3600 + n(14..16) * 60) as f64
    }

    #[test]
    fn the_sun_is_where_astronomers_see_it() {
        assert_eq!(moment("1970-01-02T00:01Z"), 86_460.0);
        let known: Vec<(String, f64, f64, f64, f64)> = serde_json::from_str(KNOWN).unwrap();
        assert!(known.len() >= 20);
        for (time, lng, lat, azimuth, elevation) in known {
            let v = position(moment(&time)).local(World::from_lnglat(lng, lat));
            let (a, e) = (azimuth.to_radians(), elevation.to_radians());
            let w = [a.sin() * e.cos(), -a.cos() * e.cos(), e.sin()];
            let off = (0..3).map(|i| v[i] * w[i]).sum::<f64>().min(1.0).acos();
            let off = off.to_degrees();
            assert!(off < 0.05, "{time} at {lng} {lat}: {off}");
        }
    }

    #[test]
    fn the_year_turns_when_it_should() {
        // Equinoxes and solstices of 2026, to the minute.
        let lat = |t| position(moment(t)).lat;
        for t in ["2026-03-20T14:46Z", "2026-09-23T00:05Z"] {
            assert!(lat(t).abs() < 0.01, "{t}: {}", lat(t));
        }
        assert!((lat("2026-06-21T08:25Z") - 23.44).abs() < 0.01);
        assert!((lat("2026-12-21T20:50Z") + 23.44).abs() < 0.01);
    }

    #[test]
    fn night_comes_through_twilight() {
        let s = Sun { lng: 0.0, lat: 0.0 };
        let light = |lng| s.daylight(World::from_lnglat(lng, 0.0));
        assert_eq!(light(30.0), 1.0);
        assert!((light(99.0) - 0.5).abs() < 0.05, "{}", light(99.0));
        assert_eq!(light(108.1), 0.0);
        assert_eq!(light(180.0), 0.0);
    }
}
