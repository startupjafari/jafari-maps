//! Places of spacecraft round the Moon: answers of JPL Horizons turned with
//! the Moon. They are good only for the days that were asked for; nothing is
//! computed beyond them.

use super::{Kernels, cubic, round, sky};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

/// A line of `orbits.json` next to the answers. `tracked_until` stands in the
/// head of an answer: later places are predictions.
#[derive(Debug, Deserialize)]
pub struct Craft {
    pub id: String,
    pub names: Value,
    pub file: String,
    pub horizons: String,
    pub tracked_until: String,
    pub asked: String,
}

/// Request of an answer that [`track`] reads, a place every two minutes.
/// `from` and `to` are days such as `2026-12-28`.
pub fn query(horizons: &str, from: &str, to: &str) -> String {
    format!(
        "https://ssd.jpl.nasa.gov/api/horizons.api?format=text&COMMAND='{horizons}'&EPHEM_TYPE='VECTORS'\
         &CENTER='500@301'&START_TIME='{from}'&STOP_TIME='{to}'&STEP_SIZE='2m'&REF_PLANE='FRAME'\
         &REF_SYSTEM='ICRF'&TIME_TYPE='UT'&VEC_TABLE='1'&OUT_UNITS='KM-S'&CSV_FORMAT='YES'"
    )
}

/// All spacecraft of a directory; none without `orbits.json`.
pub fn read(dir: &Path, kernels: &Kernels) -> Result<Vec<Value>> {
    let list = dir.join("orbits.json");
    if !list.exists() {
        return Ok(Vec::new());
    }
    let list: Vec<Craft> = serde_json::from_slice(&std::fs::read(&list)?)?;
    list.iter()
        .map(|c| {
            // The name comes from a file: it may not lead out of the directory.
            ensure!(
                Path::new(&c.file).file_name() == Some(c.file.as_ref()),
                "{}: not a plain name",
                c.file
            );
            let text = std::fs::read_to_string(dir.join(&c.file))?;
            track(&text, c, kernels).with_context(|| c.file.clone())
        })
        .collect()
}

pub fn track(answer: &str, craft: &Craft, kernels: &Kernels) -> Result<Value> {
    let head = |s: &str| answer.contains(s);
    ensure!(
        head("Center body name: Moon (301)") && head("Reference frame : ICRF"),
        "not places round the Moon in the ICRF"
    );
    ensure!(head("KM-S") && head(" UT "), "not kilometres and UT");
    let rows = answer
        .split_once("$$SOE")
        .and_then(|(_, r)| r.split_once("$$EOE"))
        .context("no places in the answer")?
        .0;
    let mut times = Vec::new();
    let mut xyz: [Vec<f64>; 3] = Default::default();
    for row in rows.lines().filter(|r| !r.trim().is_empty()) {
        let c: Vec<&str> = row.split(',').map(str::trim).collect();
        let n = |i: usize| -> Result<f64> { Ok(c.get(i).context("short row")?.parse()?) };
        let unix = ((n(0)? - 2_440_587.5) * 86400.0).round();
        let v = sky::apply(&kernels.turn(sky::et(unix))?, [n(2)?, n(3)?, n(4)?]);
        let km = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        ensure!(km > sky::MOON_RADIUS_KM - 10.0, "a place under the ground");
        times.push(unix as i64);
        for (all, one) in xyz.iter_mut().zip(v) {
            all.push(round(one, 2));
        }
    }
    ensure!(times.len() >= 5, "too few places");
    let step = times[1] - times[0];
    ensure!(
        step > 0 && times.windows(2).all(|w| w[1] - w[0] == step),
        "uneven steps"
    );
    Ok(json!({
        "id": craft.id,
        "names": craft.names,
        "start": times[0],
        "step_s": step,
        "count": times.len(),
        // Cubic, so the first and the last step serve only their neighbours.
        "from": times[1],
        "to": times[times.len() - 2],
        "tracked_until": craft.tracked_until,
        "x_km": xyz[0], "y_km": xyz[1], "z_km": xyz[2],
        "error_km": round(gap(&xyz) / 16.0, 3),
        "system": "IAU_2015:30100, x to 0° E, y to 90° E, z to the north pole, from the centre of the Moon",
        "source": {
            "id": "jpl-horizons",
            "product": format!("{} ({})", craft.horizons, craft.id),
            "url": "https://ssd.jpl.nasa.gov/horizons/",
            "citation": format!("JPL Horizons On-Line Ephemeris System, NASA Jet Propulsion Laboratory; asked {}", craft.asked),
            "attribution": "NASA/JPL Horizons"
        },
    }))
}

/// The largest miss of a cubic through every second sample; with the real step
/// it is sixteen times smaller.
fn gap(xyz: &[Vec<f64>; 3]) -> f64 {
    (3..xyz[0].len().saturating_sub(3))
        .map(|i| {
            xyz.iter()
                .map(|c| (cubic([c[i - 3], c[i - 1], c[i + 1], c[i + 3]], 0.5) - c[i]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(0.0, f64::max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circle_is_read_between_its_samples() {
        // Two hours round, a sample every two minutes.
        let at = |i: f64| (i / 60.0 * std::f64::consts::TAU).sin_cos();
        let line =
            |f: fn((f64, f64)) -> f64| (0..60).map(|i| 1800.0 * f(at(f64::from(i)))).collect();
        let xyz: [Vec<f64>; 3] = [line(|p| p.0), line(|p| p.1), vec![0.0; 60]];
        let told = gap(&xyz) / 16.0;
        let (x, y) = at(10.5);
        let half = |c: &Vec<f64>| cubic([c[9], c[10], c[11], c[12]], 0.5);
        let miss = (half(&xyz[0]) - 1800.0 * x).hypot(half(&xyz[1]) - 1800.0 * y);
        assert!(
            miss < 0.1 && miss < told * 1.05 && told < miss * 1.2,
            "{miss} {told}"
        );
    }
}
