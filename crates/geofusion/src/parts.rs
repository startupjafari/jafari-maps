//! Dividing a large country, so that only a part of it is in memory while
//! sources are compared.

use crate::grid::around;
use geocore::{BBox, Coord};

/// Objects of a part. Four million, a whole Kazakhstan with every building,
/// take 1.7 GB.
pub const LIMIT: u64 = 5_000_000;
/// Objects are looked for this far across the edge of a part, metres: more
/// than the farthest search, that for airports.
const MARGIN: f64 = 4000.0;

/// A rectangle without its upper and right edges: every point lies in one part.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    min: Coord,
    max: Coord,
    /// The latitude of the data that is nearest to a pole.
    far: i32,
}

impl Part {
    fn world(far: i32) -> Self {
        Self {
            min: Coord::new(i32::MIN, i32::MIN),
            max: Coord::new(i32::MAX, i32::MAX),
            far,
        }
    }

    pub fn owns(&self, b: &BBox) -> bool {
        let c = b.center();
        c.lon >= self.min.lon
            && c.lat >= self.min.lat
            && c.lon < self.max.lon
            && c.lat < self.max.lat
    }

    /// The margin in degrees of longitude and of latitude. The former are
    /// shortest at the latitude nearest to a pole, so that one is taken.
    fn margin(&self) -> (i64, i64) {
        let b = around(Coord::new(0, self.far), MARGIN);
        (
            i64::from(b.max.lon),
            i64::from(b.max.lat) - i64::from(self.far),
        )
    }

    /// The part with everything that its objects are compared with.
    pub fn with_margin(&self) -> BBox {
        let (x, y) = self.margin();
        let grow = |v: i32, by: i64| {
            let v = i64::from(v) + by;
            v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
        };
        BBox {
            min: Coord::new(grow(self.min.lon, -x), grow(self.min.lat, -y)),
            max: Coord::new(grow(self.max.lon, x), grow(self.max.lat, y)),
        }
    }

    /// Is it so far inside that no other part can see it?
    pub fn is_deep(&self, c: Coord) -> bool {
        let (x, y) = self.margin();
        let inside = |v: i32, min: i32, max: i32, by: i64| {
            let v = i64::from(v);
            v - by > i64::from(min) && v + by < i64::from(max)
        };
        inside(c.lon, self.min.lon, self.max.lon, x) && inside(c.lat, self.min.lat, self.max.lat, y)
    }
}

/// Blocks are given by their centres, and their objects lie around: degrees.
const BLOCK: i32 = 20_000_000;
const POLE: i32 = 890_000_000;

/// Divides the world so that no part holds more than `limit` objects, given
/// as blocks: their centres and how many objects each has.
pub fn divide(blocks: &[(Coord, u64)], limit: u64) -> Vec<Part> {
    let mut out = Vec::new();
    let far = blocks.iter().map(|b| b.0.lat.saturating_abs()).max();
    let far = far.unwrap_or(0).saturating_add(BLOCK).min(POLE);
    split(Part::world(far), blocks.to_vec(), limit, &mut out);
    out
}

fn split(part: Part, mut blocks: Vec<(Coord, u64)>, limit: u64, out: &mut Vec<Part>) {
    let total: u64 = blocks.iter().map(|b| b.1).sum();
    let b = BBox::of(blocks.iter().map(|b| b.0));
    let side = |a: i32, b: i32| i64::from(b) - i64::from(a);
    if total <= limit || blocks.len() < 2 {
        out.push(part);
        return;
    }
    let wide = side(b.min.lon, b.max.lon) >= side(b.min.lat, b.max.lat);
    let key = |c: Coord| if wide { c.lon } else { c.lat };
    blocks.sort_by_key(|b| key(b.0));
    let mut before = 0;
    let middle = blocks.iter().position(|b| {
        before += b.1;
        before * 2 >= total
    });
    // The first block goes to the lower half, or nothing would be divided.
    let at = key(blocks[middle.unwrap_or(0).max(1)].0);
    if at == key(blocks[0].0) {
        out.push(part); // All of them in one line.
        return;
    }
    let upper = blocks.split_off(blocks.partition_point(|b| key(b.0) < at));
    let (mut low, mut high) = (part, part);
    if wide {
        (low.max.lon, high.min.lon) = (at, at);
    } else {
        (low.max.lat, high.min.lat) = (at, at);
    }
    split(low, blocks, limit, out);
    split(high, upper, limit, out);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_point_has_one_part_and_parts_are_small() {
        let mut blocks = Vec::new();
        for x in 0..40 {
            for y in 0..30 {
                // Denser in one corner, as a country around its capital.
                let c = Coord::from_degrees(50.0 + f64::from(x * x) / 40.0, 41.0 + f64::from(y));
                blocks.push((c, 1000));
            }
        }
        let parts = divide(&blocks, 100_000);
        assert!((12..=24).contains(&parts.len()), "{}", parts.len());
        for p in &parts {
            let own = blocks.iter().filter(|b| p.owns(&BBox::of([b.0])));
            assert!(own.map(|b| b.1).sum::<u64>() <= 100_000);
        }
        for (c, _) in &blocks {
            let b = BBox::of([*c]);
            assert_eq!(parts.iter().filter(|p| p.owns(&b)).count(), 1);
            for p in &parts {
                // Seen by another part: not deep inside its own.
                if !p.owns(&b) && p.with_margin().contains(*c) {
                    assert!(!parts.iter().any(|p| p.is_deep(*c)));
                }
            }
        }
        assert_eq!(divide(&blocks, u64::MAX).len(), 1);
        assert_eq!(divide(&[], 1).len(), 1);
        // What cannot be divided stays whole.
        let same = vec![(Coord::from_degrees(1.0, 1.0), 10); 5];
        assert_eq!(divide(&same, 1).len(), 1);
    }
}
