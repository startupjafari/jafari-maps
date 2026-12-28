//! Where the Sun and the Earth stand: `ephemeris.json`, see `docs/MOON.md`.
//!
//! The kernels of JPL are read only when a dataset is built. The file holds a
//! table with even steps and the largest error of reading between them.

pub mod daf;
pub mod orbits;
pub mod sky;

use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
pub use sky::{Kernels, Place, Sky};

pub const FROM: i64 = 1_577_836_800; // 2020-01-01
pub const TO: i64 = 2_556_144_000; // 2051-01-01
/// With it the error of reading between the samples is about half a second of
/// arc, most of it the rounding of the file.
pub const STEP: i64 = 12 * 3600;

/// Kernels under `https://naif.jpl.nasa.gov/pub/naif/generic_kernels/`.
pub const PLANETS: &str = "spk/planets/de440s.bsp";
pub const TURN: &str = "pck/moon_pa_de440_200625.bpc";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Columns {
    pub sun_lon: Vec<f64>,
    pub sun_lat: Vec<f64>,
    pub sun_km: Vec<f64>,
    pub earth_lon: Vec<f64>,
    pub earth_lat: Vec<f64>,
    pub earth_km: Vec<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Table {
    /// Unix seconds of the first sample, one step before the term of validity.
    pub start: i64,
    pub step_s: i64,
    pub count: usize,
    pub columns: Columns,
}

/// The largest difference between a table and the kernels.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct Error {
    pub sun_deg: f64,
    pub sun_km: f64,
    pub earth_deg: f64,
    pub earth_km: f64,
}

/// Cubic through four even samples, `f` of the way from the second to the
/// third.
pub(crate) fn cubic(y: [f64; 4], f: f64) -> f64 {
    let (a, b, c) = (f + 1.0, f - 1.0, f - 2.0);
    -f * b * c / 6.0 * y[0] + a * b * c / 2.0 * y[1] - a * f * c / 2.0 * y[2]
        + a * f * b / 6.0 * y[3]
}

/// Degrees east that may pass 180 between samples.
pub(crate) fn cubic_lon(mut y: [f64; 4], f: f64) -> f64 {
    for i in 1..4 {
        y[i] = y[i - 1] + (y[i] - y[i - 1] + 180.0).rem_euclid(360.0) - 180.0;
    }
    (cubic(y, f) + 180.0).rem_euclid(360.0) - 180.0
}

fn round(v: f64, digits: i32) -> f64 {
    let k = 10f64.powi(digits);
    (v * k).round() / k
}

impl Table {
    /// Good for `from..=to`.
    pub fn build(kernels: &Kernels, from: i64, to: i64, step_s: i64) -> Result<Self> {
        ensure!(step_s > 0 && to > from, "empty term");
        let start = from - step_s;
        let count = usize::try_from((to - from).div_euclid(step_s) + 4)?;
        let mut c = Columns::default();
        for i in 0..count as i64 {
            let sky = kernels.sky(sky::et((start + i * step_s) as f64))?;
            c.sun_lon.push(round(sky.sun.lon, 4));
            c.sun_lat.push(round(sky.sun.lat, 4));
            c.sun_km.push(round(sky.sun.km, 0));
            c.earth_lon.push(round(sky.earth.lon, 4));
            c.earth_lat.push(round(sky.earth.lat, 4));
            c.earth_km.push(round(sky.earth.km, 1));
        }
        Ok(Self {
            start,
            step_s,
            count,
            columns: c,
        })
    }

    /// `None` outside of the table.
    pub fn at(&self, unix: f64) -> Option<Sky> {
        if self.step_s <= 0 {
            return None;
        }
        let x = (unix - self.start as f64) / self.step_s as f64;
        if !(x >= 1.0 && x <= self.count as f64 - 2.0) {
            return None;
        }
        let i = (x.floor() as usize).min(self.count - 3);
        let f = x - i as f64;
        let four = |c: &[f64]| -> Option<[f64; 4]> { c.get(i - 1..i + 3)?.try_into().ok() };
        let c = &self.columns;
        let place = |lon: &[f64], lat: &[f64], km: &[f64]| {
            Some(Place {
                lon: cubic_lon(four(lon)?, f),
                lat: cubic(four(lat)?, f),
                km: cubic(four(km)?, f),
            })
        };
        Some(Sky {
            sun: place(&c.sun_lon, &c.sun_lat, &c.sun_km)?,
            earth: place(&c.earth_lon, &c.earth_lat, &c.earth_km)?,
        })
    }

    /// Compared with the kernels in the middle of every step, where a cubic is
    /// at its worst, and a third of the way.
    pub fn error(&self, kernels: &Kernels) -> Result<Error> {
        let mut e = Error::default();
        for i in 1..self.count - 2 {
            for f in [1.0 / 3.0, 0.5] {
                let unix = self.start as f64 + (i as f64 + f) * self.step_s as f64;
                let (a, b) = (
                    self.at(unix).context("outside of the table")?,
                    kernels.sky(sky::et(unix))?,
                );
                e.sun_deg = e.sun_deg.max(apart(a.sun, b.sun));
                e.earth_deg = e.earth_deg.max(apart(a.earth, b.earth));
                e.sun_km = e.sun_km.max((a.sun.km - b.sun.km).abs());
                e.earth_km = e.earth_km.max((a.earth.km - b.earth.km).abs());
            }
        }
        Ok(e)
    }
}

/// Angle between two directions, degrees.
fn apart(a: Place, b: Place) -> f64 {
    geocore::body::MOON.distance((a.lon, a.lat), (b.lon, b.lat)) / geocore::body::MOON.radius
        * 180.0
        / std::f64::consts::PI
}

/// The whole file. `orbits` are of [`orbits::track`], or empty.
pub fn build(kernels: &Kernels, orbits: &[Value]) -> Result<Value> {
    let table = Table::build(kernels, FROM, TO, STEP)?;
    let error = table.error(kernels)?;
    Ok(json!({
        "version": 1,
        "body": "moon",
        "from": "2020-01-01T00:00:00Z",
        "to": "2051-01-01T00:00:00Z",
        "start": table.start,
        "step_s": table.step_s,
        "count": table.count,
        "columns": table.columns,
        "interpolation": "cubic Lagrange over samples i-1, i, i+1, i+2; differences of longitudes are first brought to -180..180",
        "error": {
            "sun_deg": round(error.sun_deg, 6),
            "sun_km": round(error.sun_km, 1),
            "earth_deg": round(error.earth_deg, 6),
            "earth_km": round(error.earth_km, 2),
            "method": "largest difference from the kernels at 1/3 and 1/2 of every step"
        },
        "radii_km": { "moon": sky::MOON_RADIUS_KM, "earth": sky::EARTH_RADIUS_KM, "sun": sky::SUN_RADIUS_KM },
        "derived": {
            "disc_arcsec": "2 * asin(radius / km) * 206264.806",
            "moon_phase": "(1 + cos(angle between sun and earth)) / 2",
            "earth_phase": "(1 + cos(angle at the earth between moon and sun)) / 2"
        },
        "time": "Unix seconds, UTC; after the last announced leap second TAI-UTC stays 37 s",
        "system": "IAU_2015:30100, mean Earth/polar axis (MOON_ME_DE440_ME421); apparent places from the centre of the Moon with light time and aberration",
        "source": {
            "id": "naif-de440",
            "product": "de440s.bsp, moon_pa_de440_200625.bpc, moon_de440_250416.tf",
            "url": "https://naif.jpl.nasa.gov/pub/naif/generic_kernels/",
            "citation": "Park, R. S., Folkner, W. M., Williams, J. G., Boggs, D. H. (2021). The JPL Planetary and Lunar Ephemerides DE440 and DE441. The Astronomical Journal 161:105",
            "attribution": "NASA/JPL NAIF"
        },
        "orbits": orbits,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every row of the answers of Horizons with the sky of `at`.
    fn compare(at: impl Fn(f64) -> Sky) -> (f64, f64, f64, f64, f64) {
        let mut worst = (0f64, 0f64, 0f64, 0f64, 0f64);
        let rows = include_str!("../data/horizons/views.tsv");
        let rows = rows.lines().filter(|l| !l.starts_with('#'));
        for row in rows {
            let c: Vec<&str> = row.split('\t').collect();
            let n = |i: usize| c[i].parse::<f64>().unwrap();
            let sky = at(n(4));
            let (body, disc, lit) = match c[0] {
                "sun" => (sky.sun, sky.sun_arcsec(), 1.0),
                _ => (sky.earth, sky.earth_arcsec(), sky.earth_phase()),
            };
            let (azimuth, height) = Sky::over_horizon(body, n(1), n(2), n(3));
            let off = apart(
                Place {
                    lon: azimuth,
                    lat: height,
                    km: 1.0,
                },
                Place {
                    lon: n(5),
                    lat: n(6),
                    km: 1.0,
                },
            );
            worst.0 = worst.0.max(off);
            if c[0] == "earth" {
                worst.1 = worst.1.max((lit * 100.0 - n(7)).abs());
            } else {
                worst.2 = worst.2.max((disc - n(8)).abs());
            }
            let site = Place {
                lon: n(1),
                lat: n(2),
                km: 1737.4 + n(3) / 1000.0,
            }
            .vector();
            let b = body.vector();
            let km = (0..3).map(|i| (b[i] - site[i]).powi(2)).sum::<f64>().sqrt();
            let off = (km - n(9)).abs();
            if c[0] == "earth" {
                worst.3 = worst.3.max(off);
            } else {
                worst.4 = worst.4.max(off);
            }
        }
        worst
    }

    #[test]
    fn a_cubic_is_exact_for_cubics_and_goes_round() {
        let p = |x: f64| 2.0 * x.powi(3) - x * x + 0.5;
        let y = [p(-1.0), p(0.0), p(1.0), p(2.0)];
        assert!((cubic(y, 0.3) - p(0.3)).abs() < 1e-12);
        assert!((cubic_lon([178.0, 179.5, -179.0, -177.5], 0.5) + 179.75).abs() < 1e-9);
        assert!((cubic_lon([-178.0, 179.0, 176.0, 173.0], 0.5) - 177.5).abs() < 1e-9);
    }

    #[test]
    fn samples_agree_with_horizons() {
        // Rows of the built table round the moments of the answers.
        let tables: Vec<Table> =
            serde_json::from_str(include_str!("../data/horizons/samples.json")).unwrap();
        let (angle, lit, disc, earth, sun) =
            compare(|t| tables.iter().find_map(|x| x.at(t)).expect("no samples"));
        assert!(angle < 5e-4, "{angle}°");
        // Ours is for the centre of the Moon, theirs for places on it.
        assert!(lit < 0.15, "{lit} %");
        assert!(disc < 0.5, "{disc}″");
        assert!(earth < 0.5 && sun < 5.0, "{earth} km, {sun} km");
        assert!(tables[0].at(0.0).is_none() && tables[0].at(f64::NAN).is_none());
    }

    fn kernels() -> Kernels {
        let at = std::env::var("JMAPS_NAIF").expect("JMAPS_NAIF: directory with the kernels");
        let read = |n: &str| std::fs::read(std::path::Path::new(&at).join(n)).unwrap();
        Kernels::read(&read("de440s.bsp"), &read("moon_pa_de440_200625.bpc")).unwrap()
    }

    /// `JMAPS_NAIF=… cargo test -p planet kernels -- --ignored --nocapture`
    #[test]
    #[ignore = "needs 45 MB of kernels"]
    fn kernels_agree_with_naif_and_horizons() {
        let k = kernels();
        // The example of `moon_de440_250416.tf`, km.
        let earth = k.earth_geometric(717_768_000.0).unwrap();
        for (a, b) in earth.iter().zip([374_008.654, -23_435.970, 10_141.334]) {
            assert!((a - b).abs() < 0.002, "{a} {b}");
        }
        let direct = compare(|t| k.sky(sky::et(t)).unwrap());
        println!(
            "kernels against Horizons (deg, %, arcsec, km to the Earth, km to the Sun): {direct:?}"
        );
        assert!(direct.0 < 2e-4);
        for hours in [3, 6, 12, 24] {
            let t = Table::build(&k, FROM, FROM + 2 * 365 * 86400, hours * 3600).unwrap();
            println!("{hours} h: {:?}", t.error(&k).unwrap());
        }
        let rows = include_str!("../data/horizons/views.tsv").lines();
        let times: std::collections::BTreeSet<i64> = rows
            .filter(|l| !l.starts_with('#'))
            .map(|l| l.split('\t').nth(4).unwrap().parse().unwrap())
            .collect();
        let samples: Vec<Table> = times
            .iter()
            .map(|t| {
                let from = t.div_euclid(STEP) * STEP;
                Table::build(&k, from, from + STEP, STEP).unwrap()
            })
            .collect();
        println!("{}", serde_json::to_string(&samples).unwrap());
        let ours: Vec<Table> =
            serde_json::from_str(include_str!("../data/horizons/samples.json")).unwrap();
        for (a, b) in samples.iter().zip(&ours) {
            assert_eq!(a.columns.sun_lon, b.columns.sun_lon);
        }
    }
}
