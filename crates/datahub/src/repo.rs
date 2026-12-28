//! A repository of packages: `catalog.json`, its signature `catalog.json.sig`
//! and `packages/*.jmp`, see `docs/P1_OPEN_DATA.md`, part 7. Any web server
//! can give it out: nothing is believed before the signature is checked.

use dataengine::net::{Client, Get, NetError, Policy};
use mappackage::{Changes, Control, LayerRecord, PackageInfo, PackageKind, Run, TrustStore};
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zeroize::Zeroizing;

pub const CATALOG: &str = "catalog.json";
pub const SIGNATURE: &str = "catalog.json.sig";
pub const PACKAGES: &str = "packages";
pub const SCHEMA: u32 = 1;
const MAX_CATALOG: u64 = 8 << 20;
/// Left free when a package is downloaded.
const RESERVE: u64 = 64 << 20;

#[derive(Debug, thiserror::Error)]
pub enum RepoError {
    #[error(transparent)]
    Net(#[from] NetError),
    /// Signature, trust, space, pause, cancellation, files.
    #[error(transparent)]
    Package(#[from] mappackage::Error),
    #[error("the catalogue is not valid: {0}")]
    Catalog(String),
    #[error("the catalogue is older than one seen before: {issued} against {seen}")]
    Older { issued: String, seen: String },
    #[error("the repository asks for a token")]
    TokenNeeded,
    #[error("the repository does not accept the token")]
    TokenRefused,
    /// Nothing was sent.
    #[error("a token is not sent over plain http: the address of the repository has to be https")]
    TokenNeedsHttps,
}

impl RepoError {
    /// A stable name for programs.
    pub fn code(&self) -> Cow<'static, str> {
        match self {
            Self::Net(e) => e.code().into(),
            Self::Package(e) => e.code().into(),
            Self::Catalog(_) => "bad_catalog".into(),
            Self::Older { .. } => "catalog_older".into(),
            Self::TokenNeeded => "token_needed".into(),
            Self::TokenRefused => "token_refused".into(),
            Self::TokenNeedsHttps => "token_needs_https".into(),
        }
    }
}

pub type Result<T, E = RepoError> = std::result::Result<T, E>;

/// Times are RFC 3339 in UTC to the second, so they compare as texts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Catalog {
    pub schema: u32,
    pub issued: String,
    pub packages: Vec<Entry>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Name of the file in `packages/`.
    pub file: String,
    pub kind: PackageKind,
    /// Of the dataset, or of the series of packages of layers.
    pub id: String,
    pub version: String,
    /// The version that has to be installed before.
    #[serde(default)]
    pub base: Option<String>,
    pub bytes: u64,
    pub blake3: String,
    pub packed: String,
    #[serde(default)]
    pub obtained: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
    #[serde(default)]
    pub bbox: Option<[f64; 4]>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    #[serde(default)]
    pub changes: Option<Changes>,
    #[serde(default)]
    pub layers: Vec<LayerRecord>,
    #[serde(default)]
    pub sources: Vec<SourceRef>,
    /// The oldest version of the program that can install it.
    pub platform: String,
}

/// Where the data of a package is from, for people.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SourceRef {
    pub id: String,
    pub version: String,
    pub license: String,
    pub attribution: String,
    pub url: String,
}

impl Entry {
    pub fn new(file: &str, blake3: String, i: PackageInfo) -> Self {
        Self {
            file: file.into(),
            kind: i.kind,
            id: i.dataset,
            version: i.version,
            base: i.base,
            bytes: i.bytes,
            blake3,
            packed: i.packed.unwrap_or(i.created),
            obtained: i.obtained,
            region: i.region,
            bbox: i.bbox,
            names: i.names,
            changes: i.changes,
            layers: i.layers,
            sources: i
                .sources
                .into_iter()
                .map(|s| SourceRef {
                    id: s.id,
                    version: s.version,
                    license: s.license,
                    attribution: s.attribution,
                    url: s.url,
                })
                .collect(),
            platform: i.platform,
        }
    }

    fn check(&self) -> Result<(), String> {
        let plain = |n: &str| {
            (1..=200).contains(&n.len())
                && !n.starts_with('.')
                && n.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        };
        if !plain(&self.file) || !self.file.ends_with(".jmp") {
            return Err(format!("bad file name {:?}", self.file));
        }
        if !plain(&self.id) || !plain(&self.version) || self.base.iter().any(|b| !plain(b)) {
            return Err(format!("bad name of {}", self.file));
        }
        let hash = self.blake3.len() == 64 && self.blake3.bytes().all(|b| b.is_ascii_hexdigit());
        if !hash || self.bytes == 0 || !mappackage::is_time(&self.packed) {
            return Err(format!("bad record of {}", self.file));
        }
        Ok(())
    }
}

/// A catalogue whose signature is right.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Signed {
    pub catalog: Catalog,
    /// Name of the trusted key.
    pub signer: String,
}

/// Checks a catalogue. `seen` is `issued` of the newest one accepted before:
/// an older one would hide updates, so it is refused.
pub fn check(
    text: &[u8],
    signature: &[u8],
    trust: &TrustStore,
    seen: Option<&str>,
) -> Result<Signed> {
    let signer = mappackage::verify_text(text, signature, trust)?;
    let bad = |e: String| RepoError::Catalog(e);
    let schema: serde_json::Value = serde_json::from_slice(text).map_err(|e| bad(e.to_string()))?;
    if schema["schema"] != SCHEMA {
        return Err(bad("it is made for a newer program".into()));
    }
    let catalog: Catalog = serde_json::from_slice(text).map_err(|e| bad(e.to_string()))?;
    if !mappackage::is_time(&catalog.issued) {
        return Err(bad("time".into()));
    }
    let mut files = BTreeSet::new();
    for e in &catalog.packages {
        e.check().map_err(bad)?;
        if !files.insert(&e.file) {
            return Err(bad(format!("{} is repeated", e.file)));
        }
    }
    if let Some(seen) = seen
        && catalog.issued.as_str() < seen
    {
        return Err(RepoError::Older {
            issued: catalog.issued,
            seen: seen.into(),
        });
    }
    Ok(Signed { catalog, signer })
}

/// A repository on the network. All its calls block.
pub struct Repo {
    client: Client,
    url: String,
    /// Whether it may be in the organization's own network.
    may_be_internal: bool,
    token: Option<Zeroizing<String>>,
}

/// Whether a token may be sent there: encrypted, or without leaving the
/// machine. A name may mean anything, so `localhost` does not count.
fn may_carry_token(url: &str) -> bool {
    let Ok(u) = url.parse::<axum::http::Uri>() else {
        return false;
    };
    match u.scheme_str() {
        Some("https") => true,
        Some("http") => (u.host())
            .and_then(|h| h.trim_matches(['[', ']']).parse::<std::net::IpAddr>().ok())
            .is_some_and(|ip| ip.is_loopback()),
        _ => false,
    }
}

impl Repo {
    /// `url` is the directory with `catalog.json`.
    pub fn new(url: &str, policy: Policy) -> Self {
        Self {
            may_be_internal: !policy.internal.is_empty(),
            client: Client::new(policy),
            url: url.trim_end_matches('/').into(),
            token: None,
        }
    }

    /// Shows the token of a reader, made by `jmaps-hub token create`. It goes
    /// only to the server of the address: not over plain http, and not to
    /// where a redirect leads.
    pub fn with_token(mut self, token: Option<Zeroizing<String>>) -> Self {
        self.token = token;
        self
    }

    /// What every request of the repository has in it.
    fn request(&self, path: &str) -> Result<Get> {
        let bearer = |t: &Zeroizing<String>| Zeroizing::new(format!("Bearer {}", t.as_str()));
        if self.token.is_some() && !may_carry_token(&self.url) {
            return Err(RepoError::TokenNeedsHttps);
        }
        Ok(Get {
            url: format!("{}/{path}", self.url),
            key: (self.token.as_ref()).map(|t| ("authorization".into(), bearer(t))),
            ..Get::default()
        })
    }

    fn refused(&self, e: NetError) -> RepoError {
        match (e, &self.token) {
            (NetError::Http(401), None) => RepoError::TokenNeeded,
            (NetError::Http(401), Some(_)) => RepoError::TokenRefused,
            (e, _) => e.into(),
        }
    }

    /// Tries the address as one of the organization, then as one of the
    /// internet; the client decides what the mode allows.
    fn either<T>(&self, mut f: impl FnMut(bool) -> Result<T, NetError>) -> Result<T, NetError> {
        if self.may_be_internal {
            match f(true) {
                Err(NetError::AddressForbidden) => {}
                r => return r,
            }
        }
        f(false)
    }

    fn small(&self, name: &str, max_bytes: u64) -> Result<Vec<u8>> {
        let mut get = self.request(name)?;
        get.max_bytes = max_bytes;
        self.either(|internal| {
            get.internal = internal;
            self.client.get(&get).map(|r| r.bytes)
        })
        .map_err(|e| self.refused(e))
    }

    /// Downloads and checks the catalogue, see [`check`].
    pub fn catalog(&self, trust: &TrustStore, seen: Option<&str>) -> Result<Signed> {
        let mut attempt = 0;
        loop {
            let text = self.small(CATALOG, MAX_CATALOG)?;
            let signature = self.small(SIGNATURE, 4096)?;
            match check(&text, &signature, trust, seen) {
                // The two files may be of different issues if the repository
                // is being published right now.
                Err(RepoError::Package(_)) if attempt < 2 => {
                    attempt += 1;
                    std::thread::sleep(Duration::from_secs(1));
                }
                r => return r,
            }
        }
    }

    /// Downloads a package into `dir` under its own name and checks its size
    /// and hash. An interrupted download is continued by the same call; what
    /// is ready is in `<file>.part`.
    pub fn download(&self, e: &Entry, dir: &Path, c: &dyn Control) -> Result<PathBuf> {
        e.check().map_err(RepoError::Catalog)?;
        let io = |path: &Path| {
            let path = path.to_owned();
            move |source| mappackage::Error::Io { path, source }
        };
        fs::create_dir_all(dir).map_err(io(dir))?;
        let out = dir.join(&e.file);
        if out.exists() && matches(&out, e, c)? {
            return Ok(out);
        }
        let part = dir.join(format!("{}.part", e.file));
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&part)
            .map_err(io(&part))?;
        let mut have = file.metadata().map_err(io(&part))?.len();
        // A part of another package under the same name shows in the hash.
        if have > e.bytes {
            file.set_len(0).map_err(io(&part))?;
            have = 0;
        }
        let need = e.bytes - have + RESERVE;
        let free = mappackage::free(dir)?;
        if need > free {
            return Err(mappackage::Error::NoSpace { need, free }.into());
        }
        steer(c)?;
        if have < e.bytes {
            let cancel = Arc::new(AtomicBool::new(false));
            let mut get = self.request(&format!("{PACKAGES}/{}", e.file))?;
            get.max_bytes = e.bytes;
            get.cancel = Some(cancel.clone());
            let r = self.either(|internal| {
                get.internal = internal;
                self.client.download_with(&get, &mut file, have, &mut |n| {
                    c.progress(n.min(e.bytes), e.bytes);
                    if c.state() != Run::Go {
                        cancel.store(true, Ordering::Relaxed);
                    }
                })
            });
            let _ = file.sync_all();
            if c.state() == Run::Cancel {
                let _ = fs::remove_file(&part);
            }
            // Its own answer to a request to stop is less exact than ours.
            steer(c)?;
            r.map_err(|e| self.refused(e))?;
        }
        drop(file);
        if !matches(&part, e, c)? {
            fs::remove_file(&part).map_err(io(&part))?;
            let what = format!("{} is not the file of the catalogue", e.file);
            return Err(mappackage::Error::Damaged(what).into());
        }
        fs::rename(&part, &out).map_err(io(&out))?;
        Ok(out)
    }
}

fn steer(c: &dyn Control) -> Result<(), mappackage::Error> {
    match c.state() {
        Run::Go => Ok(()),
        Run::Pause => Err(mappackage::Error::Paused),
        Run::Cancel => Err(mappackage::Error::Cancelled),
    }
}

fn matches(path: &Path, e: &Entry, c: &dyn Control) -> Result<bool> {
    let io = |source| mappackage::Error::Io {
        path: path.to_owned(),
        source,
    };
    let mut f = File::open(path).map_err(io)?;
    if f.metadata().map_err(io)?.len() != e.bytes {
        return Ok(false);
    }
    let mut h = blake3::Hasher::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        steer(c)?;
        match f.read(&mut buf).map_err(io)? {
            0 => break,
            n => h.update(&buf[..n]),
        };
    }
    Ok(h.finalize()
        .to_hex()
        .as_str()
        .eq_ignore_ascii_case(&e.blake3))
}

/// What a server has.
#[derive(Clone, Debug, Default)]
pub struct Installed {
    pub maps: BTreeMap<String, MapState>,
    pub layers: BTreeMap<String, LayerState>,
}

#[derive(Clone, Debug, Default)]
pub struct MapState {
    /// All versions on the disk: each can be a base.
    pub versions: BTreeSet<String>,
    /// Of the version in use: when it was packed, see
    /// [`mappackage::Receipt`], or else created.
    pub time: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct LayerState {
    pub version: u64,
    pub fetched: i64,
    /// All versions it keeps, also newer than the installed one after a
    /// rollback: an update can start from each.
    pub kept: BTreeSet<u64>,
}

/// How to come to the newest version of a map or of a series of layers.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Update {
    pub kind: PackageKind,
    pub id: String,
    pub version: String,
    pub packed: String,
    /// To install one after another: the way with the least to download.
    /// Empty if the repository has only updates for versions that are not here.
    pub packages: Vec<Entry>,
    pub bytes: u64,
    /// The newest version whole: if an update does not fit its base after all.
    pub full: Option<Entry>,
    /// The program is too old for the newest version; that one is described
    /// here, and `packages` is empty.
    pub platform_too_old: bool,
}

/// What of the catalogue is newer than what is installed.
pub fn updates(catalog: &Catalog, installed: &Installed) -> Vec<Update> {
    let mut series: BTreeMap<(bool, &str), Vec<&Entry>> = BTreeMap::new();
    for e in &catalog.packages {
        let key = (e.kind == PackageKind::Layers, e.id.as_str());
        series.entry(key).or_default().push(e);
    }
    let mut out = Vec::new();
    for ((_, id), mut list) in series {
        list.sort_by(|a, b| (&a.packed, &a.file).cmp(&(&b.packed, &b.file)));
        let Some(newest) = list.last().copied() else {
            continue;
        };
        let state = match newest.kind {
            PackageKind::Map => {
                let m = installed.maps.get(id).cloned().unwrap_or_default();
                if m.versions.contains(&newest.version)
                    || m.time.as_ref().is_some_and(|t| *t >= newest.packed)
                {
                    continue;
                }
                State::Map(m.versions, m.time)
            }
            PackageKind::Layers => {
                let newer = |l: &LayerRecord| {
                    (installed.layers.get(&l.source)).is_none_or(|have| l.fetched > have.fetched)
                };
                if !newest.layers.iter().any(newer) {
                    continue;
                }
                State::Layers(installed.layers.clone())
            }
        };
        let too_old = !mappackage::supported(&newest.platform);
        // The same version may be offered whole and as an update.
        let same = |e: &&&Entry| e.version == newest.version;
        let packages = if too_old {
            Vec::new()
        } else {
            cheapest(&list, state, &newest.version)
        };
        out.push(Update {
            kind: newest.kind,
            id: id.into(),
            version: newest.version.clone(),
            packed: newest.packed.clone(),
            bytes: packages.iter().map(|e| e.bytes).sum(),
            packages,
            full: (list.iter().filter(same))
                .find(|e| e.is_whole())
                .map(|e| (*e).clone()),
            platform_too_old: too_old,
        });
    }
    out
}

impl Entry {
    /// Whether it installs without anything before it.
    pub fn is_whole(&self) -> bool {
        match self.kind {
            PackageKind::Map => self.base.is_none(),
            PackageKind::Layers => self.layers.iter().all(|l| l.base.is_none()),
        }
    }
}

#[derive(Clone)]
enum State {
    /// Versions and the time of the one in use.
    Map(BTreeSet<String>, Option<String>),
    Layers(BTreeMap<String, LayerState>),
}

impl State {
    /// The state after the package, if it can be installed on this one: with
    /// its base, and not old over new.
    fn after(&self, e: &Entry) -> Option<Self> {
        let mut s = self.clone();
        match &mut s {
            Self::Map(versions, time) => {
                if e.base.as_ref().is_some_and(|b| !versions.contains(b))
                    || time.as_ref().is_some_and(|t| e.packed < *t)
                {
                    return None;
                }
                versions.insert(e.version.clone());
                *time = Some(e.packed.clone());
            }
            Self::Layers(have) => {
                for l in &e.layers {
                    let had = have.get(&l.source);
                    let has = |v: u64| had.is_some_and(|h| h.version == v || h.kept.contains(&v));
                    if l.base.is_some_and(|b| !has(b) && !has(l.version))
                        || had.is_some_and(|h| l.fetched < h.fetched)
                    {
                        return None;
                    }
                    let mut kept = had.map(|h| h.kept.clone()).unwrap_or_default();
                    kept.extend([l.version].into_iter().chain(had.map(|h| h.version)));
                    let now = LayerState {
                        version: l.version,
                        fetched: l.fetched,
                        kept,
                    };
                    have.insert(l.source.clone(), now);
                }
            }
        }
        Some(s)
    }
}

/// The least bytes that lead to `target`. `list` is in the order of time, and
/// a package can only follow an earlier one.
fn cheapest(list: &[&Entry], start: State, target: &str) -> Vec<Entry> {
    struct Way {
        bytes: u64,
        previous: Option<usize>,
        state: State,
    }
    // Enough for years, and the time stays small for any catalogue.
    let list = &list[list.len().saturating_sub(500)..];
    let mut ways: Vec<Option<Way>> = Vec::with_capacity(list.len());
    for e in list {
        let mut best: Option<Way> = None;
        let from_start = std::iter::once((None, 0, &start));
        let from_others = ways.iter().enumerate().filter_map(|(i, w)| {
            let w = w.as_ref()?;
            Some((Some(i), w.bytes, &w.state))
        });
        for (previous, spent, state) in from_start.chain(from_others) {
            let bytes = spent + e.bytes;
            if best.as_ref().is_some_and(|b| b.bytes <= bytes) {
                continue;
            }
            if let Some(state) = state.after(e) {
                best = Some(Way {
                    bytes,
                    previous,
                    state,
                });
            }
        }
        ways.push(best);
    }
    let last = (0..list.len())
        .filter(|&i| list[i].version == target)
        .filter_map(|i| Some((ways[i].as_ref()?.bytes, i)))
        .min();
    let mut out = Vec::new();
    let mut at = last.map(|(_, i)| i);
    while let Some(i) = at {
        out.push(list[i].clone());
        at = ways[i].as_ref().and_then(|w| w.previous);
    }
    out.reverse();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: PackageKind, version: &str, base: Option<&str>, bytes: u64) -> Entry {
        // The version is a day of December here.
        let layer = |v: &str| v.parse::<u64>().unwrap();
        let layers = match kind {
            PackageKind::Map => vec![],
            PackageKind::Layers => vec![LayerRecord {
                source: "s".into(),
                version: layer(version),
                base: base.map(layer),
                observed: None,
                fetched: layer(version) as i64,
                objects: 1,
                changes: None,
                license: "CC0-1.0".into(),
                attribution: "x".into(),
                url: String::new(),
                names: BTreeMap::new(),
            }],
        };
        let from = base.map_or(String::new(), |b| format!("-from-{b}"));
        Entry {
            file: format!("x-{version}{from}.jmp"),
            kind,
            id: "x".into(),
            version: version.into(),
            base: base.map(Into::into),
            bytes,
            blake3: "0".repeat(64),
            packed: format!("2026-12-{version}T00:00:00Z"),
            obtained: None,
            region: None,
            bbox: None,
            names: BTreeMap::new(),
            changes: None,
            layers,
            sources: vec![],
            platform: "0.2.0".into(),
        }
    }

    fn catalog(packages: Vec<Entry>) -> Catalog {
        Catalog {
            schema: SCHEMA,
            issued: "2026-12-31T00:00:00Z".into(),
            packages,
        }
    }

    fn here(kind: PackageKind, versions: &[&str]) -> Installed {
        let mut i = Installed::default();
        let Some(last) = versions.last() else {
            return i;
        };
        match kind {
            PackageKind::Map => {
                let m = MapState {
                    versions: versions.iter().map(|v| (*v).into()).collect(),
                    time: Some(format!("2026-12-{last}T00:00:00Z")),
                };
                i.maps.insert("x".into(), m);
            }
            PackageKind::Layers => {
                let v = last.parse().unwrap();
                let l = LayerState {
                    version: v,
                    fetched: v as i64,
                    kept: versions.iter().map(|v| v.parse().unwrap()).collect(),
                };
                i.layers.insert("s".into(), l);
            }
        }
        i
    }

    #[test]
    fn the_cheapest_way_to_the_newest() {
        for kind in [PackageKind::Map, PackageKind::Layers] {
            let c = catalog(vec![
                entry(kind, "13", Some("12"), 10),
                entry(kind, "10", None, 100),
                entry(kind, "11", Some("10"), 10),
                entry(kind, "12", Some("11"), 10),
                entry(kind, "13", None, 125),
            ]);
            let way = |versions: &[&str]| {
                let up = updates(&c, &here(kind, versions));
                up.first().map(|u| {
                    assert_eq!((u.version.as_str(), up.len()), ("13", 1));
                    assert_eq!(u.full.as_ref().unwrap().file, "x-13.jmp");
                    u.packages
                        .iter()
                        .map(|e| e.file.clone())
                        .collect::<Vec<_>>()
                })
            };
            assert_eq!(way(&["13"]), None);
            assert_eq!(way(&["14"]), None, "newer than the repository");
            assert_eq!(way(&["12"]).unwrap(), ["x-13-from-12.jmp"]);
            let two = ["x-12-from-11.jmp", "x-13-from-12.jmp"];
            assert_eq!(way(&["11"]).unwrap(), two);
            assert_eq!(way(&[]).unwrap(), ["x-13.jmp"], "125 against 130");
            assert_eq!(way(&["09"]).unwrap(), ["x-13.jmp"]);
        }
        // 100 and 10 would be less than 125, but 10 is older than what is here.
        let k = PackageKind::Layers;
        let c = catalog(vec![
            entry(k, "10", None, 100),
            entry(k, "13", Some("10"), 10),
            entry(k, "13", None, 125),
        ]);
        let up = updates(&c, &here(k, &["12"]));
        assert_eq!(up[0].packages[0].file, "x-13.jmp");
        // One of two sources was rolled back: the package fits both again.
        let mut e = entry(k, "13", Some("12"), 10);
        let other = LayerRecord {
            source: "t".into(),
            ..e.layers[0].clone()
        };
        e.layers.push(other);
        let c = catalog(vec![e, entry(k, "13", None, 125)]);
        let mut i = here(k, &["13", "12"]);
        let mut t = i.layers["s"].clone();
        (t.version, t.fetched) = (13, 13);
        i.layers.insert("t".into(), t.clone());
        assert_eq!(updates(&c, &i)[0].packages[0].file, "x-13-from-12.jmp");
        t.kept.clear();
        t.version = 11;
        i.layers.insert("t".into(), t);
        assert_eq!(updates(&c, &i)[0].packages[0].file, "x-13.jmp");
        // No way at all.
        let c = catalog(vec![entry(k, "13", Some("10"), 10)]);
        let up = updates(&c, &here(k, &["12"]));
        assert!(up[0].packages.is_empty() && up[0].full.is_none());
        // The program is too old.
        let mut e = entry(k, "13", None, 10);
        e.platform = "99.0.0".into();
        let up = updates(&catalog(vec![e]), &Installed::default());
        assert!(up[0].platform_too_old && up[0].packages.is_empty());
    }

    #[test]
    fn hostile_catalogues() {
        let dir = tempfile::tempdir().unwrap();
        let key = mappackage::SigningKey::generate(&dir.path().join("k")).unwrap();
        let mut trust = TrustStore::open(&dir.path().join("t")).unwrap();
        trust.add("hub", key.public()).unwrap();
        let ask = |change: &dyn Fn(&mut serde_json::Value)| {
            let c = catalog(vec![entry(PackageKind::Map, "10", None, 5)]);
            let mut v = serde_json::to_value(c).unwrap();
            change(&mut v);
            let text = v.to_string();
            let sign = key.sign_text(text.as_bytes()).unwrap();
            check(text.as_bytes(), &sign, &trust, Some("2026-12-31T00:00:00Z"))
                .map(drop)
                .map_err(|e| e.code().into_owned())
        };
        assert_eq!(ask(&|_| ()), Ok(()), "the same issue is not older");
        for bad in [
            "../x.jmp", "/x.jmp", "a/b.jmp", ".x.jmp", "x", "", "x.jmp\0",
        ] {
            let r = ask(&|v| v["packages"][0]["file"] = bad.into());
            assert_eq!(r.unwrap_err(), "bad_catalog", "{bad}");
        }
        let bad = |change: &dyn Fn(&mut serde_json::Value)| {
            assert_eq!(ask(change).unwrap_err(), "bad_catalog");
        };
        bad(&|v| v["schema"] = 2.into());
        bad(&|v| v["issued"] = "now".into());
        bad(&|v| v["packages"][0]["blake3"] = "00".into());
        bad(&|v| v["packages"][0]["bytes"] = 0.into());
        bad(&|v| v["packages"][0]["packed"] = "z".into());
        bad(&|v| {
            let one = v["packages"][0].clone();
            v["packages"].as_array_mut().unwrap().push(one);
        });
        let old = ask(&|v| v["issued"] = "2026-12-30T23:59:59Z".into());
        assert_eq!(old.unwrap_err(), "catalog_older");
        let text = b"{}";
        let mut sign = key.sign_text(text).unwrap();
        sign[5] ^= 1;
        assert_eq!(
            check(text, &sign, &trust, None).unwrap_err().code(),
            "bad_signature"
        );
        assert_eq!(
            check(text, &[], &trust, None).unwrap_err().code(),
            "bad_signature"
        );
    }
}
