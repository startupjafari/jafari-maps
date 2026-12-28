//! Loaded terrain tiles and what the current view needs of them.

use crate::camera::{Camera, Space, View, Viewport, World};
use crate::contour;
use crate::cover::{Coverage, Piece, Placement, cover, resolve};
use crate::engine::POLAR_OVERVIEW;
use crate::render::{GpuTerrain, Plot, Renderer};
use crate::terrain::Terrain;
use geocore::TileId;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

/// Ways to show heights; all of them are off at first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Relief {
    /// Shaded slopes.
    pub shading: bool,
    /// Lines of equal height.
    pub contours: bool,
    /// Mountains rise when the map is tilted.
    pub surface: bool,
}

impl Relief {
    pub fn any(self) -> bool {
        self.shading || self.contours || self.surface
    }
}

pub enum Slot {
    Ready(Box<Hill>),
    /// No data here, or damaged data: a coarser tile has to do.
    Empty,
}

pub struct Hill {
    pub tile: Arc<Terrain>,
    pub gpu: Option<GpuTerrain>,
    raised: bool,
    pub used: u64,
}

impl Hill {
    pub fn bytes(&self) -> usize {
        self.tile.bytes() + self.gpu.as_ref().map_or(0, |g| g.bytes)
    }
}

/// How much deeper than the data the surface is cut: its grid of 64 cells
/// then meets every one of the 256 cells of a tile.
const DEEPER: u8 = 2;

pub struct Store {
    pub data: Coverage,
    /// When it is there, only this part of the data is deeper than the overview
    /// of a polar frame.
    pub detail: Option<Coverage>,
    pub tiles: HashMap<TileId, Slot>,
    /// The last answer of [`Store::places`]: it is asked for twice a frame.
    chosen: RefCell<Option<(Chosen, Vec<Placement>)>>,
}

/// What a choice of places depends on.
#[derive(Clone, Debug, PartialEq)]
struct Chosen {
    camera: Camera,
    viewport: Viewport,
    space: Space,
    peaks: [f64; 2],
    caps: bool,
    everywhere: bool,
}

fn up(id: TileId, levels: u8) -> TileId {
    TileId {
        z: id.z - levels,
        x: id.x >> levels,
        y: id.y >> levels,
    }
}

impl Store {
    pub fn new(min: World, max: World, max_zoom: u8) -> Self {
        let data = Coverage {
            min,
            max,
            min_zoom: 0,
            max_zoom: max_zoom.min(geoformat::raster::MAX_ZOOM),
        };
        Self {
            data,
            detail: None,
            tiles: HashMap::new(),
            chosen: RefCell::default(),
        }
    }

    fn ready(&self, id: TileId) -> Option<&Hill> {
        match self.tiles.get(&id) {
            Some(Slot::Ready(h)) => Some(h),
            _ => None,
        }
    }

    /// The deepest tile for `id` that a file can have.
    fn file(&self, id: TileId) -> TileId {
        let last = match self.detail {
            Some(d) if id.z > POLAR_OVERVIEW && !d.overlaps(id) => POLAR_OVERVIEW,
            _ => self.data.max_zoom,
        };
        up(id, id.z.saturating_sub(last))
    }

    /// Textures on the GPU.
    pub fn gpu_bytes(&self) -> usize {
        let one = |s: &Slot| match s {
            Slot::Ready(h) => h.gpu.as_ref().map_or(0, |g| g.bytes),
            Slot::Empty => 0,
        };
        self.tiles.values().map(one).sum()
    }

    /// Placements of the surface, nearest first. Those without data are kept
    /// when `everywhere`: a raised map must not have holes.
    pub fn places(&self, view: &View, everywhere: bool) -> Vec<Placement> {
        let deep = Coverage {
            max_zoom: self.data.max_zoom + DEEPER,
            ..self.data
        };
        let now = Chosen {
            camera: view.camera,
            viewport: view.viewport,
            space: view.space,
            peaks: view.peaks(),
            caps: view.caps,
            everywhere,
        };
        let mut chosen = self.chosen.borrow_mut();
        if let Some((_, list)) = chosen.as_ref().filter(|c| c.0 == now) {
            return list.clone();
        }
        let mut list = cover(view, &deep);
        list.retain(|p| everywhere || self.data.touches(p.id));
        *chosen = Some((now, list.clone()));
        list
    }

    /// The deepest loaded tile that contains `id`.
    pub fn source(&self, id: TileId) -> Option<TileId> {
        if !self.data.touches(id) {
            return None;
        }
        let first = id.z.saturating_sub(self.data.max_zoom);
        (first..=id.z)
            .map(|n| up(id, n))
            .find(|t| self.ready(*t).is_some())
    }

    /// The tile to load for `id`; `None` when nothing better exists.
    fn missing(&self, id: TileId) -> Option<TileId> {
        let mut t = self.file(id);
        loop {
            match self.tiles.get(&t) {
                None => return Some(t),
                Some(Slot::Ready(_)) => return None,
                // Coarser tiles reach over the end of the data.
                Some(Slot::Empty) => t = t.parent()?,
            }
        }
    }

    pub fn wanted(&self, places: &[Placement]) -> Vec<TileId> {
        let mut list: Vec<TileId> = Vec::new();
        for p in places.iter().filter(|p| self.data.touches(p.id)) {
            let Some(id) = self.missing(p.id) else {
                continue;
            };
            if list.contains(&id) {
                continue;
            }
            if id.z >= 3 && self.source(id).is_none() {
                let coarse = up(id, 3);
                if !self.tiles.contains_key(&coarse) && !list.contains(&coarse) {
                    list.insert(0, coarse);
                }
            }
            list.push(id);
        }
        list
    }

    pub fn arrived(&mut self, id: TileId, tile: Option<Terrain>, frame: u64) {
        let slot = tile.map_or(Slot::Empty, |t| {
            Slot::Ready(Box::new(Hill {
                tile: Arc::new(t),
                gpu: None,
                raised: false,
                used: frame,
            }))
        });
        self.tiles.insert(id, slot);
    }

    /// Makes sure that a tile has its textures. True if they are new.
    pub fn attach(&mut self, renderer: &Renderer, id: TileId, raised: bool, frame: u64) -> bool {
        let Some(Slot::Ready(h)) = self.tiles.get_mut(&id) else {
            return false;
        };
        h.used = frame;
        if h.gpu.is_some() && (h.raised || !raised) {
            return false;
        }
        h.gpu = Some(renderer.upload_terrain(&h.tile, raised));
        h.raised = raised;
        // The rims of this tile, and the rims of its neighbours.
        let n = 1i64 << id.z;
        for dy in -1i32..=1 {
            for dx in -1i32..=1 {
                let y = i64::from(id.y) + i64::from(dy);
                if (dx, dy) == (0, 0) || !(0..n).contains(&y) {
                    continue;
                }
                let x = (i64::from(id.x) + i64::from(dx)).rem_euclid(n);
                let other = TileId {
                    z: id.z,
                    x: x as u32,
                    y: y as u32,
                };
                let (Some(me), Some(it)) = (self.ready(id), self.ready(other)) else {
                    continue;
                };
                if let Some(g) = &me.gpu {
                    renderer.write_rim(g, dx, dy, &it.tile.rim_for(-dx, -dy));
                }
                if let Some(g) = &it.gpu {
                    renderer.write_rim(g, -dx, -dy, &me.tile.rim_for(dx, dy));
                }
            }
        }
        true
    }

    /// The loaded terrain behind a map tile.
    pub fn plot(&self, place: Placement) -> Plot<'_> {
        let source = self.source(place.id);
        let window = source.map_or([0.0; 3], |s| {
            let d = place.id.z - s.z;
            let part = 1.0 / (1u32 << d) as f32;
            let m = (1u32 << d) - 1;
            [
                (place.id.x & m) as f32 * part,
                (place.id.y & m) as f32 * part,
                part / 4096.0,
            ]
        });
        Plot {
            place,
            tile: source.and_then(|s| self.ready(s)?.gpu.as_ref()),
            window,
        }
    }

    fn part(w: World, z: u8) -> (TileId, f64, f64) {
        let n = f64::from(1u32 << z);
        let (x, y) = (w.x.rem_euclid(1.0) * n, w.y.clamp(0.0, 1.0 - 1e-12) * n);
        let id = TileId {
            z,
            x: x as u32,
            y: y as u32,
        };
        (id, x.fract(), y.fract())
    }

    /// Height of the surface as it is drawn, gaps filled in.
    pub fn height(&self, w: World) -> Option<f64> {
        (0..=self.data.max_zoom).rev().find_map(|z| {
            let (id, u, v) = Self::part(w, z);
            self.ready(id).map(|h| h.tile.at(u, v))
        })
    }

    /// Height from the best loaded tile, if the data knows it.
    pub fn elevation(&self, w: World) -> Option<f64> {
        for z in (0..=self.data.max_zoom).rev() {
            let (id, u, v) = Self::part(w, z);
            match self.tiles.get(&id) {
                Some(Slot::Ready(h)) => return h.tile.known(u, v),
                // Coarser tiles are wrong beyond the end of the data.
                Some(Slot::Empty) => return None,
                None => {}
            }
        }
        None
    }

    /// Contour tiles to make for a view, and the pieces that can be drawn now.
    pub fn contours(
        &self,
        view: &View,
        known: impl Fn(TileId) -> bool,
        ready: impl Fn(TileId) -> bool,
    ) -> (Vec<TileId>, Vec<Piece>) {
        let deep = Coverage {
            max_zoom: contour::MAX_ZOOM,
            ..self.data
        };
        let mut want = cover(view, &deep);
        want.retain(|p| p.id.z >= contour::MIN_ZOOM && self.data.touches(p.id));
        let mut pieces = resolve(&want, &known);
        pieces.retain(|p| ready(p.place.id));
        let mut list: Vec<TileId> = Vec::new();
        for p in &want {
            if !known(p.id) && !list.contains(&p.id) {
                list.push(p.id);
            }
        }
        (list, pieces)
    }

    /// Zoom of the terrain tile that contours of `zoom` are made from.
    pub fn contour_source(&self, zoom: u8) -> u8 {
        zoom.min(self.data.max_zoom)
    }
}
