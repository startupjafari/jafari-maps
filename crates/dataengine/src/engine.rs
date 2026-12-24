//! The registry: which sources there are, their settings and state.

use crate::definition::check::{self, host, seconds};
use crate::definition::{Definition, Readiness, Shape};
use crate::grid;
use crate::model::{Run, SourceState, Version};
use crate::store::central::{self, Central, Source};
use crate::store::items::{self, Items};
use crate::store::{self, lock};
use crate::sync::{Fetch, Scheduler};
use crate::{Error, Geocoder, Mode, Options, Patch, Place, Query, Result, Secrets};
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use zeroize::Zeroizing;

pub const BUILTIN: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/sources.rs"));

/// By category, of all, valid for a version until a time.
#[derive(Clone)]
struct Counts {
    version: u64,
    until: i64,
    all: u64,
    by: BTreeMap<String, u64>,
    /// Of a model.
    times: Vec<i64>,
}

pub struct Core {
    dir: PathBuf,
    pub mode: Mode,
    pub keep: u32,
    contact: bool,
    secrets: Arc<dyn Secrets>,
    pub geocoder: Option<Arc<dyn Geocoder>>,
    pub fetch: Arc<dyn Fetch>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
    pub opened: i64,
    builtin: BTreeMap<String, Definition>,
    pub db: Central,
    items: Mutex<HashMap<String, Arc<Items>>>,
    counts: Mutex<HashMap<String, Counts>>,
    pub sched: Mutex<Scheduler>,
    pub wake: Condvar,
    pub frames: crate::camera::Frames,
    _lock: File,
}

/// A source as it is now: the description and the row with settings.
pub struct Entry {
    pub definition: Definition,
    pub builtin: bool,
    pub row: Source,
}

impl Entry {
    pub fn every(&self) -> u64 {
        let s = &self.definition.schedule;
        let every = self.row.every.or_else(|| seconds(&s.every));
        every.unwrap_or(86400).max(self.at_least())
    }

    pub fn at_least(&self) -> u64 {
        seconds(&self.definition.schedule.at_least).unwrap_or(3600)
    }

    fn fresh_for(&self) -> u64 {
        seconds(&self.definition.schedule.fresh_for).unwrap_or(86400)
    }
}

pub fn system_clock() -> i64 {
    jiff::Timestamp::now().as_second()
}

fn builtin() -> BTreeMap<String, Definition> {
    let mut out = BTreeMap::new();
    for (name, toml) in BUILTIN {
        match Definition::builtin(name, toml) {
            Ok(d) => {
                out.insert(d.id.clone(), d);
            }
            // The tests do not let it happen; one source must not stop a server.
            Err(e) => tracing::error!(source = name, "a wrong built-in source: {e}"),
        }
    }
    out
}

/// The description with the area the administrator wants.
fn within(mut d: Definition, area: Option<[f64; 4]>) -> Definition {
    let Some(a) = area else { return d };
    d.bbox = a;
    if let Some(r) = &mut d.raster {
        // All its zooms, as far as the limit allows, are for this area.
        if let Some(x) = &mut r.detail {
            x.bbox = a;
        }
    }
    d
}

/// Settings nothing but another state of affairs can change.
fn forbidden(d: &Definition) -> Option<&'static str> {
    match d.readiness {
        Readiness::NeedsAgreement => Some("needs_agreement"),
        Readiness::Unavailable => Some("unavailable"),
        _ if !d.license.store => Some("license_forbids"),
        _ => None,
    }
}

impl Core {
    pub fn open(
        o: Options,
        fetch: Arc<dyn Fetch>,
        clock: Box<dyn Fn() -> i64 + Send + Sync>,
    ) -> Result<Self> {
        store::create_dir(&store::sources_dir(&o.dir))?;
        let _lock = store::lock_dir(&o.dir)?;
        let now = clock();
        let me = Self {
            db: Central::open(&o.dir.join("engine.db"), now)?,
            dir: o.dir,
            mode: o.mode,
            // A reader may still be in the version before the newest.
            keep: o.keep.max(2),
            contact: o.net.contact.is_some_and(|c| !c.trim().is_empty()),
            secrets: o.secrets,
            geocoder: o.geocoder,
            fetch,
            clock,
            opened: now,
            builtin: builtin(),
            items: Mutex::default(),
            counts: Mutex::default(),
            sched: Mutex::default(),
            wake: Condvar::new(),
            frames: Default::default(),
            _lock,
        };
        me.recover()?;
        Ok(me)
    }

    /// Removes what a crash left. A damaged file stops its source only.
    fn recover(&self) -> Result<()> {
        for id in self.db.read(central::ids)? {
            if self.is_builtin(&id) && self.entry(&id).is_ok_and(|e| !e.builtin) {
                tracing::warn!(
                    source = id,
                    "a source of your own hides the built-in one with the same id"
                );
            }
            let newest = self.db.read(|c| central::versions(c, &id))?;
            let newest = newest.first().map_or(0, |v| v.version);
            match self.items(&id).recover(newest) {
                // A copy made while old versions were being forgotten.
                Ok(floor) => self.db.write(|c| {
                    c.execute(
                        "DELETE FROM versions WHERE source = ?1 AND version < ?2 AND version <>
                             (SELECT coalesce(current, 0) FROM sources WHERE id = ?1)",
                        rusqlite::params![id, floor as i64],
                    )?;
                    Ok(())
                })?,
                Err(e) => tracing::error!(source = id, "the data cannot be opened: {e:#}"),
            }
        }
        Ok(())
    }

    pub fn now(&self) -> i64 {
        (self.clock)()
    }

    pub fn items(&self, id: &str) -> Arc<Items> {
        let mut all = lock(&self.items);
        if let Some(i) = all.get(id) {
            return i.clone();
        }
        let path = store::sources_dir(&self.dir).join(format!("{id}.db"));
        let i = Arc::new(Items::new(path));
        all.insert(id.into(), i.clone());
        i
    }

    pub fn is_builtin(&self, id: &str) -> bool {
        self.builtin.contains_key(id)
    }

    pub fn entry(&self, id: &str) -> Result<Entry> {
        let mut e = self.raw_entry(id)?;
        e.definition = within(e.definition, e.row.area);
        Ok(e)
    }

    /// Without the area of the administrator.
    fn described(&self, id: &str) -> Result<Definition> {
        Ok(self.raw_entry(id)?.definition)
    }

    fn raw_entry(&self, id: &str) -> Result<Entry> {
        let row = self.db.read(|c| central::source(c, id))?;
        // A newer program may bring a built-in source with the id of one that
        // is here already. That one stays as it is, with its data and access,
        // and hides the built-in one until it is removed.
        let own = row.as_ref().is_some_and(|r| r.definition.is_some());
        if let Some(d) = self.builtin.get(id).filter(|_| !own) {
            return Ok(Entry {
                definition: d.clone(),
                builtin: true,
                row: row.unwrap_or_default(),
            });
        }
        let row = row.ok_or(Error::NotFound)?;
        let text = row.definition.as_deref().ok_or(Error::NotFound)?;
        Ok(Entry {
            definition: serde_json::from_str(text)
                .map_err(|_| anyhow::anyhow!("a damaged description of {id}"))?,
            builtin: false,
            row,
        })
    }

    pub fn ids(&self) -> Result<Vec<String>> {
        let mut ids = self.db.read(|c| {
            let mut q = c.prepare_cached("SELECT id FROM sources WHERE definition IS NOT NULL")?;
            let rows = q.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        ids.extend(self.builtin.keys().cloned());
        ids.sort();
        ids.dedup();
        Ok(ids)
    }

    /// Why the source cannot make requests, whoever asks.
    pub fn blocked(&self, e: &Entry) -> Option<&'static str> {
        let d = &e.definition;
        let request = d.request.as_ref();
        if let Some(why) = forbidden(d) {
            Some(why)
        } else if request.is_none() {
            None
        } else if self.mode == Mode::AirGapped && !d.internal {
            Some("air_gapped")
        } else if e.row.key.is_none()
            && (d.readiness == Readiness::NeedsKey || request.is_some_and(|r| r.takes_key()))
        {
            Some("needs_key")
        } else if request.is_some_and(|r| r.needs_contact) && !self.contact {
            Some("needs_contact")
        } else {
            None
        }
    }

    pub fn enabled(&self, e: &Entry) -> bool {
        e.row.enabled.unwrap_or_else(|| {
            e.builtin
                && self.mode == Mode::Online
                && !e.definition.optional
                && e.definition.readiness == Readiness::Ready
                && forbidden(&e.definition).is_none()
        })
    }

    pub fn state(&self, id: &str) -> Result<SourceState> {
        let e = self.entry(id)?;
        let now = self.now();
        let (installed, last_run) = self
            .db
            .read(|c| Ok((central::current(c, id)?, central::runs(c, id, 1)?.pop())))?;
        let (enabled, blocked) = (self.enabled(&e), self.blocked(&e));
        let runs = enabled && blocked.is_none() && e.definition.request.is_some();
        // A run of a model grows old by itself, however often it is found
        // to be the last one.
        let age = |v: &central::Stored| match (&e.definition.grid, v.observed) {
            (Some(_), Some(run)) => v.fetched.min(run),
            _ => v.fetched,
        };
        let status = crate::status::status(&crate::status::Facts {
            fetched: installed.as_ref().map(age),
            fresh_for: e.fresh_for(),
            failed: e.row.failures > 0,
            local: !runs || installed.as_ref().is_some_and(|v| v.local),
            now,
        });
        let mut current = installed.map(|v| v.public(e.row.current));
        let (mut by_category, mut times) = (BTreeMap::new(), Vec::new());
        if let Some(v) = &mut current {
            match self.counts(id, v.version, now) {
                Ok(n) => (v.objects, by_category, times) = (n.all, n.by, n.times),
                Err(e) => tracing::error!(source = id, "cannot count objects: {e:#}"),
            }
        }
        let fresh_for = e.fresh_for();
        let next_run = runs.then(|| self.next_run(&e));
        let (every, has_key) = (e.every(), e.row.key.is_some());
        let builtin = e.builtin;
        let mut s = SourceState {
            times,
            hides_builtin: !e.builtin && self.is_builtin(id),
            builtin,
            enabled,
            every,
            area: e.row.area,
            has_key,
            status,
            blocked: blocked.map(Into::into),
            current,
            fresh_for,
            last_run,
            next_run,
            bytes_on_disk: self.items(id).bytes(),
            by_category,
            definition: e.definition,
        };
        // An administrator edits what they wrote: theirs stays as it is.
        if builtin {
            s.definition.license = s.license(now);
        }
        Ok(s)
    }

    /// Counted once for a version, and again when an object is over.
    fn counts(&self, id: &str, version: u64, now: i64) -> Result<Counts> {
        if let Some(c) = lock(&self.counts).get(id)
            && c.version == version
            && now < c.until
        {
            return Ok(c.clone());
        }
        let (by, all, until) = self.items(id).read(|c| items::count(c, version, now))?;
        let mut times = Vec::new();
        if self.entry(id)?.definition.grid.is_some() {
            let ids = self.items(id).read(|c| items::ids(c, version))?;
            times.extend(ids.iter().filter_map(|i| Some(grid::parse_id(i)?.1)));
            times.sort_unstable();
            times.dedup();
        }
        let c = Counts {
            times,
            version,
            until,
            all,
            by,
        };
        lock(&self.counts).insert(id.into(), c.clone());
        Ok(c)
    }

    /// A built-in source gets its row with the first setting or run. Others
    /// have one, or have just been removed.
    pub fn ensure(&self, c: &rusqlite::Connection, id: &str) -> Result<()> {
        if self.is_builtin(id) {
            central::ensure(c, id)?;
        }
        Ok(())
    }

    pub fn add(&self, d: Definition) -> Result<()> {
        d.check(false).map_err(Error::Invalid)?;
        if !d.has_data() {
            return Err(Error::Invalid("readiness: only ready or needs_key".into()));
        }
        if self.is_builtin(&d.id) {
            return Err(Error::Invalid("id: already exists".into()));
        }
        let items = self.items(&d.id);
        let _w = items.writing();
        self.db.write(|c| {
            if central::source(c, &d.id)?.is_some() {
                return Err(Error::Invalid("id: already exists".into()));
            }
            c.execute(
                "INSERT INTO sources (id, definition, origin) VALUES (?1, ?2, 'admin')",
                [&d.id, &json(&d)?],
            )?;
            Ok(())
        })?;
        // Left if the program stopped in the middle of a removal.
        items.delete().map_err(anyhow::Error::new)?;
        lock(&self.counts).remove(&d.id);
        Ok(())
    }

    pub fn update(&self, id: &str, p: Patch) -> Result<()> {
        let e = self.entry(id)?;
        if let Some(d) = &p.definition {
            if e.builtin {
                return Err(Error::Invalid("a built-in source cannot be changed".into()));
            }
            if d.id != id {
                return Err(Error::Invalid("id: cannot be changed".into()));
            }
            d.check(false).map_err(Error::Invalid)?;
            if !d.has_data() {
                return Err(Error::Invalid("readiness: only ready or needs_key".into()));
            }
            if (d.shape == Shape::Raster) != (e.definition.shape == Shape::Raster) {
                return Err(Error::Invalid("shape: raster stays raster".into()));
            }
        }
        let d = p.definition.as_ref().unwrap_or(&e.definition);
        if p.enabled == Some(true) {
            if let Some(why) = forbidden(d) {
                return Err(Error::Blocked(why));
            }
            if self.mode == Mode::AirGapped && !d.internal {
                return Err(Error::Blocked("air_gapped"));
            }
        }
        if let Some(every) = p.every {
            let least = seconds(&d.schedule.at_least).unwrap_or(0);
            if every < least || every > 366 * 86400 {
                return Err(Error::Invalid(format!(
                    "every: from {least} s (at_least) to a year"
                )));
            }
        }
        if let Some(Some(a)) = &p.area {
            // The box of a description is what its source has, or the most its
            // terms allow.
            let most = match &p.definition {
                Some(d) => d.bbox,
                None => self.described(id)?.bbox,
            };
            let inside = a[0] >= most[0] && a[1] >= most[1] && a[2] <= most[2] && a[3] <= most[3];
            if !check::bbox(a) || !inside {
                return Err(Error::Invalid(format!(
                    "area: west, south, east, north inside of {most:?}"
                )));
            }
        }
        let area = p.area.filter(|a| *a != e.row.area);
        self.db.write(|c| {
            self.ensure(c, id)?;
            if let Some(a) = &area {
                let a = a.map(|a| format!("{a:?}"));
                c.execute(
                    "UPDATE sources SET area = ?2, resized = 1, validators = NULL WHERE id = ?1",
                    rusqlite::params![id, a],
                )?;
                forgive(c, id)?;
            }
            c.execute(
                "UPDATE sources SET enabled = coalesce(?2, enabled), every = coalesce(?3, every)
                 WHERE id = ?1",
                rusqlite::params![id, p.enabled, p.every.map(|v| v as i64)],
            )?;
            if let Some(d) = &p.definition {
                c.execute(
                    "UPDATE sources SET definition = ?2, origin = 'admin', validators = NULL
                     WHERE id = ?1",
                    [id, &json(d)?],
                )?;
                // The key was given for those servers, not for any other.
                if servers(d) != servers(&e.definition) {
                    c.execute("UPDATE sources SET key = NULL WHERE id = ?1", [id])?;
                }
                forgive(c, id)?;
            }
            Ok(())
        })?;
        if p.definition.is_some() || p.enabled == Some(false) || area.is_some() {
            self.cancel(id)?;
        }
        self.changed();
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        if self.entry(id)?.builtin {
            return Err(Error::Invalid("a built-in source cannot be removed".into()));
        }
        self.cancel(id)?;
        let items = self.items(id);
        let _w = items.writing();
        self.db.write(|c| central::delete(c, id))?;
        items.delete().map_err(anyhow::Error::new)?;
        lock(&self.counts).remove(id);
        Ok(())
    }

    pub fn set_key(&self, id: &str, key: Option<&str>) -> Result<()> {
        let e = self.entry(id)?;
        let sealed = match key {
            None => None,
            Some(k) => {
                let k = k.trim();
                if k.is_empty() || k.len() > 4096 || k.chars().any(char::is_control) {
                    return Err(Error::Invalid("a wrong key".into()));
                }
                if !e.definition.request.as_ref().is_some_and(|r| r.takes_key()) {
                    return Err(Error::Invalid("the source needs no key".into()));
                }
                // With the id: a key moved to another row does not open.
                let plain = Zeroizing::new(format!("{id}\0{k}"));
                Some(self.secrets.seal(plain.as_bytes())?)
            }
        };
        self.db.write(|c| {
            self.ensure(c, id)?;
            c.execute(
                "UPDATE sources SET key = ?2, validators = NULL WHERE id = ?1",
                rusqlite::params![id, sealed],
            )?;
            forgive(c, id)
        })?;
        self.changed();
        Ok(())
    }

    pub fn key(&self, e: &Entry) -> Result<Option<Zeroizing<String>>> {
        let Some(sealed) = &e.row.key else {
            return Ok(None);
        };
        let plain = self.secrets.open(sealed)?;
        let bad = || anyhow::anyhow!("the key does not belong to this source");
        let text = std::str::from_utf8(&plain).map_err(|_| bad())?;
        let key = text
            .strip_prefix(e.definition.id.as_str())
            .and_then(|t| t.strip_prefix('\0'))
            .ok_or_else(bad)?;
        Ok(Some(Zeroizing::new(key.to_owned())))
    }

    pub fn runs(&self, id: &str, limit: usize) -> Result<Vec<Run>> {
        self.entry(id)?;
        self.db.read(|c| central::runs(c, id, limit))
    }

    pub fn versions(&self, id: &str) -> Result<Vec<Version>> {
        let current = self.entry(id)?.row.current;
        let all = self.db.read(|c| central::versions(c, id))?;
        Ok(all.iter().map(|v| v.public(current)).collect())
    }

    pub fn query(&self, id: &str, q: &Query) -> Result<(Vec<crate::Object>, u64)> {
        let e = self.entry(id)?;
        let Some(v) = e.row.current else {
            return Ok((Vec::new(), 0));
        };
        if e.definition.shape == Shape::Raster {
            return Ok((Vec::new(), 0));
        }
        let now = self.now();
        self.items(id).read(|c| items::query(c, v, q, now))
    }

    pub fn places(&self, id: &str, q: &Query) -> Result<Vec<Place>> {
        let e = self.entry(id)?;
        let Some(v) = e
            .row
            .current
            .filter(|_| e.definition.shape != Shape::Raster)
        else {
            return Ok(Vec::new());
        };
        let now = self.now();
        self.items(id).read(|c| items::places(c, v, q, now))
    }

    pub fn objects_at(&self, id: &str, places: &[&Place]) -> Result<Vec<Option<crate::Object>>> {
        let rows: Vec<i64> = places.iter().map(|p| p.row).collect();
        self.items(id).read(|c| items::at(c, &rows))
    }

    pub fn object(&self, id: &str, object: &str) -> Result<crate::Object> {
        let e = self.entry(id)?;
        let v = e.row.current.ok_or(Error::NotFound)?;
        if e.definition.shape == Shape::Raster {
            return Err(Error::NotFound);
        }
        let now = self.now();
        self.items(id).read(|c| items::object(c, v, object, now))
    }

    pub fn image(
        &self,
        id: &str,
        version: u64,
        (z, x, y): (u8, u32, u32),
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        if self.entry(id)?.definition.shape != Shape::Raster {
            return Err(Error::NotFound);
        }
        self.db
            .read(|c| central::version(c, id, version))?
            .ok_or(Error::NotFound)?;
        let tile = format!("{z}/{x}/{y}");
        self.items(id).read(|c| items::tile(c, version, &tile))
    }

    /// The same for a model: drawn from its numbers.
    pub fn field_image(
        &self,
        id: &str,
        version: u64,
        (layer, at): (&str, i64),
        (z, x, y): (u8, u32, u32),
    ) -> Result<Option<(Vec<u8>, &'static str)>> {
        let d = self.entry(id)?.definition;
        let g = d.grid.as_ref().ok_or(Error::NotFound)?;
        let layer = g.layers.iter().find(|l| l.id == layer);
        let layer = layer.ok_or(Error::NotFound)?;
        self.db
            .read(|c| central::version(c, id, version))?
            .ok_or(Error::NotFound)?;
        let zooms = g.min_zoom..=g.max_zoom;
        let Some(tile) = geocore::TileId::new(z, x, y).filter(|_| zooms.contains(&z)) else {
            return Ok(None);
        };
        let b = tile.bbox();
        let of = [
            b.min.lon_deg().max(d.bbox[0]),
            b.min.lat_deg().max(d.bbox[1]),
            b.max.lon_deg().min(d.bbox[2]),
            b.max.lat_deg().min(d.bbox[3]),
        ];
        let numbers = grid::parts(of);
        if numbers.is_empty() {
            return Ok(None);
        }
        let mut parts = BTreeMap::new();
        for (n, _) in numbers {
            let item = grid::item_id(&layer.field, at, n);
            // A package for a country has only some of them.
            if let Some((body, _)) = self.items(id).read(|c| items::tile(c, version, &item))? {
                let body = grid::Body::decode(&body);
                parts.insert(
                    n,
                    body.ok_or_else(|| anyhow::anyhow!("a damaged field of {id}"))?,
                );
            }
        }
        if parts.is_empty() {
            return Ok(None);
        }
        let picture = grid::tile(&parts, layer, d.bbox, (z, x, y));
        Ok(Some((picture, "image/png")))
    }

    pub fn forecast(&self, id: &str, at: [f64; 2]) -> Result<crate::Forecast> {
        let e = self.entry(id)?;
        let v = e.row.current.ok_or(Error::NotFound)?;
        let [w, s, east, n] = e.definition.bbox;
        let inside = (w..=east).contains(&at[0]) && (s..=n).contains(&at[1]);
        if e.definition.grid.is_none() || !inside {
            return Err(Error::NotFound);
        }
        let bodies = self.items(id).read(|c| {
            let mut out = Vec::new();
            for id in items::ids(c, v)? {
                if grid::in_part(&id, at)
                    && let Some((body, _)) = items::tile(c, v, &id)?
                {
                    out.push((id, body));
                }
            }
            Ok(out)
        })?;
        Ok(grid::forecast(&e.definition, at[0], at[1], &bodies))
    }
}

/// After a repair the source may be asked at once, not after the long pause.
fn forgive(c: &rusqlite::Connection, id: &str) -> Result<()> {
    c.execute(
        "UPDATE sources SET failures = 0, attempted = NULL WHERE id = ?1 AND failures > 0",
        [id],
    )?;
    Ok(())
}

fn servers(d: &Definition) -> std::collections::BTreeSet<Option<String>> {
    let urls = d.request.iter().flat_map(|r| &r.urls);
    urls.map(|u| host(u).map(|h| format!("{}{h}", u.starts_with("https:"))))
        .collect()
}

pub fn json(d: &Definition) -> Result<String> {
    Ok(serde_json::to_string(d).map_err(anyhow::Error::new)?)
}
