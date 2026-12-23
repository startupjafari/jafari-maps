//! Datasets on disk: opening, checking and replacing them without a restart.
//!
//! A request holds an [`Arc`] to the dataset it started with, so a new
//! version never disturbs it; the old files are unmapped after the last user.

use crate::catalog::index::LayerIndex;
use crate::features::FeatureIndex;
use crate::store::AuditEvent;
use crate::terrain::{TerrainInfo, TerrainSet};
use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use geocore::{BBox, Coord, TileId};
use geoformat::features::FeatureFile;
use geoformat::{BlobReader, Container, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, RwLock};

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    schema: u32,
    pub id: String,
    pub version: String,
    pub names: BTreeMap<String, String>,
    /// West, south, east, north in degrees.
    pub bbox: [f64; 4],
    #[serde(default)]
    pub min_zoom: u8,
    #[serde(default)]
    pub max_zoom: u8,
    #[serde(default)]
    pub created: String,
    pub sources: Vec<Source>,
    files: BTreeMap<String, FileEntry>,
}

impl Manifest {
    /// Names and sizes.
    pub fn files(&self) -> impl Iterator<Item = (&str, u64)> {
        self.files.iter().map(|(n, f)| (n.as_str(), f.bytes))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Source {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    version: String,
    #[serde(default)]
    pub license: String,
    pub attribution: String,
    pub url: String,
    /// Time of the last change in an OSM extract.
    #[serde(default, skip_serializing)]
    pub timestamp: Option<i64>,
}

#[derive(Clone, Debug, Deserialize)]
struct FileEntry {
    bytes: u64,
    blake3: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
pub struct Attribution {
    text: String,
    url: String,
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    Tiles,
    Search,
    Routing,
    Terrain,
    /// Feature cards; becomes available when the id index is ready.
    Features,
}

/// The public description of a dataset.
#[derive(Debug, Serialize)]
pub struct DatasetInfo<'a> {
    id: &'a str,
    version: &'a str,
    names: &'a BTreeMap<String, String>,
    bbox: [f64; 4],
    min_zoom: u8,
    max_zoom: u8,
    attribution: Vec<Attribution>,
    capabilities: Vec<Capability>,
    terrain: Option<TerrainInfo>,
    /// Ways of travelling the road graph has.
    profiles: Vec<routing::Profile>,
}

self_cell::self_cell!(
    /// The tile file with its decoded root index.
    struct TileCell {
        owner: Container,
        #[covariant]
        dependent: BlobReader,
    }
);

pub struct TileSet {
    cell: TileCell,
    /// Identifies the file in `ETag`.
    tag: String,
}

self_cell::self_cell!(
    struct BlobCell {
        owner: Arc<TileSet>,
        #[covariant]
        dependent: Slice,
    }
);

type Slice<'a> = &'a [u8];

/// A tile inside the mapped file; keeps the mapping alive while it is sent.
struct TileBytes(BlobCell);

impl AsRef<[u8]> for TileBytes {
    fn as_ref(&self) -> &[u8] {
        self.0.borrow_dependent()
    }
}

impl TileSet {
    pub fn new(file: Container, blobs: [u8; 3], blake3: &str) -> anyhow::Result<Self> {
        let cell = TileCell::try_new(file, |f| f.blobs(blobs))?;
        Ok(Self {
            cell,
            tag: blake3.chars().take(16).collect(),
        })
    }

    pub fn etag(&self, tile: TileId) -> String {
        format!("\"{}-{:x}\"", self.tag, tile.key())
    }

    /// `None`: the tile is empty. The bytes are not copied.
    pub fn get(self: &Arc<Self>, tile: TileId) -> geoformat::Result<Option<Bytes>> {
        // The lookup happens inside so that the slice borrows from the `Arc`.
        struct Missing;
        let cell = BlobCell::try_new(self.clone(), |set| {
            match set.cell.borrow_dependent().get(tile.key()) {
                Ok(Some(b)) => Ok(b),
                Ok(None) => Err(Ok(Missing)),
                Err(e) => Err(Err(e)),
            }
        });
        match cell {
            Ok(c) => Ok(Some(Bytes::from_owner(TileBytes(c)))),
            Err(Ok(Missing)) => Ok(None),
            Err(Err(e)) => Err(e),
        }
    }
}

pub struct FeatureSet {
    pub file: FeatureFile,
    /// Set by a background task; `None` inside when building failed.
    index: OnceLock<Option<FeatureIndex>>,
    /// The same for the layers of the map; only of the main file.
    layers: OnceLock<Option<LayerIndex>>,
}

impl FeatureSet {
    pub fn index(&self) -> Option<&FeatureIndex> {
        self.index.get()?.as_ref()
    }

    /// `None`: being built; `Some(None)`: it failed.
    pub fn layers(&self) -> Option<Option<&LayerIndex>> {
        self.layers.get().map(Option::as_ref)
    }
}

pub struct Dataset {
    pub manifest: Manifest,
    pub bbox: BBox,
    pub tiles: Option<Arc<TileSet>>,
    pub features: Option<FeatureSet>,
    /// Feature files of sources that may not be merged into the main one.
    pub extras: Vec<(String, FeatureSet)>,
    pub search: Option<geosearch::Federated>,
    pub router: Option<routing::Router>,
    pub terrain: Option<TerrainSet>,
    /// Changes when the version or its manifest does.
    signature: blake3::Hash,
}

impl Dataset {
    pub fn info(&self) -> DatasetInfo<'_> {
        let m = &self.manifest;
        let mut attribution: Vec<Attribution> = Vec::new();
        for s in &m.sources {
            let a = Attribution {
                text: s.attribution.clone(),
                url: s.url.clone(),
            };
            if !attribution.contains(&a) {
                attribution.push(a);
            }
        }
        let indexed = self.features.as_ref().is_some_and(|f| f.index().is_some());
        let have = [
            (Capability::Tiles, self.tiles.is_some()),
            (Capability::Search, self.search.is_some()),
            (Capability::Routing, self.router.is_some()),
            (Capability::Terrain, self.terrain.is_some()),
            (Capability::Features, indexed),
        ];
        DatasetInfo {
            id: &m.id,
            version: &m.version,
            names: &m.names,
            bbox: m.bbox,
            min_zoom: m.min_zoom,
            max_zoom: m.max_zoom,
            attribution,
            capabilities: have
                .into_iter()
                .filter_map(|(c, on)| on.then_some(c))
                .collect(),
            terrain: self.terrain.as_ref().map(|t| t.info),
            profiles: self
                .router
                .as_ref()
                .map_or_else(Vec::new, routing::Router::profiles),
        }
    }

    pub fn signature(&self) -> &blake3::Hash {
        &self.signature
    }

    /// For ordering: the smaller dataset is the more specific one.
    fn area(&self) -> f64 {
        let [w, s, e, n] = self.manifest.bbox;
        (e - w) * (n - s)
    }
}

/// The result of opening one version.
struct Loaded {
    dataset: Dataset,
    /// Files that are listed but unusable.
    broken: Vec<(String, String)>,
}

fn safe_name(s: &str) -> bool {
    plain(s, 64)
}

/// A name that cannot leave its directory: also no hidden files.
pub fn plain(s: &str, max: usize) -> bool {
    (1..=max).contains(&s.len())
        && !s.starts_with('.')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

fn read_small(path: &Path) -> anyhow::Result<String> {
    use std::io::Read;
    let mut s = String::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(4 << 20).read_to_string(&mut s))
        .with_context(|| format!("cannot read {}", path.display()))?;
    Ok(s)
}

/// The version `current` names, its directory and manifest text.
fn current(dir: &Path) -> anyhow::Result<(String, PathBuf, String)> {
    let version = read_small(&dir.join("current"))?.trim().to_owned();
    ensure!(safe_name(&version), "`current` does not name a version");
    let path = dir.join(&version);
    let manifest = read_small(&path.join("manifest.json"))?;
    Ok((version, path, manifest))
}

fn parse_manifest(id: &str, version: &str, text: &str) -> anyhow::Result<Manifest> {
    let m: Manifest = serde_json::from_str(text).context("manifest.json")?;
    ensure!(
        m.schema == 1,
        "manifest schema {} is not supported",
        m.schema
    );
    ensure!(
        m.id == id && m.version == version,
        "the manifest is for {}/{}",
        m.id,
        m.version
    );
    let [w, s, e, n] = m.bbox;
    // Written so that NaN fails too.
    ensure!(
        w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w < e && s < n,
        "the manifest has a bad bbox"
    );
    ensure!(
        m.min_zoom <= m.max_zoom && m.max_zoom <= geocore::mercator::MAX_ZOOM,
        "the manifest has bad zooms"
    );
    // Map data without a licence notice must not be published.
    ensure!(
        !m.sources.is_empty() && m.sources.iter().all(|s| !s.attribution.is_empty()),
        "the manifest has no attribution"
    );
    Ok(m)
}

/// Compares the file with the manifest before anything in it is trusted.
fn check_file(path: &Path, want: &FileEntry, full: bool) -> anyhow::Result<()> {
    let have = std::fs::metadata(path)?.len();
    ensure!(have == want.bytes, "{have} bytes instead of {}", want.bytes);
    if full {
        let mut h = blake3::Hasher::new();
        h.update_reader(std::fs::File::open(path)?)?;
        ensure!(
            h.finalize()
                .to_hex()
                .as_str()
                .eq_ignore_ascii_case(&want.blake3),
            "the BLAKE3 sum differs"
        );
    }
    Ok(())
}

/// The source in the name of a layer file, `<prefix><source>.jgf`.
fn layer_of<'a>(file: &'a str, prefix: &str) -> Option<&'a str> {
    let s = file.strip_prefix(prefix)?.strip_suffix(".jgf")?;
    plain(s, 64).then_some(s)
}

fn load(path: &Path, m: Manifest, signature: blake3::Hash, full: bool) -> anyhow::Result<Loaded> {
    let mut broken = Vec::new();
    let mut open = |name: &str, f: &mut dyn FnMut(&Path, &str) -> anyhow::Result<()>| {
        let Some(entry) = m.files.get(name) else {
            return;
        };
        let p = path.join(name);
        if let Err(e) = check_file(&p, entry, full).and_then(|()| f(&p, &entry.blake3)) {
            broken.push((name.to_owned(), format!("{e:#}")));
        }
    };
    let (mut tiles, mut features) = (None, None);
    let (mut extras, mut indexes) = (Vec::new(), Vec::new());
    let (mut router, mut terrain) = (None, None);
    open("tiles.jgf", &mut |p, sum| {
        let file = Container::open(p, FileKind::Tiles)?;
        tiles = Some(Arc::new(TileSet::new(file, geoformat::tile::BLOBS, sum)?));
        Ok(())
    });
    let feature_set = |p: &Path| {
        anyhow::Ok(FeatureSet {
            file: FeatureFile::open(p)?,
            index: OnceLock::new(),
            layers: OnceLock::new(),
        })
    };
    open("features.jgf", &mut |p, _| {
        features = Some(feature_set(p)?);
        Ok(())
    });
    // The main index first; layers after it in the order of their names.
    open("search.jgf", &mut |p, _| {
        indexes.push((String::new(), geosearch::SearchIndex::open(p)?));
        Ok(())
    });
    for name in m.files.keys() {
        if let Some(source) = layer_of(name, "search-") {
            open(name, &mut |p, _| {
                indexes.push((source.to_owned(), geosearch::SearchIndex::open(p)?));
                Ok(())
            });
        } else if layer_of(name, "extra-").is_some() {
            open(name, &mut |p, _| {
                extras.push((name.clone(), feature_set(p)?));
                Ok(())
            });
        }
    }
    open("graph.jgf", &mut |p, _| {
        router = Some(routing::Router::open(p)?);
        Ok(())
    });
    open("terrain.jgf", &mut |p, sum| {
        terrain = Some(TerrainSet::open(p, sum)?);
        Ok(())
    });
    let [w, s, e, n] = m.bbox;
    let dataset = Dataset {
        bbox: BBox {
            min: Coord::from_degrees(w, s),
            max: Coord::from_degrees(e, n),
        },
        manifest: m,
        tiles,
        features,
        extras,
        search: (!indexes.is_empty()).then(|| geosearch::Federated::new(indexes)),
        router,
        terrain,
        signature,
    };
    Ok(Loaded { dataset, broken })
}

#[derive(Default, Clone)]
struct Slot {
    current: Option<Arc<Dataset>>,
    /// Still served by version, for pages opened before the change.
    previous: Option<Arc<Dataset>>,
    /// A version that was refused, so that it is not checked again and again.
    rejected: Option<blake3::Hash>,
}

pub struct Catalog {
    dir: PathBuf,
    index_dir: PathBuf,
    verify: bool,
    slots: RwLock<BTreeMap<String, Slot>>,
    /// One refresh at a time.
    refreshing: std::sync::Mutex<()>,
    scanned: std::sync::atomic::AtomicBool,
}

impl Catalog {
    pub fn new(data_dir: &Path, state_dir: &Path, verify: bool) -> Self {
        Self {
            dir: data_dir.join("datasets"),
            index_dir: state_dir.join("index"),
            verify,
            slots: RwLock::default(),
            refreshing: std::sync::Mutex::default(),
            scanned: std::sync::atomic::AtomicBool::new(false),
        }
    }

    /// Whether the first scan is over.
    pub fn scanned(&self) -> bool {
        self.scanned.load(std::sync::atomic::Ordering::Acquire)
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Slot>> {
        self.slots.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Current versions, smallest area first.
    pub fn all(&self) -> Vec<Arc<Dataset>> {
        let mut v: Vec<_> = self
            .read()
            .values()
            .filter_map(|s| s.current.clone())
            .collect();
        v.sort_by(|a, b| a.area().total_cmp(&b.area()));
        v
    }

    pub fn get(&self, id: &str) -> Option<Arc<Dataset>> {
        self.read().get(id)?.current.clone()
    }

    /// `Err(())` when the dataset is known and the version is not.
    pub fn version(&self, id: &str, version: &str) -> Option<Result<Arc<Dataset>, ()>> {
        let slots = self.read();
        let slot = slots.get(id).filter(|s| s.current.is_some())?;
        let found = [&slot.current, &slot.previous]
            .into_iter()
            .flatten()
            .find(|d| d.manifest.version == version);
        Some(found.cloned().ok_or(()))
    }

    /// A version that was refused is looked at once more.
    pub fn allow_again(&self, id: &str) {
        let _one = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        let mut slots = self.slots.write().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slots.get_mut(id) {
            s.rejected = None;
        }
    }

    /// Lets go of the files of a version that is not the current one.
    pub fn forget_version(&self, id: &str, version: &str) {
        let _one = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        let mut slots = self.slots.write().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slots.get_mut(id) {
            s.previous = s.previous.take().filter(|d| d.manifest.version != version);
        }
    }

    /// Every version with a sound manifest, and whether it is the one being
    /// served; newest versions first.
    pub fn on_disk(&self) -> Vec<(Manifest, bool)> {
        let list = |d: &Path| {
            let names = std::fs::read_dir(d).into_iter().flatten().flatten();
            let mut v: Vec<String> = names
                .filter_map(|e| e.file_name().into_string().ok())
                .filter(|n| safe_name(n))
                .collect();
            v.sort();
            v
        };
        let mut out = Vec::new();
        for id in list(&self.dir) {
            let region = self.dir.join(&id);
            let served = self.get(&id);
            for version in list(&region).into_iter().rev() {
                let Ok(text) = read_small(&region.join(&version).join("manifest.json")) else {
                    continue; // `current`, or a version that is being built
                };
                match parse_manifest(&id, &version, &text) {
                    Ok(m) => {
                        let current = served
                            .as_ref()
                            .is_some_and(|d| d.manifest.version == m.version);
                        out.push((m, current));
                    }
                    Err(e) => tracing::warn!(
                        dataset = id, version, error = %format!("{e:#}"), "bad manifest"
                    ),
                }
            }
        }
        out
    }

    /// Looks for changes and opens new versions; blocking. Returns what to
    /// write to the audit log.
    ///
    /// A version with an unusable file never replaces a working one. When
    /// there is nothing to keep, its intact files are served.
    pub fn refresh(&self) -> Vec<AuditEvent> {
        let _one = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        let mut events = Vec::new();
        let mut seen = Vec::new();
        let entries = match std::fs::read_dir(&self.dir) {
            Ok(e) => e.flatten().collect(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                tracing::error!(error = %e, "cannot list the datasets");
                self.finish_scan();
                return events; // keep what is open
            }
        };
        for entry in entries {
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            if safe_name(&id) && entry.path().join("current").is_file() {
                self.refresh_one(&id, &entry.path(), &mut events);
                seen.push(id);
            }
        }
        let mut slots = self.slots.write().unwrap_or_else(|e| e.into_inner());
        slots.retain(|id, slot| {
            let keep = seen.contains(id);
            if !keep && let Some(d) = &slot.current {
                tracing::info!(dataset = id, "dataset removed");
                events.push(
                    AuditEvent::system("dataset.remove")
                        .target(id)
                        .details(serde_json::json!({ "version": d.manifest.version })),
                );
            }
            keep
        });
        drop(slots);
        self.finish_scan();
        self.build_indexes();
        events
    }

    fn finish_scan(&self) {
        self.scanned
            .store(true, std::sync::atomic::Ordering::Release);
    }

    fn refresh_one(&self, id: &str, dir: &Path, events: &mut Vec<AuditEvent>) {
        let old = self.read().get(id).cloned().unwrap_or_default();
        let attempt = (|| {
            let (version, path, text) = current(dir)?;
            let mut h = blake3::Hasher::new();
            h.update(version.as_bytes())
                .update(&[0])
                .update(text.as_bytes());
            let signature = h.finalize();
            if old.rejected == Some(signature)
                || old
                    .current
                    .as_ref()
                    .is_some_and(|d| d.signature == signature)
            {
                return Ok(None);
            }
            let m = match parse_manifest(id, &version, &text) {
                Ok(m) => m,
                Err(e) => return Ok(Some((signature, version, Err(e)))),
            };
            let loaded = load(&path, m, signature, self.verify);
            anyhow::Ok(Some((signature, version, loaded)))
        })();
        let (signature, version, loaded) = match attempt {
            Ok(None) => return,
            Ok(Some(v)) => v,
            Err(e) => {
                // Possibly caught in the middle of a change: try again later.
                tracing::warn!(dataset = id, error = %format!("{e:#}"), "dataset is not readable");
                return;
            }
        };
        let from = old.current.as_ref().map(|d| d.manifest.version.clone());
        let result = loaded.and_then(|l| {
            for (file, why) in &l.broken {
                tracing::error!(
                    dataset = id,
                    version,
                    file,
                    error = why,
                    "data file refused"
                );
            }
            if !l.broken.is_empty() && old.current.is_some() {
                bail!("{} unusable file(s)", l.broken.len());
            }
            Ok(l)
        });
        let slot = match result {
            Ok(l) => {
                if from.is_some() {
                    // Nothing that works now may stop working for a while.
                    self.index(&l.dataset);
                }
                tracing::info!(dataset = id, version, "dataset opened");
                let broken: Vec<&String> = l.broken.iter().map(|b| &b.0).collect();
                events.push(
                    AuditEvent::system(if from.is_some() {
                        "dataset.switch"
                    } else {
                        "dataset.open"
                    })
                    .target(id)
                    .details(
                        serde_json::json!({ "version": version, "from": from, "refused": broken }),
                    ),
                );
                Slot {
                    current: Some(Arc::new(l.dataset)),
                    // The same version with a new manifest is not a predecessor.
                    previous: match &old.current {
                        Some(d) if d.manifest.version != version => old.current.clone(),
                        _ => old.previous.clone(),
                    },
                    rejected: None,
                }
            }
            Err(e) => {
                tracing::error!(dataset = id, version, error = %format!("{e:#}"), "version refused");
                events.push(
                    AuditEvent::system("dataset.reject")
                        .target(id)
                        .details(serde_json::json!({ "version": version, "serving": from })),
                );
                Slot {
                    rejected: Some(signature),
                    ..old
                }
            }
        };
        self.slots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id.to_owned(), slot);
    }

    /// Opens or builds the id indexes of the feature files; returns the
    /// names of the index files.
    fn index(&self, d: &Dataset) -> Vec<String> {
        let own = d.features.iter().map(|f| ("features.jgf", f));
        let layers = d.extras.iter().map(|(n, f)| (&n[..], f));
        own.chain(layers)
            .flat_map(|(file, f)| self.index_file(d, file, f))
            .collect()
    }

    fn index_file(&self, d: &Dataset, file: &str, f: &FeatureSet) -> Vec<String> {
        let Some(sum) = d.manifest.files.get(file).map(|f| &f.blake3) else {
            return Vec::new();
        };
        let name = format!("{}.idx", sum.to_ascii_lowercase());
        // The sum comes from the manifest and is not trusted as a file name.
        if sum.len() != 64 || !safe_name(sum) {
            return Vec::new();
        }
        let failed = |e: &anyhow::Error| {
            tracing::error!(
                dataset = d.manifest.id,
                file,
                error = %format!("{e:#}"),
                "cannot index the features"
            );
        };
        f.index.get_or_init(|| {
            FeatureIndex::open_or_build(&self.index_dir.join(&name), &f.file)
                .inspect_err(failed)
                .ok()
        });
        if file != "features.jgf" {
            return vec![name];
        }
        let layers = format!("{}.layers.idx", sum.to_ascii_lowercase());
        f.layers.get_or_init(|| {
            LayerIndex::open_or_build(&self.index_dir.join(&layers), &f.file)
                .inspect_err(failed)
                .ok()
        });
        vec![name, layers]
    }

    fn build_indexes(&self) {
        let used: Vec<String> = self.all().iter().flat_map(|d| self.index(d)).collect();
        // Indexes of versions that are gone; open mappings stay valid.
        for e in std::fs::read_dir(&self.index_dir)
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = e.file_name();
            if name
                .to_str()
                .is_some_and(|n| n.ends_with(".idx") && !used.iter().any(|u| u == n))
            {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_from_disk_cannot_escape() {
        for bad in ["", ".", "..", "../x", "a/b", ".hidden", "a\\b", "a b"] {
            assert!(!safe_name(bad), "{bad}");
        }
        assert!(safe_name("261221") && safe_name("central-asia_v1.2"));
    }

    #[test]
    fn manifest_checks() {
        let base = serde_json::json!({
            "schema": 1, "id": "kz", "version": "1", "names": {}, "bbox": [1, 2, 3, 4],
            "sources": [{"attribution": "© X", "url": ""}], "files": {}
        });
        let parse = |v: &serde_json::Value| parse_manifest("kz", "1", &v.to_string());
        assert!(parse(&base).is_ok());
        for (k, v) in [
            ("schema", serde_json::json!(2)),
            ("id", serde_json::json!("ru")),
            ("bbox", serde_json::json!([3, 2, 1, 4])),
            ("bbox", serde_json::json!([1, 2, 300, 4])),
            ("max_zoom", serde_json::json!(99)),
            ("sources", serde_json::json!([])),
        ] {
            let mut bad = base.clone();
            bad[k] = v;
            assert!(parse(&bad).is_err(), "{k}");
        }
    }
}
