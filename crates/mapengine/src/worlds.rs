//! The Earth and the Moon as seen from each other: where they stand, which side
//! they turn to each other and which one is lit. For pictures, not navigation.

use crate::axes::Turn;
use crate::sun;

type V3 = [f64; 3];
/// Rows of a turn.
pub type M3 = [V3; 3];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum World {
    Earth,
    Moon,
}

pub(crate) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(crate) fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub(crate) fn unit(v: V3) -> V3 {
    let long = dot(v, v).sqrt().max(1e-12);
    v.map(|x| x / long)
}

fn direction(lng: f64, lat: f64) -> V3 {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

fn lnglat(v: V3) -> (f64, f64) {
    let flat = v[0].hypot(v[1]);
    (v[1].atan2(v[0]).to_degrees(), v[2].atan2(flat).to_degrees())
}

/// From the centre of the Earth to that of the Moon among the stars: the
/// formulas of low precision of the Astronomical Almanac, 0.3 degrees.
fn moon(unix: f64) -> V3 {
    let t = (unix / 86_400.0 - 10_957.5) / 36_525.0;
    let sum = |list: &[(f64, f64, f64)]| -> f64 {
        let one = |(k, at, by): &(f64, f64, f64)| k * (at + by * t).to_radians().sin();
        list.iter().map(one).sum()
    };
    let along = 218.32
        + 481_267.881 * t
        + sum(&[
            (6.29, 135.0, 477_198.87),
            (-1.27, 259.3, -413_335.36),
            (0.66, 235.7, 890_534.22),
            (0.21, 269.9, 954_397.74),
            (-0.19, 357.5, 35_999.05),
            (-0.11, 186.5, 966_404.03),
        ]);
    let beside = sum(&[
        (5.13, 93.3, 483_202.02),
        (0.28, 228.2, 960_400.89),
        (-0.28, 318.3, 6003.15),
        (-0.17, 217.6, -407_332.21),
    ]);
    let [x, y, z] = direction(along, beside);
    let (sin, cos) = (23.439 - 0.013 * t).to_radians().sin_cos();
    [x, y * cos - z * sin, y * sin + z * cos]
}

fn sun(unix: f64) -> V3 {
    let s = sun::position(unix);
    direction(s.lng + sun::sidereal(unix), s.lat)
}

/// How a world looks on the screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Portrait {
    /// To the right, up and to the eye, in axes of the world: x to 0° N 0° E, z
    /// to its North Pole.
    pub axes: M3,
    /// Direction to the Sun, same axes.
    pub sun: V3,
}

/// The turn of a map with a place in its middle.
pub fn turned_to(lng: f64, lat: f64, bearing: f64) -> M3 {
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    let (north, east) = ([-sp * cl, -sp * sl, cp], [-sl, cl, 0.0]);
    let (s, c) = bearing.to_radians().sin_cos();
    let up = [0, 1, 2].map(|i| north[i] * c + east[i] * s);
    let out = [cp * cl, cp * sl, sp];
    [cross(up, out), up, out]
}

impl World {
    pub fn named(id: &str) -> Option<Self> {
        match id {
            "earth" => Some(Self::Earth),
            "moon" => Some(Self::Moon),
            _ => None,
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Earth => "earth",
            Self::Moon => "moon",
        }
    }

    /// The one that this one is seen from.
    pub fn other(self) -> Self {
        match self {
            Self::Earth => Self::Moon,
            Self::Moon => Self::Earth,
        }
    }

    fn turn(self, unix: f64) -> Turn {
        let own = match self {
            Self::Earth => None,
            Self::Moon => Turn::of("moon", unix),
        };
        own.unwrap_or_else(|| Turn::earth(unix))
    }

    /// From the other one to this one, among the stars.
    fn seen(self, unix: f64) -> V3 {
        let m = moon(unix);
        match self {
            Self::Moon => m,
            Self::Earth => m.map(|v| -v),
        }
    }

    /// As it stands on the sky of the other one, whose north is up. Seconds
    /// since 1970.
    pub fn portrait(self, unix: f64) -> Portrait {
        let out = self.seen(unix).map(|v| -v);
        let pole = self.other().turn(unix).pole();
        let k = dot(pole, out);
        let up = unit([0, 1, 2].map(|i| pole[i] - out[i] * k));
        let turn = self.turn(unix);
        Portrait {
            axes: [cross(up, out), up, out].map(|v| turn.body(v)),
            sun: turn.body(sun(unix)),
        }
    }

    /// Longitude and latitude that have the other one overhead.
    pub fn facing(self, unix: f64) -> (f64, f64) {
        lnglat(self.turn(unix).body(self.seen(unix).map(|v| -v)))
    }
}

/// The turn at a part of the shortest way from one to another.
pub fn between(a: M3, b: M3, k: f64) -> M3 {
    // The one turn that brings `a` to `b`, in the axes of the world: b = a R.
    let r = [0, 1, 2].map(|i| [0, 1, 2].map(|j| (0..3).map(|n| a[n][i] * b[n][j]).sum::<f64>()));
    let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) / 2.0).clamp(-1.0, 1.0);
    let angle = cos.acos();
    let mut axis = [r[1][2] - r[2][1], r[2][0] - r[0][2], r[0][1] - r[1][0]];
    if dot(axis, axis).sqrt() < 1e-6 {
        if cos > 0.0 {
            return b;
        }
        // Half a turn: r = 2 n nᵀ − 1.
        let i = (0..3)
            .max_by(|i, j| r[*i][*i].total_cmp(&r[*j][*j]))
            .unwrap_or(0);
        axis = [0, 1, 2].map(|j| r[i][j] + f64::from(u8::from(i == j)));
    }
    let n = unit(axis);
    a.map(|v| spun(v, n, angle * k))
}

/// `v` turned around the unit vector `n`.
pub(crate) fn spun(v: V3, n: V3, by: f64) -> V3 {
    let ((s, c), x, d) = (by.sin_cos(), cross(n, v), dot(n, v));
    [0, 1, 2].map(|i| v[i] * c + x[i] * s + n[i] * d * (1.0 - c))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seconds since 1970; longitude and latitude of the places on the Moon that
    /// have the Sun and the Earth overhead: JPL DE440 (NASA/JPL NAIF).
    const KNOWN: &[[f64; 5]] = &[
        [1_577_793_600.0, 120.6433, -0.035, 1.3833, 6.0577],
        [1_707_393_600.0, -164.077, -1.3097, -4.5471, 6.4828],
        [1_880_236_800.0, -73.5151, -0.9381, 0.366, -6.3959],
        [2_023_315_200.0, -99.3412, 1.0343, -3.7252, -5.5338],
        [2_172_960_000.0, 23.3221, 1.1398, 2.4237, 6.1137],
        [2_333_793_600.0, 11.1685, -1.5251, -0.8103, -6.3258],
        [2_556_230_400.0, -53.1993, 1.413, 2.175, 5.8872],
    ];

    fn off(a: V3, b: V3) -> f64 {
        dot(a, b).clamp(-1.0, 1.0).acos().to_degrees()
    }

    #[test]
    fn the_moon_stands_as_its_ephemeris_says() {
        for [time, sun_lng, sun_lat, lng, lat] in KNOWN {
            let p = World::Moon.portrait(*time);
            // The equinox moves by a degree in 72 years.
            assert!(off(p.axes[2], direction(*lng, *lat)) < 1.2, "{time}");
            assert!(off(p.sun, direction(*sun_lng, *sun_lat)) < 1.0, "{time}");
            let (l, b) = World::Moon.facing(*time);
            assert!(off(direction(l, b), p.axes[2]) < 1e-4);
        }
    }

    #[test]
    fn one_is_full_when_the_other_is_new() {
        for [time, ..] in KNOWN {
            let lit = |w: World| {
                let p = w.portrait(*time);
                dot(p.axes[2], p.sun)
            };
            assert!((lit(World::Earth) + lit(World::Moon)).abs() < 1e-9);
        }
    }

    #[test]
    fn portraits_are_turns() {
        let list = [
            World::Earth.portrait(1.8e9).axes,
            World::Moon.portrait(1.8e9).axes,
            turned_to(67.0, 48.0, 30.0),
        ];
        for m in list {
            for i in 0..3 {
                for j in 0..3 {
                    let want = f64::from(u8::from(i == j));
                    assert!((dot(m[i], m[j]) - want).abs() < 1e-9);
                }
            }
            assert!(dot(cross(m[0], m[1]), m[2]) > 0.999);
        }
        assert_eq!(turned_to(0.0, 0.0, 0.0)[0], [0.0, 1.0, 0.0]);
    }

    #[test]
    fn a_turn_goes_the_short_way_and_arrives() {
        let a = turned_to(10.0, 20.0, 0.0);
        for (lng, lat, b) in [(60.0, 50.0, 10.0), (-170.0, -20.0, 0.0), (10.0, 20.0, 0.0)] {
            let b = turned_to(lng, lat, b);
            for (k, m) in [(0.0, a), (1.0, b)] {
                let at = between(a, b, k);
                assert!((0..3).all(|i| off(at[i], m[i]) < 1e-3), "{lng} {k}");
            }
            let half = between(a, b, 0.5);
            assert!((off(half[2], a[2]) - off(half[2], b[2])).abs() < 1e-3);
        }
    }
}
