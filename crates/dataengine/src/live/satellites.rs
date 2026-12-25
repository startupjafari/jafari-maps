//! Orbits of all satellites at work, and what the catalogue tells of each.

use super::{Asked, Asking, Facts, read, write};
use crate::definition::Live;
use crate::engine::{Core, Entry};
use crate::store::lock;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const ORBITS: &str = "satellites.csv";
const CATALOGUE: &str = "satcat.csv";
const NOTES: &str = "satellites.json";
/// The catalogue changes seldom.
const CATALOGUE_EVERY: i64 = 86400;
/// Less is not the list but a message or a part of it.
const LEAST: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// A station with people.
    Station,
    /// Of Kazakhstan, whatever it does.
    Kazakhstan,
    Navigation,
    Weather,
    Internet,
    Other,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Satellite {
    /// Number in the catalogue.
    pub id: u32,
    pub name: String,
    pub kind: Kind,
    /// Seconds since 1970 of the elements.
    pub epoch: f64,
    /// Revolutions a day.
    pub motion: f64,
    pub eccentricity: f64,
    /// Degrees.
    pub inclination: f64,
    pub node: f64,
    pub perigee: f64,
    pub anomaly: f64,
    /// B*.
    pub drag: f64,
    #[serde(skip)]
    pub designator: String,
}

#[derive(Debug)]
pub struct Satellites {
    /// When the elements came.
    pub fetched: i64,
    pub all: Vec<Satellite>,
    catalogue: HashMap<u32, Record>,
}

/// Codes are those of the catalogue.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Record {
    /// `PAY`, `R/B`, `DEB`, `UNK`.
    pub object: Option<String>,
    pub status: Option<String>,
    pub owner: Option<String>,
    /// A day, 1998-11-20.
    pub launched: Option<String>,
    pub site: Option<String>,
    /// Kilometres above the ground.
    pub apogee: Option<f64>,
    pub perigee_height: Option<f64>,
    /// Radar cross-section, m².
    pub radar: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SatelliteCard {
    #[serde(flatten)]
    pub satellite: Satellite,
    pub designator: String,
    /// Minutes of a revolution.
    pub period: f64,
    #[serde(flatten)]
    pub record: Record,
}

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
#[serde(default)]
struct Notes {
    orbits: Asked,
    catalogue: Asked,
}

#[derive(Default)]
pub struct Shelf {
    notes: Option<Notes>,
    now: Option<Arc<Satellites>>,
}

impl Shelf {
    fn notes(&mut self, dir: &Path) -> &mut Notes {
        self.notes.get_or_insert_with(|| read(&dir.join(NOTES)))
    }

    pub fn facts(&mut self, dir: Option<PathBuf>) -> Facts {
        let Some(dir) = dir else {
            return Facts::default();
        };
        let n = self.notes(&dir).orbits;
        Facts {
            fetched: n.came.or_else(|| age_of(&dir.join(ORBITS))),
            failed: n.failed,
        }
    }
}

/// A file somebody has put there by hand has no note.
fn age_of(file: &Path) -> Option<i64> {
    let t = std::fs::metadata(file).ok()?.modified().ok()?;
    let t = t.duration_since(std::time::UNIX_EPOCH).ok()?;
    i64::try_from(t.as_secs()).ok()
}

impl Core {
    /// The list as it is, renewed if it is time to. Whoever comes meanwhile
    /// waits for the same request.
    pub fn satellites(&self, id: &str) -> Result<Arc<Satellites>> {
        let e = self.live_entry(id, Live::Satellites)?;
        let dir = self.sky_dir()?;
        let mut shelf = lock(&self.sky.satellites);
        let shut = self.shut(&e);
        if shut == Some("disabled") {
            return Err(Error::Blocked("disabled"));
        }
        if shut.is_none() {
            self.renew(&e, &dir, &mut shelf)?;
        }
        if let Some(s) = &shelf.now {
            return Ok(s.clone());
        }
        let Ok(orbits) = std::fs::read(dir.join(ORBITS)) else {
            // Without the Internet it may still be brought as a file.
            return Err(shut.map_or(Error::Net(crate::net::NetError::Connect), Error::Blocked));
        };
        let catalogue = std::fs::read(dir.join(CATALOGUE)).unwrap_or_default();
        let catalogue = records(&catalogue);
        let all = orbits_of(&orbits, &catalogue);
        if all.is_empty() {
            return Err(Error::Invalid("not a list of orbits".into()));
        }
        let fetched = shelf.facts(Some(dir)).fetched.unwrap_or(0);
        let s = Arc::new(Satellites {
            fetched,
            all,
            catalogue,
        });
        shelf.now = Some(s.clone());
        Ok(s)
    }

    fn renew(&self, e: &Entry, dir: &Path, shelf: &mut Shelf) -> Result<()> {
        let now = self.now();
        let every = i64::try_from(e.every()).unwrap_or(i64::MAX);
        let urls = e.definition.request.iter().flat_map(|r| &r.urls);
        let files = [(ORBITS, every, true), (CATALOGUE, CATALOGUE_EVERY, false)];
        for (url, (file, every, orbits)) in urls.zip(files) {
            let notes = shelf.notes(dir);
            let a = if orbits {
                &mut notes.orbits
            } else {
                &mut notes.catalogue
            };
            // A clock that was set back does not close it for long.
            let shut = now < a.closed && a.closed - now <= 86400;
            let fresh = a.came.is_some_and(|t| (0..every).contains(&(now - t)));
            if shut || fresh && dir.join(file).exists() {
                continue;
            }
            match self.ask(e, url.clone()) {
                Ok(bytes) => {
                    let good = if orbits {
                        orbits_of(&bytes, &HashMap::new()).len() >= LEAST
                    } else {
                        records(&bytes).len() >= LEAST
                    };
                    if good {
                        write(&dir.join(file), &bytes)?;
                        *a = Asked {
                            closed: now + e.at_least() as i64,
                            came: Some(now),
                            failed: false,
                        };
                        shelf.now = None;
                    } else {
                        tracing::error!(source = e.definition.id, "an answer without satellites");
                        a.failed = true;
                        a.closed = now + 86400;
                    }
                }
                Err(Asking::Own(e)) => return Err(e),
                Err(Asking::Net(why)) => {
                    a.refuse(now, &why);
                    tracing::warn!(
                        source = e.definition.id,
                        pause = a.closed - now,
                        "no satellites: {why}"
                    );
                }
            }
            let text = serde_json::to_vec(shelf.notes(dir)).map_err(anyhow::Error::from)?;
            write(&dir.join(NOTES), &text)?;
        }
        Ok(())
    }

    pub fn satellite(&self, id: &str, number: u32) -> Result<SatelliteCard> {
        let list = self.satellites(id)?;
        let s = list.all.iter().find(|s| s.id == number);
        let s = s.ok_or(Error::NotFound)?.clone();
        Ok(SatelliteCard {
            designator: s.designator.clone(),
            period: 1440.0 / s.motion,
            record: list.catalogue.get(&number).cloned().unwrap_or_default(),
            satellite: s,
        })
    }
}

/// Every row by the names of the columns.
fn rows(bytes: &[u8]) -> Vec<HashMap<String, String>> {
    let mut r = csv::ReaderBuilder::new().flexible(true).from_reader(bytes);
    r.deserialize().filter_map(Result::ok).collect()
}

fn records(bytes: &[u8]) -> HashMap<u32, Record> {
    let of = |r: HashMap<String, String>| {
        let text = |k: &str| {
            let v = r.get(k)?.trim();
            (!v.is_empty() && v.len() <= 40).then(|| v.to_owned())
        };
        let number = |k: &str| text(k)?.parse::<f64>().ok().filter(|v| v.is_finite());
        let id = text("NORAD_CAT_ID")?.parse().ok()?;
        Some((
            id,
            Record {
                object: text("OBJECT_TYPE"),
                status: text("OPS_STATUS_CODE"),
                owner: text("OWNER"),
                launched: text("LAUNCH_DATE"),
                site: text("LAUNCH_SITE"),
                apogee: number("APOGEE"),
                perigee_height: number("PERIGEE"),
                radar: number("RCS"),
            },
        ))
    };
    rows(bytes).into_iter().filter_map(of).collect()
}

fn orbits_of(bytes: &[u8], catalogue: &HashMap<u32, Record>) -> Vec<Satellite> {
    let of = |r: HashMap<String, String>| {
        let number = |k: &str| {
            r.get(k)?
                .trim()
                .parse::<f64>()
                .ok()
                .filter(|v| v.is_finite())
        };
        let id = r.get("NORAD_CAT_ID")?.trim().parse().ok()?;
        let name = r.get("OBJECT_NAME")?.trim();
        let epoch = r.get("EPOCH")?.trim().trim_end_matches('Z');
        let epoch: jiff::Timestamp = format!("{epoch}Z").parse().ok()?;
        let owner = catalogue.get(&id).and_then(|c| c.owner.as_deref());
        let motion = number("MEAN_MOTION").filter(|m| (0.01..20.0).contains(m))?;
        Some(Satellite {
            id,
            kind: kind(name, owner),
            name: name.chars().take(60).collect(),
            epoch: (epoch.as_microsecond() as f64) / 1e6,
            motion,
            eccentricity: number("ECCENTRICITY").filter(|e| (0.0..1.0).contains(e))?,
            inclination: number("INCLINATION")?,
            node: number("RA_OF_ASC_NODE")?,
            perigee: number("ARG_OF_PERICENTER")?,
            anomaly: number("MEAN_ANOMALY")?,
            drag: number("BSTAR").unwrap_or(0.0),
            designator: r
                .get("OBJECT_ID")
                .map(|v| v.trim().chars().take(20).collect())
                .unwrap_or_default(),
        })
    };
    rows(bytes).into_iter().filter_map(of).collect()
}

/// By the names, which is all there is: whoever has another name is `Other`.
fn kind(name: &str, owner: Option<&str>) -> Kind {
    let begins = |all: &[&str]| all.iter().any(|p| name.starts_with(p));
    if begins(&["ISS (", "CSS ("]) {
        return Kind::Station;
    }
    if owner == Some("KAZ") {
        return Kind::Kazakhstan;
    }
    // GLONASS has the names of all Russian satellites and its own numbers in
    // brackets: COSMOS 2527 (757).
    let glonass = begins(&["COSMOS"])
        && name.split_once('(').is_some_and(|(_, n)| {
            let n = n.trim_end_matches(')').trim_end_matches('K');
            n.len() == 3 && n.starts_with(['7', '8']) && n.bytes().all(|b| b.is_ascii_digit())
        });
    if glonass || begins(&["NAVSTAR", "GPS ", "GSAT0", "BEIDOU", "QZS", "IRNSS", "NVS-"]) {
        return Kind::Navigation;
    }
    if begins(&[
        "STARLINK",
        "ONEWEB",
        "KUIPER",
        "HULIANWANG",
        "QIANFAN",
        "RASSVET",
    ]) {
        return Kind::Internet;
    }
    if begins(&[
        "NOAA",
        "METEOR-M",
        "METOP",
        "GOES",
        "FENGYUN",
        "HIMAWARI",
        "METEOSAT",
        "ELEKTRO",
        "DMSP",
        "INSAT-3D",
        "GEO-KOMPSAT-2A",
        "SUOMI",
        "ARKTIKA",
        "MTG-",
    ]) {
        return Kind::Weather;
    }
    Kind::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        for (name, owner, want) in [
            ("ISS (ZARYA)", None, Kind::Station),
            ("CSS (TIANHE)", Some("PRC"), Kind::Station),
            ("KAZSAT-3", Some("KAZ"), Kind::Kazakhstan),
            ("COSMOS 2527 (757)", None, Kind::Navigation),
            ("COSMOS 2551", None, Kind::Other),
            ("GSAT0211 (GALILEO 14)", None, Kind::Navigation),
            ("GSAT-30", None, Kind::Other),
            ("STARLINK-1008", None, Kind::Internet),
            ("METEOR-M2 3", None, Kind::Weather),
        ] {
            assert_eq!(kind(name, owner), want, "{name}");
        }
    }
}
