//! Where the Sun and the Earth stand over the Moon, out of the kernels of JPL:
//! DE440 for places, its own integrated librations for the turn of the Moon.

use super::daf::Kernel;
use anyhow::Result;

/// km/s
const LIGHT: f64 = 299_792.458;
pub const MOON_RADIUS_KM: f64 = 1737.4;
/// Mean radii of the IAU 2015 report; the Sun by resolution B3 of 2015.
pub const EARTH_RADIUS_KM: f64 = 6371.0084;
pub const SUN_RADIUS_KM: f64 = 695_700.0;

/// 2000-01-01T12:00:00 as Unix seconds.
const J2000: f64 = 946_728_000.0;
/// TAI−UTC since 2017 and TT−TAI. No leap second is announced; for later years
/// the last one stays, as in Horizons.
const TT_UTC: f64 = 37.0 + 32.184;

type Vector = [f64; 3];
type Matrix = [Vector; 3];

/// Seconds TDB after J2000 of a moment in UTC from 2017 on.
pub fn et(unix: f64) -> f64 {
    let tt = unix - J2000 + TT_UTC;
    // Within 30 µs, after the "Required Reading" on time.
    let m = 6.239_996 + 1.990_968_71e-7 * tt;
    tt + 1.657e-3 * (m + 1.671e-2 * m.sin()).sin()
}

/// The point below a body and how far it is from the centre of the Moon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lon: f64,
    pub lat: f64,
    pub km: f64,
}

impl Place {
    pub fn vector(self) -> Vector {
        let ((sl, cl), (sp, cp)) = (
            self.lon.to_radians().sin_cos(),
            self.lat.to_radians().sin_cos(),
        );
        [self.km * cp * cl, self.km * cp * sl, self.km * sp]
    }

    pub fn of(v: Vector) -> Self {
        Self {
            lon: v[1].atan2(v[0]).to_degrees(),
            lat: v[2].atan2(v[0].hypot(v[1])).to_degrees(),
            km: length(v),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    pub sun: Place,
    pub earth: Place,
}

impl Sky {
    /// Across the disc, seconds of arc, from the centre of the Moon.
    pub fn sun_arcsec(&self) -> f64 {
        disc(SUN_RADIUS_KM, self.sun.km)
    }

    pub fn earth_arcsec(&self) -> f64 {
        disc(EARTH_RADIUS_KM, self.earth.km)
    }

    /// The lit part of the disc of the Earth as the Moon sees it, 0..1.
    pub fn earth_phase(&self) -> f64 {
        phase(self.earth.vector(), self.sun.vector())
    }

    /// The lit part of the disc of the Moon as the Earth sees it, 0..1.
    pub fn moon_phase(&self) -> f64 {
        // The angle at the Moon between the Sun and the Earth.
        let (s, e) = (unit(self.sun.vector()), unit(self.earth.vector()));
        (1.0 + dot(s, e)) / 2.0
    }

    /// Azimuth from true north and height of the centre of a body over the
    /// level horizon of a place at `up` metres, degrees.
    pub fn over_horizon(body: Place, lon: f64, lat: f64, up: f64) -> (f64, f64) {
        let site = Place {
            lon,
            lat,
            km: MOON_RADIUS_KM + up / 1000.0,
        }
        .vector();
        let v = unit(minus(body.vector(), site));
        let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
        let north = dot(v, [-sp * cl, -sp * sl, cp]);
        let east = dot(v, [-sl, cl, 0.0]);
        let height = dot(v, [cp * cl, cp * sl, sp]);
        (
            east.atan2(north).to_degrees().rem_euclid(360.0),
            height.atan2(north.hypot(east)).to_degrees(),
        )
    }
}

fn disc(radius: f64, distance: f64) -> f64 {
    2.0 * (radius / distance).asin().to_degrees() * 3600.0
}

/// Of a body at `at`, lit by a sun at `sun`, seen from the origin.
fn phase(at: Vector, sun: Vector) -> f64 {
    (1.0 + dot(unit(minus([0.0; 3], at)), unit(minus(sun, at)))) / 2.0
}

pub struct Kernels {
    planets: Kernel,
    turn: Kernel,
}

const SUN: i32 = 10;
const EARTH_MOON: i32 = 3;
const EARTH: i32 = 399;
const MOON: i32 = 301;
/// Class of the frame MOON_PA_DE440.
const MOON_PA: i32 = 31008;

impl Kernels {
    /// `de440s.bsp` and `moon_pa_de440_200625.bpc` of NAIF.
    pub fn read(planets: &[u8], turn: &[u8]) -> Result<Self> {
        Ok(Self {
            planets: Kernel::read(planets)?,
            turn: Kernel::read(turn)?,
        })
    }

    /// From the barycentre of the solar system, km and km/s, axes of J2000.
    fn state(&self, body: i32, et: f64) -> Result<(Vector, Vector)> {
        if body == SUN {
            return self.planets.at((SUN, 0), et);
        }
        let (p, v) = self.planets.at((EARTH_MOON, 0), et)?;
        let (q, w) = self.planets.at((body, EARTH_MOON), et)?;
        Ok((plus(p, q), plus(v, w)))
    }

    /// From axes of J2000 to the mean Earth/polar axis system.
    pub fn turn(&self, et: f64) -> Result<Matrix> {
        let ([phi, delta, psi], _) = self.turn.at((MOON_PA, 0), et)?;
        let pa = times(&about(2, psi), &times(&about(0, delta), &about(2, phi)));
        // Of `moon_de440_250416.tf`: MOON_ME_DE440_ME421 against MOON_PA_DE440.
        let sec = |s: f64| (s / 3600.0).to_radians();
        let me = times(
            &about(2, sec(67.8526)),
            &times(&about(1, sec(78.6944)), &about(0, sec(0.2785))),
        );
        Ok(times(&transposed(&me), &pa))
    }

    /// Straight line at one moment, without the time of light.
    #[cfg(test)]
    pub(super) fn earth_geometric(&self, et: f64) -> Result<Vector> {
        let line = minus(self.state(EARTH, et)?.0, self.state(MOON, et)?.0);
        Ok(apply(&self.turn(et)?, line))
    }

    /// As it looks from the centre of the Moon: with the time that light needs
    /// and the aberration by the motion of the Moon.
    pub fn sky(&self, et: f64) -> Result<Sky> {
        let turn = self.turn(et)?;
        let (moon, speed) = self.state(MOON, et)?;
        let seen = |body: i32| -> Result<Place> {
            let mut delay = 0.0;
            let mut line = [0.0; 3];
            for _ in 0..4 {
                line = minus(self.state(body, et - delay)?.0, moon);
                delay = length(line) / LIGHT;
            }
            let km = length(line);
            // Classical aberration; the next term is under 0.001″.
            let v = unit(plus(unit(line), speed.map(|v| v / LIGHT)));
            Ok(Place::of(apply(&turn, v.map(|x| x * km))))
        };
        Ok(Sky {
            sun: seen(SUN)?,
            earth: seen(EARTH)?,
        })
    }
}

/// Turn of the axes about one of them.
fn about(axis: usize, angle: f64) -> Matrix {
    let (s, c) = angle.sin_cos();
    let (i, j) = ((axis + 1) % 3, (axis + 2) % 3);
    let mut m = [[0.0; 3]; 3];
    m[axis][axis] = 1.0;
    m[i][i] = c;
    m[j][j] = c;
    m[i][j] = s;
    m[j][i] = -s;
    m
}

fn times(a: &Matrix, b: &Matrix) -> Matrix {
    let b = transposed(b);
    a.map(|row| b.map(|col| dot(row, col)))
}

fn transposed(m: &Matrix) -> Matrix {
    std::array::from_fn(|i| std::array::from_fn(|j| m[j][i]))
}

pub(super) fn apply(m: &Matrix, v: Vector) -> Vector {
    m.map(|row| dot(row, v))
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn length(v: Vector) -> f64 {
    dot(v, v).sqrt()
}

fn unit(v: Vector) -> Vector {
    let n = length(v);
    v.map(|x| x / n)
}

fn plus(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] + b[i])
}

fn minus(a: Vector, b: Vector) -> Vector {
    std::array::from_fn(|i| a[i] - b[i])
}
