//! Size and weight of a truck, and the limits of roads they are compared with.

use bytemuck::{Pod, Zeroable};
use serde::{Deserialize, Serialize};

/// A truck. Fields that are not given take the values of the usual one:
/// a tractor with a semi-trailer (see `docs/ROUTING.md`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)] // A misspelt height must not pass unnoticed.
pub struct Vehicle {
    /// Metres.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    /// Tonnes, with the load and the trailer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub weight: Option<f64>,
    /// Tonnes on the most loaded axle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub axle_load: Option<f64>,
    /// Carries dangerous goods.
    #[serde(default)]
    pub hazmat: bool,
}

impl Vehicle {
    pub const HEIGHT: f64 = 4.0;
    pub const WIDTH: f64 = 2.55;
    pub const LENGTH: f64 = 16.5;
    pub const WEIGHT: f64 = 40.0;
    pub const AXLE_LOAD: f64 = 10.0;

    /// In the units of [`Limits`], or `None` when a value is impossible.
    pub(crate) fn load(&self) -> Option<Load> {
        let whole = |v: Option<f64>, usual: f64, most: f64| -> Option<u16> {
            let v = v.unwrap_or(usual);
            // Rounded up, so that a vehicle never becomes smaller than it is;
            // the small number undoes the error of the binary fraction.
            (v > 0.0 && v <= most).then(|| (v * 100.0 - 1e-6).ceil() as u16)
        };
        let weight = whole(self.weight, Self::WEIGHT, 600.0)?;
        // An axle cannot carry more than the whole vehicle weighs.
        let usual = Self::AXLE_LOAD.min(self.weight.unwrap_or(Self::WEIGHT));
        let axle = whole(self.axle_load, usual, 600.0)?;
        if axle > weight {
            return None;
        }
        Some(Load {
            size: [
                whole(self.height, Self::HEIGHT, 20.0)?,
                whole(self.width, Self::WIDTH, 20.0)?,
                whole(self.length, Self::LENGTH, 200.0)?,
                weight,
                axle,
            ],
            hazmat: self.hazmat,
        })
    }
}

/// A checked vehicle: centimetres and units of 10 kg.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    size: [u16; 5],
    hazmat: bool,
}

impl Load {
    /// Does everything that stops the usual truck stop this one?
    pub fn is_usual_or_larger(&self) -> bool {
        let usual = Vehicle::default().load();
        usual.is_some_and(|u| self.size.iter().zip(&u.size).all(|(a, b)| a >= b))
    }
}

/// The largest vehicle a road lets through: height, width, length in cm,
/// weight and axle load in 10 kg. `MAX`: no limit is known.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Pod, Zeroable)]
pub struct Limits {
    pub size: [u16; 5],
    /// 0 — dangerous goods are forbidden, `MAX` — not.
    pub hazmat: u16,
}

pub const HEIGHT: usize = 0;
pub const WIDTH: usize = 1;
pub const LENGTH: usize = 2;
pub const WEIGHT: usize = 3;
pub const AXLE: usize = 4;

impl Default for Limits {
    fn default() -> Self {
        Self::NONE
    }
}

impl Limits {
    pub const NONE: Self = Self {
        size: [u16::MAX; 5],
        hazmat: u16::MAX,
    };

    pub fn is_none(&self) -> bool {
        *self == Self::NONE
    }

    /// Both limits at once.
    pub fn and(&self, o: &Self) -> Self {
        Self {
            size: std::array::from_fn(|i| self.size[i].min(o.size[i])),
            hazmat: self.hazmat.min(o.hazmat),
        }
    }

    /// Everything that passes `o` passes here too.
    pub fn covers(&self, o: &Self) -> bool {
        self.and(o) == *o
    }

    pub fn lets(&self, v: &Load) -> bool {
        self.size
            .iter()
            .zip(&v.size)
            .all(|(limit, own)| own <= limit)
            && (!v.hazmat || self.hazmat != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicles_are_checked() {
        assert!(Vehicle::default().load().is_some());
        let with = |f: fn(&mut Vehicle)| {
            let mut v = Vehicle::default();
            f(&mut v);
            v.load()
        };
        assert!(with(|v| v.height = Some(f64::NAN)).is_none());
        assert!(with(|v| v.width = Some(0.0)).is_none());
        assert!(with(|v| v.length = Some(-3.0)).is_none());
        assert!(with(|v| v.weight = Some(f64::INFINITY)).is_none());
        assert!(with(|v| (v.weight, v.axle_load) = (Some(5.0), Some(6.0))).is_none());
        // The usual axle load gives way to a small weight.
        let light = with(|v| v.weight = Some(3.5)).expect("light");
        assert_eq!(light.size[WEIGHT..], [350, 350]);
    }

    #[test]
    fn a_limit_equal_to_the_size_lets_through() {
        let mut l = Limits::NONE;
        for cm in 100..=500u16 {
            let v = Vehicle {
                height: Some(f64::from(cm) / 100.0),
                ..Vehicle::default()
            }
            .load()
            .expect("load");
            l.size[HEIGHT] = cm;
            assert!(l.lets(&v), "{cm}");
            l.size[HEIGHT] = cm - 1;
            assert!(!l.lets(&v), "{cm}");
        }
    }
}
