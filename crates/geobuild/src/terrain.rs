//! Heights: from GeoTIFF cells of one degree, or one file of the whole world,
//! to tiles of the map projection.
//!
//! Every sample is a function of its place in the grid of its zoom alone, so
//! tiles that share an edge get the same heights there whatever is computed
//! first. Averaging follows the scale: a sample is the mean of the source
//! around it, weighted by distance, not the nearest value.

pub mod roots;

use crate::{Progress, Stats, ZoomStats};
use anyhow::{Context, Result, ensure};
use geocore::Coord;
use geocore::mercator::{TileId, project, unproject};
use geoformat::raster::{BLOBS, CELLS, HeightTile, MAX_ZOOM, SAMPLES};
use geoformat::{ContainerWriter, FileKind};
use geosource::geotiff::GeoTiff;
use rayon::prelude::*;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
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

/// Bytes of the decoded blocks of the source that are kept.
const CACHE: usize = 640 << 20;
/// Tiles computed between two writes.
const BATCH: usize = 64;

struct Sheet {
    file: GeoTiff,
    name: String,
    /// The file has another resolution than the rest: it is brought to so many
    /// columns and rows, as one block.
    fitted: Option<(usize, usize)>,
}

impl Sheet {
    fn size(&self) -> (usize, usize) {
        self.fitted.unwrap_or((self.file.width, self.file.height))
    }

    fn block(&self) -> (usize, usize) {
        self.fitted.unwrap_or(self.file.block)
    }

    fn read(&self, col: usize, row: usize, inset: f64) -> Result<Vec<f32>> {
        let f = &self.file;
        let Some((width, height)) = self.fitted else {
            return Ok(f.read_block(col, row)?);
        };
        // Whole, without the padding of its blocks.
        let mut all = vec![f32::NAN; f.width * f.height];
        let (across, down) = f.grid();
        for (bx, by) in (0..down).flat_map(|y| (0..across).map(move |x| (x, y))) {
            let block = f.read_block(bx, by)?;
            let (x, y) = (bx * f.block.0, by * f.block.1);
            let n = f.block.0.min(f.width - x);
            for (i, line) in block.chunks_exact(f.block.0).enumerate() {
                if y + i < f.height {
                    let at = (y + i) * f.width + x;
                    all[at..at + n].copy_from_slice(&line[..n]);
                }
            }
        }
        // Between the last sample and the edge the last one has to do.
        let place = |i: usize, of: usize, there: usize| {
            let v = (i as f64 + inset) / of as f64 * there as f64;
            let v = v.min(there as f64 - 1.0);
            let first = (v as usize).min(there.saturating_sub(2));
            (first, v - first as f64)
        };
        let columns: Vec<_> = (0..width).map(|i| place(i, width, f.width)).collect();
        let mut out = Vec::with_capacity(width * height);
        for j in 0..height {
            let (y, v) = place(j, height, f.height);
            for (x, u) in &columns {
                let line = |y: usize| {
                    let at = (y * f.width + x).min(all.len() - 2);
                    f64::from(all[at]) * (1.0 - u) + f64::from(all[at + 1]) * u
                };
                out.push((line(y) * (1.0 - v) + line((y + 1).min(f.height - 1)) * v) as f32);
            }
        }
        Ok(out)
    }
}

/// A square degree without its east and south edge, which are the first column
/// and row of the neighbours: a source file, or a part of one.
struct Cell {
    /// Number of the file.
    sheet: usize,
    /// Its first column and row there.
    at: (usize, usize),
}

/// Water whose bottom the source has and whose surface is wanted: relief is
/// what a traveller sees.
pub struct Water {
    /// Outlines and islands, open rings in any order.
    pub rings: Vec<Vec<Coord>>,
    /// Of its surface, metres.
    pub level: f32,
}

/// Columns of a row from one to before another, and the lowest height there.
type Span = (u32, u32, f32);

type Block = Arc<OnceLock<std::result::Result<Vec<f32>, String>>>;
/// Number of a file, column and row of a block.
type BlockKey = (usize, usize, usize);

#[derive(Default)]
struct Cache {
    blocks: HashMap<BlockKey, Block>,
    /// Oldest first; a block used again moves to the end.
    order: VecDeque<BlockKey>,
    bytes: usize,
}

struct Source {
    sheets: Vec<Sheet>,
    /// By west and south edge.
    cells: HashMap<(i32, i32), Cell>,
    /// Samples per degree of longitude, by the south edge.
    widths: BTreeMap<i32, usize>,
    /// Samples per degree of latitude, the same everywhere.
    rows: usize,
    /// How far a sample lies from the edge of its place, in samples: 0 or ½,
    /// or in between where a sample is the mean of several.
    inset: f64,
    /// Cells that are not all water; the sea around them is 0 m high.
    land: Option<Arc<HashSet<(i32, i32)>>>,
    /// Of a source for the whole world, by rows from the north.
    water: Vec<Vec<Span>>,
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
        let mut sheets = Vec::new();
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
            let cell = Cell {
                sheet: sheets.len(),
                at: (0, 0),
            };
            ensure!(
                cells.insert((west, south), cell).is_none(),
                "two files for the cell {west}, {south}"
            );
            sheets.push(Sheet {
                file,
                name,
                fitted: None,
            });
        }
        Ok(Self {
            sheets,
            cells,
            widths,
            rows: rows.with_context(|| format!("no .tif files in {}", dir.display()))?,
            inset: 0.0,
            land: None,
            water: Vec::new(),
            cache: Mutex::default(),
        })
    }

    /// One file with the whole world, as many samples in every degree.
    fn world(path: &Path, waters: &[Water]) -> Result<Self> {
        let name = path.display().to_string();
        let file = GeoTiff::open(path).with_context(|| name.clone())?;
        let (across, down) = (file.width / 360, file.height / 180);
        let (sx, sy) = file.step;
        let inset = (file.origin.0 + 180.0) / sx;
        let half = (inset * 2.0).round() / 2.0;
        // As for the cells: a quarter of a sample must not go unnoticed.
        let near = |a: f64, b: f64| (a - b).abs() < 0.25;
        ensure!(
            (across, down) != (0, 0)
                && (file.width, file.height) == (across * 360, down * 180)
                && near(360.0 / sx, file.width as f64)
                && near(180.0 / sy, file.height as f64)
                && (half == 0.0 || half == 0.5)
                && near(inset, half)
                && near((90.0 - file.origin.1) / sy, half),
            "{name}: not a grid of the whole world"
        );
        let mut cells = HashMap::new();
        for (col, row) in (0..360).flat_map(|c| (0..180).map(move |r| (c, r))) {
            let cell = Cell {
                sheet: 0,
                at: (col * across, row * down),
            };
            cells.insert((col as i32 - 180, 89 - row as i32), cell);
        }
        let mut water = vec![Vec::new(); file.height];
        for w in waters {
            flood(w, (across, down), half, &mut water);
        }
        Ok(Self {
            sheets: vec![Sheet {
                file,
                name,
                fitted: None,
            }],
            cells,
            widths: (-90..90).map(|s| (s, across)).collect(),
            rows: down,
            inset: half,
            land: None,
            water,
            cache: Mutex::default(),
        })
    }

    fn block(&self, key: BlockKey) -> Result<Block> {
        let size = |k: BlockKey| {
            let (w, h) = self.sheets[k.0].block();
            w * h * size_of::<f32>()
        };
        let slot = {
            let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            match c.order.iter().position(|k| *k == key) {
                Some(at) => drop(c.order.remove(at)),
                None => c.bytes += size(key),
            }
            c.order.push_back(key);
            while c.bytes > CACHE && c.order.len() > 1 {
                if let Some(old) = c.order.pop_front() {
                    c.blocks.remove(&old);
                    c.bytes -= size(old);
                }
            }
            c.blocks.entry(key).or_default().clone()
        };
        // Decoded outside of the lock, once however many threads ask.
        let sheet = &self.sheets[key.0];
        let read = || {
            let block = sheet.read(key.1, key.2, self.inset);
            block.map_err(|e| e.to_string())
        };
        if let Err(e) = slot.get_or_init(read) {
            anyhow::bail!("{}: {e}", sheet.name);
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
                let (w, h) = self.sheets[cell.sheet].block();
                let (x, y) = (cell.at.0 + c, cell.at.1 + line);
                n = n.min(w - x % w);
                let slot = self.block((cell.sheet, x / w, y / h))?;
                if let Some(Ok(d)) = slot.get() {
                    let at = y % h * w + x % w;
                    out[done..done + n].copy_from_slice(&d[at..at + n]);
                }
                for (from, to, level) in self.water.get(row as usize).into_iter().flatten() {
                    let (from, to) = (*from as usize, *to as usize);
                    for i in from.max(x)..to.min(x + n) {
                        let v = &mut out[done + i - x];
                        // Known here even if the source says nothing.
                        *v = v.max(*level);
                    }
                }
            } else if let Some(land) = &self.land
                && !land.contains(&(west, south))
            {
                out[done..done + n].fill(0.0);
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

/// Adds the samples whose centres are in the water.
fn flood(w: &Water, (across, down): (usize, usize), inset: f64, rows: &mut [Vec<Span>]) {
    let x = |c: Coord| (c.lon_deg() + 180.0) * across as f64 - inset;
    let y = |c: Coord| (90.0 - c.lat_deg()) * down as f64 - inset;
    let width = across as f64 * 360.0;
    let mut crossings: Vec<Vec<f64>> = vec![Vec::new(); rows.len()];
    for ring in &w.rings {
        for (a, b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            let ((x0, y0), (x1, y1)) = ((x(*a), y(*a)), (x(*b), y(*b)));
            // Rows from the upper end on, before the lower one.
            let row = |y: f64| (y.ceil().max(0.0) as usize).min(rows.len());
            let rows = row(y0.min(y1))..row(y0.max(y1));
            for (r, at) in rows.clone().zip(&mut crossings[rows]) {
                at.push(x0 + (r as f64 - y0) / (y1 - y0) * (x1 - x0));
            }
        }
    }
    for (row, mut at) in rows.iter_mut().zip(crossings) {
        at.sort_unstable_by(f64::total_cmp);
        for pair in at.as_chunks::<2>().0 {
            let [from, to] = pair.map(|x| x.ceil().clamp(0.0, width) as u32);
            if from < to {
                row.push((from, to, w.level));
            }
        }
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
        let (first, down) = triangle((90.0 - lat) * rows - src.inset, (apart * rows).max(1.0));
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
                let at = |i| place(tile.x, i) * 360.0 * width as f64 - src.inset;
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

/// Encoded tiles, in any order: new ones in a temporary file, others in files
/// that were there before.
struct Spool {
    new: Mutex<File>,
    /// Opened for every tile: there may be more than a process may hold open.
    files: Vec<PathBuf>,
    /// Number of the file counted from 1, 0 for the temporary one, place and
    /// length there.
    index: HashMap<u64, (usize, u64, usize)>,
    end: u64,
}

impl Spool {
    fn new(dir: &Path) -> Result<Self> {
        Ok(Self {
            new: Mutex::new(tempfile::tempfile_in(dir)?),
            files: Vec::new(),
            index: HashMap::new(),
            end: 0,
        })
    }

    /// Takes a file that has tiles in it; the caller adds them to the index.
    fn add(&mut self, file: PathBuf) -> usize {
        self.files.push(file);
        self.files.len()
    }

    fn push(&mut self, key: u64, blob: &[u8]) -> Result<()> {
        let f = self.new.get_mut().unwrap_or_else(PoisonError::into_inner);
        f.seek(SeekFrom::Start(self.end))?;
        f.write_all(blob)?;
        self.index.insert(key, (0, self.end, blob.len()));
        self.end += blob.len() as u64;
        Ok(())
    }

    fn get(&self, key: u64) -> Result<Option<Vec<u8>>> {
        let Some(&(file, at, len)) = self.index.get(&key) else {
            return Ok(None);
        };
        let mut blob = vec![0; len];
        let mut read = |f: &mut File| {
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut blob)
        };
        match file.checked_sub(1) {
            Some(n) => read(&mut File::open(&self.files[n])?)?,
            None => read(&mut self.new.lock().unwrap_or_else(PoisonError::into_inner))?,
        }
        Ok(Some(blob))
    }
}

/// Makes and packs tiles in several threads.
fn encode_all(
    keys: &[u64],
    step_cm: u16,
    level: i32,
    make: impl Fn(TileId) -> Result<Option<HeightTile>> + Sync,
) -> Result<Vec<(TileId, Vec<u8>)>> {
    let one = |key: &u64| {
        let Some(tile) = TileId::from_key(*key) else {
            return Ok(None);
        };
        let blob = make(tile)?.map(|h| h.encode(step_cm, level)).transpose()?;
        Ok(blob.map(|b| (tile, b)))
    };
    let all: Vec<Option<_>> = keys.par_iter().map(one).collect::<Result<_>>()?;
    Ok(all.into_iter().flatten().collect())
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
    write(Source::open(dir)?, out, opts, progress)
}

/// Builds `out` from one GeoTIFF of the whole world. Where the file knows the
/// bottom of `waters`, their surface is taken.
pub fn build_world(
    file: &Path,
    waters: &[Water],
    out: &Path,
    opts: &TerrainOptions,
    progress: Progress,
) -> Result<Stats> {
    write(Source::world(file, waters)?, out, opts, progress)
}

fn write(src: Source, out: &Path, opts: &TerrainOptions, progress: Progress) -> Result<Stats> {
    let start = std::time::Instant::now();
    ensure!(opts.max_zoom <= MAX_ZOOM, "terrain ends at zoom {MAX_ZOOM}");
    let mut meta: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(&opts.meta).context("meta is not a JSON object")?;
    let parent = out.parent().context("output directory")?;
    std::fs::create_dir_all(parent)?;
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
            let make = |tile| match base {
                true => base_tile(&src, tile),
                false => upper_tile(&spool, tile),
            };
            for (tile, blob) in encode_all(batch, opts.step_cm, opts.level, make)? {
                spool.push(tile.key(), &blob)?;
                zoom.count(tile, &blob);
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
        let file = &src.sheets[cell.sheet].file;
        let (w, h) = (file.width, file.height);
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
