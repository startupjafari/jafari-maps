//! Distances, bearings and areas on the Earth.

use crate::Coord;

/// IUGG mean Earth radius in metres.
pub const EARTH_RADIUS: f64 = 6_371_008.8;
const A: f64 = 6_378_137.0;
const F: f64 = 1.0 / 298.257_223_563;

/// Great-circle distance in metres. Fast; within 0.6 % of the ellipsoid.
pub fn haversine(a: Coord, b: Coord) -> f64 {
    let (la, lb) = (a.lat_deg().to_radians(), b.lat_deg().to_radians());
    let dlat = lb - la;
    let dlon = (b.lon_deg() - a.lon_deg()).to_radians();
    let h = (dlat / 2.0).sin().powi(2) + la.cos() * lb.cos() * (dlon / 2.0).sin().powi(2);
    2.0 * EARTH_RADIUS * h.sqrt().min(1.0).asin()
}

/// Vincenty distance on WGS84 in metres (sub-millimetre). Falls back to the
/// great circle for nearly antipodal points, where the iteration diverges.
pub fn distance(a: Coord, b: Coord) -> f64 {
    if a == b {
        return 0.0;
    }
    let pb = A * (1.0 - F);
    let l = (b.lon_deg() - a.lon_deg()).to_radians();
    let (su1, cu1) = ((1.0 - F) * a.lat_deg().to_radians().tan())
        .atan()
        .sin_cos();
    let (su2, cu2) = ((1.0 - F) * b.lat_deg().to_radians().tan())
        .atan()
        .sin_cos();
    let mut lam = l;
    for _ in 0..100 {
        let (sl, cl) = lam.sin_cos();
        let ss = ((cu2 * sl).powi(2) + (cu1 * su2 - su1 * cu2 * cl).powi(2)).sqrt();
        if ss == 0.0 {
            return 0.0;
        }
        let cs = su1 * su2 + cu1 * cu2 * cl;
        let sigma = ss.atan2(cs);
        let sa = cu1 * cu2 * sl / ss;
        let c2a = 1.0 - sa * sa;
        let c2sm = if c2a == 0.0 {
            0.0
        } else {
            cs - 2.0 * su1 * su2 / c2a
        };
        let c = F / 16.0 * c2a * (4.0 + F * (4.0 - 3.0 * c2a));
        let prev = lam;
        let inner = c2sm + c * cs * (-1.0 + 2.0 * c2sm * c2sm);
        lam = l + (1.0 - c) * F * sa * (sigma + c * ss * inner);
        if (lam - prev).abs() < 1e-12 {
            let u2 = c2a * (A * A - pb * pb) / (pb * pb);
            let ka = 1.0 + u2 / 16384.0 * (4096.0 + u2 * (-768.0 + u2 * (320.0 - 175.0 * u2)));
            let kb = u2 / 1024.0 * (256.0 + u2 * (-128.0 + u2 * (74.0 - 47.0 * u2)));
            let ds = kb
                * ss
                * (c2sm
                    + kb / 4.0
                        * (cs * (-1.0 + 2.0 * c2sm * c2sm)
                            - kb / 6.0
                                * c2sm
                                * (-3.0 + 4.0 * ss * ss)
                                * (-3.0 + 4.0 * c2sm * c2sm)));
            return pb * ka * (sigma - ds);
        }
    }
    haversine(a, b)
}

/// Initial bearing in degrees, 0 = north, clockwise, in `[0, 360)`.
pub fn bearing(a: Coord, b: Coord) -> f64 {
    let (la, lb) = (a.lat_deg().to_radians(), b.lat_deg().to_radians());
    let dlon = (b.lon_deg() - a.lon_deg()).to_radians();
    let y = dlon.sin() * lb.cos();
    let x = la.cos() * lb.sin() - la.sin() * lb.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// Length of a polyline on WGS84 in metres.
pub fn length(line: &[Coord]) -> f64 {
    line.windows(2).map(|w| distance(w[0], w[1])).sum()
}

/// Area of a ring in square metres on the equal-area (authalic) sphere of
/// WGS84. Orientation does not matter; the ring may be open or closed.
pub fn ring_area(ring: &[Coord]) -> f64 {
    if ring.len() < 3 {
        return 0.0;
    }
    let e2 = F * (2.0 - F);
    let e = e2.sqrt();
    // Sine of the authalic latitude, scaled so that the poles map to ±1.
    let q = |s: f64| {
        (1.0 - e2) * (s / (1.0 - e2 * s * s) - ((1.0 - e * s) / (1.0 + e * s)).ln() / (2.0 * e))
    };
    let qp = q(1.0);
    let r2 = A * A * qp / 2.0;
    let sum: f64 = (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            let dlon = (b.lon_deg() - a.lon_deg()).to_radians();
            let s = |c: Coord| q(c.lat_deg().to_radians().sin()) / qp;
            dlon * (s(a) + s(b)) / 2.0
        })
        .sum();
    (sum * r2).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_published_vincenty_example() {
        // Flinders Peak to Buninyong, Geoscience Australia: 54 972.271 m
        // on GRS80, whose flattening differs from WGS84 only in the 9th digit.
        let a = Coord::from_degrees(144.424_867_889, -37.951_033_417);
        let b = Coord::from_degrees(143.926_495_528, -37.652_821_139);
        assert!(
            (distance(a, b) - 54_972.271).abs() < 0.03,
            "{}",
            distance(a, b)
        );
        assert!((bearing(a, b) - 306.868).abs() < 0.2);
    }

    #[test]
    fn area_of_an_octant_is_an_eighth_of_the_earth() {
        // Dense along the parallels is not needed: edges follow meridians/equator.
        let ring = [
            Coord::from_degrees(0.0, 0.0),
            Coord::from_degrees(90.0, 0.0),
            Coord::from_degrees(90.0, 90.0),
            Coord::from_degrees(0.0, 90.0),
        ];
        let earth = 510_065_621_724_089.0;
        assert!((ring_area(&ring) / (earth / 8.0) - 1.0).abs() < 1e-6);
    }
}
