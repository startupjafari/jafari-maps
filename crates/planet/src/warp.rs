//! Samples of sources on the grid of tiles of a frame.
//!
//! A sample depends on its place alone, never on the tile it is computed for:
//! tiles that share an edge agree there, whatever is computed first, and the
//! map closes at 180° and at the poles. Where the source is finer than the
//! grid a sample is the mean of the ground it stands for.

#[cfg(test)]
mod tests;

use crate::read::{Raster, Reader};
use anyhow::{Result, ensure};
use geocore::mercator::{TileId, unproject};
use geocore::{Body, Frame};
use std::sync::{Arc, OnceLock};

/// Steps on a side of a tile.
pub const SIDE: usize = 256;
/// Poles in frames of their own: the true latitude down to which there is
/// more than the overview, and the deepest zoom of that.
pub const POLAR_FROM: f64 = 60.0;
pub const OVERVIEW: u8 = 4;
/// Most places along a side of a sample that its mean is made of. They are
/// spread evenly, so far coarser samples are still means, of a selection.
const MOST: usize = 24;
/// Step of the small copies of large sources: finer than the overview.
const SMALL: f64 = 360.0 / 5760.0;

/// How the samples of a tile lie on its square.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    /// On the corners, 257 on a side, shared with the neighbours: heights.
    Corners,
    /// In the middle of 256 squares on a side: pictures.
    Centres,
}

impl Layout {
    pub const fn side(self) -> usize {
        match self {
            Self::Corners => SIDE + 1,
            Self::Centres => SIDE,
        }
    }
}

/// A source with the part of the ground it is good for.
pub struct Part {
    pub raster: Raster,
    /// Latitude, by its absolute value, where the source begins to count, and
    /// where it alone counts; the hemisphere follows from its map. Equal
    /// numbers below zero: everywhere.
    pub from: f64,
    pub full: f64,
    /// See [`Sources::prepare`].
    small: OnceLock<Option<Raster>>,
}

impl Part {
    pub fn everywhere(raster: Raster) -> Self {
        Self {
            raster,
            from: -1.0,
            full: -1.0,
            small: OnceLock::new(),
        }
    }

    /// Of a polar map: comes in over the outer tenth of its latitudes.
    pub fn polar(raster: Raster, edge: f64) -> Self {
        let full = edge + (90.0 - edge) * 0.1;
        Self {
            raster,
            from: edge,
            full,
            small: OnceLock::new(),
        }
    }

    fn weight(&self, lat: f64) -> f64 {
        let up = lat.abs();
        if self.full < 0.0 || up >= self.full {
            return 1.0;
        }
        if up <= self.from {
            return 0.0;
        }
        let t = (up - self.from) / (self.full - self.from);
        t * t * (3.0 - 2.0 * t)
    }
}

/// Sources one over another: the first one below, each next one where it has
/// something to say.
pub struct Sources {
    parts: Arc<Vec<Part>>,
    bands: usize,
    radius: f64,
    /// Numbers that are names are never averaged.
    names: bool,
    /// Taken from every number, and what the rest is divided by.
    shift: (f64, f64),
}

impl Sources {
    pub fn new(parts: Vec<Part>, body: &Body, names: bool) -> Result<Self> {
        let bands = parts.first().map_or(0, |p| p.raster.bands);
        ensure!(bands > 0, "no sources");
        ensure!(
            parts.iter().all(|p| p.raster.bands == bands),
            "sources with other numbers of bands"
        );
        Ok(Self {
            parts: Arc::new(parts),
            bands,
            radius: body.radius,
            names,
            shift: (0.0, 1.0),
        })
    }

    /// The same with numbers as a file keeps them: `v * scale + offset` is
    /// what they are here.
    pub fn stored_as(&self, scale: f64, offset: f64) -> Self {
        Self {
            parts: self.parts.clone(),
            shift: (offset, scale),
            ..*self
        }
    }

    pub fn bands(&self) -> usize {
        self.bands
    }

    /// The zoom whose samples at the middle of the map are no further from
    /// each other than those of the finest source, within a tenth.
    pub fn best_zoom(&self, frame: Frame) -> u8 {
        // Only the pole of a frame sees the maps of its pole.
        let finest = (self.parts.iter())
            .filter(|p| match (p.raster.grid, frame) {
                (crate::read::Grid::Cylindrical { .. }, _) => true,
                (crate::read::Grid::Stereographic { south, .. }, f) => {
                    f == if south { Frame::South } else { Frame::North }
                }
            })
            .map(|p| p.raster.grid.spacing(self.radius))
            .fold(f64::INFINITY, f64::min);
        let whole = std::f64::consts::TAU * self.radius / SIDE as f64;
        (whole / (finest * 1.1)).log2().ceil().clamp(0.0, 22.0) as u8
    }

    /// `false`: nothing of the sources is in this tile. Maps of a pole alone
    /// leave most of the deep tiles empty.
    pub fn reach(&self, frame: Frame, t: TileId) -> bool {
        self.parts.iter().any(|p| {
            let r = &p.raster;
            let Some((south, edge)) = r.grid.edge(r.width, r.height) else {
                return true;
            };
            let up = match (frame, south) {
                (Frame::Main, _) => {
                    let n = 2f64.powi(t.z.into());
                    let lat = |y: u32| unproject(0.0, f64::from(y) / n).1;
                    if south { -lat(t.y + 1) } else { lat(t.y) }
                }
                (Frame::North, false) | (Frame::South, true) => nearest_to_pole(t),
                _ => return true,
            };
            // Half a degree for the samples around the edge.
            up >= edge - 0.5
        })
    }

    /// Reads large sources once into small copies. Away from its pole a polar
    /// frame has only the overview, and that lies over the whole body: without
    /// them every tile of it goes through all of a file.
    pub fn prepare(&self) -> Result<()> {
        if !self.names {
            for p in self.parts.iter().filter(|p| p.small.get().is_none()) {
                let small = p.raster.overview(SMALL)?;
                let _ = p.small.set(small);
            }
        }
        Ok(())
    }

    pub fn warper(&self, frame: Frame) -> Warper<'_> {
        Warper {
            sources: self,
            frame,
            readers: self.parts.iter().map(|p| p.raster.reader()).collect(),
            small: (self.parts.iter())
                .map(|p| Some(p.small.get()?.as_ref()?.reader()))
                .collect(),
            one: vec![0.0; self.bands],
            mean: vec![(0.0, 0.0); self.bands],
            left: vec![1.0; self.bands],
        }
    }
}

/// For one thread.
pub struct Warper<'a> {
    sources: &'a Sources,
    frame: Frame,
    readers: Vec<Reader<'a>>,
    small: Vec<Option<Reader<'a>>>,
    one: Vec<f32>,
    mean: Vec<(f64, f64)>,
    /// The part of a sample that no source has given yet.
    left: Vec<f64>,
}

impl Warper<'_> {
    /// Numbers of a sample of zoom `z`: its place on the map of the frame, in
    /// samples from the left and the upper edge.
    pub fn sample(&mut self, z: u8, x: f64, y: f64, out: &mut [f32]) -> Result<()> {
        let n = SIDE as f64 * 2f64.powi(z.into());
        let place = |x: f64, y: f64| {
            let (lon, lat) = unproject((x / n).rem_euclid(1.0), y / n);
            self.frame.inverse(lon, lat)
        };
        self.left.fill(1.0);
        out.fill(0.0);
        let (lon, lat) = place(x, y);
        // Of the map, not of the ground: Mercator grows with the latitude.
        let apart = std::f64::consts::TAU * self.sources.radius / n
            * unproject(0.5, y / n).1.to_radians().cos();
        let sources = self.sources;
        // From the upper one down: what is covered is not read below, and a map
        // of the whole body is slow to read around a pole.
        let overview = self.frame != Frame::Main && z <= OVERVIEW;
        let readers = self.readers.iter_mut().zip(&mut self.small);
        for (part, (reader, small)) in sources.parts.iter().zip(readers).rev() {
            let weight = part.weight(lat);
            if weight == 0.0 {
                continue;
            }
            if self.sources.names {
                if weight < 0.5 {
                    continue;
                }
                reader.nearest(lon, lat, &mut self.one)?;
                for ((out, v), left) in out.iter_mut().zip(&self.one).zip(&mut self.left) {
                    if !v.is_nan() && *left > 0.0 {
                        (*out, *left) = (*v, 0.0);
                    }
                }
                if self.left.iter().all(|l| *l == 0.0) {
                    break;
                }
                continue;
            }
            let reader = match small {
                Some(small) if overview => small,
                _ => reader,
            };
            let spacing = reader.raster().grid.spacing(self.sources.radius);
            let k = ((apart / spacing).round() as usize).clamp(1, MOST);
            if k == 1 {
                reader.sample(lon, lat, &mut self.one)?;
            } else {
                self.mean.fill((0.0, 0.0));
                let at = |i: usize| (i as f64 + 0.5) / k as f64 - 0.5;
                for (i, j) in (0..k).flat_map(|j| (0..k).map(move |i| (i, j))) {
                    let (lon, lat) = place(x + at(i), y + at(j));
                    reader.sample(lon, lat, &mut self.one)?;
                    for (m, v) in self.mean.iter_mut().zip(&self.one) {
                        if !v.is_nan() {
                            m.0 += f64::from(*v);
                            m.1 += 1.0;
                        }
                    }
                }
                let half = (k * k) as f64 * 0.5;
                for (one, m) in self.one.iter_mut().zip(&self.mean) {
                    *one = if m.1 >= half {
                        (m.0 / m.1) as f32
                    } else {
                        f32::NAN
                    };
                }
            }
            for ((out, v), left) in out.iter_mut().zip(&self.one).zip(&mut self.left) {
                if !v.is_nan() {
                    *out += (f64::from(*v) * weight * *left) as f32;
                    *left *= 1.0 - weight;
                }
            }
            if self.left.iter().all(|l| *l == 0.0) {
                break;
            }
        }
        for (out, left) in out.iter_mut().zip(&self.left) {
            // Over a gap of the lower source there was nothing to mix.
            *out = match *left {
                0.0 => *out,
                1.0 => f32::NAN,
                left => (f64::from(*out) / (1.0 - left)) as f32,
            };
        }
        if sources.shift != (0.0, 1.0) {
            for v in out {
                *v = ((f64::from(*v) - sources.shift.0) / sources.shift.1) as f32;
            }
        }
        Ok(())
    }

    /// All samples of a tile, rows from the north, the bands of a sample
    /// together. `NaN`: not known.
    pub fn tile(&mut self, t: TileId, layout: Layout) -> Result<Vec<f32>> {
        let (side, bands) = (layout.side(), self.sources.bands);
        let mut out = vec![f32::NAN; side * side * bands];
        for (i, v) in out.chunks_exact_mut(bands).enumerate() {
            let (x, y) = position(t, layout, i % side, i / side);
            self.sample(t.z, x, y, v)?;
        }
        Ok(out)
    }
}

/// Place of a sample of a tile on the map of its zoom, in samples.
pub fn position(t: TileId, layout: Layout, col: usize, row: usize) -> (f64, f64) {
    let shift = match layout {
        Layout::Corners => 0.0,
        Layout::Centres => 0.5,
    };
    let at = |tile: u32, i: usize| (u64::from(tile) * SIDE as u64 + i as u64) as f64 + shift;
    (at(t.x, col), at(t.y, row))
}

/// Whether a map of a frame has this tile: the main one has all, those of the
/// poles the overview and what is near their pole.
pub fn is_built(frame: Frame, t: TileId) -> bool {
    if frame == Frame::Main || t.z <= OVERVIEW {
        return true;
    }
    nearest_to_pole(t) >= POLAR_FROM
}

/// Latitude in a polar frame of the point of a tile that is nearest to its
/// pole, which is at 0, 0 there.
fn nearest_to_pole(t: TileId) -> f64 {
    let n = 2f64.powi(t.z.into());
    let (w, north) = unproject(f64::from(t.x) / n, f64::from(t.y) / n);
    let (e, south) = unproject(f64::from(t.x + 1) / n, f64::from(t.y + 1) / n);
    let nearest = |a: f64, b: f64| 0f64.clamp(a.min(b), a.max(b)).to_radians();
    let (lon, lat) = (nearest(w, e), nearest(south, north));
    (lat.cos() * lon.cos()).asin().to_degrees()
}

/// All tiles of a zoom that a frame has, in the order of the file.
pub fn tiles(frame: Frame, z: u8) -> Vec<TileId> {
    let n = 1u32 << z;
    // Only the middle of a polar frame: 30° are a little more than a twelfth
    // of the map to each side.
    let range = if frame == Frame::Main || z <= OVERVIEW {
        0..n
    } else {
        let reach = (f64::from(n) * 0.0875).ceil() as u32 + 1;
        (n / 2).saturating_sub(reach)..(n / 2 + reach).min(n)
    };
    let mut out: Vec<TileId> = range
        .clone()
        .flat_map(|y| range.clone().filter_map(move |x| TileId::new(z, x, y)))
        .filter(|t| is_built(frame, *t))
        .collect();
    out.sort_unstable_by_key(|t| t.key());
    out
}
