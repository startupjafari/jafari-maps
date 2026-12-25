//! Packages of layers: files of the data engine, see the contract
//! `docs/P1_OPEN_DATA.md`, part 6. What is in a file is checked by the engine
//! when it imports it; here only that it is the file the package promises.

use crate::create::{Input, Known, dataset, time, write};
use crate::format::{self, Package, PackageInfo, check_about, damaged, is_time, plain};
use crate::install::{Job, lock, make_room, remove, sync_dir};
use crate::{At, Control, Error, Result, SigningKey, TrustStore, go};
use geobuild::manifest::{self, FileRecord, SourceRecord};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};

/// Raise it when layer files start to need a newer reader.
const PLATFORM: &str = "0.3.0";
/// Of layer files with statistics, schema 2, or packed cells, schema 3: no
/// program released before this one reads them.
const PLATFORM_2: &str = env!("CARGO_PKG_VERSION");
const MAX_LAYERS: usize = 500;
/// The first line of a layer file: a description of a source.
const MAX_HEAD: u64 = 1 << 20;

/// Numbers of objects, against the base.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Changes {
    pub added: u64,
    pub changed: u64,
    pub removed: u64,
}

/// Times are seconds since 1970, as in the layer files.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayerRecord {
    pub source: String,
    pub version: u64,
    /// The layer is the difference from this version; `None` — it is whole.
    #[serde(default)]
    pub base: Option<u64>,
    #[serde(default)]
    pub observed: Option<i64>,
    pub fetched: i64,
    /// In the version, not in the package.
    pub objects: u64,
    #[serde(default)]
    pub changes: Option<Changes>,
    pub license: String,
    pub attribution: String,
    pub url: String,
    /// By language.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
}

impl LayerRecord {
    fn file(&self) -> String {
        format!("{}.jsonl", self.source)
    }

    pub(crate) fn source_record(&self) -> SourceRecord {
        SourceRecord {
            id: self.source.clone(),
            version: self.version.to_string(),
            timestamp: self.observed.or(Some(self.fetched)),
            sequence: None,
            license: self.license.clone(),
            attribution: self.attribution.clone(),
            url: self.url.clone(),
        }
    }
}

/// What the maker calls a package of layers.
#[derive(Clone, Debug, Default)]
pub struct LayersMeta {
    /// The same for all packages of a series; letters, digits, `.`, `_`, `-`.
    pub id: String,
    pub version: String,
    /// The package of the same series this one follows, if it is an update.
    pub base: Option<String>,
    pub names: BTreeMap<String, String>,
    pub region: Option<String>,
    /// West, south, east, north, if the layers were cut.
    pub bbox: Option<[f64; 4]>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LayersDescription {
    pub kind: format::PackageKind,
    pub id: String,
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<String>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    pub platform: String,
    pub packed: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub obtained: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[f64; 4]>,
    pub layers: Vec<LayerRecord>,
    pub files: BTreeMap<String, FileRecord>,
}

impl LayersDescription {
    pub fn check(&self) -> Result<(), String> {
        let name = |n: &str| plain(n) && n.len() <= 64;
        if self.kind != format::PackageKind::Layers {
            return Err("kind of the package".into());
        }
        if !name(&self.id) || !name(&self.version) || self.base.iter().any(|b| !name(b)) {
            return Err(format!("bad name {:?} {:?}", self.id, self.version));
        }
        if !is_time(&self.packed) {
            return Err("bad time".into());
        }
        check_about(
            self.region.as_deref(),
            self.bbox,
            [self.obtained.as_deref(), None],
        )?;
        if self.layers.is_empty() || self.layers.len() > MAX_LAYERS {
            return Err("number of layers".into());
        }
        // Names of the files are not free: exactly one for every layer.
        for l in &self.layers {
            let id = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-';
            if !(1..=48).contains(&l.source.len()) || !l.source.bytes().all(id) {
                return Err(format!("bad name of a source {:?}", l.source));
            }
            if !self.files.contains_key(&l.file()) {
                return Err(format!("{} has no file", l.source));
            }
            if l.base.is_some_and(|b| b > l.version) {
                return Err(format!("base of {}", l.source));
            }
        }
        let mut sources: Vec<&str> = self.layers.iter().map(|l| l.source.as_str()).collect();
        sources.sort_unstable();
        sources.dedup();
        if sources.len() != self.layers.len() || self.files.len() != self.layers.len() {
            return Err("files that belong to no layer".into());
        }
        let total = (self.files.values()).try_fold(0u64, |t, f| t.checked_add(f.bytes));
        if total.is_none_or(|t| t > i64::MAX as u64) {
            return Err("sizes overflow".into());
        }
        Ok(())
    }

    /// Of all layers; `None` when some layer is whole or does not say.
    pub fn changes(&self) -> Option<Changes> {
        self.layers.iter().try_fold(Changes::default(), |t, l| {
            let c = l.changes.filter(|_| l.base.is_some())?;
            Some(Changes {
                added: t.added.saturating_add(c.added),
                changed: t.changed.saturating_add(c.changed),
                removed: t.removed.saturating_add(c.removed),
            })
        })
    }
}

/// Whether the name of a parameter or a header says that its value is secret.
fn secret_name(name: &str) -> bool {
    const ENDINGS: [&str; 13] = [
        "key",
        "token",
        "secret",
        "password",
        "passwd",
        "pwd",
        "appid",
        "signature",
        "auth",
        "authorization",
        "cookie",
        "credential",
        "credentials",
    ];
    let n: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    ENDINGS.iter().any(|s| n.ends_with(s))
}

/// Finds what looks like a key written into the description of a source: its
/// place is the store of keys, and `{key}` stands for it here.
pub fn secret(definition: &Value) -> Option<String> {
    let request = definition.get("request")?;
    let open = |v: &str| !v.trim().is_empty() && !v.contains("{key}");
    let headers = request.get("headers").and_then(Value::as_object);
    for (name, v) in headers.into_iter().flatten() {
        if secret_name(name) && v.as_str().is_none_or(open) {
            return Some(format!("header {name}"));
        }
    }
    let urls = request.get("urls").and_then(Value::as_array);
    for url in urls.into_iter().flatten().filter_map(Value::as_str) {
        let rest = url.split_once("://").map_or(url, |(_, r)| r);
        let host = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host.contains('@') {
            return Some("a password in the address".into());
        }
        let query = rest.split_once('?').map_or("", |(_, q)| q);
        for pair in query.split(['&', ';', '#']) {
            if let Some((name, v)) = pair.split_once('=')
                && secret_name(name)
                && open(v)
            {
                return Some(format!("parameter {name}"));
            }
        }
    }
    None
}

/// Compares the first line of a layer file with what is said about it.
/// The schema of the file, if it is the right one.
fn check_head(path: &Path, l: &LayerRecord) -> Result<u64, String> {
    let mut line = Vec::new();
    File::open(path)
        .and_then(|f| BufReader::new(f.take(MAX_HEAD)).read_until(b'\n', &mut line))
        .map_err(|e| e.to_string())?;
    let bad = |what: &str| format!("{}: {what}", l.source);
    if line.last() != Some(&b'\n') {
        return Err(bad("no first line"));
    }
    let head: Value = serde_json::from_slice(&line).map_err(|e| bad(&e.to_string()))?;
    let d = &head["definition"];
    let schema = head["schema"].as_u64().filter(|s| (1..=3).contains(s));
    let schema = schema.ok_or_else(|| bad("another format of the layer"))?;
    if d["id"] != l.source.as_str()
        || head["version"] != l.version
        || head["base"].as_u64() != l.base
        || !(head["base"].is_null() || head["base"].is_u64())
        || head["fetched"] != l.fetched
    {
        return Err(bad("the file is of another version"));
    }
    if d["license"]["redistribute"] != true {
        return Err(bad("the license does not allow to pass it on"));
    }
    if let Some(what) = secret(d) {
        return Err(bad(&format!("the description contains a secret: {what}")));
    }
    Ok(schema)
}

/// Packs files of the data engine. `files` are pairs of a source and a path,
/// one for each record. `out` appears only when it is complete, and must not
/// exist.
pub fn create_layers(
    files: &[(String, PathBuf)],
    records: &[LayerRecord],
    meta: &LayersMeta,
    out: &Path,
    key: &SigningKey,
    c: &dyn Control,
) -> Result<PackageInfo> {
    if out.exists() {
        return Err(Error::Exists(out.display().to_string()));
    }
    if files.len() != records.len() {
        return Err(dataset("there must be one file for every layer"));
    }
    let mut paths: BTreeMap<String, PathBuf> = BTreeMap::new();
    let mut packed: BTreeMap<String, FileRecord> = BTreeMap::new();
    let mut platform = PLATFORM;
    for l in records {
        go(c)?;
        let (_, path) = files
            .iter()
            .find(|(s, _)| *s == l.source)
            .ok_or_else(|| dataset(format!("there is no file of {:?}", l.source)))?;
        if check_head(path, l).map_err(dataset)? > 1 {
            platform = PLATFORM_2;
        }
        let mut h = blake3::Hasher::new();
        let bytes = File::open(path)
            .and_then(|mut f| std::io::copy(&mut f, &mut h))
            .at(path)?;
        let blake3 = h.finalize().to_hex().to_string();
        packed.insert(l.file(), FileRecord { bytes, blake3 });
        paths.insert(l.file(), path.clone());
    }
    let d = LayersDescription {
        kind: format::PackageKind::Layers,
        id: meta.id.clone(),
        version: meta.version.clone(),
        base: meta.base.clone(),
        names: meta.names.clone(),
        platform: platform.into(),
        packed: manifest::now(),
        obtained: records.iter().map(|l| l.fetched).max().and_then(time),
        region: meta.region.clone(),
        bbox: meta.bbox,
        layers: records.to_vec(),
        files: packed,
    };
    d.check().map_err(dataset)?;
    let input = |(n, record): (&String, _)| Input {
        path: paths[n].clone(),
        record,
        compare: false,
    };
    let list: Vec<Input> = d.files.iter().map(input).collect();
    let known = Known {
        total: 2 * d.files.values().map(|f| f.bytes).sum::<u64>(),
        ..Known::default()
    };
    let json = serde_json::to_vec(&d).map_err(dataset)?;
    write(format::LAYERS, &json, &list, known, out, key, c)
}

/// Checked files of a package of layers, ready for the engine.
#[derive(Debug)]
pub struct UnpackedLayers {
    pub dir: PathBuf,
    /// In the order of `info.layers`.
    pub files: Vec<PathBuf>,
    pub info: PackageInfo,
}

impl UnpackedLayers {
    /// Removes the files, when they are imported or refused.
    pub fn remove(self) -> Result<()> {
        remove(&self.dir)
    }
}

/// Unpacks a package of a trusted signer into `<staging>/<id>`, checking every
/// block and file. Nothing is installed: that is `Engine::import_layers`.
///
/// `staging` is `<data>/staging`, so [`crate::discard`] works, and only one
/// package is unpacked there at a time. After [`Error::Paused`] or a failure
/// the same call continues.
pub fn unpack_layers(
    package: &Path,
    staging: &Path,
    trust: &TrustStore,
    c: &dyn Control,
) -> Result<UnpackedLayers> {
    let p = Package::open(package)?;
    if trust.name_of(&p.signer).is_none() {
        return Err(Error::Untrusted(p.signer.fingerprint()));
    }
    let d = p.layers()?;
    p.content.check_platform()?;
    let _lock = lock(staging)?;
    let dir = staging.join(&p.id);
    let r = unpack(&p, d, &dir, c);
    if matches!(r, Err(Error::Cancelled)) {
        remove(&dir)?;
    }
    r?;
    Ok(UnpackedLayers {
        files: d.layers.iter().map(|l| dir.join(l.file())).collect(),
        dir,
        info: p.info(trust),
    })
}

fn unpack(p: &Package, d: &LayersDescription, dir: &Path, c: &dyn Control) -> Result<()> {
    make_room(dir, d.files.iter())?;
    let mut job = Job {
        package: p,
        control: c,
        done: 0,
        total: d.files.values().map(|f| f.bytes).sum(),
    };
    go(c)?;
    for (name, refs) in p.table.files(&p.content)? {
        let path = dir.join(name);
        let want = &d.files[name];
        if path.exists() {
            if job.matches(&path, want)? {
                continue;
            }
            fs::remove_file(&path).at(&path)?;
        }
        job.unpack(&path, want, refs, &[])?;
    }
    for l in &d.layers {
        check_head(&dir.join(l.file()), l).map_err(damaged)?;
    }
    sync_dir(dir)
}
