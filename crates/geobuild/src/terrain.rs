//! Heights: from GeoTIFF cells of one degree to tiles of the map projection.
//!
//! Every sample is a function of its place in the grid of its zoom alone, so
//! tiles that share an edge get the same heights there whatever is computed
//! first. Averaging follows the scale: a sample is the mean of the source
//! around it, weighted by distance, not the nearest value.

use crate::{Progress, Stats, ZoomStats};
use anyhow::{Context, Result, ensure};
use geocore::Coord;
use geocore::mercator::{TileId, project, unproject};
use geoformat::raster::{BLOBS, CELLS, HeightTile, MAX_ZOOM, SAMPLES};
use geoformat::{ContainerWriter, FileKind};
use geosource::geotiff::GeoTiff;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

#[derive(Clone, Debug)]
pub struct TerrainOptions {
    /// Deepest zoom, 0..=13. Samples of zoom 11 are 76 m apart at the equator,
    /// 38 m at 60 degrees.
    pub max_zoom: u8,
    /// Heights are rounded to this many centimetres.
    pub step_cm: u16,
    /// Level of zstd.
    pub level: i32,
    /// JSON object; `max_zoom` and `bbox` are added to it.
    pub meta: String,
}

impl Default for TerrainOptions {
    fn default() -> Self {
        Self {
            max_zoom: 11,
            step_cm: 30,
            level: 15,
            meta: "{}".into(),
        }
    }
}

/// Decoded blocks of the source kept at a time; one takes 4 MiB.
const CACHE: usize = 160;
/// Tiles computed between two writes.
const BATCH: usize = 64;

/// One source file: a square degree without its east and south edge, which
/// are the first column and row of the neighbours.
struct Cell {
    file: GeoTiff,
    name: String,
}

type Block = Arc<OnceLock<std::result::Result<Vec<f32>, String>>>;
/// West, south, column and row of a block.
type BlockKey = (i32, i32, usize, usize);

#[derive(Default)]
struct Cache {
    blocks: HashMap<BlockKey, Block>,
    /// Oldest first; a block used again moves to the end.
    order: VecDeque<BlockKey>,
}

struct Source {
    /// By west and south edge.
    cells: HashMap<(i32, i32), Cell>,
    /// Samples per degree of longitude, by the south edge.
    widths: BTreeMap<i32, usize>,
    /// Samples per degree of latitude, the same everywhere.
    rows: usize,
    cache: Mutex<Cache>,
}

impl Source {
    fn open(dir: &Path) -> Result<Self> {
        let mut names = Vec::new();
        for e in std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))? {
            let path = e?.path();
            if path.extension().is_some_and(|e| e == "tif") {
                names.push(path);
            }
        }
        names.sort();
        let (mut cells, mut widths, mut rows) = (HashMap::new(), BTreeMap::new(), None);
        for path in names {
            let name = path.display().to_string();
            let file = GeoTiff::open(&path).with_context(|| name.clone())?;
            let (w, n) = file.origin;
            let (west, south) = (w.round(), n.round() - 1.0);
            // A quarter of a sample is the difference between two ways of
            // counting pixels; anything like it must not go unnoticed.
            let near = |a: f64, b: f64, step: f64| (a - b).abs() < step / 4.0;
            ensure!(
                near(w, west, file.step.0)
                    && near(n, south + 1.0, file.step.1)
                    && near(file.step.0 * file.width as f64, 1.0, file.step.0)
                    && near(file.step.1 * file.height as f64, 1.0, file.step.1)
                    && (-180.0..180.0).contains(&west)
                    && (-90.0..90.0).contains(&south),
                "{name}: not a cell of one degree"
            );
            let (west, south) = (west as i32, south as i32);
            ensure!(
                *widths.entry(south).or_insert(file.width) == file.width
                    && *rows.get_or_insert(file.height) == file.height,
                "{name}: another resolution than its neighbours have"
            );
            ensure!(
                cells.insert((west, south), Cell { file, name }).is_none(),
                "two files for the cell {west}, {south}"
            );
        }
        Ok(Self {
            cells,
            widths,
            rows: rows.with_context(|| format!("no .tif files in {}", dir.display()))?,
            cache: Mutex::default(),
        })
    }

    fn block(&self, cell: &Cell, key: BlockKey) -> Result<Block> {
        let slot = {
            let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(at) = c.order.iter().position(|k| *k == key) {
                c.order.remove(at);
            }
            c.order.push_back(key);
            if c.order.len() > CACHE
                && let Some(old) = c.order.pop_front()
            {
                c.blocks.remove(&old);
            }
            c.blocks.entry(key).or_default().clone()
        };
        // Decoded outside of the lock, once however many threads ask.
        let read = || {
            cell.file
                .read_block(key.2, key.3)
                .map_err(|e| e.to_string())
        };
        if let Err(e) = slot.get_or_init(read) {
            anyhow::bail!("{}: {e}", cell.name);
        }
        Ok(slot)
    }

    /// Heights of a row, counted from the north pole, from column `from`,
    /// counted from the antimeridian, on.
    fn row(&self, row: i64, from: i64, out: &mut [f32]) -> Result<()> {
        out.fill(f32::NAN);
        let rows = self.rows as i64;
        let south = 89 - row.div_euclid(rows) as i32;
        let Some(&width) = self.widths.get(&south) else {
            return Ok(());
        };
        let line = row.rem_euclid(rows) as usize;
        let mut done = 0;
        while done < out.len() {
            let col = from + done as i64;
            let west = (col.div_euclid(width as i64)).rem_euclid(360) as i32 - 180;
            let c = col.rem_euclid(width as i64) as usize;
            let mut n = (width - c).min(out.len() - done);
            if let Some(cell) = self.cells.get(&(west, south)) {
                let (w, h) = cell.file.block;
                n = n.min(w - c % w);
                let slot = self.block(cell, (west, south, c / w, line / h))?;
                if let Some(Ok(d)) = slot.get() {
                    let at = line % h * w + c % w;
                    out[done..done + n].copy_from_slice(&d[at..at + n]);
                }
            }
            done += n;
        }
        Ok(())
    }

    /// West, south, east, north.
    fn bbox(&self) -> [f64; 4] {
        let mut b = [180, 90, -180, -90];
        for (w, s) in self.cells.keys() {
            b = [b[0].min(*w), b[1].min(*s), b[2].max(w + 1), b[3].max(s + 1)];
        }
        b.map(f64::from)
    }

    /// Tiles of zoom `z` that may have data.
    fn tiles(&self, z: u8) -> BTreeSet<u64> {
        let n = f64::from(1u32 << z);
        // Averages reach a little over the edge of the data.
        let edge = 1.0 / (CELLS as f64);
        let mut out = BTreeSet::new();
        for (w, s) in self.cells.keys() {
            let (x0, y0) = project(f64::from(*w), f64::from(s + 1));
            let (x1, y1) = project(f64::from(w + 1), f64::from(*s));
            let (xs, ys) = (
                (x0 * n - edge).floor() as i64..=(x1 * n + edge).floor() as i64,
                (y0 * n - edge).floor() as i64..=(y1 * n + edge).floor() as i64,
            );
            for x in xs {
                for y in ys.clone() {
                    let x = x.rem_euclid(1 << z);
                    if let Some(t) = TileId::new(z, x as u32, y.clamp(0, (1 << z) - 1) as u32) {
                        out.insert(t.key());
                    }
                }
            }
        }
        out
    }
}

/// Weights of the source samples around `at`: a triangle as wide as the
/// distance between the wanted samples, but never narrower than the source.
fn triangle(at: f64, radius: f64) -> (i64, Vec<f64>) {
    let first = (at - radius).floor() as i64 + 1;
    let last = (at + radius).ceil() as i64 - 1;
    let weight = |i: i64| 1.0 - (i as f64 - at).abs() / radius;
    (first, (first..=last).map(weight).collect())
}

/// Sum of the known heights and of their weights.
type Part = (f64, f64);

/// Samples straight from the source. `None`: no data in this tile.
fn base_tile(src: &Source, tile: TileId) -> Result<Option<HeightTile>> {
    let world = (CELLS as f64) * f64::from(1u32 << tile.z);
    let place = |t: u32, i: usize| (u64::from(t) * CELLS as u64 + i as u64) as f64 / world;
    // By samples per degree: they change with the latitude.
    let mut across: HashMap<usize, Vec<(i64, Vec<f64>)>> = HashMap::new();
    let mut lines: BTreeMap<i64, Vec<Part>> = BTreeMap::new();
    let mut heights = Vec::with_capacity(SAMPLES * SAMPLES);
    let mut buffer = Vec::new();
    for j in 0..SAMPLES {
        let lat = unproject(0.5, place(tile.y, j)).1;
        let apart = 360.0 / world * lat.to_radians().cos();
        let rows = src.rows as f64;
        let (first, down) = triangle((90.0 - lat) * rows, (apart * rows).max(1.0));
        lines.retain(|r, _| *r >= first);
        for r in first..first + down.len() as i64 {
            if lines.contains_key(&r) {
                continue;
            }
            let south = 89 - r.div_euclid(src.rows as i64) as i32;
            let Some(&width) = src.widths.get(&south) else {
                lines.insert(r, vec![(0.0, 0.0); SAMPLES]);
                continue;
            };
            let columns = across.entry(width).or_insert_with(|| {
                let radius = (360.0 / world * width as f64).max(1.0);
                let at = |i| place(tile.x, i) * 360.0 * width as f64;
                (0..SAMPLES).map(|i| triangle(at(i), radius)).collect()
            });
            let start = columns[0].0;
            let last = &columns[SAMPLES - 1];
            buffer.resize((last.0 + last.1.len() as i64 - start) as usize, 0.0);
            src.row(r, start, &mut buffer)?;
            let sums = columns.iter().map(|(from, weights)| {
                let at = (from - start) as usize;
                average(buffer[at..].iter().zip(weights).map(|(h, w)| (*h, *w)))
            });
            lines.insert(r, sums.collect());
        }
        let parts: Vec<&Vec<Part>> = (first..first + down.len() as i64)
            .filter_map(|r| lines.get(&r))
            .collect();
        for i in 0..SAMPLES {
            let (mut sum, mut known, mut all) = (0.0, 0.0, 0.0);
            for (part, w) in parts.iter().zip(&down) {
                sum += part[i].0 * w;
                known += part[i].1 * w;
                all += w;
            }
            heights.push(settle(sum, known, all));
        }
    }
    Ok(HeightTile::new(heights).filter(HeightTile::has_data))
}

/// Mean height times the known share of the weights, and that share.
fn average(samples: impl Iterator<Item = (f32, f64)>) -> Part {
    let (mut sum, mut known, mut all) = (0.0, 0.0, 0.0);
    for (h, w) in samples {
        all += w;
        if !h.is_nan() {
            sum += f64::from(h) * w;
            known += w;
        }
    }
    (sum / all, known / all)
}

/// A sample is known when at least half of what it is made of is.
fn settle(sum: f64, known: f64, all: f64) -> f32 {
    if known >= all * 0.499_999 && known > 0.0 {
        (sum / known) as f32
    } else {
        f32::NAN
    }
}

/// Encoded tiles in a temporary file, in any order.
struct Spool {
    file: Mutex<File>,
    index: HashMap<u64, (u64, usize)>,
    end: u64,
}

impl Spool {
    fn new(dir: &Path) -> Result<Self> {
        Ok(Self {
            file: Mutex::new(tempfile::tempfile_in(dir)?),
            index: HashMap::new(),
            end: 0,
        })
    }

    fn push(&mut self, key: u64, blob: &[u8]) -> Result<()> {
        let f = self.file.get_mut().unwrap_or_else(PoisonError::into_inner);
        f.seek(SeekFrom::Start(self.end))?;
        f.write_all(blob)?;
        self.index.insert(key, (self.end, blob.len()));
        self.end += blob.len() as u64;
        Ok(())
    }

    fn get(&self, key: u64) -> Result<Option<Vec<u8>>> {
        let Some(&(at, len)) = self.index.get(&key) else {
            return Ok(None);
        };
        let mut blob = vec![0; len];
        let mut f = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut blob)?;
        Ok(Some(blob))
    }
}

/// Samples from the next zoom: each is the mean of nine, weighted 1-2-1 both
/// ways. It takes in the neighbours of the four children, for the edges.
fn upper_tile(spool: &Spool, tile: TileId) -> Result<Option<HeightTile>> {
    const SIDE: usize = 2 * CELLS + 3;
    let n = 1i64 << (tile.z + 1);
    let mut grid = vec![f32::NAN; SIDE * SIDE];
    let (x0, y0) = (i64::from(tile.x) * 2, i64::from(tile.y) * 2);
    for dy in -1..=2i64 {
        for dx in -1..=2i64 {
            let (x, y) = ((x0 + dx).rem_euclid(n), y0 + dy);
            let id = u32::try_from(y)
                .ok()
                .and_then(|y| TileId::new(tile.z + 1, x as u32, y));
            let Some(blob) = id.map(|t| spool.get(t.key())).transpose()?.flatten() else {
                continue;
            };
            let t = HeightTile::decode(&blob)?;
            for r in 0..SAMPLES as i64 {
                let row = dy * CELLS as i64 + r + 1;
                if !(0..SIDE as i64).contains(&row) {
                    continue;
                }
                for c in 0..SAMPLES as i64 {
                    let col = dx * CELLS as i64 + c + 1;
                    if (0..SIDE as i64).contains(&col) {
                        grid[row as usize * SIDE + col as usize] =
                            t.heights()[r as usize * SAMPLES + c as usize];
                    }
                }
            }
        }
    }
    let mut heights = Vec::with_capacity(SAMPLES * SAMPLES);
    for r in 0..SAMPLES {
        for c in 0..SAMPLES {
            let nine = [(0, 1.0), (1, 2.0), (2, 1.0)]
                .into_iter()
                .flat_map(|(dr, a)| {
                    let line = &grid[(2 * r + dr) * SIDE + 2 * c..][..3];
                    line.iter()
                        .zip([1.0, 2.0, 1.0])
                        .map(move |(h, b)| (*h, a * b))
                });
            let (sum, known) = average(nine);
            heights.push(settle(sum, known, 1.0));
        }
    }
    Ok(HeightTile::new(heights).filter(HeightTile::has_data))
}

/// Builds `out` from the GeoTIFF cells in `dir`.
pub fn build(dir: &Path, out: &Path, opts: &TerrainOptions, progress: Progress) -> Result<Stats> {
    let start = std::time::Instant::now();
    ensure!(opts.max_zoom <= MAX_ZOOM, "terrain ends at zoom {MAX_ZOOM}");
    let mut meta: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&opts.meta).context("meta is not a JSON object")?;
    let parent = out.parent().context("output directory")?;
    std::fs::create_dir_all(parent)?;
    let src = Source::open(dir)?;
    meta.insert("max_zoom".into(), opts.max_zoom.into());
    meta.insert("bbox".into(), src.bbox().to_vec().into());

    let mut spool = Spool::new(parent)?;
    let mut stats = Stats::default();
    let mut todo = src.tiles(opts.max_zoom);
    // The deepest zoom reads the source and takes nearly all of the time.
    for z in (0..=opts.max_zoom).rev() {
        let keys: Vec<u64> = todo.iter().copied().collect();
        let mut zoom = ZoomStats {
            zoom: z,
            ..ZoomStats::default()
        };
        let base = z == opts.max_zoom;
        let step = format!("zoom {z}");
        for (n, batch) in keys.chunks(BATCH).enumerate() {
            let done = (n * BATCH) as f32 / keys.len() as f32;
            let part = if base { 0.9 * done } else { 0.9 };
            progress(&step, part);
            let blobs: Vec<Option<(TileId, Vec<u8>)>> = batch
                .par_iter()
                .map(|key| {
                    let Some(tile) = TileId::from_key(*key) else {
                        return Ok(None);
                    };
                    let heights = if base {
                        base_tile(&src, tile)?
                    } else {
                        upper_tile(&spool, tile)?
                    };
                    let encode = |h: HeightTile| h.encode(opts.step_cm, opts.level);
                    Ok(heights.map(encode).transpose()?.map(|b| (tile, b)))
                })
                .collect::<Result<_>>()?;
            for (tile, blob) in blobs.into_iter().flatten() {
                spool.push(tile.key(), &blob)?;
                zoom.tiles += 1;
                zoom.bytes += blob.len() as u64;
                if blob.len() as u64 > zoom.max_bytes {
                    zoom.max_bytes = blob.len() as u64;
                    zoom.max_tile = format!("{z}/{}/{}", tile.x, tile.y);
                }
            }
        }
        stats.zooms.push(zoom);
        let up = todo.iter().filter_map(|k| TileId::from_key(*k)?.parent());
        todo = up.map(TileId::key).collect();
        // A sample on the edge of the parent belongs to its neighbour too.
        if z > 0 {
            todo.extend(src.tiles(z - 1));
        }
    }
    stats.zooms.reverse();

    progress("writing", 0.95);
    let mut file = ContainerWriter::create(out, FileKind::Raster)?;
    let meta = serde_json::Value::Object(meta).to_string();
    file.section(geoformat::features::TAG_META, meta.as_bytes())?;
    let mut set = file.blobs(BLOBS)?;
    let mut keys: Vec<u64> = spool.index.keys().copied().collect();
    keys.sort_unstable();
    for key in keys {
        if let Some(blob) = spool.get(key)? {
            set.push(key, &blob)?;
        }
    }
    set.finish()?;
    file.finish()?;
    stats.finish(out, start)?;
    Ok(stats)
}

/// Opens a finished file and decodes every tile of it.
pub fn verify(path: &Path) -> Result<()> {
    let file = geoformat::Container::open(path, FileKind::Raster)?;
    file.verify()?;
    let meta: serde_json::Value =
        serde_json::from_slice(&file.section(geoformat::features::TAG_META)?)?;
    let max = meta["max_zoom"].as_u64().context("no max_zoom")?;
    ensure!(max <= u64::from(MAX_ZOOM), "max_zoom {max}");
    let set = file.blobs(BLOBS)?;
    ensure!(!set.is_empty(), "no terrain tiles");
    let mut batch = Vec::new();
    let check = |batch: &mut Vec<(u64, &[u8])>| -> geoformat::Result<()> {
        batch.par_iter().try_for_each(|(key, blob)| {
            let deep = TileId::from_key(*key).is_none_or(|t| u64::from(t.z) > max);
            if deep {
                return Err(geoformat::Error::Invalid("a tile below max_zoom"));
            }
            HeightTile::decode(blob).map(drop)
        })?;
        batch.clear();
        Ok(())
    };
    set.for_each(|key, blob| {
        batch.push((key, blob));
        if batch.len() >= 1024 {
            check(&mut batch)?;
        }
        Ok(())
    })?;
    check(&mut batch)?;
    Ok(())
}

/// Every `every`-th sample of the source with its steepness (rise over run),
/// to measure what a built file has lost.
pub fn for_each_source_sample(
    dir: &Path,
    every: usize,
    mut f: impl FnMut(Coord, f32, f64) -> Result<()>,
) -> Result<()> {
    let src = Source::open(dir)?;
    for ((west, south), cell) in &src.cells {
        let (w, h) = (cell.file.width, cell.file.height);
        let mut lines = [vec![0.0; w], vec![0.0; w]];
        let from = i64::from(west + 180) * w as i64;
        for row in 0..h - 1 {
            let first = i64::from(89 - south) * h as i64 + row as i64;
            src.row(first, from, &mut lines[0])?;
            src.row(first + 1, from, &mut lines[1])?;
            let lat = f64::from(south + 1) - row as f64 / h as f64;
            let metres = 111_320.0;
            for col in ((row * 31) % every..w - 1).step_by(every) {
                let at = lines[0][col];
                let dx = f64::from(lines[0][col + 1] - at)
                    / (metres / w as f64 * lat.to_radians().cos());
                let dy = f64::from(lines[1][col] - at) / (metres / h as f64);
                if !at.is_nan() {
                    let lon = f64::from(*west) + col as f64 / w as f64;
                    f(Coord::from_degrees(lon, lat), at, dx.hypot(dy))?;
                }
            }
        }
    }
    Ok(())
}
