//! Deeper pictures of wherever somebody looks. A pyramid is downloaded for the
//! whole world to a small zoom and deeper for one area: everywhere else the
//! deeper tiles come one by one, when the map asks for them, and stay on the
//! disk as long as their version does.

use crate::Mode;
use crate::definition::Shape;
use crate::engine::{Core, Entry};
use crate::formats::wms;
use crate::model::Picture;
use crate::net::NetError;
use crate::store::{self, central, lock};
use crate::sync::Job;
use crate::{Error, Result};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Requests of one source in an hour: enough for people, not for a download of
/// the world tile by tile.
const HOUR: Duration = Duration::from_secs(3600);
const AN_HOUR: u32 = 6000;
/// A tile that did not come is not asked for again so soon.
const PAUSE: Duration = Duration::from_secs(30);
const MOST_SLOTS: usize = 4096;
/// Of one version on the disk.
const MOST_BYTES: u64 = 500_000_000;

type Tile = (u8, u32, u32);
/// Locked while the tile is on its way; the time of the last failure.
type Slot = Arc<Mutex<Option<Instant>>>;

#[derive(Default)]
struct Spent {
    since: Option<Instant>,
    requests: u32,
    /// Version and its bytes on the disk.
    kept: Option<(u64, u64)>,
}

#[derive(Default)]
pub struct Near {
    slots: Mutex<HashMap<(String, u64, Tile), Slot>>,
    spent: Mutex<HashMap<String, Spent>>,
}

impl Near {
    fn slot(&self, id: &str, version: u64, tile: Tile) -> Result<Slot> {
        let mut all = lock(&self.slots);
        if all.len() >= MOST_SLOTS {
            all.retain(|_, s| {
                s.try_lock()
                    .map_or(true, |f| f.is_some_and(|t| t.elapsed() < PAUSE))
            });
            if all.len() >= MOST_SLOTS {
                return Err(Error::Busy);
            }
        }
        Ok(all
            .entry((id.to_owned(), version, tile))
            .or_default()
            .clone())
    }

    /// One more request, if there is one left in this hour.
    fn take(&self, id: &str) -> bool {
        let mut all = lock(&self.spent);
        let s = all.entry(id.to_owned()).or_default();
        if s.since.is_none_or(|t| t.elapsed() >= HOUR) {
            (s.since, s.requests) = (Some(Instant::now()), 0);
        }
        s.requests += 1;
        s.requests <= AN_HOUR
    }
}

impl Core {
    /// Whether there are deeper pictures than those of the disk to ask for.
    pub fn reaches(&self, e: &Entry) -> bool {
        let d = &e.definition;
        d.shape == Shape::Raster
            && self.mode != Mode::AirGapped
            && d.request.is_some()
            && d.raster
                .as_ref()
                .is_some_and(|r| r.detail.is_some() && !r.places)
            && self.enabled(e)
            && self.blocked(e).is_none()
    }

    fn near_dir(&self, id: &str) -> PathBuf {
        self.dir().join("near").join(id)
    }

    /// A tile outside the area with deep pictures. `None`: the source has
    /// nothing there. The caller waits for the network.
    pub fn near(&self, id: &str, version: u64, tile: Tile) -> Result<Option<Picture>> {
        let e = self.entry(id)?;
        let d = &e.definition;
        let (z, x, y) = tile;
        let (Some(raster), Some(request)) = (&d.raster, &d.request) else {
            return Ok(None);
        };
        let deepest = wms::detail(raster, d.bbox).map_or(0, |x| x.max_zoom);
        if !self.reaches(&e) || z <= raster.max_zoom || z > deepest {
            return Ok(None);
        }
        let Some(bounds) = geocore::TileId::new(z, x, y).map(|t| t.bbox()) else {
            return Ok(None);
        };
        let [w, s, east, n] = d.bbox;
        if bounds.max.lon_deg() <= w
            || bounds.min.lon_deg() >= east
            || bounds.max.lat_deg() <= s
            || bounds.min.lat_deg() >= n
        {
            return Ok(None);
        }
        // Yesterday's picture is not asked for with the address of today.
        let stored = self.db.read(|c| central::version(c, id, version))?;
        let stored = stored.ok_or(Error::NotFound)?;
        let made = |bytes: Vec<u8>| -> Result<Option<Picture>> {
            if bytes.is_empty() {
                return Ok(None);
            }
            let media = wms::check_tile(&bytes)
                .map_err(|_| Error::Other(anyhow::anyhow!("a damaged picture")))?;
            Ok(Some(Picture {
                bytes,
                media,
                at: stored.observed,
            }))
        };
        let dir = self.near_dir(id).join(version.to_string());
        let path = dir.join(format!("{z}-{x}-{y}"));
        if let Ok(bytes) = std::fs::read(&path) {
            return made(bytes);
        }
        let slot = self.near.slot(id, version, tile)?;
        // Everybody who wants the same tile waits here for one request.
        let mut failed = lock(&slot);
        if let Ok(bytes) = std::fs::read(&path) {
            return made(bytes);
        }
        if failed.is_some_and(|t| t.elapsed() < PAUSE) || !self.near.take(id) {
            return Err(Error::Net(NetError::Connect));
        }
        let job = Job {
            core: self,
            d,
            r: request,
            key: self.key(&e)?,
            now: stored
                .observed
                .map_or(self.now(), |t| t + Job::window_of(request)),
            day: None,
            cancel: Arc::default(),
        };
        let base = request.urls.first().ok_or(Error::NotFound)?;
        let get = job.get(wms::tile_url(&job.url(base), raster, z, x, y), None);
        let get = crate::net::Get {
            timeout: Some(Duration::from_secs(20)),
            ..get
        };
        let bytes = match self.fetch.get(&get) {
            Ok(r) if wms::check_tile(&r.bytes).is_ok() => r.bytes,
            Ok(_) => {
                *failed = Some(Instant::now());
                return Err(Error::Net(NetError::Connect));
            }
            // A set of tiles has none where there is nothing to show.
            Err(NetError::Http(404 | 204)) if base.contains("{z}") => Vec::new(),
            Err(e) => {
                *failed = Some(Instant::now());
                return Err(e.into());
            }
        };
        *failed = None;
        // A full disk is no reason not to show what has come.
        if let Err(e) = self.keep_near(id, version, &path, &bytes) {
            tracing::warn!(source = id, "a picture was not kept: {e:#}");
        }
        made(bytes)
    }

    fn keep_near(
        &self,
        id: &str,
        version: u64,
        path: &std::path::Path,
        bytes: &[u8],
    ) -> Result<()> {
        let of_source = self.near_dir(id);
        let dir = of_source.join(version.to_string());
        let io = |e: std::io::Error| Error::Other(e.into());
        let mut all = lock(&self.near.spent);
        let s = all.entry(id.to_owned()).or_default();
        let known = s.kept.filter(|k| k.0 == version).map(|k| k.1);
        let had = match known {
            Some(n) => n,
            None => {
                self.forget_near(id, &of_source)?;
                store::create_dir(&dir)?;
                let files = std::fs::read_dir(&dir).map_err(io)?;
                files
                    .flatten()
                    .map(|f| f.metadata().map_or(0, |m| m.len()))
                    .sum()
            }
        };
        if had + bytes.len() as u64 > MOST_BYTES {
            // They come again where somebody looks.
            std::fs::remove_dir_all(&dir).map_err(io)?;
            store::create_dir(&dir)?;
            s.kept = Some((version, bytes.len() as u64));
        } else {
            s.kept = Some((version, had + bytes.len() as u64));
        }
        drop(all);
        let part = path.with_extension("part");
        std::fs::write(&part, bytes).map_err(io)?;
        std::fs::rename(&part, path).map_err(io)
    }

    /// Pictures of versions that are gone.
    fn forget_near(&self, id: &str, of_source: &std::path::Path) -> Result<()> {
        let Ok(dirs) = std::fs::read_dir(of_source) else {
            return Ok(());
        };
        let there = self.db.read(|c| central::versions(c, id))?;
        for d in dirs.flatten() {
            let v = d.file_name().to_str().and_then(|n| n.parse::<u64>().ok());
            if v.is_some_and(|v| !there.iter().any(|x| x.version == v)) {
                let _ = std::fs::remove_dir_all(d.path());
            }
        }
        Ok(())
    }

    /// With the source goes what was kept of it.
    pub fn drop_near(&self, id: &str) {
        let _ = std::fs::remove_dir_all(self.near_dir(id));
        lock(&self.near.spent).remove(id);
    }
}
