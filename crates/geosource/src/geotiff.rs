//! Reader of tiled float32 GeoTIFF files (TIFF 6.0, Adobe Technical Note 3
//! for the floating point predictor, OGC 19-008r4 for the georeference): the
//! subset that elevation models use. Files are not trusted: whatever they
//! say ends in a value or an error, and never in a large allocation.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

#[derive(Debug, thiserror::Error)]
pub enum TiffError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("broken TIFF: {0}")]
    Broken(&'static str),
    #[error("unsupported TIFF: {0}")]
    Unsupported(&'static str),
}

type Result<T> = std::result::Result<T, TiffError>;

/// Pixels on a side of a file and of a block.
const MAX_SIDE: usize = 1 << 16;
const MAX_BLOCK: usize = 4096;
/// Values of one directory entry: enough for the block table of any
/// elevation file.
const MAX_VALUES: usize = 1 << 20;
/// Heights outside of this are not heights on Earth, metres.
const MAX_HEIGHT: f32 = 12_000.0;

/// The full-resolution image of a file. Reduced copies are ignored.
pub struct GeoTiff {
    file: Mutex<File>,
    big_endian: bool,
    pub width: usize,
    pub height: usize,
    /// Size of a block; those at the right and lower edge are padded to it.
    pub block: (usize, usize),
    deflate: bool,
    predictor: bool,
    nodata: Option<f32>,
    /// Offset and stored length, row by row.
    blocks: Vec<(u64, usize)>,
    /// Longitude and latitude of the centre of the north-west pixel, degrees.
    pub origin: (f64, f64),
    /// Degrees between pixels, to the east and to the south.
    pub step: (f64, f64),
}

/// Values of one tag, whatever their type is.
enum Values {
    Whole(Vec<u64>),
    Real(Vec<f64>),
    Text(Vec<u8>),
}

struct Ifd {
    big_endian: bool,
    entries: Vec<(u16, Values)>,
}

impl Ifd {
    fn whole(&self, tag: u16) -> Option<&[u64]> {
        self.entries.iter().find_map(|(t, v)| match v {
            Values::Whole(v) if *t == tag => Some(&v[..]),
            _ => None,
        })
    }

    fn real(&self, tag: u16) -> Option<&[f64]> {
        self.entries.iter().find_map(|(t, v)| match v {
            Values::Real(v) if *t == tag => Some(&v[..]),
            _ => None,
        })
    }

    fn text(&self, tag: u16) -> Option<&[u8]> {
        self.entries.iter().find_map(|(t, v)| match v {
            Values::Text(v) if *t == tag => Some(&v[..]),
            _ => None,
        })
    }

    fn one(&self, tag: u16, default: Option<u64>) -> Result<u64> {
        match self.whole(tag) {
            Some(v) => v.first().copied(),
            None => default,
        }
        .ok_or(TiffError::Broken("a required tag is missing"))
    }

    fn size(&self, tag: u16, max: usize) -> Result<usize> {
        usize::try_from(self.one(tag, None)?)
            .ok()
            .filter(|v| (1..=max).contains(v))
            .ok_or(TiffError::Unsupported("image size"))
    }
}

fn number(d: &[u8], big: bool) -> u64 {
    let add = |n: u64, b: &u8| n << 8 | u64::from(*b);
    if big {
        d.iter().fold(0, add)
    } else {
        d.iter().rev().fold(0, add)
    }
}

/// Reads the first directory. Entries that do not matter here are skipped.
fn directory(f: &mut File, len: u64) -> Result<Ifd> {
    let mut read = |at: u64, n: usize| -> Result<Vec<u8>> {
        if at.checked_add(n as u64).is_none_or(|end| end > len) {
            return Err(TiffError::Broken("data outside of the file"));
        }
        let mut d = vec![0; n];
        f.seek(SeekFrom::Start(at))?;
        f.read_exact(&mut d)?;
        Ok(d)
    };
    let head = read(0, 8)?;
    let big = match &head[..2] {
        b"II" => false,
        b"MM" => true,
        _ => return Err(TiffError::Broken("not a TIFF file")),
    };
    match number(&head[2..4], big) {
        42 => {}
        43 => return Err(TiffError::Unsupported("BigTIFF")),
        _ => return Err(TiffError::Broken("not a TIFF file")),
    }
    let at = number(&head[4..8], big);
    let count = number(&read(at, 2)?, big) as usize;
    let table = read(at + 2, count * 12)?;
    let mut entries = Vec::new();
    for e in table.as_chunks::<12>().0 {
        let tag = number(&e[..2], big) as u16;
        let kind = number(&e[2..4], big);
        let n = number(&e[4..8], big) as usize;
        // Only what is used below: a file cannot make us read more.
        let used = [
            256, 257, 258, 259, 277, 317, 322, 323, 324, 325, 339, 33550, 33922, 34735, 42113,
        ];
        let size = match kind {
            _ if !used.contains(&tag) => continue,
            2 => 1,
            3 => 2,
            4 => 4,
            12 => 8,
            _ => return Err(TiffError::Unsupported("the type of a tag")),
        };
        if n > MAX_VALUES || entries.iter().any(|(t, _)| *t == tag) {
            return Err(TiffError::Unsupported("a very long or repeated tag"));
        }
        let d = if n * size <= 4 {
            e[8..8 + n * size].to_vec()
        } else {
            read(number(&e[8..12], big), n * size)?
        };
        let parts = d.chunks_exact(size).map(|c| number(c, big));
        let values = match kind {
            12 => Values::Real(parts.map(f64::from_bits).collect()),
            2 => Values::Text(d),
            _ => Values::Whole(parts.collect()),
        };
        entries.push((tag, values));
    }
    Ok(Ifd {
        big_endian: big,
        entries,
    })
}

/// Position of the first pixel's centre and the steps, in degrees.
fn georeference(ifd: &Ifd) -> Result<((f64, f64), (f64, f64))> {
    let keys = ifd
        .whole(34735)
        .ok_or(TiffError::Unsupported("no georeference"))?;
    let key = |id: u64| {
        let entry = keys
            .as_chunks::<4>()
            .0
            .iter()
            .skip(1)
            .find(|k| k[0] == id)?;
        (entry[1] == 0).then_some(entry[3])
    };
    if key(1024) != Some(2) || key(2048) != Some(4326) {
        return Err(TiffError::Unsupported("coordinates other than WGS 84"));
    }
    let (Some(scale), Some(tie)) = (ifd.real(33550), ifd.real(33922)) else {
        return Err(TiffError::Unsupported("georeference without a tie point"));
    };
    if scale.len() < 2 || tie.len() != 6 {
        return Err(TiffError::Unsupported("several tie points"));
    }
    // "Pixel is point" ties the centre of a pixel, "pixel is area" its corner.
    let half = if key(1025) == Some(2) { 0.0 } else { 0.5 };
    let origin = (
        tie[3] + (half - tie[0]) * scale[0],
        tie[4] - (half - tie[1]) * scale[1],
    );
    let sane = scale[..2].iter().all(|s| *s > 0.0 && *s <= 1.0)
        && origin.0.abs() <= 181.0
        && origin.1.abs() <= 91.0;
    if !sane {
        return Err(TiffError::Broken("the georeference"));
    }
    Ok((origin, (scale[0], scale[1])))
}

impl GeoTiff {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let len = file.metadata()?.len();
        let ifd = directory(&mut file, len)?;
        let (width, height) = (ifd.size(256, MAX_SIDE)?, ifd.size(257, MAX_SIDE)?);
        if ifd.whole(322).is_none() {
            return Err(TiffError::Unsupported("strips instead of tiles"));
        }
        let block = (ifd.size(322, MAX_BLOCK)?, ifd.size(323, MAX_BLOCK)?);
        let sample = [(277, 1), (258, 32), (339, 3)];
        for (tag, want) in sample {
            if ifd.one(tag, Some(1))? != want {
                return Err(TiffError::Unsupported("samples other than one float32"));
            }
        }
        let deflate = match ifd.one(259, Some(1))? {
            1 => false,
            8 | 32946 => true,
            _ => return Err(TiffError::Unsupported("compression")),
        };
        let predictor = match ifd.one(317, Some(1))? {
            1 => false,
            3 => true,
            _ => return Err(TiffError::Unsupported("predictor")),
        };
        let count = width.div_ceil(block.0) * height.div_ceil(block.1);
        let (Some(at), Some(size)) = (ifd.whole(324), ifd.whole(325)) else {
            return Err(TiffError::Broken("no block table"));
        };
        if at.len() != count || size.len() != count {
            return Err(TiffError::Broken("the block table"));
        }
        let blocks = at.iter().zip(size).map(|(a, n)| (*a, *n as usize));
        let blocks: Vec<_> = blocks.collect();
        // Data that does not compress grows by far less than this.
        let most = block.0 * block.1 * 8 + 1024;
        if blocks.iter().any(|(a, n)| *n > most || a + *n as u64 > len) {
            return Err(TiffError::Broken("a block outside of the file"));
        }
        let nodata = match ifd.text(42113) {
            Some(t) => Some(
                String::from_utf8_lossy(t)
                    .trim_matches(|c: char| c == '\0' || c.is_whitespace())
                    .parse()
                    .map_err(|_| TiffError::Broken("the no-data value"))?,
            ),
            None => None,
        };
        let (origin, step) = georeference(&ifd)?;
        Ok(Self {
            file: Mutex::new(file),
            big_endian: ifd.big_endian,
            width,
            height,
            block,
            deflate,
            predictor,
            nodata,
            blocks,
            origin,
            step,
        })
    }

    /// Blocks in a row and in a column.
    pub fn grid(&self) -> (usize, usize) {
        (
            self.width.div_ceil(self.block.0),
            self.height.div_ceil(self.block.1),
        )
    }

    /// Heights of a block, row by row, padding included. `NaN`: no data.
    pub fn read_block(&self, col: usize, row: usize) -> Result<Vec<f32>> {
        let (across, down) = self.grid();
        if col >= across || row >= down {
            return Err(TiffError::Broken("no such block"));
        }
        let (w, h) = self.block;
        let (at, len) = self.blocks[row * across + col];
        if len == 0 {
            return Ok(vec![f32::NAN; w * h]); // A sparse file.
        }
        let mut stored = vec![0; len];
        {
            let mut f = self.file.lock().unwrap_or_else(PoisonError::into_inner);
            f.seek(SeekFrom::Start(at))?;
            f.read_exact(&mut stored)?;
        }
        let size = w * h * 4;
        let mut raw = if self.deflate {
            // Grows with what is really there, not with what is promised.
            let mut raw = Vec::with_capacity(size.min(len * 8) + 1);
            flate2::read::ZlibDecoder::new(&stored[..])
                .take(size as u64 + 1)
                .read_to_end(&mut raw)
                .map_err(|_| TiffError::Broken("a compressed block"))?;
            raw
        } else {
            stored
        };
        if raw.len() != size {
            return Err(TiffError::Broken("the size of a block"));
        }
        let mut out = Vec::with_capacity(w * h);
        for line in raw.chunks_exact_mut(w * 4) {
            if self.predictor {
                // Bytes are differences along the row, which holds first all
                // the highest bytes, then the next ones, down to the lowest.
                let mut sum = 0u8;
                for b in line.iter_mut() {
                    sum = sum.wrapping_add(*b);
                    *b = sum;
                }
                let (a, rest) = line.split_at(w);
                let (b, rest) = rest.split_at(w);
                let (c, d) = rest.split_at(w);
                out.extend((0..w).map(|i| f32::from_be_bytes([a[i], b[i], c[i], d[i]])));
            } else {
                let value = |c: &[u8; 4]| f32::from_bits(number(c, self.big_endian) as u32);
                out.extend(line.as_chunks::<4>().0.iter().map(value));
            }
        }
        for v in &mut out {
            if self.nodata == Some(*v) || !(-MAX_HEIGHT..=MAX_HEIGHT).contains(v) {
                *v = f32::NAN;
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy)]
    struct Kind {
        big: bool,
        packed: bool,
        point: bool,
    }

    const SIZE: (usize, usize) = (20, 18);
    const BLOCK: usize = 16;

    fn height(x: usize, y: usize) -> f32 {
        if (x, y) == (3, 5) {
            -9999.0
        } else {
            (x as f32).mul_add(1.25, -7.5) * (y as f32 + 0.1)
        }
    }

    /// A file of four blocks, 20 × 18 pixels from 76° E, 44° N.
    fn file(k: Kind) -> Vec<u8> {
        let int = |v: u64, n: usize| {
            let b = v.to_be_bytes()[8 - n..].to_vec();
            if k.big {
                b
            } else {
                b.into_iter().rev().collect()
            }
        };
        let mut blocks = Vec::new();
        for (by, bx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let mut raw = Vec::new();
            for y in 0..BLOCK {
                let line: Vec<f32> = (0..BLOCK)
                    .map(|x| height(bx * BLOCK + x, by * BLOCK + y))
                    .collect();
                if k.packed {
                    let mut b: Vec<u8> = (0..4)
                        .flat_map(|p| line.iter().map(move |v| v.to_be_bytes()[p]))
                        .collect();
                    for i in (1..b.len()).rev() {
                        b[i] = b[i].wrapping_sub(b[i - 1]);
                    }
                    raw.extend(b);
                } else {
                    raw.extend(line.iter().flat_map(|v| int(v.to_bits().into(), 4)));
                }
            }
            if k.packed {
                let mut z =
                    flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
                z.write_all(&raw).unwrap();
                raw = z.finish().unwrap();
            }
            blocks.push(raw);
        }
        use std::io::Write;
        let words = |v: &[u64]| v.iter().flat_map(|v| int(*v, 2)).collect::<Vec<u8>>();
        let longs = |v: &[u64]| v.iter().flat_map(|v| int(*v, 4)).collect::<Vec<u8>>();
        let reals = |v: &[f64]| {
            v.iter()
                .flat_map(|v| int(v.to_bits(), 8))
                .collect::<Vec<u8>>()
        };
        let mut at = 8;
        let places: Vec<u64> = blocks
            .iter()
            .map(|b| {
                at += b.len() as u64;
                at - b.len() as u64
            })
            .collect();
        let sizes: Vec<u64> = blocks.iter().map(|b| b.len() as u64).collect();
        let code = |plain, packed| words(&[if k.packed { packed } else { plain }]);
        let keys = [
            1,
            1,
            0,
            3,
            1024,
            0,
            1,
            2,
            1025,
            0,
            1,
            if k.point { 2 } else { 1 },
            2048,
            0,
            1,
            4326,
        ];
        let tags: Vec<(u64, u64, u64, Vec<u8>)> = vec![
            (256, 3, 1, words(&[SIZE.0 as u64])),
            (257, 3, 1, words(&[SIZE.1 as u64])),
            (258, 3, 1, words(&[32])),
            (259, 3, 1, code(1, 8)),
            (277, 3, 1, words(&[1])),
            (305, 7, 9, vec![1; 9]), // Of no interest, of an unknown type.
            (317, 3, 1, code(1, 3)),
            (322, 3, 1, words(&[BLOCK as u64])),
            (323, 3, 1, words(&[BLOCK as u64])),
            (324, 4, 4, longs(&places)),
            (325, 4, 4, longs(&sizes)),
            (339, 3, 1, words(&[3])),
            (33550, 12, 3, reals(&[0.05, 0.1, 0.0])),
            (33922, 12, 6, reals(&[0.0, 0.0, 0.0, 76.0, 44.0, 0.0])),
            (34735, 3, 16, words(&keys)),
            (42113, 2, 6, b"-9999\0".to_vec()),
        ];
        let mut out = if k.big {
            b"MM".to_vec()
        } else {
            b"II".to_vec()
        };
        out.extend(int(42, 2));
        out.extend(int(at, 4));
        out.extend(blocks.concat());
        out.extend(int(tags.len() as u64, 2));
        let mut extra = at + 2 + tags.len() as u64 * 12 + 4;
        let mut tail = Vec::new();
        for (tag, kind, n, mut d) in tags {
            out.extend([int(tag, 2), int(kind, 2), int(n, 4)].concat());
            if d.len() <= 4 {
                d.resize(4, 0);
                out.extend(d);
            } else {
                out.extend(int(extra, 4));
                extra += d.len() as u64;
                tail.extend(d);
            }
        }
        out.extend([0; 4]);
        out.extend(tail);
        out
    }

    fn read(d: &[u8]) -> Result<(GeoTiff, Vec<Vec<f32>>)> {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, d).unwrap();
        let t = GeoTiff::open(f.path())?;
        let (across, down) = t.grid();
        let all = (0..across * down).map(|i| t.read_block(i % across, i / across));
        let all = all.collect::<Result<_>>()?;
        Ok((t, all))
    }

    #[test]
    fn reads_every_supported_layout() {
        for i in 0..8 {
            let k = Kind {
                big: i & 1 > 0,
                packed: i & 2 > 0,
                point: i & 4 > 0,
            };
            let (t, blocks) = read(&file(k)).unwrap();
            assert_eq!((t.width, t.height, t.grid()), (20, 18, (2, 2)));
            for y in 0..SIZE.1 {
                for x in 0..SIZE.0 {
                    let got = blocks[y / BLOCK * 2 + x / BLOCK][y % BLOCK * BLOCK + x % BLOCK];
                    if (x, y) == (3, 5) {
                        assert!(got.is_nan());
                    } else {
                        assert_eq!(got.to_bits(), height(x, y).to_bits());
                    }
                }
            }
            let half = if k.point { 0.0 } else { 0.5 };
            assert!((t.origin.0 - (76.0 + half * 0.05)).abs() < 1e-9);
            assert!((t.origin.1 - (44.0 - half * 0.1)).abs() < 1e-9);
            assert!(t.read_block(2, 0).is_err() && t.read_block(0, 2).is_err());
        }
    }

    #[test]
    fn damaged_files_are_errors() {
        for packed in [false, true] {
            let k = Kind {
                big: false,
                packed,
                point: true,
            };
            let good = file(k);
            for cut in (0..good.len()).step_by(7) {
                assert!(read(&good[..cut]).is_err(), "{cut}");
            }
            for i in 0..good.len() {
                for flip in [0x01, 0x80, 0xff] {
                    let mut bad = good.clone();
                    bad[i] ^= flip;
                    let _ = read(&bad); // An error or other heights, no panic.
                }
            }
        }
        assert!(read(b"").is_err());
        assert!(matches!(
            read(b"II\x2b\0\x08\0\0\0"),
            Err(TiffError::Unsupported("BigTIFF"))
        ));
    }

    #[test]
    fn blocks_that_inflate_too_far_are_refused() {
        // The block promises 1 KiB and holds 64 MiB of zeros.
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
        std::io::Write::write_all(&mut z, &vec![0; 64 << 20]).unwrap();
        let bomb = z.finish().unwrap();
        let mut f = tempfile::NamedTempFile::new().unwrap();
        std::io::Write::write_all(&mut f, &bomb).unwrap();
        let t = GeoTiff {
            file: Mutex::new(f.reopen().unwrap()),
            big_endian: false,
            width: 16,
            height: 16,
            block: (16, 16),
            deflate: true,
            predictor: true,
            nodata: None,
            blocks: vec![(0, bomb.len())],
            origin: (0.0, 0.0),
            step: (0.1, 0.1),
        };
        assert!(matches!(t.read_block(0, 0), Err(TiffError::Broken(_))));
    }
}
