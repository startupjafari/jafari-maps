//! Downloads of source files: resumable, verified, published atomically.
//!
//! A download is planned first ([`plan_region`], [`plan_natural_earth`],
//! [`plan_terrain`]): the
//! plan knows every address, size and checksum. [`download`] refuses a large
//! plan until the caller repeats its size as a confirmation.

use crate::cells;
use crate::patient;
use crate::registry::{self, Region, Source};
use md5::Md5;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};
use ureq::ResponseExt;

#[derive(Debug, thiserror::Error)]
pub enum FetchError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{url}: {reason}")]
    Http { url: String, reason: String },
    #[error("source {0:?} has no license record and cannot be used")]
    UnknownSource(String),
    #[error("the download is {bytes} bytes and needs an explicit confirmation")]
    NeedsConfirmation { bytes: u64 },
    #[error("{0}: the checksum does not match; the file was discarded")]
    Checksum(String),
    #[error("{0} is being downloaded by another process")]
    Busy(PathBuf),
    #[error("the server did not say {0}")]
    Unknown(&'static str),
    #[error("{need} bytes are needed on the disk and {free} are free")]
    NoSpace { need: u64, free: u64 },
    #[error("no elevation data for {0}")]
    NoTerrain(String),
    #[error("{0} was replaced on the server during the download; start again")]
    Changed(String),
    #[error("{0} covers single countries only, and {1} is not one")]
    NotACountry(&'static str, String),
}

type Result<T> = std::result::Result<T, FetchError>;

/// Plans up to this size need no confirmation.
pub const FREE_LIMIT: u64 = 100_000_000;
/// Files of a plan downloaded at a time, and requests of a planner.
const PARALLEL: usize = 4;
const PARALLEL_HEADS: usize = 8;
/// Left free on the disk, whatever is downloaded.
const RESERVE: u64 = 1_000_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Checksum {
    /// What the OSM mirrors publish. Finds damage, not forgery; HTTPS is
    /// what vouches for the origin.
    Md5(String),
    Sha256(String),
    /// The server publishes none (GeoNames). Size and HTTPS vouch for the
    /// transfer, and the archives have sums of their own inside.
    Unpublished,
}

#[derive(Clone, Debug, Serialize)]
pub struct Remote {
    pub name: String,
    pub url: String,
    pub bytes: u64,
    pub checksum: Checksum,
}

/// A version of a source, ready to download.
#[derive(Clone, Debug)]
pub struct Plan {
    pub source: &'static Source,
    pub region: String,
    pub version: String,
    pub files: Vec<Remote>,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.bytes).sum()
    }

    /// `<data>/sources/<source>/<region>/<version>`
    pub fn dir(&self, data: &Path) -> PathBuf {
        source_dir(data, self.source, &self.region, &self.version)
    }
}

pub(crate) fn source_dir(data: &Path, source: &Source, region: &str, version: &str) -> PathBuf {
    data.join("sources")
        .join(source.id)
        .join(region)
        .join(version)
}

pub struct Client {
    agent: ureq::Agent,
    /// Attempts without any new data before giving up.
    attempts: u32,
    pause: Duration,
    pace: Option<Pace>,
}

/// Keeps all downloads of a client together below a speed.
struct Pace {
    /// Bytes per second.
    most: f64,
    /// When the bytes that were taken so far are paid for.
    free: std::sync::Mutex<Instant>,
}

impl Pace {
    fn take(&self, bytes: usize) {
        let wait = {
            let mut free = self.free.lock().unwrap_or_else(|e| e.into_inner());
            let now = Instant::now();
            let from = (*free).max(now);
            *free = from + Duration::from_secs_f64(bytes as f64 / self.most);
            from - now
        };
        std::thread::sleep(wait);
    }
}

/// A body that arrives no faster than the client may load.
struct Paced<'a, R>(R, Option<&'a Pace>);

impl<R: Read> Read for Paced<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let part = buf.len().min(1 << 16);
        let n = self.0.read(&mut buf[..part])?;
        if let Some(p) = self.1 {
            p.take(n);
        }
        Ok(n)
    }
}

impl Default for Client {
    fn default() -> Self {
        Self::new(concat!("jafari-maps/", env!("CARGO_PKG_VERSION")), true)
    }
}

impl Client {
    // The provider is the one the server uses. It lacks only post-quantum key
    // exchange, and everything we download is public anyway.
    #[allow(deprecated)]
    fn new(name: &str, https_only: bool) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .http_status_as_error(false)
            .tls_config(tls)
            .user_agent(name)
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // A stalled connection ends here; the next one resumes.
            .timeout_recv_body(Some(Duration::from_secs(900)))
            .build()
            .into();
        Self {
            agent,
            attempts: 6,
            pause: Duration::from_secs(2),
            pace: None,
        }
    }

    /// A client that names itself so to the servers: a general name tells them
    /// nothing about who runs it.
    pub fn called(name: &str) -> Self {
        Self::new(name, true)
    }

    /// Bytes of a remote file now.
    pub fn size_of(&self, url: &str) -> Result<u64> {
        self.head(url)?.size()
    }

    /// Loads at most so many bytes per second, everything together.
    pub fn at_most(mut self, bytes: Option<u64>) -> Self {
        self.pace = bytes.map(|b| Pace {
            most: b.max(1) as f64,
            free: Instant::now().into(),
        });
        self
    }

    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self {
            attempts: 3,
            pause: Duration::from_millis(1),
            ..Self::new("test", false)
        }
    }

    /// A part of a remote file that still has the tag `etag`.
    pub(crate) fn range(&self, url: &str, etag: &str, r: Range<u64>) -> Result<Vec<u8>> {
        let mut tries = 0;
        loop {
            let e = match self.range_once(url, etag, &r) {
                Ok(body) => return Ok(body),
                Err(e) => e,
            };
            tries += 1;
            // Another version of the file will not come back by itself.
            if tries > self.attempts || matches!(e, FetchError::Changed(_)) {
                return Err(e);
            }
            std::thread::sleep(self.pause * 2u32.pow(tries.min(5)));
        }
    }

    /// The first bytes of a file, and what is said about it. `None`: there is
    /// no such file.
    pub(crate) fn beginning(&self, url: &str, bytes: u64) -> Result<Option<(Vec<u8>, Head)>> {
        let fail = |reason: String| FetchError::Http {
            url: url.into(),
            reason,
        };
        let once = || {
            let mut a = self
                .agent
                .get(url)
                .header("range", format!("bytes=0-{}", bytes - 1))
                .call()
                .map_err(|e| fail(e.to_string()))?;
            let status = a.status().as_u16();
            match status {
                404 => return Ok(None),
                206 => {}
                s => return Err(fail(format!("status {s} for a part of the file"))),
            }
            let all = header(&a, "content-range").and_then(|v| v.split_once('/')?.1.parse().ok());
            let head = Head {
                status,
                url: url.into(),
                bytes: all,
                etag: header(&a, "etag"),
                modified: header(&a, "last-modified"),
            };
            let mut body = Vec::new();
            let mut reader = Paced(a.body_mut().as_reader(), self.pace.as_ref()).take(bytes + 1);
            reader
                .read_to_end(&mut body)
                .map_err(|e| fail(e.to_string()))?;
            if body.len() as u64 != bytes.min(all.unwrap_or(bytes)) {
                return Err(fail("the connection was closed early".into()));
            }
            Ok(Some((body, head)))
        };
        let mut tries = 0;
        loop {
            match once() {
                Err(_) if tries < self.attempts => tries += 1,
                other => return other,
            }
            std::thread::sleep(self.pause * 2u32.pow(tries.min(5)));
        }
    }

    fn range_once(&self, url: &str, etag: &str, r: &Range<u64>) -> Result<Vec<u8>> {
        let fail = |reason: String| FetchError::Http {
            url: url.into(),
            reason,
        };
        let mut a = self
            .agent
            .get(url)
            .header("range", format!("bytes={}-{}", r.start, r.end - 1))
            .header("if-match", etag)
            .call()
            .map_err(|e| fail(e.to_string()))?;
        match a.status().as_u16() {
            206 => {}
            412 => return Err(FetchError::Changed(url.into())),
            s => return Err(fail(format!("status {s} for a part of the file"))),
        }
        let want = format!("bytes {}-{}/", r.start, r.end - 1);
        if header(&a, "content-range").is_none_or(|v| !v.starts_with(&want)) {
            return Err(fail("another part of the file than asked".into()));
        }
        let size = r.end - r.start;
        let mut body = Vec::with_capacity(size as usize);
        let mut reader = Paced(a.body_mut().as_reader(), self.pace.as_ref()).take(size + 1);
        reader
            .read_to_end(&mut body)
            .map_err(|e| fail(e.to_string()))?;
        if body.len() as u64 != size {
            return Err(fail("the connection was closed early".into()));
        }
        Ok(body)
    }

    pub(crate) fn head(&self, url: &str) -> Result<Head> {
        let r = self.agent.head(url).call().map_err(|e| FetchError::Http {
            url: url.into(),
            reason: e.to_string(),
        })?;
        Ok(Head {
            status: r.status().as_u16(),
            url: r.get_uri().to_string(),
            bytes: header(&r, "content-length").and_then(|v| v.parse().ok()),
            etag: header(&r, "etag"),
            modified: header(&r, "last-modified"),
        })
    }

    pub(crate) fn text(&self, url: &str, limit: u64) -> Result<String> {
        let fail = |reason: String| FetchError::Http {
            url: url.into(),
            reason,
        };
        let mut r = self
            .agent
            .get(url)
            .call()
            .map_err(|e| fail(e.to_string()))?;
        if r.status() != 200 {
            return Err(fail(format!("status {}", r.status())));
        }
        r.body_mut()
            .with_config()
            .limit(limit)
            .read_to_string()
            .map_err(|e| fail(e.to_string()))
    }
}

pub(crate) struct Head {
    status: u16,
    /// After redirects.
    url: String,
    pub(crate) bytes: Option<u64>,
    pub(crate) etag: Option<String>,
    pub(crate) modified: Option<String>,
}

impl Head {
    pub(crate) fn size(&self) -> Result<u64> {
        if self.status != 200 {
            return Err(FetchError::Http {
                url: self.url.clone(),
                reason: format!("status {}", self.status),
            });
        }
        self.bytes
            .ok_or(FetchError::Unknown("the size of the file"))
    }
}

fn header<B>(r: &ureq::http::Response<B>, name: &str) -> Option<String> {
    Some(r.headers().get(name)?.to_str().ok()?.to_owned())
}

/// Looks up the newest version of an OSM region.
pub fn plan_region(client: &Client, region: &Region) -> Result<Plan> {
    plan_osm(client, region.id, &region.latest_url())
}

fn plan_osm(client: &Client, region: &str, latest: &str) -> Result<Plan> {
    let source = registry::source("osm").ok_or(FetchError::UnknownSource("osm".into()))?;
    let head = client.head(latest)?;
    let (url, bytes) = (&head.url, head.size()?);
    // The address after redirects ends in `<name>-<yymmdd>.osm.pbf`.
    let name = url
        .rsplit('/')
        .next()
        .and_then(|n| n.split('?').next())
        .unwrap_or_default();
    let version = name
        .strip_suffix(".osm.pbf")
        .and_then(|n| n.rsplit('-').next())
        .filter(|v| v.len() == 6 && v.bytes().all(|b| b.is_ascii_digit()))
        .ok_or(FetchError::Unknown("the version of the file"))?;
    // Next to the dated file, on the server we asked: a redirect may lead to
    // a mirror that has no checksums.
    let base = latest.rsplit_once('/').map_or("", |b| b.0);
    let sum = client.text(&format!("{base}/{name}.md5"), 64 * 1024)?;
    let sum = sum.split_whitespace().next().unwrap_or_default();
    if sum.len() != 32 || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(FetchError::Unknown("the checksum of the file"));
    }
    Ok(Plan {
        source,
        region: region.into(),
        version: version.into(),
        files: vec![Remote {
            name: name.into(),
            url: format!("{base}/{name}"),
            bytes,
            checksum: Checksum::Md5(sum.to_ascii_lowercase()),
        }],
    })
}

/// Natural Earth at the pinned version: input of the world overview.
pub fn plan_natural_earth() -> Plan {
    Plan {
        source: &registry::NATURAL_EARTH,
        region: "world".into(),
        version: registry::NATURAL_EARTH_VERSION.into(),
        files: registry::NATURAL_EARTH_FILES
            .iter()
            .map(|(name, url, bytes, sha)| Remote {
                name: (*name).into(),
                url: (*url).into(),
                bytes: *bytes,
                checksum: Checksum::Sha256((*sha).into()),
            })
            .collect(),
    }
}

/// Heights of the whole world. The size is asked: the plan says what it takes
/// before anything is downloaded.
pub fn plan_etopo(client: &Client) -> Result<Plan> {
    let url = registry::ETOPO_URL;
    Ok(Plan {
        source: &registry::ETOPO,
        region: "world".into(),
        version: registry::ETOPO_VERSION.into(),
        files: vec![Remote {
            name: url.rsplit('/').next().unwrap_or(url).into(),
            url: url.into(),
            bytes: client.head(url)?.size()?,
            checksum: Checksum::Unpublished,
        }],
    })
}

/// Elevation cells of a country with a margin. `outlines` is the directory of
/// [`plan_natural_earth`]. The second value counts cells the source does not
/// have: open sea, or not released.
pub fn plan_terrain(client: &Client, region: &Region, outlines: &Path) -> Result<(Plan, usize)> {
    let none = || FetchError::NoTerrain(region.id.into());
    let code = region.country.ok_or_else(none)?;
    let archive = std::fs::read(outlines.join("ne_10m_admin_0_countries.zip"))?;
    let rings = cells::outline(&archive, code)
        .map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))?;
    let list = cells::covering(&rings, cells::MARGIN);
    plan_cells(client, registry::COPERNICUS_DEM_URL, region.id, &list)
}

/// Elevation cells given by their west and south edges.
pub fn plan_cells(
    client: &Client,
    bucket: &str,
    region: &str,
    list: &[(i32, i32)],
) -> Result<(Plan, usize)> {
    let heads = in_parallel(PARALLEL_HEADS, list, |&(west, south)| {
        let name = cells::file_stem(west, south);
        let url = format!("{bucket}/{name}/{name}.tif");
        let mut tries = 0;
        let head = loop {
            match client.head(&url) {
                Ok(h) if h.status < 500 => break h,
                r if tries == client.attempts => break r?,
                _ => tries += 1,
            }
            std::thread::sleep(client.pause);
        };
        if head.status == 404 {
            return Ok(None);
        }
        let bytes = head.size()?;
        // For an object stored in one piece the tag of S3 is its MD5. One of
        // several pieces has a dash in it and is not a sum of the file.
        let sum = head.etag.as_deref().map(|t| t.trim_matches('"'));
        let sum = sum
            .filter(|t| t.len() == 32 && t.bytes().all(|b| b.is_ascii_hexdigit()))
            .ok_or(FetchError::Unknown("the checksum of the file"))?;
        let day = head.modified.as_deref().and_then(yymmdd);
        let day = day.ok_or(FetchError::Unknown("the date of the file"))?;
        let file = Remote {
            name: format!("{name}.tif"),
            url,
            bytes,
            checksum: Checksum::Md5(sum.to_ascii_lowercase()),
        };
        Ok(Some((day, file)))
    })?;
    let missing = heads.iter().filter(|h| h.is_none()).count();
    let (days, files): (Vec<_>, Vec<_>) = heads.into_iter().flatten().unzip();
    // The bucket has no version of its own: the newest file dates the set.
    let version = days.into_iter().max();
    let plan = Plan {
        source: &registry::COPERNICUS_DEM,
        region: region.into(),
        version: version.ok_or_else(|| FetchError::NoTerrain(region.into()))?,
        files,
    };
    Ok((plan, missing))
}

/// `Mon, 09 May 2022 14:23:38 GMT` as `220509`.
pub(crate) fn yymmdd(http_date: &str) -> Option<String> {
    let mut parts = http_date.split_ascii_whitespace().skip(1);
    let day: u8 = parts
        .next()?
        .parse()
        .ok()
        .filter(|d| (1..=31).contains(d))?;
    let month = parts.next()?;
    let months = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let month = months.iter().position(|m| *m == month)? + 1;
    let year: u16 = parts.next()?.parse().ok()?;
    Some(format!("{:02}{month:02}{day:02}", year % 100))
}

/// Calls `f` for every item on up to `threads` threads; results keep the
/// order. After the first error nothing new is begun.
pub(crate) fn in_parallel<T: Sync, R: Send>(
    threads: usize,
    items: &[T],
    f: impl Fn(&T) -> Result<R> + Sync,
) -> Result<Vec<R>> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let work = || {
        let mut done = Vec::new();
        while !failed.load(Ordering::Relaxed) {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(i) else { break };
            let r = f(item);
            if r.is_err() {
                failed.store(true, Ordering::Relaxed);
            }
            done.push((i, r));
        }
        done
    };
    let mut all: Vec<(usize, Result<R>)> = std::thread::scope(|s| {
        let threads: Vec<_> = (0..threads.min(items.len()))
            .map(|_| s.spawn(work))
            .collect();
        let join = |t: std::thread::ScopedJoinHandle<_>| match t.join() {
            Ok(done) => done,
            Err(panic) => std::panic::resume_unwind(panic),
        };
        threads.into_iter().flat_map(join).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    all.into_iter().map(|(_, r)| r).collect()
}

/// Reports bytes done and bytes in all.
pub type Progress<'a> = &'a (dyn Fn(u64, u64) + Sync);

/// Downloads what is missing into [`Plan::dir`] and returns that directory.
/// Plans over [`FREE_LIMIT`] need `confirmed` to be at least their size.
pub fn download(
    client: &Client,
    plan: &Plan,
    data: &Path,
    confirmed: Option<u64>,
    progress: Progress,
) -> Result<PathBuf> {
    let dir = plan.dir(data);
    download_into(client, plan, &dir, PARALLEL, confirmed, progress)?;
    Ok(dir)
}

/// [`download`] into a directory of the caller's choice, with `at_once` files
/// at a time: some archives ask for few connections.
pub fn download_into(
    client: &Client,
    plan: &Plan,
    dir: &Path,
    at_once: usize,
    confirmed: Option<u64>,
    progress: Progress,
) -> Result<()> {
    if registry::source(plan.source.id) != Some(plan.source) {
        return Err(FetchError::UnknownSource(plan.source.id.into()));
    }
    let total = plan.bytes();
    if total > FREE_LIMIT && confirmed.is_none_or(|c| c < total) {
        return Err(FetchError::NeedsConfirmation { bytes: total });
    }
    std::fs::create_dir_all(dir)?;
    let have = |f: &Remote| {
        let size = |p: PathBuf| p.metadata().map_or(0, |m| m.len());
        let part = size(dir.join(format!("{}.part", f.name)));
        part.max(size(dir.join(&f.name))).min(f.bytes)
    };
    let need: u64 = plan.files.iter().map(|f| f.bytes - have(f)).sum();
    check_space(dir, need)?;
    // A broken connection may take bytes back, hence one counter per file.
    let done: Vec<AtomicU64> = plan.files.iter().map(|_| AtomicU64::new(0)).collect();
    let report = |i: usize, n: u64| {
        done[i].store(n, Ordering::Relaxed);
        progress(done.iter().map(|d| d.load(Ordering::Relaxed)).sum(), total);
    };
    let files: Vec<(usize, &Remote)> = plan.files.iter().enumerate().collect();
    in_parallel(at_once.max(1), &files, |&(i, f)| {
        fetch_file(client, f, dir, &|n| report(i, n))?;
        report(i, f.bytes);
        Ok(())
    })?;
    write_record(plan, dir)
}

/// Fails when `need` more bytes would fill the disk.
pub fn check_space(dir: &Path, need: u64) -> Result<()> {
    if need > 0
        && let Some(free) = free_space(dir)?
        && free < need.saturating_add(RESERVE)
    {
        return Err(FetchError::NoSpace {
            need: need.saturating_add(RESERVE),
            free,
        });
    }
    Ok(())
}

#[cfg(unix)]
fn free_space(dir: &Path) -> Result<Option<u64>> {
    let s = rustix::fs::statvfs(dir).map_err(std::io::Error::from)?;
    Ok(Some(s.f_bavail.saturating_mul(s.f_frsize)))
}

#[cfg(not(unix))]
fn free_space(_: &Path) -> Result<Option<u64>> {
    Ok(None)
}

/// Newest version of a source of a region that is here in full, with its
/// directory. [`download`] writes the record last, so its list decides.
pub fn downloaded(data: &Path, source: &Source, region: &str) -> Option<(String, PathBuf)> {
    let root = data.join("sources").join(source.id).join(region);
    let mut found: Vec<(String, PathBuf)> = std::fs::read_dir(root)
        .ok()?
        .filter_map(|e| {
            let e = e.ok()?;
            Some((e.file_name().into_string().ok()?, e.path()))
        })
        .filter(|(_, dir)| complete(dir) == Some(true))
        .collect();
    found.sort_unstable(); // Versions are dates, YYMMDD.
    found.pop()
}

fn complete(dir: &Path) -> Option<bool> {
    let record = std::fs::read(dir.join("source.json")).ok()?;
    let record: serde_json::Value = serde_json::from_slice(&record).ok()?;
    let files = record["files"].as_array()?;
    let here = |f: &serde_json::Value| {
        let size = dir.join(f["name"].as_str()?).metadata().ok()?.len();
        Some(f["bytes"].as_u64()? == size)
    };
    Some(!files.is_empty() && files.iter().all(|f| here(f) == Some(true)))
}

/// Where the files came from and under which terms, next to the files.
fn write_record(plan: &Plan, dir: &Path) -> Result<()> {
    let files = serde_json::to_value(&plan.files).map_err(std::io::Error::from)?;
    let same = |k: &serde_json::Value| k["files"] == files;
    if record(dir).as_ref().is_some_and(same) {
        return Ok(());
    }
    put_record(
        plan.source,
        &plan.region,
        &plan.version,
        plan.source.license,
        &files,
        dir,
    )
}

fn record(dir: &Path) -> Option<serde_json::Value> {
    serde_json::from_slice(&std::fs::read(dir.join("source.json")).ok()?).ok()
}

/// Adds `new` files to the record of a version that is filled in steps. Files
/// of the same name are replaced; those that are gone are forgotten.
pub(crate) fn write_files(
    source: &Source,
    region: &str,
    version: &str,
    license: &str,
    new: Vec<serde_json::Value>,
    dir: &Path,
) -> Result<()> {
    let mut files = match record(dir) {
        Some(mut r) => r["files"].as_array_mut().map(std::mem::take),
        None => None,
    }
    .unwrap_or_default();
    files.retain(|f| {
        let here = f["name"].as_str().is_some_and(|n| dir.join(n).is_file());
        here && new.iter().all(|n| n["name"] != f["name"])
    });
    files.extend(new);
    files.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    put_record(source, region, version, license, &files.into(), dir)
}

fn put_record(
    source: &Source,
    region: &str,
    version: &str,
    license: &str,
    files: &serde_json::Value,
    dir: &Path,
) -> Result<()> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let text = serde_json::json!({
        "id": source.id, "region": region, "version": version,
        "license": license, "attribution": source.attribution,
        "notice": source.notice, "terms": source.url,
        "downloaded": now, "files": files,
    });
    let tmp = dir.join(".source.json.part");
    std::fs::write(&tmp, format!("{text:#}\n"))?;
    std::fs::rename(tmp, dir.join("source.json"))?;
    Ok(())
}

/// The record of one file of a version if the file is here in full.
pub(crate) fn recorded(dir: &Path, name: &str) -> Option<serde_json::Value> {
    let mut r = record(dir)?;
    let f = r["files"]
        .as_array_mut()?
        .iter_mut()
        .find(|f| f["name"] == name)?;
    let size = dir.join(name).metadata().ok()?.len();
    (f["bytes"] == size).then(|| f.take())
}

/// License written in the record of a version; imported files name their own.
pub fn recorded_license(dir: &Path) -> Option<String> {
    Some(record(dir)?["license"].as_str()?.to_owned())
}

/// Puts files that are already on this machine where [`download`] would have
/// put them: the way into a closed network. `license` is the identifier of
/// the terms of these files.
pub fn import(
    data: &Path,
    source: &'static Source,
    region: &str,
    version: &str,
    license: &str,
    files: &[PathBuf],
) -> Result<PathBuf> {
    if registry::source(source.id) != Some(source) {
        return Err(FetchError::UnknownSource(source.id.into()));
    }
    let dir = source_dir(data, source, region, version);
    std::fs::create_dir_all(&dir)?;
    let mut records = Vec::new();
    for path in files {
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if !plain(name) {
            return Err(FetchError::Unknown("a safe file name"));
        }
        let mut from = patient::open(path)?;
        check_space(&dir, from.get_ref().metadata()?.len())?;
        let part = dir.join(format!("{name}.part"));
        let mut to = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(&part)?;
        let bytes = std::io::copy(&mut from, &mut to)?;
        to.seek(SeekFrom::Start(0))?;
        let sum = Checksum::Sha256(hash::<Sha256>(&mut to)?);
        to.sync_all()?;
        std::fs::rename(&part, dir.join(name))?;
        records.push(serde_json::json!({
            "name": name, "url": null, "bytes": bytes, "checksum": sum,
        }));
    }
    write_files(source, region, version, license, records, &dir)?;
    Ok(dir)
}

/// Records a file that was made here out of files of the source, not brought.
pub fn record_made(
    source: &'static Source,
    region: &str,
    version: &str,
    name: &str,
    dir: &Path,
) -> Result<()> {
    let mut file = File::open(dir.join(name))?;
    let record = serde_json::json!({
        "name": name, "url": null, "bytes": file.metadata()?.len(),
        "checksum": Checksum::Sha256(hash::<Sha256>(&mut file)?),
    });
    write_files(source, region, version, source.license, vec![record], dir)
}

/// GeoNames of a country: places, and their names by language.
pub fn plan_geonames(client: &Client, region: &Region) -> Result<Plan> {
    let code = region
        .country
        .and_then(registry::iso2)
        .ok_or_else(|| FetchError::NotACountry("GeoNames", region.id.into()))?;
    let base = "https://download.geonames.org/export/dump";
    let wanted = [
        (format!("{code}.zip"), format!("{base}/{code}.zip")),
        (
            format!("{code}-names.zip"),
            format!("{base}/alternatenames/{code}.zip"),
        ),
    ];
    let mut files = Vec::new();
    let mut version = String::new();
    for (name, url) in wanted {
        let head = client.head(&url)?;
        let bytes = head.size()?;
        let day = head.modified.as_deref().and_then(yymmdd);
        let day = day.ok_or(FetchError::Unknown("the date of the file"))?;
        version = version.max(day);
        let checksum = Checksum::Unpublished;
        files.push(Remote {
            name,
            url,
            bytes,
            checksum,
        });
    }
    Ok(Plan {
        source: &registry::GEONAMES,
        region: region.id.into(),
        version,
        files,
    })
}

/// MD5 of a file as the OSM mirrors write it.
pub fn md5_of(path: &Path) -> Result<String> {
    hash::<Md5>(&mut patient::open(path)?)
}

/// SHA-256 of a file in small letters.
pub fn sha256_of(path: &Path) -> Result<String> {
    hash::<Sha256>(&mut patient::open(path)?)
}

/// Whether a file has the size and the sum that a plan says.
pub fn is_whole(path: &Path, f: &Remote) -> Result<bool> {
    let mut file = File::open(path)?;
    Ok(file.metadata()?.len() == f.bytes && matches(&mut file, &f.checksum)?)
}

fn hash<D: Digest>(file: &mut impl Read) -> Result<String> {
    let mut h = D::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        match file.read(&mut buf)? {
            0 => break,
            n => h.update(&buf[..n]),
        }
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn matches(file: &mut File, sum: &Checksum) -> Result<bool> {
    file.seek(SeekFrom::Start(0))?;
    Ok(match sum {
        Checksum::Md5(want) => hash::<Md5>(file)? == *want,
        Checksum::Sha256(want) => hash::<Sha256>(file)? == *want,
        Checksum::Unpublished => true,
    })
}

/// Names come from servers and users: only plain file names are acceptable.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn fetch_file(client: &Client, f: &Remote, dir: &Path, progress: &dyn Fn(u64)) -> Result<()> {
    if !plain(&f.name) {
        return Err(FetchError::Unknown("a safe file name"));
    }
    let target = dir.join(&f.name);
    if let Ok(mut have) = File::open(&target)
        && have.metadata()?.len() == f.bytes
        && matches(&mut have, &f.checksum)?
    {
        return Ok(());
    }
    let part = dir.join(format!("{}.part", f.name));
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&part)?;
    match file.try_lock() {
        Ok(()) => {}
        Err(std::fs::TryLockError::WouldBlock) => return Err(FetchError::Busy(target)),
        Err(std::fs::TryLockError::Error(e)) => return Err(e.into()),
    }
    let mut idle = 0;
    loop {
        let have = file.metadata()?.len();
        if have == f.bytes {
            break;
        }
        if have > f.bytes {
            file.set_len(0)?;
        }
        let outcome = transfer(client, f, &mut file, progress);
        if file.metadata()?.len() == f.bytes {
            break;
        }
        // A connection that brought new data earns a fresh set of attempts.
        idle = if file.metadata()?.len() > have {
            0
        } else {
            idle + 1
        };
        match outcome {
            Err(e @ (FetchError::Io(_) | FetchError::Unknown(_))) => return Err(e),
            Err(e) if idle >= client.attempts => return Err(e),
            Ok(()) if idle >= client.attempts => {
                return Err(FetchError::Http {
                    url: f.url.clone(),
                    reason: "the server keeps closing the connection".into(),
                });
            }
            _ => std::thread::sleep(client.pause * 2u32.pow(idle.min(5))),
        }
    }
    if !matches(&mut file, &f.checksum)? {
        std::fs::remove_file(&part)?;
        return Err(FetchError::Checksum(f.name.clone()));
    }
    file.sync_all()?;
    std::fs::rename(&part, &target)?;
    #[cfg(unix)]
    File::open(dir)?.sync_all()?;
    Ok(())
}

/// One request: continues the file from its present length.
fn transfer(client: &Client, f: &Remote, file: &mut File, progress: &dyn Fn(u64)) -> Result<()> {
    let fail = |reason: String| FetchError::Http {
        url: f.url.clone(),
        reason,
    };
    let mut have = file.metadata()?.len();
    let mut req = client.agent.get(&f.url);
    if have > 0 {
        req = req.header("range", format!("bytes={have}-"));
    }
    let mut r = req.call().map_err(|e| fail(e.to_string()))?;
    match r.status().as_u16() {
        // The checksum of the whole file decides whether the pieces fit, so
        // a file replaced on the server in between cannot slip through.
        206 if header(&r, "content-range")
            .is_some_and(|v| v == format!("bytes {have}-{}/{}", f.bytes - 1, f.bytes)) => {}
        200 => have = 0, // no support for ranges: start over
        206 | 416 => {
            file.set_len(0)?;
            return Err(fail("the server has another version of the file".into()));
        }
        s => return Err(fail(format!("status {s}"))),
    }
    file.set_len(have)?;
    file.seek(SeekFrom::Start(have))?;
    let mut body = Paced(r.body_mut().as_reader(), client.pace.as_ref());
    let mut buf = vec![0; 1 << 17];
    loop {
        let n = match body.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) => n,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(fail(e.to_string())),
        };
        if have + n as u64 > f.bytes {
            file.set_len(0)?;
            return Err(fail("more data than announced".into()));
        }
        file.write_all(&buf[..n])?;
        have += n as u64;
        progress(have);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;
    use std::sync::Mutex;

    /// A small web server that can misbehave.
    #[derive(Clone, Copy, Default)]
    struct Mode {
        /// Close the connection after this many body bytes.
        cut: Option<usize>,
        no_ranges: bool,
        /// Damage the body.
        flip: bool,
        /// Say this many bytes in the headers of HEAD.
        claim: Option<u64>,
        /// Tag of the files instead of their MD5.
        etag: Option<&'static str>,
    }

    struct Server {
        base: String,
        log: Arc<Mutex<Vec<String>>>,
    }

    fn body() -> Vec<u8> {
        (0..300_000u32)
            .flat_map(|i| i.wrapping_mul(i).to_le_bytes())
            .collect()
    }

    fn serve(mode: Mode) -> Server {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", l.local_addr().unwrap());
        let log = Arc::new(Mutex::new(Vec::new()));
        let seen = log.clone();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut s = s.unwrap();
                let mut lines = BufReader::new(s.try_clone().unwrap()).lines();
                let first = lines.next().and_then(|l| l.ok()).unwrap_or_default();
                let mut from = 0;
                for l in lines.map_while(|l| l.ok()).take_while(|l| !l.is_empty()) {
                    if let Some(v) = l.to_ascii_lowercase().strip_prefix("range: bytes=") {
                        from = v.trim_end_matches('-').parse().unwrap();
                    }
                }
                seen.lock().unwrap().push(format!("{first} {from}"));
                let mut data = body();
                let mut say = |head: String, body: &[u8]| {
                    let _ = s
                        .write_all(head.as_bytes())
                        .and_then(|()| s.write_all(body));
                };
                if first.contains("-latest.osm.pbf ") {
                    let h = "HTTP/1.1 307 Moved\r\nLocation: /x/land-261221.osm.pbf\r\n";
                    say(
                        format!("{h}Content-Length: 0\r\nConnection: close\r\n\r\n"),
                        b"",
                    );
                } else if first.contains(".md5 ") {
                    let sum = format!("{}  land.osm.pbf\n", md5(&data));
                    let n = sum.len();
                    say(
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n"
                        ),
                        sum.as_bytes(),
                    );
                } else if first.contains("_W") {
                    let h = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n";
                    say(format!("{h}Connection: close\r\n\r\n"), b"");
                } else {
                    let all = data.len();
                    let etag = mode.etag.map_or_else(|| md5(&data), Into::into);
                    if mode.flip {
                        data[77] ^= 1;
                    }
                    let head = if from > 0 && !mode.no_ranges {
                        data.drain(..from);
                        format!(
                            "HTTP/1.1 206 Part\r\nContent-Range: bytes {from}-{}/{all}\r\n",
                            all - 1
                        )
                    } else {
                        "HTTP/1.1 200 OK\r\n".into()
                    };
                    let is_head = first.starts_with("HEAD");
                    let n = mode.claim.filter(|_| is_head).unwrap_or(data.len() as u64);
                    data.truncate(mode.cut.unwrap_or(usize::MAX));
                    if is_head {
                        data.clear();
                    }
                    let more = format!(
                        "ETag: \"{etag}\"\r\nLast-Modified: Mon, 09 May 2022 14:23:38 GMT\r\n"
                    );
                    say(
                        format!("{head}{more}Content-Length: {n}\r\nConnection: close\r\n\r\n"),
                        &data,
                    );
                }
            }
        });
        Server { base, log }
    }

    fn md5(d: &[u8]) -> String {
        Md5::digest(d).iter().map(|b| format!("{b:02x}")).collect()
    }

    fn client() -> Client {
        Client::for_tests()
    }

    fn plan(s: &Server) -> Plan {
        plan_osm(
            &client(),
            "land",
            &format!("{}/x/land-latest.osm.pbf", s.base),
        )
        .unwrap()
    }

    #[test]
    fn plans_and_downloads_a_version() {
        let s = serve(Mode::default());
        let dir = tempfile::tempdir().unwrap();
        let p = plan(&s);
        assert_eq!((p.version.as_str(), p.bytes()), ("261221", 1_200_000));
        let out = download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert!(out.ends_with("sources/osm/land/261221"));
        assert_eq!(
            std::fs::read(out.join("land-261221.osm.pbf")).unwrap(),
            body()
        );
        let record = std::fs::read_to_string(out.join("source.json")).unwrap();
        assert!(record.contains("ODbL-1.0"));
        // The second time nothing is transferred.
        let n = s.log.lock().unwrap().len();
        download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert_eq!(s.log.lock().unwrap().len(), n);
    }

    #[test]
    fn resumes_after_a_broken_connection() {
        let s = serve(Mode {
            cut: Some(500_000),
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let p = plan(&s);
        s.log.lock().unwrap().clear();
        let out = download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(out.join(&p.files[0].name)).unwrap(), body());
        let log = s.log.lock().unwrap();
        assert_eq!(log.len(), 3, "{log:?}");
        assert!(
            log[1].ends_with(" 500000") && log[2].ends_with(" 1000000"),
            "{log:?}"
        );
    }

    #[test]
    fn resumes_a_part_left_by_an_earlier_run() {
        let s = serve(Mode::default());
        let dir = tempfile::tempdir().unwrap();
        let p = plan(&s);
        let at = p.dir(dir.path());
        std::fs::create_dir_all(&at).unwrap();
        let part = at.join(format!("{}.part", p.files[0].name));
        std::fs::write(&part, &body()[..700_000]).unwrap();
        download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert!(s.log.lock().unwrap().last().unwrap().ends_with(" 700000"));
        assert!(!part.exists());
        // A part of something else is found out by the checksum.
        std::fs::remove_file(at.join(&p.files[0].name)).unwrap();
        std::fs::write(&part, vec![1; 700_000]).unwrap();
        let e = download(&client(), &p, dir.path(), None, &|_, _| {});
        assert!(matches!(e, Err(FetchError::Checksum(_))), "{e:?}");
        assert!(!part.exists() && !at.join(&p.files[0].name).exists());
        download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
    }

    #[test]
    fn a_server_without_ranges_starts_over() {
        let s = serve(Mode {
            no_ranges: true,
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let p = plan(&s);
        let at = p.dir(dir.path());
        std::fs::create_dir_all(&at).unwrap();
        let part = at.join(format!("{}.part", p.files[0].name));
        std::fs::write(part, &body()[..700_000]).unwrap();
        download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert_eq!(std::fs::read(at.join(&p.files[0].name)).unwrap(), body());
        // And one that never gets to the end is given up.
        let s = serve(Mode {
            no_ranges: true,
            cut: Some(1000),
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let e = download(&client(), &plan(&s), dir.path(), None, &|_, _| {});
        assert!(matches!(e, Err(FetchError::Http { .. })), "{e:?}");
    }

    #[test]
    fn damage_is_never_published() {
        let s = serve(Mode {
            flip: true,
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let p = plan(&s);
        let e = download(&client(), &p, dir.path(), None, &|_, _| {});
        assert!(matches!(e, Err(FetchError::Checksum(_))));
        assert_eq!(std::fs::read_dir(p.dir(dir.path())).unwrap().count(), 0);
    }

    #[test]
    fn large_and_unlicensed_downloads_are_refused() {
        let s = serve(Mode {
            claim: Some(96_463_946_993),
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let mut p = plan(&s);
        s.log.lock().unwrap().clear();
        for confirmed in [None, Some(1), Some(96_463_946_992)] {
            let e = download(&client(), &p, dir.path(), confirmed, &|_, _| {});
            assert!(matches!(
                e,
                Err(FetchError::NeedsConfirmation {
                    bytes: 96_463_946_993
                })
            ));
        }
        static OTHER: Source = Source {
            id: "somewhere",
            name: "?",
            license: "?",
            attribution: "",
            url: "",
            share_alike: false,
            mergeable: false,
            namespace: 0,
            notice: "",
        };
        p.source = &OTHER;
        let e = download(&client(), &p, dir.path(), Some(u64::MAX), &|_, _| {});
        assert!(matches!(e, Err(FetchError::UnknownSource(_))));
        assert!(s.log.lock().unwrap().is_empty());
        // Plain HTTP is only for these tests.
        assert!(
            plan_osm(
                &Client::default(),
                "x",
                &format!("{}/x-latest.osm.pbf", s.base)
            )
            .is_err()
        );
    }

    #[test]
    fn hostile_file_names_are_refused() {
        let s = serve(Mode::default());
        let dir = tempfile::tempdir().unwrap();
        for name in ["../evil", "", ".hidden", "a/b"] {
            let mut p = plan(&s);
            p.files[0].name = name.into();
            assert!(download(&client(), &p, dir.path(), None, &|_, _| {}).is_err());
        }
    }

    fn heights(s: &Server, cells: &[(i32, i32)]) -> Result<(Plan, usize)> {
        plan_cells(&client(), &s.base, "land", cells)
    }

    #[test]
    fn elevation_cells_arrive_in_parallel_and_resume() {
        let s = serve(Mode {
            cut: Some(700_000),
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let cells: Vec<(i32, i32)> = (70..80).map(|w| (w, 43)).chain([(-3, 43)]).collect();
        let (p, missing) = heights(&s, &cells).unwrap();
        assert_eq!(
            (p.version.as_str(), p.files.len(), missing),
            ("220509", 10, 1)
        );
        assert_eq!(p.source.id, "copernicus-dem");
        assert_eq!(p.bytes(), 12_000_000);
        assert_eq!(downloaded(dir.path(), p.source, "land"), None);
        let most = Mutex::new((0, 0));
        let progress = |n: u64, all: u64| {
            let mut m = most.lock().unwrap();
            *m = (m.0.max(n), all);
        };
        let out = download(&client(), &p, dir.path(), None, &progress).unwrap();
        assert_eq!(*most.lock().unwrap(), (p.bytes(), p.bytes()));
        for f in &p.files {
            assert_eq!(std::fs::read(out.join(&f.name)).unwrap(), body());
        }
        let resumed = |l: &&String| l.ends_with(" 700000");
        assert_eq!(s.log.lock().unwrap().iter().filter(resumed).count(), 10);
        let record = std::fs::read_to_string(out.join("source.json")).unwrap();
        assert!(record.contains("© DLR e.V. 2010-2014") && record.contains("liability"));
        // Complete only while every listed file is here.
        let have = downloaded(dir.path(), p.source, "land");
        assert_eq!(have, Some(("220509".into(), out.clone())));
        std::fs::remove_file(out.join(&p.files[3].name)).unwrap();
        assert_eq!(downloaded(dir.path(), p.source, "land"), None);
        s.log.lock().unwrap().clear();
        download(&client(), &p, dir.path(), None, &|_, _| {}).unwrap();
        assert_eq!(s.log.lock().unwrap().len(), 2); // One file, in two pieces.
    }

    #[test]
    fn doubtful_elevation_files_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let s = serve(Mode {
            flip: true,
            ..Mode::default()
        });
        let (p, _) = heights(&s, &[(76, 43), (77, 43)]).unwrap();
        let e = download(&client(), &p, dir.path(), None, &|_, _| {});
        assert!(matches!(e, Err(FetchError::Checksum(_))), "{e:?}");
        assert_eq!(downloaded(dir.path(), p.source, "land"), None);
        // The tag of an object of several pieces is not a sum of the file.
        let s = serve(Mode {
            etag: Some("147cfa0ee1c18570d702aa6371d7f224-5"),
            ..Mode::default()
        });
        assert!(heights(&s, &[(76, 43)]).is_err());
        assert!(matches!(
            heights(&s, &[(-3, 43)]),
            Err(FetchError::NoTerrain(_))
        ));
    }

    #[test]
    fn a_full_disk_is_noticed_before_the_download() {
        let s = serve(Mode {
            claim: Some(1 << 60),
            ..Mode::default()
        });
        let dir = tempfile::tempdir().unwrap();
        let (p, _) = heights(&s, &[(76, 43)]).unwrap();
        s.log.lock().unwrap().clear();
        let e = download(&client(), &p, dir.path(), Some(u64::MAX), &|_, _| {});
        if cfg!(unix) {
            assert!(matches!(e, Err(FetchError::NoSpace { .. })), "{e:?}");
            assert!(s.log.lock().unwrap().is_empty());
        }
    }

    #[test]
    fn local_files_take_the_place_of_a_download() {
        let dir = tempfile::tempdir().unwrap();
        let (a, b) = (dir.path().join("a.csv"), dir.path().join("b.csv"));
        std::fs::write(&a, "one").unwrap();
        std::fs::write(&b, "two").unwrap();
        let source = &registry::OPENADDRESSES;
        let put = |f: &Path| import(dir.path(), source, "land", "261221", "CC0-1.0", &[f.into()]);
        put(&a).unwrap();
        let at = put(&b).unwrap(); // in two steps
        assert_eq!(recorded_license(&at).as_deref(), Some("CC0-1.0"));
        let have = downloaded(dir.path(), source, "land");
        assert_eq!(have, Some(("261221".into(), at.clone())));
        std::fs::remove_file(at.join("a.csv")).unwrap();
        assert_eq!(downloaded(dir.path(), source, "land"), None);
        let hidden = dir.path().join(".x");
        std::fs::write(&hidden, "x").unwrap();
        assert!(put(&hidden).is_err());
        assert!(put(&dir.path().join("missing")).is_err());
    }

    #[test]
    fn dates_of_http() {
        let d = |t| yymmdd(t);
        assert_eq!(
            d("Mon, 09 May 2022 14:23:38 GMT").as_deref(),
            Some("220509")
        );
        for bad in ["", "Mon, 09", "Mon, 09 anF 2022 1", "Mon, 32 Jan 2022 1"] {
            assert_eq!(d(bad), None);
        }
    }

    #[test]
    fn no_faster_than_told() {
        let c = Client::for_tests().at_most(Some(1_000_000));
        let began = Instant::now();
        let mut all = Vec::new();
        let mut body = Paced(&[7u8; 300_000][..], c.pace.as_ref());
        body.read_to_end(&mut all).unwrap();
        assert_eq!(all.len(), 300_000);
        assert!(began.elapsed() >= Duration::from_millis(200));
    }

    #[test]
    fn files_go_where_the_caller_says() {
        let tmp = tempfile::tempdir().unwrap();
        let s = serve(Mode::default());
        let p = plan(&s);
        assert_eq!(client().size_of(&p.files[0].url).unwrap(), p.bytes());
        let dir = tmp.path().join("here");
        download_into(&client(), &p, &dir, 1, None, &|_, _| {}).unwrap();
        let file = dir.join(&p.files[0].name);
        assert!(is_whole(&file, &p.files[0]).unwrap());
        assert_eq!(sha256_of(&file).unwrap().len(), 64);
        let mut bad = body();
        bad[5] ^= 1;
        std::fs::write(&file, bad).unwrap();
        assert!(!is_whole(&file, &p.files[0]).unwrap());
        std::fs::write(&file, "short").unwrap();
        assert!(!is_whole(&file, &p.files[0]).unwrap());
    }
}
