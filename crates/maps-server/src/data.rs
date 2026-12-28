//! Datasets on disk: opening, checking and replacing them without a restart.
//!
//! A request holds an [`Arc`] to the dataset it started with, so a new
//! version never disturbs it; the old files are unmapped after the last user.

use crate::catalog::index::LayerIndex;
use crate::catalog::overview::Overview;
use crate::checked::Checked;
use crate::features::FeatureIndex;
use crate::made::Made;
use crate::planet::Planet;
use crate::store::AuditEvent;
use crate::terrain::{MaxZooms, TerrainInfo, TerrainSet};
use crate::world::{self, World};
use anyhow::{Context, bail, ensure};
use bytes::Bytes;
use geobuild::lean::Lean;
use geobuild::territory::{self, Territory};
use geobuild::world::Lands;
use geocore::body::{Body, EARTH};
use geocore::{BBox, Coord, Frame, TileId, WorldPoint};
use geoformat::features::FeatureFile;
use geoformat::{BlobReader, Container, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

#[derive(Clone, Debug, Deserialize)]
pub struct Manifest {
    schema: u32,
    pub id: String,
    pub version: String,
    /// See [`Manifest::body`].
    #[serde(default)]
    body: Option<String>,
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
    /// Whose map it is; one that nobody knows is refused before.
    pub fn body(&self) -> &'static Body {
        let named = self.body.as_deref().and_then(Body::by_id);
        named.unwrap_or(&EARTH)
    }

    /// Size and sum.
    pub fn file(&self, name: &str) -> Option<(u64, &str)> {
        let f = self.files.get(name)?;
        Some((f.bytes, &f.blake3))
    }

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
    pub version: String,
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

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq, PartialOrd, Ord)]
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
    pub id: &'a str,
    pub version: &'a str,
    pub names: &'a BTreeMap<String, String>,
    pub bbox: [f64; 4],
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub attribution: Vec<Attribution>,
    pub capabilities: Vec<Capability>,
    pub terrain: Option<TerrainInfo>,
    /// Ways of travelling the road graph has.
    pub profiles: Vec<routing::Profile>,
    /// Made of all datasets that have a territory, see [`crate::world`].
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub composite: bool,
    /// West, south, east, north of a country on both sides of the 180th
    /// meridian: east is more than 180. Its `bbox` is the whole world round.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame: Option<[f64; 4]>,
    /// Another body than the Earth.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<&'static str>,
    /// The frames there are tiles in, of another body only.
    #[serde(skip_serializing_if = "<[_]>::is_empty")]
    pub frames: &'static [&'static str],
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
    /// How to make the tiles that are not in the file, and where they are kept.
    lean: Option<(Lean, Arc<Made>)>,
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
            lean: None,
        })
    }

    /// `features`: the file of the same dataset, from which a lean tile file
    /// makes what it does not have.
    pub fn with_features(mut self, features: &Path, made: &Arc<Made>) -> anyhow::Result<Self> {
        let lean = Lean::open(self.cell.borrow_owner(), features)?;
        self.lean = lean.map(|l| (l, made.clone()));
        Ok(self)
    }

    pub fn may_make(&self, tile: TileId) -> bool {
        self.lean.as_ref().is_some_and(|l| l.0.may_make(tile))
    }

    /// Of a tile of this file among those of all files.
    pub fn key(&self, tile: TileId) -> (u64, u64) {
        let file = u64::from_str_radix(&self.tag, 16).unwrap_or(0);
        (file, tile.key())
    }

    fn stored(&self, tile: TileId) -> bool {
        let found = self.cell.borrow_dependent().get(tile.key());
        !matches!(found, Ok(None))
    }

    /// Whether [`TileSet::get`] may take longer than a look into memory.
    pub fn is_slow(&self, tile: TileId) -> bool {
        self.may_make(tile) && !self.stored(tile)
    }

    /// See [`Made::ahead`]; cheap.
    pub fn ahead(self: &Arc<Self>, tile: TileId) {
        if let Some((_, made)) = &self.lean {
            made.ahead(self, tile);
        }
    }

    pub fn make_ahead(&self, tile: TileId) {
        if let Some((lean, made)) = &self.lean
            && !self.stored(tile)
            && !made.has(self.key(tile))
        {
            // Whoever asks for it will be told what is wrong.
            let _ = self.make(lean, made, tile);
        }
    }

    fn make(&self, lean: &Lean, kept: &Made, tile: TileId) -> geoformat::Result<Option<Bytes>> {
        let key = self.key(tile);
        if let Some(b) = kept.get(key) {
            return Ok(Some(b));
        }
        let made = lean.tile(self.cell.borrow_owner(), &kept.blocks, tile);
        let made = made.map_err(|e| {
            tracing::warn!(error = format!("{e:#}"), "a tile cannot be made");
            geoformat::Error::Invalid("a tile cannot be made of its objects")
        })?;
        let made = made.map(Bytes::from);
        if let Some(b) = &made {
            kept.put(key, b);
        }
        Ok(made)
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
            Err(Ok(Missing)) => match &self.lean {
                Some((l, made)) if l.may_make(tile) => self.make(l, made, tile),
                _ => Ok(None),
            },
            Err(Err(e)) => Err(e),
        }
    }
}

pub struct FeatureSet {
    pub file: Arc<FeatureFile>,
    /// Set by a background task; `None` inside when building failed.
    index: OnceLock<Option<FeatureIndex>>,
    /// The same for the layers of the map; only of the main file.
    layers: OnceLock<Option<LayerIndex>>,
    /// The same objects from afar; only in the world.
    overview: RwLock<Option<Arc<Overview>>>,
    /// The key of the overview that could not be made: not tried again.
    no_overview: Mutex<Option<String>>,
}

impl FeatureSet {
    pub fn index(&self) -> Option<&FeatureIndex> {
        self.index.get()?.as_ref()
    }

    /// `None`: being built; `Some(None)`: it failed.
    pub fn layers(&self) -> Option<Option<&LayerIndex>> {
        self.layers.get().map(Option::as_ref)
    }

    pub fn overview(&self) -> Option<Arc<Overview>> {
        let o = self.overview.read().unwrap_or_else(|e| e.into_inner());
        o.clone()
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
    /// The part of the world it answers for; without it the dataset is a map
    /// of its own only.
    pub territory: Option<Arc<Territory>>,
    /// Whose land is where: only in the overview of the world.
    pub lands: Option<Lands>,
    /// Only of another body than the Earth.
    pub planet: Option<Planet>,
    /// Changes when the version or its manifest does.
    signature: blake3::Hash,
    /// Its indexes are made when somebody needs them.
    on_demand: AtomicBool,
}

impl Dataset {
    pub fn on_earth(&self) -> bool {
        self.manifest.body() == &EARTH
    }

    /// Whether the indexes that find objects by their ids were opened, or
    /// cannot be.
    fn finds(&self) -> bool {
        let extras = self.extras.iter().map(|(_, f)| f);
        let mut all = self.features.iter().chain(extras);
        all.all(|f| f.index.get().is_some())
    }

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
        let later = self.on_demand.load(Ordering::Relaxed);
        let ready = |f: &FeatureSet| f.index().is_some() || later && f.index.get().is_none();
        let indexed = self.features.as_ref().is_some_and(ready);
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
            terrain: self.terrain.as_ref().map(|t| TerrainInfo {
                frames: self
                    .planet
                    .as_ref()
                    .map_or(&[], |p| frames(true, p.terrain.iter().map(|t| t.0))),
                max_zooms: self.planet.as_ref().map(|p| {
                    let of = |f| p.terrain.iter().find(|s| s.0 == f);
                    let zoom = |f| of(f).map(|s| s.1.info.max_zoom);
                    MaxZooms {
                        main: t.info.max_zoom,
                        north: zoom(Frame::North),
                        south: zoom(Frame::South),
                    }
                }),
                ..t.info
            }),
            profiles: self
                .router
                .as_ref()
                .map_or_else(Vec::new, routing::Router::profiles),
            composite: false,
            frame: self.frame(),
            body: (!self.on_earth()).then_some(m.body().id),
            frames: self.planet.as_ref().map_or(&[], |p| {
                frames(self.tiles.is_some(), p.tiles.iter().map(|t| t.0))
            }),
        }
    }

    /// What to show of a country on both sides of the 180th meridian.
    fn frame(&self) -> Option<[f64; 4]> {
        let [w, s, e, n] = self.manifest.bbox;
        let t = self.territory.as_ref().filter(|_| e - w > 180.0)?;
        let [w, e] = t.over_180()?;
        Some([w, s, e, n])
    }

    /// Its indexes are made only when somebody asks for them.
    pub fn on_demand(&self) -> bool {
        self.on_demand.load(Ordering::Relaxed)
    }

    /// The sum of the file with its borders.
    pub fn land_sum(&self) -> &str {
        let f = self.manifest.files.get(territory::FILE);
        f.map_or("", |f| &f.blake3)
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

fn frames(main: bool, polar: impl Iterator<Item = Frame>) -> &'static [&'static str] {
    let polar: Vec<Frame> = polar.collect();
    let has = |f| polar.contains(&f);
    match (main, has(Frame::North), has(Frame::South)) {
        (false, ..) => &[],
        (_, false, false) => &["main"],
        (_, true, false) => &["main", "north"],
        (_, false, true) => &["main", "south"],
        (_, true, true) => &["main", "north", "south"],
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
    if let Some(body) = &m.body {
        ensure!(Body::by_id(body).is_some(), "a map of an unknown body");
        let earth = m.body() == &EARTH;
        ensure!(
            earth || id != territory::BASE,
            "the overview of the world is of the Earth"
        );
    }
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
fn check_file(path: &Path, want: &FileEntry, checked: Option<&Checked>) -> anyhow::Result<()> {
    let have = std::fs::metadata(path)?.len();
    ensure!(have == want.bytes, "{have} bytes instead of {}", want.bytes);
    if let Some(checked) = checked
        && !checked.has(path, &want.blake3)
    {
        checked.forget(path);
        let before = Checked::look(path)?;
        let mut h = blake3::Hasher::new();
        h.update_reader(std::fs::File::open(path)?)?;
        ensure!(
            h.finalize()
                .to_hex()
                .as_str()
                .eq_ignore_ascii_case(&want.blake3),
            "the BLAKE3 sum differs"
        );
        checked.add(path, &want.blake3, &before);
    }
    Ok(())
}

/// The source in the name of a layer file, `<prefix><source>.jgf`.
fn layer_of<'a>(file: &'a str, prefix: &str) -> Option<&'a str> {
    let s = file.strip_prefix(prefix)?.strip_suffix(".jgf")?;
    plain(s, 64).then_some(s)
}

fn load(
    path: &Path,
    m: Manifest,
    signature: blake3::Hash,
    checked: Option<&Checked>,
    made: &Arc<Made>,
) -> anyhow::Result<Loaded> {
    let mut broken = Vec::new();
    let mut open = |name: &str, f: &mut dyn FnMut(&Path, &str) -> anyhow::Result<()>| {
        let Some(entry) = m.files.get(name) else {
            return;
        };
        let p = path.join(name);
        if let Err(e) = check_file(&p, entry, checked).and_then(|()| f(&p, &entry.blake3)) {
            broken.push((name.to_owned(), format!("{e:#}")));
        }
    };
    let (mut tiles, mut features) = (None, None);
    let (mut extras, mut indexes) = (Vec::new(), Vec::new());
    let (mut router, mut terrain) = (None, None);
    open("tiles.jgf", &mut |p, sum| {
        let file = Container::open(p, FileKind::Tiles)?;
        let set = TileSet::new(file, geoformat::tile::BLOBS, sum)?;
        tiles = Some(Arc::new(
            set.with_features(&path.join("features.jgf"), made)?,
        ));
        Ok(())
    });
    let feature_set = |p: &Path| {
        anyhow::Ok(FeatureSet {
            file: Arc::new(FeatureFile::open(p)?),
            index: OnceLock::new(),
            layers: OnceLock::new(),
            overview: RwLock::default(),
            no_overview: Mutex::default(),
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
    // Roads, countries and the map of the whole world are of the Earth.
    let earth = m.body() == &EARTH;
    if earth {
        open("graph.jgf", &mut |p, _| {
            router = Some(routing::Router::open(p)?);
            Ok(())
        });
    }
    open("terrain.jgf", &mut |p, sum| {
        terrain = Some(TerrainSet::open(p, sum)?);
        Ok(())
    });
    let (mut place, mut lands) = (None, None);
    if earth {
        open(territory::FILE, &mut |p, _| {
            place = Some(Arc::new(Territory::read(p)?));
            Ok(())
        });
        open(Lands::FILE, &mut |p, _| {
            lands = Some(Lands::read(p)?);
            Ok(())
        });
    }
    let planet = (!earth).then(|| Planet::open(&m, &mut open));
    let [w, s, e, n] = m.bbox;
    let dataset = Dataset {
        lands,
        planet,
        territory: place,
        on_demand: AtomicBool::new(false),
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

/// Files of the indexes of a feature file.
fn index_names(d: &Dataset, file: &str) -> Vec<String> {
    let Some(sum) = d.manifest.files.get(file).map(|f| &f.blake3) else {
        return Vec::new();
    };
    // The sum comes from the manifest and is not trusted as a file name.
    if sum.len() != 64 || !safe_name(sum) {
        return Vec::new();
    }
    let sum = sum.to_ascii_lowercase();
    let mut out = vec![format!("{sum}.idx")];
    if file == "features.jgf" {
        out.push(format!("{sum}.layers.idx"));
        out.push(format!("{sum}.far.idx"));
    }
    out
}

#[derive(Default, Clone)]
struct Slot {
    current: Option<Arc<Dataset>>,
    /// Still served by version, for pages opened before the change.
    previous: Option<Arc<Dataset>>,
    /// A version that was refused, so that it is not checked again and again.
    rejected: Option<blake3::Hash>,
}

/// With more datasets than this their indexes are made on demand: they cost
/// a minute and a hundred megabytes for a large country.
const INDEXED_AT_ONCE: usize = 8;
/// Left free on the disk by what is made ahead, bytes.
const SPARE: u64 = 5 << 30;

#[derive(Default)]
struct Wanted {
    list: Vec<Arc<Dataset>>,
    /// Countries without an overview, made when nobody waits for anything.
    later: VecDeque<Arc<Dataset>>,
    working: bool,
}

pub struct Catalog {
    dir: PathBuf,
    index_dir: PathBuf,
    made: Arc<Made>,
    /// What is known of the borders of countries.
    border_dir: PathBuf,
    /// `None`: the sums are not looked at.
    checked: Option<Checked>,
    /// Indexes that were read as a whole and are sound.
    sound: Checked,
    world: RwLock<Option<Arc<World>>>,
    /// Indexes somebody waits for.
    wanted: Mutex<Wanted>,
    slots: RwLock<BTreeMap<String, Slot>>,
    /// One refresh at a time.
    refreshing: Mutex<()>,
    scanned: AtomicBool,
}

impl Catalog {
    pub fn new(data_dir: &Path, state_dir: &Path, verify: bool) -> Self {
        Self {
            dir: data_dir.join("datasets"),
            index_dir: state_dir.join("index"),
            made: Arc::new(Made::new(state_dir.join("tiles"))),
            border_dir: state_dir.join("borders"),
            checked: verify.then(|| Checked::open(state_dir.join("checked.json"))),
            sound: Checked::open(state_dir.join("indexes.json")),
            world: RwLock::default(),
            wanted: Mutex::default(),
            slots: RwLock::default(),
            refreshing: Mutex::default(),
            scanned: AtomicBool::new(false),
        }
    }

    /// Whether the first scan is over.
    pub fn scanned(&self) -> bool {
        self.scanned.load(Ordering::Acquire)
    }

    fn read(&self) -> std::sync::RwLockReadGuard<'_, BTreeMap<String, Slot>> {
        self.slots.read().unwrap_or_else(|e| e.into_inner())
    }

    /// The map of everything, if the overview of the world is installed.
    pub fn world(&self) -> Option<Arc<World>> {
        let w = self.world.read().unwrap_or_else(|e| e.into_inner());
        w.clone()
    }

    /// Puts the world together anew if its datasets are not the same.
    fn update_world(&self) {
        let (base, members) = {
            let slots = self.read();
            let base = slots.get(territory::BASE).and_then(|s| s.current.clone());
            let members: Vec<_> = slots
                .iter()
                .filter(|(id, _)| *id != territory::BASE)
                .filter_map(|(_, s)| s.current.clone())
                .filter(|d| d.territory.is_some() && d.on_earth())
                .collect();
            (base, members)
        };
        let old = self.world();
        let new = match (base, &old) {
            (Some(b), Some(w)) if w.is_of(&b, &members) => return,
            (None, None) => return,
            (b, _) => b.map(|b| Arc::new(World::new(b, members, self.border_dir.clone()))),
        };
        if let Some(w) = &new {
            tracing::info!(
                countries = w.members.len(),
                version = w.version,
                "the world has changed"
            );
        }
        *self.world.write().unwrap_or_else(|e| e.into_inner()) = new;
    }

    /// Current versions of maps of the Earth, smallest area first. The overview
    /// of the world is not a map to choose and only found by its name. Whatever
    /// asks for no dataset by name means the Earth, so other bodies are apart:
    /// [`Catalog::planets`].
    pub fn all(&self) -> Vec<Arc<Dataset>> {
        let mut v: Vec<_> = self
            .read()
            .iter()
            .filter(|(id, _)| !world::hidden(id))
            .filter_map(|(_, s)| s.current.clone())
            .filter(|d| d.on_earth())
            .collect();
        v.sort_by(|a, b| a.area().total_cmp(&b.area()));
        v
    }

    /// Current versions of maps of other bodies, by their names.
    pub fn planets(&self) -> Vec<Arc<Dataset>> {
        let slots = self.read();
        let all = slots.values().filter_map(|s| s.current.clone());
        all.filter(|d| !d.on_earth()).collect()
    }

    /// The map of a body; of several the one with the name of the body.
    pub fn planet(&self, body: &str) -> Option<Arc<Dataset>> {
        let mut all = self.planets();
        all.retain(|d| d.manifest.body().id == body);
        all.sort_by_key(|d| d.manifest.id != body);
        all.into_iter().next()
    }

    /// The directory of a version.
    pub fn path(&self, d: &Dataset) -> PathBuf {
        self.dir.join(&d.manifest.id).join(&d.manifest.version)
    }

    /// A dataset of any body.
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
    pub fn refresh(self: &Arc<Self>) -> Vec<AuditEvent> {
        let _one = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        let mut events = Vec::new();
        let mut seen = Vec::new();
        // A list that broke off half-way says nothing about the rest of them.
        let list = std::fs::read_dir(&self.dir).and_then(Iterator::collect);
        let entries: Vec<std::fs::DirEntry> = match list {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(e) => {
                tracing::error!(error = %e, "cannot list the datasets");
                self.finish_scan();
                return events; // keep what is open
            }
        };
        let mut late = Vec::new();
        for entry in entries {
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            if id == territory::WORLD {
                tracing::warn!("datasets/world is not read: this name means all datasets together");
                continue;
            }
            if !safe_name(&id) {
                continue;
            }
            let there = is_there(std::fs::metadata(entry.path().join("current")));
            if there.is_none() {
                // The system could not tell, for want of memory for example: what is open stays.
                seen.push(id);
            } else if there == Some(true) {
                if self.quick(&entry.path()) {
                    self.refresh_one(&id, &entry.path(), &mut events);
                } else {
                    late.push((id.clone(), entry.path()));
                }
                seen.push(id);
            }
        }
        // Reading a large country for the first time takes a while: the
        // others are shown meanwhile.
        if !self.read().is_empty() && !late.is_empty() {
            self.update_world();
            self.finish_scan();
        }
        for (id, path) in late {
            self.refresh_one(&id, &path, &mut events);
            self.update_world();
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
        self.update_world();
        self.finish_scan();
        self.recheck(&mut events);
        if let Some(c) = &self.checked {
            c.save(self.files().into_iter());
        }
        self.build_indexes();
        events
    }

    /// The current version of every dataset, for a program that only reads
    /// them: no map of the world is put together and nothing is indexed.
    pub fn open_all(&self) -> anyhow::Result<()> {
        for entry in std::fs::read_dir(&self.dir)? {
            let entry = entry?;
            if let Ok(id) = entry.file_name().into_string()
                && plain(&id, 100)
                && entry.path().is_dir()
            {
                self.refresh_one(&id, &entry.path(), &mut Vec::new());
            }
        }
        Ok(())
    }

    /// What finds objects by their ids, for a program that only reads. An index
    /// a server has made is not read as a whole: they are gigabytes.
    pub fn open_index(&self, d: &Dataset) -> anyhow::Result<Option<FeatureIndex>> {
        let names = index_names(d, "features.jgf");
        let (Some(name), Some(f)) = (names.first(), &d.features) else {
            return Ok(None);
        };
        let path = self.index_dir.join(name);
        FeatureIndex::open_or_build(&path, &f.file, path.exists()).map(Some)
    }

    /// Whether opening the current version needs no reading of its files.
    fn quick(&self, dir: &Path) -> bool {
        let Some(checked) = &self.checked else {
            return true;
        };
        // What cannot be read is refused at once.
        current(dir).map_or(true, |(_, path, text)| {
            serde_json::from_str::<Manifest>(&text).map_or(true, |m| {
                let mut files = m.files.iter();
                files.all(|(n, f)| !plain(n, 100) || checked.has(&path.join(n), &f.blake3))
            })
        })
    }

    /// Files of all datasets in use.
    fn files(&self) -> Vec<PathBuf> {
        let slots = self.read();
        let all = slots.values().flat_map(|s| [&s.current, &s.previous]);
        all.flatten()
            .flat_map(|d| {
                let dir = self.dir.join(&d.manifest.id).join(&d.manifest.version);
                d.manifest.files.keys().map(move |n| dir.join(n))
            })
            .collect()
    }

    /// Reads one file again whose last check was long ago. A damaged one is
    /// not used any more.
    fn recheck(&self, events: &mut Vec<AuditEvent>) {
        let Some(checked) = &self.checked else { return };
        let Some(path) = checked.due(self.files().into_iter()) else {
            return;
        };
        checked.forget(&path);
        let slots = self.read().clone();
        let owner = slots.values().filter_map(|s| s.current.as_ref()).find(|d| {
            path.parent() == Some(&self.dir.join(&d.manifest.id).join(&d.manifest.version))
        });
        let (Some(d), Some(name)) = (owner, path.file_name().and_then(|n| n.to_str())) else {
            return;
        };
        let Some(want) = d.manifest.files.get(name) else {
            return;
        };
        let Err(e) = check_file(&path, want, Some(checked)) else {
            return;
        };
        let id = &d.manifest.id;
        if e.chain().any(|c| c.downcast_ref().is_some_and(passing)) {
            tracing::warn!(dataset = id, file = name, error = %format!("{e:#}"), "a data file could not be read now");
            return;
        }
        tracing::error!(dataset = id, file = name, error = %format!("{e:#}"), "a data file is damaged");
        events.push(
            AuditEvent::system("dataset.damaged")
                .target(id)
                .details(serde_json::json!({ "version": d.manifest.version, "file": name })),
        );
        // Opened again without the damaged file.
        let mut slots = self.slots.write().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = slots.get_mut(id) {
            s.current = None;
        }
        drop(slots);
        self.refresh_one(id, &self.dir.join(id), events);
        self.update_world();
    }

    /// Asks for the indexes of a dataset to be made in the background.
    pub fn want(self: &Arc<Self>, d: &Arc<Dataset>) {
        let mut w = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        if !w.list.iter().any(|x| Arc::ptr_eq(x, d)) {
            w.list.push(d.clone());
        }
        let working = std::mem::replace(&mut w.working, true);
        drop(w);
        if !working {
            self.work();
        }
    }

    /// Makes the overviews that are missing, the ones that are nearly ready
    /// and the small countries first.
    fn want_overviews(self: &Arc<Self>) {
        let Some(world) = self.world() else { return };
        let mut missing: Vec<_> = (world.members.iter().enumerate())
            .filter_map(|(n, d)| {
                let f = d.features.as_ref()?;
                let key = world.land_key(n);
                let has = f.overview().is_some_and(|o| o.key() == key);
                let failed = f.no_overview.lock().unwrap_or_else(|e| e.into_inner());
                if has || failed.as_ref() == Some(&key) {
                    return None;
                }
                let names = index_names(d, "features.jgf");
                let there = |i: usize| {
                    names
                        .get(i)
                        .is_some_and(|n| self.index_dir.join(n).exists())
                };
                let bytes = d.manifest.files.get("features.jgf").map_or(0, |f| f.bytes);
                Some(((!there(2), !there(1), bytes), d.clone()))
            })
            .collect();
        missing.sort_by_key(|m| m.0);
        let mut w = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
        w.later = missing.into_iter().map(|m| m.1).collect();
        if w.later.is_empty() || std::mem::replace(&mut w.working, true) {
            return;
        }
        drop(w);
        self.work();
    }

    fn make_overview(&self, d: &Dataset) {
        let (Some(world), Some(f)) = (self.world(), &d.features) else {
            return;
        };
        let id = &d.manifest.id;
        let Some(me) = world.members.iter().position(|m| m.manifest.id == *id) else {
            return;
        };
        let key = world.land_key(me);
        let names = index_names(d, "features.jgf");
        let [_, layers, far] = &names[..] else { return };
        let (layers, far) = (self.index_dir.join(layers), self.index_dir.join(far));
        let made = self
            .whole(&far, |sound| Overview::open(&far, &key, sound))
            .or_else(|_| {
                let own = |p: WorldPoint| world.partition.owner(p.to_coord()) == Some(me);
                let start = std::time::Instant::now();
                let opened;
                let index = match f.layers() {
                    Some(Some(i)) => i,
                    _ => {
                        if !layers.exists() {
                            let bytes = d.manifest.files.get("features.jgf").map_or(0, |f| f.bytes);
                            // On a new server there is no such directory yet.
                            std::fs::create_dir_all(&self.index_dir)?;
                            let (_, free) = crate::jobs::disk(&self.index_dir)?;
                            anyhow::ensure!(
                                free > 2 * bytes + SPARE,
                                "too little room on the disk"
                            );
                        }
                        opened = self.whole(&layers, |sound| {
                            LayerIndex::open_or_build(&layers, &f.file, sound)
                        })?;
                        &opened
                    }
                };
                Overview::build(&far, index, &key, own)?;
                tracing::info!(
                    dataset = id,
                    seconds = start.elapsed().as_secs_f32(),
                    "overview of the layers made"
                );
                self.whole(&far, |sound| Overview::open(&far, &key, sound))
            });
        match made {
            Ok(o) => *f.overview.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(o)),
            Err(e) => {
                tracing::error!(dataset = id, error = %format!("{e:#}"), "no overview of the layers");
                *f.no_overview.lock().unwrap_or_else(|e| e.into_inner()) = Some(key);
            }
        }
    }

    /// The thread that makes the indexes, one at a time.
    fn work(self: &Arc<Self>) {
        let this = self.clone();
        let made = std::thread::Builder::new()
            .name("index".into())
            .spawn(move || {
                loop {
                    let (next, later) = {
                        let mut w = this.wanted.lock().unwrap_or_else(|e| e.into_inner());
                        // Finding an object by its id takes a small index: a card
                        // of one country does not wait for the layers of another.
                        let quick = w.list.iter().find(|d| !d.finds()).cloned();
                        if let Some(d) = quick {
                            drop(w);
                            let find = || this.index_ids(&d);
                            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(find)).is_ok()
                                && d.finds()
                            {
                                continue;
                            }
                            w = this.wanted.lock().unwrap_or_else(|e| e.into_inner());
                        }
                        // It stays in the list while it is being made.
                        let first = w.list.first().cloned().map(|d| (d, false));
                        let next = first.or_else(|| Some((w.later.pop_front()?, true)));
                        w.working = next.is_some();
                        match next {
                            Some(n) => n,
                            None => return,
                        }
                    };
                    let work = std::panic::AssertUnwindSafe(|| match later {
                        true => this.make_overview(&next),
                        false => drop(this.index(&next)),
                    });
                    if std::panic::catch_unwind(work).is_err() {
                        tracing::error!(dataset = next.manifest.id, "indexing has failed");
                    }
                    this.make_room();
                    this.save_sound();
                    if later {
                        continue;
                    }
                    let mut w = this.wanted.lock().unwrap_or_else(|e| e.into_inner());
                    w.list.retain(|d| !Arc::ptr_eq(d, &next));
                }
            });
        if let Err(e) = made {
            tracing::error!(error = %e, "no thread for the indexes");
            let mut w = self.wanted.lock().unwrap_or_else(|e| e.into_inner());
            *w = Wanted::default();
        }
    }

    fn finish_scan(&self) {
        self.scanned.store(true, Ordering::Release);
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
            let loaded = load(&path, m, signature, self.checked.as_ref(), &self.made);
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
                let had = |d: &Arc<Dataset>| {
                    let f = d.features.as_ref();
                    f.is_none_or(|f| f.index.get().is_some())
                };
                if old.current.as_ref().is_some_and(had) {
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

    /// Only what finds objects by their ids.
    fn index_ids(&self, d: &Dataset) {
        let own = d.features.iter().map(|f| ("features.jgf", f));
        for (file, f) in own.chain(d.extras.iter().map(|(n, f)| (&n[..], f))) {
            self.index_part(d, file, f, false);
        }
    }

    fn index_file(&self, d: &Dataset, file: &str, f: &FeatureSet) -> Vec<String> {
        self.index_part(d, file, f, true)
    }

    fn index_part(&self, d: &Dataset, file: &str, f: &FeatureSet, layers: bool) -> Vec<String> {
        let names = index_names(d, file);
        let Some(name) = names.first() else {
            return names;
        };
        let failed = |e: &anyhow::Error| {
            tracing::error!(
                dataset = d.manifest.id,
                file,
                error = %format!("{e:#}"),
                "cannot index the features"
            );
        };
        f.index.get_or_init(|| {
            let path = self.index_dir.join(name);
            let open = |sound| FeatureIndex::open_or_build(&path, &f.file, sound);
            self.whole(&path, open).inspect_err(failed).ok()
        });
        if let Some(layers) = names.get(1).filter(|_| layers) {
            f.layers.get_or_init(|| {
                let path = self.index_dir.join(layers);
                let open = |sound| LayerIndex::open_or_build(&path, &f.file, sound);
                self.whole(&path, open).inspect_err(failed).ok()
            });
        }
        names
    }

    /// Opens an index, reading it as a whole only if nobody has since it was
    /// written: those of all countries are tens of gigabytes.
    fn whole<T>(&self, path: &Path, open: impl Fn(bool) -> anyhow::Result<T>) -> anyhow::Result<T> {
        if self.sound.lately(path, "") {
            return open(true);
        }
        let before = Checked::look(path).ok();
        let made = open(false)?;
        // One that was built just now has been read after that.
        let look = Checked::look(path)?;
        if before.is_none_or(|b| b == look) {
            self.sound.add(path, "", &look);
        }
        Ok(made)
    }

    /// Removes the layers of countries nobody has looked at since the start
    /// when all of them take too much. Seen from afar they have an overview,
    /// and from near they are made again in seconds.
    fn make_room(&self) {
        let mut idle = Vec::new();
        let mut taken = 0;
        for d in self.all() {
            let Some(f) = &d.features else { continue };
            let Some(name) = index_names(&d, "features.jgf").into_iter().nth(1) else {
                continue;
            };
            let path = self.index_dir.join(name);
            let Ok(m) = std::fs::metadata(&path) else {
                continue;
            };
            taken += m.len();
            if f.layers.get().is_none() && f.overview().is_some() {
                idle.push((m.modified().ok(), path, m.len()));
            }
        }
        for path in surplus(idle, taken, LAYERS_ROOM) {
            let _ = std::fs::remove_file(path);
        }
    }

    fn save_sound(&self) {
        let files = std::fs::read_dir(&self.index_dir).into_iter().flatten();
        self.sound.save(files.flatten().map(|e| e.path()));
    }

    fn build_indexes(self: &Arc<Self>) {
        let mut all = self.all();
        all.extend(self.get(territory::BASE));
        // Small, and not counted with the countries.
        let planets = self.planets();
        let mut used: Vec<String> = if all.len() <= INDEXED_AT_ONCE {
            all.iter().flat_map(|d| self.index(d)).collect()
        } else {
            let names = |d: &Arc<Dataset>| {
                d.on_demand.store(true, Ordering::Relaxed);
                let layers = d.extras.iter().map(|(n, _)| n.as_str());
                let files = std::iter::once("features.jgf").chain(layers);
                files.flat_map(|f| index_names(d, f)).collect::<Vec<_>>()
            };
            all.iter().flat_map(names).collect()
        };
        used.extend(planets.iter().flat_map(|d| self.index(d)));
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
        self.save_sound();
        self.want_overviews();
    }
}

/// Bytes the layers of all countries together may take on the disk.
const LAYERS_ROOM: u64 = 4 << 30;

/// Which of the files that may go have to, the ones made first before others.
fn surplus<T: Ord>(mut idle: Vec<(T, PathBuf, u64)>, taken: u64, room: u64) -> Vec<PathBuf> {
    idle.sort();
    let mut over = taken.saturating_sub(room);
    let first = idle.into_iter().take_while(|f| {
        let more = over > 0;
        over = over.saturating_sub(f.2);
        more
    });
    first.map(|f| f.1).collect()
}

/// Whether the computer is short of something now, which says nothing about the file.
fn passing(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::{Interrupted, OutOfMemory, WouldBlock};
    // Too many open files, in this process or in all.
    matches!(e.kind(), OutOfMemory | WouldBlock | Interrupted)
        || matches!(e.raw_os_error(), Some(23 | 24))
}

/// `None`: it cannot be told now.
fn is_there(m: std::io::Result<std::fs::Metadata>) -> Option<bool> {
    match m {
        Ok(m) => Some(m.is_file()),
        Err(e) if passing(&e) => None,
        Err(_) => Some(false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_that_is_short_of_memory_has_removed_nothing() {
        let e = |n| Err(std::io::Error::from_raw_os_error(n));
        assert_eq!(is_there(e(12)), None); // ENOMEM
        assert_eq!(is_there(e(24)), None); // EMFILE
        assert_eq!(is_there(e(2)), Some(false)); // ENOENT
        let file = std::fs::metadata(std::env::current_exe().unwrap());
        assert_eq!(is_there(file), Some(true));
    }

    #[test]
    fn only_as_many_layers_go_as_must() {
        let f = |t: u32, n: &str| (t, PathBuf::from(n), 10);
        let idle = || vec![f(3, "c"), f(1, "a"), f(2, "b")];
        assert!(surplus(idle(), 40, 40).is_empty());
        assert_eq!(surplus(idle(), 41, 40), [PathBuf::from("a")]);
        assert_eq!(surplus(idle(), 51, 40).len(), 2);
        assert_eq!(surplus(idle(), 900, 40).len(), 3);
    }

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
