//! How other bodies turn under the stars: the recommended elements of the IAU
//! Working Group on Cartographic Coordinates and Rotational Elements (Archinal
//! et al. 2011, Celest. Mech. Dyn. Astr. 109:101). Terms below 0.02 degrees are
//! left out: this is for a sky, not for navigation.

use geocore::Frame;

type V3 = [f64; 3];

/// Right ascension and declination of the pole, then the angle of the prime
/// meridian: the value at noon of 1 January 2000, change a day, all degrees.
struct Elements {
    body: &'static str,
    steady: [[f64; 2]; 3],
    /// Argument (value, change a day), then what its sine adds to the right
    /// ascension, its cosine to the declination, its sine to the meridian.
    waves: &'static [([f64; 2], [f64; 3])],
}

const ELEMENTS: &[Elements] = &[Elements {
    body: "moon",
    steady: [
        [269.9949, 0.0031 / 36_525.0],
        [66.5392, 0.0130 / 36_525.0],
        [38.3213, 13.176_358_15],
    ],
    waves: &[
        ([125.045, -0.052_992_1], [-3.8787, 1.5419, 3.5610]),
        ([250.089, -0.105_984_2], [-0.1204, 0.0239, 0.1208]),
        ([260.008, 13.012_000_9], [0.0700, -0.0278, -0.0642]),
        ([176.625, 13.340_715_4], [-0.0172, 0.0068, 0.0158]),
        ([357.529, 0.985_600_3], [0.0, 0.0, 0.0252]),
    ],
}];

/// Turns directions among the stars into the axes of a body.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Turn {
    /// The axes of the body among the stars: x to 0° N 0° E, z to the pole.
    axes: [V3; 3],
}

impl Turn {
    /// At a moment in seconds since 1970; `None` for a body that nobody has
    /// written down here.
    pub fn of(body: &str, unix: f64) -> Option<Self> {
        let e = ELEMENTS.iter().find(|e| e.body == body)?;
        let days = unix / 86_400.0 - 10_957.5;
        let mut v = e.steady.map(|[at, by]| at + by * days);
        for ([at, by], add) in e.waves {
            let (s, c) = (at + by * days).to_radians().sin_cos();
            v = [v[0] + add[0] * s, v[1] + add[1] * c, v[2] + add[2] * s];
        }
        let [(sa, ca), (sd, cd), (sw, cw)] = v.map(|v| v.to_radians().sin_cos());
        // Where the equator of the body rises over that of the sky, and the
        // place on it a quarter of a turn further.
        let node = [-sa, ca, 0.0];
        let next = [-sd * ca, -sd * sa, cd];
        Some(Self {
            axes: [
                [0, 1, 2].map(|i| node[i] * cw + next[i] * sw),
                [0, 1, 2].map(|i| next[i] * cw - node[i] * sw),
                [cd * ca, cd * sa, sd],
            ],
        })
    }

    /// The Earth, by the angle of its rotation alone.
    pub(crate) fn earth(unix: f64) -> Self {
        let (s, c) = crate::sun::sidereal(unix).to_radians().sin_cos();
        Self {
            axes: [[c, s, 0.0], [-s, c, 0.0], [0.0, 0.0, 1.0]],
        }
    }

    /// The North Pole among the stars.
    pub(crate) fn pole(&self) -> V3 {
        self.axes[2]
    }

    /// A direction among the stars in the axes of the body.
    pub(crate) fn body(&self, v: V3) -> V3 {
        self.axes.map(|a| (0..3).map(|i| a[i] * v[i]).sum())
    }

    /// Rows of the matrix that turns a direction among the stars into other
    /// axes, which are given in those of a frame of the body.
    pub(crate) fn onto(&self, frame: Frame, axes: [V3; 3]) -> [V3; 3] {
        // Axes of the body as the frame sees them.
        let seen = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]].map(|v| in_frame(frame, v));
        axes.map(|a| {
            let part = seen.map(|s| (0..3).map(|i| s[i] * a[i]).sum::<f64>());
            [0, 1, 2].map(|i| (0..3).map(|k| part[k] * self.axes[k][i]).sum())
        })
    }
}

/// A direction in axes of the body in those of one of its frames.
pub(crate) fn in_frame(frame: Frame, v: V3) -> V3 {
    let lng = v[1].atan2(v[0]).to_degrees();
    let lat = v[2].atan2(v[0].hypot(v[1])).to_degrees();
    let (lng, lat) = frame.forward(lng, lat);
    let ((sl, cl), (sp, cp)) = (lng.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sun::{self, Sun};

    /// Seconds since 1970, longitude and latitude of the place on the Moon that
    /// has the Sun overhead: JPL DE440 (NASA/JPL NAIF).
    const KNOWN: &[(f64, f64, f64)] = &[
        (1590753600.0, 93.234, -0.5898),
        (1655596800.0, -56.2328, 0.9488),
        (1720440000.0, 153.7894, 1.544),
        (1785283200.0, 4.0683, 0.6984),
        (1850126400.0, -145.5294, -0.8238),
        (1914969600.0, 64.7215, -1.5263),
        (1979812800.0, -84.3715, -0.6859),
        (2044656000.0, 126.2079, 0.8043),
        (2109499200.0, -22.5493, 1.5552),
        (2174342400.0, -171.3056, 0.715),
    ];

    #[test]
    fn the_moon_turns_as_its_ephemeris_says() {
        for (time, lng, lat) in KNOWN {
            // From the Moon the Sun is seen where it is seen from the Earth,
            // but for a sixth of a degree.
            let s = sun::position(*time);
            let among = Sun {
                lng: s.lng + sun::sidereal(*time),
                lat: s.lat,
            };
            let t = Turn::of("moon", *time).unwrap();
            let rows = t.onto(
                Frame::Main,
                [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            );
            let v = rows.map(|r| (0..3).map(|i| r[i] * among.globe()[i]).sum::<f64>());
            let w = Sun {
                lng: *lng,
                lat: *lat,
            }
            .globe();
            let off = (0..3).map(|i| v[i] * w[i]).sum::<f64>().min(1.0).acos();
            // The equinox moves by a degree in 72 years.
            assert!(off.to_degrees() < 0.75, "{time}: {}", off.to_degrees());
        }
        assert!(Turn::of("nowhere", 0.0).is_none());
    }

    #[test]
    fn frames_see_the_same_sky() {
        let t = Turn::of("moon", 1.8e9).unwrap();
        let v = [0.36, -0.48, 0.8];
        for f in Frame::ALL {
            let row = t.onto(f, [in_frame(f, v); 3])[0];
            let main = t.onto(Frame::Main, [v; 3])[0];
            assert!((0..3).all(|i| (row[i] - main[i]).abs() < 1e-9), "{f:?}");
        }
    }
}
