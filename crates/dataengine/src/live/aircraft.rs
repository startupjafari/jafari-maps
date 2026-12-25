//! Aircraft around a place. The world is divided into cells that fit into the
//! circle of one request; everybody who looks at a cell gets the same answer.

use super::{Asking, Facts, pause, read, write};
use crate::definition::Live;
use crate::engine::{Core, Entry};
use crate::store::lock;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const NOTES: &str = "aircraft.json";
/// Degrees of latitude of a cell: with 250 nautical miles around its middle
/// there is room for its corners.
const TALL: f64 = 5.625;
const REACH: f64 = 463_000.0;
const DEGREE: f64 = 111_195.0;
/// Where nobody hears anything it is not asked again soon.
const QUIET: i64 = 1800;
/// Older places are worth nothing: 6 minutes are 90 km.
const LONGEST: i64 = 360;
/// Cells in one answer and requests for one of them.
const CELLS: usize = 30;
const AT_ONCE: usize = 2;
const KEPT: usize = 4000;

/// Requests: how many at once after a rest and how many a day come back; both
/// together stay below the limit of any 24 hours, which is 500 for everybody
/// and 7200 with the smallest key.
struct Purse {
    full: f64,
    daily: f64,
}
const EVERYBODY: Purse = Purse {
    full: 140.0,
    daily: 350.0,
};
const KEYED: Purse = Purse {
    full: 1000.0,
    daily: 6000.0,
};

/// In units of the SI; what was not heard is absent.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Aircraft {
    /// Address of the transponder.
    pub id: String,
    pub key: u32,
    /// When the place was heard, seconds since 1970.
    pub time: f64,
    pub lon: f64,
    pub lat: f64,
    pub altitude: Option<f64>,
    pub ground: bool,
    pub speed: Option<f64>,
    pub course: Option<f64>,
    pub climb: Option<f64>,
    pub flight: Option<String>,
    pub registration: Option<String>,
    /// ICAO designator, and the same in words if the source has them.
    pub model: Option<String>,
    pub description: Option<String>,
    pub operator: Option<String>,
    /// `A1`..`C3` of ADS-B.
    pub category: Option<String>,
    pub squawk: Option<String>,
    /// Outside, °C.
    pub outside: Option<f64>,
    pub military: bool,
}

/// What an area has.
#[derive(Clone, Debug, Default)]
pub struct Sight {
    pub aircraft: Vec<Aircraft>,
    /// Cells nobody has been asked about yet.
    pub unknown: usize,
    /// All cells of the area.
    pub cells: usize,
    /// Seconds until another request may bring something new.
    pub next: i64,
    /// The requests of the day are used up, or the source has asked for a pause.
    pub spent: bool,
}

#[derive(Default)]
struct Cell {
    asked: i64,
    came: bool,
    aircraft: Vec<Aircraft>,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    left: Option<f64>,
    counted: i64,
    closed: i64,
    failed: bool,
    came: Option<i64>,
}

#[derive(Default)]
pub struct Air {
    notes: Option<Notes>,
    cells: HashMap<(i32, i32), Cell>,
}

impl Air {
    pub fn facts(&self) -> Facts {
        let n = self.notes.unwrap_or_default();
        Facts {
            fetched: n.came,
            failed: n.failed,
        }
    }
}

/// How many cells a row has.
fn columns(row: i32) -> i32 {
    let south = -90.0 + f64::from(row) * TALL;
    // The edge nearer to the equator is the longer one.
    let near = south.abs().min((south + TALL).abs());
    let near = if south < 0.0 && south + TALL > 0.0 {
        0.0
    } else {
        near
    };
    let half = TALL / 2.0 * DEGREE;
    let wide = 2.0 * (REACH * REACH - half * half).sqrt() * 0.97;
    (360.0 * DEGREE * near.to_radians().cos() / wide)
        .ceil()
        .max(1.0) as i32
}

fn middle((row, column): (i32, i32)) -> [f64; 2] {
    let wide = 360.0 / f64::from(columns(row));
    [
        -180.0 + (f64::from(column) + 0.5) * wide,
        -90.0 + (f64::from(row) + 0.5) * TALL,
    ]
}

fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
    let [(x, y), (u, v)] = [a, b].map(|p| (p[0].to_radians(), p[1].to_radians()));
    let h = ((v - y) / 2.0).sin().powi(2) + y.cos() * v.cos() * ((u - x) / 2.0).sin().powi(2);
    2.0 * h.min(1.0).sqrt().asin() * DEGREE.to_degrees()
}

/// Cells with a place within `reach` of this one, the nearest first.
fn cells(at: [f64; 2], reach: f64) -> Vec<(i32, i32)> {
    let mut out: Vec<(f64, f64, (i32, i32))> = Vec::new();
    for row in 0..(180.0 / TALL) as i32 {
        let south = -90.0 + f64::from(row) * TALL;
        let lat = at[1].clamp(south, south + TALL);
        if (lat - at[1]).abs() * DEGREE > reach {
            continue;
        }
        let half = 180.0 / f64::from(columns(row));
        for column in 0..columns(row) {
            let m = middle((row, column));
            let away = (at[0] - m[0] + 540.0).rem_euclid(360.0) - 180.0;
            let d = metres(at, [m[0] + away.clamp(-half, half), lat]);
            if d <= reach {
                out.push((d, metres(at, m), (row, column)));
            }
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    out.into_iter().map(|c| c.2).take(CELLS).collect()
}

impl Core {
    /// Aircraft within `reach` metres of a longitude and latitude.
    pub fn aircraft(&self, id: &str, at: [f64; 2], reach: f64) -> Result<Sight> {
        let e = self.live_entry(id, Live::Aircraft)?;
        if let Some(why) = self.shut(&e) {
            return Err(Error::Blocked(why));
        }
        let dir = self.sky_dir()?;
        let now = self.now();
        let keyed = e.row.key.is_some();
        let every = if keyed { 60 } else { e.every() as i64 }.max(60);
        let all = cells(at, reach);
        let mut air = lock(&self.sky.aircraft);
        let air = &mut *air;
        if air.cells.len() > KEPT {
            air.cells.retain(|_, c| now - c.asked < QUIET);
        }
        let mut notes = *air.notes.get_or_insert_with(|| read(&dir.join(NOTES)));
        let purse = if keyed { KEYED } else { EVERYBODY };
        let passed = (now - notes.counted).max(0) as f64;
        let left = notes.left.unwrap_or(purse.full) + passed * purse.daily / 86400.0;
        (notes.left, notes.counted) = (Some(left.min(purse.full)), now);

        // How long until a cell may be asked again.
        let wait = |c: Option<&Cell>| match c {
            None => 0,
            Some(c) if c.came && c.aircraft.is_empty() => c.asked + QUIET - now,
            Some(c) => c.asked + every - now,
        };
        // A clock that was set back does not close it for long.
        let shut = |n: &Notes| now < n.closed && n.closed - now <= 86400;
        let mut due: Vec<(i32, i32)> = all
            .iter()
            .copied()
            .filter(|c| wait(air.cells.get(c)) <= 0)
            .collect();
        // Those that have waited longest; the order of equals stays.
        due.sort_by_key(|c| air.cells.get(c).map_or(0, |c| c.asked));
        for c in due.into_iter().take(AT_ONCE) {
            if shut(&notes) || notes.left.unwrap_or(0.0) < 1.0 {
                break;
            }
            notes.left = notes.left.map(|l| l - 1.0);
            // Counted before it is sent: a crash must not forget it.
            save(&dir, &notes)?;
            match self.look(&e, middle(c), now) {
                Ok(aircraft) => {
                    (notes.came, notes.failed) = (Some(now), false);
                    let cell = Cell {
                        asked: now,
                        came: true,
                        aircraft,
                    };
                    air.cells.insert(c, cell);
                }
                Err(Asking::Own(e)) => return Err(e),
                Err(Asking::Net(why)) => {
                    notes.failed = true;
                    notes.closed = now + pause(&why).min(86400);
                    if !matches!(why, crate::net::NetError::RetryLater { .. }) {
                        notes.closed = notes.closed.min(now + 600);
                    }
                    let pause = notes.closed - now;
                    tracing::warn!(source = id, pause, "no aircraft: {why}");
                }
            }
            save(&dir, &notes)?;
        }
        air.notes = Some(notes);

        let mut newest: HashMap<u32, &Aircraft> = HashMap::new();
        for a in all
            .iter()
            .filter_map(|c| air.cells.get(c))
            .flat_map(|c| &c.aircraft)
        {
            if now as f64 - a.time > LONGEST as f64 {
                continue;
            }
            let known = newest.entry(a.key).or_insert(a);
            if known.time < a.time {
                *known = a;
            }
        }
        let spent = shut(&notes) || notes.left.unwrap_or(0.0) < 1.0;
        let next = all.iter().map(|c| wait(air.cells.get(c))).min();
        let mut next = next.unwrap_or(QUIET).max(5);
        if shut(&notes) {
            next = next.max(notes.closed - now);
        } else if spent {
            next = next.max((86400.0 / purse.daily) as i64);
        }
        let unknown = all
            .iter()
            .filter(|c| !air.cells.get(c).is_some_and(|c| c.came));
        Ok(Sight {
            unknown: unknown.count(),
            cells: all.len(),
            aircraft: newest.into_values().cloned().collect(),
            next: next.min(QUIET),
            spent,
        })
    }

    fn look(&self, e: &Entry, at: [f64; 2], now: i64) -> Result<Vec<Aircraft>, Asking> {
        let url = e.definition.request.iter().flat_map(|r| &r.urls).next();
        let url = url.ok_or(Asking::Own(Error::NotFound))?;
        let url = url
            .replace("{lat}", &format!("{:.4}", at[1]))
            .replace("{lon}", &format!("{:.4}", at[0]));
        let bytes = self.ask(e, url)?;
        read_aircraft(&bytes, now).ok_or(Asking::Net(crate::net::NetError::Damaged))
    }
}

fn save(dir: &Path, notes: &Notes) -> Result<()> {
    let text = serde_json::to_vec(notes).map_err(anyhow::Error::from)?;
    write(&dir.join(NOTES), &text)
}

const FOOT: f64 = 0.3048;
const KNOT: f64 = 0.514_444;

fn read_aircraft(bytes: &[u8], now: i64) -> Option<Vec<Aircraft>> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let list = v.get("ac")?.as_array()?;
    // Its clock, unless it is nonsense.
    let clock = v.get("now").and_then(Value::as_f64).map(|t| t / 1000.0);
    let clock = clock.filter(|t| (t - now as f64).abs() < 120.0);
    let clock = clock.unwrap_or(now as f64);
    let one = |a: &Value| {
        let number = |k: &str| a.get(k)?.as_f64().filter(|v| v.is_finite());
        let text = |k: &str| {
            let t = a.get(k)?.as_str()?.trim();
            let good = !t.is_empty() && t.len() <= 80 && !t.chars().any(char::is_control);
            good.then(|| t.to_owned())
        };
        let id = text("hex")?;
        // `~`: not an address of ICAO but one the ground has given.
        let other = id.starts_with('~');
        let key = u32::from_str_radix(id.trim_start_matches('~'), 16).ok()?;
        let key = key & 0xff_ffff | u32::from(other) << 24;
        let (lon, lat) = (number("lon")?, number("lat")?);
        if lon.abs() > 180.0 || lat.abs() > 90.0 {
            return None;
        }
        let ground = a.get("alt_baro").and_then(Value::as_str) == Some("ground");
        let altitude = number("alt_geom").or_else(|| number("alt_baro"));
        Some(Aircraft {
            key,
            time: clock - number("seen_pos").unwrap_or(0.0).max(0.0),
            lon,
            lat,
            altitude: altitude.filter(|_| !ground).map(|f| (f * FOOT).round()),
            ground,
            speed: number("gs").map(|v| (v * KNOT * 10.0).round() / 10.0),
            course: number("track").or_else(|| number("true_heading")),
            climb: number("baro_rate")
                .or_else(|| number("geom_rate"))
                .map(|v| (v * FOOT / 60.0 * 10.0).round() / 10.0),
            flight: text("flight"),
            registration: text("r"),
            model: text("t"),
            description: text("desc"),
            operator: text("ownOp"),
            category: text("category"),
            squawk: text("squawk"),
            outside: number("oat"),
            // The first bit of the flags of its database.
            military: a.get("dbFlags").and_then(Value::as_u64).unwrap_or(0) & 1 == 1,
            id,
        })
    };
    Some(list.iter().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_is_in_the_circle_of_its_cell() {
        for lat in (-898..=898).step_by(7).map(|v| f64::from(v) / 10.0) {
            for lon in (-1800..1800).step_by(31).map(|v| f64::from(v) / 10.0) {
                let near = cells([lon, lat], 1.0);
                let d = metres([lon, lat], middle(near[0]));
                assert!(d < REACH, "{lon} {lat}: {d}");
            }
        }
        let world: i32 = (0..32).map(columns).sum();
        assert!((1000..1800).contains(&world), "{world}");
    }
}
