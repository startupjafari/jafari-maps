//! Web Mercator projection on a 32-bit integer world, and tile addressing.

use crate::{BBox, Coord, hilbert};
use std::f64::consts::PI;

/// Latitude where the square Mercator world ends.
pub const MAX_LAT: f64 = 85.051_128_779_806_59;
pub const MAX_ZOOM: u8 = 24;
const WORLD: f64 = 4_294_967_296.0;

/// Position in the square world: (0,0) is north-west, 2^32 is one turn.
/// One unit is under 1 cm at the equator.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct WorldPoint {
    pub x: u32,
    pub y: u32,
}

impl WorldPoint {
    pub fn from_coord(c: Coord) -> Self {
        let (x, y) = project(c.lon_deg(), c.lat_deg());
        let q = |v: f64| (v * WORLD).round().clamp(0.0, WORLD - 1.0) as u32;
        Self { x: q(x), y: q(y) }
    }

    pub fn to_coord(self) -> Coord {
        let (lon, lat) = unproject(f64::from(self.x) / WORLD, f64::from(self.y) / WORLD);
        Coord::from_degrees(lon, lat)
    }
}

/// Degrees to the unit square, north up at y = 0. Latitude is clamped.
pub fn project(lon: f64, lat: f64) -> (f64, f64) {
    let lat = lat.clamp(-MAX_LAT, MAX_LAT).to_radians();
    (
        lon / 360.0 + 0.5,
        0.5 - ((PI / 4.0 + lat / 2.0).tan().ln()) / (2.0 * PI),
    )
}

/// Inverse of [`project`].
pub fn unproject(x: f64, y: f64) -> (f64, f64) {
    (
        (x - 0.5) * 360.0,
        (PI * (1.0 - 2.0 * y)).sinh().atan().to_degrees(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

impl TileId {
    pub fn new(z: u8, x: u32, y: u32) -> Option<Self> {
        (z <= MAX_ZOOM && x >> z == 0 && y >> z == 0).then_some(Self { z, x, y })
    }

    pub fn containing(p: WorldPoint, z: u8) -> Self {
        let s = 32 - u32::from(z);
        let cut = |v: u32| (u64::from(v) >> s) as u32;
        Self {
            z,
            x: cut(p.x),
            y: cut(p.y),
        }
    }

    pub fn parent(self) -> Option<Self> {
        (self.z > 0).then(|| Self {
            z: self.z - 1,
            x: self.x / 2,
            y: self.y / 2,
        })
    }

    pub fn children(self) -> [Self; 4] {
        [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| Self {
            z: self.z + 1,
            x: self.x * 2 + dx,
            y: self.y * 2 + dy,
        })
    }

    /// Dense key, unique across zooms and ordered by (zoom, Hilbert curve):
    /// the number of tiles in all lower zooms plus the curve position.
    pub fn key(self) -> u64 {
        ((1u64 << (2 * u32::from(self.z))) - 1) / 3
            + hilbert::encode(u32::from(self.z), self.x, self.y)
    }

    pub fn from_key(key: u64) -> Option<Self> {
        let (mut z, mut base) = (0u8, 0u64);
        while z <= MAX_ZOOM {
            let count = 1u64 << (2 * u32::from(z));
            if key < base + count {
                let (x, y) = hilbert::decode(u32::from(z), key - base);
                return Some(Self { z, x, y });
            }
            base += count;
            z += 1;
        }
        None
    }

    /// North-west corner and side length in world units.
    pub fn origin(self) -> (u64, u64, u64) {
        let s = 32 - u32::from(self.z);
        (u64::from(self.x) << s, u64::from(self.y) << s, 1u64 << s)
    }

    pub fn bbox(self) -> BBox {
        let n = f64::from(1u32 << self.z);
        let (w, no) = unproject(f64::from(self.x) / n, f64::from(self.y) / n);
        let (e, so) = unproject(f64::from(self.x + 1) / n, f64::from(self.y + 1) / n);
        BBox {
            min: Coord::from_degrees(w, so),
            max: Coord::from_degrees(e, no),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_error_stays_within_a_few_centimetres() {
        for (lon, lat) in [
            (76.9286, 43.2567),
            (-179.99, 84.9),
            (0.0, 0.0),
            (71.43, -51.13),
        ] {
            let c = Coord::from_degrees(lon, lat);
            let r = WorldPoint::from_coord(c).to_coord();
            assert!(
                (c.lon - r.lon).abs() <= 1 && (c.lat - r.lat).abs() <= 1,
                "{c:?} {r:?}"
            );
        }
    }

    #[test]
    fn known_tile() {
        // Almaty in the common XYZ scheme.
        let p = WorldPoint::from_coord(Coord::from_degrees(76.9286, 43.2567));
        assert_eq!(
            TileId::containing(p, 10),
            TileId {
                z: 10,
                x: 730,
                y: 375
            }
        );
        assert_eq!(TileId::containing(p, 0), TileId { z: 0, x: 0, y: 0 });
    }

    #[test]
    fn keys_are_dense_and_reversible() {
        for key in 0..5000 {
            assert_eq!(TileId::from_key(key).unwrap().key(), key);
        }
        let t = TileId::new(24, (1 << 24) - 1, 12345).unwrap();
        assert_eq!(TileId::from_key(t.key()), Some(t));
        assert_eq!(TileId::new(3, 8, 0), None);
    }
}
