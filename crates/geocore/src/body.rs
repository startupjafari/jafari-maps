//! Celestial bodies with maps, and the frames that make their poles usable.
//!
//! The square Mercator world ends at 85°. On a sphere that is no limit: turned
//! so that a pole lies on its equator, the same projection, tiles and camera
//! show the pole as well as any other place. A [`Frame`] is such a turn.

/// Longitude grows to the east, -180..180. Latitude is planetocentric; on a
/// sphere there is no other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    pub id: &'static str,
    /// Radius of the sphere of its maps and zero of its heights, metres. For
    /// the Earth the mean radius: exact measures there use `geodesy`.
    pub radius: f64,
    /// Coordinate system of its data.
    pub crs: &'static str,
    /// Only on a sphere frames are exact.
    pub sphere: bool,
}

pub const EARTH: Body = Body {
    id: "earth",
    radius: crate::geodesy::EARTH_RADIUS,
    crs: "EPSG:4326",
    sphere: false,
};

/// Mean Earth/polar axis system. The sphere is that of the IAU, of LOLA and of
/// the LROC mosaics.
pub const MOON: Body = Body {
    id: "moon",
    radius: 1_737_400.0,
    crs: "IAU_2015:30100",
    sphere: true,
};

/// Another planet is another line here; nothing else asks for names of bodies.
pub const BODIES: &[Body] = &[EARTH, MOON];

/// A name comes when its landform is this large on the screen, pixels.
const LEGIBLE: f64 = 24.0;
/// So near, metres per pixel, that every landform has its name, also one of
/// unknown size.
const NEAR: f64 = 60.0;

/// Whether the map shows the name of a landform. `diameter` in metres, 0 when
/// it is not known.
pub fn legible(diameter: f64, metres_per_pixel: f64) -> bool {
    diameter >= LEGIBLE * metres_per_pixel || metres_per_pixel <= NEAR
}

/// The same for a landform that borrows the name of a larger neighbour: such
/// names say little, so they wait until the landform itself fills a good part
/// of the picture.
pub fn legible_minor(diameter: f64, metres_per_pixel: f64) -> bool {
    diameter >= 4.0 * LEGIBLE * metres_per_pixel || metres_per_pixel <= NEAR / 4.0
}

impl Body {
    /// Length of its equator, metres.
    pub fn circumference(&self) -> f64 {
        self.radius * std::f64::consts::TAU
    }

    /// First zoom of the tiles that carry the name of a landform, for
    /// [`legible`] on the equator. A world of zoom 0 is 512 pixels wide.
    pub fn name_zoom(&self, diameter: f64) -> u8 {
        let largest = (diameter / LEGIBLE).max(NEAR);
        let zoom = (self.circumference() / 512.0 / largest).log2();
        zoom.clamp(0.0, 24.0) as u8
    }

    pub fn by_id(id: &str) -> Option<&'static Body> {
        BODIES.iter().find(|b| b.id == id)
    }

    /// Along the great circle, metres.
    pub fn distance(&self, a: (f64, f64), b: (f64, f64)) -> f64 {
        let (p, q) = (vector(a.0, a.1), vector(b.0, b.1));
        let cross = [
            p[1] * q[2] - p[2] * q[1],
            p[2] * q[0] - p[0] * q[2],
            p[0] * q[1] - p[1] * q[0],
        ];
        self.radius * dot(cross, cross).sqrt().atan2(dot(p, q))
    }

    /// Of a ring of great circles, square metres; open or closed, in any
    /// direction. Of the two sides the smaller one, so a pole may be inside.
    pub fn area(&self, ring: &[(f64, f64)]) -> f64 {
        let v: Vec<_> = ring.iter().map(|p| vector(p.0, p.1)).collect();
        let Some(&o) = v.first() else { return 0.0 };
        // Van Oosterom and Strackee 1983: the solid angle of a triangle.
        let sum: f64 = v
            .windows(2)
            .map(|w| {
                let (a, b) = (w[0], w[1]);
                let triple = o[0] * (a[1] * b[2] - a[2] * b[1])
                    + o[1] * (a[2] * b[0] - a[0] * b[2])
                    + o[2] * (a[0] * b[1] - a[1] * b[0]);
                2.0 * triple.atan2(1.0 + dot(o, a) + dot(a, b) + dot(b, o))
            })
            .sum();
        let whole = 4.0 * std::f64::consts::PI;
        let part = sum.abs() % whole;
        part.min(whole - part) * self.radius * self.radius
    }
}

/// How a map is turned before the projection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Frame {
    /// North up, whole between 85° south and north.
    #[default]
    Main,
    /// The north pole is at 0, 0; longitude 180 lies above it.
    North,
    /// The south pole is at 0, 0; longitude 0 lies above it.
    South,
}

impl Frame {
    pub const ALL: [Frame; 3] = [Frame::Main, Frame::North, Frame::South];

    /// In paths, queries and names of files.
    pub fn id(self) -> &'static str {
        match self {
            Frame::Main => "main",
            Frame::North => "north",
            Frame::South => "south",
        }
    }

    pub fn by_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|f| f.id() == id)
    }

    fn turn(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        match self {
            Frame::Main => [x, y, z],
            Frame::North => [z, y, -x],
            Frame::South => [-z, y, x],
        }
    }

    fn back(self, [x, y, z]: [f64; 3]) -> [f64; 3] {
        match self {
            Frame::Main => [x, y, z],
            Frame::North => [-z, y, x],
            Frame::South => [z, y, -x],
        }
    }

    /// True longitude and latitude in degrees to those of the frame.
    pub fn forward(self, lon: f64, lat: f64) -> (f64, f64) {
        match self {
            Frame::Main => (lon, lat),
            _ => degrees(self.turn(vector(lon, lat))),
        }
    }

    /// Inverse of [`Frame::forward`].
    pub fn inverse(self, lon: f64, lat: f64) -> (f64, f64) {
        match self {
            Frame::Main => (lon, lat),
            _ => degrees(self.back(vector(lon, lat))),
        }
    }

    /// Where true north is at a true position: degrees clockwise from the
    /// north of the frame. A bearing in the frame is the true one plus this.
    pub fn north(self, lon: f64, lat: f64) -> f64 {
        if self == Frame::Main {
            return 0.0;
        }
        let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
        let north = self.turn([-sp * cl, -sp * sl, cp]);
        let (l, p) = self.forward(lon, lat);
        let ((sl, cl), (sp, cp)) = (l.to_radians().sin_cos(), p.to_radians().sin_cos());
        let ahead = dot(north, [-sp * cl, -sp * sl, cp]);
        dot(north, [-sl, cl, 0.0]).atan2(ahead).to_degrees()
    }
}

fn vector(lon: f64, lat: f64) -> [f64; 3] {
    let ((sl, cl), (sp, cp)) = (lon.to_radians().sin_cos(), lat.to_radians().sin_cos());
    [cp * cl, cp * sl, sp]
}

fn degrees([x, y, z]: [f64; 3]) -> (f64, f64) {
    (y.atan2(x).to_degrees(), z.atan2(x.hypot(y)).to_degrees())
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_landforms_come_with_their_size() {
        // Tycho, 85 km; a crater of 5 km; one of unknown size.
        assert_eq!([85e3, 5e3, 0.0].map(|d| MOON.name_zoom(d)), [2, 6, 8]);
        for d in [900e3, 85e3, 5e3, 0.0] {
            let z = f64::from(MOON.name_zoom(d)) + 1.0;
            assert!(legible(d, MOON.circumference() / 512.0 / z.exp2()));
        }
        assert!(!legible(5e3, 600.0));
        // Newton G, 67 km, on a map of the whole pole and of its surroundings.
        assert!(legible(67e3, 1300.0) && !legible_minor(67e3, 1300.0));
        assert!(legible_minor(67e3, 650.0) && legible_minor(0.0, 15.0));
    }

    fn near(a: (f64, f64), b: (f64, f64)) {
        assert!(
            (a.0 - b.0).abs() < 1e-9 && (a.1 - b.1).abs() < 1e-9,
            "{a:?} {b:?}"
        );
    }

    #[test]
    fn poles_are_in_the_middle_of_their_frames() {
        near(Frame::North.forward(0.0, 90.0), (0.0, 0.0));
        near(Frame::South.forward(0.0, -90.0), (0.0, 0.0));
        near(Frame::North.forward(180.0, 80.0), (0.0, 10.0));
        near(Frame::South.forward(0.0, -80.0), (0.0, 10.0));
        near(Frame::North.forward(90.0, 80.0), (10.0, 0.0));
        near(Frame::South.forward(90.0, -80.0), (10.0, 0.0));
    }

    #[test]
    fn a_frame_only_turns() {
        let places = [(12.5, 41.0), (-170.0, -88.7), (77.0, 89.9), (179.9, 3.0)];
        for f in Frame::ALL {
            assert_eq!(Frame::by_id(f.id()), Some(f));
            for p in places {
                let q = f.forward(p.0, p.1);
                near(f.inverse(q.0, q.1), p);
                let o = f.forward(-31.0, 15.0);
                let d = MOON.distance(p, (-31.0, 15.0));
                assert!((MOON.distance(q, o) - d).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn north_is_where_a_step_north_leads() {
        for f in Frame::ALL {
            for (lon, lat) in [(30.0, 75.0), (-120.0, -82.0), (5.0, -60.0), (170.0, 88.0)] {
                let (a, b) = (f.forward(lon, lat), f.forward(lon, lat + 1e-4));
                let east = (b.0 - a.0) * a.1.to_radians().cos();
                let seen = east.atan2(b.1 - a.1).to_degrees();
                assert!((seen - f.north(lon, lat)).abs() < 0.01, "{f:?} {lon} {lat}");
            }
        }
    }

    #[test]
    fn measures_of_the_moon() {
        // A quarter of a great circle, over the pole.
        let quarter = MOON.radius * std::f64::consts::FRAC_PI_2;
        assert!((MOON.distance((0.0, 45.0), (180.0, 45.0)) - quarter).abs() < 1e-3);
        // An eighth of the sphere.
        let eighth = MOON.radius.powi(2) * std::f64::consts::FRAC_PI_2;
        let ring = [(0.0, 0.0), (90.0, 0.0), (0.0, 90.0)];
        assert!((MOON.area(&ring) / eighth - 1.0).abs() < 1e-12);
        // Round a pole: the cap, a little less for the straight sides.
        let ring: Vec<_> = (0..360).map(|l| (f64::from(l) - 180.0, -80.0)).collect();
        let cap = std::f64::consts::TAU * MOON.radius.powi(2) * (1.0 - 80f64.to_radians().sin());
        assert!((MOON.area(&ring) / cap - 1.0).abs() < 1e-3);
        assert_eq!(MOON.area(&[]), 0.0);
        assert_eq!(Body::by_id("moon"), Some(&MOON));
        assert_eq!(Body::by_id("cheese"), None);
    }
}
