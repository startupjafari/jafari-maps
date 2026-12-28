//! Heights above sea level: the open terrain file, decoded tiles in memory and
//! the height profile of a route. The contract is in `docs/TERRAIN.md`, the
//! choice of the numbers below in `docs/API.md`.

use crate::data::TileSet;
use rayon::prelude::*;

use anyhow::{Context, ensure};
use geocore::{Coord, TileId, geodesy};
use geoformat::raster::{self, HeightTile, SAMPLES};
use geoformat::{Container, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// The deepest zoom of every frame there are heights in.
#[derive(Clone, Copy, Debug, Serialize, PartialEq)]
pub struct MaxZooms {
    pub main: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub north: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub south: Option<u8>,
}

/// What `/datasets` says about the terrain of a dataset.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub struct TerrainInfo {
    pub max_zoom: u8,
    /// West, south, east, north in degrees.
    pub bbox: [f64; 4],
    /// Of another body: the frames there are heights in.
    #[serde(skip_deserializing, skip_serializing_if = "<[_]>::is_empty")]
    pub frames: &'static [&'static str],
    /// Of another body: polar frames are often finer than the main one.
    #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
    pub max_zooms: Option<MaxZooms>,
}

pub struct TerrainSet {
    pub tiles: Arc<TileSet>,
    pub info: TerrainInfo,
    /// Tells the tiles of different files apart in the cache.
    id: u64,
}

impl TerrainSet {
    pub fn open(path: &Path, blake3: &str) -> anyhow::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let file = Container::open(path, FileKind::Raster)?;
        let info: TerrainInfo =
            serde_json::from_slice(&file.section(*b"META")?).context("bad META")?;
        let [w, s, e, n] = info.bbox;
        // Written so that NaN fails too.
        ensure!(
            w >= -180.0 && e <= 180.0 && s >= -90.0 && n <= 90.0 && w < e && s < n,
            "META has a bad bbox"
        );
        ensure!(info.max_zoom <= raster::MAX_ZOOM, "META has a bad max_zoom");
        Ok(Self {
            tiles: Arc::new(TileSet::new(file, raster::BLOBS, blake3)?),
            info,
            id: NEXT.fetch_add(1, Relaxed),
        })
    }

    fn covers(&self, [lon, lat]: [f64; 2]) -> bool {
        let [w, s, e, n] = self.info.bbox;
        (w..=e).contains(&lon) && (s..=n).contains(&lat)
    }
}

type Key = (u64, u64);

#[derive(Default)]
struct Entries {
    map: HashMap<Key, (Arc<HeightTile>, u64)>,
    clock: u64,
}

/// Decoded tiles of all datasets; the least recently used ones go first.
pub struct HeightCache {
    capacity: usize,
    entries: Mutex<Entries>,
}

impl HeightCache {
    const TILE_BYTES: usize = SAMPLES * SAMPLES * size_of::<f32>();

    pub fn new(bytes: usize) -> Self {
        Self {
            capacity: bytes / Self::TILE_BYTES,
            entries: Mutex::default(),
        }
    }

    pub fn tile(
        &self,
        set: &TerrainSet,
        tile: TileId,
    ) -> geoformat::Result<Option<Arc<HeightTile>>> {
        let key = (set.id, tile.key());
        {
            let mut e = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            e.clock += 1;
            let now = e.clock;
            if let Some((t, used)) = e.map.get_mut(&key) {
                *used = now;
                return Ok(Some(t.clone()));
            }
        }
        // Decoded without the lock: at worst two threads do the same work.
        let Some(blob) = set.tiles.get(tile)? else {
            return Ok(None);
        };
        let t = Arc::new(HeightTile::decode(&blob)?);
        if self.capacity > 0 {
            let mut e = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            // A few hundred entries at most: a scan costs less than decoding.
            while e.map.len() >= self.capacity
                && let Some(k) = e.map.iter().min_by_key(|(_, v)| v.1).map(|(k, _)| *k)
            {
                e.map.remove(&k);
            }
            let now = e.clock;
            e.map.insert(key, (t.clone(), now));
        }
        Ok(Some(t))
    }
}

/// Reads many heights of one file. Keeps the last tile, so neighbouring points
/// need neither the lock nor another look at the index.
pub struct Sampler<'a> {
    set: &'a TerrainSet,
    cache: &'a HeightCache,
    last: Option<(TileId, Option<Arc<HeightTile>>)>,
}

impl<'a> Sampler<'a> {
    pub fn new(set: &'a TerrainSet, cache: &'a HeightCache) -> Self {
        Self {
            set,
            cache,
            last: None,
        }
    }

    /// Metres; `None`: unknown. Only the deepest zoom is asked: it is complete,
    /// and the coarse ones reach kilometres beyond the edge of the data, where
    /// they can be wrong by the height of a mountain.
    pub fn height(&mut self, p: [f64; 2]) -> geoformat::Result<Option<f64>> {
        if !self.set.covers(p) {
            return Ok(None);
        }
        let at = Coord::from_degrees(p[0], p[1]);
        let (tile, u, v) = raster::locate(at, self.set.info.max_zoom);
        let found = match &self.last {
            Some((t, found)) if *t == tile => found,
            _ => {
                let found = self.cache.tile(self.set, tile)?;
                &self.last.insert((tile, found)).1
            }
        };
        let h = found.as_ref().and_then(|t| t.sample(u, v));
        Ok(h.map(f64::from))
    }
}

/// Tiles that are decoded at once for a long line.
const AT_ONCE: usize = 64;

/// Where heights come from.
pub trait Ground {
    fn height(&mut self, p: [f64; 2]) -> geoformat::Result<Option<f64>>;

    /// Heights along a line.
    fn heights(&mut self, line: &[[f64; 2]]) -> geoformat::Result<Vec<Option<f64>>> {
        line.iter().map(|p| self.height(*p)).collect()
    }
}

impl Ground for Sampler<'_> {
    fn height(&mut self, p: [f64; 2]) -> geoformat::Result<Option<f64>> {
        Sampler::height(self, p)
    }

    fn heights(&mut self, line: &[[f64; 2]]) -> geoformat::Result<Vec<Option<f64>>> {
        let tile = |p: &[f64; 2]| {
            let at = Coord::from_degrees(p[0], p[1]);
            raster::locate(at, self.set.info.max_zoom).0
        };
        let mut out = Vec::with_capacity(line.len());
        // Across a country a road passes hundreds of tiles, and to decode one
        // takes milliseconds.
        let mut rest = line;
        while !rest.is_empty() {
            let mut tiles: Vec<TileId> = Vec::new();
            let mut n = 0;
            for p in rest {
                if self.set.covers(*p) && tiles.last() != Some(&tile(p)) {
                    if tiles.len() == AT_ONCE {
                        break;
                    }
                    tiles.push(tile(p));
                }
                n += 1;
            }
            let (part, after) = rest.split_at(n);
            rest = after;
            let mut distinct = tiles.clone();
            distinct.sort_unstable_by_key(|t| t.key());
            distinct.dedup();
            // Kept here: the cache may be smaller than this.
            let found: HashMap<u64, Option<Arc<HeightTile>>> = (distinct.into_par_iter())
                .map(|t| Ok((t.key(), self.cache.tile(self.set, t)?)))
                .collect::<geoformat::Result<_>>()?;
            for p in part {
                let at = Coord::from_degrees(p[0], p[1]);
                let (t, u, v) = raster::locate(at, self.set.info.max_zoom);
                let t = self.set.covers(*p).then(|| found.get(&t.key())).flatten();
                let h = t.and_then(|t| t.as_ref()?.sample(u, v));
                out.push(h.map(f64::from));
            }
        }
        Ok(out)
    }
}

/// Several files: the first that knows a height tells it.
impl Ground for Vec<Sampler<'_>> {
    fn height(&mut self, p: [f64; 2]) -> geoformat::Result<Option<f64>> {
        for s in self {
            if let Some(h) = s.height(p)? {
                return Ok(Some(h));
            }
        }
        Ok(None)
    }

    fn heights(&mut self, line: &[[f64; 2]]) -> geoformat::Result<Vec<Option<f64>>> {
        let mut out = vec![None; line.len()];
        for s in self {
            let open: Vec<usize> = (0..out.len()).filter(|i| out[*i].is_none()).collect();
            let points: Vec<_> = open.iter().map(|i| line[*i]).collect();
            for (i, h) in open.into_iter().zip(s.heights(&points)?) {
                out[i] = h;
            }
        }
        Ok(out)
    }
}

/// Points in the answer.
const POINTS: usize = 200;
/// Distance between the samples the climb is counted from, metres: that of
/// the source data.
const STEP: f64 = 30.0;
/// On longer routes the samples are farther apart.
const MAX_SAMPLES: usize = 20_000;
/// Heights are averaged this far to both sides, metres.
const SMOOTH: f64 = 100.0;
/// A smaller rise or fall is not told from the noise of the model, metres.
const THRESHOLD: f64 = 10.0;

#[derive(Debug, Serialize, PartialEq)]
pub struct Elevation {
    /// Metres from the start of the route.
    distance: Vec<f64>,
    height: Vec<Option<f64>>,
    ascent: i64,
    descent: i64,
    min: i64,
    max: i64,
}

/// The height profile along `line`. `structures` are the stretches on bridges
/// and in tunnels, pairs of indexes into `line`: the model shows the ground
/// (or the water) there and not the road, so the height goes straight from end
/// to end. `None`: no height is known anywhere on the route.
pub fn profile(
    sampler: &mut impl Ground,
    line: &[[f64; 2]],
    structures: &[(u32, u32)],
) -> geoformat::Result<Option<Elevation>> {
    if line.is_empty() {
        return Ok(None);
    }
    let mut at = Vec::with_capacity(line.len());
    let mut total = 0.0;
    at.push(total);
    for w in line.windows(2) {
        let c = |p: [f64; 2]| Coord::from_degrees(p[0], p[1]);
        total += geodesy::distance(c(w[0]), c(w[1]));
        at.push(total);
    }
    let n = ((total / STEP).ceil() as usize + 1).clamp(2, MAX_SAMPLES);
    let step = total / (n - 1) as f64;
    let mut points = Vec::with_capacity(n);
    let mut v = 0;
    for i in 0..n {
        let d = step * i as f64;
        while v + 2 < at.len() && at[v + 1] < d {
            v += 1;
        }
        let next = (v + 1).min(line.len() - 1);
        let len = at[next] - at[v];
        let t = if len > 0.0 {
            ((d - at[v]) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mix = |k: usize| line[v][k] + (line[next][k] - line[v][k]) * t;
        points.push([mix(0), mix(1)]);
    }
    let mut heights = sampler.heights(&points)?;
    for &(a, b) in structures {
        let (a, b) = (a as usize, b as usize);
        let (Some(&from), Some(&to)) = (at.get(a), at.get(b)) else {
            continue;
        };
        if from >= to {
            continue;
        }
        let ends = (sampler.height(line[a])?, sampler.height(line[b])?);
        let first = (from / step) as usize;
        for (i, h) in heights.iter_mut().enumerate().skip(first) {
            let d = step * i as f64;
            if d >= to {
                break;
            }
            if d > from {
                *h = match ends {
                    (Some(x), Some(y)) => Some(x + (y - x) * (d - from) / (to - from)),
                    _ => None,
                };
            }
        }
    }
    smooth(&mut heights, step);
    Ok(summary(&heights, step))
}

/// A moving average over [`SMOOTH`] to both sides. Towards the ends of the
/// known stretches the window shrinks evenly, so a steady slope stays as it is.
fn smooth(heights: &mut [Option<f64>], step: f64) {
    if step <= 0.0 {
        return;
    }
    let reach = (SMOOTH / step) as usize;
    let mut sums = Vec::new();
    for run in heights.chunk_by_mut(|a, b| a.is_some() == b.is_some()) {
        if run[0].is_none() {
            continue;
        }
        sums.clear();
        sums.push(0.0);
        let mut sum = 0.0;
        for h in run.iter().flatten() {
            sum += h;
            sums.push(sum);
        }
        let last = run.len() - 1;
        for (i, h) in run.iter_mut().enumerate() {
            let r = reach.min(i).min(last - i);
            *h = Some((sums[i + r + 1] - sums[i - r]) / (2 * r + 1) as f64);
        }
    }
}

/// Rise and fall between turning points. A turn counts only once the height
/// has moved away from it by [`THRESHOLD`], and then counts in full.
fn climb(mut heights: impl Iterator<Item = f64>) -> (f64, f64) {
    let (mut up, mut down) = (0.0, 0.0);
    let Some(first) = heights.next() else {
        return (up, down);
    };
    // The last turning point and the extremes seen since.
    let (mut base, mut low, mut high) = (first, first, first);
    let mut way = 0; // 1: rising, -1: falling, 0: not known yet
    for h in heights {
        low = low.min(h);
        high = high.max(h);
        if way >= 0 && high - h >= THRESHOLD {
            if way > 0 {
                up += high - base;
            }
            (base, low, way) = (high, h, -1);
        } else if way <= 0 && h - low >= THRESHOLD {
            if way < 0 {
                down += base - low;
            }
            (base, high, way) = (low, h, 1);
        }
    }
    match way {
        1 => up += high - base,
        -1 => down += base - low,
        _ => {}
    }
    (up, down)
}

pub fn summary(heights: &[Option<f64>], step: f64) -> Option<Elevation> {
    let known = || {
        let all = heights.iter().enumerate();
        all.filter_map(|(i, h)| Some((i, (*h)?)))
    };
    let low = known().min_by(|a, b| a.1.total_cmp(&b.1))?;
    let high = known().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let n = heights.len().min(POINTS);
    let mut keep: Vec<usize> = (0..n).map(|i| i * (heights.len() - 1) / (n - 1)).collect();
    // The thinned profile still shows the top and the bottom; its ends stay.
    for (i, _) in [low, high] {
        if let Err(next) = keep.binary_search(&i) {
            let free = |k: &usize| (1..n - 1).contains(k) && keep[*k] != low.0;
            if let Some(k) = [next, next - 1].into_iter().find(free) {
                keep[k] = i;
            }
        }
    }
    let tenth = |v: f64| (v * 10.0).round() / 10.0;
    let (ascent, descent) = climb(known().map(|k| k.1));
    Some(Elevation {
        distance: keep.iter().map(|i| tenth(*i as f64 * step)).collect(),
        height: keep.iter().map(|i| heights[*i].map(tenth)).collect(),
        ascent: ascent.round() as i64,
        descent: descent.round() as i64,
        min: low.1.round() as i64,
        max: high.1.round() as i64,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Repeatable noise in -1..1.
    fn noise(i: usize) -> f64 {
        let h = blake3::hash(&i.to_le_bytes());
        f64::from(h.as_bytes()[0]) / 127.5 - 1.0
    }

    fn known(h: impl Iterator<Item = f64>) -> Vec<Option<f64>> {
        h.map(Some).collect()
    }

    #[test]
    fn noise_does_not_add_up() {
        // 30 km flat with 4 m of noise, then the same on a climb of 900 m.
        for slope in [0.0, 0.9] {
            let raw: Vec<f64> = (0..1001)
                .map(|i| 700.0 + slope * i as f64 + 4.0 * noise(i))
                .collect();
            let naive: f64 = raw.windows(2).map(|w| (w[1] - w[0]).max(0.0)).sum();
            assert!(naive > 1000.0, "{naive}");
            let mut h = known(raw.into_iter());
            smooth(&mut h, STEP);
            let e = summary(&h, STEP).unwrap();
            let want = slope * 1000.0;
            assert!((e.ascent as f64 - want).abs() <= 8.0, "{e:?}");
            assert_eq!(e.descent, 0);
        }
    }

    #[test]
    fn real_hills_count_in_full() {
        // Up 50, down 30, up 20, with a wiggle of 9 that is ignored.
        let h = [100.0, 130.0, 121.0, 150.0, 120.0, 140.0, 131.5];
        assert_eq!(climb(h.into_iter()), (70.0, 30.0));
        let back = h.into_iter().rev();
        assert_eq!(climb(back), (30.0, 70.0));
        assert_eq!(climb([5.0, 14.9, 5.0].into_iter()), (0.0, 0.0));
        assert_eq!(climb([5.0, 15.0].into_iter()), (10.0, 0.0));
        assert_eq!(climb(std::iter::empty()), (0.0, 0.0));
    }

    #[test]
    fn smoothing_keeps_slopes_and_gaps() {
        let mut h = known((0..50).map(|i| f64::from(i) * 3.0));
        h[20] = None;
        let before = h.clone();
        smooth(&mut h, STEP);
        for (a, b) in h.iter().zip(&before) {
            assert_eq!(a.is_some(), b.is_some());
            assert!((a.unwrap_or(0.0) - b.unwrap_or(0.0)).abs() < 1e-9);
        }
    }

    #[test]
    fn thinning_keeps_the_ends_and_the_extremes() {
        let mut h = known((0..5000).map(|i| 500.0 + f64::from(i % 7)));
        (h[1234], h[1236], h[4999]) = (Some(1500.4), Some(-20.0), None);
        let e = summary(&h, 10.0).unwrap();
        assert_eq!((e.distance.len(), e.height.len()), (POINTS, POINTS));
        assert_eq!((e.distance[0], e.distance[199]), (0.0, 49_990.0));
        assert!(e.distance.is_sorted());
        assert_eq!((e.min, e.max), (-20, 1500));
        assert!(e.height.contains(&Some(1500.4)) && e.height.contains(&Some(-20.0)));
        assert_eq!(e.height[199], None);
        assert_eq!(summary(&[None, None], 10.0), None);
    }
}
