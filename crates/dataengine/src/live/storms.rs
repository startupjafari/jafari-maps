//! The magnetic field of the Earth: how restless it is now and will be for
//! three days, as the planetary index Kp of NOAA tells it.

use super::{Asked, Asking, Facts, read, write};
use crate::definition::Live;
use crate::engine::{Core, Entry};
use crate::store::lock;
use crate::{Error, Result};
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};

const INDEX: &str = "storms.json";
const NOTES: &str = "storms-notes.json";
/// Every value is of so many seconds.
const SPAN: i64 = 3 * 3600;
/// Kp 4-: "active" in the words of NOAA; below it is quiet or unsettled.
const RESTLESS: f64 = 3.66;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Field {
    Calm,
    Restless,
    Storm,
}

/// Three hours.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub from: i64,
    pub kp: f64,
    pub field: Field,
    /// 1 to 5 of the scale G of NOAA, as it says itself.
    pub storm: Option<u8>,
    /// Neither measured nor estimated from measurements.
    pub predicted: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Storms {
    pub fetched: i64,
    /// `None`: what there is does not reach the present.
    pub now: Option<Window>,
    /// What is forecast, by time.
    pub ahead: Vec<Window>,
}

#[derive(Default)]
pub struct Shelf(Option<Asked>);

impl Shelf {
    fn notes(&mut self, dir: &Path) -> &mut Asked {
        self.0.get_or_insert_with(|| read(&dir.join(NOTES)))
    }

    pub fn facts(&mut self, dir: Option<PathBuf>) -> Facts {
        let n = dir.map(|d| *self.notes(&d)).unwrap_or_default();
        Facts {
            fetched: n.came,
            failed: n.failed,
        }
    }
}

impl Core {
    pub fn storms(&self, id: &str) -> Result<Storms> {
        let e = self.live_entry(id, Live::Storms)?;
        let dir = self.sky_dir()?;
        let mut shelf = lock(&self.sky.storms);
        let shut = self.shut(&e);
        if shut == Some("disabled") {
            return Err(Error::Blocked("disabled"));
        }
        if shut.is_none() {
            self.renew_storms(&e, &dir, shelf.notes(&dir))?;
        }
        let Ok(bytes) = std::fs::read(dir.join(INDEX)) else {
            return Err(shut.map_or(Error::Net(crate::net::NetError::Connect), Error::Blocked));
        };
        let all = windows(&bytes).ok_or_else(|| Error::Invalid("not a list of Kp".into()))?;
        let now = self.now();
        let is_now = |w: &Window| (w.from..w.from + SPAN).contains(&now);
        Ok(Storms {
            fetched: shelf.notes(&dir).came.unwrap_or(0),
            now: all.iter().find(|w| is_now(w)).cloned(),
            ahead: all.into_iter().filter(|w| w.from > now).collect(),
        })
    }

    fn renew_storms(&self, e: &Entry, dir: &Path, a: &mut Asked) -> Result<()> {
        let now = self.now();
        let every = i64::try_from(e.every()).unwrap_or(i64::MAX);
        let url = e.definition.request.iter().flat_map(|r| &r.urls).next();
        let url = url.ok_or(Error::Blocked("no_request"))?;
        // A clock that was set back does not close it for long.
        let shut = now < a.closed && a.closed - now <= 86400;
        let fresh = a.came.is_some_and(|t| (0..every).contains(&(now - t)));
        if shut || fresh && dir.join(INDEX).exists() {
            return Ok(());
        }
        match self.ask(e, url.clone()) {
            Ok(bytes) if windows(&bytes).is_some() => {
                write(&dir.join(INDEX), &bytes)?;
                *a = Asked {
                    closed: now + e.at_least() as i64,
                    came: Some(now),
                    failed: false,
                };
            }
            Ok(_) => {
                tracing::error!(source = e.definition.id, "an answer without the index");
                (a.failed, a.closed) = (true, now + 3600);
            }
            Err(Asking::Own(e)) => return Err(e),
            Err(Asking::Net(why)) => {
                a.refuse(now, &why);
                let pause = a.closed - now;
                tracing::warn!(source = e.definition.id, pause, "no index: {why}");
            }
        }
        let text = serde_json::to_vec(a).map_err(anyhow::Error::from)?;
        write(&dir.join(NOTES), &text)
    }
}

/// `None`: not the list that was expected.
fn windows(bytes: &[u8]) -> Option<Vec<Window>> {
    let one = |v: &Value| {
        let kp = v["kp"].as_f64().filter(|k| (0.0..=9.0).contains(k))?;
        let storm = match &v["noaa_scale"] {
            Value::Null => None,
            s => Some(s.as_str()?.strip_prefix('G')?.parse::<u8>().ok()?),
        };
        Some(Window {
            from: crate::time::iso(v["time_tag"].as_str()?)?,
            kp,
            predicted: v["observed"] == "predicted",
            storm: storm.filter(|s| (1..=5).contains(s)),
            field: match storm {
                Some(1..=5) => Field::Storm,
                _ if kp >= RESTLESS => Field::Restless,
                _ => Field::Calm,
            },
        })
    };
    let all: Value = serde_json::from_slice(bytes).ok()?;
    let mut all = all
        .as_array()?
        .iter()
        .map(one)
        .collect::<Option<Vec<_>>>()?;
    all.sort_by_key(|w| w.from);
    (!all.is_empty()).then_some(all)
}
