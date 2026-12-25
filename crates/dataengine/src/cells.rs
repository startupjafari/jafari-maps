//! Numbers by the cells of H3, packed: the people of the whole globe by cells
//! of 400 m are tens of millions, a hundred times more than a source of
//! objects may have, and as polygons they would take gigabytes.
//!
//! A version is kept as every other one, as items. An item is a block: the
//! cells of one parent of the resolution [`BLOCK`] in the order of their
//! indexes. So versions, a rollback, packages and differences between them
//! work as for tiles, and an answer reads only the blocks it needs. Sums of
//! coarse cells are made once for a version and stay in memory, see
//! [`Overview`]. The body of a block:
//!
//! - a byte with [`FORM`], one with the resolution, one with the decimals of
//!   the numbers, 0 or 3;
//! - how many cells there are;
//! - for each cell how far its place in the block is from the one before
//!   ([`Cell::place_in`]) and its number.
//!
//! Numbers are LEB128. One content has one body: a digest compares contents.

use crate::definition::{Cells, Definition};
use crate::formats::{FormatError, gpkg};
use crate::model::{Object, Shape};
use crate::quality::{Dropped, bounds, count};
use crate::store::items::{self, Item, Items};
use crate::{Place, Query};
use hexgrid::Cell;
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Resolution of the parents: 13 000 of them are inhabited.
pub const BLOCK: u8 = 3;
/// The finest resolution whose sums stay in memory.
pub const TOP: u8 = 5;
/// Coarser ones are few enough to be objects; a block of finer ones would
/// have more than a hundred thousand cells.
pub const RESOLUTIONS: std::ops::RangeInclusive<u8> = 6..=8;

const FORM: u8 = 1;
/// Numbers are kept in thousandths while they are read.
const PARTS: u64 = 1000;
const MOST: f64 = 1e10;
/// The land of the globe has 200 million cells of 400 m, and people live in
/// 36 million of them. 16 bytes each in memory while they are sorted.
const MAX_CELLS: usize = 60_000_000;
pub const MAX_FILE: u64 = 6_000_000_000;
/// A file of 36 million outlines has 8 GB.
const MAX_UNPACKED: u64 = 24_000_000_000;
/// To unpack and to read.
const TIME: Duration = Duration::from_secs(3600);
/// Cells of a window on the map: it draws no more outlines.
const SHOWN: usize = 600;

#[cfg(test)]
mod tests;

/// One value of a block: the cell and its number in thousandths.
type Part = (Cell, u64);

fn put(out: &mut Vec<u8>, mut n: u64) {
    while n > 127 {
        out.push(n as u8 | 128);
        n >>= 7;
    }
    out.push(n as u8);
}

/// Only the shortest form of a number.
fn take(from: &mut &[u8]) -> Option<u64> {
    let mut n = 0u64;
    for shift in (0..63).step_by(7) {
        let (b, rest) = from.split_first()?;
        *from = rest;
        n |= u64::from(b & 127) << shift;
        if b & 128 == 0 {
            return (*b != 0 || shift == 0).then_some(n);
        }
    }
    None
}

/// `parts` are of one parent and ascend.
fn encode(resolution: u8, parts: &[Part]) -> Vec<u8> {
    let whole = parts.iter().all(|p| p.1.is_multiple_of(PARTS));
    let mut out = vec![FORM, resolution, if whole { 0 } else { 3 }];
    put(&mut out, parts.len() as u64);
    let mut before = 0;
    for (c, n) in parts {
        let place = c.place_in(BLOCK);
        put(&mut out, place - before);
        put(&mut out, if whole { n / PARTS } else { *n });
        before = place;
    }
    out
}

/// `None`: this is not what [`encode`] makes.
fn decode(block: Cell, resolution: u8, body: &[u8], each: &mut dyn FnMut(Part)) -> Option<u64> {
    let (head, mut rest) = body.split_at_checked(3)?;
    let unit = match head {
        [FORM, r, 0] if *r == resolution => PARTS,
        [FORM, r, 3] if *r == resolution => 1,
        _ => return None,
    };
    let n = take(&mut rest)?;
    if n == 0 || n > block.children_count(resolution) {
        return None;
    }
    let (mut place, mut whole) = (0, true);
    for i in 0..n {
        let step = take(&mut rest)?;
        if i > 0 && step == 0 {
            return None;
        }
        place = step.checked_add(place)?;
        let cell = block.part_at(resolution, place)?;
        let value = take(&mut rest)?.checked_mul(unit)?;
        if value == 0 || value > MOST as u64 * PARTS {
            return None;
        }
        whole &= value.is_multiple_of(PARTS);
        each((cell, value));
    }
    // Whole numbers have no decimals.
    (rest.is_empty() && whole == (unit == PARTS)).then_some(n)
}

fn number(thousandths: u64) -> f64 {
    thousandths as f64 / PARTS as f64
}

/// Around everything that may be in a block: its cells reach over its edge.
fn around(block: Cell) -> [f64; 4] {
    let far = 1.8 * hexgrid::side(BLOCK).to_degrees();
    let at = block.center();
    let (lon, lat) = (at.lon_deg(), at.lat_deg());
    let (s, n) = ((lat - far).max(-90.0), (lat + far).min(90.0));
    let aside = far / s.abs().max(n.abs()).to_radians().cos().max(1e-9);
    let (w, e) = (lon - aside, lon + aside);
    if w < -180.0 || e > 180.0 {
        [-180.0, s, 180.0, n]
    } else {
        [w, s, e, n]
    }
}

fn item(block: Cell, cells: u64, body: Vec<u8>) -> Item {
    Item {
        id: block.to_string(),
        category: None,
        until: None,
        bounds: around(block),
        names: cells.to_string(),
        body,
    }
}

/// A block of a package, if it is one of this source.
pub fn checked(d: &Definition, id: &str, body: Vec<u8>) -> Option<Item> {
    let block = Cell::parse(id).filter(|c| c.resolution() == BLOCK && c.to_string() == id)?;
    let cells = decode(block, d.cells.as_ref()?.resolution, &body, &mut |_| {})?;
    Some(item(block, cells, body))
}

/// The cells of a block and their numbers in the order of their indexes.
pub fn read(block: Cell, resolution: u8, body: &[u8]) -> Option<Vec<(Cell, f64)>> {
    let mut out = Vec::new();
    decode(block, resolution, body, &mut |(c, n)| {
        out.push((c, number(n)));
    })?;
    Some(out)
}

// ------------------------------------------------------------- from a file --

/// Reads from a stranger, so every byte is counted.
struct Watched<R> {
    inner: R,
    left: u64,
    until: Instant,
}

impl<R: Read> Read for Watched<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = self.inner.read(buf)?;
        let over = n as u64 > self.left || Instant::now() > self.until;
        if over || crate::net::cancelled() {
            return Err(std::io::ErrorKind::FileTooLarge.into());
        }
        self.left -= n as u64;
        Ok(n)
    }
}

/// Whether the file is packed with gzip.
pub fn is_packed(file: &mut File) -> std::io::Result<bool> {
    let mut head = [0; 2];
    file.seek(SeekFrom::Start(0))?;
    let n = file.read(&mut head)?;
    file.seek(SeekFrom::Start(0))?;
    Ok(n == 2 && head == [0x1f, 0x8b])
}

/// SQLite needs the whole file on the disk.
pub fn unpack(from: &mut File, to: &mut File) -> Result<(), FormatError> {
    let packed = std::io::BufReader::with_capacity(1 << 18, from);
    let mut all = Watched {
        inner: flate2::bufread::MultiGzDecoder::new(packed),
        left: MAX_UNPACKED,
        until: Instant::now() + TIME,
    };
    let mut buf = vec![0; 1 << 18];
    loop {
        let n = match all.read(&mut buf) {
            Ok(0) => return to.flush().map_err(FormatError::from_disk),
            Ok(n) => n,
            Err(_) if crate::net::cancelled() => return Err(FormatError::Cancelled),
            Err(e) if e.kind() == std::io::ErrorKind::FileTooLarge => {
                return Err(FormatError::TooLarge);
            }
            Err(_) => {
                return Err(FormatError::Syntax {
                    format: "gzip",
                    at: 0,
                });
            }
        };
        to.write_all(&buf[..n]).map_err(FormatError::from_disk)?;
    }
}

/// The blocks of a GeoPackage on the disk and how many cells they have.
pub fn pack(
    d: &Definition,
    c: &Cells,
    file: &Path,
    read: &mut u64,
    dropped: &mut Dropped,
) -> Result<(Vec<Item>, u64), FormatError> {
    let mapping = |what: &str| FormatError::Mapping(what.into());
    let id = d.mapping.id.as_deref().ok_or_else(|| mapping("id"))?;
    let value = c.path(d).ok_or_else(|| mapping("value"))?;
    let whole = d.bbox == [-180.0, -90.0, 180.0, 90.0];
    let mut all: Vec<(Cell, u64)> = Vec::new();
    let (mut bad_id, mut bad, mut empty, mut outside) = (0, 0, 0, 0);
    let layer = d.mapping.records.as_deref();
    let until = Instant::now() + TIME;
    gpkg::pairs(file, layer, [id, value], until, &mut |cell, n| {
        *read += 1;
        let cell = cell.filter(|c: &Cell| c.resolution() == c_resolution(d));
        let Some(cell) = cell else {
            bad_id += 1;
            return Ok(());
        };
        let Some(n) = n.filter(|n| (0.0..=MOST).contains(n)) else {
            bad += 1;
            return Ok(());
        };
        let n = (n * PARTS as f64).round() as u64;
        if n == 0 {
            empty += 1;
            return Ok(());
        }
        if !whole {
            let at = cell.center();
            let (lon, lat) = (at.lon_deg(), at.lat_deg());
            let [w, s, e, n] = d.bbox;
            if !(w..=e).contains(&lon) || !(s..=n).contains(&lat) {
                outside += 1;
                return Ok(());
            }
        }
        if all.len() == MAX_CELLS {
            return Err(FormatError::TooManyRecords);
        }
        all.push((cell, n));
        Ok(())
    })?;
    // Of a cell that is there twice the larger number stays, whatever the
    // order in the file is.
    all.sort_unstable_by_key(|(c, n)| (*c, std::cmp::Reverse(*n)));
    let before = all.len();
    all.dedup_by_key(|p| p.0);
    for (why, n) in [
        ("bad_id", bad_id),
        ("bad_props", bad),
        ("empty", empty),
        ("outside", outside),
        ("duplicate", (before - all.len()) as u64),
    ] {
        count(dropped, why, n);
    }
    let blocks = all.chunk_by(|a, b| a.0.parent(BLOCK) == b.0.parent(BLOCK));
    let one = |parts: &[Part]| {
        let block = parts[0].0.parent(BLOCK)?;
        Some(item(block, parts.len() as u64, encode(c.resolution, parts)))
    };
    Ok((blocks.filter_map(one).collect(), all.len() as u64))
}

fn c_resolution(d: &Definition) -> u8 {
    d.cells.as_ref().map_or(0, |c| c.resolution)
}

// ---------------------------------------------------------------- in memory --

/// Of a coarse cell: how many live there, in how many of the finest cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sum {
    pub cell: Cell,
    pub people: f64,
    pub cells: u32,
}

/// Sums of a version by the cells of the resolutions up to [`TOP`]: 10 MB for
/// the globe.
#[derive(Debug, Default)]
pub struct Overview {
    /// Of the cells in the blocks.
    pub resolution: u8,
    /// By resolution, in the order of the indexes.
    levels: [Vec<Sum>; TOP as usize + 1],
    pub cells: u64,
    /// The finest cells by category.
    pub by: BTreeMap<String, u64>,
}

/// In the order of the indexes.
pub fn find(all: &[Sum], cell: Cell) -> Option<&Sum> {
    let i = all.binary_search_by_key(&cell, |s| s.cell).ok()?;
    Some(&all[i])
}

/// Adds up what ascends by coarser cells.
pub fn sums(parts: impl IntoIterator<Item = Sum>, resolution: u8) -> Vec<Sum> {
    let mut out: Vec<Sum> = Vec::new();
    for s in parts {
        let Some(cell) = s.cell.parent(resolution) else {
            continue;
        };
        match out.last_mut() {
            Some(l) if l.cell == cell => {
                l.people += s.people;
                l.cells += s.cells;
            }
            _ => out.push(Sum { cell, ..s }),
        }
    }
    out
}

impl Overview {
    /// Of a coarse resolution; nothing for one above [`TOP`].
    pub fn level(&self, resolution: u8) -> &[Sum] {
        self.levels.get(usize::from(resolution)).map_or(&[], |l| l)
    }

    /// Reads the whole version, in several threads: somebody waits for it.
    pub(crate) fn of(d: &Definition, items: &Items, version: u64) -> crate::Result<Self> {
        let rows = items.read(items::rows)?;
        let n = std::thread::available_parallelism().map_or(1, |n| n.get().min(4)) as i64;
        let step = (rows.end - rows.start) / n + 1;
        let parts = std::thread::scope(|s| {
            let part = |i| {
                let from = rows.start + i * step;
                s.spawn(move || Self::part(d, items, version, from..from + step))
            };
            let all: Vec<_> = (0..n).map(part).collect();
            let join = |t: std::thread::ScopedJoinHandle<'_, _>| {
                t.join()
                    .unwrap_or_else(|_| Err(anyhow::anyhow!("a thread has panicked").into()))
            };
            all.into_iter().map(join).collect::<crate::Result<Vec<_>>>()
        })?;
        let mut top = Vec::with_capacity(parts.iter().map(|p| p.0.len()).sum());
        let (mut cells, mut by) = (0, BTreeMap::new());
        for (mut sums, n, counts) in parts {
            top.append(&mut sums);
            cells += n;
            for (id, n) in counts {
                *by.entry(id).or_default() += n;
            }
        }
        top.sort_unstable_by_key(|s: &Sum| s.cell);
        let mut levels: [Vec<Sum>; TOP as usize + 1] = Default::default();
        for r in 0..TOP {
            levels[usize::from(r)] = sums(top.iter().copied(), r);
        }
        levels[usize::from(TOP)] = top;
        Ok(Self {
            resolution: c_resolution(d),
            levels,
            cells,
            by,
        })
    }

    /// Of some rows: sums of the resolution [`TOP`], how many cells there are
    /// and how many of each category.
    fn part(
        d: &Definition,
        items: &Items,
        version: u64,
        rows: std::ops::Range<i64>,
    ) -> crate::Result<(Vec<Sum>, u64, BTreeMap<String, u64>)> {
        let resolution = c_resolution(d);
        let steps = d.mapping.classes.as_ref().map_or(&[][..], |c| &c.steps);
        let bounds: Vec<u64> = steps
            .iter()
            .map(|s| (s.0.max(0.0) * PARTS as f64) as u64)
            .collect();
        let mut counts = vec![0u64; steps.len() + 1];
        let mut top: Vec<Sum> = Vec::new();
        let mut cells = 0;
        let mut each = |id: &str, body: &[u8]| {
            let damaged = || anyhow::anyhow!("a damaged block {id} of {}", d.id);
            let block = Cell::parse(id).ok_or_else(damaged)?;
            // Whole numbers: thousandths of tens of millions fit.
            let (mut last, mut people, mut n) = (u64::MAX, 0u64, 0u32);
            let mut parts: Vec<Sum> = Vec::new();
            let mut close = |place: u64, people: u64, cells: u32| {
                parts.extend(block.part_at(TOP, place).map(|cell| Sum {
                    cell,
                    people: number(people),
                    cells,
                }));
            };
            let down = 3 * u32::from(resolution - TOP);
            let read = decode(block, resolution, body, &mut |(c, v)| {
                let place = c.place_in(BLOCK) >> down;
                if place != last {
                    if n > 0 {
                        close(last, people, n);
                    }
                    (last, people, n) = (place, 0, 0);
                }
                people += v;
                n += 1;
                counts[bounds.partition_point(|b| *b <= v)] += 1;
            });
            cells += read.ok_or_else(damaged)?;
            close(last, people, n);
            top.append(&mut parts);
            Ok(())
        };
        items.read(|c| items::each(c, version, rows, &mut each))?;
        let named = steps.iter().map(|s| s.1.clone()).zip(counts.split_off(1));
        Ok((top, cells, named.filter(|n| n.1 > 0).collect()))
    }
}

/// A version of a source of cells to count with.
#[derive(Clone)]
pub struct Counted {
    pub(crate) items: Arc<Items>,
    pub(crate) version: u64,
    pub overview: Arc<Overview>,
}

impl Counted {
    /// The finest cells of a parent of the resolution [`BLOCK`]; empty: it has
    /// none.
    pub fn block(&self, block: Cell) -> crate::Result<Vec<(Cell, f64)>> {
        let resolution = self.overview.resolution;
        if find(self.overview.level(BLOCK), block).is_none() {
            return Ok(Vec::new());
        }
        let id = block.to_string();
        let body = self.items.read(|c| items::body(c, self.version, &id))?;
        // Forgotten meanwhile: many versions came while somebody counted.
        let body = body.ok_or(crate::Error::NotFound)?;
        let read = read(block, resolution, &body);
        Ok(read.ok_or_else(|| anyhow::anyhow!("a damaged block {block}"))?)
    }

    fn people(&self, cell: Cell, last: &mut Option<Block>) -> crate::Result<f64> {
        let r = cell.resolution();
        if r <= TOP {
            return Ok(find(self.overview.level(r), cell).map_or(0.0, |s| s.people));
        }
        let Some(block) = cell.parent(BLOCK).filter(|_| r <= self.overview.resolution) else {
            return Ok(0.0);
        };
        if last.as_ref().is_none_or(|l| l.0 != block) {
            *last = Some((block, self.block(block)?));
        }
        let parts = last.as_ref().map_or(&[][..], |l| &l.1);
        // The parts of a cell stand together.
        let from = parts.partition_point(|p| p.0.parent(r) < Some(cell));
        let own = parts[from..].iter();
        let own = own.take_while(|p| p.0.parent(r) == Some(cell));
        Ok(own.map(|p| p.1).sum())
    }

    /// Cells of a window for a map: as fine as it can show them.
    pub(crate) fn places(&self, d: &Definition, q: &Query) -> crate::Result<Vec<Place>> {
        let words = q.text.as_deref().unwrap_or_default();
        if !words.trim().is_empty() {
            return Ok(Vec::new()); // they have no names
        }
        let [w, s, e, n] = q.bbox.unwrap_or([-180.0, -90.0, 180.0, 90.0]);
        if ![w, s, e, n].iter().all(|v| v.is_finite()) {
            return Err(crate::Error::Invalid("bbox".into()));
        }
        let window = [w.max(-180.0), s.max(-90.0), e.min(180.0), n.min(90.0)];
        if window[0] > window[2] || window[1] > window[3] {
            return Ok(Vec::new());
        }
        let cells = (0..=self.overview.resolution).rev().find_map(|r| {
            // Most do not fit by far, and that is known at once.
            let high = window[3].to_radians().sin() - window[1].to_radians().sin();
            let share = (window[2] - window[0]) / 360.0 * high / 2.0;
            let likely = share * hexgrid::count(r) as f64 <= SHOWN as f64;
            likely.then(|| hexgrid::cover(window, r, SHOWN)).flatten()
        });
        let mut last = None;
        let mut out = Vec::new();
        for c in cells.unwrap_or_default() {
            let people = self.people(c, &mut last)?;
            let category = category(d, people);
            let asked = q.categories.is_empty()
                || category.is_some_and(|c| q.categories.iter().any(|q| q == c));
            if people <= 0.0 || !asked {
                continue;
            }
            // Of a cell over the 180th meridian the side that is in the window.
            let sides = outline(c);
            let of = sides
                .iter()
                .map(|ring| bounds(&Shape::Polygon(vec![ring.clone()])));
            let inside = |b: &[f64; 4]| crate::quality::touches(b, &window);
            let wide = |b: &[f64; 4]| b[2] - b[0];
            let best = of.max_by(|a, b| {
                let by = inside(a).cmp(&inside(b));
                by.then(wide(a).total_cmp(&wide(b)))
            });
            out.extend(best.map(|bounds| Place {
                row: 0,
                id: c.to_string().into(),
                bounds,
                category: category.map(Into::into),
            }));
        }
        Ok(out)
    }

    /// Cells of one another's neighbourhood are read together.
    pub(crate) fn objects<'a>(
        &self,
        d: &Definition,
        ids: impl Iterator<Item = &'a str>,
    ) -> crate::Result<Vec<Option<Object>>> {
        let mut last = None;
        let mut one = |id: &str| {
            let Some(cell) = Cell::parse(id).filter(|c| c.to_string() == id) else {
                return Ok(None);
            };
            let people = self.people(cell, &mut last)?;
            Ok((people > 0.0).then(|| object(d, cell, people)))
        };
        ids.map(&mut one).collect()
    }
}

/// A parent and the finest cells in it.
type Block = (Cell, Vec<(Cell, f64)>);

fn category(d: &Definition, n: f64) -> Option<&str> {
    let steps = &d.mapping.classes.as_ref()?.steps;
    let reached = steps.iter().take_while(|s| n >= s.0).last();
    reached.map(|s| s.1.as_str())
}

fn object(d: &Definition, cell: Cell, people: f64) -> Object {
    let mut sides: Vec<_> = outline(cell).into_iter().map(|r| vec![r]).collect();
    let geometry = match sides.len() {
        1 => Shape::Polygon(sides.swap_remove(0)),
        _ => Shape::MultiPolygon(sides),
    };
    let value = d.cells.as_ref().map(|c| c.value.clone());
    let people = if people.fract() == 0.0 {
        serde_json::json!(people as u64)
    } else {
        serde_json::json!(people)
    };
    Object {
        id: cell.to_string(),
        geometry,
        names: Default::default(),
        category: category(d, people.as_f64().unwrap_or(0.0)).map(Into::into),
        observed: None,
        until: None,
        props: value.into_iter().map(|v| (v, people.clone())).collect(),
    }
}

/// The closed ring of a cell, or two on both sides of the 180th meridian.
fn outline(cell: Cell) -> Vec<Vec<[f64; 2]>> {
    let ring = cell.boundary().ring();
    let mut out = Vec::new();
    for turn in [0.0, -360.0, 360.0] {
        // What is within the map after so many turns.
        let moved = ring.iter().map(|p| [p[0] + turn, p[1]]).collect();
        let mut side = cut(cut(moved, -180.0, 1.0), 180.0, -1.0);
        side.dedup();
        let wide = side.iter().map(|p| p[0]);
        let wide = wide.clone().fold(f64::MIN, f64::max) - wide.fold(f64::MAX, f64::min);
        if side.len() > 2 && wide > 1e-7 {
            side.push(side[0]);
            out.push(side);
        }
    }
    out
}

/// The part of a ring east (`side` is 1) or west (−1) of a meridian:
/// Sutherland and Hodgman, "Reentrant polygon clipping", 1974.
fn cut(ring: Vec<[f64; 2]>, at: f64, side: f64) -> Vec<[f64; 2]> {
    let mut out = Vec::with_capacity(ring.len() + 2);
    for (i, p) in ring.iter().enumerate() {
        let q = ring[(i + 1) % ring.len()];
        let (a, b) = ((p[0] - at) * side, (q[0] - at) * side);
        if a >= 0.0 {
            out.push(*p);
        }
        if (a >= 0.0) != (b >= 0.0) {
            let t = a / (a - b);
            out.push([at, p[1] + (q[1] - p[1]) * t]);
        }
    }
    out
}
