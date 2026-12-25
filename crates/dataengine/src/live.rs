//! What moves, satellites, aircraft and ships, and magnetic storms. Unlike other sources these are asked
//! only while somebody has them on the map, and all who look share an answer.
//! The limits of the sources are kept over restarts.

mod aircraft;
mod passes;
mod satellites;
mod ships;
mod storms;

pub use aircraft::{Aircraft, Sight};
pub use passes::{ABOVE, Look, Pass, Passes, Stretch, Who};
pub use satellites::{Kind, Satellite, SatelliteCard, Satellites};
pub use ships::{Missing, Sea, Ship};
pub use storms::{Field, Storms, Window};

use crate::definition::Live;
use crate::engine::{Core, Entry};
use crate::net::{Get, NetError};
use crate::store::lock;
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Default)]
pub struct Sky {
    satellites: Mutex<satellites::Shelf>,
    aircraft: Mutex<aircraft::Air>,
    passes: passes::Told,
    ships: Mutex<ships::Harbors>,
    storms: Mutex<storms::Shelf>,
}

/// When a file was asked for and when it came, seconds since 1970.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Asked {
    /// Not again before.
    closed: i64,
    came: Option<i64>,
    failed: bool,
}

impl Asked {
    /// How long to leave a source alone that did not give what was wanted.
    fn refuse(&mut self, now: i64, e: &NetError) {
        self.failed = true;
        self.closed = now + pause(e);
    }
}

fn pause(e: &NetError) -> i64 {
    match e {
        // Asked too much, or something has changed: a person has to look.
        NetError::RetryLater { after, .. } => {
            i64::try_from(after.as_secs()).unwrap_or(86400).max(900)
        }
        NetError::Http(500..) => 3600,
        // CelesTrak says so when the same address has had this very data already: there is new data every few hours. A real refusal is
        // disturbed eight times a day, which nobody minds.
        NetError::Http(403) => 3 * 3600,
        NetError::Http(_) | NetError::Redirect | NetError::TooLarge => 86400,
        // It was not reached at all.
        _ => 600,
    }
}

fn read<T: for<'a> Deserialize<'a> + Default>(path: &Path) -> T {
    let text = std::fs::read(path).ok();
    text.and_then(|t| serde_json::from_slice(&t).ok())
        .unwrap_or_default()
}

/// Whole or not at all.
fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    let part = path.with_extension("part");
    let put = || {
        std::fs::write(&part, bytes)?;
        std::fs::rename(&part, path)
    };
    put().map_err(|e| Error::Other(anyhow::Error::from(e).context("cannot keep an answer")))
}

/// For the administrator: when something came last, and whether it is refused.
#[derive(Clone, Copy, Debug, Default)]
pub struct Facts {
    pub fetched: Option<i64>,
    pub failed: bool,
}

impl Core {
    fn sky_dir(&self) -> Result<PathBuf> {
        let dir = self.dir().join("live");
        crate::store::create_dir(&dir)?;
        Ok(dir)
    }

    fn live_entry(&self, id: &str, live: Live) -> Result<Entry> {
        let e = self.entry(id)?;
        if e.definition.live != Some(live) {
            return Err(Error::NotFound);
        }
        Ok(e)
    }

    /// Why nobody may be asked now.
    fn shut(&self, e: &Entry) -> Option<&'static str> {
        self.blocked(e)
            .or_else(|| (!self.enabled(e)).then_some("disabled"))
    }

    pub fn live_facts(&self, id: &str, live: Live) -> Facts {
        match live {
            Live::Satellites => lock(&self.sky.satellites).facts(self.sky_dir().ok()),
            Live::Aircraft => lock(&self.sky.aircraft).facts(),
            Live::Ships => lock(&self.sky.ships).facts(id),
            Live::Storms => lock(&self.sky.storms).facts(self.sky_dir().ok()),
        }
    }

    /// One request, never repeated by itself.
    fn ask(&self, e: &Entry, url: String) -> Result<Vec<u8>, Asking> {
        let request = e.definition.request.as_ref();
        let key = self.key(e).map_err(Asking::Own)?;
        let url = match &key {
            Some(k) => url.replace("{key}", &crate::sync::percent(k)),
            None => url,
        };
        let headers = request.iter().flat_map(|r| &r.headers);
        let got = self.fetch.get(&Get {
            url,
            headers: headers.map(|(k, v)| (k.clone(), v.clone())).collect(),
            key: request.and_then(|r| r.key_header.clone()).zip(key),
            once: true,
            max_bytes: request.and_then(|r| r.max_bytes).unwrap_or(0),
            timeout: Some(Duration::from_secs(40)),
            ..Get::default()
        });
        let r = got.map_err(Asking::Net)?;
        // Anything but a plain answer is a reason to stop.
        if r.status != 200 {
            return Err(Asking::Net(NetError::Http(r.status)));
        }
        Ok(r.bytes)
    }
}

enum Asking {
    Net(NetError),
    Own(Error),
}
