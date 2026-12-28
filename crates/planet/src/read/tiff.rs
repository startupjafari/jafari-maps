//! TIFF 6.0 and BigTIFF in strips or tiles, with the predictors of Adobe
//! Technical Note 3 and the georeference of OGC 19-008r4 on a sphere.

use super::label::sphere;
use super::{Grid, Kind, Meaning, Order, Plain, Raster, read_at};
use anyhow::{Context, Result, bail, ensure};
use geocore::Body;
use std::fs::File;
use std::path::Path;

/// Values of one tag: the tables of the largest mosaics have millions.
const MAX_VALUES: u64 = 1 << 23;
const MAX_ENTRIES: u64 = 4096;

mod tag {
    pub const WIDTH: u16 = 256;
    pub const HEIGHT: u16 = 257;
    pub const BITS: u16 = 258;
    pub const COMPRESSION: u16 = 259;
    pub const STRIPS: u16 = 273;
    pub const CHANNELS: u16 = 277;
    pub const ROWS: u16 = 278;
    pub const STRIP_BYTES: u16 = 279;
    pub const PLANAR: u16 = 284;
    pub const PREDICTOR: u16 = 317;
    pub const TILE_WIDTH: u16 = 322;
    pub const TILE_HEIGHT: u16 = 323;
    pub const TILES: u16 = 324;
    pub const TILE_BYTES: u16 = 325;
    pub const FORMAT: u16 = 339;
    pub const PIXEL_SCALE: u16 = 33550;
    pub const TIE_POINT: u16 = 33922;
    pub const TRANSFORM: u16 = 34264;
    pub const GEO_KEYS: u16 = 34735;
    pub const GEO_DOUBLES: u16 = 34736;
    pub const GDAL: u16 = 42112;
    pub const NODATA: u16 = 42113;
}

enum Values {
    Whole(Vec<u64>),
    Real(Vec<f64>),
    Text(String),
}

struct Directory {
    big_endian: bool,
    entries: Vec<(u16, Values)>,
}

impl Directory {
    fn read(file: &File, len: u64) -> Result<Self> {
        let get = |at: u64, n: u64| -> Result<Vec<u8>> {
            ensure!(
                at.checked_add(n).is_some_and(|end| end <= len),
                "a part of the TIFF is outside of the file"
            );
            let mut d = vec![0; n as usize];
            read_at(file, &mut d, at)?;
            Ok(d)
        };
        let head = get(0, 8)?;
        let big = head[..2] == *b"MM";
        let num = |d: &[u8]| {
            let add = |n: u64, b: &u8| n << 8 | u64::from(*b);
            if big {
                d.iter().fold(0, add)
            } else {
                d.iter().rev().fold(0, add)
            }
        };
        // Sizes of: the count of entries, an entry, a place inside of it.
        let (at, count, entry, word) = match num(&head[2..4]) {
            42 => (num(&head[4..8]), 2, 12, 4),
            43 => {
                ensure!(num(&head[4..6]) == 8, "a BigTIFF of another kind");
                (num(&get(8, 8)?), 8, 20, 8)
            }
            _ => bail!("not a TIFF file"),
        };
        let n = num(&get(at, count)?);
        ensure!(n <= MAX_ENTRIES, "the directory of the TIFF");
        let table = get(at.saturating_add(count), n * entry)?;
        let mut entries: Vec<(u16, Values)> = Vec::new();
        for e in table.chunks_exact(entry as usize) {
            let (tag, kind) = (num(&e[..2]) as u16, num(&e[2..4]));
            let used = tag >= 33550
                || matches!(tag, 256..=259 | 273 | 277..=279 | 284 | 317)
                || matches!(tag, 322..=325 | 339);
            let word = word as usize;
            let n = num(&e[4..4 + word]);
            let size = match kind {
                _ if !used || entries.iter().any(|e| e.0 == tag) => continue,
                1 | 2 | 6 | 7 => 1,
                3 | 8 => 2,
                4 | 9 | 11 => 4,
                5 | 10 | 12 | 16 | 17 | 18 => 8,
                _ => continue,
            };
            ensure!(n <= MAX_VALUES, "a very long tag of the TIFF");
            let d = if n * size <= word as u64 {
                e[4 + word..4 + word + (n * size) as usize].to_vec()
            } else {
                get(num(&e[4 + word..4 + 2 * word]), n * size)?
            };
            let parts = d.chunks_exact(size as usize).map(num);
            let values = match kind {
                12 => Values::Real(parts.map(f64::from_bits).collect()),
                11 => Values::Real(parts.map(|v| f32::from_bits(v as u32).into()).collect()),
                2 => Values::Text(
                    String::from_utf8_lossy(&d)
                        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
                        .to_owned(),
                ),
                _ => Values::Whole(parts.collect()),
            };
            entries.push((tag, values));
        }
        Ok(Self {
            big_endian: big,
            entries,
        })
    }

    fn find(&self, tag: u16) -> Option<&Values> {
        self.entries.iter().find(|e| e.0 == tag).map(|e| &e.1)
    }

    fn whole(&self, tag: u16) -> &[u64] {
        match self.find(tag) {
            Some(Values::Whole(v)) => v,
            _ => &[],
        }
    }

    fn real(&self, tag: u16) -> &[f64] {
        match self.find(tag) {
            Some(Values::Real(v)) => v,
            _ => &[],
        }
    }

    fn text(&self, tag: u16) -> Option<&str> {
        match self.find(tag) {
            Some(Values::Text(v)) => Some(v),
            _ => None,
        }
    }

    fn one(&self, tag: u16) -> Option<u64> {
        self.whole(tag).first().copied()
    }

    fn size(&self, tag: u16) -> Result<usize> {
        let v = self.one(tag).and_then(|v| usize::try_from(v).ok());
        v.filter(|v| (1..=super::MAX_SIDE).contains(v))
            .with_context(|| format!("tag {tag} of the TIFF"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Packing {
    None,
    Lzw,
    Deflate,
    PackBits,
}

/// Strips or tiles that have to be unpacked.
pub(super) struct Blocks {
    file: File,
    kind: Kind,
    big_endian: bool,
    packing: Packing,
    predictor: u64,
    /// Columns and rows of a block.
    size: (usize, usize),
    /// Rows of the image: the last strip ends with it.
    height: usize,
    strips: bool,
    bands: usize,
    /// Every band has blocks of its own.
    apart: bool,
    places: Vec<(u64, u64)>,
    /// A sample of a block that the file has left out.
    none: Vec<u8>,
}

impl Blocks {
    /// All bands of a pixel together, the lowest byte first.
    pub(super) fn read(&self, n: usize) -> Result<Vec<u8>> {
        if !self.apart {
            return self.one(n, self.bands);
        }
        let each = self.places.len() / self.bands;
        let size = self.kind.bytes();
        let mut out = vec![0; self.size.0 * self.size.1 * self.bands * size];
        for band in 0..self.bands {
            let part = self.one(band * each + n, 1)?;
            for (i, v) in part.chunks_exact(size).enumerate() {
                let to = (i * self.bands + band) * size;
                out[to..to + size].copy_from_slice(v);
            }
        }
        Ok(out)
    }

    fn one(&self, n: usize, bands: usize) -> Result<Vec<u8>> {
        let (at, len) = *self.places.get(n).context("no such block")?;
        let size = self.kind.bytes();
        let line = self.size.0 * bands * size;
        let whole = line * self.size.1;
        if len == 0 {
            return Ok(self.none.repeat(whole / size));
        }
        let rows = if self.strips {
            let across = n % self.height.div_ceil(self.size.1);
            (self.height - across * self.size.1).min(self.size.1)
        } else {
            self.size.1
        };
        ensure!(len as usize <= whole * 2 + 1024, "the size of a block");
        let mut stored = vec![0; len as usize];
        read_at(&self.file, &mut stored, at)?;
        let mut raw = match self.packing {
            Packing::None => stored,
            Packing::Deflate => {
                let mut raw = Vec::new();
                let unpack = flate2::read::ZlibDecoder::new(&stored[..]);
                std::io::Read::read_to_end(
                    &mut std::io::Read::take(unpack, whole as u64),
                    &mut raw,
                )
                .context("a compressed block")?;
                raw
            }
            Packing::Lzw => lzw(&stored, whole)?,
            Packing::PackBits => pack_bits(&stored, whole)?,
        };
        ensure!(raw.len() >= line * rows, "a block is not whole");
        raw.resize(whole, 0);
        for line in raw.chunks_exact_mut(line) {
            match self.predictor {
                3 => floats(line, bands, size),
                p => {
                    if self.big_endian && size > 1 {
                        line.chunks_exact_mut(size).for_each(<[u8]>::reverse);
                    }
                    if p == 2 {
                        differences(line, bands, size);
                    }
                }
            }
        }
        Ok(raw)
    }
}

/// Bytes are differences along the line, which holds first all the highest
/// bytes, then the next ones, down to the lowest.
fn floats(line: &mut [u8], bands: usize, size: usize) {
    for i in bands..line.len() {
        line[i] = line[i].wrapping_add(line[i - bands]);
    }
    let from = line.to_vec();
    let n = line.len() / size;
    for (i, v) in line.chunks_exact_mut(size).enumerate() {
        for (b, v) in v.iter_mut().rev().enumerate() {
            *v = from[b * n + i];
        }
    }
}

/// Differences to the same band of the pixel before.
fn differences(line: &mut [u8], bands: usize, size: usize) {
    for i in bands * size..line.len() {
        if i % size != 0 {
            continue;
        }
        let mut carry = 0;
        for b in i..i + size {
            let sum = u16::from(line[b]) + u16::from(line[b - bands * size]) + carry;
            line[b] = sum as u8;
            carry = sum >> 8;
        }
    }
}

fn lzw(d: &[u8], most: usize) -> Result<Vec<u8>> {
    let mut decoder = weezl::decode::Decoder::with_tiff_size_switch(weezl::BitOrder::Msb, 8);
    let mut out = vec![0; most];
    let (mut read, mut written) = (0, 0);
    while written < most {
        let r = decoder.decode_bytes(&d[read..], &mut out[written..]);
        read += r.consumed_in;
        written += r.consumed_out;
        match r.status {
            Ok(weezl::LzwStatus::Ok) if r.consumed_in + r.consumed_out > 0 => {}
            Ok(_) => break,
            Err(_) => bail!("a compressed block"),
        }
    }
    out.truncate(written);
    Ok(out)
}

fn pack_bits(d: &[u8], most: usize) -> Result<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0);
    while at < d.len() && out.len() < most {
        let n = d[at] as i8;
        at += 1;
        if n >= 0 {
            let part = d
                .get(at..at + n as usize + 1)
                .context("a compressed block")?;
            out.extend_from_slice(part);
            at += part.len();
        } else if n != -128 {
            let v = *d.get(at).context("a compressed block")?;
            out.resize(out.len() + 1 + usize::from(n.unsigned_abs()), v);
            at += 1;
        }
    }
    out.truncate(most);
    Ok(out)
}

struct Keys<'a> {
    keys: &'a [u64],
    doubles: &'a [f64],
}

impl Keys<'_> {
    fn entry(&self, id: u64) -> Option<&[u64; 4]> {
        self.keys
            .as_chunks::<4>()
            .0
            .iter()
            .skip(1)
            .find(|k| k[0] == id)
    }

    fn short(&self, id: u64) -> Option<u64> {
        self.entry(id).filter(|k| k[1] == 0).map(|k| k[3])
    }

    fn double(&self, id: u64) -> Option<f64> {
        let k = self
            .entry(id)
            .filter(|k| k[1] == u64::from(tag::GEO_DOUBLES))?;
        self.doubles.get(usize::try_from(k[3]).ok()?).copied()
    }

    /// The first of several keys that programs use for the same.
    fn any(&self, ids: &[u64]) -> f64 {
        ids.iter().find_map(|i| self.double(*i)).unwrap_or(0.0)
    }
}

fn georeference(d: &Directory, body: &Body) -> Result<Grid> {
    let keys = Keys {
        keys: d.whole(tag::GEO_KEYS),
        doubles: d.real(tag::GEO_DOUBLES),
    };
    ensure!(
        !keys.keys.is_empty(),
        "the picture does not say where it is"
    );
    // Place of the corner of the first pixel and the steps.
    let (scale, tie, whole) = (
        d.real(tag::PIXEL_SCALE),
        d.real(tag::TIE_POINT),
        d.real(tag::TRANSFORM),
    );
    let (mut at, step) = if scale.len() >= 2 && tie.len() == 6 {
        let at = (tie[3] - tie[0] * scale[0], tie[4] + tie[1] * scale[1]);
        (at, (scale[0], -scale[1]))
    } else if whole.len() == 16 {
        ensure!(whole[1] == 0.0 && whole[4] == 0.0, "a turned picture");
        ((whole[3], whole[7]), (whole[0], whole[5]))
    } else {
        bail!("the picture does not say where it is");
    };
    // "Pixel is area", the default, ties the corner of a pixel.
    if keys.short(1025) != Some(2) {
        at = (at.0 + step.0 / 2.0, at.1 + step.1 / 2.0);
    }
    let radii: Vec<f64> = [2057, 2058]
        .iter()
        .filter_map(|k| keys.double(*k))
        .collect();
    // A code of a system of the Earth.
    ensure!(
        !matches!(keys.short(2048), Some(4001..=4999)),
        "the picture is on the Earth"
    );
    let radius = sphere(&radii, body)?;
    match keys.short(1024) {
        Some(2) => Ok(Grid::Cylindrical {
            lon: at.0,
            lat: at.1,
            step,
        }),
        Some(1) => {
            let unit = match keys.short(3076) {
                None | Some(9001) => 1.0,
                Some(9036) => 1000.0,
                _ => keys.double(3077).context("the unit of length")?,
            };
            let (at, step) = ((at.0 * unit, at.1 * unit), (step.0 * unit, step.1 * unit));
            let (east, north) = (keys.any(&[3082, 3084, 3086]), keys.any(&[3083, 3085, 3087]));
            let at = (at.0 - east * unit, at.1 - north * unit);
            match keys.short(3075) {
                Some(17) => {
                    let along = radius.to_radians();
                    let across = along * keys.any(&[3078]).to_radians().cos();
                    ensure!(across > 0.0, "the standard parallel");
                    Ok(Grid::Cylindrical {
                        lon: keys.any(&[3088, 3080, 3084]) + at.0 / across,
                        lat: keys.any(&[3089, 3081]) + at.1 / along,
                        step: (step.0 / across, step.1 / along),
                    })
                }
                Some(15) => {
                    let lat = keys.any(&[3081, 3078]);
                    ensure!(lat != 0.0, "a map around no pole");
                    let k = keys.double(3092).filter(|k| *k > 0.0).unwrap_or(1.0);
                    let k = k * (1.0 + lat.abs().to_radians().sin()) / 2.0;
                    Ok(Grid::Stereographic {
                        south: lat < 0.0,
                        lon: keys.any(&[3095, 3080]),
                        at,
                        step,
                        radius: radius * k,
                    })
                }
                p => bail!("a picture in the projection {p:?} is not read"),
            }
        }
        _ => bail!("the picture does not say in which system it is"),
    }
}

/// `<Item name="SCALE" sample="0" role="scale">0.5</Item>` of GDAL.
fn gdal_item(xml: &str, role: &str) -> Option<f64> {
    let at = xml.find(&format!("role=\"{role}\""))?;
    let text = xml[at..].split_once('>')?.1;
    text.split_once('<')?.0.trim().parse().ok()
}

pub(super) fn open(path: &Path, body: &Body, grid: Option<Grid>) -> Result<Raster> {
    let file = File::open(path)?;
    let len = file.metadata()?.len();
    let d = Directory::read(&file, len)?;
    let (width, height) = (d.size(tag::WIDTH)?, d.size(tag::HEIGHT)?);
    let bands = d.one(tag::CHANNELS).unwrap_or(1) as usize;
    ensure!(
        (1..=super::MAX_BANDS).contains(&bands),
        "the number of bands"
    );
    let first = |t: u16, default: u64| -> Result<u64> {
        let v = d.whole(t);
        ensure!(v.iter().all(|x| *x == v[0]), "bands unlike each other");
        Ok(v.first().copied().unwrap_or(default))
    };
    let kind = match (first(tag::FORMAT, 1)?, first(tag::BITS, 1)?) {
        (1, 8) => Kind::U8,
        (2, 8) => Kind::I8,
        (1, 16) => Kind::U16,
        (2, 16) => Kind::I16,
        (1, 32) => Kind::U32,
        (2, 32) => Kind::I32,
        (3, 32) => Kind::F32,
        (3, 64) => Kind::F64,
        k => bail!("samples of the kind {k:?} are not read"),
    };
    let packing = match first(tag::COMPRESSION, 1)? {
        1 => Packing::None,
        5 => Packing::Lzw,
        8 | 32946 => Packing::Deflate,
        32773 => Packing::PackBits,
        c => bail!("the compression {c} of TIFF is not read"),
    };
    let predictor = first(tag::PREDICTOR, 1)?;
    let floating = matches!(kind, Kind::F32 | Kind::F64);
    ensure!(
        matches!((predictor, floating), (1, _) | (2, false) | (3, true)),
        "the predictor {predictor} of TIFF"
    );
    let apart = bands > 1 && first(tag::PLANAR, 1)? == 2;
    let strips = d.whole(tag::TILES).is_empty();
    let (size, at, bytes) = if strips {
        let rows = d.one(tag::ROWS).unwrap_or(height as u64);
        let rows = (rows.min(height as u64) as usize).max(1);
        (
            (width, rows),
            d.whole(tag::STRIPS),
            d.whole(tag::STRIP_BYTES),
        )
    } else {
        (
            (d.size(tag::TILE_WIDTH)?, d.size(tag::TILE_HEIGHT)?),
            d.whole(tag::TILES),
            d.whole(tag::TILE_BYTES),
        )
    };
    let count = width.div_ceil(size.0) * height.div_ceil(size.1) * if apart { bands } else { 1 };
    ensure!(
        at.len() == count && bytes.len() == count,
        "the table of blocks of the TIFF"
    );
    let places: Vec<(u64, u64)> = at.iter().copied().zip(bytes.iter().copied()).collect();
    ensure!(
        places
            .iter()
            .all(|(a, n)| a.checked_add(*n).is_some_and(|end| end <= len)),
        "a block outside of the file"
    );
    let mut meaning = Meaning::new(kind, d.big_endian);
    if let Some(t) = d.text(tag::NODATA)
        && let Ok(v) = t.parse()
    {
        meaning.none.push(v);
    }
    if let Some(xml) = d.text(tag::GDAL) {
        meaning.scale = gdal_item(xml, "scale").unwrap_or(1.0);
        meaning.offset = gdal_item(xml, "offset").unwrap_or(0.0);
    }
    let grid = match grid {
        Some(g) => g,
        None => georeference(&d, body)?,
    };
    // Strips of plain numbers one after another are an image like that of PDS.
    let row = (width * kind.bytes() * if apart { 1 } else { bands }) as u64;
    let in_a_row = places.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0)
        && places.iter().map(|p| p.1).sum::<u64>()
            == row * height as u64 * if apart { bands as u64 } else { 1 };
    if strips && packing == Packing::None && predictor == 1 && in_a_row {
        let plain = Plain {
            path: path.to_owned(),
            start: places[0].0,
            prefix: 0,
            suffix: 0,
            order: if apart { Order::Bands } else { Order::Pixels },
        };
        return Raster::plain(plain, (width, height, bands), grid, meaning);
    }
    let blocks = Blocks {
        file,
        kind,
        big_endian: d.big_endian,
        packing,
        predictor,
        size,
        height,
        strips,
        bands,
        apart,
        places,
        none: match (meaning.none.first(), kind) {
            (Some(v), Kind::F64) => v.to_le_bytes().to_vec(),
            (Some(v), Kind::F32) => (*v as f32).to_le_bytes().to_vec(),
            (Some(v), k) => (*v as i64).to_le_bytes()[..k.bytes()].to_vec(),
            (None, k) => vec![0; k.bytes()],
        },
    };
    // Blocks come with the lowest byte first.
    meaning.big_endian = false;
    Raster::new(
        path.display().to_string(),
        (width, height, bands),
        grid,
        super::Store::Tiff(blocks),
        size,
        meaning,
    )
}
