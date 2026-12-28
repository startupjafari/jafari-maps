//! Tracks of devices: where they were and when. Personal data: nothing is
//! collected until an administrator of the organization turns it on, it is
//! kept for a limited time, and every look at it is recorded. Positions are
//! never in the logs, the audit or an error.

pub mod filter;
pub mod store;

use crate::App;
use crate::config::Config;
use crate::crypto::Keyring;
use crate::error::{ApiError, ApiResult};
use crate::events::store::TrackSettings;
use crate::pool::Pool;
use crate::store::{AuditEvent, now};
use axum::http::StatusCode;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use store::Db;

/// How often what is too old is deleted.
pub const SWEEP: Duration = Duration::from_secs(3600);
/// Looking again at the same within this time is the same look: a page asks
/// for the last positions every few seconds.
const LOOK: i64 = 600;

/// When somebody looked, and at which time of the device, milliseconds.
type Look = (i64, (i64, i64));
/// Free space below which nothing is collected any more.
const SPACE: u64 = 1 << 30;
const SPACE_EVERY: Duration = Duration::from_secs(30);

pub struct Tracks {
    db: Mutex<Option<Arc<Db>>>,
    /// Writes one request after another; what does not fit in its queue is
    /// refused, so that a flood of points stops nothing else.
    pub writer: Pool,
    looks: Mutex<HashMap<(String, String), Look>>,
    space: Mutex<Option<(Instant, bool)>>,
    state_dir: PathBuf,
    /// Of links for customers, by their ids.
    pub etas: Mutex<HashMap<String, Eta>>,
}

/// How long the rest of a trip takes from a point, and when that was asked.
pub struct Eta {
    pub asked: Instant,
    /// Time of the point, milliseconds.
    pub at: i64,
    /// Metres and seconds; `None`: no way was found.
    pub left: Option<(f64, f64)>,
}

impl Tracks {
    pub fn new(config: &Config) -> std::io::Result<Self> {
        let l = &config.limits;
        Ok(Self {
            db: Mutex::default(),
            writer: Pool::new("tracks", 1, l.track_queue, l.search_timeout)?,
            looks: Mutex::default(),
            space: Mutex::default(),
            state_dir: config.state_dir.clone(),
            etas: Mutex::default(),
        })
    }

    fn room(&self) -> bool {
        let mut s = self.space.lock().unwrap_or_else(|e| e.into_inner());
        match &*s {
            Some((t, ok)) if t.elapsed() < SPACE_EVERY => *ok,
            _ => {
                // If it cannot be asked, writing itself will tell.
                let free = crate::jobs::disk(&self.state_dir).map_or(u64::MAX, |(_, f)| f);
                *s = Some((Instant::now(), free >= SPACE));
                free >= SPACE
            }
        }
    }
}

impl App {
    /// The file of the positions; `None` while there is none. Blocking.
    pub fn track_db(&self, create: bool) -> anyhow::Result<Option<Arc<Db>>> {
        let mut db = self.tracks.db.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(db) = &*db {
            return Ok(Some(db.clone()));
        }
        let path = self.config.tracks();
        if !create && !path.exists() {
            return Ok(None);
        }
        let ring = Keyring::load(&self.config.key_source(), false)?;
        let new = Arc::new(Db::open(&path, ring)?);
        *db = Some(new.clone());
        Ok(Some(new))
    }

    /// The settings of an organization that collects tracks.
    pub fn tracks_on(&self, org: &str) -> ApiResult<TrackSettings> {
        let s = self.track_settings(org)?;
        if s.enabled {
            return Ok(s);
        }
        Err(ApiError::new(
            StatusCode::CONFLICT,
            "disabled",
            "the organization does not collect tracks",
        ))
    }

    pub fn track_settings(&self, org: &str) -> ApiResult<TrackSettings> {
        let mut s = self.store.track_settings(org)?;
        // The server may have been told to keep less since.
        s.days = s.days.clamp(1, self.config.limits.track_days.max(1));
        Ok(s)
    }

    pub fn track_space(&self) -> ApiResult<()> {
        if self.tracks.room() {
            return Ok(());
        }
        Err(ApiError::new(
            StatusCode::INSUFFICIENT_STORAGE,
            "no_space",
            "the disk of the server is almost full",
        ))
    }

    /// Records a look at positions before they are given out. A longer time than
    /// the recorded one is another look; `to` that moves with the clock is not.
    pub fn track_look(&self, e: AuditEvent, span: (i64, i64)) -> ApiResult<()> {
        let who = e.actor_id.clone().unwrap_or_default();
        let what = format!("{} {}", e.action, e.target.as_deref().unwrap_or_default());
        let key = (who, what);
        let now = now();
        {
            let mut all = self.tracks.looks.lock().unwrap_or_else(|e| e.into_inner());
            all.retain(|_, l| now - l.0 < LOOK);
            let more = LOOK * 1000;
            if (all.get(&key)).is_some_and(|(_, l)| span.0 >= l.0 - more && span.1 <= l.1 + more) {
                return Ok(());
            }
        }
        self.store.audit(e)?;
        let mut all = self.tracks.looks.lock().unwrap_or_else(|e| e.into_inner());
        all.insert(key, (now, span));
        Ok(())
    }

    /// Deletes what is older than its organization keeps; blocking.
    pub fn sweep_tracks(&self) -> anyhow::Result<()> {
        let Some(db) = self.track_db(false)? else {
            return Ok(());
        };
        let set: HashMap<String, TrackSettings> =
            self.store.track_settings_all()?.into_iter().collect();
        let most = self.config.limits.track_days.max(1);
        let mut n = 0;
        for org in db.orgs()? {
            let days = set.get(&org).copied().unwrap_or_default().days;
            n += db.forget(&org, cutoff(days.clamp(1, most)))?;
        }
        if n > 0 {
            tracing::info!(points = n, "old track points are deleted");
        }
        Ok(())
    }
}

/// The oldest moment that is kept, milliseconds.
pub fn cutoff(days: u32) -> i64 {
    (now() - i64::from(days) * 86_400) * 1000
}

/// Names of routes cannot be names of devices.
pub fn device_id(s: &str) -> bool {
    let reserved = ["latest", "devices", "settings", "points", "import"];
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-".contains(&b))
        && !s.starts_with('.')
        && !reserved.contains(&s)
}
