//! Tiles of the map: arrival, choice for a view, eviction.

use super::Engine;
use crate::camera::{Camera, View, World};
use crate::cover::{Coverage, Piece, Placement, WORLD_ZOOM, base, cover, resolve};
use crate::prepare::{Block, LabelSource, Prepared, prepare_blob};
use crate::relief;
use crate::render::GpuTile;
use geocore::TileId;
use geoformat::tile::Tile;
use std::collections::HashSet;
use std::sync::Arc;

/// Tiles of the map and of the heights down to this zoom are loaded before they
/// are seen and never leave: a fast zoom out ends on a whole globe. Five of
/// each kind.
pub(super) const BASE: u8 = 1;
/// As many tiles of a kind are loaded for places the camera will come to.
const SOON: usize = 160;

pub(super) enum Slot {
    Ready(Box<Loaded>),
    /// The server has nothing here.
    Empty,
    /// The data is damaged; asking again would not help.
    Broken,
}

pub(super) struct Loaded {
    pub(super) gpu: GpuTile,
    pub(super) labels: Vec<Arc<LabelSource>>,
    pub(super) blob: Vec<u8>,
    pub(super) blocks: Vec<Block>,
    /// What the buildings are painted with, see [`Engine::paint`].
    pub(super) painted: u64,
    pub(super) used: u64,
}

impl Slot {
    pub(super) fn gpu_bytes(&self) -> usize {
        match self {
            Self::Ready(t) => t.gpu.bytes,
            _ => 0,
        }
    }
}

impl Loaded {
    fn bytes(&self) -> usize {
        self.gpu.bytes + self.blob.len()
    }
}

impl Engine {
    /// Tiles to load, the most important first. A tile that disappears from
    /// this list is no longer needed: its download may be cancelled.
    pub fn wanted(&self) -> &[TileId] {
        &self.wanted
    }

    /// Coarse tiles of the map that no view needs yet; [`Engine::idle`] does
    /// not wait for them.
    pub fn ahead(&self) -> Vec<TileId> {
        // The overview is of the whole planet, whatever the bounds are.
        let world = Coverage {
            min: World { x: 0.0, y: 0.0 },
            max: World { x: 1.0, y: 1.0 },
            ..self.data
        };
        let new = |id: &TileId| !self.tiles.contains_key(id) && !self.wanted.contains(id);
        let overview = base(&world, BASE).filter(new);
        let soon = self.soon.iter().copied().filter(new);
        overview.chain(soon.filter(|id| id.z > BASE)).collect()
    }

    /// The same for the heights.
    pub fn terrain_ahead(&self) -> Vec<TileId> {
        let store = self.terrain.as_ref().filter(|_| self.relief_shown());
        store.map_or(Vec::new(), |s| {
            let new = |id: &TileId| !s.tiles.contains_key(id) && !self.terrain_wanted.contains(id);
            let overview = base(&s.data, BASE).filter(new);
            let soon = self.soon_terrain.iter().copied().filter(new);
            overview.chain(soon.filter(|id| id.z > BASE)).collect()
        })
    }

    /// The camera will come to these places: their tiles are loaded once
    /// nothing on the screen is waited for. Another call forgets the last one.
    pub fn expect(&mut self, cameras: &[Camera]) {
        if self.expect_round(cameras) {
            return;
        }
        self.expect_here(cameras);
    }

    pub(super) fn expect_here(&mut self, cameras: &[Camera]) {
        let mut soon: Vec<TileId> = Vec::new();
        let mut heights: Vec<TileId> = Vec::new();
        for c in cameras {
            let c = c.sanitized(&self.viewport, self.space());
            let view = View::new(c, self.viewport, self.space());
            soon.extend(
                cover(&view, &self.data)
                    .iter()
                    .map(|p| self.data.source(p.id)),
            );
            if let Some(s) = self.terrain.as_ref().filter(|_| self.relief_shown()) {
                heights.extend(s.wanted(&s.places(&view, false)));
            }
        }
        for list in [&mut soon, &mut heights] {
            let mut seen = HashSet::new();
            list.retain(|id| seen.insert(*id));
            list.truncate(SOON);
        }
        (self.soon, self.soon_terrain) = (soon, heights);
    }

    /// A tile prepared by [`crate::prepare::prepare`] elsewhere.
    pub fn tile_ready(&mut self, id: TileId, p: Prepared, blob: Vec<u8>) {
        let slot = self.loaded(p, blob);
        self.arrived(id, slot);
    }

    pub(super) fn loaded(&self, p: Prepared, blob: Vec<u8>) -> Slot {
        Slot::Ready(Box::new(Loaded {
            gpu: self.renderer.upload(&p),
            labels: p.labels.into_iter().map(Arc::new).collect(),
            blob,
            blocks: p.blocks,
            painted: 0,
            used: self.frame,
        }))
    }

    /// A blob as the server sent it; prepared on this thread.
    pub fn tile_blob(&mut self, id: TileId, blob: Vec<u8>) -> geoformat::Result<()> {
        match prepare_blob(id.z, &blob) {
            Ok(p) => {
                self.tile_ready(id, p, blob);
                Ok(())
            }
            Err(e) => {
                self.tile_broken(id);
                Err(e)
            }
        }
    }

    pub fn tile_empty(&mut self, id: TileId) {
        self.arrived(id, Slot::Empty);
    }

    pub fn tile_broken(&mut self, id: TileId) {
        self.arrived(id, Slot::Broken);
    }

    pub(super) fn arrived(&mut self, id: TileId, s: Slot) {
        // One that is loaded ahead changes nothing on the screen.
        let calm = self.wanted.is_empty() && !self.dirty && id.z <= BASE;
        let unseen = calm || self.soon.contains(&id) && !self.wanted.contains(&id);
        // Once: one that had to make room again is not asked for before it is seen.
        self.soon.retain(|w| *w != id);
        self.wanted.retain(|w| *w != id);
        self.tiles.insert(id, s);
        self.decoded.retain(|d| d.0 != id);
        if unseen {
            return;
        }
        self.edition += 1;
        self.dirty = true;
        self.place_again = true;
    }

    fn drawable(&self, id: TileId) -> bool {
        match self.tiles.get(&id) {
            Some(Slot::Ready(_)) => true,
            // An empty overview tile means no data, not empty land.
            Some(Slot::Empty) => id.z > WORLD_ZOOM && self.data.touches(id),
            _ => false,
        }
    }

    pub(super) fn pieces(&self, view: &View) -> (Vec<Placement>, Vec<Piece>) {
        let want = cover(view, &self.data);
        let mut pieces = resolve(&want, |id| self.drawable(id));
        pieces.retain(|p| matches!(self.tiles.get(&p.place.id), Some(Slot::Ready(_))));
        (want, pieces)
    }

    pub(super) fn update_wanted(&mut self, want: &[Placement]) {
        let mut list: Vec<TileId> = Vec::new();
        for p in want {
            let id = self.data.source(p.id);
            if self.tiles.contains_key(&id) || list.contains(&id) {
                continue;
            }
            // With nothing at all to show here, a coarse tile comes first.
            let up = |n: u8| TileId {
                z: id.z - n,
                x: id.x >> n,
                y: id.y >> n,
            };
            let known = (1..=id.z.min(6)).any(|n| self.drawable(up(n)));
            if !known && id.z >= self.data.min_zoom + 3 {
                let coarse = up(3);
                if !self.tiles.contains_key(&coarse) && !list.contains(&coarse) {
                    list.insert(0, coarse);
                }
            }
            list.push(id);
        }
        self.wanted = list;
    }

    pub(super) fn evict(&mut self) {
        let mut total = 0;
        // Last use, kind, tile, size.
        let mut old: Vec<(u64, u8, TileId, usize)> = Vec::new();
        for (kind, map) in [(0, &self.tiles), (1, &self.contours)] {
            for (id, s) in map {
                let Slot::Ready(t) = s else {
                    total += 64;
                    continue;
                };
                total += t.bytes();
                if t.used < self.frame && (kind != 0 || id.z > BASE) {
                    old.push((t.used, kind, *id, t.bytes()));
                }
            }
        }
        for (id, s) in self.terrain.iter().flat_map(|t| &t.tiles) {
            let relief::Slot::Ready(h) = s else {
                total += 64;
                continue;
            };
            total += h.bytes();
            if h.used < self.frame && id.z > BASE {
                old.push((h.used, 2, *id, h.bytes()));
            }
        }
        if total <= self.budget {
            return;
        }
        old.sort_unstable();
        for (_, kind, id, bytes) in old {
            if total <= self.budget {
                break;
            }
            total -= bytes;
            match (kind, &mut self.terrain) {
                (0, _) => drop(self.tiles.remove(&id)),
                (1, _) => drop(self.contours.remove(&id)),
                (_, Some(t)) => drop(t.tiles.remove(&id)),
                _ => {}
            }
        }
    }

    pub fn tile_count(&self) -> usize {
        self.tiles
            .values()
            .filter(|s| matches!(s, Slot::Ready(_)))
            .count()
    }

    pub fn gpu_bytes(&self) -> usize {
        let tiles: usize = self
            .tiles
            .values()
            .chain(self.contours.values())
            .map(Slot::gpu_bytes)
            .sum();
        tiles
            + self.parked_bytes()
            + self.terrain_bytes()
            + self.pictures.bytes()
            + self.effects.bytes()
            + self.renderer.shared_bytes()
    }

    pub(super) fn decode(&mut self, id: TileId) -> Option<Arc<Tile>> {
        if let Some((_, t)) = self.decoded.iter().find(|d| d.0 == id) {
            return Some(t.clone());
        }
        let Some(Slot::Ready(t)) = self.tiles.get(&id) else {
            return None;
        };
        let tile = Arc::new(Tile::from_blob(&t.blob).ok()?);
        if self.decoded.len() >= 4 {
            self.decoded.remove(0);
        }
        self.decoded.push((id, tile.clone()));
        Some(tile)
    }
}
