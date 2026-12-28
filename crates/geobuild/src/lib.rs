//! Jafari GeoCore build pipeline: OSM to feature and tile files.
//!
//! Everything that grows with the size of a country goes through a temporary
//! file ([`extsort`], [`nodes`]); memory holds only indexes and small batches.

mod cities;
pub mod classify;
pub mod clean;
pub mod clip;
pub mod coast;
pub mod compose;
pub mod extsort;
pub mod features;
pub mod lean;
pub mod light;
pub mod manifest;
pub mod nodes;
pub mod repack;
pub mod rings;
pub mod seas;
pub mod simplify;
pub mod split;
pub mod terrain;
pub mod territory;
pub mod tiles;
pub mod topology;
pub mod world;

pub use features::{Own, build_features, build_own_features};
pub use tiles::{TileOptions, build_tiles};

use serde::Serialize;
use std::collections::BTreeMap;

/// Reports the current step and the fraction done, from any thread.
pub type Progress<'a> = &'a (dyn Fn(&str, f32) + Sync);

/// What a build produced and what it cost.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    /// Features written, by class name.
    pub classes: BTreeMap<String, u64>,
    /// Source objects that could not be used, by reason.
    pub dropped: BTreeMap<String, u64>,
    /// Per zoom, for tiles.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub zooms: Vec<ZoomStats>,
    pub bytes: u64,
    pub seconds: f64,
    /// Largest resident memory of the process so far, bytes (Linux only).
    pub peak_memory: Option<u64>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ZoomStats {
    pub zoom: u8,
    pub tiles: u64,
    pub bytes: u64,
    pub max_bytes: u64,
    pub max_tile: String,
    pub features: u64,
}

impl ZoomStats {
    fn count(&mut self, tile: geocore::TileId, blob: &[u8]) {
        let bytes = blob.len() as u64;
        self.tiles += 1;
        self.bytes += bytes;
        if bytes > self.max_bytes {
            self.max_bytes = bytes;
            self.max_tile = format!("{}/{}/{}", tile.z, tile.x, tile.y);
        }
    }
}

impl Stats {
    fn finish(&mut self, out: &std::path::Path, start: std::time::Instant) -> anyhow::Result<()> {
        self.bytes = std::fs::metadata(out)?.len();
        self.seconds = start.elapsed().as_secs_f64();
        self.peak_memory = peak_memory();
        Ok(())
    }
}

fn add(map: &mut BTreeMap<String, u64>, key: &str, n: u64) {
    match map.get_mut(key) {
        Some(v) => *v += n,
        None => drop(map.insert(key.to_owned(), n)),
    }
}

fn peak_memory() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = text.lines().find(|l| l.starts_with("VmHWM:"))?;
    line.split_whitespace()
        .nth(1)?
        .parse::<u64>()
        .ok()
        .map(|k| k * 1024)
}
