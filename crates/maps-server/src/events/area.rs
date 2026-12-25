//! Whether something is in an area or near an object.

use crate::geojson::Shaped;
use dataengine::Shape;
use geocore::Coord;
use geocore::geodesy::haversine;

type Point = [f64; 2];

/// West, south, east, north.
pub fn bounds(s: &Shape) -> [f64; 4] {
    let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
    each(s, &mut |p| {
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    });
    b
}

fn each(s: &Shape, f: &mut dyn FnMut(Point)) {
    match s {
        Shape::Point(p) => f(*p),
        Shape::LineString(l) => l.iter().for_each(|p| f(*p)),
        Shape::MultiLineString(l) | Shape::Polygon(l) => l.iter().flatten().for_each(|p| f(*p)),
        Shape::MultiPolygon(l) => l.iter().flatten().flatten().for_each(|p| f(*p)),
    }
}

pub fn kilometres(a: Point, b: Point) -> f64 {
    let at = |p: Point| Coord::from_degrees(p[0], p[1]);
    haversine(at(a), at(b)) / 1000.0
}

/// Even-odd over all rings, so that holes are outside.
pub fn inside(p: Point, rings: &[Vec<Point>]) -> bool {
    let mut odd = false;
    for r in rings {
        let mut last = match r.last() {
            Some(l) => *l,
            None => continue,
        };
        for &q in r {
            if (q[1] > p[1]) != (last[1] > p[1]) {
                let x = (last[0] - q[0]) * (p[1] - q[1]) / (last[1] - q[1]) + q[0];
                odd ^= p[0] < x;
            }
            last = q;
        }
    }
    odd
}

/// To the nearest point of a line. On a plane around `p`: exact enough for
/// the distances that are asked for, some hundred kilometres.
fn to_line(p: Point, line: &[Point], closed: bool) -> f64 {
    let scale = p[1].to_radians().cos().max(1e-6);
    let flat = |q: &Point| {
        let mut dx = q[0] - p[0];
        if dx.abs() > 180.0 {
            dx -= 360.0 * dx.signum();
        }
        [dx * scale, q[1] - p[1]]
    };
    let mut best = f64::MAX;
    let mut last = match (closed, line) {
        (_, []) => return best,
        (true, l) => flat(&l[l.len() - 1]),
        (false, l) => flat(&l[0]),
    };
    for q in line {
        let q = flat(q);
        let d = [q[0] - last[0], q[1] - last[1]];
        let len = d[0] * d[0] + d[1] * d[1];
        let t = if len > 0.0 {
            (-(last[0] * d[0] + last[1] * d[1]) / len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let near = [last[0] + t * d[0], last[1] + t * d[1]];
        best = best.min(near[0].hypot(near[1]));
        last = q;
    }
    best.to_radians() * 6371.0088
}

/// Kilometres from a point to an object; 0 inside of an area.
pub fn distance(p: Point, s: &Shape) -> f64 {
    let lines = |l: &[Vec<Point>], closed| {
        let all = l.iter().map(|l| to_line(p, l, closed));
        all.fold(f64::MAX, f64::min)
    };
    let polygon = |r: &[Vec<Point>]| if inside(p, r) { 0.0 } else { lines(r, true) };
    match s {
        Shape::Point(q) => kilometres(p, *q),
        Shape::LineString(l) => to_line(p, l, false),
        Shape::MultiLineString(l) => lines(l, false),
        Shape::Polygon(r) => polygon(r),
        Shape::MultiPolygon(all) => all.iter().map(|r| polygon(r)).fold(f64::MAX, f64::min),
    }
}

/// An event may be a line or an area: then its vertices and the mark count,
/// and whether the point is inside of it.
pub fn between(position: Point, event: Option<&Shape>, s: &Shape) -> f64 {
    let mut best = distance(position, s);
    if let Some(e) = event {
        each(e, &mut |p| best = best.min(distance(p, s)));
        each(s, &mut |p| best = best.min(distance(p, e)));
    }
    best
}

/// The box around an object with a margin in kilometres; everything when it
/// comes near a pole or the 180th meridian.
pub fn reach(b: [f64; 4], km: f64) -> [f64; 4] {
    let dy = km / 111.0;
    let highest = (b[1].abs().max(b[3].abs()) + dy).min(90.0);
    let dx = dy / highest.to_radians().cos().max(1e-6);
    let out = [b[0] - dx, b[1] - dy, b[2] + dx, b[3] + dy];
    if out[0] < -180.0 || out[2] > 180.0 || highest > 85.0 {
        [-180.0, -90.0, 180.0, 90.0]
    } else {
        out
    }
}

/// So many edges are looked at together.
const EDGES: usize = 64;

/// A part of a line or a ring.
pub struct Piece {
    points: Vec<Point>,
    /// South and north.
    lat: [f64; 2],
    /// Outside of it nothing is near.
    reach: [f64; 4],
}

/// An object cut into pieces: a border of 300 000 vertices is asked about ten
/// thousand events. Says the same as [`between`].
pub enum Pieces {
    Point(Shape),
    Lines(Vec<Piece>),
    /// Of every polygon all rings.
    Areas(Vec<Vec<Piece>>),
}

fn holds(b: &[f64; 4], p: Point) -> bool {
    b[0] <= p[0] && p[0] <= b[2] && b[1] <= p[1] && p[1] <= b[3]
}

impl Pieces {
    fn new(s: Shape, km: f64) -> Self {
        let cut = |lines: Vec<Vec<Point>>, closed: bool| {
            let mut out = Vec::new();
            for mut l in lines {
                if closed && let Some(p) = l.first().copied() {
                    l.push(p);
                }
                let mut from = 0;
                while from < l.len() {
                    // The next piece begins where this one ends.
                    let to = (from + EDGES + 1).min(l.len());
                    let points = l[from..to].to_vec();
                    let shape = Shape::LineString(points.clone());
                    let b = bounds(&shape);
                    out.push(Piece {
                        points,
                        lat: [b[1], b[3]],
                        reach: reach(b, km),
                    });
                    if to == l.len() {
                        break;
                    }
                    from = to - 1;
                }
            }
            out
        };
        match s {
            Shape::Point(_) => Self::Point(s),
            Shape::LineString(l) => Self::Lines(cut(vec![l], false)),
            Shape::MultiLineString(l) => Self::Lines(cut(l, false)),
            Shape::Polygon(r) => Self::Areas(vec![cut(r, true)]),
            Shape::MultiPolygon(all) => {
                Self::Areas(all.into_iter().map(|r| cut(r, true)).collect())
            }
        }
    }

    fn all(&self) -> impl Iterator<Item = &Piece> {
        let (lines, areas) = match self {
            Self::Point(_) => (&[][..], &[][..]),
            Self::Lines(l) => (&l[..], &[][..]),
            Self::Areas(a) => (&[][..], &a[..]),
        };
        lines.iter().chain(areas.iter().flatten())
    }

    fn near(&self, p: Point, km: f64) -> bool {
        if let Self::Point(s) = self {
            return distance(p, s) <= km;
        }
        if let Self::Areas(all) = self {
            let inside = |rings: &Vec<Piece>| {
                let mut odd = false;
                for r in rings {
                    if r.lat[0] <= p[1] && p[1] <= r.lat[1] {
                        odd ^= crosses(p, &r.points);
                    }
                }
                odd
            };
            if all.iter().any(inside) {
                return true;
            }
        }
        self.all()
            .any(|r| holds(&r.reach, p) && to_line(p, &r.points, false) <= km)
    }

    /// `event` with its box.
    fn within(&self, position: Point, event: Option<(&Shape, [f64; 4])>, km: f64) -> bool {
        if self.near(position, km) {
            return true;
        }
        let Some((e, b)) = event else { return false };
        let mut found = false;
        each(e, &mut |p| found = found || self.near(p, km));
        if found {
            return true;
        }
        if let Self::Point(Shape::Point(p)) = self {
            return distance(*p, e) <= km;
        }
        let touch = |r: &Piece| {
            r.reach[0] <= b[2] && b[0] <= r.reach[2] && r.reach[1] <= b[3] && b[1] <= r.reach[3]
        };
        self.all()
            .filter(|r| touch(r))
            .any(|r| r.points.iter().any(|p| distance(*p, e) <= km))
    }
}

/// Whether a ray to the east crosses the line an odd number of times.
fn crosses(p: Point, line: &[Point]) -> bool {
    let mut odd = false;
    for w in line.windows(2) {
        let (last, q) = (w[0], w[1]);
        if (q[1] > p[1]) != (last[1] > p[1]) {
            let x = (last[0] - q[0]) * (p[1] - q[1]) / (last[1] - q[1]) + q[0];
            odd ^= p[0] < x;
        }
    }
    odd
}

/// Where a rule looks, ready for many questions.
pub enum Region {
    Everywhere,
    Near {
        km: f64,
        /// With the boxes outside of which it cannot be near.
        shapes: Vec<([f64; 4], Pieces)>,
    },
}

impl Region {
    pub fn polygon(ring: &[Point]) -> Self {
        let s = Shape::Polygon(vec![ring.to_vec()]);
        Self::Near {
            km: 0.0,
            shapes: vec![(bounds(&s), Pieces::new(s, 0.0))],
        }
    }

    pub fn near(shapes: Vec<Shaped>, km: f64) -> Self {
        let shapes = shapes
            .into_iter()
            .map(|s| (reach(bounds(&s.shape), km), Pieces::new(s.shape, km)));
        Self::Near {
            km,
            shapes: shapes.collect(),
        }
    }

    pub fn has(&self, position: Point, event: Option<&Shape>) -> bool {
        let Self::Near { km, shapes } = self else {
            return true;
        };
        let e = event.map_or([position[0], position[1], position[0], position[1]], bounds);
        shapes.iter().any(|(b, s)| {
            b[0] <= e[2]
                && e[0] <= b[2]
                && b[1] <= e[3]
                && e[1] <= b[3]
                && s.within(position, event.map(|s| (s, e)), *km)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x: f64, y: f64, r: f64) -> Vec<Point> {
        vec![
            [x - r, y - r],
            [x + r, y - r],
            [x + r, y + r],
            [x - r, y + r],
        ]
    }

    #[test]
    fn points_and_areas() {
        let hole = vec![square(76.0, 43.0, 1.0), square(76.0, 43.0, 0.5)];
        assert!(inside([76.8, 43.0], &hole));
        assert!(!inside([76.0, 43.0], &hole) && !inside([78.0, 43.0], &hole));
        // A ring may repeat its first point or not.
        let mut closed = square(0.0, 0.0, 1.0);
        closed.push(closed[0]);
        assert!(inside([0.5, 0.5], &[closed.clone()]));
        assert_eq!(distance([0.0, 0.0], &Shape::Polygon(vec![closed])), 0.0);
        // Half a degree of latitude.
        let d = distance([76.0, 43.0], &Shape::Polygon(hole));
        assert!((40.0..41.0).contains(&d), "{d}");
        assert!(!inside([0.0, 0.0], &[]) && !inside([0.0, 0.0], &[vec![]]));
    }

    #[test]
    fn distance_to_a_line_is_not_that_to_its_ends() {
        let l = Shape::LineString(vec![[70.0, 50.0], [80.0, 50.0]]);
        let d = distance([75.0, 50.1], &l);
        assert!((11.0..11.3).contains(&d), "{d}");
        let far = distance([69.0, 50.0], &l);
        assert!((71.0..72.0).contains(&far), "{far}");
        assert!(distance([1.0, 1.0], &Shape::LineString(vec![])) > 1e9);
        // Across the 180th meridian.
        let l = Shape::LineString(vec![[179.9, 0.0], [179.9, 1.0]]);
        let d = distance([-179.9, 0.5], &l);
        assert!((22.0..22.5).contains(&d), "{d}");
    }

    #[test]
    fn pieces_say_the_same_as_the_whole() {
        // A border with bays and a hole, and an event at every place around.
        let ring = |n: usize, r: f64, x: f64| -> Vec<Point> {
            let at = |i| {
                let a = i as f64 / n as f64 * std::f64::consts::TAU;
                let r = r * (1.0 + 0.3 * (a * 17.0).sin());
                [x + r * a.cos(), 48.0 + r * a.sin()]
            };
            (0..n).map(at).collect()
        };
        let area = vec![ring(3000, 4.0, 67.0), ring(500, 1.0, 67.0)];
        let shapes = [
            Shape::MultiPolygon(vec![area.clone(), vec![ring(200, 1.0, 75.0)]]),
            Shape::Polygon(area),
            Shape::LineString(ring(1000, 3.0, 67.0)),
            Shape::LineString(ring(1000, 3.0, 179.0)),
            Shape::Point([67.0, 48.0]),
        ];
        let (mut near, mut far) = (0, 0);
        for s in shapes {
            for km in [0.0, 25.0, 300.0] {
                let one = Shaped {
                    index: 0,
                    name: None,
                    shape: s.clone(),
                };
                let r = Region::near(vec![one], km);
                for i in 0..400 {
                    let p = [60.0 + (i % 20) as f64 * 0.91, 41.0 + (i / 20) as f64 * 0.73];
                    let e = Shape::Polygon(vec![square(p[0], p[1], 0.4)]);
                    for e in [None, Some(&e)] {
                        let is = between(p, e, &s) <= km;
                        assert_eq!(r.has(p, e), is, "{p:?} {km} {}", e.is_some());
                        *(if is { &mut near } else { &mut far }) += 1;
                    }
                }
            }
        }
        assert!(near > 1000 && far > 1000, "{near} {far}");
    }

    #[test]
    fn regions() {
        let r = Region::polygon(&square(76.0, 43.0, 1.0));
        assert!(r.has([76.5, 43.5], None) && !r.has([77.5, 43.5], None));
        // An area around the whole polygon, and one that touches a corner.
        for (x, half, yes) in [(76.0, 5.0, true), (77.5, 0.7, true), (79.0, 0.5, false)] {
            let e = Shape::Polygon(vec![square(x, 43.0, half)]);
            assert_eq!(r.has([x, 43.0], Some(&e)), yes, "{x}");
        }
        let one = |shape| Shaped {
            index: 0,
            name: None,
            shape,
        };
        let r = Region::near(vec![one(Shape::Point([76.0, 43.0]))], 50.0);
        assert!(r.has([76.5, 43.0], None) && !r.has([76.7, 43.0], None));
        let r = Region::near(vec![one(Shape::Point([179.9, 0.0]))], 50.0);
        assert!(r.has([-179.9, 0.0], None));
        assert!(!Region::near(vec![], 50.0).has([0.0, 0.0], None));
        assert!(Region::Everywhere.has([0.0, 0.0], None));
    }
}
