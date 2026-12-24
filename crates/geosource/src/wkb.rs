//! Well-Known Binary geometry (OGC 06-103r4), as GeoParquet stores it. The Z
//! and M ordinates of the ISO and EWKB variants are skipped.

use geocore::{Coord, Geometry, Polygon};

struct Reader<'a> {
    data: &'a [u8],
    little: bool,
}

impl Reader<'_> {
    fn bytes<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (head, rest) = self.data.split_first_chunk::<N>()?;
        self.data = rest;
        Some(*head)
    }

    fn u32(&mut self) -> Option<u32> {
        let b = self.bytes()?;
        Some(if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }

    /// Byte order and type of a geometry: `(type, ordinates)`.
    fn head(&mut self) -> Option<(u32, usize)> {
        self.little = match self.bytes::<1>()? {
            [0] => false,
            [1] => true,
            _ => return None,
        };
        let raw = self.u32()?;
        if raw & 0x2000_0000 != 0 {
            self.u32()?; // EWKB: the reference system
        }
        let code = raw & 0x0fff_ffff;
        let extra = match code / 1000 {
            0 => (raw >> 31) as usize + (raw >> 30 & 1) as usize,
            1 | 2 => 1,
            3 => 2,
            _ => return None,
        };
        Some((code % 1000, 2 + extra))
    }

    fn coord(&mut self, ordinates: usize) -> Option<Coord> {
        let mut xy = [0.0; 2];
        for i in 0..ordinates {
            let b = self.bytes()?;
            let v = if self.little {
                f64::from_le_bytes(b)
            } else {
                f64::from_be_bytes(b)
            };
            if let Some(slot) = xy.get_mut(i) {
                *slot = v;
            }
        }
        // Not clamped: a value out of range is damage or another projection.
        ((-180.0..=180.0).contains(&xy[0]) && (-90.0..=90.0).contains(&xy[1]))
            .then(|| Coord::from_degrees(xy[0], xy[1]))
    }

    /// A count whose items take at least `size` bytes each.
    fn count(&mut self, size: usize) -> Option<usize> {
        let n = self.u32()? as usize;
        (n <= self.data.len() / size).then_some(n)
    }

    fn line(&mut self, ordinates: usize) -> Option<Vec<Coord>> {
        let n = self.count(8 * ordinates)?;
        (0..n).map(|_| self.coord(ordinates)).collect()
    }

    fn polygon(&mut self, ordinates: usize) -> Option<Polygon> {
        let n = self.count(4)?;
        let mut outer = None;
        let mut holes = Vec::new();
        for _ in 0..n {
            let mut r = self.line(ordinates)?;
            if r.len() > 1 && r.first() == r.last() {
                r.pop();
            }
            if outer.is_none() {
                outer = Some(r);
            } else if !r.is_empty() {
                // An empty hole is four bytes here and many more in memory.
                holes.push(r);
            }
        }
        Some(Polygon {
            outer: outer?,
            holes,
        })
    }

    fn parts<T>(
        &mut self,
        kind: u32,
        mut read: impl FnMut(&mut Self, usize) -> Option<T>,
    ) -> Option<Vec<T>> {
        let n = self.count(5)?;
        let mut out = Vec::with_capacity(n.min(1024));
        for _ in 0..n {
            let (k, ordinates) = self.head()?;
            if k != kind {
                return None;
            }
            out.push(read(self, ordinates)?);
        }
        Some(out)
    }
}

/// `None` for damaged, empty and mixed geometry.
pub fn parse(data: &[u8]) -> Option<Geometry> {
    let mut r = Reader { data, little: true };
    let (kind, n) = r.head()?;
    let g = match kind {
        1 => Geometry::Points(vec![r.coord(n)?]),
        2 => Geometry::Lines(vec![r.line(n)?]),
        3 => Geometry::Polygons(vec![r.polygon(n)?]),
        4 => Geometry::Points(r.parts(1, Reader::coord)?),
        5 => Geometry::Lines(r.parts(2, Reader::line)?),
        6 => Geometry::Polygons(r.parts(3, Reader::polygon)?),
        _ => return None,
    };
    (r.data.is_empty() && !g.bbox().is_empty()).then_some(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(out: &mut Vec<u8>, kind: u32, words: &[u32]) {
        out.push(1);
        out.extend(kind.to_le_bytes());
        words.iter().for_each(|w| out.extend(w.to_le_bytes()));
    }

    fn xy(out: &mut Vec<u8>, points: &[(f64, f64)]) {
        for (x, y) in points {
            out.extend(x.to_le_bytes());
            out.extend(y.to_le_bytes());
        }
    }

    #[test]
    fn empty_holes_take_no_memory() {
        let mut p = Vec::new();
        put(&mut p, 3, &[100_001, 3]);
        xy(&mut p, &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)]);
        p.extend(vec![0; 4 * 100_000]);
        let Some(Geometry::Polygons(p)) = parse(&p) else {
            panic!()
        };
        assert_eq!((p[0].outer.len(), p[0].holes.capacity()), (3, 0));
    }

    #[test]
    fn reads_the_kinds_overture_uses() {
        let mut point = Vec::new();
        put(&mut point, 1, &[]);
        xy(&mut point, &[(76.9, 43.2)]);
        let at = Coord::from_degrees(76.9, 43.2);
        assert_eq!(parse(&point), Some(Geometry::Points(vec![at])));

        let ring = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 0.0)];
        let mut multi = Vec::new();
        put(&mut multi, 6, &[1]);
        put(&mut multi, 3, &[1, 4]);
        xy(&mut multi, &ring);
        let Some(Geometry::Polygons(p)) = parse(&multi) else {
            panic!()
        };
        assert_eq!((p.len(), p[0].outer.len()), (1, 3)); // stored open
        // Truncated anywhere, or with any bit changed: no panic.
        for i in 0..multi.len() {
            assert_eq!(parse(&multi[..i]), None);
            for bit in 0..8 {
                let mut bad = multi.clone();
                bad[i] ^= 1 << bit;
                let _ = parse(&bad);
            }
        }
    }

    #[test]
    fn refuses_what_is_not_a_place_on_earth() {
        for bad in [(f64::NAN, 0.0), (181.0, 0.0), (500_000.0, 4_700_000.0)] {
            let mut p = Vec::new();
            put(&mut p, 1, &[]);
            xy(&mut p, &[bad]);
            assert_eq!(parse(&p), None);
        }
        // A count larger than the data does not allocate.
        let mut line = Vec::new();
        put(&mut line, 2, &[u32::MAX]);
        assert_eq!(parse(&line), None);
        assert_eq!(parse(&[]), None);
    }

    #[test]
    fn heights_are_skipped() {
        for kind in [1001, 0x8000_0001] {
            let mut p = Vec::new();
            put(&mut p, kind, &[]);
            xy(&mut p, &[(1.0, 2.0)]);
            p.extend(700.0f64.to_le_bytes());
            let want = Geometry::Points(vec![Coord::from_degrees(1.0, 2.0)]);
            assert_eq!(parse(&p), Some(want));
        }
    }
}
