//! Camera and projection: the only place that knows how the ground maps to
//! the screen. All of it is f64; the GPU receives positions relative to the
//! camera centre, so precision does not depend on where on Earth we look.
//!
//! Local ground space: origin at the camera centre, x east, y south, z up,
//! unit = one CSS pixel at the current zoom.

use crate::terrain::Terrain;
use geocore::{TileId, mercator};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

pub const TILE_SIZE: f64 = 512.0;
pub const MIN_ZOOM: f64 = 0.0;
pub const MAX_ZOOM: f64 = 22.0;
pub const MAX_PITCH: f64 = 70.0;
const FOV: f64 = 0.62;
/// Ground farther than this many camera distances dissolves in haze.
pub const FAR: f64 = 5.0;
/// The globe is fully round below the first zoom and flat above the second.
const GLOBE_ZOOM: (f64, f64) = (4.6, 6.2);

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
    pub fn sanitized(mut self, vp: &Viewport, projection: Projection) -> Self {
        let d = Self::default();
        let fix = |v: f64, d: f64| if v.is_finite() { v } else { d };
        self.zoom = fix(self.zoom, d.zoom).clamp(MIN_ZOOM, MAX_ZOOM);
        self.bearing = turn(0.0, fix(self.bearing, 0.0));
        self.pitch = fix(self.pitch, 0.0).clamp(0.0, MAX_PITCH);
        self.center.x = fix(self.center.x, 0.5).rem_euclid(1.0);
        self.center.y = fix(self.center.y, 0.5).clamp(0.0, 1.0);
        if projection == Projection::Globe && self.zoom < GLOBE_ZOOM.1 {
            self.center.y = self.center.y.clamp(0.03, 0.97);
            return self;
        }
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
    pub fn new(camera: Camera, viewport: Viewport, projection: Projection) -> Self {
        let world_size = TILE_SIZE * camera.zoom.exp2();
        let t = PI * (1.0 - 2.0 * camera.center.y);
        let (sin_lat, cos_lat) = (t.tanh(), 1.0 / t.cosh());
        let (sin_p, cos_p) = camera.pitch.to_radians().sin_cos();
        let (sin_b, cos_b) = camera.bearing.to_radians().sin_cos();
        let p = viewport.padding;
        Self {
            camera,
            viewport,
            world_size,
            distance: viewport.height / 2.0 / (FOV / 2.0).tan(),
            origin: [
                (viewport.width + p.left - p.right) / 2.0,
                (viewport.height + p.top - p.bottom) / 2.0,
            ],
            globe: match projection {
                Projection::Mercator => 0.0,
                Projection::Globe => 1.0 - smoothstep(GLOBE_ZOOM.0, GLOBE_ZOOM.1, camera.zoom),
            },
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
        let Some(g) = &self.ground else {
            return [0.0; 2];
        };
        let r = g.tiles.iter().fold([g.base; 2], |a, (_, t)| {
            [
                a[0].min(f64::from(t.range[0])),
                a[1].max(f64::from(t.range[1])),
            ]
        });
        r.map(|h| ((h - g.base) * self.rise).min(self.distance * self.cos_p * 0.9))
    }

    /// Where the ray through a screen point first meets the raised surface:
    /// local position and view depth.
    pub fn cast(&self, s: [f64; 2]) -> Option<([f64; 2], f64)> {
        let (d, e) = (self.ray(s), self.eye());
        let [lo, hi] = self.relief();
        let far = self.distance * FAR * 1.1;
        let at = |t: f64| [e[0] + d[0] * t, e[1] + d[1] * t];
        let over = |t: f64| e[2] + d[2] * t - self.height(at(t));
        // Between the highest and the lowest ground.
        let mut t0: f64 = 0.0;
        let mut t1 = far;
        if d[2] < -1e-9 {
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
    fn bend(&self, p: [f64; 2], h: f64) -> ([f64; 3], f64) {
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

    /// Eye position in local space.
    pub fn eye(&self) -> [f64; 3] {
        let back = -self.distance * self.sin_p;
        [
            back * self.sin_b,
            -back * self.cos_b,
            self.distance * self.cos_p,
        ]
    }

    pub(crate) fn to_screen(&self, p: [f64; 3]) -> [f64; 3] {
        let x = p[0] * self.cos_b + p[1] * self.sin_b;
        let f = p[0] * self.sin_b - p[1] * self.cos_b;
        let y = f * self.cos_p + p[2] * self.sin_p;
        let w = self.distance + f * self.sin_p - p[2] * self.cos_p;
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
        let n = [0, 1, 2].map(|i| (o[i] + d[i] * t) / r);
        let sin = self.cos_lat * -n[1] + self.sin_lat * n[2];
        let lon = n[0].atan2(self.cos_lat * n[2] - self.sin_lat * -n[1]);
        let my = 0.5 - sin.clamp(-0.999_999, 0.999_999).atanh() / TAU;
        Some([
            lon / TAU * self.world_size,
            (my - self.camera.center.y) * self.world_size,
        ])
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
    pub fn center_for_anchor(&self, anchor: World, s: [f64; 2], projection: Projection) -> Camera {
        let mut camera = self.camera;
        // Exact on the plane; a few rounds are needed on the globe.
        for _ in 0..if self.globe == 0.0 { 1 } else { 8 } {
            let view = Self::new(camera, self.viewport, projection);
            let Some(at) = view.unproject(s) else { break };
            let mut dx = anchor.x - at.x;
            dx -= dx.round();
            camera.center.x += dx;
            camera.center.y = (camera.center.y + anchor.y - at.y).clamp(0.02, 0.98);
        }
        camera.sanitized(&self.viewport, projection)
    }

    /// Meters per CSS pixel at the centre.
    pub fn meters_per_pixel(&self) -> f64 {
        40_075_016.686 * self.cos_lat / self.world_size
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
        let zoom = (scale / TILE_SIZE)
            .log2()
            .clamp(MIN_ZOOM, max_zoom.min(MAX_ZOOM));
        let ws = TILE_SIZE * zoom.exp2();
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
