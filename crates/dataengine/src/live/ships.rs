//! Ships as receivers on the coasts hear them. A source gives everything it
//! has in one answer, so it is kept whole and whoever looks takes a part.

use super::aircraft::{KNOT, metres};
use super::{Asked, Asking, Facts, read, write};
use crate::definition::Live;
use crate::engine::{Core, Entry};
use crate::net::NetError;
use crate::store::lock;
use crate::{Error, Result, time};
use serde::Serialize;
use serde_json::Value;
use serde_json::value::RawValue;
use std::collections::HashMap;
use std::collections::hash_map::Entry as Slot;
use std::io::Read as _;

/// A ship at anchor speaks every three minutes: one that was not heard for so
/// long is not there, or nobody is near it any more.
const FORGET: f64 = 1800.0;
/// Clocks of others.
const AHEAD: f64 = 600.0;
const KEPT: usize = 150_000;
/// Ships in one answer; of more, one in every square of the map.
const MOST: usize = 5000;
/// Names and destinations change seldom.
const DETAILS_EVERY: i64 = 1800;
/// "One request per minute", and the clock of the source is not ours.
const LEAST: i64 = 65;
/// Somebody else is asking now.
const SOON: i64 = 4;
const UNPACKED: u64 = 150_000_000;

/// In units of the SI; what was not heard is absent.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Ship {
    /// Its number, the first three digits of which are the flag.
    pub mmsi: u32,
    /// When the place was heard, seconds since 1970.
    pub time: f64,
    pub lon: f64,
    pub lat: f64,
    pub speed: Option<f64>,
    pub course: Option<f64>,
    /// Where the bow is.
    pub heading: Option<f64>,
    /// Codes of ITU-R M.1371: 0..=15 and 1..=99.
    pub status: Option<u8>,
    #[serde(flatten)]
    pub details: Details,
}

/// What the crew has typed in.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Details {
    pub kind: Option<u8>,
    pub name: Option<String>,
    pub callsign: Option<String>,
    pub imo: Option<u32>,
    pub length: Option<f64>,
    pub width: Option<f64>,
    pub draught: Option<f64>,
    pub destination: Option<String>,
    /// `10-27 09:00`, UTC: the year is not sent.
    pub eta: Option<String>,
}

/// Why a source gives nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Missing {
    NeedsKey,
    /// The source does not know the key or does not want it any more.
    KeyRefused,
    Disabled,
    AirGapped,
    /// It does not answer.
    Silent,
    /// Any other reason of [`Error::Blocked`].
    Blocked,
}

#[derive(Clone, Debug, Default)]
pub struct Sea {
    pub ships: Vec<Ship>,
    /// So many are in the area; `ships` has a part of them when these are many.
    pub total: usize,
    /// Seconds until asking again may bring something new.
    pub next: i64,
    /// Nobody has answered yet.
    pub waiting: bool,
    pub missing: Vec<(String, Missing)>,
}

#[derive(Default)]
struct Harbor {
    notes: Option<Asked>,
    /// The sealed key the refusal was for.
    refused: Option<Vec<u8>>,
    ships: HashMap<u32, Ship>,
    details: HashMap<u32, Details>,
    detailed: i64,
}

#[derive(Default)]
pub struct Harbors(HashMap<String, Harbor>);

impl Harbors {
    pub fn facts(&self, id: &str) -> Facts {
        let notes = self.0.get(id).and_then(|h| h.notes).unwrap_or_default();
        Facts {
            fetched: notes.came,
            failed: notes.failed,
        }
    }
}

/// What a source has said.
struct Heard {
    ships: Vec<Ship>,
    details: Option<HashMap<u32, Details>>,
}

enum Trouble {
    /// A message of the source: wait so long.
    Pause(i64),
    Key,
    Asking(Asking),
}

impl From<Asking> for Trouble {
    fn from(a: Asking) -> Self {
        Self::Asking(a)
    }
}

const DAMAGED: Trouble = Trouble::Asking(Asking::Net(NetError::Damaged));

impl Core {
    pub fn ships(&self, ids: &[&str], around: Option<([f64; 2], f64)>) -> Result<Sea> {
        let mut sea = Sea {
            next: i64::MAX,
            ..Sea::default()
        };
        let mut all: HashMap<u32, Ship> = HashMap::new();
        let mut why = None;
        let mut open = 0;
        for id in ids {
            let e = self.live_entry(id, Live::Ships)?;
            if let Some(reason) = self.shut(&e) {
                let missing = match reason {
                    "needs_key" => Missing::NeedsKey,
                    "disabled" => Missing::Disabled,
                    "air_gapped" => Missing::AirGapped,
                    _ => Missing::Blocked,
                };
                sea.missing.push(((*id).into(), missing));
                // The first one is the one people want.
                why = why.or(Some(reason));
                continue;
            }
            open += 1;
            self.renew_ships(&e)?;
            let now = self.now();
            let mut harbors = lock(&self.sky.ships);
            let h = harbors.0.entry((*id).into()).or_default();
            h.forget(now);
            let notes = h.notes.unwrap_or_default();
            let missing = match (&h.refused, notes.failed) {
                (Some(_), _) => Some(Missing::KeyRefused),
                (_, true) => Some(Missing::Silent),
                _ => None,
            };
            sea.missing.extend(missing.map(|m| ((*id).into(), m)));
            sea.waiting |= notes.came.is_none() && missing.is_none();
            sea.next = sea.next.min(notes.closed - now + 1);
            for s in h.ships.values() {
                let near = around.is_none_or(|(at, reach)| metres(at, [s.lon, s.lat]) <= reach);
                if !near {
                    continue;
                }
                match all.entry(s.mmsi) {
                    Slot::Vacant(v) => {
                        v.insert(s.clone());
                    }
                    Slot::Occupied(mut o) if o.get().time < s.time => {
                        let old = o.insert(s.clone());
                        // Whoever hears it later may not have heard its name.
                        if o.get().details == Details::default() {
                            o.get_mut().details = old.details;
                        }
                    }
                    Slot::Occupied(_) => {}
                }
            }
        }
        if let (0, Some(why)) = (open, why) {
            return Err(Error::Blocked(why));
        }
        sea.total = all.len();
        sea.ships = thinned(all.into_values().collect());
        sea.next = sea.next.clamp(SOON, DETAILS_EVERY);
        Ok(sea)
    }

    /// Asks the source if it is time. Nobody waits for the question of
    /// somebody else.
    fn renew_ships(&self, e: &Entry) -> Result<()> {
        let id = &e.definition.id;
        let file = self.sky_dir()?.join(format!("{id}.json"));
        let now = self.now();
        let details = {
            let mut harbors = lock(&self.sky.ships);
            let h = harbors.0.entry(id.clone()).or_default();
            let mut notes = *h.notes.get_or_insert_with(|| Asked {
                // The answer itself was not kept.
                came: None,
                ..read(&file)
            });
            // With another key it is another question.
            if h.refused.is_some() && h.refused != e.row.key {
                h.refused = None;
                notes.closed = notes.closed.min(now + LEAST - 1);
                h.notes = Some(notes);
            }
            // A clock that was set back does not close it for long.
            if now < notes.closed && notes.closed - now <= 86400 {
                return Ok(());
            }
            notes.closed = now + (e.every() as i64).max(LEAST);
            write_notes(&file, &notes)?;
            h.notes = Some(notes);
            now - h.detailed >= DETAILS_EVERY
        };
        let heard = match &**id {
            "aishub-ships" => self.ask_aishub(e),
            _ => self.ask_fintraffic(e, details),
        };
        let mut harbors = lock(&self.sky.ships);
        let h = harbors.0.entry(id.clone()).or_default();
        let mut notes = h.notes.unwrap_or_default();
        match heard {
            Ok(heard) => {
                (notes.came, notes.failed) = (Some(now), false);
                h.take(heard, now);
            }
            Err(Trouble::Asking(Asking::Own(e))) => return Err(e),
            Err(Trouble::Asking(Asking::Net(e))) => {
                notes.refuse(now, &e);
                notes.closed = notes.closed.max(now + LEAST);
                tracing::warn!(source = %id, pause = notes.closed - now, "no ships: {e}");
            }
            Err(Trouble::Pause(pause)) => {
                (notes.failed, notes.closed) = (true, now + pause);
                tracing::warn!(source = %id, pause, "no ships: the source has refused");
            }
            Err(Trouble::Key) => {
                (notes.failed, notes.closed) = (true, now + 6 * 3600);
                h.refused = e.row.key.clone();
                tracing::warn!(source = %id, "no ships: the source does not accept the key");
            }
        }
        h.notes = Some(notes);
        drop(harbors);
        write_notes(&file, &notes)
    }

    fn ask_aishub(&self, e: &Entry) -> Result<Heard, Trouble> {
        let bytes = self.ask(e, address(e, 0)?)?;
        // Packed as a file, which is not the packing of HTTP.
        let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut out = Vec::new();
            let mut packed = flate2::read::GzDecoder::new(&bytes[..]).take(UNPACKED);
            packed.read_to_end(&mut out).map_err(|_| DAMAGED)?;
            out
        } else {
            bytes
        };
        read_aishub(&bytes)
    }

    fn ask_fintraffic(&self, e: &Entry, details: bool) -> Result<Heard, Trouble> {
        let ships = read_places(&self.ask(e, address(e, 0)?)?).ok_or(DAMAGED)?;
        let details = if details {
            // The ships are there without it as well.
            let list = self.ask(e, address(e, 1)?).ok();
            list.and_then(|b| read_details(&b))
        } else {
            None
        };
        Ok(Heard { ships, details })
    }
}

fn address(e: &Entry, n: usize) -> Result<String, Trouble> {
    let url = e.definition.request.as_ref().and_then(|r| r.urls.get(n));
    url.cloned()
        .ok_or(Trouble::Asking(Asking::Own(Error::NotFound)))
}

fn write_notes(file: &std::path::Path, notes: &Asked) -> Result<()> {
    write(
        file,
        &serde_json::to_vec(notes).map_err(anyhow::Error::from)?,
    )
}

impl Harbor {
    fn take(&mut self, heard: Heard, now: i64) {
        if let Some(d) = heard.details {
            (self.details, self.detailed) = (d, now);
        }
        for mut s in heard.ships {
            if !fits(&s, now) || self.ships.len() >= KEPT {
                continue;
            }
            if let Some(d) = self.details.get(&s.mmsi) {
                s.details = d.clone();
            }
            // The newest place, whatever the order of the answers.
            if self.ships.get(&s.mmsi).is_none_or(|o| o.time <= s.time) {
                self.ships.insert(s.mmsi, s);
            }
        }
    }

    fn forget(&mut self, now: i64) {
        self.ships.retain(|_, s| now as f64 - s.time <= FORGET);
    }
}

/// Base stations, buoys, aircraft of rescuers and beacons have numbers of
/// other kinds: 2..=7 are ships and 98 their boats.
fn fits(s: &Ship, now: i64) -> bool {
    let ship = (200_000_000..800_000_000).contains(&s.mmsi);
    let boat = (980_000_000..990_000_000).contains(&s.mmsi);
    let age = now as f64 - s.time;
    (ship || boat)
        && (-AHEAD..=FORGET).contains(&age)
        && s.lon.abs() <= 180.0
        && s.lat.abs() <= 90.0
        // What a receiver without satellites says.
        && (s.lon, s.lat) != (0.0, 0.0)
}

/// One of every square, a moving one if there is any, so that lonely ships of
/// the oceans stay on the map. The same ones every time.
fn thinned(all: Vec<Ship>) -> Vec<Ship> {
    if all.len() <= MOST {
        return all;
    }
    let mut size = 0.01;
    loop {
        let mut squares: HashMap<(i32, i32), (bool, u32, usize)> = HashMap::new();
        for (i, s) in all.iter().enumerate() {
            let square = [s.lon, s.lat].map(|v| (v / size).floor() as i32);
            let moves = s.speed.is_some_and(|v| v > 0.5);
            let rank = (moves, s.mmsi.wrapping_mul(2_654_435_761), i);
            let best = squares.entry((square[0], square[1])).or_insert(rank);
            *best = rank.max(*best);
            if squares.len() > MOST {
                break;
            }
        }
        if squares.len() <= MOST {
            let mut kept: Vec<usize> = squares.into_values().map(|r| r.2).collect();
            kept.sort_unstable();
            let mut kept = kept.into_iter().peekable();
            let chosen = |(i, s)| kept.next_if_eq(&i).map(|_| s);
            return all.into_iter().enumerate().filter_map(chosen).collect();
        }
        size *= 1.3;
    }
}

fn number(v: &Value, k: &str) -> Option<f64> {
    let v = v.get(k)?;
    let v = v.as_f64().or_else(|| v.as_str()?.trim().parse().ok())?;
    v.is_finite().then_some(v)
}

/// `@` fills what is empty in the letters of AIS.
fn text(v: &Value, k: &str) -> Option<String> {
    let t = v.get(k)?.as_str()?;
    let t = t.split('@').next().unwrap_or_default().trim();
    let good = !t.is_empty() && t.len() <= 80 && !t.chars().any(char::is_control);
    good.then(|| t.to_owned())
}

fn mmsi(v: &Value, k: &str) -> Option<u32> {
    number(v, k)
        .filter(|n| (1.0..1e9).contains(n))
        .map(|n| n as u32)
}

fn tenth(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

/// Values that mean "not known" are the same for every source.
fn moving(s: &mut Ship, knots: Option<f64>, course: Option<f64>, heading: Option<f64>) {
    s.speed = knots
        .filter(|v| (0.0..102.25).contains(v))
        .map(|v| tenth(v * KNOT));
    s.course = course.filter(|v| (0.0..360.0).contains(v));
    s.heading = heading.filter(|v| (0.0..360.0).contains(v));
}

/// From the antenna to the bow, the stern, the left and the right side.
fn size(v: &Value, names: [&str; 4], d: &mut Details) {
    let [a, b, c, e] = names.map(|k| number(v, k).unwrap_or(0.0));
    d.length = Some(a + b).filter(|v| *v > 0.0 && a >= 0.0 && b >= 0.0);
    d.width = Some(c + e).filter(|v| *v > 0.0 && c >= 0.0 && e >= 0.0);
}

fn code(v: Option<f64>, all: std::ops::RangeInclusive<u8>) -> Option<u8> {
    let v = v.filter(|v| (0.0..256.0).contains(v))? as u8;
    all.contains(&v).then_some(v)
}

fn arrival(month: u32, day: u32, hour: u32, minute: u32) -> Option<String> {
    let known = (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60;
    known.then(|| format!("{month:02}-{day:02} {hour:02}:{minute:02}"))
}

/// <https://www.aishub.net/api>, `format=1&output=json`: a header and a list.
fn read_aishub(bytes: &[u8]) -> Result<Heard, Trouble> {
    let parts: Vec<&RawValue> = serde_json::from_slice(bytes).map_err(|_| DAMAGED)?;
    let head = parts.first().ok_or(DAMAGED)?;
    let head: Value = serde_json::from_str(head.get()).map_err(|_| DAMAGED)?;
    if head.get("ERROR").and_then(Value::as_bool) != Some(false) {
        let said = head.get("ERROR_MESSAGE").and_then(Value::as_str);
        return Err(match said {
            Some(s) if s.contains("Too frequent") => Trouble::Pause(2 * LEAST),
            Some(s) if s.contains("Invalid username") || s.contains("account") => Trouble::Key,
            _ => Trouble::Pause(1800),
        });
    }
    let list: Vec<&RawValue> = match parts.get(1) {
        Some(l) => serde_json::from_str(l.get()).map_err(|_| DAMAGED)?,
        None => Vec::new(),
    };
    let one = |raw: &&RawValue| {
        let v: Value = serde_json::from_str(raw.get()).ok()?;
        let at = v.get("TIME")?.as_str()?.trim().trim_end_matches("GMT");
        let mut s = Ship {
            mmsi: mmsi(&v, "MMSI")?,
            time: time::iso(at.trim())? as f64,
            lon: number(&v, "LONGITUDE")?,
            lat: number(&v, "LATITUDE")?,
            status: code(number(&v, "NAVSTAT"), 0..=14),
            ..Ship::default()
        };
        moving(
            &mut s,
            number(&v, "SOG"),
            number(&v, "COG"),
            number(&v, "HEADING"),
        );
        let d = &mut s.details;
        d.kind = code(number(&v, "TYPE"), 1..=99);
        d.name = text(&v, "NAME");
        d.callsign = text(&v, "CALLSIGN");
        d.imo = mmsi(&v, "IMO");
        size(&v, ["A", "B", "C", "D"], d);
        d.draught = number(&v, "DRAUGHT").filter(|v| *v > 0.0);
        d.destination = text(&v, "DEST");
        d.eta = text(&v, "ETA").and_then(|t| {
            let mut n = t.split(['-', ' ', ':']).map(|p| p.parse().ok());
            arrival(n.next()??, n.next()??, n.next()??, n.next()??)
        });
        Some(s)
    };
    Ok(Heard {
        ships: list.iter().filter_map(one).collect(),
        details: None,
    })
}

/// <https://www.digitraffic.fi/en/marine-traffic/>, `/api/ais/v1/locations`.
fn read_places(bytes: &[u8]) -> Option<Vec<Ship>> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let one = |f: &Value| {
        let p = f.get("properties")?;
        let at = f.get("geometry")?.get("coordinates")?.as_array()?;
        let mut s = Ship {
            mmsi: mmsi(p, "mmsi")?,
            time: number(p, "timestampExternal")? / 1000.0,
            lon: at.first()?.as_f64()?,
            lat: at.get(1)?.as_f64()?,
            status: code(number(p, "navStat"), 0..=14),
            ..Ship::default()
        };
        moving(
            &mut s,
            number(p, "sog"),
            number(p, "cog"),
            number(p, "heading"),
        );
        Some(s)
    };
    Some(
        v.get("features")?
            .as_array()?
            .iter()
            .filter_map(one)
            .collect(),
    )
}

/// The same, `/api/ais/v1/vessels`.
fn read_details(bytes: &[u8]) -> Option<HashMap<u32, Details>> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let one = |v: &Value| {
        let mut d = Details {
            kind: code(number(v, "shipType"), 1..=99),
            name: text(v, "name"),
            callsign: text(v, "callSign"),
            imo: mmsi(v, "imo"),
            draught: number(v, "draught").filter(|v| *v > 0.0).map(|v| v / 10.0),
            destination: text(v, "destination"),
            // Bits: month, day, hour, minute.
            eta: number(v, "eta").and_then(|n| {
                let n = n as u32;
                arrival(n >> 16 & 15, n >> 11 & 31, n >> 6 & 31, n & 63)
            }),
            ..Details::default()
        };
        let sides = ["A", "B", "C", "D"].map(|s| format!("referencePoint{s}"));
        size(v, [&sides[0], &sides[1], &sides[2], &sides[3]], &mut d);
        Some((mmsi(v, "mmsi")?, d))
    };
    Some(v.as_array()?.iter().filter_map(one).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn of_many_every_part_of_the_sea_keeps_one() {
        let ship = |i: u32, lon: f64, lat: f64| Ship {
            mmsi: 200_000_000 + i,
            lon,
            lat,
            speed: Some(f64::from(i % 2)),
            ..Ship::default()
        };
        // A crowded port and one far away in the ocean.
        let mut all: Vec<Ship> = (0..20_000)
            .map(|i| {
                ship(
                    i,
                    4.0 + f64::from(i % 200) * 0.01,
                    51.0 + f64::from(i / 200) * 0.01,
                )
            })
            .collect();
        all.push(ship(30_000, -150.0, -40.0));
        let some = thinned(all.clone());
        assert!((1500..=MOST).contains(&some.len()), "{}", some.len());
        assert!(some.iter().any(|s| s.lon == -150.0));
        assert!(some.iter().filter(|s| s.speed == Some(1.0)).count() > some.len() * 9 / 10);
        all.reverse();
        let again = thinned(all);
        assert!(again.iter().all(|s| some.contains(s)) && again.len() == some.len());
    }
}
