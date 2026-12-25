//! Finding the road next to a point.

use crate::cancel::Cancel;
use crate::format::{TREE, View, tree_levels};
use crate::query::Halt;
use geocore::{Coord, geodesy};
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::BinaryHeap;

/// A point moved to the nearest place of a road segment.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Snap {
    pub segment: u32,
    /// Share of the segment length before the point, along its geometry.
    pub share: f64,
    /// The point lies between the vertices `vertex` and `vertex + 1`.
    pub vertex: usize,
    pub position: [f64; 2],
    /// Metres from the requested point.
    pub distance: f64,
}

/// Flat coordinates in metres around a point; exact enough for the few
/// kilometres within which roads are looked up.
struct Plane {
    origin: Coord,
    x: f64,
    y: f64,
}

impl Plane {
    fn new(origin: Coord) -> Self {
        let y = geodesy::EARTH_RADIUS.to_radians() / geocore::coord::SCALE;
        Self {
            origin,
            x: y * origin.lat_deg().to_radians().cos(),
            y,
        }
    }

    fn at(&self, lon: i32, lat: i32) -> [f64; 2] {
        [
            (f64::from(lon) - f64::from(self.origin.lon)) * self.x,
            (f64::from(lat) - f64::from(self.origin.lat)) * self.y,
        ]
    }

    fn to_box(&self, b: &[i32; 4]) -> f64 {
        let (lo, hi) = (self.at(b[0], b[1]), self.at(b[2], b[3]));
        let gap = |lo: f64, hi: f64| lo.max(-hi).max(0.0);
        gap(lo[0], hi[0]).hypot(gap(lo[1], hi[1]))
    }
}

#[derive(PartialEq, PartialOrd)]
struct Metres(f64);
impl Eq for Metres {}
#[allow(clippy::derive_ord_xor_partial_ord)]
impl Ord for Metres {
    fn cmp(&self, o: &Self) -> std::cmp::Ordering {
        self.0.total_cmp(&o.0)
    }
}

/// The nearest segment accepted by `allowed`, at most `limit` metres away.
pub fn nearest(
    v: &View,
    p: Coord,
    limit: f64,
    cancel: &Cancel,
    allowed: impl Fn(u32) -> bool,
) -> Result<Option<Snap>, Halt> {
    let plane = Plane::new(p);
    let levels = tree_levels(v.segs.len());
    let mut starts = Vec::with_capacity(levels.len());
    let mut sum = 0;
    for n in &levels {
        starts.push(sum);
        sum += n;
    }
    let mut best: Option<Snap> = None;
    let mut line = Vec::new();
    let mut queue = BinaryHeap::new();
    let mut steps = 0u32;
    queue.push((Reverse(Metres(0.0)), levels.len() - 1, 0usize));
    while let Some((Reverse(Metres(d)), level, i)) = queue.pop() {
        if d > best.as_ref().map_or(limit, |b| b.distance) {
            break;
        }
        steps += 1;
        if steps.is_multiple_of(32) && cancel.is_cancelled() {
            return Err(Halt::Stopped);
        }
        if level == 0 {
            for s in i * TREE..((i + 1) * TREE).min(v.segs.len()) {
                if !allowed(s as u32) {
                    continue;
                }
                v.points(s as u32, &mut line)?;
                let found = project(&plane, &line);
                if found.2 <= best.as_ref().map_or(limit, |b| b.distance) {
                    let (vertex, t, distance) = found;
                    best = Some(place(s as u32, &line, vertex, t, distance));
                }
            }
        } else {
            for c in i * TREE..((i + 1) * TREE).min(levels[level - 1]) {
                let Some(b) = v.tree_box(starts[level - 1] + c) else {
                    continue;
                };
                let d = plane.to_box(&b);
                if d <= best.as_ref().map_or(limit, |b| b.distance) {
                    queue.push((Reverse(Metres(d)), level - 1, c));
                }
            }
        }
    }
    Ok(best)
}

/// The place of a line that is nearest to a point.
pub fn on_line(segment: u32, line: &[Coord], p: Coord) -> Snap {
    let (vertex, t, distance) = project(&Plane::new(p), line);
    place(segment, line, vertex, t, distance)
}

/// Nearest place on a line: edge, position on the edge, distance.
fn project(plane: &Plane, line: &[Coord]) -> (usize, f64, f64) {
    let mut best = (0, 0.0, f64::INFINITY);
    for (i, w) in line.windows(2).enumerate() {
        let (a, b) = (plane.at(w[0].lon, w[0].lat), plane.at(w[1].lon, w[1].lat));
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len2 = dx * dx + dy * dy;
        let t = if len2 > 0.0 {
            (-(a[0] * dx + a[1] * dy) / len2).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let d = (a[0] + t * dx).hypot(a[1] + t * dy);
        if d < best.2 {
            best = (i, t, d);
        }
    }
    best
}

fn place(segment: u32, line: &[Coord], vertex: usize, t: f64, distance: f64) -> Snap {
    let (a, b) = (line[vertex], line[vertex + 1]);
    let before = geodesy::length(&line[..=vertex]) + t * geodesy::distance(a, b);
    let total = geodesy::length(line);
    let mix = |a: f64, b: f64| a + (b - a) * t;
    Snap {
        segment,
        share: if total > 0.0 {
            (before / total).clamp(0.0, 1.0)
        } else {
            0.0
        },
        vertex,
        position: [mix(a.lon_deg(), b.lon_deg()), mix(a.lat_deg(), b.lat_deg())],
        distance,
    }
}
