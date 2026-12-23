//! How steepness changes the time on foot and by bicycle. The model and its
//! sources are in `docs/ROUTING.md`.

use crate::cost::{BIKE, FOOT};
use crate::format::{Seg, class, flag};

/// Slopes are kept in steps of 0.1 %, so a level road costs exactly what it
/// did without heights.
pub const STEPS: f64 = 1000.0;
/// Roads are not steeper; such values are errors of the terrain model.
const STEEPEST: i32 = 700;
/// Stored factors: 1024 is the time on the level.
pub const LEVEL: u16 = 1024;

const G: f64 = 9.81;
/// Rider, bicycle and bag, kg.
const MASS: f64 = 90.0;
/// Half of air density by drag area, upright position, kg/m.
const DRAG: f64 = 0.36;
/// Rolling resistance of an ordinary bicycle on asphalt.
const ROLLING: f64 = 0.008;
/// The speed on level asphalt the rider's power is derived from, m/s.
const CRUISE: f64 = 16.0 / 3.6;
/// Riders work this much harder uphill (150 W and 250 W in Parkin, Rotheram).
const EFFORT: f64 = 250.0 / 150.0;
/// ... once gravity takes twice as much force as riding on the level does,
/// about 3 % on asphalt. Downhill they stop pedalling at the same value.
const FULL_EFFORT: f64 = 2.0;
/// Below this speed a bicycle does not keep its balance.
const STABLE: f64 = 4.0 / 3.6;
/// Speed of pushing a bicycle on the level.
const PUSH: f64 = 4.0 / 3.6;
/// Downhill riders let the speed grow this much and then brake.
const DESCENT: f64 = 1.5;
/// Grip used for braking: the same stopping distance needs a lower speed on
/// a steeper slope.
const GRIP: f64 = 0.5;

/// Walking speed on a slope relative to the level (Tobler, 1993).
fn tobler(slope: f64) -> f64 {
    (-3.5 * ((slope + 0.05).abs() - 0.05)).exp()
}

/// Force of gravity along the road, N.
fn gravity(slope: f64) -> f64 {
    MASS * G * slope / slope.hypot(1.0)
}

/// Riding speed that `power` watts keep up; `roll` is the resistance in N.
fn balance(power: f64, roll: f64, slope: f64) -> f64 {
    let climb = gravity(slope);
    let (mut lo, mut hi) = (0.0, 40.0);
    for _ in 0..50 {
        let v: f64 = (lo + hi) / 2.0;
        if v * (roll + climb + DRAG * v * v) < power {
            lo = v;
        } else {
            hi = v;
        }
    }
    lo
}

/// Speed by bicycle, m/s, where it is `level` without a slope.
fn bicycle(level: f64, slope: f64) -> f64 {
    if slope == 0.0 {
        return level;
    }
    let push = level.min(PUSH) * tobler(slope);
    if level <= PUSH + 1e-9 {
        return push;
    }
    let power = CRUISE * (MASS * G * ROLLING + DRAG * CRUISE * CRUISE);
    // A slow surface resists as much as it takes to slow the same rider down.
    let roll = (power / level - DRAG * level * level).max(1.0);
    let pull = (gravity(slope) / (power / level) / FULL_EFFORT).clamp(-1.0, 1.0);
    let ride = if slope > 0.0 {
        let effort = 1.0 + (EFFORT - 1.0) * pull;
        balance(power * effort, roll, slope)
    } else {
        let safe = level * DESCENT * (1.0 + slope / GRIP).max(0.0).sqrt();
        balance(power * (1.0 + pull), roll, slope).min(safe)
    };
    if ride < STABLE.min(level) { push } else { ride }
}

/// Time factors by slope for every speed in use.
pub struct Factors {
    foot: Vec<f64>,
    steps: Vec<f64>,
    bike: Vec<Vec<f64>>,
}

impl Factors {
    pub fn new() -> Self {
        let row = |f: &dyn Fn(f64) -> f64| -> Vec<f64> {
            (-STEEPEST..=STEEPEST)
                .map(|s| f(f64::from(s) / STEPS))
                .collect()
        };
        Self {
            foot: row(&|s| 1.0 / tobler(s)),
            // The speed on steps already includes the climb.
            steps: row(&|s| (0.5 / tobler(s)).max(1.0)),
            bike: (0..=255u8)
                .map(|v| {
                    let level = f64::from(v.max(1)) * 0.2 / 3.6;
                    row(&|s| level / bicycle(level, s))
                })
                .collect(),
        }
    }

    /// Time relative to the level over pieces of equal length. `slopes` are
    /// those along the geometry.
    pub fn of(&self, s: &Seg, profile: usize, dir: usize, slopes: &[i32]) -> u16 {
        let table = match profile {
            FOOT if s.class == class::STEPS => &self.steps,
            FOOT => &self.foot,
            BIKE => &self.bike[s.speed[BIKE * 2 + dir] as usize],
            _ => return LEVEL,
        };
        if s.flags & flag::FERRY != 0 || slopes.is_empty() {
            return LEVEL;
        }
        let sign = if dir == 0 { 1 } else { -1 };
        let sum: f64 = slopes
            .iter()
            .map(|v| table[((v * sign).clamp(-STEEPEST, STEEPEST) + STEEPEST) as usize])
            .sum();
        let mean = sum / slopes.len() as f64;
        (mean * f64::from(LEVEL)).round().clamp(1.0, 65535.0) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kmh(level: f64, slope: f64) -> f64 {
        bicycle(level / 3.6, slope) * 3.6
    }

    #[test]
    fn walking_follows_tobler() {
        // 6·exp(-3.5·|s + 0.05|) km/h; 5.04 on the level.
        for (s, v) in [(0.0f64, 5.037), (-0.05, 6.0), (0.10, 3.55), (-0.30, 2.5)] {
            let formula = 6.0 * (-3.5 * (s + 0.05).abs()).exp();
            assert!((formula - v).abs() < 0.01, "{formula}");
            assert!((tobler(s) * 5.037 - v).abs() < 0.01);
        }
    }

    #[test]
    fn bicycle_climbs_slowly_and_descends_safely() {
        for level in [5.0, 8.0, 10.0, 12.0, 16.0, 18.0] {
            assert!((kmh(level, 0.0) - level).abs() < 1e-9);
            // Continuous near the level, never faster for being steeper.
            assert!((kmh(level, 0.001) / level - 1.0).abs() < 0.05);
            assert!((kmh(level, -0.001) / level - 1.0).abs() < 0.05);
            for i in 0..500 {
                let s = f64::from(i) / 1000.0;
                assert!(kmh(level, s + 0.001) <= kmh(level, s) + 1e-9, "{level} {s}");
                assert!(kmh(level, -s) <= level * DESCENT);
                // There and back is no faster than on the level, within 1 %.
                let both = level / kmh(level, s) + level / kmh(level, -s);
                assert!(both >= 1.98, "{level} {s}: {both}");
            }
        }
        // Parkin, Rotheram: 22 km/h on the level becomes 25 at 3 % down.
        assert!((1.05..=1.5).contains(&(kmh(16.0, -0.03) / 16.0)));
        assert!((6.0..9.0).contains(&kmh(16.0, 0.05)), "{}", kmh(16.0, 0.05));
        // A very steep street is climbed on foot.
        assert!((kmh(16.0, 0.2) - 4.0 * tobler(0.2)).abs() < 1e-9);
        assert!((kmh(4.0, 0.1) - 4.0 * tobler(0.1)).abs() < 1e-9);
    }
}
