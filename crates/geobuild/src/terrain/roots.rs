//! Relief of the whole world from detailed cells, piece by piece: a piece is
//! everything under one tile of the zoom [`ROOT`], so the sources of the others
//! need not be here at the same time, and a run that was stopped goes on after
//! the last finished piece.
//!
//! The zooms down to [`COARSE`] stay those of the overview that is there: it
//! knows the whole Earth. What the cells do not know below them is taken from
//! it too, so no tile has a hole.

use super::{BATCH, Cell, HeightTile, SAMPLES, Sheet, Source, base_tile, encode_all, upper_tile};
use super::{Spool, TerrainOptions};
use crate::{Stats, ZoomStats};
use anyhow::{Context, Result, ensure};
use geocore::Coord;
use geocore::mercator::{TileId, project, unproject};
use geoformat::raster::{self, BLOBS, CELLS};
use geoformat::{Container, ContainerWriter, FileKind};
use geosource::geotiff::GeoTiff;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// 5.6 degrees wide.
pub const ROOT: u8 = 6;
/// The deepest zoom of the overview that is kept.
pub const COARSE: u8 = 7;
/// Samples a little outside of a tile count for its edge, degrees.
pub const MARGIN: f64 = 0.02;
const MAGIC: &[u8; 8] = b"JMROOT1\n";
/// [`MAGIC`] and what the piece was made of.
const HEAD: usize = 40;
const SUM: usize = 32;

/// A source file of a cell.
pub struct Input {
    pub cell: (i32, i32),
    pub path: PathBuf,
    /// Which copy of the picture in it is read, 1 for the picture itself.
    pub reduced: usize,
    /// It is from another collection and has to be brought to the grid of the
    /// others.
    pub foreign: bool,
}

/// What all pieces have in common.
pub struct Ground {
    /// Samples per degree of latitude.
    pub rows: usize,
    /// A sample is the mean of so many squared of the original.
    pub reduced: usize,
    pub max_zoom: u8,
    pub step_cm: u16,
    /// Level of zstd.
    pub level: i32,
    /// Every cell of the collection, also those that are not taken: the rest
    /// of the Earth is sea.
    pub land: Arc<HashSet<(i32, i32)>>,
    pub overview: Overview,
}

/// Coarse heights of the whole Earth.
pub struct Overview {
    file: Container,
    tiles: Mutex<HashMap<TileId, Option<Arc<HeightTile>>>>,
}

impl Overview {
    pub fn open(path: &Path) -> Result<Self> {
        let name = || path.display().to_string();
        let file = Container::open(path, FileKind::Raster).with_context(name)?;
        let meta: serde_json::Value =
            serde_json::from_slice(&file.section(geoformat::features::TAG_META)?)?;
        let max = meta["max_zoom"].as_u64();
        // Between the overview and the pieces no zoom may be missing.
        ensure!(
            max >= Some(COARSE.into()),
            "{}: needs the zooms to {COARSE}",
            name()
        );
        Ok(Self {
            file,
            tiles: Mutex::default(),
        })
    }

    fn tile(&self, id: TileId) -> Result<Option<Arc<HeightTile>>> {
        let mut known = self.tiles.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = known.get(&id) {
            return Ok(t.clone());
        }
        let blob = self.file.blobs(BLOBS)?.get(id.key())?;
        let tile = blob.map(HeightTile::decode).transpose()?.map(Arc::new);
        // A piece needs a few of them, the world 16 thousand.
        if known.len() >= 64 {
            known.clear();
        }
        known.insert(id, tile.clone());
        Ok(tile)
    }

    /// Puts its own heights where a tile has none.
    fn fill(&self, id: TileId, t: HeightTile) -> Result<HeightTile> {
        if t.heights().iter().all(|h| !h.is_nan()) {
            return Ok(t);
        }
        let mut heights = t.heights().to_vec();
        let world = CELLS as f64 * f64::from(1u32 << id.z);
        let place = |t: u32, i: usize| (f64::from(t) * CELLS as f64 + i as f64) / world;
        for (i, h) in heights.iter_mut().enumerate().filter(|(_, h)| h.is_nan()) {
            let (lon, lat) = unproject(place(id.x, i % SAMPLES), place(id.y, i / SAMPLES));
            let (tile, u, v) = raster::locate(Coord::from_degrees(lon, lat), COARSE);
            if let Some(coarse) = self.tile(tile)? {
                *h = coarse.sample(u, v).unwrap_or(f32::NAN);
            }
        }
        HeightTile::new(heights).context("a tile of another size")
    }
}

/// Pieces that touch any of these cells, row by row from the north: so the
/// fewest cells wait for the pieces below them.
pub fn roots(cells: impl IntoIterator<Item = (i32, i32)>) -> Vec<TileId> {
    let n = f64::from(1u32 << ROOT);
    let last = (1i64 << ROOT) - 1;
    let mut out = BTreeSet::new();
    for (w, s) in cells {
        let (x0, y0) = project(f64::from(w), f64::from(s + 1));
        let (x1, y1) = project(f64::from(w + 1), f64::from(s));
        // The map ends before the poles.
        if y0 >= 1.0 || y1 <= 0.0 {
            continue;
        }
        let span = |a: f64, b: f64| {
            let to = ((b * n - 1e-9).floor() as i64).clamp(0, last);
            ((a * n + 1e-9).floor() as i64).clamp(0, to)..=to
        };
        for y in span(y0, y1) {
            out.extend(span(x0, x1).map(|x| (y, x)));
        }
    }
    let id = |(y, x): (i64, i64)| TileId::new(ROOT, x as u32, y as u32);
    out.into_iter().filter_map(id).collect()
}

fn source(g: &Ground, inputs: &[Input]) -> Result<Source> {
    let mut sheets = Vec::new();
    let mut cells = HashMap::new();
    let mut widths = BTreeMap::new();
    let of = |foreign| inputs.iter().filter(move |i| i.foreign == foreign);
    // The others decide how wide a row is, if there are any.
    for i in of(false).chain(of(true)) {
        let name = i.path.display().to_string();
        let file = GeoTiff::open_reduced(&i.path, i.reduced).with_context(|| name.clone())?;
        let (west, south) = (f64::from(i.cell.0), f64::from(i.cell.1));
        // A quarter of a sample must not go unnoticed, as in `Source::open`.
        let inset = (i.reduced as f64 - 1.0) / (2.0 * i.reduced as f64);
        let (sx, sy) = file.step;
        let near = |a: f64, b: f64, step: f64| (a - b).abs() < step / 4.0;
        ensure!(
            near(file.origin.0 - inset * sx, west, sx)
                && near(file.origin.1 + inset * sy, south + 1.0, sy)
                && near(sx * file.width as f64, 1.0, sx)
                && near(sy * file.height as f64, 1.0, sy),
            "{name}: not the cell {west}, {south}"
        );
        ensure!(
            !i.foreign || i.reduced == 1,
            "{name}: only a whole picture can be fitted"
        );
        let own = file.width * g.rows / file.height;
        let width = *widths.entry(i.cell.1).or_insert(own);
        let fitted = i.foreign.then_some((width, g.rows));
        let sheet = Sheet { file, name, fitted };
        ensure!(
            sheet.size() == (width, g.rows),
            "{}: another resolution than expected",
            sheet.name
        );
        let cell = Cell {
            sheet: sheets.len(),
            at: (0, 0),
        };
        ensure!(cells.insert(i.cell, cell).is_none(), "two files of a cell");
        sheets.push(sheet);
    }
    for south in -90..90 {
        widths.entry(south).or_insert(g.rows);
    }
    Ok(Source {
        sheets,
        cells,
        widths,
        rows: g.rows,
        inset: (g.reduced as f64 - 1.0) / (2.0 * g.reduced as f64),
        land: Some(g.land.clone()),
        water: Vec::new(),
        cache: Mutex::default(),
    })
}

/// Name of the file of a finished piece.
pub fn name(root: TileId) -> String {
    format!("{}-{}-{}.root", root.z, root.x, root.y)
}

/// Makes the deepest tiles under `root` into `out`. `of` stands for what they
/// are made of, see [`made_of`].
pub fn make(
    g: &Ground,
    root: TileId,
    inputs: &[Input],
    of: [u8; 32],
    out: &Path,
) -> Result<ZoomStats> {
    ensure!(
        root.z == ROOT && (COARSE + 1..=raster::MAX_ZOOM).contains(&g.max_zoom),
        "the zoom {} cannot be made in pieces",
        g.max_zoom
    );
    let src = source(g, inputs)?;
    let under = |k: &u64| TileId::from_key(*k).is_some_and(|t| up(t, ROOT) == root);
    let keys: Vec<u64> = src.tiles(g.max_zoom).into_iter().filter(under).collect();
    let mut zoom = ZoomStats {
        zoom: g.max_zoom,
        ..ZoomStats::default()
    };
    let part = out.with_extension("part");
    let mut w = Summed(BufWriter::new(File::create(&part)?), blake3::Hasher::new());
    w.write_all(MAGIC)?;
    w.write_all(&of)?;
    for batch in keys.chunks(BATCH) {
        let make = |id| match base_tile(&src, id)? {
            Some(t) => g.overview.fill(id, t).map(Some),
            None => Ok(None),
        };
        for (tile, blob) in encode_all(batch, g.step_cm, g.level, make)? {
            w.write_all(&tile.key().to_le_bytes())?;
            w.write_all(&(blob.len() as u32).to_le_bytes())?;
            w.write_all(&blob)?;
            zoom.count(tile, &blob);
        }
    }
    let Summed(mut file, sum) = w;
    file.write_all(sum.finalize().as_bytes())?;
    file.into_inner().map_err(|e| e.into_error())?.sync_all()?;
    std::fs::rename(&part, out)?;
    Ok(zoom)
}

fn up(t: TileId, z: u8) -> TileId {
    let n = t.z - z;
    TileId {
        z,
        x: t.x >> n,
        y: t.y >> n,
    }
}

/// What a finished piece was made of; `None`: there is none.
pub fn made_of(file: &Path) -> Option<[u8; 32]> {
    let mut head = [0; HEAD];
    File::open(file).ok()?.read_exact(&mut head).ok()?;
    head.strip_prefix(MAGIC)?.try_into().ok()
}

/// Counts everything that is written into a sum.
struct Summed<F>(F, blake3::Hasher);

impl<F: Write> Write for Summed<F> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let n = self.0.write(buf)?;
        self.1.update(&buf[..n]);
        Ok(n)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// Calls `f` with the key, the place and the bytes of every tile of a finished
/// piece, then checks its sum.
fn each(file: &Path, mut f: impl FnMut(u64, u64, &[u8]) -> Result<()>) -> Result<()> {
    let damaged = || {
        let name = file.display();
        format!("{name} is damaged: delete it, and the next run makes it again")
    };
    let len = file.metadata().with_context(damaged)?.len();
    ensure!(len >= (HEAD + SUM) as u64, damaged());
    let mut r = BufReader::with_capacity(1 << 20, File::open(file)?);
    let mut sum = blake3::Hasher::new();
    let mut head = [0; HEAD];
    r.read_exact(&mut head)?;
    ensure!(head.starts_with(MAGIC), damaged());
    sum.update(&head);
    let (mut at, end) = (HEAD as u64, len - SUM as u64);
    let mut blob = Vec::new();
    while at < end {
        let mut h = [0; 12];
        r.read_exact(&mut h).with_context(damaged)?;
        sum.update(&h);
        let key = u64::from_le_bytes(std::array::from_fn(|i| h[i]));
        let n = u32::from_le_bytes(std::array::from_fn(|i| h[8 + i]));
        at += 12;
        ensure!(at + u64::from(n) <= end, damaged());
        blob.resize(n as usize, 0);
        r.read_exact(&mut blob).with_context(damaged)?;
        sum.update(&blob);
        f(key, at, &blob).with_context(damaged)?;
        at += u64::from(n);
    }
    let mut last = [0; SUM];
    r.read_exact(&mut last).with_context(damaged)?;
    ensure!(sum.finalize() == last, damaged());
    Ok(())
}

/// Puts finished pieces and the overview together into `out`. The zooms in
/// between are made here: their tiles look over the edges of the pieces.
pub fn join(
    g: &Ground,
    pieces: &[PathBuf],
    out: &Path,
    opts: &TerrainOptions,
    told: &(dyn Fn(&str, f32) + Sync),
) -> Result<Stats> {
    let start = std::time::Instant::now();
    let mut meta: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&opts.meta).context("meta is not a JSON object")?;
    meta.insert("max_zoom".into(), g.max_zoom.into());
    meta.insert("bbox".into(), vec![-180.0, -90.0, 180.0, 90.0].into());
    let mut spool = Spool::new(out.parent().context("output directory")?)?;
    let empty = |zoom| ZoomStats {
        zoom,
        ..ZoomStats::default()
    };
    let mut stats = Stats::default();
    let mut deep = empty(g.max_zoom);
    for (n, p) in pieces.iter().enumerate() {
        told("reading", 0.3 * n as f32 / pieces.len() as f32);
        let file = spool.add(p.clone());
        each(p, |key, at, blob| {
            let tile = TileId::from_key(key).filter(|t| t.z == g.max_zoom);
            deep.count(tile.context("a tile of another zoom")?, blob);
            let old = spool.index.insert(key, (file, at, blob.len()));
            ensure!(old.is_none(), "a tile is in two pieces");
            Ok(())
        })?;
    }
    let above = |k: &u64| Some(TileId::from_key(*k)?.parent()?.key());
    let mut todo: BTreeSet<u64> = spool.index.keys().filter_map(above).collect();
    stats.zooms.push(deep);
    // Every zoom is a quarter of the one below it.
    let (mut done, mut share) = (0.3, 0.375);
    for z in (COARSE + 1..g.max_zoom).rev() {
        let keys: Vec<u64> = todo.iter().copied().collect();
        let mut zoom = empty(z);
        let step = format!("zoom {z}");
        for (n, batch) in keys.chunks(BATCH).enumerate() {
            told(&step, done + share * (n * BATCH) as f32 / keys.len() as f32);
            let make = |id| match upper_tile(&spool, id)? {
                Some(t) => g.overview.fill(id, t).map(Some),
                None => Ok(None),
            };
            for (tile, blob) in encode_all(batch, g.step_cm, g.level, make)? {
                spool.push(tile.key(), &blob)?;
                zoom.count(tile, &blob);
            }
        }
        (done, share) = (done + share, share / 4.0);
        stats.zooms.push(zoom);
        todo = todo.iter().filter_map(above).collect();
    }

    let mut file = ContainerWriter::create(out, FileKind::Raster)?;
    let meta = serde_json::Value::Object(meta).to_string();
    file.section(geoformat::features::TAG_META, meta.as_bytes())?;
    let old = g.overview.file.blobs(BLOBS)?;
    let mut keys: BTreeSet<u64> = spool.index.keys().copied().collect();
    let mut coarse: BTreeMap<u8, ZoomStats> = BTreeMap::new();
    old.for_each(|key, blob| {
        if let Some(t) = TileId::from_key(key).filter(|t| t.z <= COARSE) {
            keys.insert(key);
            coarse
                .entry(t.z)
                .or_insert_with(|| empty(t.z))
                .count(t, blob);
        }
        Ok(())
    })?;
    stats.zooms.extend(coarse.into_values().rev());
    stats.zooms.reverse();
    let mut set = file.blobs(BLOBS)?;
    let all = keys.len() as f32;
    for (n, key) in keys.into_iter().enumerate() {
        if n % 1024 == 0 {
            told("writing", 0.8 + 0.2 * n as f32 / all);
        }
        match spool.get(key)? {
            Some(blob) => set.push(key, &blob)?,
            None => set.push(key, old.get(key)?.context("a tile is gone")?)?,
        }
    }
    set.finish()?;
    file.finish()?;
    stats.finish(out, start)?;
    Ok(stats)
}
