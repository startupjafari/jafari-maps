//! Tiles of the world. Those of one country are its own bytes; those where
//! countries meet are put together once and kept.

use super::World;
use crate::data::Dataset;
use bytes::Bytes;
use geobuild::compose::{Cover, Seam, magnify};
use geobuild::tiles::is_built;
use geocore::{Class, Layer, TileId};
use geoformat::raster::{HeightTile, SAMPLES};
use geoformat::tile::Tile;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Up to this zoom a tile may be made of very many countries: these are kept
/// on the disk, and made before anybody asks.
const KEPT_ZOOM: u8 = 7;
const EARLY_ZOOM: u8 = 4;
/// All countries show the same coarse sea up to this zoom.
const ONE_SEA: u8 = geobuild::tiles::WORLD_ZOOMS;
const MEMORY: usize = 64 << 20;
const DISK: u64 = 256 << 20;
/// Heights that are put together are written with this step, centimetres.
const STEP: u16 = 30;

/// Fills what a tile lacks from the deepest tile above it that a dataset has.
fn fill_from_above(heights: &mut [f32], tile: TileId, d: &Arc<Dataset>) -> Result<()> {
    let Some(t) = d.terrain.as_ref().filter(|t| t.info.max_zoom < tile.z) else {
        return Ok(());
    };
    let n = tile.z - t.info.max_zoom;
    let above = TileId {
        z: t.info.max_zoom,
        x: tile.x >> n,
        y: tile.y >> n,
    };
    let Some(blob) = t.tiles.get(above).map_err(damage(d))? else {
        return Ok(());
    };
    let coarse = HeightTile::decode(&blob).map_err(damage(d))?;
    let side = f64::from(1u32 << n);
    let place = |t: u32, i: usize| {
        let inside = f64::from(t % (1 << n)) + i as f64 / (SAMPLES - 1) as f64;
        inside / side
    };
    for (i, h) in heights.iter_mut().enumerate().filter(|(_, h)| h.is_nan()) {
        let (u, v) = (place(tile.x, i % SAMPLES), place(tile.y, i / SAMPLES));
        *h = coarse.sample(u, v).unwrap_or(f32::NAN);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Map,
    Terrain,
}

/// How a tile is answered.
pub enum Source {
    /// The bytes of one dataset as they are.
    Own(Arc<Dataset>),
    /// Has to be put together.
    Made(Made),
    /// Nobody has anything here.
    Nothing,
}

pub struct Made {
    tile: TileId,
    /// `None`: it was found before, and is found again if the tile is gone
    /// from the cache.
    cover: Option<Arc<Cover>>,
    kind: Kind,
    /// Of everything the tile is made of.
    key: blake3::Hash,
}

impl Made {
    pub fn etag(&self) -> String {
        format!("\"{}\"", &self.key.to_hex()[..32])
    }
}

/// What [`World::source`] has found: at small scales the borders of all
/// countries are gone through for that, a tenth of a second and more.
#[derive(Default)]
pub(super) struct Known {
    answers: Mutex<HashMap<(u8, u64), Answer>>,
    turns: Turns,
    /// The map and the heights of a tile are asked for together.
    covers: Mutex<VecDeque<(u64, Arc<Cover>)>>,
}

/// So many of them are at hand.
const COVERS: usize = 8;

/// Whoever comes first does the work for all who want the same.
#[derive(Default)]
struct Turns([Mutex<()>; 32]);

impl Turns {
    fn take(&self, n: usize) -> MutexGuard<'_, ()> {
        let turn = &self.0[n % self.0.len()];
        turn.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Answer {
    Own(usize),
    /// The bytes of the overview.
    Base,
    Made(blake3::Hash),
    Nothing,
}

impl Answer {
    fn to_text(self) -> String {
        match self {
            Self::Own(n) => format!("own {n}"),
            Self::Base => "base".into(),
            Self::Made(key) => format!("made {}", key.to_hex()),
            Self::Nothing => "nothing".into(),
        }
    }

    fn from_text(s: &str, members: usize) -> Option<Self> {
        Some(match s.split_once(' ') {
            Some(("own", n)) => Self::Own(n.parse().ok().filter(|n| *n < members)?),
            Some(("made", key)) => Self::Made(blake3::Hash::from_hex(key).ok()?),
            None if s == "base" => Self::Base,
            None if s == "nothing" => Self::Nothing,
            _ => return None,
        })
    }
}

/// What went wrong, and in which dataset.
pub struct Damage {
    pub dataset: Arc<Dataset>,
    pub error: geoformat::Error,
}

type Result<T> = std::result::Result<T, Damage>;

pub(super) fn damage(dataset: &Arc<Dataset>) -> impl Fn(geoformat::Error) -> Damage + '_ {
    move |error| Damage {
        dataset: dataset.clone(),
        error,
    }
}

/// The tile of one dataset, from its deepest zoom if need be. Open sea is not
/// written below open sea, see `docs/GEOFORMAT.md`: for a tile that is missing
/// the nearest one above it tells what is there.
pub(super) fn part(d: &Arc<Dataset>, t: TileId) -> Result<Tile> {
    let Some(tiles) = &d.tiles else {
        return Ok(Tile::default());
    };
    let above = |z: u8| TileId {
        z,
        x: t.x >> (t.z - z),
        y: t.y >> (t.z - z),
    };
    let deepest = above(t.z.min(d.manifest.max_zoom));
    let get = |id| -> Result<Option<Tile>> {
        let blob = tiles.get(id).map_err(damage(d))?;
        blob.map(|b| Tile::from_blob(&b))
            .transpose()
            .map_err(damage(d))
    };
    if let Some(tile) = get(deepest)? {
        return Ok(if deepest == t {
            tile
        } else {
            magnify(&tile, deepest, t)
        });
    }
    for from in (0..deepest.z).rev().map(above) {
        let Some(tile) = get(from)? else { continue };
        return Ok(if tile.is_open_sea() {
            Tile::open_sea()
        } else if is_built(&d.bbox, deepest) {
            Tile::default() // empty land
        } else {
            // Too far from its data to be built: the coast as it is above.
            sea(magnify(&tile, from, t))
        });
    }
    Ok(Tile::default())
}

/// What stands for a tile that a dataset does not have: open sea or nothing.
pub fn missing(d: &Arc<Dataset>, t: TileId) -> Result<Option<Vec<u8>>> {
    let tile = part(d, t)?;
    if !tile.is_open_sea() {
        return Ok(None);
    }
    tile.to_blob().map(Some).map_err(damage(d))
}

impl World {
    /// Cheap: `None` when it has to be found, see [`World::source`].
    pub fn known_source(&self, t: TileId, kind: Kind) -> Option<Source> {
        if t.z > KEPT_ZOOM {
            return None;
        }
        let answer = *self.answers().get(&(kind as u8, t.key()))?;
        Some(match answer {
            Answer::Own(n) => Source::Own(self.members[n].clone()),
            Answer::Base => Source::Own(self.base.clone()),
            Answer::Nothing => Source::Nothing,
            Answer::Made(key) => Source::Made(Made {
                tile: t,
                cover: None,
                kind,
                key,
            }),
        })
    }

    /// Blocking at the zooms that are [`World::is_slow`]: the borders of all
    /// countries are gone through, which takes seconds for a large tile.
    pub fn source(&self, t: TileId, kind: Kind) -> Result<Source> {
        if !Self::is_slow(t) {
            return Ok(self.find_source(t, kind)?.0);
        }
        if let Some(s) = self.known_source(t, kind) {
            return Ok(s);
        }
        let _turn = self.known.turns.take(t.key() as usize);
        if let Some(s) = self.known_source(t, kind) {
            return Ok(s);
        }
        let (source, answer) = self.find_source(t, kind)?;
        self.answers().insert((kind as u8, t.key()), answer);
        Ok(source)
    }

    /// Whether to look for this tile may be to make it out of its objects.
    pub fn makes(&self, t: TileId) -> bool {
        let mut maps = self.members.iter().filter_map(|d| d.tiles.as_ref());
        maps.any(|m| m.may_make(t))
    }

    pub fn is_slow(t: TileId) -> bool {
        t.z <= KEPT_ZOOM
    }

    fn answers(&self) -> MutexGuard<'_, HashMap<(u8, u64), Answer>> {
        let known = &self.known.answers;
        known.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What was found when the server ran before. The version of the world
    /// tells all that the answers depend on.
    fn recall(&self, path: &std::path::Path) -> bool {
        let Some(Some(b)) = read(path) else {
            return false;
        };
        let line = |l: &str| {
            let mut w = l.splitn(3, ' ');
            let (kind, key) = (w.next()?.parse().ok()?, w.next()?.parse().ok()?);
            Some((
                (kind, key),
                Answer::from_text(w.next()?, self.members.len())?,
            ))
        };
        let text = std::str::from_utf8(&b).unwrap_or_default();
        self.answers().extend(text.lines().filter_map(line));
        true
    }

    fn remember(&self, path: &std::path::Path) -> std::io::Result<()> {
        let line =
            |((kind, key), a): (&(u8, u64), &Answer)| format!("{kind} {key} {}\n", a.to_text());
        let text: String = self.answers().iter().map(line).collect();
        write(path, Some(text.as_bytes()))
    }

    fn find_source(&self, t: TileId, kind: Kind) -> Result<(Source, Answer)> {
        let cover = self.cover(t);
        // The coarse heights of the whole world, where nobody has better ones.
        let ground = || match has_heights(&self.base, t.z) {
            true => Ok((Source::Own(self.base.clone()), Answer::Base)),
            false => Ok((Source::Nothing, Answer::Nothing)),
        };
        if let Cover::One(Some(n)) = *cover {
            let d = &self.members[n];
            let deep = |max: u8| t.z <= max;
            let own = match kind {
                Kind::Map if deep(d.manifest.max_zoom) => d.tiles.as_ref(),
                Kind::Map => None,
                Kind::Terrain => match &d.terrain {
                    Some(h) if deep(h.info.max_zoom) => Some(&h.tiles),
                    _ => return ground(),
                },
            };
            // The names of countries are the same wherever they come from.
            let labelled = kind == Kind::Map && self.labels[n].touch(t);
            if let Some(own) = own.filter(|_| !labelled) {
                // Without one it may be open sea: see `part`.
                if kind == Kind::Terrain || own.get(t).map_err(damage(d))?.is_some() {
                    return Ok((Source::Own(d.clone()), Answer::Own(n)));
                }
            }
        }
        let owners = match &*cover {
            Cover::One(o) => std::slice::from_ref(o),
            Cover::Seam(s) => &s.owners,
        };
        let own = |n: &usize| has_heights(&self.members[*n], t.z);
        if kind == Kind::Terrain && !owners.iter().flatten().any(own) {
            return ground();
        }
        let mut h = blake3::Hasher::new();
        h.update(&t.key().to_le_bytes()).update(&[kind as u8]);
        h.update(self.ground.as_bytes());
        let mut parts: Vec<usize> = owners.iter().flatten().copied().collect();
        if kind == Kind::Map && !matches!(*cover, Cover::One(Some(_))) {
            // They decide which borders of the overview are shown.
            parts.extend(self.partition.sets_near(t));
        }
        for d in parts.iter().map(|n| &self.members[*n]) {
            h.update(d.manifest.id.as_bytes()).update(&[0]);
            h.update(d.signature().as_bytes());
        }
        let key = h.finalize();
        let made = Made {
            tile: t,
            key,
            cover: Some(cover),
            kind,
        };
        Ok((Source::Made(made), Answer::Made(key)))
    }

    fn cover(&self, t: TileId) -> Arc<Cover> {
        if !Self::is_slow(t) {
            return Arc::new(self.partition.cover(t));
        }
        let covers = || self.known.covers.lock().unwrap_or_else(|e| e.into_inner());
        let known = covers()
            .iter()
            .find(|c| c.0 == t.key())
            .map(|c| c.1.clone());
        known.unwrap_or_else(|| {
            let made = Arc::new(self.partition.cover(t));
            let mut covers = covers();
            covers.truncate(COVERS - 1);
            covers.push_front((t.key(), made.clone()));
            made
        })
    }

    /// Slow: milliseconds, seconds for the whole world. `None`: it is empty.
    pub fn make(&self, m: &Made) -> Result<Option<Vec<u8>>> {
        let again;
        let cover = match &m.cover {
            Some(c) => c,
            None => {
                again = self.cover(m.tile);
                &again
            }
        };
        match m.kind {
            Kind::Map => self.make_map(m, cover),
            Kind::Terrain => self.make_terrain(m, cover),
        }
    }

    fn make_map(&self, m: &Made, cover: &Cover) -> Result<Option<Vec<u8>>> {
        if let Cover::One(Some(n)) = cover {
            let mut tile = part(&self.members[*n], m.tile)?;
            self.partition.relabel(*n, &mut tile);
            return self.packed(&tile);
        }
        let base = part(&self.base, m.tile)?;
        let drawn = || {
            let load = |n: usize, id| part(&self.members[n], id);
            self.partition.drawn(m.tile, &base, load)
        };
        let tile = match cover {
            Cover::Seam(s) => {
                let one = |o: &Option<usize>| match o {
                    Some(n) => part(&self.members[*n], m.tile),
                    None => Ok(Tile::default()),
                };
                let parts = s.owners.iter().map(one).collect::<Result<Vec<_>>>()?;
                let drawn = drawn()?;
                let one_sea = m.tile.z <= ONE_SEA;
                self.partition
                    .merge(m.tile, s, parts, base, &drawn, one_sea)
            }
            Cover::One(_) => {
                if m.tile.z <= self.base.manifest.max_zoom && !self.partition.touches(&base) {
                    // Its own bytes: they need not be packed again.
                    let own = self.base.tiles.as_ref().map(|t| t.get(m.tile));
                    let own = own.transpose().map_err(damage(&self.base))?.flatten();
                    if let Some(b) = own {
                        return Ok(Some(b.to_vec()));
                    }
                }
                let drawn = drawn()?;
                self.partition.overview(m.tile, base, &drawn)
            }
        };
        self.packed(&tile)
    }

    fn packed(&self, tile: &Tile) -> Result<Option<Vec<u8>>> {
        if tile.is_empty() {
            return Ok(None);
        }
        tile.to_blob().map(Some).map_err(damage(&self.base))
    }

    fn make_terrain(&self, m: &Made, cover: &Cover) -> Result<Option<Vec<u8>>> {
        let Cover::Seam(Seam { owners, .. }) = cover else {
            return Ok(None);
        };
        let mut heights: Option<Vec<f32>> = None;
        // Between the outline of a country and the last of its heights both have
        // some: those of the overview only fill what is left.
        let own = owners.iter().flatten().map(|n| &self.members[*n]);
        for d in own.chain([&self.base]) {
            let Some(t) = d.terrain.as_ref().filter(|t| m.tile.z <= t.info.max_zoom) else {
                continue;
            };
            let Some(blob) = t.tiles.get(m.tile).map_err(damage(d))? else {
                continue;
            };
            let next = HeightTile::decode(&blob).map_err(damage(d))?;
            match &mut heights {
                None => heights = Some(next.heights().to_vec()),
                // Neighbours have the same heights in the strip both cover.
                Some(h) => {
                    for (a, b) in h.iter_mut().zip(next.heights()) {
                        if a.is_nan() {
                            *a = *b;
                        }
                    }
                }
            }
        }
        debug_assert!(
            heights
                .as_ref()
                .is_none_or(|h| h.len() == SAMPLES * SAMPLES)
        );
        if let Some(h) = heights.as_mut().filter(|h| h.iter().any(|v| v.is_nan())) {
            // Beside the detailed heights of a country the coarser ones of the
            // others: a hole would be a cliff down to the sea.
            let own = owners.iter().flatten().map(|n| &self.members[*n]);
            for d in own.chain([&self.base]) {
                fill_from_above(h, m.tile, d)?;
            }
        }
        let Some(tile) = heights
            .and_then(HeightTile::new)
            .filter(HeightTile::has_data)
        else {
            return Ok(None);
        };
        tile.encode(STEP, 3).map(Some).map_err(damage(&self.base))
    }

    /// Makes the tiles that take long, until `stop` says that the world has
    /// changed.
    pub fn prepare(&self, cache: &TileCache, stop: impl Fn() -> bool + Sync) {
        let path = cache.dir.join(format!("{}.known", self.version));
        let recalled = self.recall(&path);
        let began = Instant::now();
        let side = |z: u8| 0..1u32 << z;
        let tiles: Vec<TileId> = (0..=EARLY_ZOOM)
            .flat_map(|z| side(z).flat_map(move |x| side(z).map(move |y| TileId { z, x, y })))
            .collect();
        let next = AtomicUsize::new(0);
        let work = || {
            while !stop()
                && let Some(t) = tiles.get(next.fetch_add(1, Ordering::Relaxed))
            {
                for kind in [Kind::Map, Kind::Terrain] {
                    // Damage is told to the one who asks for the tile.
                    if let Ok(Source::Made(m)) = self.source(*t, kind) {
                        let _ = cache.get(self, &m);
                    }
                }
            }
        };
        let cores = std::thread::available_parallelism().map_or(1, usize::from);
        std::thread::scope(|s| {
            for _ in 0..(cores / 2).clamp(1, 4) {
                s.spawn(work);
            }
        });
        if stop() {
            return;
        }
        let ms = began.elapsed().as_millis() as u64;
        tracing::info!(ms, recalled, "the first tiles of the world are ready");
        if !recalled && let Err(e) = self.remember(&path) {
            tracing::warn!(error = %e, "what tiles are made of cannot be kept");
        }
    }
}

fn has_heights(d: &Dataset, z: u8) -> bool {
    d.terrain.as_ref().is_some_and(|t| z <= t.info.max_zoom)
}

fn sea(mut base: Tile) -> Tile {
    base.layers.retain(|l| l.layer == Layer::Water);
    for l in &mut base.layers {
        l.features.retain(|f| f.class == Class::OCEAN);
    }
    base.layers.retain(|l| !l.features.is_empty());
    base
}

type Key = [u8; 32];

#[derive(Default)]
struct Memory {
    map: HashMap<Key, (Option<Bytes>, u64)>,
    bytes: usize,
    clock: u64,
}

/// Tiles that were put together. Keys tell what they are made of, so nothing
/// here can be out of date.
pub struct TileCache {
    memory: Mutex<Memory>,
    turns: Turns,
    dir: PathBuf,
}

/// What an entry costs besides its bytes.
const ENTRY: usize = 96;

impl TileCache {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            memory: Mutex::default(),
            turns: Turns::default(),
            dir,
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Memory> {
        self.memory.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `Some(None)`: known to be empty.
    pub fn known(&self, m: &Made) -> Option<Option<Bytes>> {
        let mut c = self.lock();
        c.clock += 1;
        let now = c.clock;
        let (b, used) = c.map.get_mut(m.key.as_bytes())?;
        *used = now;
        Some(b.clone())
    }

    /// Blocking.
    pub fn get(&self, w: &World, m: &Made) -> Result<Option<Bytes>> {
        if let Some(b) = self.known(m) {
            return Ok(b);
        }
        let _turn = self.turns.take(m.key.as_bytes()[0] as usize);
        if let Some(b) = self.known(m) {
            return Ok(b);
        }
        let kept = m.tile.z <= KEPT_ZOOM;
        let path = self.dir.join(format!("{}.tile", m.key.to_hex()));
        let found = kept.then(|| read(&path)).flatten();
        let bytes = match found {
            Some(b) => b,
            None => {
                let made = w.make(m)?.map(Bytes::from);
                if kept && let Err(e) = write(&path, made.as_deref()) {
                    tracing::warn!(error = %e, "a tile of the world cannot be kept");
                }
                made
            }
        };
        let mut c = self.lock();
        c.clock += 1;
        let now = c.clock;
        let size = |b: &Option<Bytes>| b.as_ref().map_or(0, Bytes::len) + ENTRY;
        c.bytes += size(&bytes);
        if let Some((old, _)) = c.map.insert(*m.key.as_bytes(), (bytes.clone(), now)) {
            c.bytes -= size(&old);
        }
        if c.bytes > MEMORY {
            // A quarter at once, so that this is rare.
            let mut ages: Vec<(u64, Key)> = c.map.iter().map(|(k, v)| (v.1, *k)).collect();
            ages.sort_unstable();
            for (_, k) in ages {
                if c.bytes <= MEMORY / 4 * 3 {
                    break;
                }
                if let Some((old, _)) = c.map.remove(&k) {
                    c.bytes -= size(&old);
                }
            }
        }
        Ok(bytes)
    }

    /// Removes the oldest files above the limit; blocking.
    pub fn tidy(&self) {
        let mut files: Vec<_> = std::fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let m = e.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), e.path()))
            })
            .collect();
        files.sort_unstable();
        let mut sum: u64 = files.iter().map(|f| f.1).sum();
        for (_, len, path) in files {
            if sum <= DISK {
                break;
            }
            if std::fs::remove_file(path).is_ok() {
                sum -= len;
            }
        }
    }
}

/// The sum stands before the content: a file may be half written.
fn read(path: &std::path::Path) -> Option<Option<Bytes>> {
    let raw = Bytes::from(std::fs::read(path).ok()?);
    let (sum, body) = raw.split_first_chunk::<32>()?;
    if blake3::hash(body) != *sum {
        return None;
    }
    Some((raw.len() > 32).then(|| raw.slice(32..)))
}

fn write(path: &std::path::Path, body: Option<&[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    let dir = path.parent().unwrap_or(path);
    std::fs::create_dir_all(dir)?;
    let body = body.unwrap_or_default();
    let mut f = tempfile::NamedTempFile::new_in(dir)?;
    f.write_all(blake3::hash(body).as_bytes())?;
    f.write_all(body)?;
    f.persist(path)?;
    Ok(())
}
