//! PDS images and GeoTIFF of other bodies as grids of numbers with places.
//!
//! A file is read in blocks when they are asked for: mosaics are larger than
//! the memory. Files are not trusted: whatever they say ends in a value or an
//! error, never in a panic or in memory that their size does not justify.

mod grid;
mod label;
mod pds3;
mod pds4;
#[cfg(test)]
mod tests;
mod tiff;

pub use grid::Grid;

use anyhow::{Context, Result, bail, ensure};
use geocore::Body;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

/// Samples on a side of an image.
const MAX_SIDE: usize = 1 << 21;
const MAX_BANDS: usize = 512;
/// Bytes of one block of unpacked samples.
const MAX_BLOCK: usize = 128 << 20;
/// Unpacked blocks that a raster keeps, bytes; see [`Raster::keep`].
const KEPT: usize = 256 << 20;
/// No measure of anything here is so large: a filler that nobody declared.
const ABSURD: f64 = 1e30;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    U8,
    I8,
    U16,
    I16,
    U32,
    I32,
    F32,
    F64,
}

impl Kind {
    pub(crate) const fn bytes(self) -> usize {
        match self {
            Self::U8 | Self::I8 => 1,
            Self::U16 | Self::I16 => 2,
            Self::U32 | Self::I32 | Self::F32 => 4,
            Self::F64 => 8,
        }
    }

    /// `d` has at least [`Kind::bytes`] bytes, the lowest one first.
    fn value(self, d: &[u8]) -> f64 {
        match self {
            Self::U8 => d[0].into(),
            Self::I8 => (d[0] as i8).into(),
            Self::U16 => u16::from_le_bytes([d[0], d[1]]).into(),
            Self::I16 => i16::from_le_bytes([d[0], d[1]]).into(),
            Self::U32 => u32::from_le_bytes([d[0], d[1], d[2], d[3]]).into(),
            Self::I32 => i32::from_le_bytes([d[0], d[1], d[2], d[3]]).into(),
            Self::F32 => f32::from_le_bytes([d[0], d[1], d[2], d[3]]).into(),
            Self::F64 => f64::from_le_bytes([d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]),
        }
    }
}

/// In which order an image without compression has its numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    /// All of a band, then the next one.
    Bands,
    /// A line of every band, then the next line.
    Lines,
    /// All bands of a pixel together.
    Pixels,
}

/// An image that lies in a file as it is.
#[derive(Clone, Debug)]
pub(crate) struct Plain {
    pub path: PathBuf,
    /// Its first line there.
    pub start: u64,
    /// Bytes around the numbers of every line.
    pub prefix: u64,
    pub suffix: u64,
    pub order: Order,
}

enum Store {
    Plain(File, Plain),
    Tiff(tiff::Blocks),
    /// Samples of all bands of a pixel together.
    Memory,
}

/// What a sample means.
#[derive(Clone, Debug)]
pub(crate) struct Meaning {
    pub kind: Kind,
    pub big_endian: bool,
    pub scale: f64,
    pub offset: f64,
    /// Numbers as stored that mean that nothing is known.
    pub none: Vec<f64>,
    /// Numbers as stored outside of it mean the same.
    pub valid: (f64, f64),
    pub unit: Option<String>,
    /// When the product was made, as the label says.
    pub made: Option<String>,
}

impl Meaning {
    pub(crate) fn new(kind: Kind, big_endian: bool) -> Self {
        Self {
            kind,
            big_endian,
            scale: 1.0,
            offset: 0.0,
            none: Vec::new(),
            valid: (f64::NEG_INFINITY, f64::INFINITY),
            unit: None,
            made: None,
        }
    }
}

type Block = Arc<OnceLock<std::result::Result<Vec<u8>, String>>>;

#[derive(Default)]
struct Cache {
    /// With the time of the last use.
    blocks: HashMap<usize, (Block, u64)>,
    clock: u64,
}

/// A grid of numbers on a body.
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub bands: usize,
    pub grid: Grid,
    name: String,
    store: Store,
    /// Columns and rows of a block; those at the edge are padded.
    block: (usize, usize),
    meaning: Meaning,
    /// Its last column touches the first one.
    round: bool,
    kept: usize,
    cache: Mutex<Cache>,
}

impl std::fmt::Debug for Raster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{} {}×{}×{} {:?} {:?}",
            self.name, self.width, self.height, self.bands, self.meaning.kind, self.grid
        )
    }
}

/// A file with the same name and another ending, in any case of letters.
fn beside(path: &Path, endings: &[&str]) -> Option<PathBuf> {
    let stem = path.file_stem()?.to_str()?.to_ascii_lowercase();
    let whole = path.file_name()?.to_str()?.to_ascii_lowercase();
    let names = endings.iter().flat_map(|e| {
        // "a.lbl" and "a.img.lbl" are both usual.
        [format!("{stem}.{e}"), format!("{whole}.{e}")]
    });
    let names: Vec<String> = names.collect();
    find(path.parent()?, |n| names.iter().any(|w| w == n))
}

fn find(dir: &Path, fits: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let dir = if dir.as_os_str().is_empty() {
        Path::new(".")
    } else {
        dir
    };
    let mut all: Vec<PathBuf> = std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| fits(&n.to_ascii_lowercase()))
        })
        .collect();
    all.sort();
    all.into_iter().next()
}

/// The file that a label names, beside the label.
pub(crate) fn named(label: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.contains(['/', '\\', '\0']) && name != "..",
        "the label names a file elsewhere: {name:?}"
    );
    let want = name.to_ascii_lowercase();
    let dir = label.parent().unwrap_or(Path::new("."));
    find(dir, |n| n == want).with_context(|| format!("{name} is not beside its label"))
}

fn head(path: &Path, len: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    File::open(path)?.take(len).read_to_end(&mut out)?;
    Ok(out)
}

/// An attached label is not longer than this, nor a detached one.
const LABEL: u64 = 4 << 20;

impl Raster {
    /// Opens an image by its label or by the file with the numbers. `body`
    /// says how large the ground should be: files of others are refused.
    pub fn open(path: &Path, body: &Body) -> Result<Self> {
        Self::open_on(path, body, None)
    }

    /// [`Raster::open`] of a picture that does not say where it is.
    pub fn open_on(path: &Path, body: &Body, grid: Option<Grid>) -> Result<Self> {
        Self::open_any(path, body, grid).with_context(|| path.display().to_string())
    }

    fn open_any(path: &Path, body: &Body, grid: Option<Grid>) -> Result<Self> {
        let first = head(path, 4096)?;
        if first.starts_with(b"II") || first.starts_with(b"MM") {
            return tiff::open(path, body, grid);
        }
        let text = String::from_utf8_lossy(&first);
        let text = text.trim_start_matches('\u{feff}').trim_start();
        if text.starts_with("PDS_VERSION_ID") || text.starts_with("ODL_VERSION_ID") {
            return pds3::open(path, &head(path, LABEL)?, body, grid);
        }
        if text.starts_with('<') {
            return pds4::open(path, &head(path, LABEL)?, body, grid);
        }
        match beside(path, &["lbl", "xml"]) {
            Some(label) if label != path => Self::open_any(&label, body, grid),
            _ => bail!("neither a TIFF nor an image with a PDS label"),
        }
    }

    /// Numbers that are already here, all bands of a pixel together, rows
    /// from the first on. `NaN`: not known.
    pub fn from_memory(grid: Grid, width: usize, height: usize, data: &[f32]) -> Result<Self> {
        ensure!(
            width > 0
                && height > 0
                && !data.is_empty()
                && data.len().is_multiple_of(width * height),
            "the size of a grid"
        );
        let bytes = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let me = Self::new(
            "memory".into(),
            (width, height, data.len() / (width * height)),
            grid,
            Store::Memory,
            (width, height),
            Meaning::new(Kind::F32, false),
        )?;
        let block = Block::default();
        let _ = block.set(Ok(bytes));
        me.lock().blocks.insert(0, (block, 0));
        Ok(me)
    }

    pub(crate) fn plain(
        plain: Plain,
        size: (usize, usize, usize),
        grid: Grid,
        meaning: Meaning,
    ) -> Result<Self> {
        let (width, height, bands) = size;
        let file = File::open(&plain.path)?;
        let len = file.metadata()?.len();
        let line = line_bytes(&plain, size, meaning.kind);
        let whole = plain.order == Order::Bands;
        let lines = height as u64 * if whole { bands as u64 } else { 1 };
        let end = line
            .and_then(|l| l.checked_mul(lines))
            .and_then(|n| n.checked_add(plain.start));
        ensure!(
            end.is_some_and(|end| end - plain.suffix.min(end) <= len),
            "the file is shorter than its label says"
        );
        // About a megabyte at a time.
        let row = (width * bands * meaning.kind.bytes()).max(1);
        let rows = ((1 << 20) / row).clamp(1, 256).min(height.max(1));
        let name = plain.path.display().to_string();
        let store = Store::Plain(file, plain);
        Self::new(name, size, grid, store, (width, rows), meaning)
    }

    fn new(
        name: String,
        (width, height, bands): (usize, usize, usize),
        grid: Grid,
        store: Store,
        block: (usize, usize),
        meaning: Meaning,
    ) -> Result<Self> {
        ensure!(
            (1..=MAX_SIDE).contains(&width)
                && (1..=MAX_SIDE).contains(&height)
                && (1..=MAX_BANDS).contains(&bands),
            "the size of the image"
        );
        let bytes = block.0 * block.1 * bands * meaning.kind.bytes();
        ensure!(
            block.0 > 0 && block.1 > 0 && (bytes <= MAX_BLOCK || matches!(store, Store::Memory)),
            "the size of a block"
        );
        ensure!(
            meaning.scale.is_finite() && meaning.offset.is_finite() && meaning.scale != 0.0,
            "the scale of the numbers"
        );
        grid.check()?;
        Ok(Self {
            width,
            height,
            bands,
            round: grid.goes_round(width),
            grid,
            name,
            store,
            block,
            meaning,
            kept: KEPT,
            cache: Mutex::default(),
        })
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    /// As the label writes it, if it does.
    pub fn unit(&self) -> Option<&str> {
        self.meaning.unit.as_deref()
    }

    /// Day when the product was made, if the label says it.
    pub fn made(&self) -> Option<&str> {
        self.meaning.made.as_deref()
    }

    /// Whole numbers of eight bits: a picture, not a measurement.
    pub fn is_picture(&self) -> bool {
        self.meaning.kind == Kind::U8
    }

    /// Changes what the numbers mean: `v` becomes `v * scale + offset`.
    pub fn rescale(mut self, scale: f64, offset: f64) -> Self {
        self.meaning.scale *= scale;
        self.meaning.offset = self.meaning.offset * scale + offset;
        self
    }

    /// Another value of the file, as stored, that means nothing is known.
    pub fn without(mut self, stored: f64) -> Self {
        self.meaning.none.push(stored);
        self
    }

    /// Numbers of a shape model as metres above the sphere of the maps,
    /// whether the file has heights or radii, in metres or kilometres.
    pub fn heights(self, body: &Body) -> Self {
        let km = self.unit().is_some_and(|u| {
            let u = u.to_ascii_lowercase();
            u == "km" || u.starts_with("kilomet")
        });
        let me = if km { self.rescale(1000.0, 0.0) } else { self };
        // Labels give the radius as an offset of the heights.
        let radii = me.meaning.offset > body.radius / 2.0;
        if radii {
            me.rescale(1.0, -body.radius)
        } else {
            me
        }
    }

    /// How many bytes of unpacked blocks stay in memory.
    pub fn keep(mut self, bytes: usize) -> Self {
        self.kept = bytes;
        self
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn block(&self, n: usize) -> Result<Block> {
        let slot = {
            let mut c = self.lock();
            c.clock += 1;
            let now = c.clock;
            let slot = c.blocks.entry(n).or_default();
            slot.1 = now;
            let slot = slot.0.clone();
            let size = self.block.0 * self.block.1 * self.bands * self.meaning.kind.bytes();
            let most = (self.kept / size.max(1)).max(2);
            if c.blocks.len() > most && !matches!(self.store, Store::Memory) {
                // A tenth at once: looking for the oldest one takes time.
                let mut ages: Vec<u64> = c.blocks.values().map(|b| b.1).collect();
                ages.sort_unstable();
                let old = ages[(ages.len() / 10).min(ages.len() - 1)].min(now - 1);
                c.blocks.retain(|_, b| b.1 > old);
            }
            slot
        };
        // Unpacked outside of the lock, once however many threads ask.
        if let Err(e) = slot.get_or_init(|| self.load(n).map_err(|e| format!("{e:#}"))) {
            bail!("{}: {e}", self.name);
        }
        Ok(slot)
    }

    /// Samples of a block, all bands of a pixel together, lowest byte first.
    fn load(&self, n: usize) -> Result<Vec<u8>> {
        let size = self.meaning.kind.bytes();
        let (w, h) = self.block;
        let across = self.width.div_ceil(w);
        let mut out = match &self.store {
            Store::Memory => bail!("a block that is not there"),
            Store::Tiff(t) => {
                let unpacked = t.read(n)?;
                ensure!(unpacked.len() == w * h * self.bands * size, "a block");
                return Ok(unpacked);
            }
            Store::Plain(file, p) => {
                let first = n / across * h;
                let rows = h.min(self.height - first);
                self.read_plain(file, p, first, rows)?
            }
        };
        if self.meaning.big_endian && size > 1 {
            out.chunks_exact_mut(size).for_each(<[u8]>::reverse);
        }
        // The last block has fewer rows; nobody asks for the others.
        out.resize(w * h * self.bands * size, 0);
        Ok(out)
    }

    fn read_plain(&self, file: &File, p: &Plain, first: usize, rows: usize) -> Result<Vec<u8>> {
        let size = self.meaning.kind.bytes();
        let stored = (self.width, self.height, self.bands);
        let line = line_bytes(p, stored, self.meaning.kind).context("a line")?;
        let one = self.width * size;
        let mut out = vec![0; one * self.bands * rows];
        if p.order == Order::Pixels || self.bands == 1 {
            let wide = one * self.bands;
            if line == wide as u64 {
                read_at(file, &mut out, p.start + first as u64 * line)?;
                return Ok(out);
            }
            for (i, row) in out.chunks_exact_mut(wide).enumerate() {
                read_at(file, row, p.start + (first + i) as u64 * line + p.prefix)?;
            }
            return Ok(out);
        }
        let mut row = vec![0; one];
        for band in 0..self.bands {
            for i in 0..rows {
                let at = match p.order {
                    Order::Bands => (band * self.height + first + i) as u64 * line + p.prefix,
                    _ => (first + i) as u64 * line + p.prefix + (band * one) as u64,
                };
                read_at(file, &mut row, p.start + at)?;
                for (x, v) in row.chunks_exact(size).enumerate() {
                    let to = ((i * self.width + x) * self.bands + band) * size;
                    out[to..to + size].copy_from_slice(v);
                }
            }
        }
        Ok(out)
    }

    /// A small copy in memory for the overview of a frame, whose samples are
    /// means of ground all over the body: out of the file each of them would
    /// need other rows. `None`: the file fits into the cache, or its samples
    /// are not much finer than `degrees`.
    pub(crate) fn overview(&self, degrees: f64) -> Result<Option<Self>> {
        let Grid::Cylindrical { lon, lat, step } = self.grid else {
            return Ok(None);
        };
        let stored = self.width * self.height * self.bands * self.meaning.kind.bytes();
        let many = (degrees / step.0.abs().max(step.1.abs())).floor() as usize;
        if stored <= self.kept || many < 2 || matches!(self.store, Store::Memory) {
            return Ok(None);
        }
        let (w, h) = (self.width.div_ceil(many), self.height.div_ceil(many));
        let bands = self.bands;
        let mut out = vec![f32::NAN; w * h * bands];
        let rows = out.par_chunks_mut(w * bands).enumerate();
        rows.map_init(
            || self.reader(),
            |reader, (y, row)| {
                let mut sums = vec![(0.0f64, 0u32); w * bands];
                let lines = y * self.height / h..(y + 1) * self.height / h;
                let all = lines.len();
                for line in lines {
                    for x in 0..w {
                        for col in x * self.width / w..(x + 1) * self.width / w {
                            for band in 0..bands {
                                let v = reader.get(col, line, band)?;
                                if !v.is_nan() {
                                    let s = &mut sums[x * bands + band];
                                    *s = (s.0 + f64::from(v), s.1 + 1);
                                }
                            }
                        }
                    }
                }
                for (i, (out, (sum, n))) in row.iter_mut().zip(&sums).enumerate() {
                    let x = i / bands;
                    let cols = (x + 1) * self.width / w - x * self.width / w;
                    if *n as usize * 2 >= cols * all {
                        *out = (sum / f64::from(*n)) as f32;
                    }
                }
                Ok(())
            },
        )
        .collect::<Result<()>>()?;
        let wide = |step: f64, n: usize, of: usize| step * n as f64 / of as f64;
        let steps = (wide(step.0, self.width, w), wide(step.1, self.height, h));
        let grid = Grid::Cylindrical {
            lon: lon + (steps.0 - step.0) / 2.0,
            lat: lat + (steps.1 - step.1) / 2.0,
            step: steps,
        };
        // What was read for it is not needed again.
        self.lock().blocks.clear();
        Self::from_memory(grid, w, h, &out).map(Some)
    }

    /// For one thread.
    pub fn reader(&self) -> Reader<'_> {
        Reader {
            raster: self,
            held: std::array::from_fn(|_| None),
        }
    }
}

fn line_bytes(p: &Plain, (width, _, bands): (usize, usize, usize), kind: Kind) -> Option<u64> {
    let bands = if p.order == Order::Bands { 1 } else { bands };
    (width as u64)
        .checked_mul(bands as u64)?
        .checked_mul(kind.bytes() as u64)?
        .checked_add(p.prefix)?
        .checked_add(p.suffix)
}

/// Again while the system says that it has no memory: under WSL a disk of
/// Windows answers so for a moment when the memory is in small pieces, and
/// hours of work are not to end with it.
pub(crate) fn patiently<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut wait = std::time::Duration::from_millis(20);
    loop {
        match f() {
            Err(e) if e.kind() == std::io::ErrorKind::OutOfMemory && wait.as_secs() < 30 => {
                std::thread::sleep(wait);
                wait *= 2;
            }
            done => return done,
        }
    }
}

pub(crate) fn read_at(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    patiently(|| read_once(file, buf, at))
}

fn read_once(file: &File, buf: &mut [u8], at: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, buf, at)
    }
    #[cfg(not(unix))]
    {
        use std::io::{Seek, SeekFrom};
        let mut f = file.try_clone()?;
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(buf)
    }
}

/// Blocks at hand without asking the cache.
const HELD: usize = 16;

/// Reads samples one by one.
pub struct Reader<'a> {
    raster: &'a Raster,
    held: [Option<(usize, Block)>; HELD],
}

impl Reader<'_> {
    pub fn raster(&self) -> &Raster {
        self.raster
    }

    /// The number at a column and a row, `NaN` where nothing is known.
    pub fn get(&mut self, col: usize, row: usize, band: usize) -> Result<f32> {
        let r = self.raster;
        ensure!(
            col < r.width && row < r.height && band < r.bands,
            "a sample outside of the image"
        );
        let (w, h) = r.block;
        let n = row / h * r.width.div_ceil(w) + col / w;
        let slot = &mut self.held[n % HELD];
        if slot.as_ref().is_none_or(|s| s.0 != n) {
            *slot = Some((n, r.block(n)?));
        }
        let Some(Ok(data)) = slot.as_ref().and_then(|s| s.1.get()) else {
            bail!("a block that is not there");
        };
        let m = &r.meaning;
        let at = ((row % h * w + col % w) * r.bands + band) * m.kind.bytes();
        let v = m.kind.value(&data[at..]);
        let known = v.abs() < ABSURD
            && v >= m.valid.0
            && v <= m.valid.1
            && !m.none.iter().any(|n| same(*n, v, m.kind));
        Ok(if known {
            (v * m.scale + m.offset) as f32
        } else {
            f32::NAN
        })
    }

    /// Where a column and a row beyond an edge are: on a map of the whole body
    /// the way goes on at the other side, also over the poles.
    fn fold(&self, col: i64, row: i64) -> Option<(usize, usize)> {
        let r = self.raster;
        let (w, h) = (r.width as i64, r.height as i64);
        let (mut col, mut row) = (col, row);
        if row < 0 || row >= h {
            let beyond = if row < 0 { -1 - row } else { 2 * h - 1 - row };
            if r.round && r.grid.pole_beyond(row < 0, r.height) {
                (row, col) = (beyond, col + w / 2);
            } else {
                row = row.clamp(0, h - 1);
            }
        }
        if r.round {
            col = col.rem_euclid(w);
        } else {
            col = col.clamp(0, w - 1);
        }
        (0..h)
            .contains(&row)
            .then_some((col as usize, row as usize))
    }

    /// Place in columns and rows, if the image reaches there.
    fn place(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        let r = self.raster;
        let (x, y) = r.grid.place(lon, lat)?;
        // Samples stand for squares: half a one beyond the last centre.
        let near = 0.5 + 1e-6;
        let inside = |v: f64, n: usize| v >= -near && v <= n as f64 - 1.0 + near;
        (inside(y, r.height) && (r.round || inside(x, r.width))).then_some((x, y))
    }

    /// Between the four samples around a place; all bands. `NaN` where less
    /// than half of them is known.
    pub fn sample(&mut self, lon: f64, lat: f64, out: &mut [f32]) -> Result<()> {
        out.fill(f32::NAN);
        let Some((x, y)) = self.place(lon, lat) else {
            return Ok(());
        };
        let (c, r) = (x.floor(), y.floor());
        let (fx, fy) = (x - c, y - r);
        let (c, r) = (c as i64, r as i64);
        let corners = [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ];
        for (band, out) in out.iter_mut().enumerate().take(self.raster.bands) {
            let (mut sum, mut known) = (0.0, 0.0);
            for (dc, dr, w) in corners {
                if w <= 0.0 {
                    continue;
                }
                let Some((col, row)) = self.fold(c + dc, r + dr) else {
                    continue;
                };
                let v = self.get(col, row, band)?;
                if !v.is_nan() {
                    sum += f64::from(v) * w;
                    known += w;
                }
            }
            if known >= 0.499_999 {
                *out = (sum / known) as f32;
            }
        }
        Ok(())
    }

    /// The nearest sample: numbers that are names, not measures.
    pub fn nearest(&mut self, lon: f64, lat: f64, out: &mut [f32]) -> Result<()> {
        out.fill(f32::NAN);
        let Some((x, y)) = self.place(lon, lat) else {
            return Ok(());
        };
        if let Some((col, row)) = self.fold(x.round() as i64, y.round() as i64) {
            for (band, out) in out.iter_mut().enumerate().take(self.raster.bands) {
                *out = self.get(col, row, band)?;
            }
        }
        Ok(())
    }
}

/// Labels write fillers of float32 in decimal, with all digits or fewer.
fn same(none: f64, v: f64, kind: Kind) -> bool {
    none == v || (kind == Kind::F32 && none as f32 == v as f32)
}
