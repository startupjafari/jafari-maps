//! Heights of the ground: what a worker makes of a terrain tile, and lookups
//! in loaded tiles. Contour lines are in [`crate::contour`].

use crate::camera::EQUATOR;
use geocore::TileId;
use geocore::varint::{Corrupt, Cursor};
use geoformat::raster::{CELLS, HeightTile, SAMPLES};
use std::f64::consts::PI;

/// Cells taken from each neighbour, so that a cubic filter sees no seams.
pub const RIM: usize = 2;
/// Side of the slope texture.
pub const SLOPE_SIDE: usize = CELLS + 2 * RIM;
/// Slopes fade out over this many cells before the end of the data.
const SHORE: u8 = 10;

/// Rise per metre towards the east and the south, half-precision floats.
pub type Slope = [u16; 2];

/// A terrain tile ready for the GPU and for lookups.
#[derive(Clone, Debug, PartialEq)]
pub struct Terrain {
    /// Metres at `SAMPLES`² corners; gaps are filled from the nearest known
    /// sample, because a surface has to be somewhere.
    pub heights: Vec<f32>,
    /// Bit `i`: sample `i` was filled in. Empty when all are known.
    unknown: Vec<u8>,
    /// Slopes of the `CELLS`² cells, fading to zero at the end of the data.
    pub slopes: Vec<Slope>,
    /// Lowest and highest sample.
    pub range: [f32; 2],
}

/// Rounds towards zero; tiny values become zero.
pub fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16) as u16 & 0x8000;
    let exp = ((bits >> 23) & 255) as i32 - 112;
    match exp {
        ..=0 => sign,
        31.. => sign | 0x7bff,
        _ => sign | (exp as u16) << 10 | (bits >> 13) as u16 & 0x3ff,
    }
}

/// Copies known values outwards until nothing is missing. False when there is
/// nothing to copy.
pub(crate) fn fill_gaps(grid: &mut [f32], side: usize) -> bool {
    let mut front: Vec<usize> = (0..grid.len())
        .filter(|&i| {
            !grid[i].is_nan() && near(i, side).any(|n| n.is_some_and(|n| grid[n].is_nan()))
        })
        .collect();
    while !front.is_empty() {
        let mut next = Vec::new();
        for i in front {
            for n in near(i, side).flatten() {
                if grid[n].is_nan() {
                    grid[n] = grid[i];
                    next.push(n);
                }
            }
        }
        front = next;
    }
    !grid.first().is_none_or(|h| h.is_nan())
}

fn near(i: usize, side: usize) -> impl Iterator<Item = Option<usize>> {
    let (x, y) = (i % side, i / side);
    [
        (x > 0).then(|| i - 1),
        (x + 1 < side).then_some(i + 1),
        (y > 0).then(|| i.wrapping_sub(side)),
        (y + 1 < side).then_some(i + side),
    ]
    .into_iter()
}

/// Steps to the nearest missing sample, at most [`SHORE`].
fn shore(heights: &[f32]) -> Vec<u8> {
    let mut d: Vec<u8> = heights
        .iter()
        .map(|h| if h.is_nan() { 0 } else { SHORE })
        .collect();
    let n = SAMPLES;
    // Two sweeps of a chamfer distance (Rosenfeld, Pfaltz 1966).
    for i in 0..d.len() {
        let (x, y) = (i % n, i / n);
        if x > 0 {
            d[i] = d[i].min(d[i - 1] + 1);
        }
        if y > 0 {
            d[i] = d[i].min(d[i - n] + 1);
        }
    }
    for i in (0..d.len()).rev() {
        let (x, y) = (i % n, i / n);
        if x + 1 < n {
            d[i] = d[i].min(d[i + 1] + 1);
        }
        if y + 1 < n {
            d[i] = d[i].min(d[i + n] + 1);
        }
    }
    d
}

/// Metres per world side at a Mercator ordinate (0 north … 1 south).
pub fn metres(y: f64) -> f64 {
    metres_on(EQUATOR, y)
}

/// The same on a body with another equator.
fn metres_on(circumference: f64, y: f64) -> f64 {
    circumference / (PI * (1.0 - 2.0 * y)).cosh()
}

/// Decodes the blob sent by the server. A tile without any height is an error.
pub fn prepare_terrain(id: TileId, blob: &[u8]) -> geoformat::Result<Terrain> {
    prepare_terrain_on(EQUATOR, id, blob)
}

/// The same for a body with an equator of `circumference` metres.
pub fn prepare_terrain_on(
    circumference: f64,
    id: TileId,
    blob: &[u8],
) -> geoformat::Result<Terrain> {
    build_on(circumference, id, HeightTile::decode(blob)?)
        .ok_or(geoformat::Error::Invalid("no heights in a tile"))
}

/// `None` when the tile holds no height at all.
pub fn build(id: TileId, tile: HeightTile) -> Option<Terrain> {
    build_on(EQUATOR, id, tile)
}

/// The same for a body with an equator of `circumference` metres.
pub fn build_on(circumference: f64, id: TileId, tile: HeightTile) -> Option<Terrain> {
    let mut heights = tile.heights().to_vec();
    let gaps = heights.iter().any(|h| h.is_nan());
    let mut unknown = Vec::new();
    let mut edge = Vec::new();
    if gaps {
        unknown = vec![0u8; heights.len().div_ceil(8)];
        for (i, h) in heights.iter().enumerate() {
            unknown[i / 8] |= u8::from(h.is_nan()) << (i % 8);
        }
        edge = shore(&heights);
        if !fill_gaps(&mut heights, SAMPLES) {
            return None;
        }
    }
    let n = f64::from(1u32 << id.z);
    let mut slopes = Vec::with_capacity(CELLS * CELLS);
    for row in 0..CELLS {
        let y = (f64::from(id.y) + (row as f64 + 0.5) / CELLS as f64) / n;
        // Two sums of two differences.
        let k = (0.5 / (metres_on(circumference, y) / n / CELLS as f64)) as f32;
        for col in 0..CELLS {
            let i = row * SAMPLES + col;
            let [a, b, c, d] = [i, i + 1, i + SAMPLES, i + SAMPLES + 1].map(|i| heights[i]);
            let mut s = [(b - a + d - c) * k, (c - a + d - b) * k];
            if gaps {
                let w = f32::from(edge[i].min(edge[i + SAMPLES + 1])) / f32::from(SHORE);
                s = s.map(|v| v * w * w * (3.0 - 2.0 * w));
            }
            slopes.push(s.map(half));
        }
    }
    Some(Terrain {
        range: span(&heights),
        heights,
        unknown,
        slopes,
    })
}

fn span(heights: &[f32]) -> [f32; 2] {
    heights
        .iter()
        .fold([f32::MAX, f32::MIN], |a, h| [a[0].min(*h), a[1].max(*h)])
}

impl Terrain {
    /// Height of the surface at `u`, `v` in 0..=1 from the north-west corner.
    pub fn at(&self, u: f64, v: f64) -> f64 {
        let (c, r, fx, fy) = cell(u, v);
        let i = r * SAMPLES + c;
        let h = |i: usize| f64::from(self.heights[i]);
        let top = h(i) + (h(i + 1) - h(i)) * fx;
        let low = h(i + SAMPLES) + (h(i + SAMPLES + 1) - h(i + SAMPLES)) * fx;
        top + (low - top) * fy
    }

    /// Like [`Terrain::at`], but only where the data itself has an answer.
    pub fn known(&self, u: f64, v: f64) -> Option<f64> {
        let (c, r, fx, fy) = cell(u, v);
        // The nearest sample decides, as in `HeightTile::sample`.
        let i = (r + usize::from(fy > 0.5)) * SAMPLES + c + usize::from(fx > 0.5);
        let missing = self
            .unknown
            .get(i / 8)
            .is_some_and(|b| b >> (i % 8) & 1 == 1);
        (!missing).then(|| self.at(u, v))
    }

    /// Slopes that the neighbour at (`dx`, `dy`) keeps in its rim, row by row.
    pub fn rim_for(&self, dx: i32, dy: i32) -> Vec<Slope> {
        let part = |d: i32| match d {
            1 => CELLS - RIM..CELLS,
            -1 => 0..RIM,
            _ => 0..CELLS,
        };
        part(dy)
            .flat_map(|r| part(dx).map(move |c| self.slopes[r * CELLS + c]))
            .collect()
    }

    /// The slope texture; its rim repeats the outermost cells until the
    /// neighbours are known.
    pub fn slope_texture(&self) -> Vec<Slope> {
        let inside = |i: usize| i.saturating_sub(RIM).min(CELLS - 1);
        (0..SLOPE_SIDE)
            .flat_map(|r| (0..SLOPE_SIDE).map(move |c| self.slopes[inside(r) * CELLS + inside(c)]))
            .collect()
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut o = Vec::with_capacity(self.bytes() + 1);
        o.push(u8::from(!self.unknown.is_empty()));
        o.extend_from_slice(bytemuck::cast_slice(&self.heights));
        o.extend_from_slice(bytemuck::cast_slice(&self.slopes));
        o.extend_from_slice(&self.unknown);
        o
    }

    pub fn from_bytes(b: &[u8]) -> Result<Self, Corrupt> {
        let mut c = Cursor::new(b);
        let gaps = c.u8()? != 0;
        let n = SAMPLES * SAMPLES;
        let mut heights = vec![0f32; n];
        bytemuck::cast_slice_mut(&mut heights).copy_from_slice(c.take(n * 4)?);
        let mut slopes = vec![[0u16; 2]; CELLS * CELLS];
        bytemuck::cast_slice_mut(&mut slopes).copy_from_slice(c.take(CELLS * CELLS * 4)?);
        let unknown = c.take(if gaps { n.div_ceil(8) } else { 0 })?.to_vec();
        if !c.is_empty() || heights.iter().any(|h| !h.is_finite()) {
            return Err(Corrupt("terrain"));
        }
        Ok(Self {
            range: span(&heights),
            heights,
            unknown,
            slopes,
        })
    }

    /// Bytes in main memory.
    pub fn bytes(&self) -> usize {
        size_of_val(&self.heights[..]) + size_of_val(&self.slopes[..]) + self.unknown.len()
    }
}

fn cell(u: f64, v: f64) -> (usize, usize, f64, f64) {
    let split = |t: f64| {
        let t = t.clamp(0.0, 1.0) * CELLS as f64;
        let i = (t as usize).min(CELLS - 1);
        (i, t - i as f64)
    };
    let ((c, fx), (r, fy)) = (split(u), split(v));
    (c, r, fx, fy)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: TileId = TileId {
        z: 11,
        x: 1461,
        y: 751,
    };

    fn tile(f: impl Fn(f32, f32) -> f32) -> HeightTile {
        let h = (0..SAMPLES * SAMPLES).map(|i| f((i % SAMPLES) as f32, (i / SAMPLES) as f32));
        HeightTile::new(h.collect()).unwrap()
    }

    fn unhalf(h: u16) -> f32 {
        let v = f32::from_bits(
            (u32::from(h & 0x7fff) << 13) + if h & 0x7fff == 0 { 0 } else { 112 << 23 },
        );
        if h & 0x8000 != 0 { -v } else { v }
    }

    #[test]
    fn slopes_are_true_metres_at_every_latitude() {
        for y in [100, 751, 1023] {
            let id = TileId { y, ..ID };
            let cell = metres((f64::from(y) + 0.5) / 2048.0) / 2048.0 / 256.0;
            // Rises 30 % to the east and falls 10 % to the south.
            let t = tile(|x, y| 2000.0 + (0.3 * x - 0.1 * y) * cell as f32);
            let t = build(id, t).unwrap();
            let s = t.slopes[128 * CELLS + 77].map(unhalf);
            assert!(
                (s[0] - 0.3).abs() < 2e-3 && (s[1] + 0.1).abs() < 2e-3,
                "{s:?}"
            );
        }
        // One degree of latitude is 111 km there.
        assert!((metres(0.5) - EQUATOR).abs() < 1e-6);
    }

    #[test]
    fn half_floats() {
        for v in [0.0, 1.0, -0.5, 0.3334, 1234.0, -7.25] {
            assert!((unhalf(half(v)) - v).abs() <= v.abs() / 1000.0, "{v}");
        }
        assert_eq!((half(1e-9), half(1e9)), (0, 0x7bff));
    }

    #[test]
    fn gaps_are_filled_but_stay_unknown() {
        let t = tile(|x, y| {
            if x > 100.0 {
                f32::NAN
            } else {
                500.0 + y * 40.0
            }
        });
        let t = build(ID, t).unwrap();
        assert!(t.heights.iter().all(|h| h.is_finite()));
        assert_eq!(t.at(1.0, 0.5), t.at(0.3, 0.5));
        assert_eq!(t.known(0.9, 0.5), None);
        assert!((t.known(0.2, 0.5).unwrap() - (500.0 + 128.0 * 40.0)).abs() < 1e-3);
        // The shade ends softly: slopes shrink towards the gap.
        let s = |c: usize| unhalf(t.slopes[40 * CELLS + c][1]);
        assert!(s(20) > 0.5 && s(97) < s(94) && s(94) < s(20) && s(105) == 0.0);
        assert!(build(ID, tile(|_, _| f32::NAN)).is_none());
    }

    #[test]
    fn transfer_and_damage() {
        let t = build(ID, tile(|x, y| if x + y < 9.0 { f32::NAN } else { x * y })).unwrap();
        let b = t.to_bytes();
        assert_eq!(Terrain::from_bytes(&b).unwrap(), t);
        for cut in [0, 1, 1000, b.len() - 1] {
            assert!(Terrain::from_bytes(&b[..cut]).is_err());
        }
        assert!(prepare_terrain(ID, &b[..500]).is_err());
    }

    #[test]
    fn rims_continue_the_neighbour() {
        // One slope field over two tiles side by side.
        let f = |x: f32, y: f32| (x * 0.05).sin() * 300.0 + y;
        let a = build(ID, tile(f)).unwrap();
        let b = build(TileId { x: ID.x + 1, ..ID }, tile(|x, y| f(x + 256.0, y))).unwrap();
        let rim = a.rim_for(1, 0);
        assert_eq!(rim.len(), RIM * CELLS);
        assert_eq!(rim[1], a.slopes[CELLS - 1]);
        assert_eq!(b.rim_for(-1, 0)[0], b.slopes[0]);
        assert_eq!(a.rim_for(1, 1).len(), RIM * RIM);
        assert_eq!(a.slope_texture().len(), SLOPE_SIDE * SLOPE_SIDE);
    }
}
