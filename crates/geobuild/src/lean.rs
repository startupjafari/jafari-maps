//! Tile files without the tiles that can be made again.
//!
//! Most of a tile file are its two or three highest zooms, and those are only
//! another form of `features.jgf`: the same objects, cut and rounded. A lean
//! file keeps the lower zooms, and for the others a recipe: which blocks of
//! the feature file go into a tile, and what else [`crate::tiles`] learnt from
//! the whole map. A tile is left out only if it comes back byte for byte, so
//! nothing is lost, whatever program made the old file.
//!
//! The layout is in `docs/GEOFORMAT.md`, "Лёгкие тайлы".

use crate::extsort::Writer;
use crate::tiles::{Cutter, Rings, assemble};
use crate::topology::{self, Junctions, Survey};
use crate::{Progress, Stats};
use anyhow::{Context, Result, bail, ensure};
use geocore::varint::{self, Cursor};
use geocore::{BBox, Coord, Feature, Geometry, Layer, TileId, WorldPoint};
use geoformat::features::{FeatureFile, TAG_META, decode_blob, encode_blob};
use geoformat::tile::{self, BUFFER, EXTENT, Tile};
use geoformat::{BlobReader, Container, ContainerWriter, FileKind, codec};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// JSON: see [`Head`]. A file with it is a lean one.
pub const HEAD: [u8; 4] = *b"LEAN";
/// Tiles that were left out, by [`PAGE_BITS`] of their keys.
const PAGES: [u8; 3] = *b"LTP";
/// Junctions among the points of a block, by its number.
const JUNCTIONS: [u8; 3] = *b"LJN";
/// Objects that are not in the feature file: joined borders, then those of
/// the overview of the world.
const EXTRA: [u8; 3] = *b"LEX";
const EXTRA_BOXES: [u8; 4] = *b"LEXB";

const SCHEMA: u32 = 1;
/// Neighbours along the curve share a page: 256 tiles.
const PAGE_BITS: u32 = 8;
/// Below this zoom a tile needs the lengths of whole rivers and what else is
/// not in the recipe; and the lower zooms take little space.
pub const LEAST_ZOOM: u8 = 12;
/// A smaller tile takes no more space than the recipe for it.
const SMALL: usize = 48;
/// Tiles made of more blocks stay in the file: a person would wait for the
/// centre of a large city. First at the zoom where a city is opened, whose
/// tiles are smaller, then at the deeper ones.
const MOST_BLOCKS: [usize; 2] = [16, 24];
/// Objects in a block of [`EXTRA`].
const EXTRA_BLOCK: usize = 128;
/// Shapes of areas with more points are kept simplified: the same forest is
/// in hundreds of tiles.
const LARGE: usize = 200;
/// Tiles worked on between two writes.
const BATCH: usize = 4096;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Head {
    schema: u32,
    /// Tiles of this zoom and above may be left out.
    pub from: u8,
    pub max_zoom: u8,
    /// Where tiles are made, 1e-7 degrees; empty: everywhere.
    region: [i32; 4],
    /// Blocks and bytes of the feature file that belongs to it.
    pub blocks: usize,
    pub features_bytes: u64,
    /// How many tiles were left out.
    pub left_out: u64,
}

// ------------------------------------------------------------------ cutting --

struct Piece {
    feature: Feature,
    /// West, north, east, south on the integer world.
    bounds: [u32; 4],
    /// Of the overview of the world.
    overview: bool,
    border: bool,
    /// Simplified shapes of a large area, for the zooms of the recipe.
    shapes: OnceLock<Vec<(u8, Rings)>>,
}

/// A block of features ready to be cut.
pub struct Ready {
    pieces: Vec<Piece>,
    survey: Survey,
    /// Bytes in memory, nearly.
    weight: usize,
}

fn points(g: &Geometry) -> usize {
    match g {
        Geometry::Points(p) => p.len(),
        Geometry::Lines(l) => l.iter().map(Vec::len).sum(),
        Geometry::Polygons(l) => (l.iter())
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
            .map(Vec::len)
            .sum(),
    }
}

/// Nothing of it is ever drawn at the zooms of a recipe, or it is among the
/// joined borders.
fn never_drawn(f: &Feature) -> bool {
    match f.geometry {
        Geometry::Points(_) => false,
        Geometry::Lines(_) => topology::is_open_border(f),
        Geometry::Polygons(_) => f.class.layer() == Some(Layer::Boundary),
    }
}

impl Ready {
    fn new(features: Vec<Feature>, junctions: Junctions, overview: bool) -> Self {
        let mut weight = 256;
        let pieces: Vec<Piece> = features
            .into_iter()
            .filter(|f| overview || !never_drawn(f))
            .map(|feature| {
                let attrs: usize = feature
                    .attrs
                    .iter()
                    .map(|(k, v)| k.len() + v.len() + 48)
                    .sum();
                // Large ones are held twice more, for two zooms.
                weight += 160 + attrs + points(&feature.geometry) * 12;
                let b = feature.geometry.bbox();
                let (lo, hi) = (WorldPoint::from_coord(b.min), WorldPoint::from_coord(b.max));
                Piece {
                    bounds: [lo.x, hi.y, hi.x, lo.y],
                    overview,
                    border: overview && feature.class.layer() == Some(Layer::Boundary),
                    feature,
                    shapes: OnceLock::new(),
                }
            })
            .collect();
        Self {
            pieces,
            survey: Survey::with_junctions(junctions),
            weight,
        }
    }

    pub fn weight(&self) -> usize {
        self.weight
    }

    /// Pieces of a tile; tells whether there were any.
    fn cut(&self, head: &Head, t: TileId, w: &mut Writer) -> bool {
        let before = w.len();
        let bbox = head.bbox();
        let (x, y, side) = t.origin();
        // The buffer, and a little for what rounding moves.
        let m = side * (BUFFER as u64 + 4) / EXTENT as u64;
        let last = u64::from(u32::MAX);
        let area = [
            x.saturating_sub(m) as u32,
            y.saturating_sub(m) as u32,
            (x + side + m).min(last) as u32,
            (y + side + m).min(last) as u32,
        ];
        let cutter = Cutter::new(&self.survey, &bbox, head.max_zoom, t.z..=t.z).only(t);
        for p in &self.pieces {
            let b = &p.bounds;
            if b[0] > area[2] || area[0] > b[2] || b[1] > area[3] || area[1] > b[3] {
                continue;
            }
            let f = &p.feature;
            match &f.geometry {
                Geometry::Lines(l) if p.border => cutter.border_lines(f, l, w),
                Geometry::Polygons(polys) if points(&f.geometry) > LARGE => {
                    cutter.area_label(f, polys, cutter.first(f), w);
                    let all = p.shapes.get_or_init(|| {
                        let zooms = head.from..=head.max_zoom;
                        let mut out = Vec::new();
                        Cutter::new(&self.survey, &bbox, head.max_zoom, zooms).shapes(
                            f,
                            polys,
                            |z, r| out.push((z, r)),
                        );
                        out
                    });
                    for (_, r) in all.iter().filter(|s| s.0 == t.z) {
                        cutter.areas(f, t.z, r, w);
                    }
                }
                _ => cutter.feature(f, p.overview, w),
            }
        }
        w.len() > before
    }
}

fn finish(t: TileId, w: Writer) -> Result<Vec<u8>> {
    let mut tile = assemble(t.z, w.into_records(), &Mutex::new(Stats::default()))?;
    if tile.is_open_sea() {
        tile = Tile::open_sea();
    }
    Ok(tile.to_blob()?)
}

impl Head {
    fn bbox(&self) -> BBox {
        let [w, s, e, n] = self.region;
        BBox {
            min: Coord::new(w, s),
            max: Coord::new(e, n),
        }
    }
}

// -------------------------------------------------------------------- cache --

/// Blocks ready to be cut, the least recently used ones go first. One for all
/// maps of a program; the key is the number of a [`Lean`] and of a block.
pub struct Blocks {
    capacity: usize,
    state: Mutex<BlocksState>,
}

/// `None` while it is being read; whoever needs it too waits for the lock.
type Slot = Arc<Mutex<Option<Arc<Ready>>>>;

#[derive(Default)]
struct BlocksState {
    /// The block, when it was used and what it takes.
    map: HashMap<(u64, u32), (Slot, u64, usize)>,
    clock: u64,
    weight: usize,
}

impl Blocks {
    pub fn new(bytes: usize) -> Self {
        Self {
            capacity: bytes,
            state: Mutex::default(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BlocksState> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `make` must not wait for other threads: they may wait for its block.
    fn get(&self, key: (u64, u32), make: impl FnOnce() -> Result<Ready>) -> Result<Arc<Ready>> {
        let slot = {
            let mut s = self.lock();
            s.clock += 1;
            let now = s.clock;
            let found = s.map.entry(key).or_default();
            found.1 = now;
            found.0.clone()
        };
        // The tiles of one screen are asked for together and share blocks.
        let mut place = slot.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = &*place {
            return Ok(b.clone());
        }
        let new = Arc::new(make()?);
        *place = Some(new.clone());
        drop(place);
        let mut state = self.lock();
        let s = &mut *state;
        // It may have been pushed out in the meantime.
        if let Some(found) = s.map.get_mut(&key).filter(|f| Arc::ptr_eq(&f.0, &slot)) {
            let before = std::mem::replace(&mut found.2, new.weight);
            s.weight = s.weight - before + new.weight;
        }
        while s.weight > self.capacity && s.map.len() > 1 {
            let full = s.map.iter().filter(|(_, v)| v.2 > 0);
            let Some(k) = full.min_by_key(|(_, v)| v.1).map(|(k, _)| *k) else {
                break;
            };
            if let Some(old) = s.map.remove(&k) {
                s.weight -= old.2;
            }
        }
        Ok(new)
    }
}

// ------------------------------------------------------------------ reading --

/// A tile that was left out.
#[derive(Clone, Debug, PartialEq)]
struct Entry {
    key: u64,
    crc: u32,
    /// Numbers of blocks: of the feature file, then of [`EXTRA`].
    blocks: Vec<u32>,
}

fn write_page(list: &[Entry]) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    varint::put(&mut raw, list.len() as u64);
    let (mut key, mut before): (u64, &[u32]) = (0, &[]);
    for e in list {
        varint::put(&mut raw, e.key - key);
        key = e.key;
        // Neighbours need nearly the same blocks: those that they share are
        // one bit each, the others follow.
        for chunk in before.chunks(8) {
            let bits = chunk.iter().enumerate();
            raw.push(bits.fold(0, |s, (i, b)| s | u8::from(e.blocks.contains(b)) << i));
        }
        let new: Vec<u32> = (e.blocks.iter().copied())
            .filter(|b| !before.contains(b))
            .collect();
        varint::put(&mut raw, new.len() as u64);
        let mut last = 0;
        for b in &new {
            varint::put(&mut raw, u64::from(b - last));
            last = *b;
        }
        before = &e.blocks;
    }
    let mut out = codec::compress(&raw, 19)?;
    // Sums do not compress.
    let sums: Vec<u8> = list.iter().flat_map(|e| e.crc.to_le_bytes()).collect();
    let mut page = Vec::with_capacity(out.len() + sums.len() + 4);
    varint::put(&mut page, sums.len() as u64);
    page.extend(sums);
    page.append(&mut out);
    Ok(page)
}

fn read_page(page: &[u8]) -> Result<Vec<Entry>> {
    let mut c = Cursor::new(page);
    let mut sums = Cursor::new(c.bytes()?);
    let raw = codec::decompress(c.take(c.remaining())?)?;
    let mut c = Cursor::new(&raw);
    let n = c.count()?;
    ensure!(n * 4 == sums.remaining(), "a page of tiles is damaged");
    let mut out: Vec<Entry> = Vec::with_capacity(n);
    let mut key = 0u64;
    for _ in 0..n {
        key = key.wrapping_add(c.varint()?);
        let before: &[u32] = out.last().map_or(&[], |e| &e.blocks);
        let mut blocks = Vec::new();
        for chunk in before.chunks(8) {
            let bits = c.u8()?;
            blocks.extend(
                (chunk.iter().enumerate())
                    .filter(|(i, _)| bits >> i & 1 == 1)
                    .map(|b| b.1),
            );
        }
        let mut last = 0u32;
        for _ in 0..c.count()? {
            last = u32::try_from(c.varint()?)
                .ok()
                .and_then(|d| last.checked_add(d))
                .context("a page of tiles is damaged")?;
            blocks.push(last);
        }
        blocks.sort_unstable();
        out.push(Entry {
            key,
            crc: sums.u32()?,
            blocks,
        });
    }
    Ok(out)
}

/// The recipe of a lean file, with the feature file it is about.
pub struct Lean {
    head: Head,
    features: FeatureFile,
    /// Tells the blocks of different maps apart in [`Blocks`].
    id: u64,
    /// Pages of [`PAGES`] that were read last.
    pages: Mutex<Vec<(u64, Arc<Vec<Entry>>)>>,
}

const PAGES_KEPT: usize = 64;

impl Lean {
    /// `None` when the tile file is a whole one. An error if the feature file
    /// is another one than that which it was made of.
    pub fn open(tiles: &Container, features: &Path) -> Result<Option<Self>> {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        if !tiles.has(HEAD) {
            return Ok(None);
        }
        let head: Head = serde_json::from_slice(&tiles.section(HEAD)?)?;
        ensure!(
            head.schema == SCHEMA,
            "the tiles were made by a newer program"
        );
        ensure!(
            (LEAST_ZOOM..=head.max_zoom).contains(&head.from) && head.max_zoom <= 16,
            "the recipe of the tiles is damaged"
        );
        let bytes = std::fs::metadata(features).map(|m| m.len());
        let bytes = bytes.with_context(|| format!("the tiles need {}", features.display()))?;
        let features = FeatureFile::open(features)?;
        ensure!(
            bytes == head.features_bytes && features.block_count()? == head.blocks,
            "the tiles were made of another features.jgf"
        );
        Ok(Some(Self {
            head,
            features,
            id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            pages: Mutex::default(),
        }))
    }

    pub fn head(&self) -> &Head {
        &self.head
    }

    /// Whether a tile of this zoom may have been left out.
    pub fn may_make(&self, t: TileId) -> bool {
        (self.head.from..=self.head.max_zoom).contains(&t.z)
    }

    fn entry(&self, tiles: &Container, t: TileId) -> Result<Option<Entry>> {
        if !self.may_make(t) {
            return Ok(None);
        }
        let key = t.key();
        let number = key >> PAGE_BITS;
        let lock = || self.pages.lock().unwrap_or_else(|e| e.into_inner());
        let known = lock().iter().find(|p| p.0 == number).map(|p| p.1.clone());
        let page = match known {
            Some(p) => p,
            None => {
                let p = match tiles.blobs(PAGES)?.get(number)? {
                    Some(b) => Arc::new(read_page(b)?),
                    None => Arc::default(),
                };
                let mut pages = lock();
                if pages.len() >= PAGES_KEPT {
                    pages.remove(0);
                }
                pages.push((number, p.clone()));
                p
            }
        };
        let at = page.binary_search_by_key(&key, |e| e.key);
        Ok(at.ok().map(|i| page[i].clone()))
    }

    /// Makes a tile that was left out. `None`: it was not, there is nothing.
    /// How many blocks a tile that was left out is made of.
    pub fn needs(&self, tiles: &Container, t: TileId) -> Result<Option<usize>> {
        Ok(self.entry(tiles, t)?.map(|e| e.blocks.len()))
    }

    pub fn tile(&self, tiles: &Container, cache: &Blocks, t: TileId) -> Result<Option<Vec<u8>>> {
        let Some(e) = self.entry(tiles, t)? else {
            return Ok(None);
        };
        let read = |n: &u32| cache.get((self.id, *n), || self.read(tiles, *n));
        // Reading a block takes milliseconds, and a town needs a dozen.
        let blocks: Vec<_> = if e.blocks.len() > 2 {
            e.blocks.par_iter().map(read).collect::<Result<_>>()?
        } else {
            e.blocks.iter().map(read).collect::<Result<_>>()?
        };
        let mut w = Writer::default();
        for b in &blocks {
            b.cut(&self.head, t, &mut w);
        }
        let blob = finish(t, w)?;
        ensure!(
            crc32fast::hash(&blob) == e.crc,
            "tile {}/{}/{} came out another one",
            t.z,
            t.x,
            t.y
        );
        Ok(Some(blob))
    }

    fn read(&self, tiles: &Container, n: u32) -> Result<Ready> {
        let n = n as usize;
        if let Some(extra) = n.checked_sub(self.head.blocks) {
            let blob = tiles.blobs(EXTRA)?.get(extra as u64)?;
            let list = decode_blob(blob.context("no such block of the recipe")?)?;
            return Ok(Ready::new(list, Junctions::default(), true));
        }
        let list = self.features.block(n)?;
        let junctions = match tiles.blobs(JUNCTIONS)?.get(n as u64)? {
            Some(b) => read_junctions(b, &list)?,
            None => Junctions::default(),
        };
        Ok(Ready::new(list, junctions, false))
    }
}

/// Points whose place in the order matters to simplification.
fn border_points(list: &[Feature]) -> impl Iterator<Item = Coord> {
    list.iter()
        .filter(|f| matches!(f.class.layer(), Some(Layer::Land | Layer::Water)))
        .filter_map(|f| match &f.geometry {
            Geometry::Polygons(p) => Some(p),
            _ => None,
        })
        .flatten()
        .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
        .flatten()
        .copied()
}

/// Gaps between the junctions among [`border_points`], each point once.
fn write_junctions(all: &Junctions, list: &[Feature]) -> Result<Vec<u8>> {
    let mut seen = std::collections::HashSet::new();
    let (mut raw, mut gap) = (Vec::new(), 0u64);
    for c in border_points(list).filter(|c| seen.insert(*c)) {
        if all.contains(c) {
            varint::put(&mut raw, gap);
            gap = 0;
        } else {
            gap += 1;
        }
    }
    if raw.is_empty() {
        return Ok(raw);
    }
    Ok(codec::compress(&raw, 19)?)
}

fn read_junctions(blob: &[u8], list: &[Feature]) -> Result<Junctions> {
    let raw = codec::decompress(blob)?;
    let mut c = Cursor::new(&raw);
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    let mut points = border_points(list).filter(|c| seen.insert(*c));
    while !c.is_empty() {
        let gap = usize::try_from(c.varint()?).unwrap_or(usize::MAX);
        out.push(points.nth(gap).context("a junction beyond the block")?);
    }
    Ok(Junctions::of(out))
}

// ------------------------------------------------------------------ packing --

/// What [`pack`] did.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Packed {
    pub tiles: u64,
    pub left_out: u64,
    /// Made anew they are not the same: they stay as they were.
    pub other: u64,
    /// Would take long to make: they stay too.
    pub slow: u64,
    pub bytes_before: u64,
    pub bytes: u64,
}

/// Writes `tiles` without the tiles of the zooms from `from` that come out of
/// `features` the same. `world`: the overview the tiles were made with, if any.
pub fn pack(
    features: &Path,
    tiles: &Path,
    world: Option<&Path>,
    out: &Path,
    from: u8,
    cache: usize,
    progress: Progress,
) -> Result<Packed> {
    let old = Container::open(tiles, FileKind::Tiles)
        .with_context(|| format!("reading {}", tiles.display()))?;
    ensure!(!old.has(HEAD), "{} is a lean file already", tiles.display());
    let blobs = old.blobs(tile::BLOBS)?;
    let file =
        FeatureFile::open(features).with_context(|| format!("reading {}", features.display()))?;
    let mut max_zoom = 0;
    blobs.sizes(|k, _| max_zoom = max_zoom.max(TileId::from_key(k).map_or(0, |t| t.z)))?;
    if from < LEAST_ZOOM || from > max_zoom {
        bail!("tiles can be left out from zoom {LEAST_ZOOM} to {max_zoom}");
    }
    let dir = out.parent().filter(|p| !p.as_os_str().is_empty());
    let dir = dir.unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    progress("survey", 0.0);
    let survey = topology::survey(&file, dir)?;
    let b = &survey.bbox;
    let mut head = Head {
        schema: SCHEMA,
        from,
        max_zoom,
        region: [b.min.lon, b.min.lat, b.max.lon, b.max.lat],
        blocks: file.block_count()?,
        features_bytes: std::fs::metadata(features)?.len(),
        left_out: 0,
    };

    let mut target = ContainerWriter::create(out, FileKind::Tiles)?;
    target.needs_version(3);
    if old.has(TAG_META) {
        target.section(TAG_META, &old.section(TAG_META)?)?;
    }

    progress("recipe", 0.1);
    let (mut boxes, mut extra) = (Vec::new(), Vec::new());
    for list in extras(&survey, world, &head)? {
        for list in list.chunks(EXTRA_BLOCK) {
            let mut b = BBox::EMPTY;
            list.iter().for_each(|f| b.union(&f.geometry.bbox()));
            boxes.push(b);
            extra.push(encode_blob(list)?);
        }
    }
    {
        let mut w = target.blobs(EXTRA)?;
        for (i, b) in extra.iter().enumerate() {
            w.push(i as u64, b)?;
        }
        w.finish()?;
    }
    let raw: Vec<[i32; 4]> = boxes
        .iter()
        .map(|b| [b.min.lon, b.min.lat, b.max.lon, b.max.lat])
        .collect();
    target.array(EXTRA_BOXES, &raw)?;
    {
        let mut w = target.blobs(JUNCTIONS)?;
        let numbers: Vec<usize> = (0..head.blocks).collect();
        for part in numbers.chunks(256) {
            let ready: Vec<Vec<u8>> = part
                .par_iter()
                .map(|n| write_junctions(&survey.junctions, &file.block(*n)?))
                .collect::<Result<_>>()?;
            for (n, b) in part.iter().zip(&ready).filter(|(_, b)| !b.is_empty()) {
                w.push(*n as u64, b)?;
            }
        }
        w.finish()?;
    }

    let mut all = file.boxes()?;
    all.extend(boxes);
    let index = BlockIndex::new(&all);
    let maker = Maker {
        head: &head,
        file: &file,
        extra: &extra,
        junctions: &survey.junctions,
        cache: Blocks::new(cache),
        index,
    };
    let mut keys = Vec::with_capacity(blobs.len() as usize);
    blobs.sizes(|k, n| keys.push((k, n)))?;
    let mut done = Packed {
        tiles: keys.len() as u64,
        bytes_before: std::fs::metadata(tiles)?.len(),
        ..Default::default()
    };
    let mut entries = Vec::new();
    {
        let mut w = target.blobs(tile::BLOBS)?;
        for (i, part) in keys.chunks(BATCH).enumerate() {
            progress("tiles", 0.2 + 0.8 * (i * BATCH) as f32 / keys.len() as f32);
            let made: Vec<Option<Entry>> = part
                .par_iter()
                .map(|(k, n)| maker.entry(&blobs, *k, *n))
                .collect::<Result<_>>()?;
            for ((k, n), e) in part.iter().zip(made) {
                let z = TileId::from_key(*k).map_or(0, |t| t.z);
                match e {
                    Some(e) if e.blocks.len() <= MOST_BLOCKS[usize::from(z > from)] => {
                        entries.push(e);
                    }
                    Some(_) => {
                        done.slow += 1;
                        w.push(*k, blobs.get(*k)?.context("a tile is gone")?)?;
                    }
                    None => {
                        done.other += u64::from(z >= from && *n >= SMALL);
                        w.push(*k, blobs.get(*k)?.context("a tile is gone")?)?;
                    }
                }
            }
        }
        w.finish()?;
    }
    {
        let mut w = target.blobs(PAGES)?;
        for page in entries.chunk_by(|a, b| a.key >> PAGE_BITS == b.key >> PAGE_BITS) {
            w.push(page[0].key >> PAGE_BITS, &write_page(page)?)?;
        }
        w.finish()?;
    }
    head.left_out = entries.len() as u64;
    done.left_out = head.left_out;
    target.section(HEAD, &serde_json::to_vec(&head)?)?;
    target.finish()?;
    done.bytes = std::fs::metadata(out)?.len();
    progress("done", 1.0);
    Ok(done)
}

/// Joined borders, and what the overview draws at the zooms of the recipe.
fn extras(survey: &Survey, world: Option<&Path>, head: &Head) -> Result<[Vec<Feature>; 2]> {
    let mut borders: Vec<Feature> = (survey.borders.iter())
        .map(|b| {
            let (f, line) = Cutter::border_feature(b);
            Feature {
                geometry: Geometry::Lines(line.to_vec()),
                ..f
            }
        })
        .collect();
    let place = |f: &Feature| {
        let p = WorldPoint::from_coord(f.geometry.bbox().center());
        geocore::hilbert::encode(32, p.x, p.y)
    };
    borders.sort_by_cached_key(place);
    let mut shown = Vec::new();
    if let Some(path) = world {
        let cutter = Cutter::new(
            survey,
            &survey.bbox,
            head.max_zoom,
            head.from..=head.max_zoom,
        );
        let world = FeatureFile::open(path)?;
        let near = grown(&survey.bbox);
        for i in 0..world.block_count()? {
            let list = world.block(i)?.into_iter();
            let list = list.filter(|f| matches!(f.geometry, Geometry::Polygons(_)));
            let list = list.filter_map(|f| cutter.uncovered(f));
            shown.extend(list.filter(|f| near.is_empty() || f.geometry.bbox().intersects(&near)));
        }
        shown.sort_by_cached_key(place);
    }
    Ok([borders, shown])
}

/// Tiles reach a little beyond the box of the data.
fn grown(b: &BBox) -> BBox {
    if b.is_empty() {
        return *b;
    }
    let m = 6_000_000;
    BBox {
        min: Coord::new(b.min.lon.saturating_sub(m), b.min.lat.saturating_sub(m)),
        max: Coord::new(b.max.lon.saturating_add(m), b.max.lat.saturating_add(m)),
    }
}

/// Finds blocks by place without a look at all of their boxes.
struct BlockIndex {
    boxes: Vec<[u32; 4]>,
    cells: HashMap<(u32, u32), Vec<u32>>,
    /// Blocks over too many cells.
    wide: Vec<u32>,
}

/// Side of a cell: a tile of zoom 9.
const CELL_SHIFT: u32 = 32 - 9;

impl BlockIndex {
    fn new(boxes: &[BBox]) -> Self {
        let mut out = Self {
            boxes: Vec::with_capacity(boxes.len()),
            cells: HashMap::new(),
            wide: Vec::new(),
        };
        for (i, b) in (0u32..).zip(boxes) {
            let (lo, hi) = (WorldPoint::from_coord(b.min), WorldPoint::from_coord(b.max));
            let b = [lo.x, hi.y, hi.x, lo.y];
            out.boxes.push(b);
            let [w, n, e, s] = b.map(|v| v >> CELL_SHIFT);
            if u64::from(e.abs_diff(w)) * u64::from(s.abs_diff(n)) > 256 {
                out.wide.push(i);
                continue;
            }
            for y in n..=s {
                for x in w..=e {
                    out.cells.entry((x, y)).or_default().push(i);
                }
            }
        }
        out
    }

    fn near(&self, t: TileId) -> BTreeSet<u32> {
        let (x, y, side) = t.origin();
        let m = side * (BUFFER as u64 + 4) / EXTENT as u64;
        let last = u64::from(u32::MAX);
        let a = [
            x.saturating_sub(m) as u32,
            y.saturating_sub(m) as u32,
            (x + side + m).min(last) as u32,
            (y + side + m).min(last) as u32,
        ];
        let c = a.map(|v| v >> CELL_SHIFT);
        let cells = (c[1]..=c[3]).flat_map(|y| (c[0]..=c[2]).map(move |x| (x, y)));
        let here = cells.filter_map(|c| self.cells.get(&c)).flatten();
        here.chain(&self.wide)
            .copied()
            .filter(|i| {
                let b = &self.boxes[*i as usize];
                b[0] <= a[2] && a[0] <= b[2] && b[1] <= a[3] && a[1] <= b[3]
            })
            .collect()
    }
}

struct Maker<'a> {
    head: &'a Head,
    file: &'a FeatureFile,
    extra: &'a [Vec<u8>],
    junctions: &'a Junctions,
    cache: Blocks,
    index: BlockIndex,
}

impl Maker<'_> {
    fn read(&self, n: u32) -> Result<Ready> {
        let n = n as usize;
        if let Some(extra) = n.checked_sub(self.head.blocks) {
            return Ok(Ready::new(
                decode_blob(&self.extra[extra])?,
                Junctions::default(),
                true,
            ));
        }
        let list = self.file.block(n)?;
        let own = border_points(&list).filter(|c| self.junctions.contains(*c));
        let own = Junctions::of(own.collect());
        Ok(Ready::new(list, own, false))
    }

    /// How to make the tile, or `None` if it has to stay.
    fn entry(&self, old: &BlobReader, key: u64, size: usize) -> Result<Option<Entry>> {
        let t = TileId::from_key(key).context("tile key")?;
        if t.z < self.head.from || size < SMALL {
            return Ok(None);
        }
        let mut w = Writer::default();
        let mut blocks = Vec::new();
        for n in self.index.near(t) {
            let block = self.cache.get((0, n), || self.read(n))?;
            if block.cut(self.head, t, &mut w) {
                blocks.push(n);
            }
        }
        let blob = finish(t, w)?;
        let same = old.get(key)?.is_some_and(|b| b == blob);
        Ok(same.then(|| Entry {
            key,
            crc: crc32fast::hash(&blob),
            blocks,
        }))
    }
}
