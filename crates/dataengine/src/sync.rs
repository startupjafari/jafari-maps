//! A run: requests, reading, the check, a new version. And who starts runs.

use crate::definition::check::{MAX_BYTES, seconds};
use crate::definition::{self, Definition, Request, Territories};
use crate::engine::{Core, Entry, json};
use crate::formats::{self, FormatError, Limits, wms};
use crate::model::{Object, Run, RunState, Shape, TestReport};
use crate::net::{self, Get, NetError, Reply};
use crate::quality::{self, Dropped};
use crate::store::central::{self, From as Origin, Stored};
use crate::store::items::Item;
use crate::store::{error_code, lock};
use crate::{Error, Result};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

/// What the engine needs from the network; tests have their own.
pub trait Fetch: Send + Sync {
    fn get(&self, get: &Get) -> Result<Reply, NetError>;
    /// A large answer into an empty file; its length.
    fn download(&self, get: &Get, file: &mut std::fs::File) -> Result<u64, NetError>;
}

impl Fetch for net::Client {
    fn get(&self, get: &Get) -> Result<Reply, NetError> {
        net::Client::get(self, get)
    }
    fn download(&self, get: &Get, file: &mut std::fs::File) -> Result<u64, NetError> {
        self.download_with(get, file, 0, &mut |_| {})
    }
}

mod model;

pub use model::Wish;
use model::wanted;

pub const WORKERS: usize = 4;
const HOUR: u64 = 3600;
/// The most a server may ask us to wait.
const PAUSE: u64 = 7 * 24 * HOUR;

#[derive(Default)]
pub struct Scheduler {
    /// Sources with their waiting runs.
    queue: VecDeque<Waiting>,
    running: HashMap<String, Arc<AtomicBool>>,
    stopping: bool,
    /// Grows with every change: a thread that was looking looks again.
    epoch: u64,
}

/// A source, its run and the day it asks for if it is not the usual one.
type Waiting = (String, i64, Option<i64>);

/// What a thread does now.
enum Next {
    Run(Waiting, Arc<AtomicBool>),
    /// For so long.
    Nothing(Duration),
}

/// Why a run ended without a version.
struct Failure {
    /// `None`: cancelled.
    code: Option<String>,
    /// Not earlier than after so many seconds.
    pause: Option<u64>,
}

impl Failure {
    fn new(code: impl Into<String>) -> Self {
        Self {
            code: Some(code.into()),
            pause: None,
        }
    }
    const CANCELLED: Self = Self {
        code: None,
        pause: None,
    };
}

impl From<NetError> for Failure {
    fn from(e: NetError) -> Self {
        match e {
            NetError::Cancelled => Self::CANCELLED,
            NetError::RetryLater { after, .. } => Self {
                code: Some(e.code()),
                pause: Some(after.as_secs().clamp(1, PAUSE)),
            },
            e => Self::new(e.code()),
        }
    }
}

impl From<FormatError> for Failure {
    fn from(e: FormatError) -> Self {
        match e {
            FormatError::Cancelled => Self::CANCELLED,
            e => {
                tracing::debug!("data engine: {e}");
                Self::new(e.code())
            }
        }
    }
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        match e {
            Error::Cancelled => Self::CANCELLED,
            Error::Blocked(why) => Self::new(why),
            Error::NotFound => Self::new("removed"),
            Error::Net(e) => e.into(),
            Error::Other(e) => {
                tracing::error!("data engine: {e:#}");
                Self::new(error_code(&e))
            }
            _ => Self::new("internal"),
        }
    }
}

/// From the last answers, for conditional requests.
#[derive(Serialize, Deserialize)]
struct Validators {
    /// Of the description and the program: another reading of the same answer
    /// is another result.
    made_by: String,
    urls: Vec<(Option<String>, Option<String>)>,
}

fn made_by(d: &Definition) -> Result<String> {
    let mut h = blake3::Hasher::new();
    h.update(env!("CARGO_PKG_VERSION").as_bytes());
    h.update(json(d)?.as_bytes());
    Ok(h.finalize().to_hex().to_string())
}

#[derive(Default)]
struct Got {
    objects: Vec<Object>,
    tiles: Vec<Item>,
    read: u64,
    bytes: u64,
    dropped: Dropped,
    not_modified: bool,
    validators: Option<String>,
    /// Of pictures; objects have their own.
    observed: Option<i64>,
    /// How many are in the tiles, if they are blocks.
    cells: Option<u64>,
}

/// Everything the requests of one run have in common.
pub(crate) struct Job<'a> {
    pub core: &'a Core,
    pub d: &'a Definition,
    pub r: &'a Request,
    pub key: Option<Zeroizing<String>>,
    pub now: i64,
    /// The pictures of this day.
    pub day: Option<i64>,
    pub cancel: Arc<AtomicBool>,
}

pub(crate) fn percent(s: &str) -> Zeroizing<String> {
    let mut out = Zeroizing::new(String::with_capacity(s.len() * 3));
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b.into());
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl Job<'_> {
    pub fn window_of(r: &Request) -> i64 {
        r.window.as_deref().and_then(seconds).unwrap_or(0) as i64
    }

    fn window(&self) -> i64 {
        Self::window_of(self.r)
    }

    /// Of pictures: the one that is asked for, or the only one there is.
    fn day(&self) -> Option<i64> {
        let raster = self.d.raster.as_ref();
        self.day.or_else(|| raster?.fixed_day())
    }

    pub fn url(&self, template: &str) -> String {
        let [w, s, e, n] = self.d.bbox;
        let since = jiff::Timestamp::from_second(self.now - self.window())
            .map(|t| t.to_string())
            .unwrap_or_default();
        let mut u = template
            .replace("{west}", &w.to_string())
            .replace("{south}", &s.to_string())
            .replace("{east}", &e.to_string())
            .replace("{north}", &n.to_string())
            .replace("{since}", &since)
            .replace(
                "{day}",
                &match self.day() {
                    Some(day) => crate::time::date(day),
                    None => since.get(..10).unwrap_or_default().to_owned(),
                },
            );
        // Last: braces inside a key are not ours. They are escaped anyway.
        if let Some(k) = &self.key {
            u = u.replace("{key}", &percent(k));
        }
        u
    }

    pub fn get(&self, url: String, old: Option<&(Option<String>, Option<String>)>) -> Get {
        let headers = self.r.headers.iter();
        Get {
            url,
            headers: headers.map(|(k, v)| (k.clone(), v.clone())).collect(),
            key: self.r.key_header.clone().zip(self.key.clone()),
            internal: self.d.internal,
            contact: self.r.needs_contact,
            max_bytes: self.r.max_bytes.unwrap_or(MAX_BYTES),
            etag: old.and_then(|o| o.0.clone()),
            last_modified: old.and_then(|o| o.1.clone()),
            timeout: Some(Duration::from_secs(if self.is_reference() {
                300
            } else {
                120
            })),
            cancel: Some(self.cancel.clone()),
            range: None,
            once: false,
            listen: self.r.listen.as_ref().map(|l| net::Listen {
                topic: l.topic.clone(),
                time: Duration::from_secs(seconds(&l.time).unwrap_or(1)),
            }),
            json: None,
            form: None,
        }
    }

    fn fetch(&self, get: &Get) -> Result<Reply, Failure> {
        if self.cancel.load(Relaxed) {
            return Err(Failure::CANCELLED);
        }
        let mut answer = self.core.fetch.get(get);
        // The archives of science stand on servers where one connection is a
        // hundred times slower than the next one.
        for _ in 0..PATIENCE {
            let slow = matches!(answer, Err(NetError::Timeout)) && self.is_reference();
            if !slow || self.cancel.load(Relaxed) {
                break;
            }
            answer = self.core.fetch.get(get);
        }
        Ok(answer?)
    }

    fn is_reference(&self) -> bool {
        self.d.kind == crate::definition::Kind::Reference
    }

    /// Reads the answer of the address with this number.
    fn read(&self, n: usize, bytes: &[u8]) -> Result<formats::Read, Failure> {
        let _flag = net::Cancelling::new(Some(self.cancel.clone()));
        Ok(match self.d.statistics {
            Some(_) => crate::statistics::read(self.d, n, bytes)?,
            None => read(self.r.format, bytes, self.d)?,
        })
    }

    fn download(&self, old: Option<&str>) -> Result<Got, Failure> {
        if self.d.raster.is_some() {
            return self.pyramid();
        }
        if let Some(g) = &self.d.grid {
            return match &g.now {
                Some(n) => self.nowcast(g, n, old),
                None => self.model(g, old),
            };
        }
        if let Some(c) = &self.d.cells {
            return self.cells(c, old);
        }
        let mut got = Got::default();
        let mut all = Reader::default();
        if self.r.format.together() {
            all.add(self.together(&mut got)?, &mut got)?;
            got.objects = self.locate(all.records, &mut got.dropped)?;
            return Ok(got);
        }
        // A page or a moving time is another address every time.
        let steady = self.r.paging.is_none() && !self.r.urls.iter().any(|u| definition::moves(u));
        if steady {
            let made_by = made_by(self.d)?;
            let old: Option<Validators> = old
                .and_then(|t| serde_json::from_str(t).ok())
                .filter(|v: &Validators| v.made_by == made_by && v.urls.len() == self.r.urls.len());
            let old = |i: usize| old.as_ref().map(|v| &v.urls[i]);
            let mut fresh = Validators {
                made_by,
                urls: Vec::new(),
            };
            let mut replies = Vec::new();
            for (i, u) in self.r.urls.iter().enumerate() {
                let mut r = self.fetch(&self.get(self.url(u), old(i)))?;
                got.bytes += r.transferred;
                fresh.urls.push((r.etag.take(), r.last_modified.take()));
                // Read at once: the answers are not kept together.
                replies.push(if r.not_modified {
                    None
                } else {
                    Some(self.read(i, &r.bytes)?)
                });
                // The parsed ones are, so all together have one limit.
                let read = replies.iter().flatten().map(|r| r.records.len());
                if read.sum::<usize>() > quality::MAX_OBJECTS {
                    return Err(Failure::new("too_many_records"));
                }
            }
            if replies.iter().all(Option::is_none) {
                got.not_modified = true;
                return Ok(got);
            }
            for (i, reply) in replies.into_iter().enumerate() {
                let read = match reply {
                    Some(r) => r,
                    // Its neighbour has changed: this one is needed whole too.
                    None => {
                        let mut r = self.fetch(&self.get(self.url(&self.r.urls[i]), None))?;
                        got.bytes += r.transferred;
                        fresh.urls[i] = (r.etag.take(), r.last_modified.take());
                        self.read(i, &r.bytes)?
                    }
                };
                all.add(read, &mut got)?;
            }
            if self.d.statistics.is_some() {
                all.records = crate::statistics::join(all.records);
            }
            if fresh.urls.iter().all(|u| u.0.is_some() || u.1.is_some()) {
                got.validators = serde_json::to_string(&fresh).ok();
            }
        } else {
            for u in &self.r.urls {
                self.pages(u, &mut all, &mut got)?;
            }
        }
        got.objects = self.locate(all.records, &mut got.dropped)?;
        Ok(got)
    }

    /// All addresses as one answer.
    fn together(&self, got: &mut Got) -> Result<formats::Read, Failure> {
        let mut data = Vec::new();
        let mut failed = None;
        let (mut none, most) = (0, self.r.max_bytes.unwrap_or(MAX_BYTES));
        for u in &self.r.urls {
            match self.fetch(&self.get(self.url(u), None)) {
                Ok(r) => {
                    got.bytes += r.transferred;
                    data.push(formats::NEXT);
                    data.extend_from_slice(&r.bytes);
                }
                // This place for a bulletin is not in use.
                Err(f) if f.code.as_deref() == Some("http_404") => none += 1,
                // Cameras of one service do not wait for those of another. A
                // storm may be behind the address that fails.
                Err(f)
                    if self.r.format == definition::Format::Cameras
                        && !self.cancel.load(Relaxed) =>
                {
                    none += 1;
                    failed = Some(f);
                }
                Err(f) => return Err(f),
            }
            if data.len() as u64 > most {
                return Err(Failure::new("too_large"));
            }
        }
        if none == self.r.urls.len() {
            return Err(failed.unwrap_or(Failure::new("http_404")));
        }
        self.read(0, &data)
    }

    /// The validators of a large file, asked for by its first bytes; none if
    /// the server does not give parts.
    fn head(&self, url: &str) -> Result<(u64, Option<String>, Option<String>), Failure> {
        let get = Get {
            range: Some((0, 0)),
            ..self.get(url.to_owned(), None)
        };
        match self.fetch(&get) {
            Ok(r) => Ok((r.transferred, r.etag, r.last_modified)),
            Err(f) if f.code.as_deref() == Some("damaged_answer") => Ok((0, None, None)),
            Err(f) => Err(f),
        }
    }

    /// The file is larger than the memory: it goes to the disk and from there.
    fn cells(&self, c: &definition::Cells, old: Option<&str>) -> Result<Got, Failure> {
        let url = self.r.urls.first().ok_or(Failure::new("bad_mapping"))?;
        let url = self.url(url);
        let (bytes, etag, modified) = self.head(&url)?;
        let fresh = Validators {
            made_by: made_by(self.d)?,
            urls: vec![(etag, modified)],
        };
        let known = fresh.urls[0].0.is_some() || fresh.urls[0].1.is_some();
        let old: Option<Validators> = old.and_then(|t| serde_json::from_str(t).ok());
        if known && old.is_some_and(|o| o.made_by == fresh.made_by && o.urls == fresh.urls) {
            return Ok(Got {
                bytes,
                not_modified: true,
                ..Got::default()
            });
        }
        let mut part = self.core.part(&self.d.id, "download")?;
        let get = Get {
            max_bytes: crate::cells::MAX_FILE,
            // Only a connection that stands still ends it.
            timeout: None,
            etag: fresh.urls[0].0.clone(),
            ..self.get(url, None)
        };
        let bytes = bytes + self.core.fetch.download(&get, &mut part.file)?;
        let _flag = net::Cancelling::new(Some(self.cancel.clone()));
        let mut got = self.core.blocks(self.d, c, &mut part.file, &part.path)?;
        got.bytes = bytes;
        got.validators = known.then(|| serde_json::to_string(&fresh).ok()).flatten();
        Ok(got)
    }

    fn pages(&self, template: &str, all: &mut Reader, got: &mut Got) -> Result<(), Failure> {
        let url = self.url(template);
        let mut last = None;
        for n in 0..self.r.paging.as_ref().map_or(1, |p| p.max_pages) {
            let url = match &self.r.paging {
                Some(p) => formats::page_url(&url, p, n),
                None => url.clone(),
            };
            let r = self.fetch(&self.get(url, None))?;
            got.bytes += r.transferred;
            let hash = blake3::hash(&r.bytes);
            // A server that does not know the parameter repeats itself.
            if last.replace(hash) == Some(hash) {
                return Ok(());
            }
            let read = {
                let _flag = net::Cancelling::new(Some(self.cancel.clone()));
                read(self.r.format, &r.bytes, self.d)?
            };
            let records = read.read;
            all.add(read, got)?;
            // An offset steps by the size of a page: a short one is the last.
            let step = self.r.paging.as_ref().map_or(0, |p| u64::from(p.step));
            if records == 0 || step == 0 || step > 1 && records < step {
                return Ok(());
            }
        }
        // Showing a part as if it were everything would be wrong.
        Err(Failure::new("too_many_pages"))
    }

    fn pyramid(&self) -> Result<Got, Failure> {
        let mut got = Got::default();
        let (Some(raster), Some(base)) = (&self.d.raster, self.r.urls.first()) else {
            return Err(Failure::new("bad_mapping"));
        };
        // Pictures of a time we ask for. A window of whole days means pictures
        // of days: the hour of the request says nothing.
        if let Some(day) = self.day() {
            got.observed = Some(day);
        } else if definition::moves(base) {
            let since = self.now - self.window();
            let whole = self.window() % 86400 == 0;
            got.observed = Some(since - if whole { since.rem_euclid(86400) } else { 0 });
        }
        let base = self.url(base);
        for (z, x, y) in wms::tiles(raster, self.d.bbox)? {
            let get = self.get(wms::tile_url(&base, raster, z, x, y), None);
            if self.cancel.load(Relaxed) {
                return Err(Failure::CANCELLED);
            }
            let mut answer = self.core.fetch.get(&get);
            // One bad moment of a service must not cost hundreds of pictures.
            for _ in 0..2 {
                let refused = |r: &Reply| wms::check_tile(&r.bytes).is_err();
                if answer.as_ref().is_ok_and(refused) && !self.cancel.load(Relaxed) {
                    answer = self.core.fetch.get(&get);
                }
            }
            let r = match answer {
                // A set of tiles has none where there is nothing to show.
                Err(NetError::Http(404 | 204)) if base.contains("{z}") => {
                    quality::count(&mut got.dropped, "no_tile", 1);
                    continue;
                }
                r => r?,
            };
            let media = wms::check_tile(&r.bytes)?;
            got.bytes += r.transferred;
            got.read += 1;
            // Days of a place are those one can see it on.
            if raster.places && wms::check_whole(&r.bytes)?.1 {
                quality::count(&mut got.dropped, "empty", 1);
                continue;
            }
            if got.tiles.iter().map(|t| t.body.len()).sum::<usize>() + r.bytes.len()
                > MAX_BYTES as usize
            {
                return Err(Failure::new("too_large"));
            }
            got.tiles.extend(Item::tile((z, x, y), media, r.bytes));
        }
        if got.tiles.is_empty() {
            return Err(Failure::new("nothing_readable"));
        }
        Ok(got)
    }

    /// Finds addresses; without a certain match there is no object.
    fn locate(
        &self,
        records: Vec<formats::Record>,
        dropped: &mut Dropped,
    ) -> Result<Vec<Object>, Failure> {
        let mut out = Vec::with_capacity(records.len());
        for mut r in records {
            if let Some(a) = &r.address {
                if self.cancel.load(Relaxed) {
                    return Err(Failure::CANCELLED);
                }
                match self.core.geocoder.as_ref().and_then(|g| g.locate(a)) {
                    Some(p) => r.object.geometry = Shape::Point(p),
                    None => {
                        quality::count(dropped, "not_geocoded", 1);
                        continue;
                    }
                }
            }
            out.push(r.object);
        }
        Ok(out)
    }
}

/// Joins answers: of one place only the newest record stays.
#[derive(Default)]
struct Reader {
    records: Vec<formats::Record>,
    latest: HashMap<String, usize>,
}

impl Reader {
    fn add(&mut self, read: formats::Read, got: &mut Got) -> Result<(), Failure> {
        got.read += read.read;
        for (why, n) in &read.dropped {
            quality::count(&mut got.dropped, why, *n);
        }
        if self.records.len() + read.records.len() > quality::MAX_OBJECTS {
            return Err(Failure::new("too_many_records"));
        }
        for r in read.records {
            if let Some(l) = &r.latest {
                if let Some(&at) = self.latest.get(l) {
                    if r.object.observed > self.records[at].object.observed {
                        self.records[at] = r;
                    }
                    quality::count(&mut got.dropped, "superseded", 1);
                    continue;
                }
                self.latest.insert(l.clone(), self.records.len());
            }
            self.records.push(r);
        }
        Ok(())
    }
}

/// What is outside the area does not take memory.
fn read(
    format: crate::definition::Format,
    data: &[u8],
    d: &Definition,
) -> Result<formats::Read, FormatError> {
    let usual = Limits::default();
    let most = d.request.as_ref().and_then(|r| r.max_bytes);
    let limits = Limits {
        area: Some(d.bbox),
        // A table of text is packed to a third.
        bytes: usual.bytes.max(3 * most.unwrap_or(0)),
        ..usual
    };
    formats::read_within(format, data, &d.mapping, &limits)
}

fn newest(objects: &[Object]) -> Option<i64> {
    objects.iter().filter_map(|o| o.observed).max()
}

/// All that came is broken: the source has another format now, it is not empty.
fn all_bad(read: u64, dropped: &Dropped) -> bool {
    let fine = [
        "filtered",
        "superseded",
        "outside",
        "expired",
        "duplicate",
        "not_geocoded",
    ];
    let bad = dropped.iter().filter(|(k, _)| !fine.contains(&k.as_str()));
    read > 0 && bad.map(|(_, n)| n).sum::<u64>() >= read
}

/// New content of a source, checked.
pub struct Content {
    pub objects: Vec<Object>,
    pub tiles: Vec<Item>,
    /// How many are in the tiles, if they are blocks.
    pub cells: Option<u64>,
    /// Of the newest object or of the pictures.
    pub observed: Option<i64>,
    pub validators: Option<String>,
    pub from: Origin,
    /// The pictures of a day somebody asked for: older than the current ones,
    /// they do not take their place.
    pub asked: bool,
}

/// Attempts more for a large file that came too slowly.
const PATIENCE: usize = 5;
/// A day may be asked for so soon after another run.
const BETWEEN: i64 = 60;

impl Core {
    /// Takes the only place for a run of this source.
    fn begin(&self, id: &str) -> Result<Arc<AtomicBool>> {
        let mut s = lock(&self.sched);
        if s.stopping || s.running.contains_key(id) || waits(&s, id) {
            return Err(Error::Busy);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        s.running.insert(id.into(), cancel.clone());
        Ok(cancel)
    }

    fn end(&self, id: &str) {
        lock(&self.sched).running.remove(id);
        self.changed();
    }

    /// Something the scheduler looks at has changed.
    pub fn changed(&self) {
        lock(&self.sched).epoch += 1;
        self.wake.notify_all();
    }

    /// Whether a request may be made now, whoever wants it.
    fn may_run(&self, e: &Entry) -> Result<()> {
        if let Some(why) = self.blocked(e) {
            return Err(Error::Blocked(why));
        }
        if e.definition.request.is_none() || e.definition.live.is_some() {
            return Err(Error::Blocked("no_request"));
        }
        if self.earliest(e) > self.now() {
            return Err(Error::Blocked("too_soon"));
        }
        Ok(())
    }

    fn earliest(&self, e: &Entry) -> i64 {
        let least = |t: i64| {
            // After the clock was set back the last request is in the future.
            t.min(self.now()).saturating_add(e.at_least() as i64)
        };
        let asked = e.row.attempted.map_or(i64::MIN, least);
        asked.max(e.row.not_before.unwrap_or(i64::MIN))
    }

    /// When the scheduler wants the next run.
    pub fn next_run(&self, e: &Entry) -> i64 {
        // Steady for a source, different between sources and installations.
        let seed = (&e.definition.id, self.opened, e.row.attempted);
        let hash = blake3::hash(format!("{seed:?}").as_bytes());
        let random = u64::from(u32::from_le_bytes(
            hash.as_bytes()[..4].try_into().expect("four"),
        ));
        let Some(last) = e.row.attempted else {
            return self.earliest(e).max(self.opened + (random % 10) as i64);
        };
        let wait = match e.row.failures {
            0 => e.every(),
            n => (60u64 << (n - 1).min(20)).min((6 * HOUR).max(e.at_least())),
        };
        let spread = random % (wait / 10).clamp(1, 300);
        // Another area: as soon as the source may be asked.
        if e.row.resized && e.row.failures == 0 {
            return self.earliest(e);
        }
        let next = last.min(self.now()).saturating_add((wait + spread) as i64);
        next.max(self.earliest(e))
    }

    /// The usual pause between runs is not for a day of the past: people ask
    /// for a few, one after another.
    fn may_ask(&self, e: &Entry, day: &str) -> Result<i64> {
        let d = &e.definition;
        let bad = |s: &str| Err(Error::Invalid(s.into()));
        let has_days = |r: &Request| r.urls.first().is_some_and(|u| u.contains("{day}"));
        let raster = d.raster.as_ref();
        let Some(raster) = raster.filter(|_| d.request.as_ref().is_some_and(has_days)) else {
            return bad("day: the source has no pictures by days");
        };
        let Some(at) = crate::time::day(day) else {
            return bad("day: a date like 2026-08-01");
        };
        if at > self.now() || raster.first_day().is_some_and(|f| at < f) {
            return bad("day: the source has no pictures of it");
        }
        if let Some(why) = self.blocked(e) {
            return Err(Error::Blocked(why));
        }
        let id = d.id.as_str();
        let last = self.db.read(|c| central::runs(c, id, 1))?.pop();
        let last = last.map_or(i64::MIN, |r| {
            r.started.min(self.now()).saturating_add(BETWEEN)
        });
        if last.max(e.row.not_before.unwrap_or(i64::MIN)) > self.now() {
            return Err(Error::Blocked("too_soon"));
        }
        Ok(at)
    }

    /// Whether this may run, and the day if there is one.
    fn allowed(&self, e: &Entry, day: Option<&str>) -> Result<Option<i64>> {
        match day {
            Some(day) => self.may_ask(e, day).map(Some),
            None => self.may_run(e).map(|()| None),
        }
    }

    pub fn sync(&self, id: &str, cause: &str, day: Option<&str>) -> Result<Run> {
        let e = self.entry(id)?;
        let cancel = self.begin(id)?;
        let run = self
            .allowed(&e, day)
            .and_then(|day| Ok((self.new_run(id, cause, RunState::Running)?, day)));
        match run {
            Ok((run, day)) => {
                let out = self.execute(id, run, day, cancel);
                self.end(id);
                out
            }
            Err(e) => {
                self.end(id);
                Err(e)
            }
        }
    }

    fn new_run(&self, id: &str, cause: &str, s: RunState) -> Result<i64> {
        let now = self.now();
        self.db.write(|c| {
            self.ensure(c, id)?;
            central::add_run(c, id, cause, s, now)
        })
    }

    pub fn request_sync(&self, id: &str, day: Option<&str>) -> Result<()> {
        let day = self.allowed(&self.entry(id)?, day)?;
        let mut s = lock(&self.sched);
        if s.stopping || s.running.contains_key(id) || waits(&s, id) {
            return Err(Error::Busy);
        }
        let run = self.new_run(id, "manual", RunState::Queued)?;
        s.queue.push_back((id.into(), run, day));
        s.epoch += 1;
        self.wake.notify_all();
        Ok(())
    }

    pub fn cancel(&self, id: &str) -> Result<()> {
        let queued = {
            let mut s = lock(&self.sched);
            if let Some(c) = s.running.get(id) {
                c.store(true, Relaxed);
            }
            let at = s.queue.iter().position(|q| q.0 == id);
            at.and_then(|i| s.queue.remove(i))
        };
        match queued {
            Some((_, run, _)) => self.drop_queued(run),
            None => Ok(()),
        }
    }

    fn drop_queued(&self, run: i64) -> Result<()> {
        let now = self.now();
        self.db.write(|c| {
            c.execute(
                "UPDATE runs SET state = 'cancelled', finished = ?2 WHERE id = ?1",
                [run, now],
            )?;
            Ok(())
        })
    }

    /// Does the run and writes down how it ended.
    fn execute(
        &self,
        id: &str,
        run: i64,
        day: Option<i64>,
        cancel: Arc<AtomicBool>,
    ) -> Result<Run> {
        let started = self.now();
        self.db.write(|c| {
            central::start_run(c, run, started)?;
            // The schedule does not know about days of the past.
            if day.is_some() {
                return Ok(());
            }
            c.execute(
                "UPDATE sources SET attempted = ?2, not_before = NULL WHERE id = ?1",
                rusqlite::params![id, started],
            )?;
            Ok(())
        })?;
        let mut r = Run {
            id: run,
            state: RunState::Running,
            cause: String::new(),
            started,
            finished: None,
            bytes: 0,
            read: 0,
            dropped: Dropped::new(),
            added: 0,
            changed: 0,
            removed: 0,
            version: None,
            error: None,
        };
        // Answers of strangers are parsed inside.
        let done = catch_unwind(AssertUnwindSafe(|| self.attempt(id, &mut r, day, cancel)))
            .unwrap_or_else(|_| Err(Failure::new("internal")));
        if let Err(f) = done {
            r.finished = Some(self.now());
            r.state = match f.code {
                Some(_) => RunState::Failed,
                None => RunState::Cancelled,
            };
            r.error = f.code;
            tracing::warn!(source = id, code = r.error, "no new data");
            let usual = day.is_none();
            let stopped = usual && r.state == RunState::Cancelled && lock(&self.sched).stopping;
            let later = f.pause.map(|p| self.now().saturating_add(p as i64));
            self.db.write(|c| {
                central::finish_run(c, &r)?;
                c.execute(
                    "UPDATE sources SET failures = failures + ?2, not_before = ?3 WHERE id = ?1",
                    rusqlite::params![id, usual && r.error.is_some(), later],
                )?;
                if stopped {
                    central::cut_short(c, id, run, self.now())?;
                }
                Ok(())
            })?;
        }
        let all = self.db.read(|c| central::runs(c, id, 100))?;
        // Gone together with a source removed meanwhile.
        all.into_iter().find(|x| x.id == run).ok_or(Error::NotFound)
    }

    fn attempt(
        &self,
        id: &str,
        r: &mut Run,
        day: Option<i64>,
        cancel: Arc<AtomicBool>,
    ) -> Result<(), Failure> {
        let e = self.entry(id)?;
        let of = wanted(&e.definition, e.row.wish);
        // A setting may have changed while the run was in the queue.
        if let Some(why) = self.blocked(&e) {
            return Err(Failure::new(why));
        }
        let job = Job {
            core: self,
            d: &of,
            r: e.definition
                .request
                .as_ref()
                .ok_or(Failure::new("no_request"))?,
            key: self.key(&e).map_err(|_| Failure::new("key"))?,
            now: self.now(),
            day,
            cancel: cancel.clone(),
        };
        let old = e
            .row
            .validators
            .as_deref()
            .filter(|_| e.row.current.is_some());
        let mut got = job.download(old)?;
        (r.bytes, r.read) = (got.bytes, got.read);
        r.dropped = std::mem::take(&mut got.dropped);
        if got.not_modified {
            return Ok(self.not_modified(id, r)?);
        }
        let objects = quality::filter(&e.definition, got.objects, self.now(), &mut r.dropped);
        if objects.is_empty() && got.tiles.is_empty() && all_bad(got.read, &r.dropped) {
            return Err(Failure::new("nothing_readable"));
        }
        let content = Content {
            observed: got.observed.or_else(|| newest(&objects)),
            objects,
            tiles: got.tiles,
            cells: got.cells,
            validators: got.validators,
            from: Origin::Network,
            asked: day.is_some(),
        };
        Ok(self.install(id, &e.definition, content, r, Some(&cancel))?)
    }

    fn not_modified(&self, id: &str, r: &mut Run) -> Result<()> {
        let now = self.now();
        r.finished = Some(now);
        r.state = RunState::Unchanged;
        self.db.write(|c| {
            // The validators may have gone while we were asking.
            let s = central::source(c, id)?.ok_or(Error::NotFound)?;
            r.version = s.current;
            if let Some(v) = s.current.filter(|_| s.validators.is_some()) {
                central::touch(c, id, v, now, None, Origin::Network)?;
            }
            c.execute("UPDATE sources SET failures = 0 WHERE id = ?1", [id])?;
            central::finish_run(c, r)
        })
    }

    /// Compares content with what is there and makes a version of it.
    pub fn install(
        &self,
        id: &str,
        d: &Definition,
        new: Content,
        r: &mut Run,
        cancel: Option<&AtomicBool>,
    ) -> Result<()> {
        let items = self.items(id);
        let _w = items.writing();
        let cancelled = || cancel.is_some_and(|c| c.load(Relaxed));
        // After the lock: whoever removed or changed the source has set it.
        if cancelled() {
            return Err(Error::Cancelled);
        }
        let (current, all) = self
            .db
            .read(|c| Ok((central::current(c, id)?, central::versions(c, id)?)))?;
        let newest = all.first().map_or(0, |v| v.version);
        let n = newest + 1;
        let mut stage = items.stage(current.as_ref().map(|c| c.version), newest, n, None)?;
        for o in &new.objects {
            stage.put(&Item::object(o))?;
        }
        for t in &new.tiles {
            stage.put(t)?;
        }
        let (changes, objects, digest) = stage.finish()?;
        let objects = new.cells.unwrap_or(objects);
        let now = self.now();
        // Another day stands on the map and stays there.
        let past = current.as_ref();
        let past = past.is_some_and(|c| new.asked && c.observed > new.observed);
        central::put_changes(r, changes);
        r.finished = Some(now);
        let stored = Stored {
            version: n,
            created: now,
            observed: new.observed,
            fetched: now,
            objects,
            digest,
            local: false,
            area: None,
            view: None,
        };

        let same = |v: &&Stored| v.digest == stored.digest && v.observed == stored.observed;
        if past && let Some(v) = all.iter().find(same) {
            drop(stage);
            r.state = RunState::Unchanged;
            r.version = Some(v.version);
            return self.db.write(|tx| central::finish_run(tx, r));
        }
        if !past && let Some(c) = current.as_ref().filter(|c| c.digest == stored.digest) {
            drop(stage);
            r.state = RunState::Unchanged;
            r.version = Some(c.version);
            return self.db.write(|tx| {
                central::touch(tx, id, c.version, now, new.observed, new.from)?;
                central::switch(tx, id, None, new.validators.as_deref())?;
                succeed(tx, id, r)
            });
        }

        let before = current.as_ref().map_or(0, |c| c.objects);
        let resized = self.db.read(|c| central::source(c, id))?;
        let resized = resized.is_some_and(|s| s.resized);
        if new.from == Origin::Network
            && !resized
            && !new.asked
            && quality::fell(d, before, objects)
        {
            // Kept, but not installed: the administrator switches to it if the
            // source is right.
            r.state = RunState::Rejected;
            r.error = Some("sharp_drop".into());
            let same = all.iter().find(|v| v.digest == stored.digest);
            r.version = Some(same.map_or(n, |v| v.version));
            let known = same.is_some();
            if !known {
                stage.commit()?;
            }
            let oldest = self.db.write(|tx| {
                if !known {
                    central::add_version(tx, id, &stored, new.from)?;
                }
                succeed(tx, id, r)?;
                central::prune(tx, id, self.kept(d))
            })?;
            return self.forget(id, oldest);
        }

        if cancelled() {
            return Err(Error::Cancelled);
        }
        stage.commit()?;
        r.state = RunState::Done;
        r.version = Some(n);
        let oldest = self.db.write(|tx| {
            self.ensure(tx, id)?;
            central::add_version(tx, id, &stored, new.from)?;
            if past {
                central::finish_run(tx, r)?;
            } else {
                central::switch(tx, id, Some(n), new.validators.as_deref())?;
                succeed(tx, id, r)?;
            }
            central::prune(tx, id, self.kept(d))
        })?;
        tracing::info!(source = id, version = n, objects, "new data");
        self.forget(id, oldest)
    }

    /// Old runs of a model are of little use, and large.
    pub fn kept(&self, d: &Definition) -> u32 {
        if let Some(k) = d.raster.as_ref().and_then(|r| r.keep) {
            return k;
        }
        match d.grid {
            Some(_) => self.keep.min(3),
            None => self.keep,
        }
    }

    /// Deletes objects of forgotten versions. Not an error of the run: the
    /// next one tries again.
    pub fn forget(&self, id: &str, oldest: Option<u64>) -> Result<()> {
        if let Some(v) = oldest
            && let Err(e) = self.items(id).prune(v)
        {
            tracing::error!(source = id, "old versions stay on the disk: {e:#}");
        }
        Ok(())
    }

    pub fn rollback(&self, id: &str, version: u64) -> Result<()> {
        self.entry(id)?;
        let items = self.items(id);
        let _w = items.writing();
        let now = self.now();
        let current = self.db.read(|c| {
            central::version(c, id, version)?.ok_or(Error::NotFound)?;
            Ok(central::current(c, id)?.map(|v| v.version))
        })?;
        if current == Some(version) {
            return Ok(());
        }
        let changes = items.read(|c| crate::store::items::changes(c, current, version, None))?;
        self.db.write(|c| {
            let run = central::add_run(c, id, "rollback", RunState::Running, now)?;
            central::switch(c, id, Some(version), None)?;
            let mut r = blank(run, now);
            r.version = Some(version);
            central::put_changes(&mut r, changes);
            central::finish_run(c, &r)
        })
    }

    /// Runs what has nothing to do with the network; used by files.
    pub fn import_file(
        &self,
        id: &str,
        format: crate::definition::Format,
        file: &std::path::Path,
    ) -> Result<Run> {
        let e = self.entry(id)?;
        if !e.definition.has_data() {
            return Err(Error::Blocked("unavailable"));
        }
        if !e.definition.license.store {
            return Err(Error::Blocked("license_forbids"));
        }
        if e.definition.shape == crate::definition::Shape::Raster {
            return Err(Error::Invalid(
                "pictures come as a database of tiles, not as a file of objects".into(),
            ));
        }
        if let Some(c) = &e.definition.cells {
            if format != crate::definition::Format::Geopackage {
                return Err(Error::Invalid("cells come as a GeoPackage".into()));
            }
            return self.file_of_cells(&e, c, file, &mut || true);
        }
        // One file is one table of many: a version of it would lose the others.
        let tables = |s: &crate::definition::Statistics| s.territories != Territories::Regions;
        if e.definition.statistics.as_ref().is_some_and(tables) {
            return Err(Error::Invalid(
                "statistics take no files, only packages".into(),
            ));
        }
        let cancel = self.begin(id)?;
        let out = self.run_of_file(id, |r| self.read_file(&e, format, file, r, cancel.clone()));
        self.end(id);
        out
    }

    /// A run that takes a file, and what became of it.
    fn run_of_file(
        &self,
        id: &str,
        read: impl FnOnce(&mut Run) -> Result<(), Failure>,
    ) -> Result<Run> {
        self.new_run(id, "file", RunState::Running).and_then(|run| {
            let mut r = blank(run, self.now());
            let done = catch_unwind(AssertUnwindSafe(|| read(&mut r)))
                .unwrap_or_else(|_| Err(Failure::new("internal")));
            if let Err(f) = done {
                r.state = match f.code {
                    Some(_) => RunState::Failed,
                    None => RunState::Cancelled,
                };
                r.error = f.code;
                r.finished = Some(self.now());
                self.db.write(|c| central::finish_run(c, &r))?;
            }
            r.cause = "file".into();
            Ok(r)
        })
    }

    /// See [`crate::Engine::import_cells`].
    pub fn import_cells(
        &self,
        id: &str,
        file: &std::path::Path,
        go: &mut (dyn FnMut() -> bool + Send),
    ) -> Result<Run> {
        let e = self.entry(id)?;
        if !e.definition.has_data() {
            return Err(Error::Blocked("unavailable"));
        }
        if !e.definition.license.store {
            return Err(Error::Blocked("license_forbids"));
        }
        let Some(c) = &e.definition.cells else {
            return Err(Error::Invalid("the source has no cells".into()));
        };
        self.file_of_cells(&e, c, file, go)
    }

    fn file_of_cells(
        &self,
        e: &Entry,
        c: &definition::Cells,
        file: &std::path::Path,
        go: &mut (dyn FnMut() -> bool + Send),
    ) -> Result<Run> {
        let (id, d) = (e.definition.id.as_str(), &e.definition);
        let cancel = self.begin(id)?;
        let done = AtomicBool::new(false);
        // The reading looks only at its flag; somebody has to ask `go`.
        let out = std::thread::scope(|s| {
            s.spawn(|| {
                while !done.load(Relaxed) {
                    if !go() {
                        cancel.store(true, Relaxed);
                    }
                    std::thread::park_timeout(Duration::from_millis(200));
                }
            });
            let out = self.run_of_file(id, |r| {
                let _flag = net::Cancelling::new(Some(cancel.clone()));
                let io = |e: std::io::Error| Failure::from(Error::Other(e.into()));
                let mut from = std::fs::File::open(file).map_err(io)?;
                r.bytes = from.metadata().map_err(io)?.len();
                if r.bytes > 4 * crate::cells::MAX_FILE {
                    return Err(Failure::new("too_large"));
                }
                let got = self.blocks(d, c, &mut from, file);
                let got = got.inspect_err(|_| r.finished = Some(self.now()))?;
                (r.read, r.dropped) = (got.read, got.dropped);
                if got.tiles.is_empty() {
                    return Err(Failure::new("nothing_readable"));
                }
                let content = Content {
                    objects: Vec::new(),
                    tiles: got.tiles,
                    cells: got.cells,
                    observed: None,
                    validators: None,
                    from: Origin::File,
                    asked: false,
                };
                Ok(self.install(id, d, content, r, Some(&cancel))?)
            });
            done.store(true, Relaxed);
            out
        });
        self.end(id);
        out
    }

    /// Reads a GeoPackage, `.gz` or not, from the disk.
    fn blocks(
        &self,
        d: &Definition,
        c: &definition::Cells,
        file: &mut std::fs::File,
        path: &std::path::Path,
    ) -> Result<Got, Failure> {
        let io = |e: std::io::Error| Failure::from(Error::Other(e.into()));
        let mut got = Got::default();
        let pack = |path: &std::path::Path, got: &mut Got| {
            crate::cells::pack(d, c, path, &mut got.read, &mut got.dropped)
        };
        let (tiles, cells) = if crate::cells::is_packed(file).map_err(io)? {
            let mut whole = self.part(&d.id, "unpacked")?;
            crate::cells::unpack(file, &mut whole.file)?;
            pack(&whole.path, &mut got)?
        } else {
            pack(path, &mut got)?
        };
        (got.tiles, got.cells) = (tiles, Some(cells));
        Ok(got)
    }

    /// See [`crate::Engine::import_pictures`].
    pub fn import_pictures(
        &self,
        id: &str,
        file: &std::path::Path,
        go: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<Run> {
        let e = self.entry(id)?;
        let d = &e.definition;
        if !d.has_data() {
            return Err(Error::Blocked("unavailable"));
        }
        if !d.license.store {
            return Err(Error::Blocked("license_forbids"));
        }
        if d.raster.is_none() {
            return Err(Error::Invalid("the source has no pictures".into()));
        }
        let cancel = self.begin(id)?;
        let out = self.run_of_file(id, |r| {
            // A file without an index is read through for every day.
            let _flag = crate::net::Cancelling::new(Some(cancel.clone()));
            let done = self.take_pictures(&e, file, r, &mut |done, all| {
                go(done, all) && !cancel.load(Relaxed)
            });
            if done.is_err() {
                // Days that were written before the one that failed.
                let newest = self.db.read(|c| central::versions(c, id))?;
                let newest = newest.first().map_or(0, |v| v.version);
                let items = self.items(id);
                let _w = items.writing();
                items.recover(newest)?;
            }
            done
        });
        self.end(id);
        out
    }

    fn take_pictures(
        &self,
        e: &Entry,
        file: &std::path::Path,
        r: &mut Run,
        go: &mut dyn FnMut(u64, u64) -> bool,
    ) -> Result<(), Failure> {
        let (id, d) = (e.definition.id.as_str(), &e.definition);
        let raster = d.raster.as_ref().ok_or(Failure::new("bad_mapping"))?;
        let pictures = crate::Pictures::open(file)?;
        r.bytes = pictures.bytes;
        let days = pictures.days_for(raster, self.now(), &mut r.dropped)?;
        let keep = self.kept(d);
        if days.len() > keep as usize {
            return Err(Failure::new("too_many_days"));
        }
        let all: u64 = days.values().flat_map(|l| l.iter().map(|x| x.1)).sum();
        let items = self.items(id);
        let _w = items.writing();
        let (current, known) = self
            .db
            .read(|c| Ok((central::current(c, id)?, central::versions(c, id)?)))?;
        let mut newest = known.first().map_or(0, |v| v.version);
        let mut new: Vec<Stored> = Vec::new();
        // The last day of the file, new or known.
        let mut last = None;
        for (day, layers) in &days {
            let mut stage = items.stage(None, newest, newest + 1, None)?;
            let mut ids = HashSet::new();
            for (layer, _) in layers {
                pictures.each(layer, *day, raster, &mut |(z, x, y), data| {
                    r.read += 1;
                    if !go(r.read.min(all), all) {
                        return Err(FormatError::Cancelled);
                    }
                    let mut drop = |why| quality::count(&mut r.dropped, why, 1);
                    let area = crate::layers::area_of(d, raster, z);
                    let deep = (raster.min_zoom..=raster.deepest()).contains(&z);
                    let (media, blank) = wms::check_whole(data)?;
                    let item = Item::tile((z, x, y), media, data.to_vec());
                    let item = item.ok_or(FormatError::Picture)?;
                    if !deep || !quality::touches(&item.bounds, &area) {
                        drop("outside");
                    } else if raster.places && blank {
                        drop("empty");
                    } else if !ids.insert((z, x, y)) {
                        drop("duplicate");
                    } else {
                        stage.put(&item).map_err(|e| {
                            tracing::error!(source = id, "pictures: {e:#}");
                            FormatError::Storage
                        })?;
                    }
                    Ok(())
                })?;
            }
            if ids.is_empty() {
                continue;
            }
            let (_, objects, digest) = stage.finish()?;
            let same = |v: &&Stored| v.digest == digest && v.observed == Some(*day);
            if let Some(v) = known.iter().find(same) {
                last = Some((*day, v.version));
                continue;
            }
            stage.commit()?;
            newest += 1;
            r.added += objects;
            last = Some((*day, newest));
            let now = self.now();
            new.push(Stored {
                version: newest,
                created: now,
                observed: Some(*day),
                fetched: now,
                objects,
                digest,
                local: true,
                area: None,
                view: pictures.view(*day, layers),
            });
        }
        // An empty file of a person is a mistake, not news.
        let (day, version) = last.ok_or(Failure::new("nothing_readable"))?;
        r.version = Some(version);
        r.finished = Some(self.now());
        r.state = match new.is_empty() {
            true => RunState::Unchanged,
            false => RunState::Done,
        };
        // Of one day the last file counts: it may be sharper.
        let newer = current.is_none_or(|c| c.observed <= Some(day));
        let oldest = self.db.write(|tx| {
            for v in &new {
                central::add_version(tx, id, v, Origin::File)?;
            }
            if newer {
                central::switch(tx, id, Some(version), None)?;
            }
            central::finish_run(tx, r)?;
            central::prune(tx, id, keep)
        })?;
        tracing::info!(
            source = id,
            days = new.len(),
            tiles = r.added,
            "pictures of a file"
        );
        Ok(self.forget(id, oldest)?)
    }

    fn read_file(
        &self,
        e: &Entry,
        format: crate::definition::Format,
        file: &std::path::Path,
        r: &mut Run,
        cancel: Arc<AtomicBool>,
    ) -> Result<(), Failure> {
        let io = |e: std::io::Error| Failure::from(Error::Other(anyhow::Error::new(e)));
        r.bytes = std::fs::metadata(file).map_err(io)?.len();
        if r.bytes > MAX_BYTES {
            return Err(Failure::new("too_large"));
        }
        let data = std::fs::read(file).map_err(io)?;
        let mut got = Got::default();
        let mut all = Reader::default();
        let read = {
            let _flag = net::Cancelling::new(Some(cancel.clone()));
            read(format, &data, &e.definition)?
        };
        all.add(read, &mut got)?;
        drop(data);
        // Only for `locate`: nothing is requested.
        let request = Request {
            format,
            urls: Vec::new(),
            window: None,
            key_header: None,
            headers: Default::default(),
            paging: None,
            needs_contact: false,
            max_bytes: None,
            listen: None,
        };
        let job = Job {
            core: self,
            d: &e.definition,
            r: &request,
            key: None,
            now: self.now(),
            day: None,
            cancel: cancel.clone(),
        };
        let objects = job.locate(all.records, &mut got.dropped)?;
        r.read = got.read;
        r.dropped = got.dropped;
        let objects = quality::filter(&e.definition, objects, self.now(), &mut r.dropped);
        if objects.is_empty() {
            // An empty file of a person is a mistake, not news.
            return Err(Failure::new("nothing_readable"));
        }
        let content = Content {
            observed: newest(&objects),
            objects,
            tiles: Vec::new(),
            cells: None,
            validators: None,
            from: Origin::File,
            asked: false,
        };
        Ok(self.install(&e.definition.id, &e.definition, content, r, Some(&cancel))?)
    }

    /// The first address only: enough to see whether the description fits.
    pub fn test(&self, d: &Definition) -> Result<TestReport> {
        d.check_request().map_err(Error::Invalid)?;
        let known = self.entry(&d.id).ok();
        // The key goes only where it was given for.
        let known = known.filter(|e| e.definition.request == d.request);
        let e = Entry {
            definition: d.clone(),
            builtin: known.as_ref().is_some_and(|e| e.builtin),
            row: known.map(|e| e.row).unwrap_or_default(),
        };
        let start = Instant::now();
        let mut t = TestReport {
            ok: false,
            error: None,
            millis: 0,
            bytes: 0,
            read: 0,
            dropped: Dropped::new(),
            sample: Vec::new(),
            fields: Vec::new(),
            records: Vec::new(),
        };
        let done = catch_unwind(AssertUnwindSafe(|| self.try_out(&e, &mut t)))
            .unwrap_or_else(|_| Err(Failure::new("internal")));
        t.millis = start.elapsed().as_millis() as u64;
        t.error = done.err().and_then(|f| f.code);
        t.ok = t.error.is_none();
        Ok(t)
    }

    fn try_out(&self, e: &Entry, t: &mut TestReport) -> Result<(), Failure> {
        let d = &wanted(&e.definition, e.row.wish);
        if let Some(why) = self.blocked(e) {
            return Err(Failure::new(why));
        }
        let job = Job {
            core: self,
            d,
            r: d.request.as_ref().ok_or(Failure::new("no_request"))?,
            key: self.key(e).map_err(|_| Failure::new("key"))?,
            now: self.now(),
            day: None,
            cancel: Arc::default(),
        };
        if let Some(g) = &d.grid {
            let got = match &g.now {
                Some(n) => job.nowcast(g, n, None)?,
                None => job.try_model(g)?,
            };
            (t.bytes, t.read) = (got.bytes, got.read);
            return Ok(());
        }
        if d.cells.is_some() {
            // Gigabytes: only whether the file is there.
            let url = job.r.urls.first().ok_or(Failure::new("no_request"))?;
            t.bytes = job.head(&job.url(url))?.0;
            return Ok(());
        }
        if job.r.format.together() {
            let mut got = Got::default();
            let read = job.together(&mut got)?;
            (t.bytes, t.read, t.dropped) = (got.bytes, read.read, read.dropped);
            let objects = read.records.into_iter().map(|r| r.object).collect();
            let objects = quality::filter(d, objects, self.now(), &mut t.dropped);
            t.sample = objects.into_iter().take(5).collect();
            return Ok(());
        }
        let first = job.r.urls.first().ok_or(Failure::new("no_request"))?;
        let mut url = job.url(first);
        if let Some(raster) = &d.raster {
            let tiles = wms::tiles(raster, d.bbox)?;
            let &(z, x, y) = tiles.first().ok_or(Failure::new("bad_mapping"))?;
            let r = job.fetch(&job.get(wms::tile_url(&url, raster, z, x, y), None))?;
            (t.bytes, t.read) = (r.transferred, 1);
            wms::check_tile(&r.bytes)?;
            return Ok(());
        }
        if let Some(p) = &job.r.paging {
            url = formats::page_url(&url, p, 0);
        }
        let r = job.fetch(&job.get(url, None))?;
        t.bytes = r.transferred;
        let seen = formats::inspect(job.r.format, &r.bytes, &d.mapping);
        (t.fields, t.records) = (seen.fields, seen.records);
        let read = job.read(0, &r.bytes)?;
        let mut got = Got::default();
        let mut all = Reader::default();
        all.add(read, &mut got)?;
        t.read = got.read;
        t.dropped = got.dropped;
        let objects = job.locate(all.records, &mut t.dropped)?;
        let objects = quality::filter(d, objects, self.now(), &mut t.dropped);
        if objects.is_empty() && all_bad(t.read, &t.dropped) {
            return Err(Failure::new("nothing_readable"));
        }
        t.sample = objects.into_iter().take(5).collect();
        Ok(())
    }

    // Threads.

    /// The next run to do, or how long there is nothing.
    fn pick(&self) -> Result<Next> {
        let mut s = lock(&self.sched);
        if let Some(w) = s.queue.pop_front() {
            let cancel = Arc::new(AtomicBool::new(false));
            s.running.insert(w.0.clone(), cancel.clone());
            return Ok(Next::Run(w, cancel));
        }
        let busy: HashSet<String> = s.running.keys().cloned().collect();
        let now = self.now();
        let mut best: Option<(i64, String)> = None;
        for id in self.ids()? {
            if busy.contains(&id) {
                continue;
            }
            let e = match self.entry(&id) {
                Ok(e) => e,
                Err(e) => {
                    tracing::error!(source = id, "{e:#}");
                    continue;
                }
            };
            let d = &e.definition;
            if d.request.is_none() || d.live.is_some() {
                continue;
            }
            if !self.enabled(&e) || self.blocked(&e).is_some() {
                continue;
            }
            let at = self.next_run(&e);
            if best.as_ref().is_none_or(|b| at < b.0) {
                best = Some((at, id));
            }
        }
        match best {
            Some((at, id)) if at <= now => {
                let cancel = Arc::new(AtomicBool::new(false));
                let run = self.new_run(&id, "schedule", RunState::Running)?;
                s.running.insert(id.clone(), cancel.clone());
                Ok(Next::Run((id, run, None), cancel))
            }
            // Not longer: the clock of the machine may be set meanwhile.
            best => Ok(Next::Nothing(Duration::from_secs(
                best.map_or(30, |(at, _)| (at - now).clamp(1, 30) as u64),
            ))),
        }
    }

    pub fn work(&self) {
        loop {
            let epoch = {
                let s = lock(&self.sched);
                if s.stopping {
                    return;
                }
                s.epoch
            };
            let wait = match self.pick() {
                Ok(Next::Run((id, run, day), cancel)) => {
                    if let Err(e) = self.execute(&id, run, day, cancel) {
                        tracing::error!(source = id, "a run was not written down: {e:#}");
                    }
                    self.end(&id);
                    continue;
                }
                Ok(Next::Nothing(wait)) => wait,
                Err(e) => {
                    tracing::error!("the scheduler cannot read its data: {e:#}");
                    Duration::from_secs(30)
                }
            };
            let s = lock(&self.sched);
            if !s.stopping && s.epoch == epoch {
                drop(self.wake.wait_timeout(s, wait));
            }
        }
    }

    pub fn resume(&self) {
        lock(&self.sched).stopping = false;
    }

    /// Cancels everything and waits until nothing runs.
    pub fn halt(&self) {
        let queued = {
            let mut s = lock(&self.sched);
            s.stopping = true;
            s.running.values().for_each(|c| c.store(true, Relaxed));
            std::mem::take(&mut s.queue)
        };
        self.wake.notify_all();
        for (id, run, _) in queued {
            if let Err(e) = self.drop_queued(run) {
                tracing::error!(source = id, "{e:#}");
            }
        }
        let mut s = lock(&self.sched);
        while !s.running.is_empty() {
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }
}

fn waits(s: &Scheduler, id: &str) -> bool {
    s.queue.iter().any(|q| q.0 == id)
}

/// A run that has done its work.
pub fn blank(id: i64, now: i64) -> Run {
    Run {
        id,
        state: RunState::Done,
        cause: String::new(),
        started: now,
        finished: Some(now),
        bytes: 0,
        read: 0,
        dropped: Dropped::new(),
        added: 0,
        changed: 0,
        removed: 0,
        version: None,
        error: None,
    }
}

/// The source has answered, whatever came of it.
pub fn succeed(c: &rusqlite::Connection, id: &str, r: &Run) -> Result<()> {
    c.execute("UPDATE sources SET failures = 0 WHERE id = ?1", [id])?;
    central::finish_run(c, r)
}
