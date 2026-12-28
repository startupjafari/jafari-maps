//! Which tiles a view needs.

use crate::camera::{FAR, MAX_PITCH, NET, View, World};
use geocore::TileId;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Placement {
    pub id: TileId,
    /// Copy of the world: 0 holds the camera centre, 1 is the next one east.
    pub wrap: i32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Coverage {
    pub min: World,
    pub max: World,
    pub min_zoom: u8,
    pub max_zoom: u8,
}

impl Coverage {
    /// The zoom at which data for this place is stored, at most `id.z`.
    pub fn source(&self, id: TileId) -> TileId {
        if id.z <= WORLD_ZOOM || self.touches(id) {
            return id;
        }
        let d = id.z - WORLD_ZOOM;
        TileId {
            z: WORLD_ZOOM,
            x: id.x >> d,
            y: id.y >> d,
        }
    }

    /// As [`Coverage::touches`], but a common edge is not enough.
    pub fn overlaps(&self, id: TileId) -> bool {
        let n = f64::from(1u32 << id.z);
        let (x, y) = (f64::from(id.x) / n, f64::from(id.y) / n);
        let gap = 1e-9 / n;
        x + gap < self.max.x
            && x + 1.0 / n > self.min.x + gap
            && y + gap < self.max.y
            && y + 1.0 / n > self.min.y + gap
    }

    pub fn touches(&self, id: TileId) -> bool {
        let n = f64::from(1u32 << id.z);
        let (x, y) = (f64::from(id.x) / n, f64::from(id.y) / n);
        x <= self.max.x && x + 1.0 / n >= self.min.x && y <= self.max.y && y + 1.0 / n >= self.min.y
    }
}

/// Every tile of the zooms from `min_zoom` of the data to `last` that has a
/// part of it, coarse ones first: what a view of the whole globe needs.
pub fn base(data: &Coverage, last: u8) -> impl Iterator<Item = TileId> + '_ {
    (data.min_zoom..=last.min(data.max_zoom)).flat_map(move |z| {
        let n = 1u32 << z;
        (0..n * n)
            .map(move |i| TileId {
                z,
                x: i % n,
                y: i / n,
            })
            .filter(|id| data.overlaps(*id))
    })
}

/// Datasets carry an overview of the whole planet up to this zoom; deeper
/// tiles exist only inside their own bounds.
pub const WORLD_ZOOM: u8 = 5;

/// Whether a tile reaches into the circles that the tiles of the other frame
/// leave out: around 0, 0 and around 180, 0.
pub(crate) fn near_axis(id: TileId) -> bool {
    // More than the 4.95 degrees from the end of the tiles to a pole: a pixel of
    // a small globe is much.
    const REACH: f64 = 6.0 / 360.0;
    let n = f64::from(1u32 << id.z);
    let (x, y) = (f64::from(id.x) / n, f64::from(id.y) / n);
    let far = |a: f64, at: f64| (at - (at.clamp(a, a + 1.0 / n))).abs();
    let dx = [0.0, 0.5, 1.0].map(|at| far(x, at));
    dx.into_iter().fold(1.0, f64::min).hypot(far(y, 0.5)) < REACH
}

/// The part of such a tile that lies there, in its units.
#[cfg(feature = "render")]
pub(crate) fn axis_part(id: TileId) -> [f32; 4] {
    const REACH: f64 = 6.0 / 360.0;
    let n = f64::from(1u32 << id.z);
    let corner = [f64::from(id.x) / n, f64::from(id.y) / n];
    let mut out = [4096f32, 4096.0, 0.0, 0.0];
    for x in [0.0, 0.5, 1.0] {
        let part = [0, 1].map(|k| {
            let at = [x, 0.5][k];
            [at - REACH, at + REACH].map(|v| ((v - corner[k]) * n * 4096.0).clamp(0.0, 4096.0))
        });
        if part.iter().all(|p| p[0] < p[1]) {
            for k in 0..2 {
                out[k] = out[k].min(part[k][0] as f32);
                out[k + 2] = out[k + 2].max(part[k][1] as f32);
            }
        }
    }
    out
}

/// Corner and side of a tile in local pixels of the view.
pub fn local_rect(view: &View, p: Placement) -> ([f64; 2], f64) {
    let n = f64::from(1u32 << p.id.z);
    let x = f64::from(p.id.x) / n + f64::from(p.wrap) - view.camera.center.x;
    let y = f64::from(p.id.y) / n - view.camera.center.y;
    (
        [x * view.world_size, y * view.world_size],
        view.world_size / n,
    )
}

/// Part of a raised surface that can be on the screen: distances ahead of the
/// centre, and the left and right limits per pixel of view depth. On a globe
/// they are measured on the plane that touches it in the centre.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub ahead: [f64; 2],
    pub sides: [f64; 2],
    /// Lowest ground, pixels.
    lowest: f64,
    distance: f64,
    sin: f64,
    cos: f64,
    /// Of the globe down to the lowest ground.
    radius: Option<f64>,
}

impl Reach {
    /// What the rays through a net over the screen find.
    fn round(view: &View) -> Self {
        let (sin, cos) = view.camera.pitch.to_radians().sin_cos();
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let (w, h) = (view.viewport.width, view.viewport.height);
        let [lo, hi] = view.relief();
        let mut out = Self {
            ahead: [f64::MAX, f64::MIN],
            sides: [0.0; 2],
            lowest: lo,
            distance: view.distance,
            sin,
            cos,
            radius: Some(view.radius + lo),
        };
        let mut seen = Vec::with_capacity(2 * 9 * 9);
        for z in [lo, hi] {
            for j in 0..=8 {
                for i in 0..=8 {
                    let s = [f64::from(i) / 8.0 * w, f64::from(j) / 8.0 * (h + 120.0)];
                    let q = view.above(s, z);
                    let p = [q[0] * cb + q[1] * sb, q[0] * sb - q[1] * cb];
                    out.ahead = [out.ahead[0].min(p[1]), out.ahead[1].max(p[1])];
                    seen.push(p);
                }
            }
        }
        // Between the rays the horizon goes a little farther.
        let room = (out.ahead[1] - out.ahead[0]) * 0.02;
        out.ahead[1] = (out.ahead[1] + room).min(view.radius * 0.999);
        if view.camera.pitch > MAX_PITCH {
            out.ahead[1] = out.ahead[1].max(Self::summits(view));
        }
        for [x, f] in seen {
            let k = x / out.depth(f);
            out.sides = [out.sides[0].min(k), out.sides[1].max(k)];
        }
        out.sides = out.sides.map(|k| k * 1.05);
        out
    }

    /// How far ahead the highest mountains can look over the horizon.
    fn summits(view: &View) -> f64 {
        let [lo, top] = view.peaks();
        let (eye, r) = (view.eye(), view.radius);
        let up = view.foot(eye).1.max(lo + 1.0);
        let down = |h: f64| ((r + lo) / (r + h.max(lo))).acos();
        let way = down(up) + down(top);
        way.min(1.5).sin() * r - eye[0].hypot(eye[1])
    }

    pub fn new(view: &View) -> Self {
        if view.globe > 0.0 {
            return Self::round(view);
        }
        let (sin, cos) = view.camera.pitch.to_radians().sin_cos();
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let (w, h, d) = (view.viewport.width, view.viewport.height, view.distance);
        let [lo, hi] = view.relief();
        // Depth is d + ahead · sin − height · cos.
        let end = |z: f64| ((FAR - 1.0) * d + z * cos) / sin.max(1e-6);
        let mut ahead = [f64::MAX, f64::MIN];
        for z in [lo, hi] {
            for y in [0.0, h + 120.0] {
                let f = view
                    .unproject_plane([view.origin[0], y], z)
                    .map_or(f64::MAX, |p| p[0] * sb - p[1] * cb)
                    .min(end(z));
                ahead = [ahead[0].min(f), ahead[1].max(f)];
            }
        }
        Self {
            ahead,
            sides: [-view.origin[0] / d, (w - view.origin[0]) / d],
            lowest: lo,
            distance: d,
            sin,
            cos,
            radius: None,
        }
    }

    /// View depth of the lowest ground at a distance ahead, and back.
    pub fn depth(&self, ahead: f64) -> f64 {
        if let Some(r) = self.radius {
            // The globe falls away from its plane.
            let drop = r - (r * r - ahead * ahead).max(0.0).sqrt();
            let z = self.lowest - drop;
            return (self.distance + ahead * self.sin - z * self.cos).max(self.distance * 0.1);
        }
        (self.distance + ahead * self.sin - self.lowest * self.cos).max(self.distance * 0.1)
    }

    pub fn at_depth(&self, depth: f64) -> f64 {
        if self.radius.is_some() {
            let [mut a, mut b] = self.ahead;
            for _ in 0..40 {
                let m = (a + b) / 2.0;
                if self.depth(m) < depth { a = m } else { b = m }
            }
            return b;
        }
        (depth - self.distance + self.lowest * self.cos) / self.sin.max(1e-6)
    }

    fn quad(&self, view: &View) -> [[f64; 2]; 4] {
        let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
        let [near, far] = self.ahead;
        let [l, r] = self.sides;
        let (dn, df) = (self.depth(near), self.depth(far));
        [[l * df, far], [r * df, far], [r * dn, near], [l * dn, near]]
            .map(|[x, f]| [x * cb + f * sb, x * sb - f * cb])
    }
}

/// Visible ground as a convex quadrilateral in local pixels, cut at the haze.
pub fn ground(view: &View) -> [[f64; 2]; 4] {
    if view.ground().is_some() {
        return Reach::new(view).quad(view);
    }
    let (w, h) = (view.viewport.width, view.viewport.height);
    let pitch = view.camera.pitch.to_radians();
    let (sin, cos) = pitch.sin_cos();
    let mut top = 0.0;
    if sin > 1e-6 {
        let f = (FAR - 1.0) * view.distance / sin;
        top = f64::max(top, view.origin[1] - f * cos / FAR);
    }
    // Tall buildings below the lower edge reach into the picture.
    let bottom = h + if sin > 0.05 { 120.0 } else { 0.0 };
    [[0.0, top], [w, top], [w, bottom], [0.0, bottom]]
        .map(|s| view.unproject_plane(s, 0.0).unwrap_or([0.0, 0.0]))
}

/// Bounds of a tile of a globe on the plane that touches it in the centre, in
/// axes turned with the view: to the right, ahead. `None`: on the far side.
pub(crate) fn from_above(view: &View, p: Placement) -> Option<[[f64; 2]; 2]> {
    if p.id.z < 3 {
        return Some([[f64::MIN / 4.0; 2], [f64::MAX / 4.0; 2]]);
    }
    let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
    let (o, side) = local_rect(view, p);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for q in view.bend_net(o, side).0 {
        if q[2] < -view.radius {
            continue;
        }
        let q = [q[0] * cb + q[1] * sb, q[0] * sb - q[1] * cb];
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    // Between the points of the net the sides bend out a little.
    let room = [0, 1].map(|k| (hi[k] - lo[k]) * 0.1);
    (lo[0] <= hi[0]).then(|| {
        [
            [lo[0] - room[0], lo[1] - room[1]],
            [hi[0] + room[0], hi[1] + room[1]],
        ]
    })
}

pub(crate) fn overlaps(quad: &[[f64; 2]; 4], o: [f64; 2], side: f64) -> bool {
    let rect = [
        [o[0], o[1]],
        [o[0] + side, o[1]],
        [o[0] + side, o[1] + side],
        [o[0], o[1] + side],
    ];
    let axis = |n: [f64; 2]| {
        let span = |p: &[[f64; 2]; 4]| {
            p.iter()
                .map(|v| v[0] * n[0] + v[1] * n[1])
                .fold((f64::MAX, f64::MIN), |a, v| (a.0.min(v), a.1.max(v)))
        };
        let (a, b) = (span(quad), span(&rect));
        a.0 < b.1 && b.0 < a.1
    };
    axis([1.0, 0.0])
        && axis([0.0, 1.0])
        && (0..4).all(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            axis([b[1] - a[1], a[0] - b[0]])
        })
}

/// Whether a tile of an exact sphere can be on the screen. Never false for one
/// that is: at any zoom the map may lie inside of the largest tiles, where no
/// net of points would find it.
fn on_sphere(view: &View, net: &[[f64; 3]; NET * NET]) -> bool {
    let far = |a: [f64; 3], b: [f64; 3]| {
        let d = [0, 1, 2].map(|k| a[k] - b[k]);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    let mid = net[NET * NET / 2];
    let rim = (0..NET * NET).filter(|k| [k % NET, k / NET].iter().any(|i| i % (NET - 1) == 0));
    let wide = rim.map(|k| far(net[k], mid)).fold(0.0, f64::max) * 1.05;
    let [low, high] = view.peaks();
    let room = wide + low.abs().max(high.abs()) + 8.0;
    if view.globe >= 1.0 {
        // Beyond the horizon: farther from the eye than the ray that touches
        // the sphere is long.
        let r = view.radius;
        let e = view.eye();
        let up = far(e, [0.0, 0.0, -r]);
        let touch = (up * up - r * r).max(0.0).sqrt() + (2.0 * r * high.max(0.0)).sqrt();
        if far(e, mid) - room > touch {
            return false;
        }
    }
    let [x, y, w] = view.turned(mid);
    let d = view.distance;
    let [ox, oy] = view.origin;
    let sides = [
        (x, ox),
        (-x, view.viewport.width - ox),
        (-y, oy),
        (y, view.viewport.height - oy),
    ];
    w > -room
        && sides
            .into_iter()
            .all(|(v, edge)| (v * d + edge * w) / d.hypot(edge) > -room)
}

fn on_globe(view: &View, o: [f64; 2], side: f64) -> bool {
    let (mut lo, mut hi, mut seen) = ([f64::MAX; 2], [f64::MIN; 2], false);
    for j in 0..=6 {
        for i in 0..=6 {
            let p = [
                o[0] + side * f64::from(i) / 6.0,
                o[1] + side * f64::from(j) / 6.0,
            ];
            if let Some(s) = view.project_local(p) {
                seen = true;
                for k in 0..2 {
                    lo[k] = lo[k].min(s[k]);
                    hi[k] = hi[k].max(s[k]);
                }
            }
        }
    }
    let size = [view.viewport.width, view.viewport.height];
    seen && (0..2).all(|k| {
        let slack = (hi[k] - lo[k]) * 0.2 + 8.0;
        hi[k] + slack > 0.0 && lo[k] - slack < size[k]
    })
}

/// How many zooms finer than at the centre a tile of a sphere is needed. Towards
/// the poles of the frame its tiles are ever smaller, and far away they look
/// smaller still.
fn detail(
    view: &View,
    o: [f64; 2],
    side: f64,
    (net, cos): &([[f64; 3]; NET * NET], [f64; NET]),
) -> f64 {
    // The centre itself is the best place there is; not so near a pole of the
    // Earth, see `polar_share`.
    if view.exact() && (0..2).all(|k| o[k] <= 0.0 && o[k] + side >= 0.0) {
        return 0.0;
    }
    let finer = |q: [f64; 3], cos: f64| {
        let depth = view.to_screen(q)[2] / view.distance;
        (cos / view.cos_lat).log2() - depth.max(1.0).log2() * 1.15
    };
    // The place nearest to the centre of the map.
    let near = o.map(|v| 0f64.clamp(v, v + side));
    let y = view.camera.center.y + near[1] / view.world_size;
    let own = 1.0 / (std::f64::consts::PI * (1.0 - 2.0 * y)).cosh();
    (0..NET * NET)
        .step_by(2)
        .filter(|k| (k / NET).is_multiple_of(2))
        .map(|k| finer(net[k], cos[k / NET]))
        .fold(finer(view.bend(near, 0.0).0, own), f64::max)
}

/// Near a pole of the Earth the ground around is much larger on the screen than
/// the zoom in the middle tells: 0 = that does not matter yet, 1 = it does.
fn polar_share(view: &View) -> f64 {
    if view.exact() || view.globe < 1.0 {
        return 0.0;
    }
    crate::camera::smoothstep(0.31, 0.17, view.cos_lat)
}

/// Tiles to draw, nearest to the centre first. Tiles far from the eye come
/// from lower zooms, so a tilted view needs hardly more tiles than a flat one.
pub fn cover(view: &View, data: &Coverage) -> Vec<Placement> {
    let quad = ground(view);
    let pitch = view.camera.pitch.to_radians().sin();
    let (sb, cb) = view.camera.bearing.to_radians().sin_cos();
    let mut out: Vec<(f64, Placement)> = Vec::new();
    // A wide screen shows more than three small worlds side by side.
    let copy =
        |x: f64| ((view.camera.center.x + x / view.world_size).floor() as i32).clamp(-16, 16);
    let xs = quad.map(|p| p[0]);
    let copies = if view.globe > 0.0 {
        -1..=1
    } else {
        copy(xs.into_iter().fold(f64::MAX, f64::min))
            ..=copy(xs.into_iter().fold(f64::MIN, f64::max))
    };
    let mut stack: Vec<Placement> = copies
        .map(|wrap| Placement {
            id: TileId { z: 0, x: 0, y: 0 },
            wrap,
        })
        .collect();
    while let Some(p) = stack.pop() {
        if view.caps && !near_axis(p.id) {
            continue;
        }
        let (o, side) = local_rect(view, p);
        let curved = view.globe > 0.0;
        let net = (curved && view.exact()).then(|| view.bend_net(o, side));
        let polar = if curved { polar_share(view) } else { 0.0 };
        if curved {
            let seen = match &net {
                Some((net, _)) => p.id.z < 3 || on_sphere(view, net),
                None => p.id.z <= 1 || on_globe(view, o, side),
            };
            if !seen {
                continue;
            }
        } else if !overlaps(&quad, o, side) {
            continue;
        }
        // Depth of the nearest corner decides the detail.
        let depth = [[0.0, 0.0], [side, 0.0], [0.0, side], [side, side]]
            .iter()
            .map(|c| 1.0 + ((o[0] + c[0]) * sb - (o[1] + c[1]) * cb) * pitch / view.distance)
            .fold(f64::MAX, f64::min)
            .max(1.0);
        let finer = match &net {
            Some(net) => detail(view, o, side, net),
            None if polar > 0.0 => {
                let usual = -depth.log2() * 1.15;
                usual + (detail(view, o, side, &view.bend_net(o, side)) - usual) * polar
            }
            None => -depth.log2() * 1.15,
        };
        let want = (view.tile_zoom + finer + 1e-9).floor();
        let max = if !data.touches(p.id) {
            data.max_zoom.min(WORLD_ZOOM)
        } else {
            data.max_zoom
        };
        let want = want.clamp(f64::from(data.min_zoom.min(max)), f64::from(max)) as u8;
        if p.id.z < want {
            stack.extend(p.id.children().map(|id| Placement { id, wrap: p.wrap }));
        } else {
            let c = [o[0] + side / 2.0, o[1] + side / 2.0];
            // The bent world has no copies: take the nearest one.
            let half = view.world_size / 2.0;
            if curved && !(-half..half).contains(&c[0]) {
                continue;
            }
            out.push((c[0].hypot(c[1]), p));
        }
    }
    out.sort_by(|a, b| a.0.total_cmp(&b.0));
    out.into_iter().map(|t| t.1).collect()
}

/// Part of a loaded tile to draw: `clip` is min x, min y, max x, max y in
/// tile units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Piece {
    pub place: Placement,
    pub clip: [f32; 4],
}

/// The area of `child` inside its ancestor, in ancestor units.
fn window(child: TileId, ancestor: TileId) -> [f32; 4] {
    let d = child.z - ancestor.z;
    let side = 4096.0 / (1u32 << d) as f32;
    let m = (1u32 << d) - 1;
    let (x, y) = ((child.x & m) as f32 * side, (child.y & m) as f32 * side);
    [x, y, x + side, y + side]
}

/// Replaces missing tiles by loaded children or a clipped loaded ancestor.
pub fn resolve(want: &[Placement], ready: impl Fn(TileId) -> bool) -> Vec<Piece> {
    let mut out = Vec::new();
    let mut gaps: Vec<Placement> = Vec::new();
    for p in want {
        if ready(p.id) {
            out.push(Piece {
                place: *p,
                clip: [0.0, 0.0, 4096.0, 4096.0],
            });
            continue;
        }
        let kids = p.id.children();
        if p.id.z < 24 && kids.iter().any(|c| ready(*c)) {
            for id in kids {
                let place = Placement { id, wrap: p.wrap };
                if ready(id) {
                    out.push(Piece {
                        place,
                        clip: [0.0, 0.0, 4096.0, 4096.0],
                    });
                } else {
                    gaps.push(place);
                }
            }
        } else {
            gaps.push(*p);
        }
    }
    // Four missing siblings are one gap one zoom lower: fewer pieces of the
    // same ancestor to draw.
    loop {
        let mut merged = false;
        let all: std::collections::HashSet<Placement> = gaps.iter().copied().collect();
        let mut next = Vec::with_capacity(gaps.len());
        for p in &gaps {
            let parent = p.id.parent();
            let full = parent.is_some_and(|q| {
                q.children().iter().all(|c| {
                    all.contains(&Placement {
                        id: *c,
                        wrap: p.wrap,
                    })
                })
            });
            match parent {
                Some(q) if full => {
                    merged = true;
                    if q.children()[0] == p.id {
                        next.push(Placement {
                            id: q,
                            wrap: p.wrap,
                        });
                    }
                }
                _ => next.push(*p),
            }
        }
        gaps = next;
        if !merged {
            break;
        }
    }
    for p in gaps {
        let mut a = Some(p.id);
        while let Some(id) = a {
            if ready(id) {
                out.push(Piece {
                    place: Placement { id, wrap: p.wrap },
                    clip: window(p.id, id),
                });
                break;
            }
            a = id.parent();
        }
    }
    // Far (coarse) pieces first, so that nearer ones cover their strokes.
    out.sort_by_key(|p| p.place.id.z);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{Camera, Padding, Projection, Viewport};

    const WORLD: Coverage = Coverage {
        min: World { x: 0.0, y: 0.0 },
        max: World { x: 1.0, y: 1.0 },
        min_zoom: 0,
        max_zoom: 14,
    };

    fn view(zoom: f64, bearing: f64, pitch: f64, projection: Projection) -> View {
        let vp = Viewport {
            width: 1440.0,
            height: 900.0,
            ratio: 1.0,
            padding: Padding::default(),
        };
        let center = World::from_lnglat(76.93, 43.25);
        View::new(
            Camera {
                center,
                zoom,
                bearing,
                pitch,
            },
            vp,
            projection,
        )
    }

    /// Every visible ground point near the eye belongs to exactly one tile.
    #[test]
    fn covers_the_screen_exactly_once() {
        for projection in [Projection::Mercator, Projection::Globe] {
            for (z, b, p) in [
                (2.3, 0.0, 0.0),
                (5.0, 20.0, 40.0),
                (11.7, 0.0, 0.0),
                (15.9, 33.0, 60.0),
                (20.2, -120.0, 70.0),
            ] {
                let v = view(z, b, p, projection);
                let tiles = cover(&v, &WORLD);
                assert!(tiles.len() < 70, "{z} {p}: {}", tiles.len());
                for j in 0..30 {
                    for i in 0..30 {
                        let s = [f64::from(i) * 48.0 + 7.0, f64::from(j) * 30.0 + 5.0];
                        let Some(l) = v.unproject_local(s) else {
                            continue;
                        };
                        let depth = v.project_local(l).map_or(0.0, |q| q[2]);
                        let y = v.camera.center.y + l[1] / v.world_size;
                        if depth > v.distance * FAR || !(0.0..1.0).contains(&y) {
                            continue;
                        }
                        let hits = tiles
                            .iter()
                            .filter(|t| {
                                let (o, side) = local_rect(&v, **t);
                                // Longitudes repeat on the globe.
                                let turns: &[f64] = if v.globe > 0.0 {
                                    &[-1.0, 0.0, 1.0]
                                } else {
                                    &[0.0]
                                };
                                l[1] >= o[1]
                                    && l[1] < o[1] + side
                                    && turns.iter().any(|t| {
                                        (0.0..side).contains(&(l[0] + t * v.world_size - o[0]))
                                    })
                            })
                            .count();
                        assert_eq!(hits, 1, "{projection:?} z{z} p{p} {s:?}");
                    }
                }
            }
        }
    }

    /// The flat map has no empty area, whatever the screen and the camera.
    #[test]
    fn the_flat_world_fills_the_screen() {
        for (width, height) in [(1904.0, 897.0), (3440.0, 1300.0), (390.0, 844.0)] {
            for padding in [0.0, 300.0] {
                let vp = Viewport {
                    width,
                    height,
                    ratio: 1.0,
                    padding: Padding {
                        right: padding,
                        ..Padding::default()
                    },
                };
                for zoom in [0.0, 1.0, 2.5, 4.0] {
                    for bearing in [0.0, 35.0, 90.0, 180.0] {
                        for pitch in [0.0, 30.0, 70.0] {
                            for (x, y) in [(0.02, 0.0), (0.5, 0.35), (0.98, 1.0)] {
                                let c = Camera {
                                    center: World { x, y },
                                    zoom,
                                    bearing,
                                    pitch,
                                }
                                .sanitized(&vp, Projection::Mercator);
                                let v = View::new(c, vp, Projection::Mercator);
                                let tiles = cover(&v, &WORLD);
                                assert!(tiles.len() < 120, "{c:?}: {}", tiles.len());
                                for i in 0..=8 {
                                    for j in 0..=8 {
                                        let s = [
                                            (width - 2.0) * f64::from(i) / 8.0 + 1.0,
                                            (height - 2.0) * f64::from(j) / 8.0 + 1.0,
                                        ];
                                        let Some(l) = v.unproject_local(s) else {
                                            continue; // sky
                                        };
                                        if v.project_local(l).unwrap()[2] > v.distance * FAR {
                                            continue; // haze
                                        }
                                        assert!(
                                            tiles.iter().any(|t| {
                                                let (o, side) = local_rect(&v, *t);
                                                (0..2).all(|k| {
                                                    l[k] >= o[k] - 0.6 && l[k] <= o[k] + side + 0.6
                                                })
                                            }),
                                            "empty at {s:?}: {c:?}"
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    /// Over Kazakhstan the limits must not be felt at working zooms.
    #[test]
    fn limits_do_not_touch_ordinary_views() {
        for (zoom, pitch) in [
            (3.0, 0.0),
            (5.0, 0.0),
            (6.0, 45.0),
            (8.0, 70.0),
            (16.0, 70.0),
        ] {
            let v = view(zoom, 30.0, pitch, Projection::Mercator);
            let c = v.camera.sanitized(&v.viewport, Projection::Mercator);
            assert_eq!((c.zoom, c.pitch), (zoom, pitch));
            assert!((c.center.y - v.camera.center.y).abs() < 1e-12);
        }
    }

    #[test]
    fn data_limits_are_respected() {
        let mut c = WORLD;
        c.min = World::from_lnglat(76.0, 44.0);
        c.max = World::from_lnglat(78.0, 43.0);
        c.max_zoom = 10;
        let t = cover(&view(16.0, 0.0, 0.0, Projection::Mercator), &c);
        assert!(t.iter().all(|t| t.id.z == 10));
        // Outside the bounds only the overview of the world is asked for.
        c.max = World::from_lnglat(76.5, 43.9);
        let t = cover(&view(16.0, 0.0, 0.0, Projection::Mercator), &c);
        assert!(!t.is_empty() && t.iter().all(|t| c.source(t.id).z == WORLD_ZOOM));
    }

    #[test]
    fn gaps_are_filled_without_overlap() {
        let a = TileId { z: 3, x: 4, y: 2 };
        let want: Vec<Placement> = a.children().map(|id| Placement { id, wrap: 0 }).to_vec();
        // Nothing but a grandparent: one piece with one window.
        let g = a.parent().unwrap();
        let p = resolve(&want, |t| t == g);
        assert_eq!(p.len(), 1);
        assert_eq!((p[0].place.id, p[0].clip), (g, [0.0, 0.0, 2048.0, 2048.0]));
        // One child is ready, the rest comes from the parent.
        let p = resolve(&want, |t| t == a || t == want[1].id);
        assert_eq!(p.len(), 4);
        let area: f32 = p
            .iter()
            .filter(|p| p.place.id == a)
            .map(|p| (p.clip[2] - p.clip[0]) * (p.clip[3] - p.clip[1]))
            .sum();
        assert_eq!(area, 4096.0 * 4096.0 * 0.75);
        // Zooming out: children stand in for the missing tile.
        let up = [Placement { id: a, wrap: 0 }];
        assert_eq!(resolve(&up, |t| t.z == 4).len(), 4);
        assert!(resolve(&up, |_| false).is_empty());
    }
}
