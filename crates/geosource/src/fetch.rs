//! Downloads of source files: resumable, verified, published atomically.
//!
//! A download is planned first ([`plan_region`], [`plan_natural_earth`]): the
//! plan knows every address, size and checksum. [`download`] refuses a large
//! plan until the caller repeats its size as a confirmation.

use crate::registry::{self, Region, Source};
use md5::Md5;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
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
}

type Result<T> = std::result::Result<T, FetchError>;

/// Plans up to this size need no confirmation.
pub const FREE_LIMIT: u64 = 100_000_000;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Checksum {
    /// What the OSM mirrors publish. Finds damage, not forgery; HTTPS is
    /// what vouches for the origin.
    Md5(String),
    Sha256(String),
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
        data.join("sources")
            .join(self.source.id)
            .join(&self.region)
            .join(&self.version)
    }
}

pub struct Client {
    agent: ureq::Agent,
    /// Attempts without any new data before giving up.
    attempts: u32,
    pause: Duration,
}

impl Default for Client {
    fn default() -> Self {
        Self::new(true, 6, Duration::from_secs(2))
    }
}

impl Client {
    // The provider is the one the server uses. It lacks only post-quantum key
    // exchange, and everything we download is public anyway.
    #[allow(deprecated)]
    fn new(https_only: bool, attempts: u32, pause: Duration) -> Self {
        let tls = ureq::tls::TlsConfig::builder()
            .root_certs(ureq::tls::RootCerts::PlatformVerifier)
            .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .build();
        let agent = ureq::Agent::config_builder()
            .https_only(https_only)
            .http_status_as_error(false)
            .tls_config(tls)
            .user_agent(concat!("geosource/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Some(Duration::from_secs(20)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
            // A stalled connection ends here; the next one resumes.
            .timeout_recv_body(Some(Duration::from_secs(900)))
            .build()
            .into();
        Self {
            agent,
            attempts,
            pause,
        }
    }

    /// Final address after redirects, and the size.
    fn head(&self, url: &str) -> Result<(String, u64)> {
        let fail = |reason: String| FetchError::Http {
            url: url.into(),
            reason,
        };
        let r = self
            .agent
            .head(url)
            .call()
            .map_err(|e| fail(e.to_string()))?;
        if r.status() != 200 {
            return Err(fail(format!("status {}", r.status())));
        }
        let bytes = header(&r, "content-length")
            .and_then(|v| v.parse().ok())
            .ok_or(FetchError::Unknown("the size of the file"))?;
        Ok((r.get_uri().to_string(), bytes))
    }

    fn text(&self, url: &str) -> Result<String> {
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
            .limit(64 * 1024)
            .read_to_string()
            .map_err(|e| fail(e.to_string()))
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
    let (url, bytes) = client.head(latest)?;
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
    let sum = client.text(&format!("{base}/{name}.md5"))?;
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
    if registry::source(plan.source.id) != Some(plan.source) {
        return Err(FetchError::UnknownSource(plan.source.id.into()));
    }
    let total = plan.bytes();
    if total > FREE_LIMIT && confirmed.is_none_or(|c| c < total) {
        return Err(FetchError::NeedsConfirmation { bytes: total });
    }
    let dir = plan.dir(data);
    std::fs::create_dir_all(&dir)?;
    let mut before = 0;
    for f in &plan.files {
        fetch_file(client, f, &dir, &|n| progress(before + n, total))?;
        before += f.bytes;
        progress(before, total);
    }
    write_record(plan, &dir)?;
    Ok(dir)
}

/// Where the files came from and under which terms, next to the files.
fn write_record(plan: &Plan, dir: &Path) -> Result<()> {
    let path = dir.join("source.json");
    if path.exists() {
        return Ok(());
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let text = serde_json::json!({
        "id": plan.source.id, "region": plan.region, "version": plan.version,
        "license": plan.source.license, "attribution": plan.source.attribution,
        "terms": plan.source.url, "downloaded": now, "files": plan.files,
    });
    let tmp = dir.join(".source.json.part");
    std::fs::write(&tmp, format!("{text:#}\n"))?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

fn hash<D: Digest>(file: &mut File) -> Result<String> {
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
    })
}

fn fetch_file(client: &Client, f: &Remote, dir: &Path, progress: &dyn Fn(u64)) -> Result<()> {
    // Names come from servers: only plain file names are acceptable.
    let plain = !f.name.is_empty()
        && !f.name.starts_with('.')
        && f.name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
    if !plain {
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
    let mut body = r.body_mut().as_reader();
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
                } else {
                    let all = data.len();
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
                    say(
                        format!("{head}Content-Length: {n}\r\nConnection: close\r\n\r\n"),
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
        Client::new(false, 3, Duration::from_millis(1))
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
}
