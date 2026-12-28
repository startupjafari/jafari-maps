//! Numbers of a dataset at true coordinates: heights, or a layer of values, in
//! whichever frame knows them best. See `docs/MOON.md`, section 2.

use crate::Result;
use geocore::mercator::MAX_LAT;
use geocore::{Body, Coord, Frame, TileId};
use geoformat::raster::{self, HeightTile};
use geoformat::{Container, FileKind};
use serde::Deserialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};

/// Decoded tiles that are kept: 64 MiB.
const KEPT: usize = 256;

#[derive(Deserialize)]
struct Meta {
    max_zoom: u8,
}

/// By the number of the set and the tile.
type Kept = HashMap<(usize, u64), Option<Arc<HeightTile>>>;

pub struct Grids {
    body: &'static Body,
    sets: Vec<(Frame, Container, u8)>,
    scale: f64,
    offset: f64,
    kept: Mutex<Kept>,
}

impl Grids {
    /// The files of the frames; at least one. What is stored is multiplied by
    /// `scale`, and `offset` is added.
    pub fn open(
        body: &'static Body,
        files: &[(Frame, &Path)],
        (scale, offset): (f64, f64),
    ) -> Result<Self> {
        let mut sets = Vec::new();
        for (frame, path) in files {
            let file = Container::open(path, FileKind::Raster)?;
            let meta: Meta = serde_json::from_slice(&file.section(*b"META")?)
                .map_err(|_| crate::Error::Damaged("META of a grid"))?;
            if meta.max_zoom > raster::MAX_ZOOM {
                return Err(crate::Error::Damaged("META of a grid"));
            }
            sets.push((*frame, file, meta.max_zoom));
        }
        if sets.is_empty() {
            return Err(crate::Error::Wrong("no file of numbers"));
        }
        Ok(Self {
            body,
            sets,
            scale,
            offset,
            kept: Mutex::default(),
        })
    }

    pub fn body(&self) -> &'static Body {
        self.body
    }

    fn tile(&self, set: usize, tile: TileId) -> Result<Option<Arc<HeightTile>>> {
        let key = (set, tile.key());
        let kept = || self.kept.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(t) = kept().get(&key) {
            return Ok(t.clone());
        }
        let blobs = self.sets[set].1.blobs(raster::BLOBS)?;
        let blob = blobs.get(tile.key())?;
        let found = blob.map(|b| HeightTile::decode(b).map(Arc::new));
        let found = found.transpose()?;
        let mut kept = kept();
        if kept.len() >= KEPT {
            kept.clear();
        }
        kept.insert(key, found.clone());
        Ok(found)
    }

    /// `None`: nothing is known there. `step`: metres between the points that
    /// are asked for, so that averages answer when these are far apart.
    pub fn at(&self, lon: f64, lat: f64, step: f64) -> Result<Option<f64>> {
        let mut choices = Vec::with_capacity(self.sets.len());
        for (i, (frame, _, deepest)) in self.sets.iter().enumerate() {
            let (l, p) = frame.forward(lon, lat);
            if p.abs() > MAX_LAT {
                continue;
            }
            let whole = self.body.circumference() * p.to_radians().cos() / raster::CELLS as f64;
            let grid = |z: u8| whole / f64::from(1u32 << z);
            let z = (0..*deepest).find(|z| grid(*z) <= step).unwrap_or(*deepest);
            choices.push((grid(z), i, Coord::from_degrees(l, p), z));
        }
        choices.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, set, at, z) in choices {
            let (tile, u, v) = raster::locate(at, z);
            if let Some(n) = self.tile(set, tile)?.and_then(|t| t.sample(u, v)) {
                return Ok(Some(f64::from(n) * self.scale + self.offset));
            }
        }
        Ok(None)
    }
}
