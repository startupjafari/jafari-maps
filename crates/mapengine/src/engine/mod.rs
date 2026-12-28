//! The map: state, tiles and frames. The host calls [`Engine::frame`] when
//! [`Engine::needs_frame`] says so, fetches [`Engine::wanted`] tiles and hands
//! them over; nothing here blocks or does I/O.

mod airless;
mod buildings;
mod company;
mod effects;
mod flight;
mod flyers;
mod frame;
mod planet;
mod relief;
mod scene;
mod shadow;
mod sky;
mod thematic;
mod tiles;

pub use buildings::HeightColors;
pub use company::{Globe, Spot};
pub use flight::Waypoint;
pub use planet::{POLAR_OVERVIEW, PlanetLayer};

use crate::anim::{Animation, Inertia, Voyage};
use crate::camera::{Camera, Ground, Padding, Projection, View, Viewport, World};
use crate::cluster::Clustering;
use crate::cover::Coverage;
use crate::effects::{Effects, Profile};
use crate::labels::{Labels, Language};
use crate::overlay::{Built, Marks, Overlay, Overlays, Styles, Touched};
use crate::pick::{self, Picked};
use crate::picture::{Picture, Pictures};
use crate::relief::{Relief, Store};
use crate::render::{Beside, Renderer};
use crate::rings::Rings;
use crate::style::{Group, Look, Palette, Theme};
use crate::sun::Sun;
use crate::terrain::Terrain;
use geocore::{Class, FeatureId, TileId};
use geoformat::tile::Tile;
use std::collections::HashMap;
use std::sync::Arc;
use tiles::Slot;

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
    /// Instead of it on other bodies than the Earth.
    voyage: Option<Voyage>,
    planet: Option<planet::Planet>,
    inertia: Option<Inertia>,
    guide: scene::Guide,

    tiles: HashMap<TileId, Slot>,
    /// Bytes the loaded tiles may take before old ones are dropped.
    pub budget: usize,
    frame: u64,
    wanted: Vec<TileId>,
    /// For places the camera will come to, and the heights there.
    soon: Vec<TileId>,
    soon_terrain: Vec<TileId>,
    decoded: Vec<(TileId, Arc<Tile>)>,

    labels: Labels,
    placed_at: f64,
    placed_view: Option<Camera>,
    place_again: bool,

    overlays: Overlays,
    built: Option<Built>,
    marks: Marks,
    pictures: Pictures,
    /// Where the divider stands, 0..=1 of the width.
    compare: Option<f64>,

    relief: Relief,
    /// Colours for how steep the ground is.
    steep: bool,
    /// How many times higher the raised mountains are.
    tall: f64,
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
    /// These two follow `steep` and `tall`.
    slopes: f32,
    stretch: f64,
    /// Counts changes of tiles and overlays.
    edition: u64,

    airless: airless::Airless,
    company: Option<company::Company>,
    paints: buildings::Paints,
    effects: Effects,
    sun: Option<Sun>,
    profile: Profile,
    /// Set by the host.
    background: bool,
    /// Some effect moves without an end.
    ambient: bool,
    /// How long the background has moved, ms.
    ambient_ms: f64,
    /// The raised surface has all that is slow to make.
    warm: bool,
    /// Degrees a second the globe turns by itself.
    spin: f64,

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
            voyage: None,
            planet: None,
            inertia: None,
            guide: scene::Guide::None,
            tiles: HashMap::new(),
            budget: 256 << 20,
            frame: 0,
            wanted: Vec::new(),
            soon: Vec::new(),
            soon_terrain: Vec::new(),
            decoded: Vec::new(),
            labels: Labels::default(),
            placed_at: f64::MIN,
            placed_view: None,
            place_again: true,
            overlays: Overlays::default(),
            built: None,
            marks: Marks::default(),
            pictures: Pictures::default(),
            compare: None,
            steep: false,
            tall: 1.0,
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
            slopes: 0.0,
            stretch: 1.0,
            edition: 0,
            airless: airless::Airless::default(),
            company: None,
            paints: buildings::Paints::default(),
            effects: Effects::default(),
            sun: None,
            profile: Profile::default(),
            background: true,
            ambient: false,
            ambient_ms: 0.0,
            warm: false,
            spin: 0.0,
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
        let (c, viewport) = match &self.company {
            Some(company) => company.moved(c, self.viewport),
            None => (c, self.viewport),
        };
        let view = View::new(c, viewport, self.space());
        let lift = self.lift(&c);
        // Only an exact sphere is raised as it is: no other globe is near enough.
        let bent = view.globe > 0.0 && !(view.exact() && view.globe >= 1.0);
        if lift <= 0.0 || bent {
            return view;
        }
        view.on(Ground {
            tiles: self.hills.clone(),
            base: self.base,
            lift: lift * self.stretch,
        })
    }

    pub fn viewport(&self) -> Viewport {
        self.viewport
    }

    fn set(&mut self, c: Camera) {
        let c = c.sanitized(&self.viewport, self.space());
        if c != self.camera {
            self.camera = c;
            self.dirty = true;
        }
    }

    /// Stops every motion, for example when a finger touches the map.
    pub fn stop(&mut self) {
        self.animation = None;
        self.voyage = None;
        self.inertia = None;
        self.leave_guide();
        self.set_spin(0.0);
    }

    pub fn jump(&mut self, c: Camera) {
        self.stop();
        self.airless.level = None;
        self.follow = true;
        if self.planet.is_some() {
            return self.go(self.place_of(c));
        }
        self.set(c);
    }

    pub fn ease(&mut self, c: Camera, now: f64, ms: f64) {
        self.stop();
        self.airless.level = None;
        self.follow = true;
        if let Some((from, to)) = self.voyage(self.camera, c) {
            if self.reduced_motion || ms <= 0.0 {
                return self.arrive(to);
            }
            self.voyage = Some(Voyage::ease(from, to, now, ms));
            self.dirty = true;
            return;
        }
        let c = c.sanitized(&self.viewport, self.space());
        if self.reduced_motion || ms <= 0.0 {
            return self.set(c);
        }
        self.animation = Some(Animation::ease(self.camera, c, now, ms));
        self.dirty = true;
    }

    pub fn fly(&mut self, c: Camera, now: f64) {
        self.stop();
        self.airless.level = None;
        self.follow = true;
        if let Some((from, to)) = self.voyage(self.camera, c) {
            if self.reduced_motion {
                return self.arrive(to);
            }
            self.voyage = Some(Voyage::fly(from, to, now, self.viewport.width));
            self.dirty = true;
            return;
        }
        let c = c.sanitized(&self.viewport, self.space());
        if self.reduced_motion {
            return self.set(c);
        }
        self.animation = Some(Animation::fly(self.camera, c, now, self.viewport.width));
        self.dirty = true;
    }

    /// Where a running animation goes, or the current camera.
    pub fn target(&self) -> Camera {
        if let Some(v) = self.voyage {
            return self.camera_at(self.leveled(v.target()));
        }
        self.animation.map_or(self.camera, |a| a.target())
    }

    /// Moves so that the ground at `from` comes to `to` (CSS pixels).
    pub fn drag(&mut self, from: [f64; 2], to: [f64; 2]) {
        self.leave_guide();
        self.airless.level = None;
        self.set_spin(0.0);
        let view = self.view();
        if Self::ball(&view) {
            let ground = view.held(from).0;
            return self.roll(&view, ground, to, 1.0);
        }
        if view.ground().is_some() {
            return self.hold(&view, from, self.camera, to);
        }
        let anchor = view.unproject_any(from);
        let space = self.space();
        let mut c = view.center_for_anchor(anchor, to, space);
        // Half a globe keeps its size by half.
        let sag = space.sag(view.camera.center.y);
        for _ in 0..3 {
            let grown = view.globe * (space.sag(c.center.y) - sag);
            if grown == 0.0 {
                break;
            }
            c.zoom = view.camera.zoom + grown;
            c = View::new(c, self.viewport, space).center_for_anchor(anchor, to, space);
        }
        self.set(c);
    }

    /// A globe that a pointer can roll. Near the ground of a body with mountains
    /// their heights matter more than its roundness.
    fn ball(view: &View) -> bool {
        view.globe >= 1.0 && (view.ground().is_none() || view.radius < view.distance * 8.0)
    }

    /// See [`View::rolled`].
    fn roll(&mut self, view: &View, ground: [f64; 3], to: [f64; 2], part: f64) {
        let c = view.rolled(ground, to, part);
        if self.planet.is_some() {
            self.go(self.place_of(c));
        } else {
            self.set(c);
        }
        if self.view().ground().is_some() {
            self.land();
            self.clear();
        }
    }

    /// The next part of a glide after a gesture, CSS pixels. A globe rolls on
    /// evenly, also when it was let go at its rim or beside it.
    pub(super) fn glide(&mut self, at: [f64; 2], pan: [f64; 2]) {
        let view = self.view();
        let long = pan[0].hypot(pan[1]);
        if !Self::ball(&view) || long < 1e-9 {
            return self.drag(at, [at[0] + pan[0], at[1] + pan[1]]);
        }
        const ROOM: f64 = 0.85;
        let o = view.origin;
        let k = (ROOM / view.held(at).1.max(1e-9)).min(1.0);
        let at = [0, 1].map(|i| o[i] + (at[i] - o[i]) * k);
        let ground = view.held(at).0;
        let to = [0, 1].map(|i| at[i] + pan[i] / long);
        self.roll(&view, ground, to, long);
    }

    /// Moves the map by so many CSS pixels from where it is going now.
    pub fn pan(&mut self, by: [f64; 2], now: f64, ms: f64) {
        let c = self.target().sanitized(&self.viewport, self.space());
        let view = View::new(c, self.viewport, self.space());
        let o = view.origin;
        let s = [o[0] + by[0], o[1] + by[1]];
        let to = if view.globe >= 1.0 {
            view.rolled(view.held(s).0, o, 1.0)
        } else {
            let to = view.unproject_any(s);
            Camera { center: to, ..c }
        };
        self.ease(to, now, ms);
    }

    /// Changes zoom, bearing and pitch while the ground at `at` stays put.
    pub fn adjust(&mut self, at: [f64; 2], zoom: f64, bearing: f64, pitch: f64) {
        self.leave_guide();
        self.airless.level = None;
        self.set_spin(0.0);
        let old = self.view();
        let mut c = self.camera;
        c.zoom += zoom;
        c.bearing += bearing;
        c.pitch += pitch;
        let c = self.space().held(c).sanitized(&self.viewport, self.space());
        let view = View::new(c, self.viewport, self.space());
        if Self::ball(&old) && view.globe >= 1.0 {
            let (ground, before) = old.held(at);
            // Beside the globe there is nothing to hold: it changes around its middle.
            let off = before.max(view.held(at).1);
            let part = 1.0 - crate::camera::smoothstep(0.75, 1.05, off);
            return self.roll(&view, ground, at, part);
        }
        if old.ground().is_some() {
            return self.hold(&old, at, c, at);
        }
        let anchor = old.unproject_any(at);
        self.set(view.center_for_anchor(anchor, at, self.space()));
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
                c = c.sanitized(&self.viewport, self.space());
            }
        }
        self.set(c);
        self.land();
        self.clear();
    }

    /// Lets the map glide on; speeds are per millisecond.
    pub fn fling(&mut self, pan: [f64; 2], zoom: f64, bearing: f64, anchor: [f64; 2], now: f64) {
        self.stop();
        self.airless.level = None;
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
        self.effects_changed();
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

    /// Names beside the points of an overlay that is already there. The names of
    /// the map make room for them.
    pub fn name_overlay(&mut self, id: &str, names: Vec<String>, ink: Option<[f32; 4]>) {
        self.overlays.name(id, names, ink);
        self.names_give_way();
        self.place_again = true;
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
        let frames: Vec<_> = self.frames().collect();
        for f in frames {
            if self.within(f, |e| e.pictures.set_opacity(id, opacity)) == Some(true) {
                self.edition += 1;
            }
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

    /// Coarse tiles of a layer that no view needs yet; [`Engine::idle`] does
    /// not wait for them.
    pub fn picture_ahead(&self, id: &str) -> &[TileId] {
        self.pictures.ahead(id)
    }

    /// A square of RGBA with straight alpha; `None`: nothing here. False when
    /// the picture has a wrong size.
    pub fn picture_ready(&mut self, id: &str, tile: TileId, rgba: Option<Vec<u8>>) -> bool {
        let given = rgba.is_some();
        // The Earth stays as it is.
        let frame = self.space().frame;
        let beside = frame.map_or(Beside::default(), |_| Beside {
            lends: true,
            rim: self.pictures.stretched(id, tile),
        });
        let gpu = rgba.and_then(|p| self.renderer.upload_picture(p, beside));
        let good = gpu.is_some() == given;
        // One that is loaded ahead changes nothing on the screen.
        let unseen = self.pictures.wanted(id).is_empty() && !self.dirty;
        self.pictures.arrived(id, tile, gpu, self.frame);
        if let (Some(frame), true) = (frame, good && given) {
            let round = frame == geocore::Frame::Main;
            self.pictures.join(id, tile, round, &self.renderer);
        }
        if !unseen {
            self.edition += 1;
            self.dirty = true;
        }
        good
    }

    /// Points and groups of overlays near a place on the screen.
    pub fn overlays_at(&self, at: [f64; 2], radius: f64) -> Vec<Touched> {
        let (at, radius) = (at.map(|v| v as f32), radius as f32);
        let mut out = self.overlays.touched(&self.view(), at, radius);
        let known = |t: &Touched, id: &str, i| t.overlay == id && t.index == Some(i);
        let names = self.labels.owners(at, radius);
        let names: Vec<Touched> = names
            .filter(|(id, i)| !out.iter().any(|t| known(t, id, *i)))
            .filter_map(|(id, i)| self.overlays.touched_name(id, i))
            .collect();
        // A name is a part of its point: before lines and areas.
        let low = out
            .iter()
            .position(|t| t.kind != crate::overlay::OverlayKind::Points)
            .unwrap_or(out.len());
        out.splice(low..low, names);
        out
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
        out.extend(self.query_ground(&view, at, radius));
        let mut seen = std::collections::HashSet::new();
        out.retain(|p| self.look.class_alpha(p.class) > 0.0 && seen.insert((p.id, p.class)));
        out
    }

    /// What the tiles have at a point of the screen.
    fn query_ground(&mut self, view: &View, at: [f64; 2], radius: f64) -> Vec<Picked> {
        let mut out = Vec::new();
        if let Some(found) = self.query_caps(view, at, radius) {
            return found;
        }
        if let Some(ground) = view.unproject_local(at) {
            let (_, pieces) = self.pieces(view);
            let found = pieces.into_iter().rev().find(|p| {
                let (o, side) = crate::cover::local_rect(view, p.place);
                let u = [0, 1].map(|i| ((ground[i] - o[i]) / side * 4096.0) as f32);
                u[0] >= p.clip[0] && u[1] >= p.clip[1] && u[0] < p.clip[2] && u[1] < p.clip[3]
            });
            if let Some(p) = found
                && let Some(tile) = self.decode(p.place.id)
            {
                out.extend(pick::pick(
                    view,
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
        out
    }

    /// Texts on the screen now.
    pub fn visible_labels(&self) -> Vec<String> {
        self.labels.visible().map(|l| l.0.to_owned()).collect()
    }

    pub fn world_at(&self, at: [f64; 2]) -> World {
        self.view().unproject_any(at)
    }
}
