//! Aircraft around a place. The world is divided into cells that fit into the
//! circle of one request; everybody who looks at a cell gets the same answer.
//! For the whole world that would be a thousand requests: it is asked by the
//! most common models instead, each of which comes from everywhere at once.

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
/// A model of the whole world; until the next answer its aircraft go straight
/// on, and seen from so far away that is near enough.
const EVERY_MODEL: i64 = 900;
const LONGEST_WORLD: i64 = 1200;
/// adsb.lol allows ten in a row and then wants them slower: whoever looks asks
/// again after seconds.
const MODELS_AT_ONCE: usize = 1;
/// Too fast is not too much: such a short pause is made, seconds.
const BREATH: i64 = 30;
/// The most common in the air first: they fill the map soonest.
const MODELS: [&str; 28] = [
    "B738", "A320", "A321", "A20N", "A21N", "B38M", "A319", "E75L", "B77W", "B789", "A359", "A333",
    "B739", "B39M", "CRJ9", "E190", "BCS3", "B737", "A332", "B788", "B763", "AT76", "B772", "B752",
    "E195", "B77L", "DH8D", "B744",
];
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
    full: 240.0,
    daily: 250.0,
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
    /// Parts nobody has been asked about yet.
    pub unknown: usize,
    /// All parts: cells of the area, or models for the whole world.
    pub cells: usize,
    /// Seconds until another request may bring something new.
    pub next: i64,
    /// The requests of the day are used up, or the source has asked for a pause.
    pub spent: bool,
}

/// What one request asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Part {
    Cell(i32, i32),
    Model(&'static str),
}

#[derive(Default)]
struct Answered {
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
    parts: HashMap<Part, Answered>,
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

pub(super) fn metres(a: [f64; 2], b: [f64; 2]) -> f64 {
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

fn cell_of([lon, lat]: [f64; 2]) -> Part {
    let row = (((lat + 90.0) / TALL) as i32).clamp(0, (180.0 / TALL) as i32 - 1);
    let n = columns(row);
    let column = ((lon + 180.0) / 360.0 * f64::from(n)) as i32;
    Part::Cell(row, column.clamp(0, n - 1))
}

impl Core {
    /// Aircraft within so many metres of a longitude and latitude; without
    /// them, those of the whole world.
    pub fn aircraft(&self, id: &str, around: Option<([f64; 2], f64)>) -> Result<Sight> {
        let e = self.live_entry(id, Live::Aircraft)?;
        if let Some(why) = self.shut(&e) {
            return Err(Error::Blocked(why));
        }
        let dir = self.sky_dir()?;
        let now = self.now();
        let keyed = e.row.key.is_some();
        let every = if keyed { 60 } else { e.every() as i64 }.max(60);
        let all: Vec<Part> = match around {
            Some((at, reach)) => cells(at, reach)
                .into_iter()
                .map(|(row, column)| Part::Cell(row, column))
                .collect(),
            None => MODELS.map(Part::Model).to_vec(),
        };
        let mut air = lock(&self.sky.aircraft);
        let air = &mut *air;
        if air.parts.len() > KEPT {
            air.parts.retain(|_, c| now - c.asked < QUIET);
        }
        let mut notes = *air.notes.get_or_insert_with(|| read(&dir.join(NOTES)));
        let purse = if keyed { KEYED } else { EVERYBODY };
        let passed = (now - notes.counted).max(0) as f64;
        let left = notes.left.unwrap_or(purse.full) + passed * purse.daily / 86400.0;
        (notes.left, notes.counted) = (Some(left.min(purse.full)), now);

        // How long until a cell may be asked again.
        let wait = |p: &Part, air: &Air| match (air.parts.get(p), p) {
            (None, _) => 0,
            (Some(a), _) if a.came && a.aircraft.is_empty() => a.asked + QUIET - now,
            (Some(a), Part::Cell(..)) => a.asked + every - now,
            (Some(a), Part::Model(_)) => a.asked + EVERY_MODEL.max(every) - now,
        };
        // A clock that was set back does not close it for long.
        let shut = |n: &Notes| now < n.closed && n.closed - now <= 86400;
        let mut due: Vec<Part> = all.iter().copied().filter(|p| wait(p, air) <= 0).collect();
        // Those that have waited longest; the order of equals stays.
        due.sort_by_key(|p| air.parts.get(p).map_or(0, |a| a.asked));
        let at_once = around.map_or(MODELS_AT_ONCE, |_| AT_ONCE);
        for p in due.into_iter().take(at_once) {
            if shut(&notes) || notes.left.unwrap_or(0.0) < 1.0 {
                break;
            }
            notes.left = notes.left.map(|l| l - 1.0);
            // Counted before it is sent: a crash must not forget it.
            save(&dir, &notes)?;
            match self.look(&e, p, now) {
                Ok(aircraft) => {
                    (notes.came, notes.failed) = (Some(now), false);
                    let answered = Answered {
                        asked: now,
                        came: true,
                        aircraft,
                    };
                    air.parts.insert(p, answered);
                }
                Err(Asking::Own(e)) => return Err(e),
                Err(Asking::Net(why)) => {
                    // Once; when it goes on, something else is wrong.
                    let hurried = !notes.failed
                        && matches!(&why, crate::net::NetError::RetryLater { after, .. }
                            if after.as_secs() < BREATH as u64);
                    notes.failed = true;
                    notes.closed = now
                        + if hurried {
                            BREATH
                        } else {
                            pause(&why).min(86400)
                        };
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
        for (part, answered) in &air.parts {
            let whole = matches!(part, Part::Model(_));
            let longest = if whole { LONGEST_WORLD } else { LONGEST };
            if around.is_some() && !whole && !all.contains(part) {
                continue;
            }
            for a in &answered.aircraft {
                if now as f64 - a.time > longest as f64 {
                    continue;
                }
                if let (true, Some((at, reach))) = (whole, around) {
                    // Its cell has answered since and does not know it: it has gone.
                    let since = air.parts.get(&cell_of([a.lon, a.lat]));
                    let gone = since.is_some_and(|c| c.came && c.asked as f64 > a.time);
                    if gone || metres(at, [a.lon, a.lat]) > reach {
                        continue;
                    }
                }
                let known = newest.entry(a.key).or_insert(a);
                if known.time < a.time {
                    *known = a;
                }
            }
        }
        let spent =
            (shut(&notes) && notes.closed - now > BREATH) || notes.left.unwrap_or(0.0) < 1.0;
        let unknown = all
            .iter()
            .filter(|p| !air.parts.get(p).is_some_and(|a| a.came));
        let unknown = unknown.count();
        // Ten at once are allowed, then one in about four seconds.
        let step = match around {
            Some(_) => 5,
            None if all.len() - unknown < 8 => 2,
            None => 4,
        };
        let next = all.iter().map(|p| wait(p, air)).min();
        let mut next = next.unwrap_or(QUIET).max(step);
        if shut(&notes) {
            next = next.max(notes.closed - now);
        } else if spent {
            next = next.max((86400.0 / purse.daily) as i64);
        }
        Ok(Sight {
            unknown,
            cells: all.len(),
            aircraft: newest.into_values().cloned().collect(),
            next: next.min(QUIET),
            spent,
        })
    }

    fn look(&self, e: &Entry, part: Part, now: i64) -> Result<Vec<Aircraft>, Asking> {
        let url = e.definition.request.iter().flat_map(|r| &r.urls);
        let mark = if matches!(part, Part::Model(_)) {
            "{model}"
        } else {
            "{lat}"
        };
        let url = url.clone().find(|u| u.contains(mark));
        let url = url.ok_or(Asking::Own(Error::NotFound))?;
        let url = match part {
            Part::Model(model) => url.replace("{model}", model),
            Part::Cell(row, column) => {
                let [lon, lat] = middle((row, column));
                url.replace("{lat}", &format!("{lat:.4}"))
                    .replace("{lon}", &format!("{lon:.4}"))
            }
        };
        let bytes = self.ask(e, url)?;
        read_aircraft(&bytes, now).ok_or(Asking::Net(crate::net::NetError::Damaged))
    }
}

fn save(dir: &Path, notes: &Notes) -> Result<()> {
    let text = serde_json::to_vec(notes).map_err(anyhow::Error::from)?;
    write(&dir.join(NOTES), &text)
}

const FOOT: f64 = 0.3048;
pub(super) const KNOT: f64 = 0.514_444;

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
                // One that is on a line belongs to the cells on both sides.
                let Part::Cell(row, column) = cell_of([lon, lat]) else {
                    unreachable!()
                };
                assert!(metres([lon, lat], middle((row, column))) < REACH);
            }
        }
        let world: i32 = (0..32).map(columns).sum();
        assert!((1000..1800).contains(&world), "{world}");
    }
}
