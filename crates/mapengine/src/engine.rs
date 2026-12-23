//! The map: state, tiles and frames. The host calls [`Engine::frame`] when
//! [`Engine::needs_frame`] says so, fetches [`Engine::wanted`] tiles and hands
//! them over; nothing here blocks or does I/O.

use crate::anim::{Animation, Inertia};
use crate::camera::{Camera, Padding, Projection, View, Viewport, World, smoothstep};
use crate::cover::{Coverage, Piece, Placement, WORLD_ZOOM, cover, resolve};
use crate::labels::{Labels, Language, Quads, Scene};
use crate::overlay::{Built, Overlay, Overlays};
use crate::pick::{self, Picked};
use crate::prepare::{LabelSource, Prepared, prepare_blob};
use crate::render::{Frame, GpuTile, Renderer};
use crate::style::{self, Group, Row, Theme, Visible};
use geocore::{FeatureId, TileId};
use geoformat::tile::Tile;
use std::collections::HashMap;
use std::sync::Arc;

enum Slot {
    Ready(Box<Loaded>),
    /// The server has nothing here.
    Empty,
    /// The data is damaged; asking again would not help.
    Broken,
}

struct Loaded {
    gpu: GpuTile,
    labels: Vec<Arc<LabelSource>>,
    blob: Vec<u8>,
    used: u64,
}

impl Loaded {
    fn bytes(&self) -> usize {
        self.gpu.bytes + self.blob.len()
    }
}

/// Labels are placed again at most this often while the map moves, ms.
const PLACE_EVERY: f64 = 180.0;

pub struct Engine {
    camera: Camera,
    viewport: Viewport,
    projection: Projection,
    theme: Theme,
    language: Language,
    visible: Visible,
    data: Coverage,
    buildings_3d: bool,
    /// Follows `buildings_3d` smoothly.
    raise: f32,
    reduced_motion: bool,

    animation: Option<Animation>,
    inertia: Option<Inertia>,

    tiles: HashMap<TileId, Slot>,
    /// Bytes the loaded tiles may take before old ones are dropped.
    pub budget: usize,
    frame: u64,
    wanted: Vec<TileId>,
    decoded: Vec<(TileId, Arc<Tile>)>,

    labels: Labels,
    placed_at: f64,
    placed_view: Option<Camera>,
    place_again: bool,

    overlays: Overlays,
    built: Option<Built>,

    renderer: Renderer,
    dirty: bool,
    fading: bool,
    last: f64,
}

impl Engine {
    pub fn new(renderer: Renderer, viewport: Viewport, data: Coverage) -> Self {
        Self {
            camera: Camera::default().sanitized(&viewport, Projection::Mercator),
            viewport,
            projection: Projection::Mercator,
            theme: Theme::Dark,
            language: Language::Ru,
            visible: Visible([true; 5]),
            data,
            buildings_3d: true,
            raise: 1.0,
            reduced_motion: false,
            animation: None,
            inertia: None,
            tiles: HashMap::new(),
            budget: 256 << 20,
            frame: 0,
            wanted: Vec::new(),
            decoded: Vec::new(),
            labels: Labels::default(),
            placed_at: f64::MIN,
            placed_view: None,
            place_again: true,
            overlays: Overlays::default(),
            built: None,
            renderer,
            dirty: true,
            fading: false,
            last: 0.0,
        }
    }

    // ------------------------------------------------------------- state --

    pub fn camera(&self) -> Camera {
        self.camera
    }

    pub fn view(&self) -> View {
        View::new(self.camera, self.viewport, self.projection)
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    fn set(&mut self, c: Camera) {
        let c = c.sanitized(&self.viewport, self.projection);
        if c != self.camera {
            self.camera = c;
            self.dirty = true;
        }
    }

    /// Stops every motion, for example when a finger touches the map.
    pub fn stop(&mut self) {
        self.animation = None;
        self.inertia = None;
    }

    pub fn jump(&mut self, c: Camera) {
        self.stop();
        self.set(c);
    }

    pub fn ease(&mut self, c: Camera, now: f64, ms: f64) {
        self.stop();
        let c = c.sanitized(&self.viewport, self.projection);
        if self.reduced_motion || ms <= 0.0 {
            return self.set(c);
        }
        self.animation = Some(Animation::ease(self.camera, c, now, ms));
        self.dirty = true;
    }

    pub fn fly(&mut self, c: Camera, now: f64) {
        self.stop();
        let c = c.sanitized(&self.viewport, self.projection);
        if self.reduced_motion {
            return self.set(c);
        }
        self.animation = Some(Animation::fly(self.camera, c, now, self.viewport.width));
        self.dirty = true;
    }

    /// Where a running animation goes, or the current camera.
    pub fn target(&self) -> Camera {
        self.animation.map_or(self.camera, |a| a.target())
    }

    /// Moves so that the ground at `from` comes to `to` (CSS pixels).
    pub fn drag(&mut self, from: [f64; 2], to: [f64; 2]) {
        let view = self.view();
        let anchor = view.unproject_any(from);
        self.set(view.center_for_anchor(anchor, to, self.projection));
    }

    /// Changes zoom, bearing and pitch while the ground at `at` stays put.
    pub fn adjust(&mut self, at: [f64; 2], zoom: f64, bearing: f64, pitch: f64) {
        let anchor = self.view().unproject_any(at);
        let mut c = self.camera;
        c.zoom += zoom;
        c.bearing += bearing;
        c.pitch += pitch;
        let c = c.sanitized(&self.viewport, self.projection);
        let view = View::new(c, self.viewport, self.projection);
        self.set(view.center_for_anchor(anchor, at, self.projection));
    }

    /// Lets the map glide on; speeds are per millisecond.
    pub fn fling(&mut self, pan: [f64; 2], zoom: f64, bearing: f64, anchor: [f64; 2], now: f64) {
        self.stop();
        if !self.reduced_motion {
            self.inertia = Some(Inertia {
                pan,
                zoom,
                anchor,
                bearing,
                last: now,
            });
            self.dirty = true;
        }
    }

    pub fn resize(&mut self, width: f64, height: f64, ratio: f64) {
        let ok = |v: f64| {
            if v.is_finite() {
                v.clamp(1.0, 16384.0)
            } else {
                1.0
            }
        };
        self.viewport.width = ok(width);
        self.viewport.height = ok(height);
        self.viewport.ratio = ratio.clamp(0.5, 8.0);
        self.dirty = true;
        self.place_again = true;
        self.set(self.camera);
    }

    pub fn set_padding(&mut self, p: Padding) {
        self.viewport.padding = p;
        self.dirty = true;
        self.place_again = true;
        self.set(self.camera);
    }

    pub fn set_theme(&mut self, t: Theme) {
        self.dirty |= t != self.theme;
        self.theme = t;
    }

    pub fn set_language(&mut self, l: Language) {
        if l != self.language {
            self.language = l;
            self.dirty = true;
            self.place_again = true;
        }
    }

    pub fn set_visible(&mut self, g: Group, on: bool) {
        self.visible.0[g as usize] = on;
        self.dirty = true;
        self.place_again = true;
    }

    pub fn set_buildings_3d(&mut self, on: bool) {
        self.buildings_3d = on;
        self.dirty = true;
    }

    pub fn set_projection(&mut self, p: Projection) {
        self.projection = p;
        self.dirty = true;
        self.place_again = true;
        self.set(self.camera);
    }

    pub fn set_reduced_motion(&mut self, on: bool) {
        self.reduced_motion = on;
    }

    pub fn set_overlay(&mut self, id: &str, o: Option<Overlay>) {
        self.overlays.set(id, o);
        self.dirty = true;
    }

    // ------------------------------------------------------------- tiles --

    /// Tiles to load, the most important first. A tile that disappears from
    /// this list is no longer needed: its download may be cancelled.
    pub fn wanted(&self) -> &[TileId] {
        &self.wanted
    }

    /// A tile prepared by [`crate::prepare::prepare`] elsewhere.
    pub fn tile_ready(&mut self, id: TileId, p: Prepared, blob: Vec<u8>) {
        let gpu = self.renderer.upload(&p);
        let labels = p.labels.into_iter().map(Arc::new).collect();
        let slot = Loaded {
            gpu,
            labels,
            blob,
            used: self.frame,
        };
        self.arrived(id, Slot::Ready(Box::new(slot)));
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

    fn arrived(&mut self, id: TileId, s: Slot) {
        self.wanted.retain(|w| *w != id);
        self.tiles.insert(id, s);
        self.decoded.retain(|d| d.0 != id);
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

    fn pieces(&self, view: &View) -> (Vec<Placement>, Vec<Piece>) {
        let want = cover(view, &self.data);
        let mut pieces = resolve(&want, |id| self.drawable(id));
        pieces.retain(|p| matches!(self.tiles.get(&p.place.id), Some(Slot::Ready(_))));
        (want, pieces)
    }

    fn update_wanted(&mut self, want: &[Placement]) {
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

    fn evict(&mut self) {
        let mut total: usize = self
            .tiles
            .values()
            .map(|s| {
                if let Slot::Ready(t) = s {
                    t.bytes()
                } else {
                    64
                }
            })
            .sum();
        if total <= self.budget {
            return;
        }
        let mut old: Vec<(u64, TileId, usize)> = self
            .tiles
            .iter()
            .filter_map(|(id, s)| match s {
                Slot::Ready(t) if t.used < self.frame => Some((t.used, *id, t.bytes())),
                _ => None,
            })
            .collect();
        old.sort_unstable();
        for (_, id, bytes) in old {
            if total <= self.budget {
                break;
            }
            total -= bytes;
            self.tiles.remove(&id);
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
            .map(|s| {
                if let Slot::Ready(t) = s {
                    t.gpu.bytes
                } else {
                    0
                }
            })
            .sum();
        tiles + self.renderer.shared_bytes()
    }

    // ------------------------------------------------------------ frames --

    /// True while the camera moves by itself.
    pub fn moving(&self) -> bool {
        self.animation.is_some() || self.inertia.is_some()
    }

    /// False when the picture on the screen is up to date.
    pub fn needs_frame(&self) -> bool {
        self.dirty || self.fading || self.moving()
    }

    fn advance(&mut self, now: f64) {
        if let Some(a) = self.animation {
            self.set(a.at(now));
            if a.finished(now) {
                self.animation = None;
            }
            self.dirty = true;
        }
        if let Some(mut i) = self.inertia {
            if let Some((pan, zoom, bearing)) = i.step(now) {
                if pan != [0.0; 2] {
                    self.drag(i.anchor, [i.anchor[0] + pan[0], i.anchor[1] + pan[1]]);
                }
                if zoom != 0.0 || bearing != 0.0 {
                    self.adjust(i.anchor, zoom, bearing, 0.0);
                }
                self.inertia = Some(i);
            } else {
                self.inertia = None;
            }
        }
    }

    fn growth(&self) -> f64 {
        let c = &self.camera;
        smoothstep(14.2, 15.4, c.zoom) * smoothstep(1.0, 24.0, c.pitch) * f64::from(self.raise)
    }

    fn rows(&self) -> Vec<Row> {
        style::rows(self.theme, self.camera.zoom as f32, self.visible)
    }

    /// Draws one frame. `now` is any monotonic clock in milliseconds.
    pub fn frame(&mut self, now: f64, target: &wgpu::TextureView, size: [u32; 2]) {
        let ms = (now - self.last).clamp(0.0, 100.0) as f32;
        self.last = now;
        self.advance(now);
        self.frame += 1;
        self.dirty = false;

        let goal = f32::from(u8::from(self.buildings_3d));
        let step = if self.reduced_motion { 1.0 } else { ms / 350.0 };
        self.raise += (goal - self.raise).clamp(-step, step);
        let rising = self.raise != goal;

        let view = self.view();
        let (want, pieces) = self.pieces(&view);
        self.update_wanted(&want);
        for p in &pieces {
            if let Some(Slot::Ready(t)) = self.tiles.get_mut(&p.place.id) {
                t.used = self.frame;
            }
        }
        self.evict();

        let moved = self.placed_view != Some(self.camera);
        let waiting =
            (self.place_again || moved) && now - self.placed_at < PLACE_EVERY && self.moving();
        let scene = Scene {
            view: &view,
            theme: self.theme,
            language: self.language,
            visible: self.visible,
        };
        if (self.place_again || moved)
            && now - self.placed_at
                >= PLACE_EVERY.min(if self.moving() { PLACE_EVERY } else { 60.0 })
        {
            let sources: Vec<(Piece, &[Arc<LabelSource>])> = pieces
                .iter()
                .filter_map(|p| match self.tiles.get(&p.place.id) {
                    Some(Slot::Ready(t)) => Some((*p, &t.labels[..])),
                    _ => None,
                })
                .collect();
            self.labels.place(&scene, &sources);
            self.placed_at = now;
            self.placed_view = Some(self.camera);
            self.place_again = false;
        }
        let fading = self.labels.fade(ms, self.reduced_motion);
        // Another frame is due while labels fade or wait for placement.
        self.fading = fading
            || rising
            || waiting
            || self.place_again
            || self.placed_view != Some(self.camera);

        let still = !self.moving() && !moved;
        let mut quads: Quads = self.labels.emit(&scene, still);
        if self.labels.atlas.restarted {
            // Sprites found before the restart are stale; lay out again.
            self.labels.atlas.restarted = false;
            quads = self.labels.emit(&scene, still);
        }
        self.renderer.update_atlas(&mut self.labels.atlas);

        if let Some(b) = self.overlays.rebuild(&view, self.built.as_ref()) {
            self.renderer.update_overlay(&b);
            self.built = Some(b);
        }
        let mut points = Vec::new();
        self.overlays.points(&view, &mut points);

        let rows = self.rows();
        let growth = self.growth() as f32;
        let tiles = &self.tiles;
        let frame = Frame {
            view: &view,
            theme: self.theme,
            rows: &rows,
            pieces: pieces
                .iter()
                .filter_map(|p| match tiles.get(&p.place.id) {
                    Some(Slot::Ready(t)) => Some((*p, &t.gpu)),
                    _ => None,
                })
                .collect(),
            growth,
            overlay: self.built.as_ref().filter(|b| !b.steps.is_empty()),
            quads: &quads,
            points: &points,
        };
        self.renderer.draw(&frame, target, size);
    }

    /// True when everything the view needs is loaded and drawn.
    pub fn idle(&self) -> bool {
        !self.needs_frame() && self.wanted.is_empty()
    }

    // ----------------------------------------------------------- queries --

    /// Features at a point, topmost first, without repeats.
    pub fn query(&mut self, at: [f64; 2], radius: f64) -> Vec<Picked> {
        let view = self.view();
        let mut out: Vec<Picked> = self
            .labels
            .pick(&view, at.map(|v| v as f32), radius as f32)
            .into_iter()
            .map(|h| Picked {
                id: FeatureId(h.id),
                class: h.class,
                name: h.name,
                world: h.world,
            })
            .collect();
        if let Some(ground) = view.unproject_local(at) {
            let (_, pieces) = self.pieces(&view);
            let found = pieces.into_iter().rev().find(|p| {
                let (o, side) = crate::cover::local_rect(&view, p.place);
                let u = [0, 1].map(|i| ((ground[i] - o[i]) / side * 4096.0) as f32);
                u[0] >= p.clip[0] && u[1] >= p.clip[1] && u[0] < p.clip[2] && u[1] < p.clip[3]
            });
            if let Some(p) = found
                && let Some(tile) = self.decode(p.place.id)
            {
                out.extend(pick::pick(
                    &view,
                    &p,
                    &tile,
                    &self.rows(),
                    self.growth(),
                    at,
                    radius,
                    self.language,
                ));
            }
        }
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| seen.insert((p.id, p.class)));
        out
    }

    fn decode(&mut self, id: TileId) -> Option<Arc<Tile>> {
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

    /// Texts on the screen now.
    pub fn visible_labels(&self) -> Vec<String> {
        self.labels.visible().map(|l| l.0.to_owned()).collect()
    }

    pub fn world_at(&self, at: [f64; 2]) -> World {
        self.view().unproject_any(at)
    }
}
