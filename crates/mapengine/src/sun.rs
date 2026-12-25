//! Direction to the Sun, for shaders and effects.

use crate::camera::{World, smoothstep};

/// Sine of 18 degrees: farther below the horizon the Sun gives no light.
pub const TWILIGHT: f64 = 0.309_016_994_374_947_4;

/// The place that has the Sun overhead, degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    pub lng: f64,
    pub lat: f64,
}

impl Sun {
    /// Axes of the Earth: x to 0° N 0° E, y to 0° N 90° E, z to the North Pole.
    pub fn globe(self) -> [f64; 3] {
        let (sin, cos) = self.lat.to_radians().sin_cos();
        let (s, c) = self.lng.to_radians().sin_cos();
        [cos * c, cos * s, sin]
    }

    /// Axes of the map at a place: x east, y south, z up.
    pub fn local(self, at: World) -> [f64; 3] {
        let [x, y, z] = self.globe();
        let (lng, lat) = at.to_lnglat();
        let (sin, cos) = lat.to_radians().sin_cos();
        let (s, c) = lng.to_radians().sin_cos();
        let out = x * c + y * s;
        [y * c - x * s, out * sin - z * cos, out * cos + z * sin]
    }

    /// Light at a place: 0 in the night, 1 in the day.
    pub fn daylight(self, at: World) -> f64 {
        smoothstep(-TWILIGHT, 0.0, self.local(at)[2])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) {
        assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-9), "{a:?} {b:?}");
    }

    #[test]
    fn the_sun_stands_where_it_should() {
        let noon = Sun { lng: 0.0, lat: 0.0 };
        let at = |lng, lat| World::from_lnglat(lng, lat);
        near(noon.local(at(0.0, 0.0)), [0.0, 0.0, 1.0]);
        // Evening in the east, morning in the west.
        near(noon.local(at(90.0, 0.0)), [-1.0, 0.0, 0.0]);
        near(noon.local(at(-90.0, 0.0)), [1.0, 0.0, 0.0]);
        // In the south of a northern place.
        let h = 0.5f64.sqrt();
        near(noon.local(at(0.0, 45.0)), [0.0, h, h]);
        near(
            Sun {
                lng: 90.0,
                lat: 0.0,
            }
            .globe(),
            [0.0, 1.0, 0.0],
        );
    }

    #[test]
    fn night_comes_through_twilight() {
        let s = Sun { lng: 0.0, lat: 0.0 };
        let light = |lng| s.daylight(World::from_lnglat(lng, 0.0));
        assert_eq!(light(30.0), 1.0);
        assert!((light(99.0) - 0.5).abs() < 0.05, "{}", light(99.0));
        assert_eq!(light(108.1), 0.0);
        assert_eq!(light(180.0), 0.0);
    }
}
