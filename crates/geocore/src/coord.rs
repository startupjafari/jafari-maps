//! Exact geographic coordinates.

/// Units per degree. OSM itself stores 1e-7 degrees, so its geometry is kept
/// without any loss (about 1.1 cm at the equator).
pub const SCALE: f64 = 1e7;

/// WGS84 position in 1e-7 degrees.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Coord {
    pub lon: i32,
    pub lat: i32,
}

impl Coord {
    pub const fn new(lon: i32, lat: i32) -> Self {
        Self { lon, lat }
    }

    /// Rounds to the nearest unit; values outside the valid range are clamped.
    pub fn from_degrees(lon: f64, lat: f64) -> Self {
        Self {
            lon: (lon.clamp(-180.0, 180.0) * SCALE).round() as i32,
            lat: (lat.clamp(-90.0, 90.0) * SCALE).round() as i32,
        }
    }

    pub fn lon_deg(self) -> f64 {
        f64::from(self.lon) / SCALE
    }

    pub fn lat_deg(self) -> f64 {
        f64::from(self.lat) / SCALE
    }
}

/// Inclusive bounding box. It never crosses the antimeridian: callers split.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BBox {
    pub min: Coord,
    pub max: Coord,
}

impl BBox {
    /// The identity for [`BBox::extend`]: contains nothing.
    pub const EMPTY: Self = Self {
        min: Coord::new(i32::MAX, i32::MAX),
        max: Coord::new(i32::MIN, i32::MIN),
    };

    pub fn is_empty(&self) -> bool {
        self.min.lon > self.max.lon || self.min.lat > self.max.lat
    }

    pub fn of(points: impl IntoIterator<Item = Coord>) -> Self {
        let mut b = Self::EMPTY;
        for p in points {
            b.extend(p);
        }
        b
    }

    pub fn extend(&mut self, p: Coord) {
        self.min.lon = self.min.lon.min(p.lon);
        self.min.lat = self.min.lat.min(p.lat);
        self.max.lon = self.max.lon.max(p.lon);
        self.max.lat = self.max.lat.max(p.lat);
    }

    pub fn union(&mut self, o: &Self) {
        if !o.is_empty() {
            self.extend(o.min);
            self.extend(o.max);
        }
    }

    pub fn intersects(&self, o: &Self) -> bool {
        self.min.lon <= o.max.lon
            && o.min.lon <= self.max.lon
            && self.min.lat <= o.max.lat
            && o.min.lat <= self.max.lat
    }

    pub fn contains(&self, p: Coord) -> bool {
        (self.min.lon..=self.max.lon).contains(&p.lon)
            && (self.min.lat..=self.max.lat).contains(&p.lat)
    }

    pub fn center(&self) -> Coord {
        let mid = |a: i32, b: i32| ((i64::from(a) + i64::from(b)) / 2) as i32;
        Coord::new(
            mid(self.min.lon, self.max.lon),
            mid(self.min.lat, self.max.lat),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn degrees_round_trip_exactly() {
        for v in [-1_800_000_000, -1, 0, 1, 769_286_123, 1_800_000_000] {
            let c = Coord::new(v, v / 2);
            assert_eq!(Coord::from_degrees(c.lon_deg(), c.lat_deg()), c);
        }
    }

    #[test]
    fn empty_box_is_identity() {
        let mut b = BBox::EMPTY;
        assert!(b.is_empty());
        b.union(&BBox::EMPTY);
        assert!(b.is_empty());
        b.extend(Coord::new(5, 6));
        assert_eq!((b.min, b.max), (Coord::new(5, 6), Coord::new(5, 6)));
        assert!(!b.intersects(&BBox::EMPTY));
    }
}
