//! Where shadows of mountains on a body without air are looked for.
//!
//! A net of texels around the axis to the Sun: one side counts the angle from
//! the place that has the Sun overhead, the other one the way around it. Every
//! ray of the Sun then runs along a row, so whatever stands in its way is found
//! by steps of whole texels, see `sunlight.wgsl`. All angles are radians, the
//! axes are those of the frame the map is in.

use crate::camera::{View, World};
use crate::cover::Placement;
use crate::sun::Sun;
use geocore::TileId;
use geoformat::raster::CELLS;
use std::collections::HashSet;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

/// Nearer to the subsolar point shadows would need cliffs steeper than 70
/// degrees.
const OVERHEAD: f64 = 0.35;
/// Farther behind the terminator no mountain is high enough to be lit.
const NIGHT: f64 = 1.76;
/// Room beside the picture, so that a moving map keeps its net for a while.
const ROOM: f64 = 0.3;
/// A net is too coarse for a view that needs texels so many times smaller.
const COARSE: f64 = 1.6;

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The Sun and two directions that count the way around it.
#[derive(Clone, Copy, Debug)]
struct Axis {
    sun: V3,
    first: V3,
    second: V3,
}

impl Axis {
    fn new(sun: Sun) -> Self {
        let sun = sun.globe();
        let up = if sun[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let k = dot(up, sun);
        let flat = [0, 1, 2].map(|i| up[i] - k * sun[i]);
        let long = dot(flat, flat).sqrt();
        let first = flat.map(|v| v / long);
        Self {
            sun,
            first,
            second: cross(sun, first),
        }
    }

    /// Angle from the subsolar point and the way around it.
    fn polar(&self, v: V3) -> [f64; 2] {
        let (x, y) = (dot(v, self.first), dot(v, self.second));
        [x.hypot(y).atan2(dot(v, self.sun)), y.atan2(x)]
    }

    fn place(&self, [far, around]: [f64; 2]) -> V3 {
        let ((sf, cf), (sa, ca)) = (far.sin_cos(), around.sin_cos());
        [0, 1, 2].map(|i| self.sun[i] * cf + (self.first[i] * ca + self.second[i] * sa) * sf)
    }
}

/// Shortest signed way, radians.
fn turn(from: f64, to: f64) -> f64 {
    (to - from + PI).rem_euclid(TAU) - PI
}

/// A rectangle of texels in these angles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Net {
    pub from: [f64; 2],
    /// Of a texel.
    pub step: [f64; 2],
    pub size: [u32; 2],
    /// It goes all the way around.
    pub round: bool,
}

impl Net {
    fn end(&self) -> [f64; 2] {
        [0, 1].map(|i| self.from[i] + self.step[i] * f64::from(self.size[i]))
    }

    /// Angles of the centre of the map from the corner of the net.
    pub(crate) fn centre(&self, view: &View, sun: Sun) -> [f64; 2] {
        let [far, around] = Axis::new(sun).polar(view.upright());
        let middle = self.from[1] + self.step[1] * f64::from(self.size[1]) / 2.0;
        let around = middle + turn(middle, around);
        [far - self.from[0], around - self.from[1]]
    }
}

/// What a picture shows, in the same angles.
#[derive(Clone, Copy, Debug)]
struct Seen {
    lo: [f64; 2],
    hi: [f64; 2],
    round: bool,
}

fn seen(view: &View, axis: &Axis) -> Option<Seen> {
    const NET: i32 = 16;
    let around = axis.polar(view.upright())[1];
    let mut out = Seen {
        lo: [f64::MAX; 2],
        hi: [f64::MIN; 2],
        round: false,
    };
    let (w, h) = (view.viewport.width, view.viewport.height);
    for j in 0..=NET {
        for i in 0..=NET {
            let at = [f64::from(i) * w, f64::from(j) * h].map(|v| v / f64::from(NET));
            let Some(v) = view.under(at) else { continue };
            let [far, a] = axis.polar(v);
            let a = around + turn(around, a);
            out.lo = [out.lo[0].min(far), out.lo[1].min(a)];
            out.hi = [out.hi[0].max(far), out.hi[1].max(a)];
        }
    }
    if out.lo[0] > out.hi[0] || out.lo[0] > NIGHT || out.hi[0] < OVERHEAD {
        return None;
    }
    // Around the axis itself the way around means little.
    out.round = out.hi[1] - out.lo[1] > 2.4 || out.lo[0] < 0.2 || out.hi[0] > PI - 0.2;
    if out.round {
        (out.lo[1], out.hi[1]) = (-PI, PI);
    }
    out.lo[0] = out.lo[0].max(OVERHEAD);
    out.hi[0] = out.hi[0].min(NIGHT);
    Some(out)
}

/// How far away, radians, a mountain `high` (in radii) above a place can stand
/// between it and a Sun of this height.
fn reach(high: f64, sun: f64) -> f64 {
    let t = sun.max(-0.05).tan();
    (t * t + 2.0 * high).sqrt() - t
}

/// The net of a picture, and a coarse one for the mountains far outside of it
/// that throw their shadows there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nets {
    pub near: Net,
    pub wide: Option<Net>,
    pub(crate) sun: Sun,
}

/// What a net depends on besides the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    /// Most texels along a side.
    pub side: u32,
    pub wide_side: u32,
    /// Between the lowest and the highest ground, in radii.
    pub range: f64,
    /// Of the deepest heights there are.
    pub zoom: u8,
}

fn net(lo: [f64; 2], hi: [f64; 2], round: bool, side: u32, finest: f64) -> Net {
    let mut n = Net {
        from: lo,
        step: [0.0; 2],
        size: [0; 2],
        round,
    };
    for i in 0..2 {
        let span = (hi[i] - lo[i]).max(finest);
        // The way around is shorter near the axis.
        let least = if i == 0 {
            finest
        } else {
            finest / lo[0].sin().max(0.3)
        };
        let count = (span / least).ceil().clamp(16.0, f64::from(side));
        n.size[i] = count as u32;
        n.step[i] = span / count;
    }
    n
}

impl Nets {
    pub(crate) fn new(view: &View, sun: Sun, l: &Limits) -> Option<Self> {
        let axis = Axis::new(sun);
        Self::over(view, sun, l, seen(view, &axis)?)
    }

    fn over(view: &View, sun: Sun, l: &Limits, s: Seen) -> Option<Self> {
        let axis = Axis::new(sun);
        // With the Sun overhead nothing tells the way around it.
        if dot(axis.sun, view.upright()) > 1.0 - 1e-10 {
            return None;
        }
        let cos = view.cos_lat.max(0.1);
        // Half a cell of the heights: more is not there.
        let finest = TAU * cos / CELLS as f64 / f64::from(1u32 << l.zoom) / 2.0;
        let room = [0, 1].map(|i| (s.hi[i] - s.lo[i]).max(finest * 16.0) * ROOM / 2.0);
        let mut lo = [s.lo[0] - room[0], s.lo[1] - room[1]];
        let mut hi = [s.hi[0] + room[0], s.hi[1] + room[1]];
        if s.round {
            (lo[1], hi[1]) = (-PI, PI);
        }
        hi[0] = hi[0].min(NIGHT + 0.02);
        let far = reach(l.range, FRAC_PI_2 - hi[0]);
        let own = far.min((hi[0] - lo[0]) * 0.4);
        let first = OVERHEAD * 0.9;
        let start = (lo[0] - own).max(first);
        let near = net([start, lo[1]], hi, s.round, l.side, finest);
        let from = (start - far).max(first);
        let wide = (far > own * 1.05 && start - from > near.step[0] * 4.0).then(|| {
            let margin = if s.round { 0.0 } else { (hi[1] - lo[1]) * 0.02 };
            // The near net asks for the texel where it begins.
            net(
                [from, lo[1] - margin],
                [start + (start - from) * 0.02, hi[1] + margin],
                s.round,
                l.wide_side,
                finest,
            )
        });
        Some(Self { near, wide, sun })
    }

    /// Whether they still serve this view.
    pub(crate) fn serve(&self, view: &View, sun: Sun, l: &Limits) -> bool {
        if sun != self.sun {
            return false;
        }
        let Some(s) = seen(view, &Axis::new(sun)) else {
            return true;
        };
        let (from, end) = (self.near.from, self.near.end());
        // The first part is not seen but only on the way to the Sun.
        if s.lo[0] < from[0] - 1e-9 || s.hi[0] > end[0] + 1e-9 {
            return false;
        }
        if !self.near.round {
            let middle = (from[1] + end[1]) / 2.0;
            let at = (s.lo[1] + s.hi[1]) / 2.0;
            let shift = middle + turn(middle, at) - at;
            if s.round || s.lo[1] + shift < from[1] || s.hi[1] + shift > end[1] {
                return false;
            }
        }
        Self::over(view, sun, l, s)
            .is_none_or(|n| (0..2).all(|i| self.near.step[i] <= n.near.step[i] * COARSE))
    }
}

/// Tiles of the heights under a net, about as fine as it is.
pub(crate) fn tiles(sun: Sun, n: &Net, last: u8) -> Vec<TileId> {
    const EVERY: u32 = 24;
    let axis = Axis::new(sun);
    let mut out = HashSet::new();
    let mut spots = Vec::new();
    let count = n.size.map(|s| s.div_ceil(EVERY).max(2));
    for j in 0..=count[1] {
        for i in 0..=count[0] {
            let k = [
                f64::from(i) / f64::from(count[0]),
                f64::from(j) / f64::from(count[1]),
            ];
            let v = axis.place([0, 1].map(|m| n.from[m] + (n.end()[m] - n.from[m]) * k[m]));
            let (lng, lat) = (v[1].atan2(v[0]), v[2].atan2(v[0].hypot(v[1])));
            let w = World::from_sphere(lng.to_degrees(), lat.to_degrees());
            spots.push((w, lat.cos()));
        }
    }
    let cos = spots.iter().map(|s| s.1).fold(0.05, f64::max);
    let zoom = (TAU * cos / CELLS as f64 / (n.step[0] * 1.4)).log2().ceil();
    let z = zoom.clamp(2.0, f64::from(last.max(2))) as u8;
    let side = f64::from(1u32 << z);
    let part = |v: f64| (v * side).min(side - 1.0) as u32;
    for (w, _) in spots {
        if !(0.0..1.0).contains(&w.y) {
            continue;
        }
        let id = TileId {
            z,
            x: part(w.x.rem_euclid(1.0)),
            y: part(w.y),
        };
        out.insert(id);
    }
    let mut out: Vec<TileId> = out.into_iter().collect();
    out.sort_unstable();
    out
}

/// The copy of a tile that is nearest to the centre of the map.
pub(crate) fn nearest(view: &View, id: TileId) -> Placement {
    let x = (f64::from(id.x) + 0.5) / f64::from(1u32 << id.z) - view.camera.center.x;
    Placement {
        id,
        wrap: -(x.round() as i32),
    }
}

/// Angles around the axis from the centre of the map to the middles of tiles, as
/// the shader counts them.
pub(crate) struct Around {
    axis: Axis,
    centre: f64,
}

impl Around {
    pub(crate) fn new(view: &View, sun: Sun) -> Self {
        let axis = Axis::new(sun);
        let centre = axis.polar(view.upright())[1];
        Self { axis, centre }
    }

    pub(crate) fn of(&self, id: TileId) -> f64 {
        let n = f64::from(1u32 << id.z);
        let w = World {
            x: (f64::from(id.x) + 0.5) / n,
            y: (f64::from(id.y) + 0.5) / n,
        };
        turn(self.centre, self.axis.polar(Sun::from(w).globe())[1])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Projection, Space, Viewport};
    use geocore::Frame;

    fn view(lng: f64, lat: f64, zoom: f64) -> View {
        let c = Camera {
            center: World::from_lnglat(lng, lat),
            zoom,
            bearing: 20.0,
            pitch: 0.0,
        };
        let vp = Viewport {
            width: 800.0,
            height: 600.0,
            ratio: 1.0,
            padding: Default::default(),
        };
        let space = Space::sphere(Projection::Globe, 1_737_400.0, Frame::Main);
        View::new(c, vp, space)
    }

    const LIMITS: Limits = Limits {
        side: 1024,
        wide_side: 512,
        range: 0.011,
        zoom: 7,
    };

    #[test]
    fn a_net_holds_the_picture_and_the_way_to_the_sun() {
        let sun = Sun { lng: 0.0, lat: 1.0 };
        for (lng, zoom) in [(85.0, 6.0), (60.0, 4.0), (-88.0, 9.0), (89.0, 2.0)] {
            let v = view(lng, 10.0, zoom);
            let n = Nets::new(&v, sun, &LIMITS).unwrap();
            assert!(n.serve(&v, sun, &LIMITS), "{lng} {zoom}");
            let at = n.near.centre(&v, sun);
            for i in 0..2 {
                let share = at[i] / n.near.step[i] / f64::from(n.near.size[i]);
                assert!((0.0..1.0).contains(&share), "{lng} {zoom}: {share}");
            }
            assert!(n.near.size.iter().all(|s| *s <= 1024));
            // A little move changes nothing, a long one does.
            let mut c = v.camera;
            c.center.x += 20.0 / v.world_size;
            let moved = View::new(c, v.viewport, v.space);
            assert!(n.serve(&moved, sun, &LIMITS), "{lng} {zoom}");
            // Not into the night, which needs none.
            c.center.x -= f64::signum(lng) * 2000.0 / v.world_size;
            let away = View::new(c, v.viewport, v.space);
            assert!(zoom < 5.0 || !n.serve(&away, sun, &LIMITS), "{lng} {zoom}");
        }
        // Noon and midnight need none.
        assert!(Nets::new(&view(0.0, 0.0, 8.0), sun, &LIMITS).is_none());
        assert!(Nets::new(&view(180.0, 0.0, 8.0), sun, &LIMITS).is_none());
    }

    #[test]
    fn a_low_sun_reaches_farther() {
        assert!(reach(0.01, 0.0) > 0.14 && reach(0.01, 0.0) < 0.15);
        let flat = 0.01 / 0.5f64.tan();
        assert!((reach(0.01, 0.5) / flat - 1.0).abs() < 0.03);
    }

    #[test]
    fn tiles_lie_under_the_net() {
        let sun = Sun { lng: 0.0, lat: 0.0 };
        let v = view(80.0, 20.0, 6.0);
        let n = Nets::new(&v, sun, &LIMITS).unwrap().near;
        let list = tiles(sun, &n, 7);
        assert!((1..64).contains(&list.len()), "{}", list.len());
        let c = v.camera.center;
        assert!(list.iter().any(|p| {
            let k = f64::from(1u32 << p.z);
            (c.x * k) as u32 == p.x && (c.y * k) as u32 == p.y
        }));
    }
}
