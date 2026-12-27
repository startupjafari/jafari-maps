//! Terrain tiles: a square grid of heights above sea level.
//!
//! Samples lie on the tile corners, so neighbours share their edge samples and
//! a surface drawn from them has no gaps. The layout is in `docs/GEOFORMAT.md`.

use crate::{BlobReader, Error, Result, codec};
use geocore::Coord;
use geocore::mercator::{TileId, WorldPoint};
use geocore::varint::{self, Cursor};

/// Blob set prefix in a [`crate::FileKind::Raster`] file; keys are `TileId::key`.
pub const BLOBS: [u8; 3] = *b"ELV";
/// Cells on a side; there is one sample more.
pub const CELLS: usize = 256;
pub const SAMPLES: usize = CELLS + 1;
/// Deepest zoom a terrain file may hold.
pub const MAX_ZOOM: u8 = 13;

const VERSION: u8 = 1;
/// First bytes of blobs since version 2; a blob of version 1 starts with its
/// raw size, which is never zero.
const DENSE: [u8; 2] = [0, 2];
#[cfg(feature = "native")]
const PLAIN: u8 = 0;
const WITH_MASK: u8 = 1;
/// Heights are kept within what exists on Earth, centimetres.
const LIMIT: i64 = 1_200_000;

/// Rows go from north to south, samples from west to east. `NaN`: no data.
#[derive(Clone, Debug, PartialEq)]
pub struct HeightTile {
    heights: Vec<f32>,
}

impl HeightTile {
    /// `None` unless there are exactly `SAMPLES`² heights.
    pub fn new(heights: Vec<f32>) -> Option<Self> {
        (heights.len() == SAMPLES * SAMPLES).then_some(Self { heights })
    }

    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    pub fn at(&self, col: usize, row: usize) -> Option<f32> {
        let h = *self.heights.get(row * SAMPLES + col)?;
        (col < SAMPLES && !h.is_nan()).then_some(h)
    }

    pub fn has_data(&self) -> bool {
        self.heights.iter().any(|h| !h.is_nan())
    }

    /// Bilinear height at `u`, `v` in 0..=1 from the north-west corner.
    /// Near missing samples the known ones decide; far from them there is none.
    pub fn sample(&self, u: f64, v: f64) -> Option<f32> {
        if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
            return None;
        }
        let (x, y) = (u * CELLS as f64, v * CELLS as f64);
        let (c, r) = ((x as usize).min(CELLS - 1), (y as usize).min(CELLS - 1));
        let (fx, fy) = (x - c as f64, y - r as f64);
        let (mut sum, mut weight) = (0.0, 0.0);
        for (dc, dr, w) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            if let Some(h) = self.at(c + dc, r + dr) {
                sum += f64::from(h) * w;
                weight += w;
            }
        }
        (weight >= 0.5).then(|| (sum / weight) as f32)
    }

    /// Heights are rounded to `step_cm`. A tile without data is an error: such
    /// tiles are simply not written.
    #[cfg(feature = "native")]
    pub fn encode(&self, step_cm: u16, level: i32) -> Result<Vec<u8>> {
        if step_cm == 0 || !self.has_data() {
            return Err(Error::Invalid("nothing to encode"));
        }
        let step = i64::from(step_cm);
        let quantised: Vec<Option<i64>> = self
            .heights
            .iter()
            .map(|h| {
                (!h.is_nan()).then(|| {
                    let cm = (f64::from(*h) * 100.0).clamp(-(LIMIT as f64), LIMIT as f64);
                    (cm / step as f64).round() as i64
                })
            })
            .collect();
        let masked = quantised.iter().any(Option::is_none);
        let mut raw = vec![VERSION, if masked { WITH_MASK } else { PLAIN }];
        varint::put(&mut raw, u64::from(step_cm));
        if masked {
            let mut bits = vec![0u8; quantised.len().div_ceil(8)];
            for (i, q) in quantised.iter().enumerate() {
                if q.is_none() {
                    bits[i / 8] |= 1 << (i % 8);
                }
            }
            raw.extend_from_slice(&bits);
        }
        let mut low = Vec::with_capacity(quantised.len());
        let mut high = Vec::with_capacity(quantised.len());
        let mut grid = vec![0i64; quantised.len()];
        for i in 0..quantised.len() {
            let guess = predict(&grid, i);
            grid[i] = quantised[i].unwrap_or(guess);
            // Differences of values within the limit fit 24 bits; zigzag of
            // wrapped 16-bit values keeps the two planes small and exact.
            let d = varint::zigzag(i64::from((grid[i] - guess) as i16)) as u16;
            low.push(d as u8);
            high.push((d >> 8) as u8);
            if (grid[i] - guess) != i64::from((grid[i] - guess) as i16) {
                return Err(Error::Invalid("the step is too fine for these heights"));
            }
        }
        raw.extend_from_slice(&low);
        raw.extend_from_slice(&high);
        codec::compress(&raw, level)
    }

    /// A fifth smaller than [`HeightTile::encode`] and without loss to it when
    /// `coarse` is 1; else inner heights are rounded to so many steps. The
    /// edges never are: the neighbours have them too. Programs before 1.1
    /// refuse such a blob.
    #[cfg(feature = "native")]
    pub fn encode_dense(&self, step_cm: u16, coarse: u8) -> Result<Vec<u8>> {
        if step_cm == 0 || coarse == 0 || !self.has_data() {
            return Err(Error::Invalid("nothing to encode"));
        }
        let (step, k) = (f64::from(step_cm), f64::from(coarse));
        let limit = (LIMIT / i64::from(step_cm)) as i32;
        let grid: Vec<Option<i32>> = (self.heights.iter().enumerate())
            .map(|(i, h)| {
                let unit = if crate::relief::on_edge(i) { 1.0 } else { k };
                let most = f64::from(limit) - unit;
                (!h.is_nan()).then(|| {
                    let steps = (f64::from(*h) * 100.0 / step).clamp(-most, most);
                    ((steps / unit).round() * unit) as i32
                })
            })
            .collect();
        let masked = grid.iter().any(Option::is_none);
        let mut out = DENSE.to_vec();
        out.push(if masked { WITH_MASK } else { PLAIN });
        varint::put(&mut out, u64::from(step_cm));
        out.push(coarse);
        out.extend(crate::relief::encode(&grid, coarse.into(), limit)?);
        Ok(out)
    }

    fn decode_dense(blob: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(blob);
        let (flags, step, coarse) = (c.u8()?, c.varint()?, c.u8()?);
        if flags > WITH_MASK {
            return Err(Error::Invalid("unknown terrain tile flags"));
        }
        if step == 0 || step > u64::from(u16::MAX) || coarse == 0 {
            return Err(Error::Invalid("bad terrain step"));
        }
        let limit = (LIMIT / step as i64) as i32;
        let data = c.take(c.remaining())?;
        let grid = crate::relief::decode(data, coarse.into(), flags == WITH_MASK, limit)?;
        let height = |v: &Option<i32>| match v {
            Some(v) => (f64::from(*v) * step as f64 / 100.0) as f32,
            None => f32::NAN,
        };
        Ok(Self {
            heights: grid.iter().map(height).collect(),
        })
    }

    /// The step of the heights of a blob, centimetres.
    pub fn step_cm(blob: &[u8]) -> Result<u16> {
        let step = match blob {
            [0, 2, _, rest @ ..] => Cursor::new(rest).varint()?,
            [0, ..] => return Err(Error::Invalid("unknown terrain tile version")),
            _ => {
                let raw = codec::decompress(blob)?;
                Cursor::new(raw.get(2..).unwrap_or(&[])).varint()?
            }
        };
        u16::try_from(step).map_err(|_| Error::Invalid("bad terrain step"))
    }

    pub fn decode(blob: &[u8]) -> Result<Self> {
        match blob {
            [0, 2, rest @ ..] => return Self::decode_dense(rest),
            [0, ..] => return Err(Error::Invalid("unknown terrain tile version")),
            _ => {}
        }
        let raw = codec::decompress(blob)?;
        let mut c = Cursor::new(&raw);
        if c.u8()? != VERSION {
            return Err(Error::Invalid("unknown terrain tile version"));
        }
        let flags = c.u8()?;
        if flags > WITH_MASK {
            return Err(Error::Invalid("unknown terrain tile flags"));
        }
        let step = c.varint()?;
        if step == 0 || step > u64::from(u16::MAX) {
            return Err(Error::Invalid("bad terrain step"));
        }
        let n = SAMPLES * SAMPLES;
        let mask = if flags == WITH_MASK {
            Some(c.take(n.div_ceil(8))?)
        } else {
            None
        };
        let low = c.take(n)?;
        let high = c.take(n)?;
        if !c.is_empty() {
            return Err(Error::Invalid("extra bytes in a terrain tile"));
        }
        let mut grid = vec![0i64; n];
        let mut heights = Vec::with_capacity(n);
        for i in 0..n {
            let d = varint::unzigzag(u64::from(low[i]) | u64::from(high[i]) << 8);
            // Bounded, so that a damaged file cannot overflow the sums.
            grid[i] = (predict(&grid, i) + d).clamp(-LIMIT, LIMIT);
            let missing = mask.is_some_and(|m| m[i / 8] >> (i % 8) & 1 == 1);
            heights.push(if missing {
                f32::NAN
            } else {
                (grid[i] as f64 * step as f64 / 100.0) as f32
            });
        }
        Ok(Self { heights })
    }
}

/// Median of the left, the upper and their planar sum (as in LOCO-I): follows
/// slopes and edges alike.
fn predict(grid: &[i64], i: usize) -> i64 {
    let (row, col) = (i / SAMPLES, i % SAMPLES);
    match (row, col) {
        (0, 0) => 0,
        (0, _) => grid[i - 1],
        (_, 0) => grid[i - SAMPLES],
        _ => {
            let (a, b, c) = (grid[i - 1], grid[i - SAMPLES], grid[i - SAMPLES - 1]);
            (a + b - c).clamp(a.min(b), a.max(b))
        }
    }
}

/// The tile of zoom `z` with the point, and its place there in 0..=1.
pub fn locate(at: Coord, z: u8) -> (TileId, f64, f64) {
    let p = WorldPoint::from_coord(at);
    let tile = TileId::containing(p, z);
    let (x, y, side) = tile.origin();
    let part = |v: u64, o: u64| ((v.saturating_sub(o)) as f64 / side as f64).clamp(0.0, 1.0);
    (tile, part(u64::from(p.x), x), part(u64::from(p.y), y))
}

/// Height from the deepest zoom of the file. Coarser tiles are for drawing only:
/// their averages reach kilometres beyond the edge of the data. For many points
/// in a row keep the decoded tiles instead.
pub fn height_at(set: &BlobReader<'_>, max_zoom: u8, at: Coord) -> Result<Option<f32>> {
    let (tile, u, v) = locate(at, max_zoom.min(MAX_ZOOM));
    match set.get(tile.key())? {
        Some(blob) => Ok(HeightTile::decode(blob)?.sample(u, v)),
        None => Ok(None),
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::{Container, ContainerWriter, FileKind};

    fn hills(gap: bool) -> HeightTile {
        let h = (0..SAMPLES * SAMPLES).map(|i| {
            let (x, y) = ((i % SAMPLES) as f32, (i / SAMPLES) as f32);
            if gap && x > 200.0 && y < 50.0 {
                f32::NAN
            } else {
                1500.0 + 900.0 * (x / 40.0).sin() * (y / 31.0).cos() - 1600.0 * (y / 256.0)
            }
        });
        HeightTile::new(h.collect()).unwrap()
    }

    #[test]
    fn heights_survive_within_half_a_step() {
        for gap in [false, true] {
            for step in [10u16, 25, 100] {
                let t = hills(gap);
                let back = HeightTile::decode(&t.encode(step, 9).unwrap()).unwrap();
                for (a, b) in t.heights().iter().zip(back.heights()) {
                    assert_eq!(a.is_nan(), b.is_nan());
                    assert!(a.is_nan() || (a - b).abs() <= f32::from(step) / 200.0 + 1e-3);
                }
            }
        }
    }

    #[test]
    fn samples_between_and_near_gaps() {
        let t = hills(true);
        assert_eq!(t.sample(0.0, 0.0), t.at(0, 0));
        assert_eq!(t.sample(1.0, 1.0), t.at(CELLS, CELLS));
        assert_eq!(t.sample(1.0, 0.0), None);
        assert_eq!(t.sample(1.1, 0.5), None);
        let mid = t.sample(10.5 / 256.0, 100.0 / 256.0).unwrap();
        let mean = (t.at(10, 100).unwrap() + t.at(11, 100).unwrap()) / 2.0;
        assert!((mid - mean).abs() < 0.01);
        // Half of the neighbours is enough at the rim of the data.
        assert!(t.sample(200.4 / 256.0, 10.0 / 256.0).is_some());
        assert!(t.sample(200.6 / 256.0, 10.0 / 256.0).is_none());
    }

    #[test]
    fn damaged_tiles_are_errors() {
        let good = hills(true).encode(25, 3).unwrap();
        for cut in [0, 1, 5, good.len() / 2, good.len() - 1] {
            assert!(HeightTile::decode(&good[..cut]).is_err());
        }
        for i in 0..good.len().min(400) {
            let mut bad = good.clone();
            bad[i] ^= 0x41;
            let _ = HeightTile::decode(&bad); // An error or other heights, no panic.
        }
        for raw in [&[][..], &[2, 0, 1], &[1, 9, 1], &[1, 0, 0], &[1, 0, 1, 7]] {
            assert!(HeightTile::decode(&codec::compress(raw, 1).unwrap()).is_err());
        }
        assert!(HeightTile::new(vec![0.0; 5]).is_none());
        let empty = HeightTile::new(vec![f32::NAN; SAMPLES * SAMPLES]).unwrap();
        assert!(empty.encode(25, 1).is_err());
    }

    #[test]
    fn finds_the_height_of_a_point() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.jgf");
        let peak = Coord::from_degrees(77.0, 43.2);
        let (tile, u, v) = locate(peak, 9);
        let mut w = ContainerWriter::create(&path, FileKind::Raster).unwrap();
        let mut b = w.blobs(BLOBS).unwrap();
        b.push(tile.key(), &hills(false).encode(10, 3).unwrap())
            .unwrap();
        b.finish().unwrap();
        w.finish().unwrap();
        let file = Container::open(&path, FileKind::Raster).unwrap();
        let set = file.blobs(BLOBS).unwrap();
        let want = hills(false).sample(u, v).unwrap();
        let got = height_at(&set, 9, peak).unwrap().unwrap();
        assert!((want - got).abs() < 0.1);
        // A deeper zoom without the tile is unknown, not a coarse guess.
        assert_eq!(height_at(&set, 11, peak).unwrap(), None);
        let far = Coord::from_degrees(10.0, 10.0);
        assert_eq!(height_at(&set, 9, far).unwrap(), None);
    }
}
