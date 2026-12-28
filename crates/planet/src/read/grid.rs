//! Where the samples of an image are.

use anyhow::{Result, ensure};

/// Samples stand in the middle of their squares; the first one is 0, 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grid {
    /// Columns are meridians, rows are parallels.
    Cylindrical {
        /// Of the first sample, degrees, to the east and to the north.
        lon: f64,
        lat: f64,
        /// Degrees to the next column, negative if it is to the west, and to
        /// the next row, negative if it is to the south.
        step: (f64, f64),
    },
    /// Polar stereographic on a sphere, Snyder 1987, 21-5 to 21-15.
    Stereographic {
        south: bool,
        /// Meridian that goes down from the north pole, or up from the south.
        lon: f64,
        /// Of the first sample, metres from the pole to the right and up.
        at: (f64, f64),
        step: (f64, f64),
        /// Radius of the sphere times the scale at the pole.
        radius: f64,
    },
}

impl Grid {
    /// The whole body with `west` at the left edge and north up.
    pub fn whole(width: usize, height: usize, west: f64) -> Self {
        let step = (360.0 / width as f64, -180.0 / height as f64);
        Self::Cylindrical {
            lon: west + step.0 / 2.0,
            lat: 90.0 + step.1 / 2.0,
            step,
        }
    }

    /// With the pole in the middle, north or south up as is usual.
    pub fn polar(south: bool, width: usize, height: usize, metres: f64, radius: f64) -> Self {
        let half = |n: usize| (n as f64 - 1.0) / 2.0 * metres;
        Self::Stereographic {
            south,
            lon: 0.0,
            at: (-half(width), half(height)),
            step: (metres, -metres),
            radius,
        }
    }

    pub(super) fn check(&self) -> Result<()> {
        let fine = match *self {
            Self::Cylindrical { lon, lat, step } => {
                lon.abs() <= 720.0
                    && lat.abs() <= 90.5
                    && [step.0, step.1].iter().all(|s| {
                        // More than a tenth of the body per sample is no map.
                        s.abs() > 1e-7 && s.abs() <= 36.0
                    })
            }
            Self::Stereographic {
                lon,
                at,
                step,
                radius,
                ..
            } => {
                lon.abs() <= 720.0
                    && radius > 1.0
                    && radius < 1e9
                    && at.0.abs() < 1e10
                    && at.1.abs() < 1e10
                    && [step.0, step.1]
                        .iter()
                        .all(|s| s.abs() > 1e-4 && s.abs() < radius)
            }
        };
        ensure!(fine, "a grid that is nowhere: {self:?}");
        Ok(())
    }

    /// Whether the last of `width` columns touches the first one.
    pub(super) fn goes_round(&self, width: usize) -> bool {
        match self {
            Self::Cylindrical { step, .. } => {
                (step.0.abs() * width as f64 - 360.0).abs() < step.0.abs() / 4.0
            }
            Self::Stereographic { .. } => false,
        }
    }

    /// Whether a pole is just beyond the first row, or the last one.
    pub(super) fn pole_beyond(&self, first: bool, height: usize) -> bool {
        match *self {
            Self::Cylindrical { lat, step, .. } => {
                let edge = if first {
                    lat - step.1 / 2.0
                } else {
                    lat + (height as f64 - 0.5) * step.1
                };
                (edge.abs() - 90.0).abs() < step.1.abs() / 4.0
            }
            Self::Stereographic { .. } => false,
        }
    }

    /// Column and row of a place. A cylindrical map that goes round has it
    /// within half a turn of its middle; `None`: on no map of this kind.
    pub fn place(&self, lon: f64, lat: f64) -> Option<(f64, f64)> {
        match *self {
            Self::Cylindrical {
                lon: l0,
                lat: p0,
                step,
            } => {
                let turn = 360.0 / step.0.abs();
                // The first column begins half a sample before its centre.
                let x = ((lon - l0) / step.0 + 0.5).rem_euclid(turn) - 0.5;
                Some((x, (lat - p0) / step.1))
            }
            Self::Stereographic {
                south,
                lon: l0,
                at,
                step,
                radius,
            } => {
                let up = if south { -lat } else { lat };
                // Far beyond the pole's half the plane is without use.
                if up < -10.0 {
                    return None;
                }
                let r = 2.0 * radius * (45.0 - up / 2.0).to_radians().tan();
                let (s, c) = (lon - l0).to_radians().sin_cos();
                let y = if south { r * c } else { -r * c };
                Some(((r * s - at.0) / step.0, (y - at.1) / step.1))
            }
        }
    }

    /// The latitude, by its absolute value, down to which a map of this size
    /// with a pole has all of its cap; `None` for other maps.
    pub fn reach(&self, width: usize, height: usize) -> Option<f64> {
        let Self::Stereographic {
            at, step, radius, ..
        } = *self
        else {
            return None;
        };
        let end = |at: f64, step: f64, n: usize| (at + step * (n as f64 - 1.0)).abs();
        let near = [
            at.0.abs(),
            at.1.abs(),
            end(at.0, step.0, width),
            end(at.1, step.1, height),
        ];
        let near = near.into_iter().fold(f64::INFINITY, f64::min);
        Some(90.0 - 2.0 * (near / (2.0 * radius)).atan().to_degrees())
    }

    /// Of a map with a pole: whether it is the southern one, and the latitude,
    /// by its absolute value, of its furthest corner.
    pub fn edge(&self, width: usize, height: usize) -> Option<(bool, f64)> {
        let Self::Stereographic {
            south,
            at,
            step,
            radius,
            ..
        } = *self
        else {
            return None;
        };
        let end = |at: f64, step: f64, n: usize| (at + step * (n as f64 - 1.0)).abs();
        let x = at.0.abs().max(end(at.0, step.0, width));
        let y = at.1.abs().max(end(at.1, step.1, height));
        let far = 2.0 * (x.hypot(y) / (2.0 * radius)).atan().to_degrees();
        Some((south, 90.0 - far))
    }

    /// Metres between samples along a meridian; for a stereographic map at the
    /// pole.
    pub fn spacing(&self, radius: f64) -> f64 {
        match self {
            Self::Cylindrical { step, .. } => step.1.abs().to_radians() * radius,
            Self::Stereographic { step, .. } => step.0.abs().min(step.1.abs()),
        }
    }
}
