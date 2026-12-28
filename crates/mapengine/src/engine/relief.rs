//! Terrain under the map: tiles of heights, contours, and a camera that stands on the ground.

use super::Engine;
use super::tiles::{BASE, Slot};
use crate::camera::{Camera, View, World, smoothstep};
use crate::cover::Piece;
use crate::prepare::Prepared;
use crate::relief::{self, Relief, Store};
use crate::terrain::Terrain;
use geocore::TileId;
use std::sync::Arc;

/// The surface rises between these zooms; below them mountains are no higher
/// than a pixel or two, and the globe is still round.
const SURFACE_ZOOM: (f64, f64) = (7.0, 8.5);

/// ... and between these tilts: from above there is nothing to see of it.
const SURFACE_PITCH: (f64, f64) = (2.0, 20.0);

/// Zooms of the Earth from which mountains of other bodies rise: they are
/// higher, and they stand against a black sky.
const BODY_ZOOM: (f64, f64) = (4.4, 6.0);

/// Colours of slopes appear between these zooms.
const SLOPE_ZOOM: (f64, f64) = (7.5, 8.5);

/// The camera follows the height of the ground with this time constant, ms.
const FOLLOW: f64 = 120.0;

/// Smallest distance of the eye from the ground, in camera distances.
pub(super) const CLEARANCE: f64 = 0.07;

impl Engine {
    /// 0 = the map is flat, 1 = mountains have their full height, whatever that
    /// is, see [`Engine::set_exaggeration`].
    pub(super) fn lift(&self, c: &Camera) -> f64 {
        if self.surface <= 0.0 || self.hills.is_empty() {
            return 0.0;
        }
        let (from, to) = match self.planet {
            None => SURFACE_ZOOM,
            Some(_) => BODY_ZOOM,
        };
        smoothstep(0.0, 1.0, f64::from(self.surface))
            * self.space().settled(c)
            * smoothstep(from, to, self.ground_zoom(c))
            * smoothstep(SURFACE_PITCH.0, SURFACE_PITCH.1, c.pitch)
    }

    /// The zoom at which the Earth would be seen as near as this body is.
    fn ground_zoom(&self, c: &Camera) -> f64 {
        c.zoom + self.space().nearer()
    }

    /// Describes the same picture by the ground in the middle of the screen:
    /// a gesture carries the eye along a level, not over hill and dale.
    pub(super) fn land(&mut self) {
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
        let c = wish.sanitized(&self.viewport, self.space());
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
    pub(super) fn clear(&mut self) {
        if self.standing() {
            return self.keep_above();
        }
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
        let Some(goal) = self.goal_level() else {
            return false;
        };
        if self.lift(&self.camera) <= 0.0 {
            self.base = goal;
            self.follow = true;
            return false;
        }
        if !self.follow || self.level_with(goal) {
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

    /// The goal of a camera over another body is counted from where it is: that
    /// is never quite the same twice.
    fn level_with(&self, goal: f64) -> bool {
        let near = if self.planet.is_some() { 1e-3 } else { 0.0 };
        (goal - self.base).abs() <= near
    }

    /// Whether the plane of the camera is at the ground of the centre. Before,
    /// hills seem to be above the eye that are not, and it would move away for
    /// good.
    fn stands(&self) -> bool {
        match self.goal_level() {
            Some(h) => self.level_with(h),
            None => self.terrain_wanted.is_empty(),
        }
    }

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

    /// Colours the ground by how steep it is, see `fs_slopes`. Does nothing
    /// without terrain.
    pub fn set_slopes(&mut self, on: bool) {
        if self.terrain.is_some() && on != self.steep {
            self.steep = on;
            self.dirty = true;
        }
    }

    /// Makes the raised surface 1..=3 times as high. Buildings keep their
    /// height, [`Engine::elevation`] tells the true one.
    pub fn set_exaggeration(&mut self, times: f64) {
        let times = if times.is_finite() {
            times.clamp(1.0, 3.0)
        } else {
            1.0
        };
        if self.terrain.is_some() && times != self.tall {
            self.tall = times;
            self.dirty = true;
        }
    }

    /// Tiles of heights are needed.
    fn relief_on(&self) -> bool {
        self.relief.any() || self.steep || self.sunlit()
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
        // One that is loaded ahead changes nothing on the screen.
        let calm = self.terrain_wanted.is_empty() && !self.dirty && id.z <= BASE;
        let unseen = calm || self.soon_terrain.contains(&id) && !self.terrain_wanted.contains(&id);
        self.soon_terrain.retain(|w| *w != id);
        self.terrain_wanted.retain(|w| *w != id);
        if let Some(t) = &mut self.terrain {
            t.arrived(id, tile, self.frame);
        }
        if unseen {
            return;
        }
        self.edition += 1;
        self.dirty = true;
    }

    /// A blob as the server sent it; prepared on this thread.
    pub fn terrain_blob(&mut self, id: TileId, blob: &[u8]) -> geoformat::Result<()> {
        match self.heights(id, blob) {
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
    pub(super) fn relief_shown(&self) -> bool {
        self.terrain.is_some()
            && (self.relief_on() || self.shade > 0.0 || self.surface > 0.0 || self.slopes > 0.0)
    }

    /// Chooses terrain and contours for a view, uploads what is new.
    pub(super) fn update_relief(&mut self, view: &View) -> Vec<Piece> {
        self.terrain_wanted.clear();
        self.contours_wanted.clear();
        let shown = self.relief_shown();
        let raised = self.surface > 0.0 || self.relief.surface;
        let high = raised || self.casts();
        let Some(store) = &mut self.terrain else {
            return Vec::new();
        };
        if !shown {
            if !store.tiles.is_empty() {
                store.tiles.clear();
                self.contours.clear();
                self.hills = Arc::default();
                self.warm = false;
                self.renderer.drop_raised();
            }
            return Vec::new();
        }
        if !raised {
            self.warm = false;
            self.renderer.drop_raised();
        }
        let places = store.places(view, view.ground().is_some());
        self.terrain_wanted = store.wanted(&places);
        let mut hills: Vec<TileId> = places.iter().filter_map(|p| store.source(p.id)).collect();
        hills.sort_unstable_by_key(|t| (std::cmp::Reverse(t.z), t.x, t.y));
        hills.dedup();
        for id in &hills {
            if store.attach(&self.renderer, *id, high, self.frame) {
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
    pub(super) fn exaggeration(&self) -> f32 {
        let small = ((12.0 - self.ground_zoom(&self.camera)).clamp(0.0, 9.0) * 0.28).exp2();
        // Light falls on the shape that is seen.
        (small * (1.0 + (self.stretch - 1.0) * self.lift(&self.camera))) as f32
    }

    /// Averages of large cells say nothing about a slope.
    pub(super) fn slope_strength(&self) -> f32 {
        self.slopes * smoothstep(SLOPE_ZOOM.0, SLOPE_ZOOM.1, self.ground_zoom(&self.camera)) as f32
    }

    /// Terrain textures on the GPU.
    pub fn terrain_bytes(&self) -> usize {
        self.terrain.as_ref().map_or(0, Store::gpu_bytes)
    }

    /// Moves the switches of the relief; true while they are on their way.
    pub(super) fn step_relief(&mut self, step: f32, ms: f64) -> bool {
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
        busy |= to(self.steep, &mut self.slopes);
        // Nothing rises before there is something to raise.
        if !self.relief.surface || !self.hills.is_empty() {
            busy |= to(self.relief.surface, &mut self.surface);
        }
        let grown = self.stretch;
        if self.surface <= 0.0 {
            self.stretch = self.tall;
        } else {
            let most = f64::from(step) * 2.0;
            self.stretch += (self.tall - self.stretch).clamp(-most, most);
            busy |= self.stretch != self.tall;
        }
        // Labels stand on the surface and move with it, the last step included.
        self.place_again |= self.surface != was || self.surface > 0.0 && self.stretch != grown;
        busy |= self.follow_ground(ms);
        if self.surface > 0.0 && self.animation.is_none() && self.follow && self.stands() {
            self.clear();
        }
        self.dirty |= busy;
        busy
    }

    pub(super) fn shade_strength(&self, view: &View) -> f32 {
        // The Sun does it better.
        if self.sunlit() {
            return 0.0;
        }
        // A raised surface without any light would not look raised.
        let lift = view
            .ground()
            .map_or(0.0, |g| (g.lift / self.stretch) as f32);
        let on = self.shade.max(0.6 * lift);
        // Streets need calm ground, and the data has no more to say there.
        on * (1.0 - 0.5 * smoothstep(13.5, 17.0, self.ground_zoom(&self.camera)) as f32)
    }
}
