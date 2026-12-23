//! Finding objects near a point: a grid of cells kept as one sorted list.

use geocore::{BBox, Coord};

/// Metres in a degree of latitude.
const DEGREE: f64 = 111_195.0;

/// Distance in metres, good for the few hundred metres it is used for.
pub fn metres(a: Coord, b: Coord) -> f64 {
    let mid = (a.lat_deg() + b.lat_deg()) / 2.0;
    let dx = (a.lon_deg() - b.lon_deg()) * mid.to_radians().cos();
    dx.hypot(a.lat_deg() - b.lat_deg()) * DEGREE
}

/// Box of all points within `radius` metres of `c`.
pub fn around(c: Coord, radius: f64) -> BBox {
    let dy = radius / DEGREE;
    let dx = dy / c.lat_deg().to_radians().cos().max(0.01);
    BBox {
        min: Coord::from_degrees(c.lon_deg() - dx, c.lat_deg() - dy),
        max: Coord::from_degrees(c.lon_deg() + dx, c.lat_deg() + dy),
    }
}

pub struct Grid {
    /// Side of a cell in units of a coordinate.
    side: i32,
    cells: Vec<(u64, u32)>,
}

fn key(x: i32, y: i32) -> u64 {
    // Offset binary keeps the order of negative numbers.
    let u = |v: i32| u64::from(v as u32 ^ 1 << 31);
    u(y) << 32 | u(x)
}

impl Grid {
    pub fn new(side_degrees: f64) -> Self {
        Self {
            side: (side_degrees * geocore::coord::SCALE) as i32,
            cells: Vec::new(),
        }
    }

    fn range(&self, b: &BBox) -> (i32, i32, i32, i32) {
        let q = |v: i32| v.div_euclid(self.side);
        (q(b.min.lon), q(b.min.lat), q(b.max.lon), q(b.max.lat))
    }

    /// Call [`Grid::finish`] after the last one.
    pub fn insert(&mut self, item: u32, b: &BBox) {
        let (x0, y0, x1, y1) = self.range(b);
        for y in y0..=y1 {
            for x in x0..=x1 {
                self.cells.push((key(x, y), item));
            }
        }
    }

    pub fn finish(&mut self) {
        use rayon::prelude::*;
        self.cells.par_sort_unstable();
        self.cells.shrink_to_fit();
    }

    /// Items whose cells meet the box, each once, in order.
    pub fn query(&self, b: &BBox, out: &mut Vec<u32>) {
        out.clear();
        let (x0, y0, x1, y1) = self.range(b);
        for y in y0..=y1 {
            let from = self.cells.partition_point(|c| c.0 < key(x0, y));
            let last = key(x1, y);
            out.extend(
                self.cells[from..]
                    .iter()
                    .take_while(|c| c.0 <= last)
                    .map(|c| c.1),
            );
        }
        out.sort_unstable();
        out.dedup();
    }
}

/// The inside of a country: many tests against one large outline.
pub struct Area {
    bbox: BBox,
    band: i32,
    /// Edges by band of latitude.
    bands: Vec<Vec<(Coord, Coord)>>,
}

impl Area {
    const BANDS: i32 = 4096;

    pub fn new<'a>(rings: impl IntoIterator<Item = &'a [Coord]> + Clone) -> Option<Self> {
        let bbox = BBox::of(rings.clone().into_iter().flatten().copied());
        if bbox.is_empty() {
            return None;
        }
        let height = i64::from(bbox.max.lat) - i64::from(bbox.min.lat);
        let band = (height / i64::from(Self::BANDS) + 1) as i32;
        let mut bands = vec![Vec::new(); Self::BANDS as usize + 1];
        for r in rings {
            for (i, &a) in r.iter().enumerate() {
                let b = r[(i + 1) % r.len()];
                let of = |c: Coord| {
                    ((i64::from(c.lat) - i64::from(bbox.min.lat)) / i64::from(band)) as usize
                };
                let (from, to) = (of(a).min(of(b)), of(a).max(of(b)));
                bands[from..=to].iter_mut().for_each(|l| l.push((a, b)));
            }
        }
        Some(Self { bbox, band, bands })
    }

    /// Even-odd rule, so holes are outside.
    pub fn contains(&self, p: Coord) -> bool {
        if !self.bbox.contains(p) {
            return false;
        }
        let band = (i64::from(p.lat) - i64::from(self.bbox.min.lat)) / i64::from(self.band);
        let mut inside = false;
        for (a, b) in &self.bands[band as usize] {
            if (a.lat > p.lat) != (b.lat > p.lat) {
                let f = |v: i32| i128::from(v);
                // Which side of the edge the point is on, without rounding.
                let d = (f(b.lon) - f(a.lon)) * (f(p.lat) - f(a.lat))
                    - (f(p.lon) - f(a.lon)) * (f(b.lat) - f(a.lat));
                if (d > 0) == (b.lat > a.lat) {
                    inside = !inside;
                }
            }
        }
        inside
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(lon: f64, lat: f64) -> Coord {
        Coord::from_degrees(lon, lat)
    }

    #[test]
    fn finds_everything_within_the_radius() {
        let mut g = Grid::new(0.002);
        let mut points = Vec::new();
        for i in 0..40 {
            for j in 0..40 {
                // Around the origin: cells of both signs.
                points.push(c(f64::from(i) * 0.001 - 0.02, f64::from(j) * 0.001 - 0.02));
            }
        }
        for (i, p) in points.iter().enumerate() {
            g.insert(i as u32, &BBox::of([*p]));
        }
        g.finish();
        let mut found = Vec::new();
        for (centre, radius) in [(c(0.0, 0.0), 300.0), (c(-0.0105, 0.0071), 555.0)] {
            g.query(&around(centre, radius), &mut found);
            for (i, p) in points.iter().enumerate() {
                if metres(centre, *p) <= radius {
                    assert!(found.contains(&(i as u32)), "{p:?}");
                }
            }
            assert!(found.len() < points.len() / 2);
        }
    }

    #[test]
    fn distances_agree_with_geodesy() {
        let (a, b) = (c(76.9, 43.2), c(76.902, 43.2013));
        assert!((metres(a, b) / geocore::geodesy::haversine(a, b) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn inside_of_an_area_with_a_hole() {
        let outer = [c(0.0, 0.0), c(10.0, 0.0), c(10.0, 10.0), c(0.0, 10.0)];
        let hole = [c(4.0, 4.0), c(4.0, 6.0), c(6.0, 6.0), c(6.0, 4.0)];
        let a = Area::new([&outer[..], &hole[..]]).unwrap();
        for (p, want) in [
            (c(1.0, 1.0), true),
            (c(9.99, 5.0), true),
            (c(3.9, 5.0), true),
            (c(5.0, 5.0), false),
            (c(10.1, 5.0), false),
            (c(5.0, -0.1), false),
        ] {
            assert_eq!(a.contains(p), want, "{p:?}");
        }
        assert!(Area::new([]).is_none());
    }
}
