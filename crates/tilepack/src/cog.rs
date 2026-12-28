//! Cloud Optimized GeoTIFF: TIFF 6.0 in tiles with reduced copies, laid out as
//! OGC 21-026 says: all directories first, then the copies from the smallest
//! to the full picture. The georeference is OGC 19-008r4 in degrees on the
//! sphere of the body, as GDAL reads it.
//!
//! Files are read by [`geosource::geotiff`].

use crate::grid::Grids;
use crate::{Error, Result, beside, publish};
use flate2::{Compression, write::ZlibEncoder};
use geocore::Body;
use geosource::geotiff::GeoTiff;
use std::fs::File;
use std::io::{BufWriter, Read, Seek, Write};
use std::path::Path;

/// Pixels on a side of a block.
pub const BLOCK: usize = 512;
const MAX_SIDE: usize = 1 << 16;
const NODATA: f32 = -3.402_823_5e38;

/// Opens the full picture, or the copy that is `reduced` times smaller:
/// numbers as float32 or channels of uint8 and uint16.
pub fn open(path: &Path, body: &Body, reduced: usize) -> Result<GeoTiff> {
    Ok(GeoTiff::open_on(path, body.radius, reduced)?)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Samples {
    /// Numbers, `NaN` where there are none.
    Numbers,
    /// So many channels of a picture, 1 to 4.
    Colors(u8),
}

/// The pixels of a block.
pub enum Block {
    Numbers(Vec<f32>),
    Colors(Vec<u8>),
}

/// Where the picture is.
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub body: &'static Body,
    /// West, south, east, north in degrees.
    pub bbox: [f64; 4],
    pub width: usize,
    pub height: usize,
}

impl Place {
    fn check(&self) -> Result<()> {
        let [w, s, e, n] = self.bbox;
        // Written so that NaN fails too.
        let sound = w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w < e && s < n;
        let size = |v: usize| (1..=MAX_SIDE).contains(&v);
        if !sound || !size(self.width) || !size(self.height) {
            return Err(Error::Wrong("the place or the size of the picture"));
        }
        Ok(())
    }

    /// The middle of a pixel of a copy.
    fn at(&self, reduced: usize, x: usize, y: usize) -> (f64, f64) {
        let [w, s, e, n] = self.bbox;
        let part = |i: usize, of: usize| (i as f64 + 0.5) * reduced as f64 / of as f64;
        (
            w + (e - w) * part(x, self.width),
            n - (n - s) * part(y, self.height),
        )
    }
}

/// Reduced copies until one fits in a block; only halves without a rest, as
/// the pixels of a copy lie exactly over those of the picture.
fn levels(place: &Place) -> Vec<usize> {
    let mut all = vec![1];
    let mut n = 1;
    while (place.width / n).max(place.height / n) > BLOCK
        && place.width.is_multiple_of(n * 2)
        && place.height.is_multiple_of(n * 2)
    {
        n *= 2;
        all.push(n);
    }
    all
}

/// Writes the numbers of a dataset: heights in metres, or a layer in its unit.
pub fn write_grid(target: &Path, grids: &Grids, bbox: [f64; 4], width: usize) -> Result<()> {
    let [w, s, e, n] = bbox;
    let height = (width as f64 * (n - s) / (e - w)).round();
    let place = Place {
        body: grids.body(),
        bbox,
        width,
        // Out of range, also as NaN, is refused by the check.
        height: height as usize,
    };
    let step = (e - w) / width as f64 * grids.body().circumference() / 360.0;
    write(target, &place, Samples::Numbers, |reduced, points| {
        let one = |p: &Option<(f64, f64)>| match p {
            Some((lon, lat)) => {
                let v = grids.at(*lon, *lat, step * reduced as f64)?;
                Ok(v.map_or(f32::NAN, |v| v as f32))
            }
            None => Ok(f32::NAN),
        };
        Ok(Block::Numbers(
            points.iter().map(one).collect::<Result<_>>()?,
        ))
    })
}

/// `pixels` is asked for a block of a copy: the middles of its pixels row by
/// row, `None` beyond the edge of the picture. For a copy it gives averages.
pub fn write(
    target: &Path,
    place: &Place,
    samples: Samples,
    mut pixels: impl FnMut(usize, &[Option<(f64, f64)>]) -> Result<Block>,
) -> Result<()> {
    place.check()?;
    let (channels, bits) = match samples {
        Samples::Numbers => (1, 32),
        Samples::Colors(n @ 1..=4) => (usize::from(n), 8),
        Samples::Colors(_) => return Err(Error::Wrong("the number of channels")),
    };
    let levels = levels(place);
    let mut spool = BufWriter::new(tempfile::tempfile()?);
    // Of every copy, the sizes of its blocks and where the first one begins.
    let mut tables: Vec<(u64, Vec<u32>)> = Vec::new();
    let mut at = 0u64;
    for n in levels.iter().rev() {
        let (w, h) = (place.width / n, place.height / n);
        let mut sizes = Vec::new();
        let from = at;
        for (row, col) in
            (0..h.div_ceil(BLOCK)).flat_map(|r| (0..w.div_ceil(BLOCK)).map(move |c| (r, c)))
        {
            let points: Vec<_> = (0..BLOCK * BLOCK)
                .map(|i| (col * BLOCK + i % BLOCK, row * BLOCK + i / BLOCK))
                .map(|(x, y)| (x < w && y < h).then(|| place.at(*n, x, y)))
                .collect();
            let raw = match (pixels(*n, &points)?, samples) {
                (Block::Numbers(v), Samples::Numbers) if v.len() == points.len() => {
                    v.iter().flat_map(|v| number(*v).to_le_bytes()).collect()
                }
                (Block::Colors(v), Samples::Colors(_)) if v.len() == points.len() * channels => v,
                _ => return Err(Error::Wrong("a block of another size or kind")),
            };
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            z.write_all(&raw)?;
            let packed = z.finish()?;
            spool.write_all(&packed)?;
            at += packed.len() as u64;
            sizes.push(packed.len() as u32);
        }
        tables.push((from, sizes));
    }
    tables.reverse();
    let mut head = Head::new(place, channels, bits);
    // Twice: the length of the directories does not depend on what they say.
    let len = head.bytes(&levels, &tables, 0).len() as u64;
    if len + at > u64::from(u32::MAX) {
        return Err(Error::Wrong("more than 4 GiB: take a smaller part"));
    }
    let mut out = beside(target)?;
    out.write_all(&head.bytes(&levels, &tables, len))?;
    let mut spool = spool.into_inner().map_err(|e| e.into_error())?;
    spool.rewind()?;
    std::io::copy(&mut spool as &mut File, &mut out)?;
    publish(out, target)
}

fn number(v: f32) -> f32 {
    if v.is_finite() { v } else { NODATA }
}

struct Head<'a> {
    place: &'a Place,
    channels: usize,
    bits: u16,
}

/// Type of a tag and its values.
enum Tag {
    Short(Vec<u16>),
    Long(Vec<u32>),
    Real(Vec<f64>),
    Text(String),
}

impl Tag {
    /// The type, the count, the bytes.
    fn parts(&self) -> (u16, u32, Vec<u8>) {
        match self {
            Self::Short(v) => (
                3,
                v.len() as u32,
                v.iter().flat_map(|v| v.to_le_bytes()).collect(),
            ),
            Self::Long(v) => (
                4,
                v.len() as u32,
                v.iter().flat_map(|v| v.to_le_bytes()).collect(),
            ),
            Self::Real(v) => (
                12,
                v.len() as u32,
                v.iter().flat_map(|v| v.to_le_bytes()).collect(),
            ),
            Self::Text(t) => (2, t.len() as u32 + 1, [t.as_bytes(), &[0]].concat()),
        }
    }
}

impl<'a> Head<'a> {
    fn new(place: &'a Place, channels: usize, bits: u16) -> Self {
        Self {
            place,
            channels,
            bits,
        }
    }

    /// `data`: where the blocks begin.
    fn bytes(&mut self, levels: &[usize], tables: &[(u64, Vec<u32>)], data: u64) -> Vec<u8> {
        let mut out = b"II\x2a\0\x08\0\0\0".to_vec();
        for (i, (n, (from, sizes))) in levels.iter().zip(tables).enumerate() {
            let mut at = data + from;
            let starts = sizes.iter().map(|s| {
                at += u64::from(*s);
                (at - u64::from(*s)) as u32
            });
            let tags = self.tags(*n, starts.collect(), sizes.clone());
            let begin = out.len();
            let after = begin + 2 + tags.len() * 12 + 4;
            let mut tail: Vec<u8> = Vec::new();
            out.extend((tags.len() as u16).to_le_bytes());
            for (tag, value) in &tags {
                let (kind, count, mut d) = value.parts();
                out.extend(tag.to_le_bytes());
                out.extend(kind.to_le_bytes());
                out.extend(count.to_le_bytes());
                if d.len() <= 4 {
                    d.resize(4, 0);
                    out.extend(d);
                } else {
                    out.extend(((after + tail.len()) as u32).to_le_bytes());
                    tail.extend(d);
                    tail.resize(tail.len().next_multiple_of(8), 0);
                }
            }
            let next = if i + 1 < levels.len() {
                (after + tail.len()) as u32
            } else {
                0
            };
            out.extend(next.to_le_bytes());
            out.extend(tail);
        }
        out
    }

    fn tags(&self, reduced: usize, starts: Vec<u32>, sizes: Vec<u32>) -> Vec<(u16, Tag)> {
        use Tag::{Long, Real, Short, Text};
        let c = self.channels;
        let numbers = self.bits == 32;
        let mut t = vec![
            (254, Long(vec![u32::from(reduced > 1)])),
            (256, Long(vec![(self.place.width / reduced) as u32])),
            (257, Long(vec![(self.place.height / reduced) as u32])),
            (258, Short(vec![self.bits; c])),
            (259, Short(vec![8])),
            // Black is zero, or red, green, blue.
            (262, Short(vec![if c < 3 { 1 } else { 2 }])),
            (277, Short(vec![c as u16])),
            (284, Short(vec![1])),
            (322, Short(vec![BLOCK as u16])),
            (323, Short(vec![BLOCK as u16])),
            (324, Long(starts)),
            (325, Long(sizes)),
        ];
        if c == 2 || c == 4 {
            // The last channel: transparency that is not mixed in.
            t.push((338, Short(vec![2])));
        }
        t.push((339, Short(vec![if numbers { 3 } else { 1 }; c])));
        if reduced == 1 {
            let [w, s, e, n] = self.place.bbox;
            let step = |a: f64, b: f64, of: usize| (b - a) / of as f64;
            let (x, y) = (step(w, e, self.place.width), step(s, n, self.place.height));
            let earth = self.place.body == &geocore::body::EARTH;
            let r = self.place.body.radius;
            let name = format!("{}|", self.place.body.crs);
            let mut keys: Vec<u16> = vec![1, 1, 0, 0, 1024, 0, 1, 2, 1025, 0, 1, 1];
            if earth {
                keys.extend([2048, 0, 1, 4326]);
            } else {
                keys.extend([2048, 0, 1, 32767]);
                keys.extend([2049, 34737, name.len() as u16, 0]);
                keys.extend([2050, 0, 1, 32767, 2054, 0, 1, 9102, 2056, 0, 1, 32767]);
                // Both half axes, metres.
                keys.extend([2057, 34736, 1, 0, 2058, 34736, 1, 1]);
            }
            keys[3] = (keys.len() / 4 - 1) as u16;
            t.push((33550, Real(vec![x, y, 0.0])));
            t.push((33922, Real(vec![0.0, 0.0, 0.0, w, n, 0.0])));
            t.push((34735, Short(keys)));
            if !earth {
                t.push((34736, Real(vec![r, r])));
                t.push((34737, Text(name)));
            }
        }
        if numbers {
            t.push((42113, Text(format!("{NODATA:e}"))));
        }
        t
    }
}

/// Reads every block of the full picture.
pub fn check(path: &Path, body: &Body) -> Result<()> {
    let mut magic = [0; 4];
    File::open(path)?
        .read_exact(&mut magic)
        .map_err(|_| Error::Damaged("not a TIFF file"))?;
    let t = open(path, body, 1)?;
    let (across, down) = t.grid();
    for (row, col) in (0..down).flat_map(|r| (0..across).map(move |c| (r, c))) {
        if t.is_numbers() {
            t.read_block(col, row)?;
        } else {
            t.read_colors(col, row)?;
        }
    }
    Ok(())
}
