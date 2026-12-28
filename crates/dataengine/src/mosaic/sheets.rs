//! Sheets of one degree on one grid of the whole Earth: whatever tile is made
//! first, a pixel gets the same color, also across the edge of two sheets.

use super::edge::{Edge, SOFT};
use super::encode::SIDE;
use anyhow::{Context, Result, ensure};
use geocore::TileId;
use geocore::mercator::{project, unproject};
use geosource::geotiff::GeoTiff;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Bytes of the unpacked blocks that are kept.
const CACHE: usize = 512 << 20;
/// Where no sheet follows, the picture fades over so many degrees.
const FADE: f64 = 0.1;

/// Reflectance times the opacity, and the opacity, of one pixel.
pub type Light = [f32; 4];
/// A tile of them, row by row.
pub type Picture = Vec<Light>;

struct Sheet {
    path: PathBuf,
    /// Open from the first use on, until [`Sheets::close`].
    file: Mutex<Option<Arc<GeoTiff>>>,
}

/// Sheets of one size that are brought while the work goes on.
pub struct Later {
    /// With the west and the south edge.
    pub sheets: Vec<((i32, i32), PathBuf)>,
    /// Which copy of the picture in the files is read, 1 for the picture.
    pub reduced: usize,
    /// Samples per degree of that copy.
    pub size: usize,
}

/// Red, green and blue of a block without its padding; all zeros: unknown.
struct Block {
    width: usize,
    colors: Vec<[u16; 3]>,
}

type Slot = Arc<OnceLock<Result<Block, String>>>;
/// West, south, column and row of a block.
type Key = (i32, i32, usize, usize);

#[derive(Default)]
struct Cache {
    /// With the bytes it takes.
    slots: HashMap<Key, (Slot, usize)>,
    /// Oldest first; a block used again moves to the end.
    order: VecDeque<Key>,
    bytes: usize,
}

pub struct Sheets {
    /// By the west and the south edge.
    all: HashMap<(i32, i32), Sheet>,
    /// Samples per degree to the east and to the south.
    size: (usize, usize),
    reduced: usize,
    /// How far north-west of the middle of its square a sample stands.
    offset: f64,
    cache: Mutex<Cache>,
    /// What is far from it is not shown.
    edge: Option<Edge>,
}

impl Sheets {
    /// Every `.tif` of a directory; they have to fit together. `original`:
    /// samples per degree before every n-th of them was taken.
    pub fn open(dir: &Path, edge: Option<Edge>, original: Option<usize>) -> Result<Self> {
        let mut paths = Vec::new();
        for e in std::fs::read_dir(dir).with_context(|| dir.display().to_string())? {
            let path = e?.path();
            if path.extension().is_some_and(|e| e == "tif") {
                paths.push(path);
            }
        }
        paths.sort();
        let (mut all, mut size) = (HashMap::new(), None);
        for path in paths {
            let name = path.display().to_string();
            let ((w, s), of, file) = opened(&path, 1)?;
            ensure!(
                *size.get_or_insert(of) == of,
                "{name}: another resolution than the sheets before it"
            );
            let file = Mutex::new(Some(Arc::new(file)));
            ensure!(
                all.insert((w, s), Sheet { path, file }).is_none(),
                "two sheets for {w}, {s}"
            );
        }
        let size = size.with_context(|| format!("no .tif files in {}", dir.display()))?;
        Ok(Self::of(all, size, 1, edge, original))
    }

    /// Sheets whose files come later: each has to be there when a tile over it
    /// is made.
    pub fn later(l: &Later, edge: Option<Edge>, original: Option<usize>) -> Result<Self> {
        let new = |(cell, path): &((i32, i32), PathBuf)| {
            let path = path.clone();
            let file = Mutex::new(None);
            (*cell, Sheet { path, file })
        };
        let all: HashMap<_, _> = l.sheets.iter().map(new).collect();
        ensure!(!all.is_empty() && l.size > 0, "no sheets");
        Ok(Self::of(all, (l.size, l.size), l.reduced, edge, original))
    }

    fn of(
        all: HashMap<(i32, i32), Sheet>,
        size: (usize, usize),
        reduced: usize,
        edge: Option<Edge>,
        original: Option<usize>,
    ) -> Self {
        // Of n samples side by side the first one is left. It stands half a
        // sample of the original from the edge of the square they took.
        let left = original.map_or(1.0, |n| (size.0 as f64 / n as f64).min(1.0));
        Self {
            all,
            size,
            reduced,
            offset: (1.0 - left) / 2.0,
            cache: Mutex::default(),
            edge,
        }
    }

    fn file(&self, key: (i32, i32)) -> Result<Arc<GeoTiff>> {
        let sheet = &self.all[&key];
        let mut file = sheet.file.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(f) = &*file {
            return Ok(f.clone());
        }
        let (cell, size, new) = opened(&sheet.path, self.reduced)?;
        ensure!(
            cell == key && size == self.size,
            "{}: another sheet than expected",
            sheet.path.display()
        );
        Ok(file.insert(Arc::new(new)).clone())
    }

    /// The file of a sheet is not needed any more: a deleted one takes room
    /// for as long as it is open.
    pub fn close(&self, key: (i32, i32)) {
        if let Some(s) = self.all.get(&key) {
            *s.file.lock().unwrap_or_else(PoisonError::into_inner) = None;
        }
    }

    pub fn count(&self) -> usize {
        self.all.len()
    }

    /// The first zoom whose pixels are not larger than the samples, or almost.
    pub fn best_zoom(&self) -> u8 {
        let across = 360.0 * self.size.0 as f64 / SIDE as f64;
        (across.log2() - 0.1).ceil().clamp(0.0, 22.0) as u8
    }

    /// Tiles of a zoom that touch a sheet, by their keys: neighbours are near
    /// to each other. `None`: more than `most`.
    pub fn tiles(&self, z: u8, most: usize) -> Option<BTreeSet<u64>> {
        let n = f64::from(1u32 << z);
        let last = (1i64 << z) - 1;
        let mut out = BTreeSet::new();
        for (w, s) in self.all.keys() {
            let (x0, y0) = project(f64::from(*w), f64::from(s + 1));
            let (x1, y1) = project(f64::from(w + 1), f64::from(*s));
            // An edge between two tiles belongs to the one inside.
            let span = |a: f64, b: f64| {
                let to = ((b * n - 1e-9).floor() as i64).clamp(0, last);
                ((a * n + 1e-9).floor() as i64).clamp(0, to)..=to
            };
            for x in span(x0, x1) {
                for y in span(y0, y1) {
                    out.extend(TileId::new(z, x as u32, y as u32).map(TileId::key));
                }
                if out.len() > most {
                    return None;
                }
            }
        }
        Some(out)
    }

    fn block(&self, f: &GeoTiff, key: Key) -> Result<Slot> {
        let (w, h) = f.block;
        let width = w.min(f.width - key.2 * w);
        let height = h.min(f.height - key.3 * h);
        let slot = {
            let mut c = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(at) = c.order.iter().position(|k| *k == key) {
                c.order.remove(at);
            } else {
                let bytes = width * height * 6;
                c.slots.insert(key, (Slot::default(), bytes));
                c.bytes += bytes;
            }
            c.order.push_back(key);
            while c.bytes > CACHE && c.order.len() > 1 {
                let old = c.order.pop_front().and_then(|k| c.slots.remove(&k));
                c.bytes -= old.map_or(0, |o| o.1);
            }
            c.slots[&key].0.clone()
        };
        // Unpacked outside of the lock, once however many threads ask.
        let read = || {
            let raw = f.read_colors(key.2, key.3).map_err(|e| e.to_string())?;
            let none = f.nodata();
            let n = f.channels();
            let one = |p: &[u16]| {
                if none.is_some_and(|v| p.iter().all(|c| f32::from(*c) == v)) {
                    return [0; 3];
                }
                let c = [p[0], p[1], p[2]];
                // Black water is not a hole.
                if c == [0; 3] { [1; 3] } else { c }
            };
            let lines = raw.chunks_exact(w * n).take(height);
            let colors = lines.flat_map(|l| l.chunks_exact(n).take(width).map(one));
            Ok(Block {
                width,
                colors: colors.collect(),
            })
        };
        if let Err(e) = slot.get_or_init(read) {
            let name = self.all[&(key.0, key.1)].path.display();
            anyhow::bail!("{name}: {e}");
        }
        Ok(slot)
    }

    /// Samples of a row counted from the north pole, from the column `from`
    /// counted from the antimeridian on.
    fn row(&self, row: i64, from: i64, out: &mut [[u16; 3]]) -> Result<()> {
        out.fill([0; 3]);
        let (width, height) = self.size;
        let south = 89 - row.div_euclid(height as i64) as i32;
        let line = row.rem_euclid(height as i64) as usize;
        let mut done = 0;
        while done < out.len() {
            let col = from + done as i64;
            let west = col.div_euclid(width as i64) as i32 - 180;
            let c = col.rem_euclid(width as i64) as usize;
            let mut n = (width - c).min(out.len() - done);
            if self.all.contains_key(&(west, south)) {
                let file = self.file((west, south))?;
                let (w, h) = file.block;
                n = n.min(w - c % w);
                let slot = self.block(&file, (west, south, c / w, line / h))?;
                if let Some(Ok(b)) = slot.get() {
                    let at = line % h * b.width + c % w;
                    out[done..done + n].copy_from_slice(&b.colors[at..at + n]);
                }
            }
            done += n;
        }
        Ok(())
    }

    /// A tile straight from the samples. `None`: nothing is known here.
    pub fn tile(&self, tile: TileId) -> Result<Option<Picture>> {
        let world = SIDE as f64 * f64::from(1u32 << tile.z);
        let place = |t: u32, i: usize| (f64::from(t) * SIDE as f64 + i as f64 + 0.5) / world;
        let (width, height) = (self.size.0 as f64, self.size.1 as f64);
        let reach = (360.0 / world * width).max(1.0);
        // From a place to the number of the sample that stands there.
        let first = self.offset - 0.5;
        let columns: Vec<_> = (0..SIDE)
            .map(|i| triangle(place(tile.x, i) * 360.0 * width + first, reach))
            .collect();
        let start = columns[0].0.start;
        let mut samples = vec![[0; 3]; (columns[SIDE - 1].0.end - start) as usize];
        let mut rows: BTreeMap<i64, Vec<Light>> = BTreeMap::new();
        let mut out = Vec::with_capacity(SIDE * SIDE);
        let mut seen = false;
        for j in 0..SIDE {
            let lat = unproject(0.5, place(tile.y, j)).1;
            let apart = 360.0 / world * lat.to_radians().cos();
            let (lines, down) = triangle((90.0 - lat) * height + first, (apart * height).max(1.0));
            rows.retain(|r, _| *r >= lines.start);
            for r in lines.clone() {
                if rows.contains_key(&r) {
                    continue;
                }
                self.row(r, start, &mut samples)?;
                let sum = |(cols, weights): &(Range<i64>, Vec<f32>)| {
                    let at = (cols.start - start) as usize;
                    let mut sum = [0.0; 4];
                    for (s, w) in samples[at..].iter().zip(weights) {
                        if *s != [0; 3] {
                            for i in 0..3 {
                                sum[i] += f32::from(s[i]) * w;
                            }
                            sum[3] += w;
                        }
                    }
                    sum
                };
                rows.insert(r, columns.iter().map(sum).collect());
            }
            let fade = Fade::new(self, lat);
            let near: Vec<(&[Light], f32)> =
                lines.zip(down).map(|(r, w)| (&rows[&r][..], w)).collect();
            for i in 0..SIDE {
                let mut sum = [0.0; 4];
                for (row, w) in &near {
                    for (s, v) in sum.iter_mut().zip(row[i]) {
                        *s += v * w;
                    }
                }
                if sum[3] > 0.0 {
                    let share = fade.at(place(tile.x, i) * 360.0 - 180.0);
                    sum = sum.map(|v| v * share);
                    seen |= share > 0.0;
                }
                out.push(sum);
            }
        }
        Ok(seen.then_some(out))
    }
}

/// West and south edge of a sheet.
type Corner = (i32, i32);

/// A sheet of one degree with its place and its size.
fn opened(path: &Path, reduced: usize) -> Result<(Corner, (usize, usize), GeoTiff)> {
    let name = path.display().to_string();
    let file = GeoTiff::open_reduced_colors(path, reduced).with_context(|| name.clone())?;
    ensure!(
        file.channels() >= 3 && file.depth() == 16,
        "{name}: not red, green and blue of 16 bits"
    );
    let of = (file.width, file.height);
    let (west, north) = (
        file.origin.0 - file.step.0 / 2.0,
        file.origin.1 + file.step.1 / 2.0,
    );
    let (w, s) = (west.round(), north.round() - 1.0);
    // A shift of a quarter of a sample would be seen at the edges.
    let near = |a: f64, b: f64, step: f64| (a - b).abs() < step / 4.0;
    ensure!(
        near(west, w, file.step.0)
            && near(north, s + 1.0, file.step.1)
            && near(file.step.0 * of.0 as f64, 1.0, file.step.0)
            && near(file.step.1 * of.1 as f64, 1.0, file.step.1)
            && (-180.0..180.0).contains(&w)
            && (-85.0..85.0).contains(&s),
        "{name}: not a sheet of one degree"
    );
    Ok(((w as i32, s as i32), of, file))
}

/// Weights of the samples around `at`, together 1: a triangle as wide as the
/// distance between the wanted pixels, but never narrower than the samples.
fn triangle(at: f64, reach: f64) -> (Range<i64>, Vec<f32>) {
    let range = (at - reach).floor() as i64 + 1..(at + reach).ceil() as i64;
    let weight = |i: i64| 1.0 - (i as f64 - at).abs() / reach;
    let all: f64 = range.clone().map(weight).sum();
    let weights = range.clone().map(|i| (weight(i) / all) as f32);
    (range, weights.collect())
}

/// How much of the picture is left outside of the outline and near the places
/// without a sheet, along one parallel.
struct Fade<'a> {
    sheets: &'a Sheets,
    lat: f64,
    south: i32,
    /// Of a degree of longitude, in degrees of latitude.
    narrow: f64,
}

impl<'a> Fade<'a> {
    fn new(sheets: &'a Sheets, lat: f64) -> Self {
        Self {
            sheets,
            lat,
            south: lat.floor() as i32,
            narrow: lat.to_radians().cos(),
        }
    }

    fn at(&self, lon: f64) -> f32 {
        let west = lon.floor() as i32;
        let (x, y) = (lon - f64::from(west), self.lat - f64::from(self.south));
        let mut nearest = FADE;
        for dx in -1..=1 {
            for dy in -1..=1 {
                // To the edge of the neighbour, or 0 along an axis inside it.
                let to = |d: i32, v: f64| match d {
                    -1 => v,
                    1 => 1.0 - v,
                    _ => 0.0,
                };
                let away = (to(dx, x) * self.narrow).hypot(to(dy, y));
                let there = ((west + dx + 180).rem_euclid(360) - 180, self.south + dy);
                if away < nearest && !self.sheets.all.contains_key(&there) {
                    nearest = away;
                }
            }
        }
        let mut t = nearest / FADE;
        if let Some(e) = &self.sheets.edge {
            t = t.min(1.0 - e.away(lon, self.lat) / SOFT);
        }
        let t = t.max(0.0) as f32;
        t * t * (3.0 - 2.0 * t)
    }
}
