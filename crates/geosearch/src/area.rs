//! Point-in-polygon over administrative borders. The edges of every border
//! are bucketed by latitude, so a test reads one bucket, not the whole ring.

use geocore::{BBox, Coord, Polygon};

#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
pub struct AreaHead {
    /// The document of this area (while building: index of the border).
    pub doc: u32,
    pub level: u32,
    pub min: [i32; 2],
    pub max: [i32; 2],
    /// First bucket; the bucket after the last one closes the range.
    pub first: u32,
    pub buckets: u32,
}

/// Works on built vectors and on mapped sections alike.
#[derive(Clone, Copy)]
pub struct Areas<'a> {
    pub heads: &'a [AreaHead],
    pub buckets: &'a [u32],
    pub edges: &'a [[i32; 4]],
}

#[derive(Default)]
pub struct AreaBuilder {
    pub heads: Vec<AreaHead>,
    pub buckets: Vec<u32>,
    pub edges: Vec<[i32; 4]>,
}

/// Simplification tolerance, in 1e-7 degree (about 10 m).
const TOLERANCE: f64 = 900.0;
const EDGES_PER_BUCKET: usize = 24;

impl AreaBuilder {
    pub fn add(&mut self, doc: u32, level: u32, polygons: &[Polygon]) {
        let mut b = BBox::EMPTY;
        let mut edges: Vec<[i32; 4]> = Vec::new();
        for ring in polygons
            .iter()
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
        {
            let ring = simplify_ring(ring);
            for (i, a) in ring.iter().enumerate() {
                let c = ring[(i + 1) % ring.len()];
                b.extend(*a);
                if a.lat != c.lat {
                    edges.push([a.lon, a.lat, c.lon, c.lat]);
                }
            }
        }
        if edges.is_empty() {
            return;
        }
        let n = (edges.len() / EDGES_PER_BUCKET).clamp(1, 4096);
        let mut head = AreaHead {
            doc,
            level,
            min: [b.min.lon, b.min.lat],
            max: [b.max.lon, b.max.lat],
            first: self.buckets.len() as u32,
            buckets: n as u32,
        };
        let mut rows: Vec<Vec<[i32; 4]>> = vec![Vec::new(); n];
        for e in edges {
            let (lo, hi) = (head.bucket(e[1].min(e[3])), head.bucket(e[1].max(e[3])));
            rows[lo..=hi].iter_mut().for_each(|r| r.push(e));
        }
        for r in rows {
            self.buckets.push(self.edges.len() as u32);
            self.edges.extend(r);
        }
        self.buckets.push(self.edges.len() as u32);
        head.first = (self.buckets.len() - n - 1) as u32;
        self.heads.push(head);
    }

    pub fn view(&self) -> Areas<'_> {
        Areas {
            heads: &self.heads,
            buckets: &self.buckets,
            edges: &self.edges,
        }
    }
}

impl AreaHead {
    fn bucket(&self, lat: i32) -> usize {
        let height = i64::from(self.max[1]) - i64::from(self.min[1]) + 1;
        let n = i64::from(self.buckets);
        let i = (i64::from(lat) - i64::from(self.min[1])) * n / height.max(1);
        i.clamp(0, (n - 1).max(0)) as usize
    }

    pub fn bbox(&self) -> BBox {
        BBox {
            min: Coord::new(self.min[0], self.min[1]),
            max: Coord::new(self.max[0], self.max[1]),
        }
    }
}

impl<'a> Areas<'a> {
    pub fn contains(&self, h: &AreaHead, p: Coord) -> bool {
        if !h.bbox().contains(p) || h.buckets == 0 {
            return false;
        }
        let at = h.first as usize + h.bucket(p.lat);
        let (Some(&a), Some(&b)) = (self.buckets.get(at), self.buckets.get(at + 1)) else {
            return false;
        };
        let edges = self.edges.get(a as usize..b as usize).unwrap_or(&[]);
        let mut inside = false;
        for &[x1, y1, x2, y2] in edges {
            if (y1 > p.lat) != (y2 > p.lat) {
                // Exact: the products stay below 2^66.
                let (dx, dy) = (
                    i128::from(x2) - i128::from(x1),
                    i128::from(y2) - i128::from(y1),
                );
                let left = (i128::from(p.lon) - i128::from(x1)) * dy;
                let right = dx * (i128::from(p.lat) - i128::from(y1));
                if (left < right) == (dy > 0) {
                    inside = !inside;
                }
            }
        }
        inside
    }

    /// All areas around a point.
    pub fn at(self, p: Coord) -> impl Iterator<Item = &'a AreaHead> {
        self.heads.iter().filter(move |h| self.contains(h, p))
    }
}

/// The border of a district, a town or a region, by which an object is in it.
pub struct Border<'a> {
    areas: Areas<'a>,
    heads: Vec<&'a AreaHead>,
}

impl<'a> Border<'a> {
    pub(crate) fn new(areas: Areas<'a>, heads: Vec<&'a AreaHead>) -> Option<Self> {
        (!heads.is_empty()).then_some(Self { areas, heads })
    }

    pub fn bbox(&self) -> BBox {
        let mut b = BBox::EMPTY;
        self.heads.iter().for_each(|h| b.union(&h.bbox()));
        b
    }

    pub fn contains(&self, p: Coord) -> bool {
        self.heads.iter().any(|h| self.areas.contains(h, p))
    }
}

/// Douglas-Peucker on a ring split at its two extreme points, so the same
/// shape does not depend on where the ring starts.
fn simplify_ring(ring: &[Coord]) -> Vec<Coord> {
    let mut r: Vec<Coord> = ring.to_vec();
    r.dedup();
    while r.len() > 1 && r.first() == r.last() {
        r.pop();
    }
    if r.len() < 8 {
        return r;
    }
    let lo = (0..r.len()).min_by_key(|&i| r[i]).unwrap_or(0);
    r.rotate_left(lo);
    let hi = (0..r.len()).max_by_key(|&i| r[i]).unwrap_or(0);
    r.push(r[0]);
    let mut out = simplify(&r[..=hi], TOLERANCE);
    out.pop();
    out.extend(simplify(&r[hi..], TOLERANCE));
    out.pop();
    out
}

/// Douglas-Peucker with the longitude scaled to the latitude of the line.
pub fn simplify(line: &[Coord], tolerance: f64) -> Vec<Coord> {
    if line.len() < 3 {
        return line.to_vec();
    }
    let k = line[0].lat_deg().to_radians().cos();
    let xy = |c: Coord| (f64::from(c.lon) * k, f64::from(c.lat));
    let mut keep = vec![false; line.len()];
    keep[0] = true;
    keep[line.len() - 1] = true;
    let mut stack = vec![(0, line.len() - 1)];
    while let Some((a, b)) = stack.pop() {
        let (pa, pb) = (xy(line[a]), xy(line[b]));
        let far = (a + 1..b)
            .map(|i| (point_segment(xy(line[i]), pa, pb).0, i))
            .max_by(|x, y| x.0.total_cmp(&y.0));
        if let Some((d, i)) = far
            && d > tolerance
        {
            keep[i] = true;
            stack.push((a, i));
            stack.push((i, b));
        }
    }
    line.iter()
        .zip(keep)
        .filter_map(|(c, k)| k.then_some(*c))
        .collect()
}

/// Distance from a point to a segment on the plane, and the closest point.
pub fn point_segment(p: (f64, f64), a: (f64, f64), b: (f64, f64)) -> (f64, (f64, f64)) {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let c = (a.0 + t * dx, a.1 + t * dy);
    ((p.0 - c.0).hypot(p.1 - c.1), c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_plain_ray_casting() {
        // A star with a hole, enough edges for several buckets.
        let c = |r: f64, a: f64| Coord::from_degrees(70.0 + r * a.cos(), 45.0 + r * a.sin());
        let n = 400;
        let ring = |scale: f64| -> Vec<Coord> {
            (0..n)
                .map(|i| {
                    let r = if i % 2 == 0 { 1.0 } else { 0.7 };
                    c(
                        r * scale,
                        f64::from(i) / f64::from(n) * std::f64::consts::TAU,
                    )
                })
                .collect()
        };
        let mut b = AreaBuilder::default();
        let poly = Polygon {
            outer: ring(1.0),
            holes: vec![ring(0.3)],
        };
        b.add(9, 4, &[poly]);
        assert!(b.heads[0].buckets > 4);
        let v = b.view();
        for i in 0..200 {
            let a = f64::from(i) * 0.7;
            assert_eq!(v.at(c(0.5, a)).count(), 1);
            assert_eq!(v.at(c(0.1, a)).count(), 0);
            assert_eq!(v.at(c(1.1, a)).count(), 0);
        }
    }

    #[test]
    fn simplification_keeps_the_shape() {
        let line: Vec<_> = (0..100)
            .map(|i| Coord::new(i * 10_000, if i == 50 { 100_000 } else { i % 2 }))
            .collect();
        let s = simplify(&line, 900.0);
        assert!(s.len() < 10 && s.contains(&line[50]), "{}", s.len());
        assert_eq!((s[0], s[s.len() - 1]), (line[0], line[99]));
    }
}
