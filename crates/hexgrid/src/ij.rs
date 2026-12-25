//! Places on a plane of hexagons, two axes 120 degrees apart.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ij(pub i32, pub i32);

/// Steps to the neighbours by digit of the index; 0 is the middle.
pub const STEPS: [Ij; 7] = [
    Ij(0, 0),
    Ij(-1, -1),
    Ij(0, 1),
    Ij(-1, 0),
    Ij(1, 0),
    Ij(0, -1),
    Ij(1, 1),
];

/// A digit after a turn by 60 degrees counterclockwise, and clockwise.
pub const LEFT: [u8; 7] = [0, 5, 3, 1, 6, 4, 2];
pub const RIGHT: [u8; 7] = [0, 3, 6, 2, 5, 1, 4];

impl Ij {
    pub fn plus(self, o: Self) -> Self {
        Self(self.0 + o.0, self.1 + o.1)
    }

    pub fn minus(self, o: Self) -> Self {
        Self(self.0 - o.0, self.1 - o.1)
    }

    pub fn times(self, n: i32) -> Self {
        Self(self.0 * n, self.1 * n)
    }

    pub fn left(self) -> Self {
        Self(self.0 - self.1, self.0)
    }

    pub fn right(self) -> Self {
        Self(self.1, self.1 - self.0)
    }

    /// The same cell in the middle of seven smaller ones; the grid of an odd
    /// resolution is turned counterclockwise, that of an even one back.
    pub fn down(self, resolution: u8) -> Self {
        let Self(i, j) = self;
        if resolution % 2 == 1 {
            Self(2 * i + j, 3 * j - i)
        } else {
            Self(3 * i - j, i + 2 * j)
        }
    }

    /// The cell of the coarser grid whose child a cell of this resolution is.
    pub fn up(self, resolution: u8) -> Self {
        let Self(i, j) = self;
        // To the nearest: a seventh never lies in the middle.
        let seventh = |n: i32| (2 * n + 7).div_euclid(14);
        if resolution % 2 == 1 {
            Self(seventh(3 * i - j), seventh(i + 2 * j))
        } else {
            Self(seventh(2 * i + j), seventh(3 * j - i))
        }
    }

    /// Along three axes, none negative and one of them zero.
    pub fn ijk(self) -> [i32; 3] {
        let k = -self.0.min(self.1).min(0);
        [self.0 + k, self.1 + k, k]
    }

    /// Of the middle, in sides between middles.
    pub fn xy(self) -> [f64; 2] {
        let (i, j) = (f64::from(self.0), f64::from(self.1));
        [i - j / 2.0, j * SIN60]
    }

    /// The hexagon a point is in: the nearest middle.
    pub fn containing([x, y]: [f64; 2]) -> Self {
        // Three coordinates with the sum of zero, each rounded; the one that
        // was changed most follows from the others.
        let j = y / SIN60;
        let i = x + j / 2.0;
        let c = [i - j, j, -i];
        let mut r = c.map(f64::round);
        let d: [f64; 3] = std::array::from_fn(|n| (c[n] - r[n]).abs());
        if d[0] > d[1] && d[0] > d[2] {
            r[0] = -r[1] - r[2];
        } else if d[1] > d[2] {
            r[1] = -r[0] - r[2];
        } else {
            r[2] = -r[0] - r[1];
        }
        Self(-r[2] as i32, r[1] as i32)
    }
}

const SIN60: f64 = 0.866_025_403_784_438_6;

#[cfg(test)]
mod tests {
    use super::*;

    fn some() -> impl Iterator<Item = Ij> {
        (-9..=9).flat_map(|i| (-9..=9).map(move |j| Ij(i, j)))
    }

    #[test]
    fn turns() {
        for (d, s) in STEPS.iter().enumerate() {
            assert_eq!(s.left(), STEPS[usize::from(LEFT[d])]);
            assert_eq!(s.right(), STEPS[usize::from(RIGHT[d])]);
        }
        for p in some() {
            assert_eq!(p.left().right(), p);
            let [i, j, k] = p.ijk();
            assert_eq!((Ij(i - k, j - k), i.min(j).min(k)), (p, 0));
        }
    }

    #[test]
    fn seven_children() {
        for r in 1..=2 {
            for p in some() {
                for s in STEPS {
                    assert_eq!(p.down(r).plus(s).up(r), p);
                }
            }
        }
    }

    #[test]
    fn nearest_middle() {
        for p in some() {
            let [x, y] = p.xy();
            assert_eq!(Ij::containing([x, y]), p);
            for a in 0..36 {
                // Within the inscribed circle.
                let (s, c) = f64::from(a * 10).to_radians().sin_cos();
                assert_eq!(Ij::containing([x + 0.499 * c, y + 0.499 * s]), p);
            }
        }
    }
}
