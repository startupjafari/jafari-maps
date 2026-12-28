//! Bodies other than the Earth: spheres whose poles are as good as any other
//! place, because near them the map changes to a frame with the pole on its
//! equator. The rest of the engine knows one frame and its tiles; those of the
//! others wait here. See "Другие тела" in `docs/MAP_ENGINE.md`.

use super::Engine;
use super::Picked;
use super::tiles::Slot;
use crate::camera::{Camera, EQUATOR, MAX_ZOOM, MIN_ZOOM, Padding, Place, Space, View, World};
use crate::cover::{Coverage, Piece, near_axis};
use crate::labels::Far;
use crate::picture::{Picture, Pictures, Shown, Side};
use crate::prepare::Prepared;
use crate::relief::Store;
use crate::render::{Frame as Drawing, Plot, ReliefFrame, Seen};
use crate::sun::Sun;
use crate::terrain::{Terrain, prepare_terrain_on};
use geocore::{Frame, TileId};
use geoformat::tile::Tile;
use std::collections::HashMap;
use std::mem::swap;
use std::sync::Arc;

/// Latitudes of the centre: a polar frame comes beyond the first, the main one
/// below the second. Between them the map keeps the frame it has.
const ENTER: f64 = 75.0;
const LEAVE: f64 = 70.0;
/// The change waits for the tiles of the other frame, but not beyond these.
const ENTER_NOW: f64 = 80.0;
const LEAVE_NOW: f64 = 64.0;
/// Its tiles are loaded from here on.
const NEAR: f64 = 3.0;

/// Files of the polar frames show the whole body down to this zoom, and what
/// is nearer to the pole than 30 degrees in detail.
pub const POLAR_OVERVIEW: u8 = 4;
const POLAR_REACH: f64 = 30.0;

/// Frames without a map on the screen may keep this part of the budget.
const PARKED_SHARE: usize = 8;

/// Tiles of a frame that is not on the screen, field by field as in [`Engine`].
struct Shelf {
    data: Coverage,
    tiles: HashMap<TileId, Slot>,
    wanted: Vec<TileId>,
    soon: Vec<TileId>,
    soon_terrain: Vec<TileId>,
    decoded: Vec<(TileId, Arc<Tile>)>,
    pictures: Pictures,
    terrain: Option<Store>,
    contours: HashMap<TileId, Slot>,
    terrain_wanted: Vec<TileId>,
    contours_wanted: Vec<TileId>,
    hills: Arc<Vec<(TileId, Arc<Terrain>)>>,
}

impl Shelf {
    fn new(data: Coverage) -> Self {
        Self {
            data,
            tiles: HashMap::new(),
            wanted: Vec::new(),
            soon: Vec::new(),
            soon_terrain: Vec::new(),
            decoded: Vec::new(),
            pictures: Pictures::default(),
            terrain: None,
            contours: HashMap::new(),
            terrain_wanted: Vec::new(),
            contours_wanted: Vec::new(),
            hills: Arc::default(),
        }
    }

    fn complete(&self) -> bool {
        self.wanted.is_empty()
            && self.terrain_wanted.is_empty()
            && self.contours_wanted.is_empty()
            && self.pictures.complete()
    }
}

pub(super) struct Planet {
    radius: f64,
    pub(super) frame: Frame,
    /// `None` for the current frame and for those without files.
    shelves: [Option<Box<Shelf>>; 3],
    /// The frame whose tiles were looked after in the last frame, and whether
    /// they were those of the whole view.
    tended: Option<(Frame, bool)>,
    /// It shows the circles that the current one cannot.
    caps: bool,
}

/// Zooms of the files of a layer; `None`: no files.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlanetLayer {
    /// First and last zoom in the frames, in the order of [`Frame::ALL`].
    pub zooms: [Option<[u8; 2]>; 3],
    pub opacity: f32,
    /// Larger is drawn above.
    pub order: i32,
}

/// What the other frame adds to the picture.
pub(super) struct Caps {
    frame: Frame,
    view: View,
    pieces: Vec<Piece>,
    contours: Vec<Piece>,
    pictures: Vec<Vec<Shown>>,
}

/// The rectangle of the detailed part of a polar frame.
fn polar_detail(min_zoom: u8, max_zoom: u8) -> Coverage {
    Coverage {
        min: World::from_sphere(-POLAR_REACH, POLAR_REACH),
        max: World::from_sphere(POLAR_REACH, -POLAR_REACH),
        min_zoom,
        max_zoom,
    }
}

const fn whole(min_zoom: u8, max_zoom: u8) -> Coverage {
    Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom,
        max_zoom,
    }
}

impl Engine {
    // ------------------------------------------------------- the body --

    /// The map is of a sphere of this radius, metres, not of the Earth. Comes
    /// before any tile, terrain or camera.
    pub fn set_body(&mut self, radius: f64) {
        let radius = if radius.is_finite() {
            radius.max(1.0)
        } else {
            1.0
        };
        self.planet = Some(Planet {
            radius,
            frame: Frame::Main,
            shelves: [None, None, None],
            tended: None,
            caps: false,
        });
        self.set(self.camera);
        self.dirty = true;
    }

    /// Metres from the centre of the body to zero of its heights; the Earth is
    /// seen as the sphere of its equator.
    pub fn radius(&self) -> f64 {
        self.space().circumference / std::f64::consts::TAU
    }

    /// There are tiles of the map in a polar frame, down to `max_zoom`.
    pub fn add_frame(&mut self, frame: Frame, max_zoom: u8) {
        let min_zoom = self.data.min_zoom.min(max_zoom);
        let Some(p) = self.planet.as_mut().filter(|_| frame != Frame::Main) else {
            return;
        };
        p.shelves[frame as usize] = Some(Box::new(Shelf::new(polar_detail(min_zoom, max_zoom))));
        self.dirty = true;
    }

    /// The same for the heights; after [`Engine::add_frame`].
    pub fn add_terrain_frame(&mut self, frame: Frame, max_zoom: u8) {
        self.within(frame, |e| {
            let mut store =
                Store::new(World { x: 0.0, y: 0.0 }, World { x: 1.0, y: 1.0 }, max_zoom);
            store.detail = Some(polar_detail(0, max_zoom));
            e.terrain = Some(store);
        });
        self.dirty = true;
    }

    /// The frame of the map on the screen: that of [`Engine::camera`], of
    /// [`Engine::view`] and of everything that is a [`World`].
    pub fn body_frame(&self) -> Frame {
        self.planet.as_ref().map_or(Frame::Main, |p| p.frame)
    }

    /// Frames that have files.
    pub fn frames(&self) -> impl Iterator<Item = Frame> {
        let there = Frame::ALL.map(|f| {
            f == self.body_frame()
                || self
                    .planet
                    .as_ref()
                    .is_some_and(|p| p.shelves[f as usize].is_some())
        });
        Frame::ALL
            .into_iter()
            .zip(there)
            .filter_map(|(f, t)| t.then_some(f))
    }

    pub(super) fn space(&self) -> Space {
        match &self.planet {
            None => self.projection.into(),
            Some(p) => Space::sphere(self.projection, p.radius, p.frame),
        }
    }

    /// The Sun in the axes of the current frame.
    pub(super) fn light(&self) -> Option<Sun> {
        let sun = self.sun?;
        let (lng, lat) = self.body_frame().forward(sun.lng, sun.lat);
        Some(match self.planet {
            None => sun,
            Some(_) => Sun { lng, lat },
        })
    }

    // ----------------------------------------------- true coordinates --

    /// A place with true coordinates on the map as it is now.
    pub fn at(&self, lng: f64, lat: f64) -> World {
        match &self.planet {
            None => World::from_lnglat(lng, lat),
            Some(p) => World::in_frame(p.frame, lng, lat),
        }
    }

    /// The same for what is only put on the screen: on the globe of the Earth a
    /// place goes up to the poles, beyond the tiles.
    pub fn at_most(&self, lng: f64, lat: f64) -> World {
        let globe = self.space().projection == crate::camera::Projection::Globe;
        if globe && lat.abs() > geocore::mercator::MAX_LAT {
            return match &self.planet {
                None => World::from_sphere(lng, lat),
                Some(_) => self.at(lng, lat),
            };
        }
        self.at(lng, lat)
    }

    /// True coordinates of a place of the map.
    pub fn lnglat(&self, w: World) -> (f64, f64) {
        match &self.planet {
            None => w.to_lnglat(),
            Some(p) => w.from_frame(p.frame),
        }
    }

    /// A line or a ring of places with true coordinates, in one piece: where the
    /// world ends it goes on beside it.
    pub fn path(&self, places: impl IntoIterator<Item = (f64, f64)>) -> Vec<World> {
        let mut out: Vec<World> = Vec::new();
        for (lng, lat) in places {
            let mut w = self.at(lng, lat);
            if let (Some(_), Some(last)) = (&self.planet, out.last()) {
                w.x -= (w.x - last.x).round();
            }
            out.push(w);
        }
        out
    }

    /// West, south, east, north of a rectangle of the map. In a polar frame its
    /// sides are no meridians: the box around it, all longitudes at a pole.
    pub fn bounds(&self, min: World, max: World) -> [f64; 4] {
        let frame = self.body_frame();
        if frame == Frame::Main {
            let ((w, n), (e, s)) = (self.lnglat(min), self.lnglat(max));
            return [w, s, e, n];
        }
        let middle = World {
            x: (min.x + max.x) / 2.0,
            y: (min.y + max.y) / 2.0,
        };
        let (lng, lat) = self.lnglat(middle);
        let mut b = [lng, lat, lng, lat];
        for i in 0..=8 {
            let k = f64::from(i) / 8.0;
            let (x, y) = (min.x + (max.x - min.x) * k, min.y + (max.y - min.y) * k);
            for (x, y) in [(x, min.y), (x, max.y), (min.x, y), (max.x, y)] {
                let (l, p) = self.lnglat(World { x, y });
                let l = lng + crate::camera::turn(lng, l);
                b = [b[0].min(l), b[1].min(p), b[2].max(l), b[3].max(p)];
            }
        }
        // The pole is where the frame has 0, 0.
        let pole = self.at(0.0, if frame == Frame::North { 90.0 } else { -90.0 });
        let held = min.y <= pole.y && pole.y <= max.y && {
            let x = pole.x + (min.x - pole.x).ceil();
            x <= max.x
        };
        match (held, frame) {
            (true, Frame::North) => [-180.0, b[1], 180.0, 90.0],
            (true, _) => [-180.0, -90.0, 180.0, b[3]],
            _ => b,
        }
    }

    pub fn camera_at(&self, p: Place) -> Camera {
        match &self.planet {
            None => p.camera(Frame::Main, false),
            Some(b) => p.camera(b.frame, true),
        }
    }

    pub fn place_of(&self, c: Camera) -> Place {
        Place::of(c, self.body_frame(), self.planet.is_some())
    }

    /// The camera in true coordinates.
    pub fn place(&self) -> Place {
        self.place_of(self.camera)
    }

    /// Metres above the zero of the heights from the loaded tiles of any frame.
    pub fn elevation_at(&self, lng: f64, lat: f64) -> Option<f64> {
        let here = self.elevation(self.at(lng, lat));
        let others = self.planet.iter().flat_map(|p| {
            let all = Frame::ALL.into_iter().zip(&p.shelves);
            all.filter_map(move |(f, s)| {
                let store = s.as_ref()?.terrain.as_ref()?;
                store.elevation(World::in_frame(f, lng, lat))
            })
        });
        here.into_iter().chain(others).next()
    }

    /// Camera that shows a box, true coordinates in degrees: west, south, east,
    /// north. It may go round a pole.
    pub fn fit_box(&self, [w, s, e, n]: [f64; 4], extra: Padding, max_zoom: f64) -> Camera {
        let view = self.view();
        if self.planet.is_none() {
            let (min, max) = (World::from_lnglat(w, n), World::from_lnglat(e, s));
            return view.fit(min, max, extra, max_zoom);
        }
        let wide = if e >= w { e - w } else { e - w + 360.0 };
        let mut to = self.place();
        (to.lng, to.lat) = if wide > 180.0 && s >= 0.0 {
            (0.0, 90.0)
        } else if wide > 180.0 && n <= 0.0 {
            (0.0, -90.0)
        } else {
            (w + wide / 2.0, (s + n) / 2.0)
        };
        let center = to.vector();
        // The rim of the box on the plane that touches the globe there.
        let mut reach: f64 = 0.0;
        for i in 0..=16 {
            let k = f64::from(i) / 16.0;
            let (x, y) = (w + wide * k, s + (n - s) * k);
            for (lng, lat) in [(x, s), (x, n), (w, y), (e, y)] {
                let v = Place { lng, lat, ..to }.vector();
                let cos: f64 = (0..3).map(|i| v[i] * center[i]).sum();
                reach = reach.max(if cos <= 0.0 {
                    1.0
                } else {
                    (1.0 - cos * cos).sqrt()
                });
            }
        }
        let p = self.viewport.padding;
        let room = [
            self.viewport.width - p.left - p.right - extra.left - extra.right,
            self.viewport.height - p.top - p.bottom - extra.top - extra.bottom,
        ];
        let r = room[0].min(room[1]).max(32.0) / 2.0 / reach.max(1e-9);
        to.zoom = (r * std::f64::consts::TAU / crate::camera::TILE_SIZE)
            .log2()
            .clamp(MIN_ZOOM, max_zoom.min(MAX_ZOOM));
        // The middle of the free room is not that of the screen.
        let ws = crate::camera::TILE_SIZE * to.zoom.exp2();
        let (sx, sy) = (
            (extra.right - extra.left) / 2.0,
            (extra.bottom - extra.top) / 2.0,
        );
        if (sx, sy) != (0.0, 0.0) {
            let (sin, cos) = to.bearing.to_radians().sin_cos();
            let (dx, dy) = (sx * cos - sy * sin, sx * sin + sy * cos);
            to = to.moved(dx / ws * 360.0, -dy / ws * 360.0);
        }
        self.camera_at(to)
    }

    // -------------------------------------------------------- movement --

    /// [`Engine::jump`], [`Engine::ease`], [`Engine::fly`] and
    /// [`Engine::travel`] in true coordinates. A camera belongs to the frame it
    /// was made in, a place does not: hosts should keep places.
    pub fn jump_to(&mut self, p: Place) {
        self.jump(self.camera_at(p));
    }

    pub fn ease_to(&mut self, p: Place, now: f64, ms: f64) {
        self.ease(self.camera_at(p), now, ms);
    }

    pub fn fly_to(&mut self, p: Place, now: f64) {
        self.fly(self.camera_at(p), now);
    }

    pub fn travel_to(&mut self, from: Place, to: Place, k: f64) {
        self.travel(self.camera_at(from), self.camera_at(to), k);
    }

    /// [`Engine::target`] in true coordinates.
    pub fn target_place(&self) -> Place {
        self.voyage.map_or_else(
            || self.place_of(self.target()),
            |v| self.leveled(v.target()),
        )
    }

    /// A flight over the sphere. On the Earth `None` but near a pole of the
    /// globe, where the plane is too far stretched to go along it; the zooms of
    /// its places are then those of the equator, see [`Engine::leveled`].
    pub(super) fn voyage(&self, from: Camera, to: Camera) -> Option<(Place, Place)> {
        const POLAR: f64 = 70.0;
        if self.planet.is_none() {
            let space = self.space();
            let polar = |c: &Camera| space.round(c) && self.place_of(*c).lat.abs() > POLAR;
            let level = |c: Camera| {
                let mut p = self.place_of(c);
                p.zoom -= space.sag(c.center.y);
                p
            };
            let globe = space.projection == crate::camera::Projection::Globe;
            let near = globe && (polar(&from) || polar(&to));
            return near.then(|| (level(from), level(to)));
        }
        let fixed = |c: Camera| {
            let mut p = self.place_of(c);
            p.zoom = p.zoom.clamp(MIN_ZOOM, MAX_ZOOM);
            p.pitch = p.pitch.clamp(0.0, self.space().max_pitch(p.zoom));
            p
        };
        Some((fixed(from), fixed(to)))
    }

    /// [`Engine::expect`] on other bodies; false on the Earth.
    pub(super) fn expect_round(&mut self, cameras: &[Camera]) -> bool {
        if self.planet.is_none() {
            return false;
        }
        let places: Vec<Place> = cameras.iter().map(|c| self.place_of(*c)).collect();
        let frames: Vec<Frame> = self.frames().collect();
        let home = |p: &Place| {
            let pole = if p.lat < 0.0 {
                Frame::South
            } else {
                Frame::North
            };
            let polar = p.lat.abs() > ENTER && frames.contains(&pole);
            if polar { pole } else { Frame::Main }
        };
        for f in &frames {
            let mine: Vec<Place> = places.iter().filter(|p| home(p) == *f).copied().collect();
            self.within(*f, |e| {
                let cameras: Vec<Camera> = mine.iter().map(|p| e.camera_at(*p)).collect();
                e.expect_here(&cameras);
            });
        }
        true
    }

    /// A place of a [`Voyage`](crate::anim::Voyage) with the zoom of a camera.
    pub(super) fn leveled(&self, mut p: Place) -> Place {
        p.zoom += self.space().sag(World::from_sphere(0.0, p.lat).y);
        p
    }

    /// [`Engine::go`] for such a place.
    pub(super) fn arrive(&mut self, p: Place) {
        self.go(self.leveled(p));
    }

    /// Puts the camera of another body anywhere, also where the current frame
    /// has no tiles.
    pub(super) fn go(&mut self, p: Place) {
        if let Some(f) = self.other_frame(p.lat, true) {
            self.change_frame(f);
        }
        self.set(self.camera_at(p));
    }

    /// The frame that a latitude asks for, if it is another one. `now`: whether
    /// its tiles are there or not.
    fn other_frame(&self, lat: f64, now: bool) -> Option<Frame> {
        let p = self.planet.as_ref()?;
        let pole = if lat < 0.0 {
            Frame::South
        } else {
            Frame::North
        };
        let has = |f: Frame| p.shelves[f as usize].is_some();
        let (enter, leave) = if now {
            (ENTER_NOW, LEAVE_NOW)
        } else {
            (ENTER, LEAVE)
        };
        let to = match p.frame {
            Frame::Main if lat.abs() > enter => pole,
            Frame::Main => return None,
            f if f != pole && lat.abs() > leave => pole,
            f if f != pole || lat.abs() < leave => Frame::Main,
            _ => return None,
        };
        // A body may have files of one pole only.
        let to = if has(to) { to } else { Frame::Main };
        (to != p.frame && has(to)).then_some(to)
    }

    /// Changes the frame when it is time: nothing on the screen moves.
    pub(super) fn settle_frame(&mut self) {
        if self.planet.is_none() {
            return;
        }
        let lat = self.place().lat;
        let to = self.other_frame(lat, true).or_else(|| {
            let to = self.other_frame(lat, false)?;
            let p = self.planet.as_ref()?;
            let ready = p.tended == Some((to, true));
            (ready && p.shelves[to as usize].as_ref()?.complete()).then_some(to)
        });
        if let Some(f) = to {
            self.change_frame(f);
        }
    }

    fn change_frame(&mut self, to: Frame) {
        let from = self.body_frame();
        let place = self.place();
        let Some(shelf) = self
            .planet
            .as_mut()
            .and_then(|p| p.shelves[to as usize].take())
        else {
            return;
        };
        let mut shelf = shelf;
        self.exchange(&mut shelf);
        if let Some(p) = &mut self.planet {
            p.shelves[from as usize] = Some(shelf);
            p.frame = to;
            p.tended = None;
        }
        self.camera = self
            .camera_at(place)
            .sanitized(&self.viewport, self.space());
        let turn = |w: World| {
            let (lng, lat) = w.from_frame(from);
            World::in_frame(to, lng, lat)
        };
        self.overlays.turn(&turn);
        self.labels.turn(&turn);
        self.built = None;
        self.placed_at = f64::MIN;
        self.placed_view = None;
        self.place_again = true;
        self.edition += 1;
        self.dirty = true;
    }

    fn exchange(&mut self, s: &mut Shelf) {
        swap(&mut self.data, &mut s.data);
        swap(&mut self.tiles, &mut s.tiles);
        swap(&mut self.wanted, &mut s.wanted);
        swap(&mut self.soon, &mut s.soon);
        swap(&mut self.soon_terrain, &mut s.soon_terrain);
        swap(&mut self.decoded, &mut s.decoded);
        swap(&mut self.pictures, &mut s.pictures);
        swap(&mut self.terrain, &mut s.terrain);
        swap(&mut self.contours, &mut s.contours);
        swap(&mut self.terrain_wanted, &mut s.terrain_wanted);
        swap(&mut self.contours_wanted, &mut s.contours_wanted);
        swap(&mut self.hills, &mut s.hills);
    }

    /// Does something as if another frame were on the screen, with the same
    /// view of the ground. `None`: there is no such frame.
    pub fn within<R>(&mut self, frame: Frame, f: impl FnOnce(&mut Self) -> R) -> Option<R> {
        let here = self.body_frame();
        if frame == here {
            return Some(f(self));
        }
        let (camera, place) = (self.camera, self.place());
        let mut shelf = self.planet.as_mut()?.shelves[frame as usize].take()?;
        self.exchange(&mut shelf);
        let turn = |e: &mut Self, f: Frame| {
            if let Some(p) = &mut e.planet {
                p.frame = f;
            }
        };
        turn(self, frame);
        self.camera = self.camera_at(place);
        let out = f(self);
        self.exchange(&mut shelf);
        turn(self, here);
        self.camera = camera;
        self.planet.as_mut()?.shelves[frame as usize] = Some(shelf);
        Some(out)
    }

    // ----------------------------------------------------------- tiles --

    /// As [`Engine::terrain_blob`], for tests and hosts without workers: the
    /// slopes are those of this body.
    pub(super) fn heights(&self, id: TileId, blob: &[u8]) -> geoformat::Result<Terrain> {
        let c = self
            .planet
            .as_ref()
            .map_or(EQUATOR, |_| self.space().circumference);
        prepare_terrain_on(c, id, blob)
    }

    pub fn tile_ready_in(&mut self, frame: Frame, id: TileId, p: Prepared, blob: Vec<u8>) {
        self.within(frame, |e| e.tile_ready(id, p, blob));
    }

    pub fn tile_empty_in(&mut self, frame: Frame, id: TileId) {
        self.within(frame, |e| e.tile_empty(id));
    }

    pub fn terrain_ready_in(&mut self, frame: Frame, id: TileId, t: Option<Terrain>) {
        self.within(frame, |e| e.terrain_ready(id, t));
    }

    /// Pictures of the ground in every frame that has them; `fresh` as in
    /// [`Engine::set_picture`].
    pub fn set_planet_layer(&mut self, id: &str, layer: Option<PlanetLayer>, fresh: bool) {
        for f in Frame::ALL {
            let picture = layer.and_then(|l| {
                let [min, max] = l.zooms[f as usize]?;
                let shallow = f != Frame::Main && max > POLAR_OVERVIEW;
                Some(Picture {
                    data: whole(
                        min,
                        if shallow {
                            POLAR_OVERVIEW.max(min)
                        } else {
                            max
                        },
                    ),
                    detail: shallow.then(|| polar_detail(min, max)),
                    opacity: l.opacity,
                    fade: None,
                    order: l.order,
                    night: false,
                    poles: None,
                    side: Side::Both,
                })
            });
            self.within(f, |e| e.set_picture(id, picture, fresh));
        }
    }

    /// Bytes on the GPU of the frames that are not on the screen.
    pub(super) fn parked_bytes(&self) -> usize {
        let shelves = self.planet.iter().flat_map(|p| p.shelves.iter().flatten());
        shelves
            .map(|s| {
                let tiles = s.tiles.values().chain(s.contours.values());
                let heights = s.terrain.as_ref().map_or(0, Store::gpu_bytes);
                heights + s.pictures.bytes() + tiles.map(Slot::gpu_bytes).sum::<usize>()
            })
            .sum()
    }

    /// Nothing is missing in the part of the picture that the other frame draws.
    pub(super) fn caps_complete(&self) -> bool {
        self.planet.as_ref().is_none_or(|p| {
            let shelf = p.tended.and_then(|(f, _)| p.shelves[f as usize].as_ref());
            !p.caps || shelf.is_none_or(|s| s.complete())
        })
    }

    // ------------------------------------------------- the other frame --

    /// The circles around the poles of a frame are out of its square.
    fn caps_seen(view: &View) -> bool {
        const STEPS: i32 = 48;
        let [w, h] = [view.viewport.width, view.viewport.height];
        view.globe >= 1.0
            && (0..STEPS).any(|i| {
                [0.0, 1.0].iter().any(|&y| {
                    let x = f64::from(i) / f64::from(STEPS);
                    let at = view.project_local(view.local(World { x, y }));
                    at.is_some_and(|s| {
                        (-64.0..w + 64.0).contains(&s[0]) && (-64.0..h + 64.0).contains(&s[1])
                    })
                })
            })
    }

    /// Loads the tiles of the frame that the map will change to, and those that
    /// show what the current one cannot.
    pub(super) fn tend_other_frame(&mut self, view: &View) -> Option<Caps> {
        let p = self.planet.as_ref()?;
        let (was, here) = (p.tended, p.frame);
        let lat = self.place().lat;
        let has = |f: &Frame| p.shelves[*f as usize].is_some();
        let poles = if lat < 0.0 {
            [Frame::South, Frame::North]
        } else {
            [Frame::North, Frame::South]
        };
        let other = match here {
            Frame::Main => poles.into_iter().find(has),
            _ => Some(Frame::Main).filter(has),
        };
        let caps = Self::caps_seen(view);
        let near = match here {
            Frame::Main => lat.abs() > ENTER - NEAR && other == Some(poles[0]),
            _ => lat.abs() < LEAVE + NEAR,
        };
        let now = other.filter(|_| caps || near).map(|f| (f, near));
        if let Some(p) = &mut self.planet {
            (p.tended, p.caps) = (now, caps && now.is_some());
        }
        if let Some((old, _)) = was.filter(|w| now.is_none_or(|n| n.0 != w.0)) {
            self.within(old, |e| e.park());
        }
        let (frame, _) = now?;
        let made = self.within(frame, |e| {
            let mut view = e.view();
            view.caps = !near;
            let contours = e.update_relief(&view);
            let (want, pieces) = e.pieces(&view);
            e.update_wanted(&want);
            for p in &pieces {
                if let Some(Slot::Ready(t)) = e.tiles.get_mut(&p.place.id) {
                    t.used = e.frame;
                }
            }
            e.evict();
            let (sun, budget) = (e.light(), e.budget / super::frame::PICTURE_SHARE);
            let pictures = e.pictures.update(&view, sun, e.frame, budget);
            // It lies flat: the raised ground of the map covers its rim.
            let flat = View::new(e.camera, e.viewport, e.space());
            Caps {
                frame,
                view: flat,
                pieces,
                contours,
                pictures,
            }
        })?;
        caps.then_some(made)
    }

    /// [`Engine::query`] inside the circles; `None` elsewhere.
    pub(super) fn query_caps(
        &mut self,
        view: &View,
        at: [f64; 2],
        radius: f64,
    ) -> Option<Vec<Picked>> {
        let (from, place) = {
            let p = self.planet.as_ref().filter(|p| p.caps)?;
            (p.tended?.0, view.world(view.unproject_local(at)?))
        };
        if (0.0..=1.0).contains(&place.y) {
            return None;
        }
        let to = self.body_frame();
        let found = self.within(from, |e| {
            let view = e.view();
            e.query_ground(&view, at, radius)
        });
        let mut found = found.unwrap_or_default();
        for p in &mut found {
            let (lng, lat) = p.world.from_frame(from);
            p.world = World::in_frame(to, lng, lat);
        }
        Some(found)
    }

    /// Nobody looks at this frame now.
    fn park(&mut self) {
        self.wanted.clear();
        self.terrain_wanted.clear();
        self.contours_wanted.clear();
        let budget = self.budget;
        self.budget = budget / PARKED_SHARE;
        // Everything of an earlier frame may go.
        self.frame += 1;
        self.evict();
        self.pictures.rest(self.frame, self.budget);
        self.frame -= 1;
        self.budget = budget;
    }
}

impl Planet {
    /// Where a place of the other frame is in the one on the screen; `None`
    /// outside of the circles that only the other one has.
    pub(super) fn caps_turn(&self, c: &Caps) -> impl Fn(World) -> Option<World> + use<> {
        let (from, to) = (c.frame, self.frame);
        move |w| {
            let (lng, lat) = w.from_frame(from);
            let w = World::in_frame(to, lng, lat);
            (!(0.0..=1.0).contains(&w.y)).then_some(w)
        }
    }

    /// Names in the circles.
    pub(super) fn far_names<'a>(
        &'a self,
        c: &'a Caps,
        turn: &'a dyn Fn(World) -> Option<World>,
    ) -> Option<Far<'a>> {
        let shelf = self.shelves[c.frame as usize].as_ref()?;
        let near = c.pieces.iter().filter(|p| near_axis(p.place.id));
        let tiles = near
            .filter_map(|p| match shelf.tiles.get(&p.place.id) {
                Some(Slot::Ready(t)) => Some((*p, &t.labels[..])),
                _ => None,
            })
            .collect();
        Some(Far {
            view: &c.view,
            tiles,
            turn,
        })
    }

    /// The drawing of the circles, a small one inside of that of the map.
    pub(super) fn draw_caps<'a>(&'a self, c: &'a Caps, whole: &Drawing<'a>) -> Option<Drawing<'a>> {
        let shelf = self.shelves[c.frame as usize].as_ref()?;
        let drawn = |list: &[Piece], from: &'a HashMap<TileId, Slot>| -> Vec<_> {
            list.iter()
                .filter(|p| near_axis(p.place.id))
                .filter_map(|p| match from.get(&p.place.id) {
                    Some(Slot::Ready(t)) => Some((*p, &t.gpu)),
                    _ => None,
                })
                .collect()
        };
        let pieces = drawn(&c.pieces, &shelf.tiles);
        let relief = whole.relief.as_ref().and_then(|r| {
            let store = shelf.terrain.as_ref()?;
            let mut places = store.places(&c.view, false);
            places.retain(|p| near_axis(p.id));
            let plots: Vec<Plot> = places.into_iter().map(|p| store.plot(p)).collect();
            Some(ReliefFrame {
                plots,
                contours: drawn(&c.contours, &shelf.contours),
                floors: pieces.iter().map(|p| store.plot(p.0.place)).collect(),
                ..*r
            })
        });
        let lines = relief.as_ref().map_or(&[][..], |r| &r.contours[..]);
        let seen = Seen::new(&c.view, whole.rows, 0.0, &pieces, lines);
        let mut sheets = shelf.pictures.sheets(&c.pictures);
        sheets.retain(|s| near_axis(s.place.id));
        let (lng, lat) = whole.sun.map_or((0.0, 0.0), |s| {
            let (lng, lat) = self.frame.inverse(s.lng, s.lat);
            c.frame.forward(lng, lat)
        });
        Some(Drawing {
            view: &c.view,
            look: whole.look,
            rows: whole.rows,
            pieces,
            seen,
            casters: Vec::new(),
            growth: 0.0,
            sheets,
            compare: whole.compare,
            overlay: None,
            quads: whole.quads,
            marks: whole.marks,
            relief,
            sun: whole.sun.map(|_| Sun { lng, lat }),
            sunlight: None,
            moving: whole.moving,
            time: whole.time,
            profile: whole.profile,
            caps: true,
            other: None,
        })
    }
}
