//! Camera and projection: the only place that knows how the ground maps to
//! the screen. All of it is f64; the GPU receives positions relative to the
//! camera centre, so precision does not depend on where on Earth we look.
//!
//! Local ground space: origin at the camera centre, x east, y south, z up,
//! unit = one CSS pixel at the current zoom.

use crate::terrain::Terrain;
#[cfg(feature = "render")]
use crate::worlds::{between, cross, dot, spun};
use geocore::{Frame, TileId, mercator};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

pub const TILE_SIZE: f64 = 512.0;
pub const MIN_ZOOM: f64 = 0.0;
pub const MAX_ZOOM: f64 = 22.0;
pub const MAX_PITCH: f64 = 70.0;
/// Points along a side in [`View::bend_net`].
pub(crate) const NET: usize = 5;
/// The same where the camera stands on another body, and the zooms between which
/// it comes to that.
const STANDING_PITCH: f64 = 88.0;
const STAND: (f64, f64) = (6.0, 10.0);
const FOV: f64 = 0.62;
/// Ground farther than this many camera distances dissolves in haze.
pub const FAR: f64 = 5.0;
/// The globe is fully round below the first zoom and flat above the second.
const GLOBE_ZOOM: (f64, f64) = (4.6, 6.2);
/// Equator of the Earth, metres.
pub const EQUATOR: f64 = 40_075_016.686;
/// The flat map of a sphere becomes the sphere itself between these latitudes
/// of its centre, and from the first zoom to the second one everywhere: there
/// is no plane that two frames could share.
const CURL_LAT: (f64, f64) = (60.0, 70.0);
const CURL_ZOOM: (f64, f64) = (6.5, 8.0);
/// Nearer to a pole a place has no longitude that means anything.
const LAST_LAT: f64 = 89.999_9;
/// The same as a distance from the equator in the unit square world. Its tiles
/// end at 0.5, a sphere goes on.
const LAST_Y: f64 = 2.22;
/// Cosine of the latitude where the tiles end, 1 / cosh(π). The zoom of a
/// camera on the Earth nearer to a pole is counted as if it stood there.
const LAST_COS: f64 = 0.086_266_738_334_054_43;
/// A plane does not come nearer to the ends of the tiles than this.
const EDGE: f64 = 0.47;
/// The disc of a globe up to this part of its radius is held where it is; from
/// there to its rim and beyond a pointer turns it evenly, without a leap.
#[cfg(feature = "render")]
const GRIP: f64 = 0.94;
/// The bearing is kept below the first latitude of the centre and turns freely
/// above the second one, where north is on every side.
#[cfg(feature = "render")]
const NORTH_UP: (f64, f64) = (55.0, 80.0);
/// A globe seen as a whole turns evenly under a pointer; the ground stays under
/// it when the radius is much larger than the picture: in halves of the diagonal
/// of the screen.
#[cfg(feature = "render")]
const HELD: (f64, f64) = (1.5, 4.0);

/// Position in the unit square world, y down.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct World {
    pub x: f64,
    pub y: f64,
}

impl World {
    pub fn from_lnglat(lng: f64, lat: f64) -> Self {
        let (x, y) = mercator::project(lng, lat);
        Self { x, y }
    }

    pub fn to_lnglat(self) -> (f64, f64) {
        mercator::unproject(self.x, self.y)
    }

    /// Unlike [`World::from_lnglat`] it goes on beyond the square of the tiles,
    /// up to the poles themselves.
    pub fn from_sphere(lng: f64, lat: f64) -> Self {
        let sin = lat.clamp(-LAST_LAT, LAST_LAT).to_radians().sin();
        Self {
            x: lng / 360.0 + 0.5,
            y: 0.5 - sin.atanh() / TAU,
        }
    }

    /// A place of a sphere with true coordinates, in a frame.
    pub fn in_frame(frame: Frame, lng: f64, lat: f64) -> Self {
        let (lng, lat) = frame.forward(lng, lat);
        Self::from_sphere(lng, lat)
    }

    /// True coordinates of a place in a frame.
    pub fn from_frame(self, frame: Frame) -> (f64, f64) {
        let (lng, lat) = self.to_lnglat();
        frame.inverse(lng, lat)
    }
}

/// What the camera looks at, and how that is laid out in the plane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Space {
    pub projection: Projection,
    /// Length of the equator, metres.
    pub circumference: f64,
    /// `None`: the Earth. Other bodies are exact spheres, seen in one of the
    /// frames of [`geocore::body`]. There the zoom of the camera tells the
    /// scale on the ground, whatever the latitude, because the latitude is
    /// another one in every frame; and the globe does not become flat.
    pub frame: Option<Frame>,
}

impl From<Projection> for Space {
    fn from(projection: Projection) -> Self {
        Self {
            projection,
            circumference: EQUATOR,
            frame: None,
        }
    }
}

impl Space {
    pub fn sphere(projection: Projection, radius: f64, frame: Frame) -> Self {
        Self {
            projection,
            circumference: radius * TAU,
            frame: Some(frame),
        }
    }

    /// How many zooms sooner than on the Earth the same number of metres takes
    /// the same place on the screen; 0 for the Earth.
    pub fn nearer(&self) -> f64 {
        (EQUATOR / self.circumference).log2()
    }

    /// How far a camera may be tilted. On another body it may stand on the ground
    /// and see the horizon; far from it there is nothing to stand on.
    pub fn max_pitch(&self, zoom: f64) -> f64 {
        match self.frame {
            None => MAX_PITCH,
            Some(_) => {
                MAX_PITCH + (STANDING_PITCH - MAX_PITCH) * smoothstep(STAND.0, STAND.1, zoom)
            }
        }
    }

    /// 1 where the ground is a plane or a sphere, 0 where it changes from one to
    /// the other and a little before: raised ground knows only these two.
    #[cfg(feature = "render")]
    pub(crate) fn settled(&self, c: &Camera) -> f64 {
        const ROOM: (f64, f64) = (0.5, 3.0);
        if (self.projection, self.frame) != (Projection::Mercator, Some(Frame::Main)) {
            return 1.0;
        }
        let lat = c.center.to_lnglat().1.abs();
        // How far before the change, and how far beyond it.
        let part = |v: f64, (a, b): (f64, f64), room: f64| {
            (1.0 - smoothstep(a - room, a, v), smoothstep(b, b + room, v))
        };
        let (flat_a, round_a) = part(c.zoom, CURL_ZOOM, ROOM.0);
        let (flat_b, round_b) = part(lat, CURL_LAT, ROOM.1);
        (flat_a * flat_b).max(round_a).max(round_b)
    }

    /// Zooms from the same size of the globe with its equator in the middle to
    /// that of a camera, 0 or less: on the Earth the zoom tells the scale of the
    /// plane, which grows towards the poles.
    pub(crate) fn sag(&self, y: f64) -> f64 {
        if self.frame.is_some() || self.projection == Projection::Mercator {
            return 0.0;
        }
        (1.0 / (PI * (1.0 - 2.0 * y)).cosh()).max(LAST_COS).log2()
    }

    /// Over a pole of the Earth there is nothing to come near to: the globe
    /// stays one.
    #[cfg(feature = "render")]
    pub(crate) fn held(&self, mut c: Camera) -> Camera {
        let beyond = (c.center.y - 0.5).abs() > EDGE;
        if self.frame.is_none() && self.projection == Projection::Globe && beyond {
            c.zoom = c.zoom.min(GLOBE_ZOOM.0);
        }
        c
    }

    /// A camera that sees a true sphere.
    #[cfg(feature = "render")]
    pub(crate) fn round(&self, c: &Camera) -> bool {
        self.share(c) >= 1.0
    }

    /// 0 = plane, 1 = sphere.
    fn share(&self, c: &Camera) -> f64 {
        match (self.projection, self.frame) {
            (Projection::Mercator, None) => 0.0,
            (Projection::Globe, None) => 1.0 - smoothstep(GLOBE_ZOOM.0, GLOBE_ZOOM.1, c.zoom),
            (Projection::Mercator, Some(Frame::Main)) => {
                let lat = c.center.to_lnglat().1.abs();
                smoothstep(CURL_LAT.0, CURL_LAT.1, lat).max(smoothstep(
                    CURL_ZOOM.0,
                    CURL_ZOOM.1,
                    c.zoom,
                ))
            }
            (_, Some(_)) => 1.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub center: World,
    pub zoom: f64,
    /// Degrees clockwise.
    pub bearing: f64,
    pub pitch: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: World { x: 0.5, y: 0.5 },
            zoom: 2.0,
            bearing: 0.0,
            pitch: 0.0,
        }
    }
}

/// A camera in true coordinates, whatever the frame of the map is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lng: f64,
    pub lat: f64,
    pub zoom: f64,
    /// Degrees clockwise from true north.
    pub bearing: f64,
    pub pitch: f64,
}

/// Direction from the centre of a sphere to a place of its map.
#[cfg(feature = "render")]
pub(crate) fn unit_of(w: World) -> [f64; 3] {
    let (lng, lat) = w.to_lnglat();
    unit(lng, lat)
}

fn unit(lng: f64, lat: f64) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

impl Place {
    /// `round`: a sphere, where the camera may stand on a pole.
    pub(crate) fn camera(self, frame: Frame, round: bool) -> Camera {
        // On the pole itself nothing tells where north is.
        let lat = if round {
            self.lat.clamp(-LAST_LAT, LAST_LAT)
        } else {
            self.lat
        };
        let beyond = !round && lat.abs() > mercator::MAX_LAT;
        Camera {
            center: if beyond {
                World::from_sphere(self.lng, lat)
            } else if round {
                World::in_frame(frame, self.lng, lat)
            } else {
                World::from_lnglat(self.lng, lat)
            },
            zoom: self.zoom,
            bearing: turn(0.0, self.bearing + frame.north(self.lng, lat)),
            pitch: self.pitch,
        }
    }

    pub(crate) fn of(c: Camera, frame: Frame, round: bool) -> Self {
        let (lng, lat) = if round {
            c.center.from_frame(frame)
        } else {
            c.center.to_lnglat()
        };
        Self {
            lng,
            lat,
            zoom: c.zoom,
            bearing: if frame == Frame::Main {
                c.bearing
            } else {
                turn(0.0, c.bearing - frame.north(lng, lat))
            },
            pitch: c.pitch,
        }
    }

    /// Unit vector from the centre of the sphere.
    pub(crate) fn vector(&self) -> [f64; 3] {
        unit(self.lng, self.lat)
    }

    /// Moved over the sphere by degrees to the east and to the north, without a
    /// turn on the screen.
    pub(crate) fn moved(self, east: f64, north: f64) -> Self {
        let way = east.hypot(north).to_radians();
        if way == 0.0 {
            return self;
        }
        let heading = east.atan2(north);
        let ((sl, cl), (sp, cp)) = (
            self.lng.to_radians().sin_cos(),
            self.lat.to_radians().sin_cos(),
        );
        let (a, (sin, cos)) = (self.vector(), heading.sin_cos());
        let ahead = [
            -sl * sin - sp * cl * cos,
            cl * sin - sp * sl * cos,
            cp * cos,
        ];
        let arc = Arc3 { a, ahead };
        let (lng, lat, to) = arc.at(way);
        Self {
            lng,
            lat,
            bearing: turn(heading.to_degrees(), self.bearing) + to,
            ..self
        }
    }
}

/// A great circle from `a` in the direction `ahead`, unit vectors.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Arc3 {
    a: [f64; 3],
    ahead: [f64; 3],
}

impl Arc3 {
    /// The shortest way between two places and its length, radians.
    pub(crate) fn between(p: &Place, q: &Place) -> (Self, f64) {
        let (a, b) = (p.vector(), q.vector());
        let cross = |a: [f64; 3], b: [f64; 3]| {
            [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ]
        };
        let long = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
        let mut n = cross(a, b);
        let sin = long(n);
        let way = sin.atan2((0..3).map(|i| a[i] * b[i]).sum());
        if sin < 1e-12 {
            // The same place or the opposite one: any way will do, over a pole.
            let lng = p.lng.to_radians();
            n = [lng.sin(), -lng.cos(), 0.0];
        }
        let k = long(n);
        let ahead = cross(n.map(|v| v / k), a);
        (Self { a, ahead }, way)
    }

    /// Longitude, latitude and heading in degrees after `way` radians.
    pub(crate) fn at(&self, way: f64) -> (f64, f64, f64) {
        let (sin, cos) = way.sin_cos();
        let p = [0, 1, 2].map(|i| self.a[i] * cos + self.ahead[i] * sin);
        let d = [0, 1, 2].map(|i| self.ahead[i] * cos - self.a[i] * sin);
        let (lng, flat) = (p[1].atan2(p[0]), p[0].hypot(p[1]));
        let (s, c) = lng.sin_cos();
        let east = d[1] * c - d[0] * s;
        let north = d[2] * flat - p[2] * (d[0] * c + d[1] * s);
        (
            lng.to_degrees(),
            p[2].atan2(flat).to_degrees(),
            east.atan2(north).to_degrees(),
        )
    }
}

/// CSS pixels covered by panels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Padding {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    /// CSS pixels.
    pub width: f64,
    pub height: f64,
    /// Device pixels per CSS pixel.
    pub ratio: f64,
    pub padding: Padding,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Projection {
    Mercator,
    Globe,
}

pub fn smoothstep(a: f64, b: f64, v: f64) -> f64 {
    let t = ((v - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Shortest signed way from `a` to `b` in degrees.
pub fn turn(a: f64, b: f64) -> f64 {
    (b - a + 180.0).rem_euclid(360.0) - 180.0
}

impl Camera {
    /// Brings every value into its valid range. Non-finite input is replaced.
    pub fn sanitized(mut self, vp: &Viewport, space: impl Into<Space>) -> Self {
        let space = space.into();
        let d = Self::default();
        let fix = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.center.y = fix(self.center.y, 0.5).clamp(0.5 - LAST_Y, 0.5 + LAST_Y);
        // The smallest globe is as small over a pole as over the equator.
        let least = MIN_ZOOM + space.sag(self.center.y);
        self.zoom = fix(self.zoom, d.zoom).clamp(least, MAX_ZOOM);
        self.bearing = turn(0.0, fix(self.bearing, 0.0));
        self.pitch = fix(self.pitch, 0.0).clamp(0.0, space.max_pitch(self.zoom));
        self.center.x = fix(self.center.x, 0.5).rem_euclid(1.0);
        if space.frame.is_some() {
            if space.share(&self) < 1.0 {
                self.center.y = self.center.y.clamp(0.01, 0.99);
            }
            if space.share(&self) <= 0.0 {
                return self.filling(vp);
            }
            if space.projection == Projection::Mercator {
                // Where the plane begins it has to fill the screen.
                let edge = World::from_sphere(0.0, CURL_LAT.0).y;
                let least = (vp.height / 2.0 / edge / TILE_SIZE).log2();
                self.zoom = self.zoom.max(least.min(CURL_ZOOM.0));
            }
            return self;
        }
        if space.projection == Projection::Globe && self.zoom < GLOBE_ZOOM.1 {
            // A true sphere has no edge; what is still half a plane has one.
            if self.zoom > GLOBE_ZOOM.0 {
                self.center.y = self.center.y.clamp(0.5 - EDGE, 0.5 + EDGE);
            }
            return self;
        }
        self.center.y = self.center.y.clamp(0.0, 1.0);
        self.zoom = self.zoom.max(MIN_ZOOM);
        self.filling(vp)
    }

    /// The plane ends at the poles. Changes the camera as little as needed so
    /// that nothing beyond them is on the screen: first the zoom, then the
    /// latitude, then the tilt.
    fn filling(mut self, vp: &Viewport) -> Self {
        let pitch = std::mem::take(&mut self.pitch);
        // North and south edge of the visible ground, pixels from the centre.
        let edges = |c: Self| {
            crate::cover::ground(&View::new(c, *vp, Projection::Mercator))
                .iter()
                .fold((f64::MAX, f64::MIN), |a, p| (a.0.min(p[1]), a.1.max(p[1])))
        };
        let (north, south) = edges(self);
        self.zoom = self
            .zoom
            .max(((south - north) / TILE_SIZE).log2())
            .min(MAX_ZOOM);
        let size = TILE_SIZE * self.zoom.exp2();
        let (lo, hi) = (-north / size, 1.0 - south / size);
        self.center.y = self.center.y.min(hi).max(lo);
        let fits = |pitch: f64| {
            let (north, south) = edges(Self { pitch, ..self });
            self.center.y * size + north >= -0.5 && self.center.y * size + south <= size + 0.5
        };
        if pitch == 0.0 || fits(pitch) {
            self.pitch = pitch;
            return self;
        }
        let (mut lo, mut hi) = (0.0, pitch);
        for _ in 0..16 {
            let m = (lo + hi) / 2.0;
            if fits(m) { lo = m } else { hi = m }
        }
        self.pitch = lo;
        self
    }
}

/// The raised surface under the camera. Without it the ground is a plane.
#[derive(Clone, Debug)]
pub struct Ground {
    /// Tiles that are drawn, the most detailed first.
    pub tiles: Arc<Vec<(TileId, Arc<Terrain>)>>,
    /// Height above the sea of the camera centre, metres.
    pub base: f64,
    /// 0 = flat, 1 = true heights, more = higher than they are.
    pub lift: f64,
}

/// A camera together with a screen, ready to project.
#[derive(Clone, Debug)]
pub struct View {
    pub camera: Camera,
    pub viewport: Viewport,
    /// World side in CSS pixels.
    pub world_size: f64,
    /// Zoom of the tiles that fit this size.
    pub tile_zoom: f64,
    pub space: Space,
    /// Only what the tiles of the other frame cannot show is of interest, see
    /// [`crate::cover::near_axis`].
    pub(crate) caps: bool,
    /// Eye distance to the centre in pixels.
    pub distance: f64,
    /// Screen position of the camera centre.
    pub origin: [f64; 2],
    /// 0 = plane, 1 = sphere.
    pub globe: f64,
    pub radius: f64,
    sin_p: f64,
    cos_p: f64,
    sin_b: f64,
    cos_b: f64,
    pub sin_lat: f64,
    pub cos_lat: f64,
    ground: Option<Ground>,
    /// Pixels per metre of ground height.
    pub rise: f64,
}

impl View {
    pub fn new(camera: Camera, viewport: Viewport, space: impl Into<Space>) -> Self {
        let space = space.into();
        let t = PI * (1.0 - 2.0 * camera.center.y);
        let (sin_lat, cos_lat) = (t.tanh(), 1.0 / t.cosh());
        let globe = space.share(&camera);
        // The zoom of a sphere is that of its equator in any frame.
        let tile_zoom = match space.frame {
            // Beyond the ends of the tiles the plane shrinks to nothing, the globe does not change.
            None if globe > 0.0 && cos_lat < LAST_COS => camera.zoom + (cos_lat / LAST_COS).log2(),
            None => camera.zoom,
            Some(_) => camera.zoom + globe * cos_lat.log2(),
        };
        let world_size = TILE_SIZE * tile_zoom.exp2();
        let (sin_p, cos_p) = camera.pitch.to_radians().sin_cos();
        let (sin_b, cos_b) = camera.bearing.to_radians().sin_cos();
        let p = viewport.padding;
        Self {
            camera,
            viewport,
            world_size,
            tile_zoom,
            space,
            caps: false,
            distance: viewport.height / 2.0 / (FOV / 2.0).tan(),
            origin: [
                (viewport.width + p.left - p.right) / 2.0,
                (viewport.height + p.top - p.bottom) / 2.0,
            ],
            globe,
            // The scale at the centre equals the scale of the plane.
            radius: world_size / TAU / cos_lat,
            sin_p,
            cos_p,
            sin_b,
            cos_b,
            sin_lat,
            cos_lat,
            ground: None,
            rise: 0.0,
        }
    }

    /// The same view of a raised surface.
    pub fn on(mut self, ground: Ground) -> Self {
        self.rise = ground.lift / self.meters_per_pixel();
        self.ground = Some(ground);
        self
    }

    /// The same with so much more around the screen, in parts of it.
    #[cfg(feature = "render")]
    pub(crate) fn wider(&self, room: f64) -> Self {
        let mut out = self.clone();
        let (w, h) = (self.viewport.width, self.viewport.height);
        out.viewport.width *= 1.0 + 2.0 * room;
        out.viewport.height *= 1.0 + 2.0 * room;
        out.origin = [self.origin[0] + w * room, self.origin[1] + h * room];
        out
    }

    /// Not the Earth: a sphere in one of its frames.
    pub fn exact(&self) -> bool {
        self.space.frame.is_some()
    }

    pub fn ground(&self) -> Option<&Ground> {
        self.ground.as_ref()
    }

    /// Height of the surface over the plane of the centre, pixels.
    pub fn height(&self, p: [f64; 2]) -> f64 {
        let Some(g) = &self.ground else { return 0.0 };
        let w = self.world(p);
        let x = w.x.rem_euclid(1.0);
        for (id, t) in g.tiles.iter() {
            let n = f64::from(1u32 << id.z);
            let (u, v) = (x * n - f64::from(id.x), w.y * n - f64::from(id.y));
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                return (t.at(u, v) - g.base) * self.rise;
            }
        }
        0.0
    }

    /// Lowest and highest place of the surface, pixels from the plane of the
    /// centre, never up to the eye itself.
    pub fn relief(&self) -> [f64; 2] {
        if self.ground.is_none() {
            return [0.0; 2];
        }
        self.peaks()
            .map(|h| h.min(self.distance * self.cos_p * 0.9))
    }

    /// The same with mountains higher than the eye.
    pub(crate) fn peaks(&self) -> [f64; 2] {
        let Some(g) = &self.ground else {
            return [0.0; 2];
        };
        let r = g.tiles.iter().fold([g.base; 2], |a, (_, t)| {
            [
                a[0].min(f64::from(t.range[0])),
                a[1].max(f64::from(t.range[1])),
            ]
        });
        r.map(|h| (h - g.base) * self.rise)
    }

    /// Where the ray through a screen point first meets the raised surface:
    /// local position and view depth.
    pub fn cast(&self, s: [f64; 2]) -> Option<([f64; 2], f64)> {
        let (d, e) = (self.ray(s), self.eye());
        let [lo, hi] = if self.globe > 0.0 {
            self.peaks()
        } else {
            self.relief()
        };
        let far = self.distance * FAR * 1.1;
        let along = |t: f64| [0, 1, 2].map(|i| e[i] + d[i] * t);
        let at = |t: f64| self.foot(along(t)).0;
        let over = |t: f64| {
            let (p, up) = self.foot(along(t));
            up - self.height(p)
        };
        // Between the highest and the lowest ground.
        let mut t0: f64 = 0.0;
        let mut t1 = far;
        if self.globe > 0.0 {
            if self.foot(e).1 > hi {
                t0 = self.meet(d, hi)?;
            }
            // A ray that misses the lowest ground leaves the highest again.
            let end = self.meet(d, lo - 1.0).or_else(|| self.leave(d, hi));
            t1 = end.unwrap_or(far);
        } else if d[2] < -1e-9 {
            t0 = t0.max((hi - e[2]) / d[2]);
            t1 = t1.min((lo - 1.0 - e[2]) / d[2]);
        } else if e[2] > hi {
            return None;
        }
        if t0 >= t1 {
            return None;
        }
        // Steps grow with the distance: what matters is pixels on the screen.
        let mut a = t0;
        loop {
            let b = (a + (self.distance * 0.004).max(a * 0.008)).min(t1);
            if over(b) <= 0.0 {
                let (mut a, mut b) = (a, b);
                for _ in 0..24 {
                    let m = (a + b) / 2.0;
                    if over(m) <= 0.0 { b = m } else { a = m }
                }
                return Some((at(b), b));
            }
            if b >= t1 {
                return None;
            }
            a = b;
        }
    }

    /// True when the surface hides a place of itself from the eye.
    pub fn hidden(&self, p: [f64; 2]) -> bool {
        if self.ground.is_none() {
            return false;
        }
        let e = self.eye();
        // A little above the ground, where the label is.
        let z = self.height(p) + 3.0;
        if self.globe > 0.0 {
            return self.hidden_on_globe(self.bend(p, z).0, e);
        }
        let d = [e[0] - p[0], e[1] - p[1], e[2] - z];
        let hi = self.relief()[1];
        let whole = d[0].hypot(d[1]).max(1.0);
        let mut way = 6.0f64;
        while way < whole {
            let t = way / whole;
            let h = z + d[2] * t;
            if h > hi {
                return false;
            }
            if self.height([p[0] + d[0] * t, p[1] + d[1] * t]) > h + 2.0 {
                return true;
            }
            way *= 1.12;
        }
        false
    }

    /// The same where the ground is bent, from a place in local space.
    fn hidden_on_globe(&self, from: [f64; 3], e: [f64; 3]) -> bool {
        let d = [0, 1, 2].map(|i| e[i] - from[i]);
        let hi = self.peaks()[1];
        let whole = d.iter().map(|v| v * v).sum::<f64>().sqrt().max(1.0);
        let mut way = 6.0f64;
        while way < whole {
            let (p, up) = self.foot([0, 1, 2].map(|i| from[i] + d[i] * way / whole));
            if up > hi {
                return false;
            }
            if self.height(p) > up + 2.0 {
                return true;
            }
            way *= 1.12;
        }
        false
    }

    /// The place of the ground under a point of local space, and how high the
    /// point is above the surface of the globe or the plane.
    pub(crate) fn foot(&self, q: [f64; 3]) -> ([f64; 2], f64) {
        if self.globe == 0.0 {
            return ([q[0], q[1]], q[2]);
        }
        let o = [q[0], q[1], q[2] + self.radius];
        let long = o.iter().map(|v| v * v).sum::<f64>().sqrt();
        (self.on_sphere(o.map(|v| v / long)), long - self.radius)
    }

    /// Local plane position of a direction from the centre of the globe.
    fn on_sphere(&self, n: [f64; 3]) -> [f64; 2] {
        let sin = self.cos_lat * -n[1] + self.sin_lat * n[2];
        let lon = n[0].atan2(self.cos_lat * n[2] - self.sin_lat * -n[1]);
        let my = 0.5 - sin.clamp(-1.0 + 1e-12, 1.0 - 1e-12).atanh() / TAU;
        [
            lon / TAU * self.world_size,
            (my - self.camera.center.y) * self.world_size,
        ]
    }

    /// Where a ray from the eye comes into the sphere `h` above the globe and
    /// where it leaves it.
    fn cross(&self, d: [f64; 3], h: f64) -> Option<[f64; 2]> {
        let e = self.eye();
        let r = self.radius;
        let o = [e[0], e[1], e[2] + r];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (a, b, c) = (dot(d, d), dot(o, d), dot(o, o) - (r + h) * (r + h));
        let disc = b * b - a * c;
        (disc >= 0.0).then(|| [(-b - disc.sqrt()) / a, (-b + disc.sqrt()) / a])
    }

    fn meet(&self, d: [f64; 3], h: f64) -> Option<f64> {
        self.cross(d, h).map(|t| t[0]).filter(|t| *t > 0.0)
    }

    fn leave(&self, d: [f64; 3], h: f64) -> Option<f64> {
        self.cross(d, h).map(|t| t[1]).filter(|t| *t > 0.0)
    }

    /// Where the ray through a screen point comes nearest to the ground, seen
    /// from above: the horizon for rays that miss the globe.
    pub(crate) fn above(&self, s: [f64; 2], h: f64) -> [f64; 2] {
        let (d, e) = (self.ray(s), self.eye());
        let r = self.radius;
        let o = [e[0], e[1], e[2] + r];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let t = self
            .meet(d, h)
            .unwrap_or_else(|| (-dot(o, d) / dot(d, d)).max(0.0));
        let q = [0, 1, 2].map(|i| o[i] + d[i] * t);
        let k = (r + h) / dot(q, q).sqrt();
        [q[0] * k, q[1] * k]
    }

    /// Direction from the centre of the globe to the centre of the map, axes of
    /// the frame.
    #[cfg(feature = "render")]
    pub(crate) fn upright(&self) -> [f64; 3] {
        unit_of(self.camera.center)
    }

    /// The same for the east and the south of the centre and for what is over it.
    #[cfg(feature = "render")]
    pub(crate) fn axes(&self) -> [[f64; 3]; 3] {
        let (s, c) = self.camera.center.to_lnglat().0.to_radians().sin_cos();
        [
            [-s, c, 0.0],
            [self.sin_lat * c, self.sin_lat * s, -self.cos_lat],
            self.upright(),
        ]
    }

    /// Direction from the centre of the globe to the ground under a point of the
    /// screen, axes of the frame; to the horizon beside the globe. `None`: beside
    /// a plane.
    #[cfg(feature = "render")]
    pub(crate) fn under(&self, s: [f64; 2]) -> Option<[f64; 3]> {
        if self.globe < 0.5 {
            let w = self.world(self.unproject_plane(s, 0.0)?);
            return (0.0..=1.0).contains(&w.y).then(|| unit_of(w));
        }
        let (d, e) = (self.ray(s), self.eye());
        let o = [e[0], e[1], e[2] + self.radius];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let t = self
            .meet(d, 0.0)
            .unwrap_or_else(|| (-dot(o, d) / dot(d, d)).max(0.0));
        let q = [0, 1, 2].map(|i| o[i] + d[i] * t);
        let long = dot(q, q).sqrt();
        let axes = self.axes();
        Some([0, 1, 2].map(|i| (0..3).map(|k| axes[k][i] * q[k]).sum::<f64>() / long))
    }

    /// Offset from the centre in local ground pixels, the shorter way around.
    pub fn local(&self, w: World) -> [f64; 2] {
        let mut dx = w.x - self.camera.center.x;
        dx -= dx.round();
        [
            dx * self.world_size,
            (w.y - self.camera.center.y) * self.world_size,
        ]
    }

    pub fn world(&self, p: [f64; 2]) -> World {
        World {
            x: self.camera.center.x + p[0] / self.world_size,
            y: self.camera.center.y + p[1] / self.world_size,
        }
    }

    /// Local plane position plus height to the bent surface, and the cosine
    /// between the surface normal and the direction to the eye (> 0: visible).
    pub(crate) fn bend(&self, p: [f64; 2], h: f64) -> ([f64; 3], f64) {
        if self.globe == 0.0 {
            return ([p[0], p[1], h], 1.0);
        }
        let lon = p[0] / self.world_size * TAU;
        let t = PI * (1.0 - 2.0 * (self.camera.center.y + p[1] / self.world_size));
        let (sin, cos) = (t.tanh(), 1.0 / t.cosh());
        let n = [
            cos * lon.sin(),
            -(self.cos_lat * sin - self.sin_lat * cos * lon.cos()),
            self.sin_lat * sin + self.cos_lat * cos * lon.cos(),
        ];
        let r = self.radius;
        let s = [n[0] * (r + h), n[1] * (r + h), n[2] * (r + h) - r];
        let g = self.globe;
        let q = [p[0], p[1], h];
        let out = [0, 1, 2].map(|i| q[i] + (s[i] - q[i]) * g);
        let normal = [n[0] * g, n[1] * g, n[2] * g + 1.0 - g];
        let e = self.eye();
        let facing = (0..3).map(|i| normal[i] * (e[i] - out[i])).sum::<f64>();
        (out, facing)
    }

    /// Places of a net of [`NET`] points along each side of a tile as
    /// [`View::bend`] puts them on the globe, and the cosine of the latitude of
    /// every row.
    pub(crate) fn bend_net(&self, o: [f64; 2], side: f64) -> ([[f64; 3]; NET * NET], [f64; NET]) {
        let on = |k: usize, i: usize| o[k] + side * i as f64 / (NET - 1) as f64;
        let lon: [_; NET] = std::array::from_fn(|i| (on(0, i) / self.world_size * TAU).sin_cos());
        let lat: [_; NET] = std::array::from_fn(|j| {
            let t = PI * (1.0 - 2.0 * (self.camera.center.y + on(1, j) / self.world_size));
            (t.tanh(), 1.0 / t.cosh())
        });
        let r = self.radius;
        let net = std::array::from_fn(|k| {
            let (i, j) = (k % NET, k / NET);
            let ((sin_lon, cos_lon), (sin, cos)) = (lon[i], lat[j]);
            let s = [
                r * cos * sin_lon,
                -r * (self.cos_lat * sin - self.sin_lat * cos * cos_lon),
                r * (self.sin_lat * sin + self.cos_lat * cos * cos_lon) - r,
            ];
            let q = [on(0, i), on(1, j), 0.0];
            [0, 1, 2].map(|i| q[i] + (s[i] - q[i]) * self.globe)
        });
        (net, lat.map(|l| l.1))
    }

    /// Eye position in local space.
    pub fn eye(&self) -> [f64; 3] {
        let back = -self.distance * self.sin_p;
        [
            back * self.sin_b,
            -back * self.cos_b,
            self.distance * self.cos_p,
        ]
    }

    /// To the right, up and away along the axes of the eye.
    pub(crate) fn turned(&self, p: [f64; 3]) -> [f64; 3] {
        let x = p[0] * self.cos_b + p[1] * self.sin_b;
        let f = p[0] * self.sin_b - p[1] * self.cos_b;
        let y = f * self.cos_p + p[2] * self.sin_p;
        [x, y, self.distance + f * self.sin_p - p[2] * self.cos_p]
    }

    pub(crate) fn to_screen(&self, p: [f64; 3]) -> [f64; 3] {
        let [x, y, w] = self.turned(p);
        let k = self.distance / w.max(1e-6);
        [self.origin[0] + x * k, self.origin[1] - y * k, w]
    }

    /// Screen position in CSS pixels and w (distance along the view axis), or
    /// `None` when the point is behind the eye or beyond the horizon.
    pub fn project_local(&self, p: [f64; 2]) -> Option<[f64; 3]> {
        self.project_raised(p, 0.0)
    }

    /// `height` is counted from the ground there.
    pub fn project_raised(&self, p: [f64; 2], height: f64) -> Option<[f64; 3]> {
        let (q, facing) = self.bend(p, self.height(p) + height);
        let s = self.to_screen(q);
        (facing > 0.0 && s[2] > self.distance * 0.01).then_some(s)
    }

    pub fn project(&self, w: World) -> Option<[f64; 2]> {
        self.project_local(self.local(w)).map(|s| [s[0], s[1]])
    }

    /// Like [`View::project`], but always gives a position: for points out of
    /// sight it is somewhere outside the visible map.
    pub fn project_any(&self, w: World) -> [f64; 2] {
        let p = self.local(w);
        let (q, facing) = self.bend(p, self.height(p));
        let s = self.to_screen(q);
        if facing > 0.0 && s[2] > self.distance * 0.01 {
            [s[0], s[1]]
        } else {
            [-1e6, -1e6]
        }
    }

    /// Ray through a screen point: positions are eye + t·dir in local space.
    fn ray(&self, s: [f64; 2]) -> [f64; 3] {
        let u = (s[0] - self.origin[0]) / self.distance;
        let v = -(s[1] - self.origin[1]) / self.distance;
        let f = v * self.cos_p + self.sin_p;
        [
            u * self.cos_b + f * self.sin_b,
            u * self.sin_b - f * self.cos_b,
            v * self.sin_p - self.cos_p,
        ]
    }

    /// Local plane position at a height under a screen point.
    pub fn unproject_plane(&self, s: [f64; 2], height: f64) -> Option<[f64; 2]> {
        let (d, e) = (self.ray(s), self.eye());
        if d[2] > -1e-3 {
            return None;
        }
        let t = (height - e[2]) / d[2];
        Some([e[0] + d[0] * t, e[1] + d[1] * t])
    }

    fn unproject_sphere(&self, s: [f64; 2]) -> Option<[f64; 2]> {
        let (d, e) = (self.ray(s), self.eye());
        let r = self.radius;
        let o = [e[0], e[1], e[2] + r];
        let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let (a, b, c) = (dot(d, d), dot(o, d), dot(o, o) - r * r);
        let disc = b * b - a * c;
        if disc < 0.0 {
            return None;
        }
        let t = (-b - disc.sqrt()) / a;
        Some(self.on_sphere([0, 1, 2].map(|i| (o[i] + d[i] * t) / r)))
    }

    /// Local position on the ground, `None` above the horizon.
    pub fn unproject_local(&self, s: [f64; 2]) -> Option<[f64; 2]> {
        if self.ground.is_some() {
            return self.cast(s).map(|c| c.0);
        }
        if self.globe == 0.0 {
            return self.unproject_plane(s, 0.0);
        }
        if self.globe == 1.0 {
            return self.unproject_sphere(s);
        }
        // Between the two surfaces there is no closed form: Newton's method.
        let mut p = self
            .unproject_plane(s, 0.0)
            .or_else(|| self.unproject_sphere(s))?;
        for _ in 0..12 {
            let at = |p| self.to_screen(self.bend(p, 0.0).0);
            let (f, h) = (at(p), 0.5);
            let (fx, fy) = (at([p[0] + h, p[1]]), at([p[0], p[1] + h]));
            let e = [s[0] - f[0], s[1] - f[1]];
            if e[0].hypot(e[1]) < 1e-6 {
                break;
            }
            let (a, b) = ((fx[0] - f[0]) / h, (fy[0] - f[0]) / h);
            let (c, d) = ((fx[1] - f[1]) / h, (fy[1] - f[1]) / h);
            let det = a * d - b * c;
            if det.abs() < 1e-9 {
                return None;
            }
            p[0] += (e[0] * d - e[1] * b) / det;
            p[1] += (e[1] * a - e[0] * c) / det;
        }
        let q = self.project_local(p)?;
        ((q[0] - s[0]).hypot(q[1] - s[1]) < 0.5).then_some(p)
    }

    pub fn unproject(&self, s: [f64; 2]) -> Option<World> {
        self.unproject_local(s).map(|p| self.world(p))
    }

    /// The nearest ground to a screen point, also above the horizon.
    pub fn unproject_any(&self, s: [f64; 2]) -> World {
        if let Some(w) = self.unproject(s) {
            return w;
        }
        // Walk towards the centre until the ray meets the ground.
        let (mut lo, mut hi) = (0.0, 1.0);
        for _ in 0..30 {
            let m = (lo + hi) / 2.0;
            let q = [0, 1].map(|i| self.origin[i] + (s[i] - self.origin[i]) * m);
            if self.unproject_local(q).is_some() {
                lo = m;
            } else {
                hi = m;
            }
        }
        let q = [0, 1].map(|i| self.origin[i] + (s[i] - self.origin[i]) * lo * 0.999);
        self.unproject(q).unwrap_or(self.camera.center)
    }

    /// Column-major matrix from local space to clip space with depth 0..1.
    pub fn matrix(&self) -> [[f32; 4]; 4] {
        let d = self.distance;
        let (hw, hh) = (self.viewport.width / 2.0, self.viewport.height / 2.0);
        let (ox, oy) = (self.origin[0] / hw - 1.0, 1.0 - self.origin[1] / hh);
        let (near, far) = (d * 0.02, d * (FAR + 3.0) + self.radius * 2.0 * self.globe);
        let (sb, cb, sp, cp) = (self.sin_b, self.cos_b, self.sin_p, self.cos_p);
        // Rows of (x, y, w) as linear functions of (px, py, pz, 1).
        let x = [cb, sb, 0.0, 0.0];
        let y = [sb * cp, -cb * cp, sp, 0.0];
        let w = [sb * sp, -cb * sp, -cp, d];
        let mut m = [[0f32; 4]; 4];
        for (i, col) in m.iter_mut().enumerate() {
            let k = far / (far - near);
            *col = [
                (d / hw * x[i] + ox * w[i]) as f32,
                (d / hh * y[i] + oy * w[i]) as f32,
                (k * w[i] - if i == 3 { k * near } else { 0.0 }) as f32,
                w[i] as f32,
            ];
        }
        m
    }

    /// The camera moved so that `anchor` appears at a screen position.
    pub fn center_for_anchor(&self, anchor: World, s: [f64; 2], space: impl Into<Space>) -> Camera {
        let space = space.into();
        let mut camera = self.camera;
        // Exact on the plane; a few rounds are needed on the globe.
        for _ in 0..if self.globe == 0.0 { 1 } else { 8 } {
            let view = Self::new(camera, self.viewport, space);
            let Some(at) = view.unproject(s) else { break };
            let mut dx = anchor.x - at.x;
            dx -= dx.round();
            camera.center.x += dx;
            camera.center.y = (camera.center.y + anchor.y - at.y).clamp(0.02, 0.98);
        }
        camera.sanitized(&self.viewport, space)
    }

    /// Direction from the centre of the globe to what a pointer holds, local
    /// axes, and how far from the middle of the disc that is: 1 on its rim.
    #[cfg(feature = "render")]
    fn grip(&self, s: [f64; 2]) -> ([f64; 3], f64) {
        let (d, e) = (self.ray(s), self.eye());
        let long = |v: [f64; 3]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
        let k = long(d);
        let d = d.map(|v| v / k);
        let o = [e[0], e[1], e[2] + self.radius];
        let along: f64 = (0..3).map(|i| o[i] * d[i]).sum();
        let q = [0, 1, 2].map(|i| o[i] - d[i] * along);
        let near = long(q);
        let off = near / self.radius;
        if off < 1e-12 {
            return (d.map(|v| -v), 0.0);
        }
        let turned = if off <= GRIP {
            off.asin()
        } else {
            GRIP.asin() + (off - GRIP) / (1.0 - GRIP * GRIP).sqrt()
        };
        let (sin, cos) = turned.min(PI).sin_cos();
        ([0, 1, 2].map(|i| q[i] / near * sin - d[i] * cos), off)
    }

    /// What a pointer holds, axes of the frame, and [`View::grip`].
    #[cfg(feature = "render")]
    pub(crate) fn held(&self, s: [f64; 2]) -> ([f64; 3], f64) {
        let (q, off) = self.grip(s);
        let axes = self.axes();
        (
            [0, 1, 2].map(|i| (0..3).map(|k| axes[k][i] * q[k]).sum()),
            off,
        )
    }

    /// The globe rolled under the camera so that the ground at `ground`, see
    /// [`View::held`], comes to a point of the screen, or `part` of that way. It
    /// goes over a pole like over any other place; the size of the globe stays.
    #[cfg(feature = "render")]
    pub(crate) fn rolled(&self, ground: [f64; 3], s: [f64; 2], part: f64) -> Camera {
        self.looking(self.gripped(ground, s, part))
    }

    /// The globe turned by a pointer that goes from one point to another. Seen
    /// as a whole it turns by the same angle for every pixel, wherever the
    /// pointer is and whatever the latitude; from near the ground stays under
    /// the pointer.
    #[cfg(feature = "render")]
    pub(crate) fn hauled(&self, from: [f64; 2], to: [f64; 2]) -> Camera {
        let half = self.viewport.width.hypot(self.viewport.height) / 2.0;
        let held = smoothstep(HELD.0, HELD.1, self.radius / half);
        let even = self.swept([to[0] - from[0], to[1] - from[1]]);
        self.looking(if held <= 0.0 {
            even
        } else {
            let exact = self.gripped(self.held(from).0, to, 1.0);
            if held >= 1.0 {
                exact
            } else {
                between(even, exact, held)
            }
        })
    }

    /// The pole of the body, axes of the frame.
    #[cfg(feature = "render")]
    fn pole(&self) -> [f64; 3] {
        match self.space.frame {
            None | Some(Frame::Main) => [0.0, 0.0, 1.0],
            Some(f) => {
                let (lng, lat) = f.forward(0.0, 90.0);
                unit(lng, lat)
            }
        }
    }

    /// Right and up on the screen and towards the camera, axes of the frame.
    #[cfg(feature = "render")]
    fn stance(&self) -> [[f64; 3]; 3] {
        let (s, c) = self.camera.bearing.to_radians().sin_cos();
        let [east, south, out] = self.axes();
        let right = [0, 1, 2].map(|i| east[i] * c + south[i] * s);
        let ahead = [0, 1, 2].map(|i| east[i] * s - south[i] * c);
        [right, ahead, out]
    }

    /// Turned by so many pixels of the middle of the globe.
    #[cfg(feature = "render")]
    fn swept(&self, by: [f64; 2]) -> [[f64; 3]; 3] {
        let [right, ahead, out] = self.stance();
        // A tilted map shows the way ahead shorter.
        let up = by[1] / self.camera.pitch.to_radians().cos().max(0.3);
        let long = by[0].hypot(up);
        if long < 1e-12 {
            return [right, ahead, out];
        }
        // The camera goes against the ground, around this.
        let go = [0, 1, 2].map(|i| (ahead[i] * up - right[i] * by[0]) / long);
        let mut n = cross(out, go);
        // Far from the poles what goes to the side goes around the axis of the
        // body, and north stays where it is. The angle is the same.
        let pole = self.pole();
        let sin = dot(pole, out);
        let north = [0, 1, 2].map(|i| pole[i] - out[i] * sin);
        let cos = dot(north, north).sqrt();
        if cos > 1e-9 {
            let north = north.map(|v| v / cos);
            let lat = sin.atan2(cos);
            let lean = lat * (1.0 - smoothstep(NORTH_UP.0, NORTH_UP.1, lat.to_degrees().abs()));
            let side = dot(n, north);
            let (s, c) = lean.sin_cos();
            n = [0, 1, 2].map(|i| n[i] + side * (north[i] * (c - 1.0) + out[i] * s));
        }
        [right, ahead, out].map(|v| spun(v, n, long / self.radius))
    }

    /// See [`View::rolled`].
    #[cfg(feature = "render")]
    fn gripped(&self, ground: [f64; 3], s: [f64; 2], part: f64) -> [[f64; 3]; 3] {
        let [_, mut ahead, mut out] = self.stance();
        let pole = self.pole();
        // Latitude and bearing of what the camera sees, whatever the frame.
        let north = |out: [f64; 3]| [0, 1, 2].map(|i| pole[i] - out[i] * dot(pole, out));
        let heading = |out: [f64; 3], ahead: [f64; 3]| {
            let n = north(out);
            dot(ahead, cross(n, out)).atan2(dot(ahead, n)).to_degrees()
        };
        let before = heading(out, ahead);
        let mut hold = self.held(s).0;
        let n = cross(hold, ground);
        let sin = dot(n, n).sqrt();
        if sin > 1e-15 {
            let by = sin.atan2(dot(hold, ground)) * part;
            let n = n.map(|v| v / sin);
            [out, ahead, hold] = [out, ahead, hold].map(|v| spun(v, n, by));
        }
        let lat = dot(pole, out).clamp(-1.0, 1.0).asin().to_degrees();
        let keep = 1.0 - smoothstep(NORTH_UP.0, NORTH_UP.1, lat.abs());
        if keep > 0.0 {
            let mut bearing = heading(out, ahead);
            let wish = bearing + turn(bearing, before) * keep;
            // The globe may still turn around the place that is held. Where that
            // does not change the bearing, it is left alone.
            for _ in 0..12 {
                let left = turn(bearing, wish).to_radians();
                if left.abs() < 1e-9 {
                    break;
                }
                let n = north(out);
                let up = dot(hold, out);
                let side = dot(hold, n) * dot(pole, out) / dot(n, n).max(1e-9);
                let k = side - up;
                let by = (left * k / (k * k + 0.02)).clamp(-0.3, 0.3);
                [out, ahead] = [out, ahead].map(|v| crate::worlds::unit(spun(v, hold, by)));
                bearing = heading(out, ahead);
            }
        }
        [cross(ahead, out), ahead, out]
    }

    /// The camera that stands so, see [`View::stance`], as far away as this one.
    #[cfg(feature = "render")]
    fn looking(&self, [_, ahead, out]: [[f64; 3]; 3]) -> Camera {
        let flat = out[0].hypot(out[1]);
        let lng = out[1].atan2(out[0]);
        let (s, c) = lng.sin_cos();
        let east = ahead[1] * c - ahead[0] * s;
        let north = ahead[2] * flat - out[2] * (ahead[0] * c + ahead[1] * s);
        let mut bearing = turn(0.0, east.atan2(north).to_degrees());
        // Rounding must not add up to a turn.
        if turn(bearing, self.camera.bearing).abs() < 1e-6 {
            bearing = self.camera.bearing;
        }
        let center = World::from_sphere(lng.to_degrees(), out[2].atan2(flat).to_degrees());
        let sag = |y| self.space.sag(y);
        self.space.held(Camera {
            center,
            zoom: self.camera.zoom + sag(center.y) - sag(self.camera.center.y),
            bearing,
            pitch: self.camera.pitch,
        })
    }

    /// Meters per CSS pixel at the centre.
    pub fn meters_per_pixel(&self) -> f64 {
        self.space.circumference * self.cos_lat / self.world_size
    }

    /// Haze strength at a view depth: 0 near, 1 at [`FAR`].
    pub fn haze(&self, w: f64) -> f64 {
        smoothstep(FAR * 0.55, FAR * 0.98, w / self.distance) * (1.0 - self.globe)
    }

    /// Camera that shows a world rectangle inside the padding.
    pub fn fit(&self, min: World, max: World, extra: Padding, max_zoom: f64) -> Camera {
        let p = self.viewport.padding;
        let w = (self.viewport.width - p.left - p.right - extra.left - extra.right).max(32.0);
        let h = (self.viewport.height - p.top - p.bottom - extra.top - extra.bottom).max(32.0);
        let (bx, by) = ((max.x - min.x).abs(), (max.y - min.y).abs());
        // Size of the rectangle when rotated.
        let (s, c) = (self.sin_b.abs(), self.cos_b.abs());
        let (rw, rh) = (bx * c + by * s, bx * s + by * c);
        let scale = (w / rw.max(1e-12)).min(h / rh.max(1e-12));
        // From the zoom of the tiles to that of the camera.
        let level = if self.exact() {
            self.camera.zoom - self.tile_zoom
        } else {
            0.0
        };
        let zoom = ((scale / TILE_SIZE).log2() + level).clamp(MIN_ZOOM, max_zoom.min(MAX_ZOOM));
        let ws = TILE_SIZE * (zoom - level).exp2();
        // The extra padding moves the rectangle on the screen.
        let (sx, sy) = (
            (extra.right - extra.left) / 2.0,
            (extra.bottom - extra.top) / 2.0,
        );
        let (dx, dy) = (
            sx * self.cos_b - sy * self.sin_b,
            sx * self.sin_b + sy * self.cos_b,
        );
        Camera {
            center: World {
                x: (min.x + max.x) / 2.0 + dx / ws,
                y: (min.y + max.y) / 2.0 + dy / ws,
            },
            zoom,
            bearing: self.camera.bearing,
            pitch: self.camera.pitch,
        }
    }
}

#[cfg(all(test, feature = "render"))]
mod rolling {
    use super::*;

    fn view(lng: f64, lat: f64, zoom: f64, space: Space) -> View {
        let place = Place {
            lng,
            lat,
            zoom,
            bearing: 0.0,
            pitch: 0.0,
        };
        let viewport = Viewport {
            width: 1000.0,
            height: 700.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        let c = place.camera(Frame::Main, space.frame.is_some());
        View::new(c.sanitized(&viewport, space), viewport, space)
    }

    fn hauled(v: &View, from: [f64; 2], to: [f64; 2]) -> Camera {
        v.hauled(from, to)
    }

    fn spaces() -> [Space; 2] {
        [
            Projection::Globe.into(),
            Space::sphere(Projection::Globe, 1_737_400.0, Frame::Main),
        ]
    }

    #[test]
    fn a_globe_rolls_over_both_poles_and_all_around() {
        for space in spaces() {
            for step in [12.0, -12.0] {
                let mut v = view(67.0, 48.0, 1.5, space);
                let radius = v.radius;
                let (mut highest, mut lowest) = (0f64, 0f64);
                let mut last = v.upright();
                for _ in 0..400 {
                    let from = [430.0, 350.0];
                    let to = [430.0, 350.0 + step];
                    let ground = v.held(from).0;
                    let c = v.rolled(ground, to, 1.0).sanitized(&v.viewport, space);
                    v = View::new(c, v.viewport, space);
                    let now = v.held(to).0;
                    assert!((0..3).all(|i| (now[i] - ground[i]).abs() < 1e-5));
                    assert!((v.radius / radius - 1.0).abs() < 1e-6);
                    let up = v.upright();
                    let moved: f64 = (0..3).map(|i| (up[i] - last[i]).powi(2)).sum();
                    assert!((0.005..0.3).contains(&moved.sqrt()), "{moved}");
                    last = up;
                    let lat = c.center.to_lnglat().1;
                    (highest, lowest) = (highest.max(lat), lowest.min(lat));
                }
                assert!(highest > 80.0 && lowest < -80.0, "{lowest} {highest}");
            }
        }
    }

    /// Degrees that the globe turns under 10 pixels of a drag, and by how much
    /// its size changes.
    fn turned(v: &View, from: [f64; 2], d: [f64; 2]) -> (f64, f64, View) {
        let c = hauled(v, from, [from[0] + d[0], from[1] + d[1]]);
        let n = View::new(c.sanitized(&v.viewport, v.space), v.viewport, v.space);
        let frame = |v: &View| {
            let (s, c) = v.camera.bearing.to_radians().sin_cos();
            let [e, south, out] = v.axes();
            let ahead = [0, 1, 2].map(|i| e[i] * s - south[i] * c);
            let right = [0, 1, 2].map(|i| e[i] * c + south[i] * s);
            [right, ahead, out]
        };
        let (a, b) = (frame(v), frame(&n));
        let far: f64 = (0..3)
            .flat_map(|i| (0..3).map(move |j| (i, j)))
            .map(|(i, j)| (a[i][j] - b[i][j]).powi(2))
            .sum();
        let angle = 2.0 * (far.sqrt() / 8f64.sqrt()).min(1.0).asin();
        (angle.to_degrees(), n.radius / v.radius - 1.0, n)
    }

    #[test]
    fn a_whole_globe_turns_evenly_wherever_the_pointer_is() {
        let wide = Viewport {
            width: 1920.0,
            height: 985.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        for space in spaces() {
            for zoom in [2.0, 3.5, 4.4] {
                for lat in [0.0, 45.0, 62.0, 70.0, 80.0, 89.0] {
                    let mut c = view(67.0, lat, 1.0, space).camera;
                    c.zoom = zoom + space.sag(c.center.y);
                    let v = View::new(c, wide, space);
                    let even = (10.0 / v.radius).to_degrees();
                    for off in [0.0, 0.5, 0.9, 1.1] {
                        let x = 960.0 + (off * v.radius).min(900.0);
                        for d in [[10.0, 0.0], [0.0, 10.0], [-6.0, 8.0]] {
                            let (angle, size, _) = turned(&v, [x, 492.5], d);
                            assert!((angle / even - 1.0).abs() < 0.03, "{zoom} {lat} {off}");
                            assert!(size.abs() < 1e-6);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn north_stays_up_far_from_the_poles() {
        for space in spaces() {
            let mut v = view(67.0, 20.0, 1.5, space);
            for to in [[540.0, 350.0], [520.0, 300.0], [480.0, 390.0]] {
                let ground = v.held([500.0, 350.0]).0;
                let c = v.rolled(ground, to, 1.0).sanitized(&v.viewport, space);
                assert!(c.bearing.abs() < 1e-3, "{}", c.bearing);
                v = View::new(c, v.viewport, space);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn vp() -> Viewport {
        Viewport {
            width: 1200.0,
            height: 800.0,
            ratio: 1.0,
            padding: Padding::default(),
        }
    }

    fn cam(zoom: f64, bearing: f64, pitch: f64) -> Camera {
        Camera {
            center: World::from_lnglat(76.9286, 43.2567),
            zoom,
            bearing,
            pitch,
        }
    }

    #[test]
    fn project_and_unproject_agree() {
        for projection in [Projection::Mercator, Projection::Globe] {
            for (z, b, p) in [
                (1.0, 0.0, 0.0),
                (3.0, 40.0, 30.0),
                (5.4, -100.0, 45.0),
                (5.9, 10.0, 60.0),
                (20.7, 77.0, 60.0),
            ] {
                let mut v = vp();
                v.padding.left = 300.0;
                let view = View::new(cam(z, b, p), v, projection);
                assert!((view.project(view.camera.center).unwrap()[0] - 750.0).abs() < 1e-6);
                for s in [
                    [600.0, 400.0],
                    [700.0, 700.0],
                    [560.0, 300.0],
                    [850.0, 500.0],
                ] {
                    let Some(w) = view.unproject(s) else {
                        assert!(z < 4.0, "{projection:?} {z}");
                        continue;
                    };
                    let q = view.project(w).unwrap();
                    assert!(
                        (q[0] - s[0]).hypot(q[1] - s[1]) < 1e-3,
                        "{projection:?} z{z} {s:?} {q:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn directions() {
        let at = |b, p, dx: f64, dy: f64| {
            let v = View::new(cam(10.0, b, p), vp(), Projection::Mercator);
            let s = v.project_local([dx, dy]).unwrap();
            [s[0] - 600.0, s[1] - 400.0]
        };
        assert!(at(0.0, 0.0, 10.0, 0.0)[0] > 9.9); // east is right
        assert!(at(0.0, 0.0, 0.0, 10.0)[1] > 9.9); // south is down
        assert!(at(90.0, 0.0, 10.0, 0.0)[1] < -9.9); // looking east: east is up
        let far = at(0.0, 60.0, 0.0, -300.0)[1].abs();
        let near = at(0.0, 60.0, 0.0, 300.0)[1].abs();
        assert!(far < near);
    }

    #[test]
    fn matrix_matches_the_f64_path() {
        for projection in [Projection::Mercator, Projection::Globe] {
            let v = View::new(cam(16.3, 33.0, 55.0), vp(), projection);
            let m = v.matrix();
            for p in [[0.0, 0.0], [300.0, -200.0], [-100.0, 150.0]] {
                let q = [p[0] as f32, p[1] as f32, 20.0, 1.0];
                let c: Vec<f32> = (0..4)
                    .map(|r| (0..4).map(|i| m[i][r] * q[i]).sum())
                    .collect();
                let s = v.project_raised(p, 20.0).unwrap();
                let x = (f64::from(c[0] / c[3]) + 1.0) * 600.0;
                let y = (1.0 - f64::from(c[1] / c[3])) * 400.0;
                assert!((x - s[0]).abs() < 0.01 && (y - s[1]).abs() < 0.01);
                assert!((0.0..1.0).contains(&(c[2] / c[3])));
            }
        }
    }

    #[test]
    fn precision_holds_at_the_highest_zoom() {
        // A step of one millimetre moves the picture by the right fraction of a pixel.
        let v = View::new(cam(22.0, 0.0, 0.0), vp(), Projection::Mercator);
        let mm = 0.001 / v.meters_per_pixel() / v.world_size;
        let c = v.camera.center;
        let s = v
            .project(World {
                x: c.x + mm,
                y: c.y,
            })
            .unwrap();
        assert!(((s[0] - 600.0) * v.meters_per_pixel() - 0.001).abs() < 2e-5);
    }

    #[test]
    fn anchor_stays_under_the_pointer() {
        for projection in [Projection::Mercator, Projection::Globe] {
            for (z, p) in [(3.0, 0.0), (5.2, 20.0), (15.0, 60.0)] {
                let v = View::new(cam(z, 25.0, p), vp(), projection);
                let anchor = v.unproject([650.0, 450.0]).unwrap();
                let c = v.center_for_anchor(anchor, [500.0, 420.0], projection);
                let s = View::new(c, vp(), projection).project(anchor).unwrap();
                assert!(
                    (s[0] - 500.0).abs() < 0.5 && (s[1] - 420.0).abs() < 0.5,
                    "{projection:?} {z} {s:?}"
                );
            }
        }
    }

    #[test]
    fn fit_shows_the_whole_box() {
        let mut v = vp();
        v.padding.left = 400.0;
        let view = View::new(cam(3.0, 30.0, 0.0), v, Projection::Mercator);
        let (a, b) = (
            World::from_lnglat(46.4, 55.5),
            World::from_lnglat(87.3, 40.5),
        );
        let e = Padding {
            top: 20.0,
            right: 30.0,
            bottom: 200.0,
            left: 40.0,
        };
        let c = view.fit(a, b, e, 22.0);
        let view = View::new(c, v, Projection::Mercator);
        for (x, y) in [(a.x, a.y), (b.x, b.y), (a.x, b.y), (b.x, a.y)] {
            let s = view.project(World { x, y }).unwrap();
            assert!(
                s[0] > 439.0 && s[0] < 1171.0 && s[1] > 19.0 && s[1] < 601.0,
                "{s:?}"
            );
        }
    }

    #[test]
    fn hostile_camera_is_repaired() {
        let c = Camera {
            center: World {
                x: f64::NAN,
                y: f64::INFINITY,
            },
            zoom: 99.0,
            bearing: -725.0,
            pitch: f64::NAN,
        }
        .sanitized(&vp(), Projection::Mercator);
        assert_eq!((c.zoom, c.bearing, c.pitch), (22.0, -5.0, 0.0));
        assert!(c.center.x.is_finite() && c.center.y.is_finite());
    }
}
