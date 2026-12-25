//! Points of the globe as vectors: no poles and no 180th meridian.

use geocore::Coord;

pub type Vector = [f64; 3];

pub fn of(lon: f64, lat: f64) -> Vector {
    let (sin, cos) = lat.to_radians().sin_cos();
    let (y, x) = lon.to_radians().sin_cos();
    [cos * x, cos * y, sin]
}

pub fn degrees([x, y, z]: Vector) -> [f64; 2] {
    [y.atan2(x).to_degrees(), z.atan2(x.hypot(y)).to_degrees()]
}

pub fn coord(v: Vector) -> Coord {
    let [lon, lat] = degrees(v);
    Coord::from_degrees(lon, lat)
}

pub fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn sum(all: &[(f64, Vector)]) -> Vector {
    std::array::from_fn(|i| all.iter().map(|(k, v)| k * v[i]).sum())
}

pub fn unit(v: Vector) -> Vector {
    let n = dot(v, v).sqrt();
    v.map(|x| x / n)
}

/// Of a triangle on the unit sphere, positive counterclockwise.
/// Van Oosterom and Strackee, "The solid angle of a plane triangle", 1983;
/// from differences, or the smallest cells would lose their digits.
pub fn area(a: Vector, b: Vector, c: Vector) -> f64 {
    let (u, v) = (sum(&[(1.0, b), (-1.0, a)]), sum(&[(1.0, c), (-1.0, a)]));
    let cross = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    2.0 * dot(a, cross).atan2(1.0 + dot(a, b) + dot(b, c) + dot(c, a))
}
