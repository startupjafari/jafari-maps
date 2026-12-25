//! The map: state, tiles and frames. The host calls [`Engine::frame`] when
//! [`Engine::needs_frame`] says so, fetches [`Engine::wanted`] tiles and hands
//! them over; nothing here blocks or does I/O.

use crate::anim::{Animation, Inertia};
use crate::camera::{Camera, Ground, Padding, Projection, View, Viewport, World, smoothstep};
use crate::cluster::Clustering;
use crate::cover::{Coverage, Piece, Placement, WORLD_ZOOM, cover, resolve};
use crate::labels::{Labels, Language, Scene};
use crate::overlay::{Built, Marks, Overlay, Overlays, Styles, Touched};
use crate::pick::{self, Picked};
use crate::picture::{Picture, Pictures};
use crate::prepare::{LabelSource, Prepared, prepare_blob};
use crate::relief::{self, Relief, Store};
use crate::render::{Frame, GpuTile, ReliefFrame, Renderer};
use crate::rings::Rings;
use crate::style::{self, Group, Look, Palette, Row, Theme};
use crate::terrain::{Terrain, prepare_terrain};
use geocore::{Class, FeatureId, TileId};
use geoformat::tile::Tile;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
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
/// The surface rises between these zooms; below them mountains are no higher
/// than a pixel or two, and the globe is still round.
const SURFACE_ZOOM: (f64, f64) = (7.0, 8.5);
/// ... and between these tilts: from above there is nothing to see of it.
const SURFACE_PITCH: (f64, f64) = (2.0, 20.0);
/// The camera follows the height of the ground with this time constant, ms.
const FOLLOW: f64 = 120.0;
/// Smallest distance of the eye from the ground, in camera distances.
const CLEARANCE: f64 = 0.07;

/// Pictures may take this part of the budget, on top of it.
const PICTURE_SHARE: usize = 4;

pub struct Engine {
    camera: Camera,
    viewport: Viewport,
    projection: Projection,
    look: Look,
    language: Language,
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
    marks: Marks,
    pictures: Pictures,

    relief: Relief,
    terrain: Option<Store>,
    contours: HashMap<TileId, Slot>,
    terrain_wanted: Vec<TileId>,
    contours_wanted: Vec<TileId>,
    /// Terrain drawn in the last frame, the most detailed first.
    hills: Arc<Vec<(TileId, Arc<Terrain>)>>,
    /// Height of the camera centre above the sea, metres.
    base: f64,
    /// False while the camera keeps the height that a gesture gave it.
    follow: bool,
    /// These two follow their switches smoothly.
    shade: f32,
    surface: f32,
    /// Counts changes of tiles and overlays.
    edition: u64,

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
            look: Look::default(),
            language: Language::Ru,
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
            marks: Marks::default(),
            pictures: Pictures::default(),
            relief: Relief::default(),
            terrain: None,
            contours: HashMap::new(),
            terrain_wanted: Vec::new(),
            contours_wanted: Vec::new(),
            hills: Arc::default(),
            base: 0.0,
            follow: true,
            shade: 0.0,
            surface: 0.0,
            edition: 0,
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
        self.view_of(self.camera)
    }

    fn view_of(&self, c: Camera) -> View {
        let view = View::new(c, self.viewport, self.projection);
        let lift = self.lift(&c);
        if lift <= 0.0 || view.globe > 0.0 {
            return view;
        }
        view.on(Ground {
            tiles: self.hills.clone(),
            base: self.base,
            lift,
        })
    }

    /// 0 = the map is flat, 1 = mountains have their full height.
    fn lift(&self, c: &Camera) -> f64 {
        if self.surface <= 0.0 || self.hills.is_empty() {
            return 0.0;
        }
        smoothstep(0.0, 1.0, f64::from(self.surface))
            * smoothstep(SURFACE_ZOOM.0, SURFACE_ZOOM.1, c.zoom)
            * smoothstep(SURFACE_PITCH.0, SURFACE_PITCH.1, c.pitch)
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
        self.follow = true;
        self.set(c);
    }

    pub fn ease(&mut self, c: Camera, now: f64, ms: f64) {
        self.stop();
        self.follow = true;
        let c = c.sanitized(&self.viewport, self.projection);
        if self.reduced_motion || ms <= 0.0 {
            return self.set(c);
        }
        self.animation = Some(Animation::ease(self.camera, c, now, ms));
        self.dirty = true;
    }

    pub fn fly(&mut self, c: Camera, now: f64) {
        self.stop();
        self.follow = true;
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
        if view.ground().is_some() {
            return self.hold(&view, from, self.camera, to);
        }
        let anchor = view.unproject_any(from);
        self.set(view.center_for_anchor(anchor, to, self.projection));
    }

    /// Changes zoom, bearing and pitch while the ground at `at` stays put.
    pub fn adjust(&mut self, at: [f64; 2], zoom: f64, bearing: f64, pitch: f64) {
        let old = self.view();
        let mut c = self.camera;
        c.zoom += zoom;
        c.bearing += bearing;
        c.pitch += pitch;
        let c = c.sanitized(&self.viewport, self.projection);
        if old.ground().is_some() {
            return self.hold(&old, at, c, at);
        }
        let anchor = old.unproject_any(at);
        let view = View::new(c, self.viewport, self.projection);
        self.set(view.center_for_anchor(anchor, at, self.projection));
    }

    /// Camera `c`, moved so that the ground that `old` shows at `from` comes to
    /// `to`.
    fn hold(&mut self, old: &View, from: [f64; 2], mut c: Camera, to: [f64; 2]) {
        let found = old.cast(from).map_or(0.0, |(p, _)| old.height(p));
        // A plane near the height of the eye would send the map flying.
        let height = found.min(old.eye()[2] * 0.6);
        let metres = height / old.rise.max(1e-12);
        let anchor = old.unproject_plane(from, height).map(|p| old.world(p));
        if let Some(anchor) = anchor {
            for _ in 0..3 {
                let view = self.view_of(c);
                let Some(p) = view.unproject_plane(to, metres * view.rise) else {
                    break;
                };
                let at = view.world(p);
                let dx = anchor.x - at.x;
                c.center.x += dx - dx.round();
                c.center.y = (c.center.y + anchor.y - at.y).clamp(0.02, 0.98);
                c = c.sanitized(&self.viewport, self.projection);
            }
        }
        self.set(c);
        self.land();
        self.clear();
    }

    /// Describes the same picture by the ground in the middle of the screen:
    /// a gesture carries the eye along a level, not over hill and dale.
    fn land(&mut self) {
        let view = self.view();
        self.follow = false;
        let Some((p, depth)) = view.cast(view.origin) else {
            return;
        };
        let closer = (view.distance / depth).log2();
        if closer.abs() > 1.0 || view.rise <= 0.0 {
            return;
        }
        let wish = Camera {
            center: view.world(p),
            zoom: self.camera.zoom + closer,
            ..self.camera
        };
        let c = wish.sanitized(&self.viewport, self.projection);
        if (c.zoom - wish.zoom).abs() > 1e-9
            || (c.pitch - wish.pitch).abs() > 1e-9
            || (c.center.y - wish.center.y).abs() > 1e-12
        {
            return;
        }
        self.base += view.height(p) / view.rise;
        self.follow = true;
        self.set(c);
    }

    /// Moves the eye away from the centre until it is above the ground.
    fn clear(&mut self) {
        for _ in 0..6 {
            let view = self.view();
            if view.ground().is_none() {
                return;
            }
            let e = view.eye();
            let near = view.distance * 0.06;
            let mut top = f64::MIN;
            for (dx, dy) in [(0.0, 0.0), (1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                top = top.max(view.height([e[0] + dx * near, e[1] + dy * near]));
            }
            let room = e[2] - view.distance * CLEARANCE;
            if top <= room || room <= 0.0 {
                return;
            }
            let mut c = self.camera;
            c.zoom -= (top / room).log2() + 0.01;
            self.set(c);
        }
    }

    /// Lets the plane of the camera go to the height of the ground there.
    /// True while it is on its way.
    fn follow_ground(&mut self, ms: f64) -> bool {
        let Some(goal) = self
            .terrain
            .as_ref()
            .and_then(|t| t.height(self.camera.center))
        else {
            return false;
        };
        if self.lift(&self.camera) <= 0.0 {
            self.base = goal;
            self.follow = true;
            return false;
        }
        if !self.follow || self.base == goal {
            return false;
        }
        self.dirty = true;
        self.place_again = true;
        if self.reduced_motion || (goal - self.base).abs() < 0.2 {
            self.base = goal;
            return false;
        }
        self.base += (goal - self.base) * (1.0 - (-ms / FOLLOW).exp());
        true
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
        self.dirty |= t != self.look.theme;
        self.look.theme = t;
    }

    pub fn set_language(&mut self, l: Language) {
        if l != self.language {
            self.language = l;
            self.dirty = true;
            self.place_again = true;
        }
    }

    pub fn set_visible(&mut self, g: Group, on: bool) {
        self.look.visible.0[g as usize] = on;
        self.restyled();
    }

    /// 0 hides a group, 1 shows it as it is.
    pub fn set_opacity(&mut self, g: Group, opacity: f32) {
        self.look.opacity[g as usize] = opacity.clamp(0.0, 1.0);
        self.restyled();
    }

    /// Multiplies the opacity of the group; 0 also hides labels and answers.
    pub fn set_class_opacity(&mut self, class: Class, opacity: f32) {
        self.look.set_class_alpha(class, opacity);
        self.restyled();
    }

    /// Colours of the application instead of those of a theme.
    pub fn set_palette(&mut self, t: Theme, p: Palette) {
        self.look.palettes[t as usize] = p;
        self.restyled();
    }

    fn restyled(&mut self) {
        self.edition += 1;
        self.dirty = true;
        self.place_again = true;
    }

    pub fn set_buildings_3d(&mut self, on: bool) {
        self.buildings_3d = on;
        self.dirty = true;
    }

    /// Borders that the data marks as disputed: dashed or, as at the start,
    /// like any other.
    pub fn set_disputed_dashed(&mut self, on: bool) {
        self.look.disputed_dashed = on;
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

    /// Marks have changed: names have to step out of them, and those they hid
    /// may come back.
    fn names_give_way(&mut self) {
        self.place_again |= self.tiles.values().any(|s| matches!(s, Slot::Ready(_)));
    }

    pub fn set_overlay(&mut self, id: &str, o: Option<Overlay>) {
        if o.as_ref()
            .is_none_or(|o| o.kind == crate::overlay::OverlayKind::Points)
        {
            self.names_give_way();
        }
        self.overlays.set(id, o);
        self.dirty = true;
    }

    /// Looks of single parts of an overlay that is already there.
    pub fn style_overlay(&mut self, id: &str, s: Styles) {
        self.overlays.style(id, s);
        self.names_give_way();
        self.dirty = true;
    }

    /// Groups crowded points of an overlay that is already there; comes last.
    pub fn cluster_overlay(&mut self, id: &str, c: Clustering) {
        self.overlays.cluster(id, c);
        self.names_give_way();
        self.dirty = true;
    }

    /// Draws the ready groups of an overlay as rings; comes after its looks.
    pub fn ring_overlay(&mut self, id: &str, r: Rings) {
        self.overlays.ring(id, r);
        self.names_give_way();
        self.dirty = true;
    }

    pub fn set_overlay_opacity(&mut self, id: &str, opacity: f32) {
        self.overlays.set_opacity(id, opacity);
        self.names_give_way();
        if self.pictures.set_opacity(id, opacity) {
            self.edition += 1;
        }
        self.dirty = true;
    }

    // ---------------------------------------------------------- pictures --

    /// `fresh`: the tiles have other contents than before.
    pub fn set_picture(&mut self, id: &str, p: Option<Picture>, fresh: bool) {
        self.pictures.set(id, p, fresh);
        self.edition += 1;
        self.dirty = true;
    }

    /// Drops what is left from before the last change of a layer.
    pub fn expire_picture(&mut self, id: &str) {
        self.pictures.expire(id);
        self.edition += 1;
        self.dirty = true;
    }

    /// Tiles of a layer to load, the most important first.
    pub fn picture_wanted(&self, id: &str) -> &[TileId] {
        self.pictures.wanted(id)
    }

    /// A square of RGBA with straight alpha; `None`: nothing here. False when
    /// the picture has a wrong size.
    pub fn picture_ready(&mut self, id: &str, tile: TileId, rgba: Option<Vec<u8>>) -> bool {
        let given = rgba.is_some();
        let gpu = rgba.and_then(|p| self.renderer.upload_picture(p));
        let good = gpu.is_some() == given;
        self.pictures.arrived(id, tile, gpu, self.frame);
        self.edition += 1;
        self.dirty = true;
        good
    }

    /// Points and groups of overlays near a place on the screen.
    pub fn overlays_at(&self, at: [f64; 2], radius: f64) -> Vec<Touched> {
        let at = at.map(|v| v as f32);
        self.overlays.touched(&self.view(), at, radius as f32)
    }

    // ------------------------------------------------------------ relief --

    /// Tells that the dataset has heights in this rectangle.
    pub fn set_terrain(&mut self, min: World, max: World, max_zoom: u8) {
        self.terrain = Some(Store::new(min, max, max_zoom));
        self.dirty = true;
    }

    /// Does nothing without terrain.
    pub fn set_relief(&mut self, r: Relief) {
        if self.terrain.is_some() && r != self.relief {
            self.relief = r;
            self.dirty = true;
            self.place_again = true;
        }
    }

    pub fn relief(&self) -> Relief {
        self.relief
    }

    /// Metres above the sea from the loaded tiles.
    pub fn elevation(&self, w: World) -> Option<f64> {
        self.terrain.as_ref()?.elevation(w)
    }

    /// Terrain tiles to load, the most important first.
    pub fn terrain_wanted(&self) -> &[TileId] {
        &self.terrain_wanted
    }

    /// Contour tiles to prepare from terrain tiles of
    /// [`Engine::contour_source`], the most important first.
    pub fn contours_wanted(&self) -> &[TileId] {
        &self.contours_wanted
    }

    /// Zoom of the terrain tile behind a contour tile.
    pub fn contour_source(&self, zoom: u8) -> u8 {
        self.terrain
            .as_ref()
            .map_or(zoom, |t| t.contour_source(zoom))
    }

    /// `None`: there is no tile, or it is damaged.
    pub fn terrain_ready(&mut self, id: TileId, tile: Option<Terrain>) {
        self.terrain_wanted.retain(|w| *w != id);
        if let Some(t) = &mut self.terrain {
            t.arrived(id, tile, self.frame);
        }
        self.edition += 1;
        self.dirty = true;
    }

    /// A blob as the server sent it; prepared on this thread.
    pub fn terrain_blob(&mut self, id: TileId, blob: &[u8]) -> geoformat::Result<()> {
        match prepare_terrain(id, blob) {
            Ok(t) => {
                self.terrain_ready(id, Some(t));
                Ok(())
            }
            Err(e) => {
                self.terrain_ready(id, None);
                Err(e)
            }
        }
    }

    /// Lines from [`crate::contour::prepare_contours`]; `None` as above.
    pub fn contours_ready(&mut self, id: TileId, p: Option<Prepared>) {
        self.contours_wanted.retain(|w| *w != id);
        let slot = p.map_or(Slot::Empty, |p| self.loaded(p, Vec::new()));
        self.contours.insert(id, slot);
        self.edition += 1;
        self.dirty = true;
        self.place_again = true;
    }

    /// Anything of the relief is on the screen, or on its way out.
    fn relief_shown(&self) -> bool {
        self.terrain.is_some() && (self.relief.any() || self.shade > 0.0 || self.surface > 0.0)
    }

    /// Chooses terrain and contours for a view, uploads what is new.
    fn update_relief(&mut self, view: &View) -> Vec<Piece> {
        self.terrain_wanted.clear();
        self.contours_wanted.clear();
        let shown = self.relief_shown();
        let Some(store) = &mut self.terrain else {
            return Vec::new();
        };
        if !shown {
            if !store.tiles.is_empty() {
                store.tiles.clear();
                self.contours.clear();
                self.hills = Arc::default();
                self.renderer.drop_raised();
            }
            return Vec::new();
        }
        let raised = self.surface > 0.0 || self.relief.surface;
        if !raised {
            self.renderer.drop_raised();
        }
        let places = store.places(view, view.ground().is_some());
        self.terrain_wanted = store.wanted(&places);
        let mut hills: Vec<TileId> = places.iter().filter_map(|p| store.source(p.id)).collect();
        hills.sort_unstable_by_key(|t| (std::cmp::Reverse(t.z), t.x, t.y));
        hills.dedup();
        for id in &hills {
            if store.attach(&self.renderer, *id, raised, self.frame) {
                self.edition += 1;
            }
        }
        if !hills.iter().eq(self.hills.iter().map(|h| &h.0)) {
            let first = self.hills.is_empty();
            self.hills = Arc::new(
                hills
                    .into_iter()
                    .filter_map(|id| match store.tiles.get(&id) {
                        Some(relief::Slot::Ready(h)) => Some((id, h.tile.clone())),
                        _ => None,
                    })
                    .collect(),
            );
            if first && let Some(h) = store.height(self.camera.center) {
                self.base = h;
            }
            // The next frame sees the ground of this one.
            self.dirty = true;
            self.place_again |= raised;
        }
        if !self.relief.contours {
            return Vec::new();
        }
        let slot = |id: TileId| self.contours.get(&id);
        let (wanted, pieces) = store.contours(
            view,
            |id| slot(id).is_some(),
            |id| matches!(slot(id), Some(Slot::Ready(_))),
        );
        self.contours_wanted = wanted;
        for p in &pieces {
            if let Some(Slot::Ready(t)) = self.contours.get_mut(&p.place.id) {
                t.used = self.frame;
            }
        }
        pieces
    }

    /// Slopes look flat on small maps, where each cell is an average.
    fn exaggeration(&self) -> f32 {
        ((12.0 - self.camera.zoom).clamp(0.0, 9.0) * 0.28).exp2() as f32
    }

    /// Identity of everything that lies on the ground, see
    /// [`ReliefFrame::key`].
    fn flat_key(&self, view: &View, pieces: &[Piece], contours: &[Piece], shade: f32) -> u64 {
        let mut h = DefaultHasher::new();
        let c = &view.camera;
        let (v, p) = (&view.viewport, &view.viewport.padding);
        for f in [
            c.center.x, c.center.y, c.zoom, c.bearing, c.pitch, v.width, v.height, v.ratio, p.top,
            p.right, p.bottom, p.left, self.base, view.rise,
        ] {
            f.to_bits().hash(&mut h);
        }
        for p in pieces.iter().chain(contours) {
            (p.place, p.clip.map(f32::to_bits)).hash(&mut h);
        }
        (self.edition, self.look.theme as u8).hash(&mut h);
        (shade.to_bits(), contours.len(), self.growth() > 0.0).hash(&mut h);
        h.finish().max(1)
    }

    // ------------------------------------------------------------- tiles --

    /// Tiles to load, the most important first. A tile that disappears from
    /// this list is no longer needed: its download may be cancelled.
    pub fn wanted(&self) -> &[TileId] {
        &self.wanted
    }

    /// A tile prepared by [`crate::prepare::prepare`] elsewhere.
    pub fn tile_ready(&mut self, id: TileId, p: Prepared, blob: Vec<u8>) {
        let slot = self.loaded(p, blob);
        self.arrived(id, slot);
    }

    fn loaded(&self, p: Prepared, blob: Vec<u8>) -> Slot {
        Slot::Ready(Box::new(Loaded {
            gpu: self.renderer.upload(&p),
            labels: p.labels.into_iter().map(Arc::new).collect(),
            blob,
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

    fn arrived(&mut self, id: TileId, s: Slot) {
        self.wanted.retain(|w| *w != id);
        self.tiles.insert(id, s);
        self.decoded.retain(|d| d.0 != id);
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
                if t.used < self.frame {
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
            if h.used < self.frame {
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
            .map(|s| {
                if let Slot::Ready(t) = s {
                    t.gpu.bytes
                } else {
                    0
                }
            })
            .sum();
        tiles + self.terrain_bytes() + self.pictures.bytes() + self.renderer.shared_bytes()
    }

    /// Terrain textures on the GPU.
    pub fn terrain_bytes(&self) -> usize {
        self.terrain
            .iter()
            .flat_map(|t| t.tiles.values())
            .map(|s| match s {
                relief::Slot::Ready(h) => h.gpu.as_ref().map_or(0, |g| g.bytes),
                relief::Slot::Empty => 0,
            })
            .sum()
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
            self.clear();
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
        style::rows(&self.look, self.camera.zoom as f32)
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
        let mut rising = self.raise != goal;
        rising |= self.step_relief(step, f64::from(ms));

        let view = self.view();
        let contours = self.update_relief(&view);
        // The ground may have just appeared.
        let view = self.view();
        let (want, pieces) = self.pieces(&view);
        self.update_wanted(&want);
        for p in &pieces {
            if let Some(Slot::Ready(t)) = self.tiles.get_mut(&p.place.id) {
                t.used = self.frame;
            }
        }
        self.evict();
        let shown_pictures = self
            .pictures
            .update(&view, self.frame, self.budget / PICTURE_SHARE);

        let turning = self.overlays.animate(&view, ms, self.reduced_motion);
        let moved = self.placed_view != Some(self.camera);
        let waiting =
            (self.place_again || moved) && now - self.placed_at < PLACE_EVERY && self.moving();
        let placing = (self.place_again || moved)
            && now - self.placed_at
                >= PLACE_EVERY.min(if self.moving() { PLACE_EVERY } else { 60.0 });
        let marks = if placing {
            self.overlays.covered(&view)
        } else {
            Vec::new()
        };
        let scene = Scene {
            view: &view,
            look: &self.look,
            language: self.language,
            marks: &marks,
        };
        if placing {
            let sources: Vec<(Piece, &[Arc<LabelSource>])> = pieces
                .iter()
                .map(|p| (p, &self.tiles))
                .chain(contours.iter().map(|p| (p, &self.contours)))
                .filter_map(|(p, from)| match from.get(&p.place.id) {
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
            || turning
            || rising
            || waiting
            || self.place_again
            || self.placed_view != Some(self.camera);

        let still = !self.moving() && !moved;
        let mut quads = self.labels.emit(&scene, still);
        for attempt in 0..2 {
            if attempt > 0 {
                quads = self.labels.emit(&scene, still);
            }
            self.marks.clear();
            self.overlays
                .points(&view, &mut self.labels, &mut self.marks);
            // Sprites found before a restart are stale: lay out again.
            if !std::mem::take(&mut self.labels.atlas.restarted) {
                break;
            }
        }
        self.renderer.update_atlas(&mut self.labels.atlas);

        if let Some(b) = self.overlays.rebuild(&view, self.built.as_ref()) {
            self.renderer.update_overlay(&b);
            self.built = Some(b);
            self.edition += 1;
        }

        let rows = self.rows();
        let growth = self.growth() as f32;
        let shade = self.shade_strength(&view);
        let exaggeration = self.exaggeration();
        let shown = self.relief_shown();
        let key = self.flat_key(&view, &pieces, &contours, shade);
        let relief = self
            .terrain
            .as_ref()
            .filter(|_| shown)
            .map(|store| ReliefFrame {
                plots: store
                    .places(&view, view.ground().is_some())
                    .into_iter()
                    .map(|p| store.plot(p))
                    .collect(),
                contours: contours
                    .iter()
                    .filter_map(|p| match self.contours.get(&p.place.id) {
                        Some(Slot::Ready(t)) => Some((*p, &t.gpu)),
                        _ => None,
                    })
                    .collect(),
                floors: pieces.iter().map(|p| store.plot(p.place)).collect(),
                shade,
                exaggeration,
                key,
            });
        let tiles = &self.tiles;
        let frame = Frame {
            relief,
            view: &view,
            look: &self.look,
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
            sheets: self.pictures.sheets(&shown_pictures),
            marks: &self.marks,
        };
        self.renderer.draw(&frame, target, size);
    }

    /// Moves the switches of the relief; true while they are on their way.
    fn step_relief(&mut self, step: f32, ms: f64) -> bool {
        if self.terrain.is_none() {
            return false;
        }
        let to = |on: bool, v: &mut f32| {
            let goal = f32::from(u8::from(on));
            *v += (goal - *v).clamp(-step, step);
            *v != goal
        };
        let was = self.surface;
        let mut busy = to(self.relief.shading, &mut self.shade);
        // Nothing rises before there is something to raise.
        if !self.relief.surface || !self.hills.is_empty() {
            busy |= to(self.relief.surface, &mut self.surface);
        }
        // Labels stand on the surface and move with it, the last step included.
        self.place_again |= self.surface != was;
        busy |= self.follow_ground(ms);
        if self.surface > 0.0 && self.animation.is_none() && self.follow {
            self.clear();
        }
        self.dirty |= busy;
        busy
    }

    fn shade_strength(&self, view: &View) -> f32 {
        // A raised surface without any light would not look raised.
        let lift = view.ground().map_or(0.0, |g| g.lift as f32);
        let on = self.shade.max(0.6 * lift);
        // Streets need calm ground, and the data has no more to say there.
        on * (1.0 - 0.5 * smoothstep(13.5, 17.0, self.camera.zoom) as f32)
    }

    /// True when everything the view needs is loaded and drawn.
    pub fn idle(&self) -> bool {
        !self.needs_frame()
            && self.wanted.is_empty()
            && self.terrain_wanted.is_empty()
            && self.contours_wanted.is_empty()
            && self.pictures.complete()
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
        out.retain(|p| self.look.class_alpha(p.class) > 0.0 && seen.insert((p.id, p.class)));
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
