//! Layers of ready pictures (weather, aerial images) in tiles of the Mercator
//! world: which ones a view needs and what stands in for the missing ones.

use crate::camera::{View, World};
use crate::cover::{Coverage, Placement, base, cover, local_rect};
use crate::render::{GpuPicture, Renderer, Sheet};
use crate::sun::Sun;
use geocore::TileId;
use geocore::mercator::MAX_ZOOM;
use std::collections::HashMap;

/// Of the divider that the application puts on the map.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Side {
    #[default]
    Both,
    Left,
    Right,
}

impl Side {
    /// Whether a layer of this side is there on `half` of the map.
    pub fn on(self, half: Side) -> bool {
        self == Side::Both || half == Side::Both || self == half
    }
}

/// What the application says about a layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    /// Bounds and zooms of the tiles, 256 pixels each.
    pub data: Coverage,
    /// A part with deeper tiles, down to its `max_zoom`.
    pub detail: Option<Coverage>,
    pub opacity: f32,
    /// Not there at the first of these zooms of the map, whole at the second,
    /// which may be the smaller one.
    pub fade: Option<[f64; 2]>,
    pub order: i32,
    /// Lights: added to the map where the Sun is down, not there otherwise.
    pub night: bool,
    /// Colours of the north and the south pole, multiplied by their opacity: on
    /// the globe the edges of the Mercator world go over into them.
    pub poles: Option<[[f32; 4]; 2]>,
    /// Without a divider the layer is on the whole map.
    pub side: Side,
}

enum Slot {
    Ready {
        gpu: GpuPicture,
        used: u64,
        /// From before the layer changed: shown until its successor comes.
        stale: bool,
    },
    /// Nothing here, or a damaged file.
    Empty,
}

struct Layer {
    id: String,
    picture: Picture,
    /// Multiplies the opacity.
    share: f32,
    /// What the zoom leaves of it, 0..=1.
    here: f32,
    tiles: HashMap<TileId, Slot>,
    wanted: Vec<TileId>,
    /// Of [`BASE`], still to come. The view does not wait for them.
    ahead: Vec<TileId>,
}

/// A tile that lends its edge to one beside it.
struct Lent<'a> {
    source: TileId,
    gpu: &'a GpuPicture,
    /// Corner of the place beside, in units of that place, and its share.
    part: [f64; 2],
    share: f64,
}

/// Part of a loaded tile and the place it covers.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Patch {
    place: Placement,
    source: TileId,
}

#[derive(Default)]
pub struct Pictures {
    layers: Vec<Layer>,
}

/// Tiles have 256 pixels, those of the map 512.
const SHARPER: f64 = 1.0;
/// Width of the soft edge where a layer ends, CSS pixels on the ground.
const EDGE: f64 = 28.0;
/// ... but not more than this part of the layer.
const EDGE_SHARE: f64 = 0.08;
/// A layer is hidden when its first zoom is this much too detailed.
const SQUEEZE: f64 = 1.0;

/// Tiles down to this zoom are loaded before they are seen and stay while the
/// layer is on: after a fast zoom out the globe is whole at once. At most 21
/// tiles, 5.5 MB.
const BASE: u8 = 2;

/// Whether the Sun may be down somewhere in a tile.
fn dark(id: TileId, sun: Option<Sun>) -> bool {
    let Some(sun) = sun else { return false };
    let n = f64::from(1u32 << id.z);
    let at = World {
        x: (f64::from(id.x) + 0.5) / n,
        y: (f64::from(id.y) + 0.5) / n,
    };
    // Half a diagonal is less than this, whatever the latitude.
    let reach = 270.0 / n;
    reach > 90.0 || sun.local(at)[2].asin().to_degrees() < reach
}

fn up(id: TileId, levels: u8) -> TileId {
    TileId {
        z: id.z - levels,
        x: id.x >> levels,
        y: id.y >> levels,
    }
}

impl Picture {
    fn at(&self, zoom: f64) -> f32 {
        let Some([none, all]) = self.fade else {
            return 1.0;
        };
        if none == all {
            return f32::from(u8::from(zoom >= all));
        }
        ((zoom - none) / (all - none)).clamp(0.0, 1.0) as f32
    }

    /// Deepest zoom of the files at a place.
    fn deepest(&self, id: TileId) -> u8 {
        let last = self.data.max_zoom;
        match self.detail {
            Some(d) if id.z > last && d.overlaps(id) => d.max_zoom.max(last),
            _ => last,
        }
    }
}

impl Layer {
    /// Its coarse tiles stay loaded: from afar it is there. A layer that only
    /// waits for its turn, almost transparent, loads what the view needs.
    fn based(&self) -> bool {
        self.picture.opacity * self.share > 0.01 && self.picture.at(0.0) > 0.0
    }

    /// What is seen on the other side of an edge or a corner of a tile: the
    /// neighbour there, or a coarser tile that stands in for it.
    fn beside(&self, own: TileId, to: [i32; 2], round: bool) -> Option<Lent<'_>> {
        let n = 1i64 << own.z;
        let [x, y] = [
            i64::from(own.x) + i64::from(to[0]),
            i64::from(own.y) + i64::from(to[1]),
        ];
        let x = if round { x.rem_euclid(n) } else { x };
        if to == [0, 0] || !(0..n).contains(&x) || !(0..n).contains(&y) {
            return None;
        }
        let id = TileId {
            z: own.z,
            x: x as u32,
            y: y as u32,
        };
        for k in 0..=own.z - self.picture.data.min_zoom.min(own.z) {
            let source = up(id, k);
            match self.tiles.get(&source) {
                // One that lies under both has no edge here.
                Some(Slot::Ready { .. }) if k > 0 && source == up(own, k) => return None,
                Some(Slot::Ready { gpu, .. }) => {
                    let m = (1u32 << k) - 1;
                    return Some(Lent {
                        source,
                        gpu,
                        part: [f64::from(id.x & m), f64::from(id.y & m)],
                        share: 1.0 / f64::from(1u32 << k),
                    });
                }
                Some(Slot::Empty) if self.shallow(source) => return None,
                _ => {}
            }
        }
        None
    }

    fn ready(&self, id: TileId) -> bool {
        matches!(self.tiles.get(&id), Some(Slot::Ready { .. }))
    }

    fn places(&self, view: &View, sun: Option<Sun>) -> Vec<Placement> {
        let zoom = view.tile_zoom + SHARPER;
        if self.picture.opacity * self.share * self.here <= 0.0
            || zoom.floor() < f64::from(self.picture.data.min_zoom) - SQUEEZE
        {
            return Vec::new();
        }
        let mut fine = view.clone();
        fine.tile_zoom = zoom;
        // Deeper than the data: a stretched tile is drawn in small parts,
        // whose corners `f32` still holds exactly.
        let deep = Coverage {
            max_zoom: MAX_ZOOM,
            ..self.picture.data
        };
        let mut list = cover(&fine, &deep);
        list.retain(|p| deep.touches(p.id) && (!self.picture.night || dark(p.id, sun)));
        list
    }

    fn file(&self, id: TileId) -> TileId {
        up(id, id.z.saturating_sub(self.picture.deepest(id)))
    }

    /// Not a tile of the detail. Where the detail has nothing the shallow tiles
    /// are seen; where these have nothing there is nothing.
    fn shallow(&self, id: TileId) -> bool {
        id.z <= self.picture.data.max_zoom
    }

    fn update_wanted(&mut self, places: &[Placement], sun: Option<Sun>) {
        let mut list: Vec<TileId> = Vec::new();
        for p in places {
            let mut id = self.file(p.id);
            while !self.shallow(id) && matches!(self.tiles.get(&id), Some(Slot::Empty)) {
                id = up(id, 1);
            }
            let known = match self.tiles.get(&id) {
                Some(Slot::Ready { stale, .. }) => !stale,
                Some(Slot::Empty) => true,
                None => false,
            };
            if known || list.contains(&id) {
                continue;
            }
            // With nothing at all to show here, a coarse tile comes first.
            let least = self.picture.data.min_zoom;
            if id.z >= least + 2 && !(0..=id.z - least).any(|n| self.ready(up(id, n))) {
                let coarse = up(id, (id.z - least).min(3));
                if !self.tiles.contains_key(&coarse) && !list.contains(&coarse) {
                    list.insert(0, coarse);
                }
            }
            list.push(id);
        }
        self.wanted = list;
        self.ahead.clear();
        // Without the Sun lights are not there at all.
        if self.based() && (!self.picture.night || sun.is_some()) {
            let fresh = |id: &TileId| {
                let known = match self.tiles.get(id) {
                    Some(Slot::Ready { stale, .. }) => !stale,
                    Some(Slot::Empty) => true,
                    None => false,
                };
                !known && !self.wanted.contains(id)
            };
            self.ahead = base(&self.picture.data, BASE).filter(fresh).collect();
        }
    }

    /// Covers a place once: with its tile, with loaded finer ones, or with a
    /// part of a coarser one.
    fn patches(&self, place: Placement, deeper: u8, out: &mut Vec<Patch>) {
        let first = self.file(place.id);
        match self.tiles.get(&first) {
            Some(Slot::Ready { .. }) => {
                return out.push(Patch {
                    place,
                    source: first,
                });
            }
            Some(Slot::Empty) if self.shallow(first) => return,
            _ => {}
        }
        let finer = |id: TileId| {
            let kids = id.children();
            kids.iter().any(|k| self.ready(*k))
                || deeper > 1
                    && kids
                        .iter()
                        .any(|k| k.children().iter().any(|g| self.ready(*g)))
        };
        if deeper > 0 && first == place.id && finer(first) {
            for id in first.children() {
                self.patches(Placement { id, ..place }, deeper - 1, out);
            }
            return;
        }
        let mut id = first;
        while id.z > self.picture.data.min_zoom {
            id = up(id, 1);
            match self.tiles.get(&id) {
                Some(Slot::Ready { .. }) => return out.push(Patch { place, source: id }),
                Some(Slot::Empty) if self.shallow(id) => return,
                _ => {}
            }
        }
    }
}

impl Pictures {
    fn find(&mut self, id: &str) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|l| l.id == id)
    }

    /// `fresh`: the tiles have other contents now. The loaded ones stay until
    /// [`Pictures::expire`] if the new ones cover the same places.
    pub fn set(&mut self, id: &str, picture: Option<Picture>, fresh: bool) {
        let old = self.layers.iter().position(|l| l.id == id);
        let old = old.map(|i| (i, self.layers.remove(i)));
        let Some(picture) = picture else { return };
        let (at, mut layer) = match old {
            Some((i, l)) if l.picture.order == picture.order => (Some(i), l),
            Some((_, l)) => (None, l),
            None => {
                let l = Layer {
                    id: id.to_owned(),
                    picture,
                    share: 1.0,
                    here: 1.0,
                    tiles: HashMap::new(),
                    wanted: Vec::new(),
                    ahead: Vec::new(),
                };
                (None, l)
            }
        };
        if layer.picture.data != picture.data || layer.picture.detail != picture.detail {
            layer.tiles.clear();
        } else if fresh {
            layer.tiles.retain(|_, s| match s {
                Slot::Ready { stale, .. } => {
                    *stale = true;
                    true
                }
                Slot::Empty => false,
            });
        }
        layer.picture = picture;
        let at = at.unwrap_or_else(|| {
            self.layers
                .partition_point(|l| l.picture.order <= picture.order)
        });
        self.layers.insert(at, layer);
    }

    /// True when there is such a layer.
    pub fn set_opacity(&mut self, id: &str, share: f32) -> bool {
        self.find(id).map(|l| l.share = share).is_some()
    }

    /// Old contents must not pass for new ones when these do not come.
    pub fn expire(&mut self, id: &str) {
        if let Some(l) = self.find(id) {
            l.tiles
                .retain(|_, s| !matches!(s, Slot::Ready { stale: true, .. }));
        }
    }

    /// `None`: nothing here. A tile of a layer that is gone is dropped.
    pub fn arrived(&mut self, id: &str, tile: TileId, gpu: Option<GpuPicture>, frame: u64) {
        if let Some(l) = self.find(id) {
            l.wanted.retain(|w| *w != tile);
            l.ahead.retain(|w| *w != tile);
            let slot = gpu.map_or(Slot::Empty, |gpu| Slot::Ready {
                gpu,
                used: frame,
                stale: false,
            });
            l.tiles.insert(tile, slot);
        }
    }

    /// Whether a tile is one of the deepest, which are drawn larger than they
    /// are when the map comes nearer.
    pub fn stretched(&self, id: &str, tile: TileId) -> bool {
        let layer = self.layers.iter().find(|l| l.id == id);
        layer.is_some_and(|l| tile.z >= l.picture.data.max_zoom)
    }

    /// Makes the rims anew that a tile which has just come is a part of: its
    /// own one and those around it. Without them the filter ends at the edge of
    /// a tile, and a stretched picture shows a line there. `round`: the world
    /// goes on from its right edge to the left one.
    pub fn join(&self, id: &str, tile: TileId, round: bool, renderer: &Renderer) {
        let Some(l) = self.layers.iter().find(|l| l.id == id) else {
            return;
        };
        for (own, slot) in &l.tiles {
            let Slot::Ready { gpu, .. } = slot else {
                continue;
            };
            if !gpu.has_rim() || own.z < tile.z {
                continue;
            }
            let from: [[_; 3]; 3] = std::array::from_fn(|j| {
                std::array::from_fn(|i| l.beside(*own, [i as i32 - 1, j as i32 - 1], round))
            });
            let new = from.iter().flatten().flatten().any(|b| b.source == tile);
            if *own != tile && !new {
                continue;
            }
            let side = gpu.side as i32;
            renderer.write_picture_rim(gpu, |at| {
                let to = at.map(|v| i32::from(v >= side) - i32::from(v < 0));
                let there = at.map(|v| (f64::from(v) + 0.5) / f64::from(side));
                let lent = from[(to[1] + 1) as usize][(to[0] + 1) as usize].as_ref();
                let lent = lent.and_then(|b| {
                    let on = |k: usize| (there[k] - f64::from(to[k]) + b.part[k]) * b.share;
                    b.gpu.at_edge([on(0), on(1)])
                });
                // Where there is nothing the picture ends with its own edge.
                lent.or_else(|| gpu.at_edge(there.map(|v| v.clamp(0.0, 1.0))))
                    .unwrap_or_default()
            });
        }
    }

    pub fn wanted(&self, id: &str) -> &[TileId] {
        let layer = self.layers.iter().find(|l| l.id == id);
        layer.map_or(&[], |l| &l.wanted)
    }

    /// Coarse tiles that no view needs yet.
    pub fn ahead(&self, id: &str) -> &[TileId] {
        let layer = self.layers.iter().find(|l| l.id == id);
        layer.map_or(&[], |l| &l.ahead)
    }

    pub fn complete(&self) -> bool {
        self.layers.iter().all(|l| l.wanted.is_empty())
    }

    pub fn bytes(&self) -> usize {
        let slots = self.layers.iter().flat_map(|l| l.tiles.values());
        slots
            .map(|s| match s {
                Slot::Ready { gpu, .. } => gpu.bytes,
                Slot::Empty => 64,
            })
            .sum()
    }

    /// Chooses what to load and drops what was not seen for long.
    pub fn update(
        &mut self,
        view: &View,
        sun: Option<Sun>,
        frame: u64,
        budget: usize,
    ) -> Vec<Vec<Shown>> {
        let mut all = Vec::with_capacity(self.layers.len());
        for l in &mut self.layers {
            l.here = l.picture.at(view.camera.zoom);
            let places = l.places(view, sun);
            l.update_wanted(&places, sun);
            let mut list = Vec::new();
            for p in places {
                l.patches(p, 2, &mut list);
            }
            for p in &list {
                if let Some(Slot::Ready { used, .. }) = l.tiles.get_mut(&p.source) {
                    *used = frame;
                }
            }
            all.push(
                list.into_iter()
                    .map(|p| Shown {
                        patch: p,
                        area: l.area(view, p.place),
                    })
                    .collect(),
            );
        }
        self.evict(frame, budget);
        all
    }

    /// Nobody looks at these pictures now: nothing more is loaded, and what is
    /// over the budget goes.
    pub fn rest(&mut self, frame: u64, budget: usize) {
        for l in &mut self.layers {
            l.wanted.clear();
        }
        self.evict(frame, budget);
    }

    fn evict(&mut self, frame: u64, budget: usize) {
        let mut total = self.bytes();
        if total <= budget {
            return;
        }
        let mut old: Vec<(u64, usize, TileId, usize)> = Vec::new();
        for (i, l) in self.layers.iter().enumerate() {
            let based = l.based();
            for (id, s) in &l.tiles {
                match s {
                    Slot::Ready { gpu, used, .. } if *used < frame && !(based && id.z <= BASE) => {
                        old.push((*used, i, *id, gpu.bytes));
                    }
                    _ => {}
                }
            }
        }
        old.sort_unstable();
        for (_, i, id, bytes) in old {
            if total <= budget {
                break;
            }
            total -= bytes;
            self.layers[i].tiles.remove(&id);
        }
    }

    /// What to draw, the lowest first; `shown` is from [`Pictures::update`].
    pub fn sheets(&self, shown: &[Vec<Shown>]) -> Vec<Sheet<'_>> {
        let mut out = Vec::new();
        for (l, list) in self.layers.iter().zip(shown) {
            for Shown { patch: p, area } in list {
                let Some(Slot::Ready { gpu, .. }) = l.tiles.get(&p.source) else {
                    continue;
                };
                let d = p.place.id.z - p.source.z;
                let share = 1.0 / f64::from(1u32 << d);
                let m = (1u32 << d) - 1;
                let (from, part) = gpu.inner();
                out.push(Sheet {
                    place: p.place,
                    clip: area.clip,
                    bounds: area.bounds,
                    edge: area.edge,
                    gpu,
                    window: [
                        from + f64::from(p.place.id.x & m) * share * part,
                        from + f64::from(p.place.id.y & m) * share * part,
                        share * part / 4096.0,
                    ]
                    .map(|v| v as f32),
                    night: l.picture.night,
                    side: l.picture.side,
                    poles: l.picture.poles,
                    opacity: (l.picture.opacity * l.share * l.here).clamp(0.0, 1.0),
                });
            }
        }
        out
    }
}

pub struct Shown {
    patch: Patch,
    area: Area,
}

/// Where the layer lies, in units of one tile.
struct Area {
    /// The part of the tile inside the layer.
    clip: [f32; 4],
    bounds: [f32; 4],
    edge: f32,
}

impl Layer {
    fn area(&self, view: &View, p: Placement) -> Area {
        let (o, side) = local_rect(view, p);
        let corner = |w: World| {
            [
                (w.x + f64::from(p.wrap) - view.camera.center.x) * view.world_size,
                (w.y - view.camera.center.y) * view.world_size,
            ]
        };
        let (min, max) = (self.picture.data.min, self.picture.data.max);
        let (a, b) = (corner(min), corner(max));
        let unit = |v: f64, i: usize| (v - o[i]) / side * 4096.0;
        let ends = [unit(a[0], 0), unit(a[1], 1), unit(b[0], 0), unit(b[1], 1)];
        let span = (b[0] - a[0]).min(b[1] - a[1]) * EDGE_SHARE;
        // The edge of the world is not the edge of the data.
        let far = 1e7;
        let last = 1e-6;
        let open = [
            min.x <= last,
            min.y <= last,
            max.x >= 1.0 - last,
            max.y >= 1.0 - last,
        ];
        Area {
            clip: ends.map(|v| v.clamp(0.0, 4096.0) as f32),
            bounds: [0, 1, 2, 3].map(|i| match (open[i], i < 2) {
                (true, true) => -far as f32,
                (true, false) => far as f32,
                _ => ends[i].clamp(-far, far) as f32,
            }),
            edge: (EDGE.min(span) / side * 4096.0).max(1e-3) as f32,
        }
    }
}
