//! The registry: which sources there are, their settings and state.

use crate::cells;
use crate::definition::check::{self, host, seconds};
use crate::definition::{Definition, Readiness, Shape};
use crate::grid;
use crate::model::{Day, Depth, Picture, Run, SourceState, Version};
use crate::store::central::{self, Central, Source};
use crate::store::items::{self, Items};
use crate::store::{self, lock};
use crate::sync::{Fetch, Scheduler, Wish};
use crate::{Error, Geocoder, Mode, Options, Patch, Place, Query, Result, Secrets};
use geocore::{Coord, TileId, WorldPoint};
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
    /// Of a model, see [`SourceState::fields`].
    fields: BTreeMap<String, Vec<(i64, i64)>>,
}

/// A version and its sums; whoever makes them holds the lock, for all the
/// others need the same.
type Overview = Arc<Mutex<Option<(u64, Arc<cells::Overview>)>>>;

/// How deep the forecast of a source is and may be.
fn depth(d: &Definition, w: Wish) -> Option<Depth> {
    let g = d.grid.as_ref()?;
    let most = g.steps.last().copied()?;
    let usual = g.hours.unwrap_or(most).min(most);
    Some(Depth {
        hours: w.hours.map_or(usual, |h| h.min(most)),
        usual,
        most,
        extra: w.extra,
        has_extra: g.fields.iter().any(|f| f.extra),
    })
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
    /// Of the version that was asked for last.
    overviews: Mutex<HashMap<String, Overview>>,
    pub sched: Mutex<Scheduler>,
    pub wake: Condvar,
    pub frames: crate::camera::Frames,
    pub sky: crate::live::Sky,
    pub near: crate::near::Near,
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

/// A description this program comes with.
pub fn builtin_source(id: &str) -> Option<Definition> {
    builtin().remove(id)
}

/// The description with the area the administrator wants.
fn within(mut d: Definition, area: Option<[f64; 4]>) -> Definition {
    let Some(a) = area else { return d };
    // The overview stays: it is small, and without it the map would be empty
    // from afar. The deeper zooms, as far as the limit allows, are for the area.
    match d.raster.as_mut().and_then(|r| r.detail.as_mut()) {
        Some(x) => x.bbox = a,
        None => d.bbox = a,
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
            overviews: Mutex::default(),
            sched: Mutex::default(),
            wake: Condvar::new(),
            frames: Default::default(),
            sky: Default::default(),
            near: Default::default(),
            _lock,
        };
        me.recover()?;
        Ok(me)
    }

    /// Removes what a crash left. A damaged file stops its source only.
    fn recover(&self) -> Result<()> {
        self.clear_parts()?;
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

    pub fn dir(&self) -> &std::path::Path {
        &self.dir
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
            && (d.readiness == Readiness::NeedsKey
                // Aircraft are there without a key as well, only not as often.
                || d.live.is_none() && request.is_some_and(|r| r.takes_key()))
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
        let live = e.definition.live.map(|l| self.live_facts(id, l));
        let runs = enabled && blocked.is_none() && e.definition.request.is_some() && live.is_none();
        // A run of a model grows old by itself, however often it is found
        // to be the last one.
        let age = |v: &central::Stored| match (&e.definition.grid, v.observed) {
            (Some(_), Some(run)) => v.fetched.min(run),
            _ => v.fetched,
        };
        let status = crate::status::status(&crate::status::Facts {
            fetched: live.map_or_else(|| installed.as_ref().map(age), |l| l.fetched),
            fresh_for: e.fresh_for(),
            failed: live.map_or(e.row.failures > 0, |l| l.failed),
            local: !runs && live.is_none() || installed.as_ref().is_some_and(|v| v.local),
            now,
        });
        let mut current = installed.map(|v| v.public(e.row.current));
        let (mut by_category, mut fields) = (BTreeMap::new(), BTreeMap::new());
        if let Some(v) = &mut current {
            match self.counts(id, v.version, now) {
                Ok(n) => (v.objects, by_category, fields) = (n.all, n.by, n.fields),
                Err(e) => tracing::error!(source = id, "cannot count objects: {e:#}"),
            }
        }
        let mut times: Vec<i64> = fields
            .values()
            .flatten()
            .map(|t: &(i64, i64)| t.0)
            .collect();
        times.sort_unstable();
        times.dedup();
        let days = self.days_of(&e, None)?;
        let tiles = e.definition.raster.as_ref();
        let tiles = tiles.and_then(|r| crate::formats::wms::tiles(r, e.definition.bbox).ok());
        let fresh_for = e.fresh_for();
        let next_run = runs.then(|| self.next_run(&e));
        let (every, has_key) = (e.every(), e.row.key.is_some());
        let builtin = e.builtin;
        let anywhere = self.reaches(&e);
        let mut s = SourceState {
            anywhere,
            times,
            fields,
            model: depth(&e.definition, e.row.wish),
            tiles: tiles.map(|t| t.len() as u64),
            days,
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
        let d = self.entry(id)?.definition;
        let (by, all, until) = if d.cells.is_some() {
            let o = self.overview(&d, version)?;
            (o.by.clone(), o.cells, i64::MAX)
        } else {
            self.items(id).read(|c| items::count(c, version, now))?
        };
        let mut fields: BTreeMap<String, Vec<(i64, i64)>> = BTreeMap::new();
        if d.grid.is_some() {
            self.items(id).read(|c| {
                // One part tells about all of the same field and time.
                let mut seen = std::collections::BTreeSet::new();
                for item in items::ids(c, version)? {
                    let Some((field, at, _)) = grid::parse_id(&item) else {
                        continue;
                    };
                    if !seen.insert((field.to_owned(), at)) {
                        continue;
                    }
                    let start = items::start(c, version, &item, grid::START)?;
                    let from = start.and_then(|b| grid::since(&b)).unwrap_or(at);
                    fields.entry(field.into()).or_default().push((at, from));
                }
                Ok(())
            })?;
            fields.values_mut().for_each(|t| t.sort_unstable());
        }
        let c = Counts {
            fields,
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
        lock(&self.overviews).remove(&d.id);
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
            if d.cells != e.definition.cells {
                return Err(Error::Invalid("cells: cannot be changed".into()));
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
        if let Some(w) = &p.wish {
            let g = d.grid.as_ref();
            let g = g.ok_or_else(|| Error::Invalid("model: only of a model".into()))?;
            if w.hours.is_some_and(|h| !g.steps.contains(&h)) {
                return Err(Error::Invalid(format!(
                    "model: hours: one of {:?}",
                    g.steps
                )));
            }
        }
        let wish = p.wish.filter(|w| *w != e.row.wish);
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
            if let Some(w) = &wish {
                let w = serde_json::to_string(w).map_err(anyhow::Error::new)?;
                c.execute(
                    "UPDATE sources SET wish = ?2, resized = 1, validators = NULL WHERE id = ?1",
                    [id, &w],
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
        if p.definition.is_some() || p.enabled == Some(false) || area.is_some() || wish.is_some() {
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
        self.drop_near(id);
        lock(&self.counts).remove(id);
        lock(&self.overviews).remove(id);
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
        if e.definition.cells.is_some() {
            let all = self.counted(&e.definition, v)?;
            let places = all.places(&e.definition, q)?;
            let ids = places.iter().take(q.limit).map(|p| &*p.id);
            let found = all.objects(&e.definition, ids)?;
            return Ok((found.into_iter().flatten().collect(), places.len() as u64));
        }
        let now = self.now();
        self.items(id).read(|c| items::query(c, v, q, now))
    }

    pub fn sightings(
        &self,
        id: &str,
        q: &Query,
        props: &[&str],
        f: &mut dyn FnMut(crate::Sighting),
    ) -> Result<()> {
        let e = self.entry(id)?;
        let shape = e.definition.shape;
        let Some(v) = e.row.current.filter(|_| shape != Shape::Raster) else {
            return Ok(());
        };
        let now = self.now();
        let read = |c: &rusqlite::Connection| items::sightings(c, v, q, props, now, f);
        self.items(id).read(read)
    }

    /// The sums of a version of cells, made once.
    fn overview(&self, d: &Definition, version: u64) -> Result<Arc<cells::Overview>> {
        let own = lock(&self.overviews)
            .entry(d.id.clone())
            .or_default()
            .clone();
        let mut own = lock(&own);
        if let Some((v, o)) = &*own
            && *v == version
        {
            return Ok(o.clone());
        }
        // The old one goes first: two are twice the memory.
        *own = None;
        let o = Arc::new(cells::Overview::of(d, &self.items(&d.id), version)?);
        *own = Some((version, o.clone()));
        Ok(o)
    }

    fn counted(&self, d: &Definition, version: u64) -> Result<cells::Counted> {
        Ok(cells::Counted {
            items: self.items(&d.id),
            version,
            overview: self.overview(d, version)?,
        })
    }

    pub fn cells(&self, id: &str) -> Result<Option<cells::Counted>> {
        let e = self.entry(id)?;
        if e.definition.cells.is_none() {
            return Err(Error::NotFound);
        }
        let current = e.row.current;
        current.map(|v| self.counted(&e.definition, v)).transpose()
    }

    /// Files of a download or an import that was broken off.
    fn clear_parts(&self) -> Result<()> {
        let dir = store::sources_dir(&self.dir);
        for e in std::fs::read_dir(&dir).map_err(anyhow::Error::new)? {
            let path = e.map_err(anyhow::Error::new)?.path();
            if path.extension().is_some_and(|e| e == "part") {
                std::fs::remove_file(&path).map_err(anyhow::Error::new)?;
            }
        }
        Ok(())
    }

    pub fn part(&self, id: &str, what: &str) -> Result<Part> {
        let path = store::sources_dir(&self.dir).join(format!("{id}-{what}.part"));
        let _ = std::fs::remove_file(&path);
        let file = store::create_private(&path)?;
        Ok(Part { path, file })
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
        if e.definition.cells.is_some() {
            return self.counted(&e.definition, v)?.places(&e.definition, q);
        }
        let now = self.now();
        self.items(id).read(|c| items::places(c, v, q, now))
    }

    pub fn objects_at(&self, id: &str, places: &[&Place]) -> Result<Vec<Option<crate::Object>>> {
        let e = self.entry(id)?;
        if e.definition.cells.is_some() {
            let v = e.row.current.ok_or(Error::NotFound)?;
            let all = self.counted(&e.definition, v)?;
            return all.objects(&e.definition, places.iter().map(|p| &*p.id));
        }
        let rows: Vec<i64> = places.iter().map(|p| p.row).collect();
        self.items(id).read(|c| items::at(c, &rows))
    }

    pub fn object(&self, id: &str, object: &str) -> Result<crate::Object> {
        let e = self.entry(id)?;
        let v = e.row.current.ok_or(Error::NotFound)?;
        if e.definition.shape == Shape::Raster {
            return Err(Error::NotFound);
        }
        if e.definition.cells.is_some() {
            let all = self.counted(&e.definition, v)?;
            let found = all.objects(&e.definition, std::iter::once(object))?.pop();
            return found.flatten().ok_or(Error::NotFound);
        }
        let now = self.now();
        self.items(id).read(|c| items::object(c, v, object, now))
    }

    /// Days of pictures, the newest first; of the same day the last version.
    /// With a place, only those that have a picture of it.
    pub fn days(&self, id: &str, place: Option<[f64; 2]>) -> Result<Vec<Day>> {
        let e = self.entry(id)?;
        if e.definition.raster.is_none() {
            return Err(Error::NotFound);
        }
        self.days_of(&e, place)
    }

    fn days_of(&self, e: &Entry, place: Option<[f64; 2]>) -> Result<Vec<Day>> {
        let (id, d) = (e.definition.id.as_str(), &e.definition);
        let Some(raster) = &d.raster else {
            return Ok(Vec::new());
        };
        let (mut all, rejected) = self
            .db
            .read(|c| Ok((central::versions(c, id)?, central::rejected(c, id)?)))?;
        all.retain(|v| !rejected.contains(&v.version) || Some(v.version) == e.row.current);
        let mut out: Vec<Day> = all
            .iter()
            .filter_map(|v| {
                Some(Day {
                    version: v.version,
                    at: v.observed?,
                    current: Some(v.version) == e.row.current,
                    tiles: v.objects,
                    view: v.view,
                    zoom: None,
                })
            })
            .collect();
        if let Some([lon, lat]) = place
            && !out.is_empty()
        {
            let at = WorldPoint::from_coord(Coord::from_degrees(lon, lat));
            let deepest = raster.deepest();
            // From above: the deepest one that is found stays.
            let tiles = (raster.min_zoom..=deepest).map(|z| TileId::containing(at, z));
            let ids: Vec<(u8, String)> = tiles
                .map(|t| (t.z, format!("{}/{}/{}", t.z, t.x, t.y)))
                .collect();
            self.items(id).read(|c| {
                for (z, tile) in &ids {
                    let spans = items::spans(c, tile)?;
                    for v in &mut out {
                        if spans.iter().any(|s| s.contains(&v.version)) {
                            v.zoom = Some(*z);
                        }
                    }
                }
                // A tile of the whole world is over every place; whether the
                // place was photographed only its own point tells.
                for v in &mut out {
                    let Some((z, tile)) = ids.iter().find(|(z, _)| Some(*z) == v.zoom) else {
                        continue;
                    };
                    let point = |w: u32| (u64::from(w) << (z + 8) >> 32) as usize % 256;
                    if let Some((body, "image/png")) = items::tile(c, v.version, tile)?
                        && crate::formats::wms::is_clear_at(&body, point(at.x), point(at.y))
                    {
                        v.zoom = None;
                    }
                }
                Ok(())
            })?;
            out.retain(|v| v.zoom.is_some());
        } else if place.is_none() && e.definition.request.is_none() {
            // A file has the zooms it has, not all that the source may have.
            self.items(id).read(|c| {
                for v in &mut out {
                    v.zoom = items::deepest(c, v.version, raster.deepest())?;
                }
                Ok(())
            })?;
        }
        out.sort_by_key(|v| std::cmp::Reverse((v.at, v.current, v.version)));
        out.dedup_by_key(|v| v.at);
        Ok(out)
    }

    /// A picture of a version. Of a source of places, the last one there is
    /// up to the day of the version.
    pub fn picture(
        &self,
        id: &str,
        version: u64,
        (z, x, y): (u8, u32, u32),
    ) -> Result<Option<Picture>> {
        let d = self.entry(id)?.definition;
        if d.shape != Shape::Raster {
            return Err(Error::NotFound);
        }
        let tile = format!("{z}/{x}/{y}");
        let asked = self.db.read(|c| central::version(c, id, version))?;
        let asked = asked.ok_or(Error::NotFound)?;
        let get = |v: u64| self.items(id).read(|c| items::tile(c, v, &tile));
        let made = |(bytes, media), at| Picture { bytes, media, at };
        if let Some(found) = get(version)? {
            return Ok(Some(made(found, asked.observed)));
        }
        let places = d.raster.is_some_and(|r| r.places);
        let Some(day) = asked.observed.filter(|_| places) else {
            return Ok(None);
        };
        let spans = self.items(id).read(|c| items::spans(c, &tile))?;
        if spans.is_empty() {
            return Ok(None);
        }
        let (all, rejected) = self
            .db
            .read(|c| Ok((central::versions(c, id)?, central::rejected(c, id)?)))?;
        let before = all
            .iter()
            .filter(|v| !rejected.contains(&v.version))
            .filter(|v| spans.iter().any(|s| s.contains(&v.version)))
            .filter_map(|v| Some((v.observed.filter(|t| *t <= day)?, v.version)))
            .max();
        let Some((at, v)) = before else {
            return Ok(None);
        };
        Ok(get(v)?.map(|found| made(found, Some(at))))
    }

    /// Numbers of a field in a box, see [`grid::field`].
    pub fn field(
        &self,
        id: &str,
        version: u64,
        (field, at): (&str, i64),
        bbox: [f64; 4],
        size: u16,
    ) -> Result<Option<Vec<u8>>> {
        let d = self.entry(id)?.definition;
        let g = d.grid.as_ref().ok_or(Error::NotFound)?;
        let f = g.fields.iter().find(|f| f.id == field);
        let f = f.ok_or(Error::NotFound)?;
        let [w, s, e, n] = bbox;
        let fits = bbox.iter().all(|v| v.is_finite())
            && (-180.0..=180.0).contains(&w)
            && w < e
            && e <= w + 360.0
            && -90.0 <= s
            && s < n
            && n <= 90.0
            && grid::FIELD_SIZES.contains(&size);
        if !fits {
            return Err(Error::Invalid("bbox, size".into()));
        }
        self.db
            .read(|c| central::version(c, id, version))?
            .ok_or(Error::NotFound)?;
        let parts = self.parts(id, version, (field, at), grid::parts_under(bbox, d.bbox))?;
        if parts.is_empty() {
            return Ok(None);
        }
        Ok(Some(grid::field(&parts, f, d.bbox, bbox, size)))
    }

    /// A package for a country has only some of them.
    fn parts(
        &self,
        id: &str,
        version: u64,
        (field, at): (&str, i64),
        numbers: Vec<usize>,
    ) -> Result<BTreeMap<usize, grid::Body>> {
        let mut out = BTreeMap::new();
        for n in numbers {
            let item = grid::item_id(field, at, n);
            if let Some((body, _)) = self.items(id).read(|c| items::tile(c, version, &item))? {
                let body = grid::Body::decode(&body);
                let body = body.ok_or_else(|| anyhow::anyhow!("a damaged field of {id}"))?;
                out.insert(n, body);
            }
        }
        Ok(out)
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
        let numbers = match g.now.as_ref().filter(|_| layer.smooth) {
            Some(now) => grid::parts_beside(of, now.step),
            None => grid::parts(of).into_iter().map(|p| p.0).collect(),
        };
        let parts = self.parts(id, version, (&layer.field, at), numbers)?;
        if parts.is_empty() {
            return Ok(None);
        }
        let picture = grid::tile(&parts, layer, d.bbox, (z, x, y));
        Ok(Some((picture, "image/png")))
    }

    pub fn forecast(&self, id: &str, at: [f64; 2]) -> Result<crate::Forecast> {
        let one = self.forecasts(id, &[at], |_, _| true)?.pop().flatten();
        one.ok_or(Error::NotFound)
    }

    /// For many points at once: what they share is read and unpacked once.
    /// `need`: which fields, and of which time. `None` for a point outside.
    pub fn forecasts(
        &self,
        id: &str,
        points: &[[f64; 2]],
        need: impl Fn(&str, i64) -> bool,
    ) -> Result<Vec<Option<crate::Forecast>>> {
        let e = self.entry(id)?;
        let v = e.row.current.ok_or(Error::NotFound)?;
        if e.definition.grid.is_none() {
            return Err(Error::NotFound);
        }
        let [w, s, east, n] = e.definition.bbox;
        let mut parts: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, at) in points.iter().enumerate() {
            if (w..=east).contains(&at[0]) && (s..=n).contains(&at[1]) {
                parts
                    .entry(grid::part_of(at[0], at[1]))
                    .or_default()
                    .push(i);
            }
        }
        let ids = self.items(id).read(|c| items::ids(c, v))?;
        let mut out = vec![None; points.len()];
        for (part, mine) in parts {
            let bodies = self.items(id).read(|c| {
                let mut out = Vec::new();
                for id in &ids {
                    let of = grid::parse_id(id);
                    if of.is_some_and(|(field, at, p)| p == part && need(field, at))
                        && let Some((body, _)) = items::tile(c, v, id)?
                    {
                        out.push((id.clone(), body));
                    }
                }
                Ok(out)
            })?;
            let at: Vec<_> = mine.iter().map(|i| points[*i]).collect();
            for (i, f) in mine
                .into_iter()
                .zip(grid::forecasts(&e.definition, &at, &bodies))
            {
                out[i] = Some(f);
            }
        }
        Ok(out)
    }
}

/// A large file while it is worked on; it goes with this.
pub struct Part {
    pub path: PathBuf,
    pub file: File,
}

impl Drop for Part {
    fn drop(&mut self) {
        if let Err(e) = std::fs::remove_file(&self.path) {
            tracing::warn!("{} stays on the disk: {e}", self.path.display());
        }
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
