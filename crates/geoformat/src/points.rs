//! The points of a feature block, version 2: every coordinate is coded against
//! the shape so far. Without loss, like the rest of the file.
//!
//! What saves the space: houses have right angles, neighbours share points,
//! and the length of a step is like the one before it.
//!
//! One function, [`walk`], serves both directions, see [`Coder`].

use crate::Result;
#[cfg(feature = "native")]
use crate::entropy::Encoder;
use crate::entropy::{Coder, Decoder, State};
use geocore::Coord;
use geocore::varint::Corrupt;
use std::collections::HashMap;

/// A run of points of one feature.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part {
    pub len: usize,
    pub kind: Kind,
    /// The first of its feature.
    pub first: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Point,
    Line,
    Area,
    Building,
}

// ---------------------------------------------------------------- contexts --

/// A tree of 6 bits for the length, the two bits after the leading one for
/// each length, and the sign.
const NUMBER: usize = 64 + 64 * 3;
const SIGNED: usize = NUMBER + 9;
/// Classes of the size of a step.
const SIZES: usize = 12;

const KNOWN: usize = 0;
const BACK: usize = KNOWN + 4 * 4 * 2;
const NEXT: usize = BACK + NUMBER;
const START: usize = NEXT + 3;
const STEP: usize = START + 4 * 2 * 2 * SIGNED;
const MINOR: usize = STEP + 4 * SIZES * SIGNED;
const TURN: usize = MINOR + 4 * SIZES * SIGNED;
const REST: usize = TURN + 4 * 5 * SIZES * SIGNED;
const CLOSE: usize = REST;
const PARALLEL: usize = CLOSE + 2 * SIZES * SIGNED;
const CONTEXTS: usize = PARALLEL + 3 + SIZES * SIGNED;

/// Nothing is known about a bit at first; a block has enough points to learn.
const FRESH: State = 0x8000 << 16;

fn size_class(v: u64) -> usize {
    ((64 - v.leading_zeros()) as usize)
        .saturating_sub(4)
        .min(SIZES - 1)
}

#[inline]
fn number<C: Coder>(c: &mut C, context: usize, v: u64) -> u64 {
    let len = 64 - v.leading_zeros();
    let mut node = 1;
    for i in (0..6).rev() {
        let bit = c.bit(context + node as usize, len >> i & 1 == 1);
        node = node << 1 | u32::from(bit);
    }
    let len = node - 64;
    if len < 2 {
        return u64::from(len);
    }
    let context = context + 64 + 3 * len as usize;
    let (mut out, mut left, mut node) = (1u64, len - 1, 0);
    while left > 0 && node < 3 {
        left -= 1;
        let bit = c.bit(context + node, v >> left & 1 == 1);
        out = out << 1 | u64::from(bit);
        node = node * 2 + 1 + usize::from(bit);
    }
    out << left | c.raw(v & ((1 << left) - 1), left)
}

/// `turn` is a context for the sign, below 9.
#[inline]
fn signed<C: Coder>(c: &mut C, context: usize, turn: usize, v: i64) -> i64 {
    let size = number(c, context, v.unsigned_abs()) as i64;
    if size != 0 && c.bit(context + NUMBER + turn, v < 0) {
        size.wrapping_neg()
    } else {
        size
    }
}

// ---------------------------------------------------------------- geometry --

type V = [i64; 2];

fn sub(a: Coord, b: Coord) -> V {
    [
        i64::from(a.lon) - i64::from(b.lon),
        i64::from(a.lat) - i64::from(b.lat),
    ]
}

/// The square of the cosine of a latitude: how much shorter a degree of
/// longitude is. Only basic operations, so that every machine gets the same.
fn squeeze(lat: i64) -> f64 {
    let x = lat as f64 / 1e7 / 180.0 * std::f64::consts::PI;
    let s = x * x;
    let cos = 1.0 - s / 2.0 * (1.0 - s / 12.0 * (1.0 - s / 30.0 * (1.0 - s / 56.0)));
    cos * cos
}

/// The step that ends at a right angle to `side`: one component from the
/// other. `known` is the component on `axis`.
fn across(side: V, axis: usize, known: i64, k: f64) -> i64 {
    let weight = [k, 1.0];
    let o = 1 - axis;
    let v = -(known as f64) * side[axis] as f64 * weight[axis] / (side[o] as f64 * weight[o]);
    round(v)
}

/// Points of the block so far, and where each was seen last.
#[derive(Default)]
struct Seen {
    at: HashMap<Coord, u32>,
}

/// `unit`: how many 1e-7 degrees there are in a step of the coordinates.
fn walk<C: Coder>(
    c: &mut C,
    parts: &[Part],
    given: &[Coord],
    unit: i64,
) -> Result<Vec<Coord>, Corrupt> {
    let mut out: Vec<Coord> = Vec::new();
    let mut seen = Seen::default();
    let mut start = Coord::default();
    // The first side of the house before.
    let mut street = [0i64; 2];
    let mut parallel = 0;
    let points = parts.iter().try_fold(0usize, |n, p| n.checked_add(p.len));
    if points.is_none_or(|n| n > crate::features::MAX_POINTS) {
        return Err(Corrupt("point count"));
    }
    for p in parts {
        let kind = p.kind as usize;
        let from = out.len();
        // The last point known already, and the way it went.
        let mut follow: Option<(usize, i64)> = None;
        let mut knew = 0;
        for i in 0..p.len {
            if c.starved() {
                return Err(Corrupt("points"));
            }
            let n = out.len();
            let real = given.get(n).copied().unwrap_or_default();
            // One of the points before?
            let place = match i {
                0 => 0,
                1 => 1,
                _ if i + 1 == p.len => 3,
                _ => 2,
            };
            let old = seen.at.get(&real).copied();
            let known = c.bit(KNOWN + (kind * 4 + place) * 2 + knew, old.is_some());
            knew = usize::from(known);
            let at = if known {
                let old = old.unwrap_or_default() as usize;
                let mut found = None;
                if let Some((last, way)) = follow {
                    for (k, w) in [way, -way].into_iter().enumerate() {
                        let guess = last as i64 + w;
                        let guess = usize::try_from(guess).ok().filter(|g| *g < n);
                        if let Some(g) = guess
                            && c.bit(NEXT + k, given.get(n) == Some(&out[g]) && !given.is_empty())
                        {
                            found = Some((g, w));
                            break;
                        }
                    }
                }
                let (j, way) = match found {
                    Some(f) => f,
                    None => {
                        let back = number(c, BACK, (n - old.min(n)) as u64) as usize;
                        let j = n.checked_sub(back).filter(|j| *j < n);
                        (j.ok_or(Corrupt("point reference"))?, 1)
                    }
                };
                follow = Some((j, way));
                out[j]
            } else {
                follow = None;
                match i {
                    0 => {
                        let base = START + (kind * 2 + usize::from(p.first)) * 2 * SIGNED;
                        let d = sub(real, start);
                        plus(
                            start,
                            [signed(c, base, 0, d[0]), signed(c, base + SIGNED, 0, d[1])],
                        )?
                    }
                    1 if p.kind == Kind::Building => {
                        beside(c, street, start, real, &mut parallel, unit)?
                    }
                    _ => step(c, p, i, &out[from..], real, unit)?,
                }
            };
            if i == 0 {
                start = at;
            } else if i == 1 && p.kind == Kind::Building {
                street = sub(at, start);
            }
            if !given.is_empty() {
                seen.at.insert(at, n as u32);
            }
            out.push(at);
        }
    }
    Ok(out)
}

fn plus(a: Coord, d: V) -> Result<Coord, Corrupt> {
    let add = |v: i32, d: i64| {
        let v = i64::from(v).checked_add(d)?;
        i32::try_from(v).ok()
    };
    match (add(a.lon, d[0]), add(a.lat, d[1])) {
        (Some(lon), Some(lat)) => Ok(Coord::new(lon, lat)),
        _ => Err(Corrupt("coordinate range")),
    }
}

/// The end of the first side of a house. It goes along the first side of the
/// house before or across it.
fn beside<C: Coder>(
    c: &mut C,
    street: V,
    last: Coord,
    real: Coord,
    parallel: &mut usize,
    unit: i64,
) -> Result<Coord, Corrupt> {
    let d = sub(real, last);
    let k = squeeze(i64::from(last.lat) * unit);
    let cos = k.sqrt();
    // A side at a right angle to the other one.
    let turned = [
        round(-(street[1] as f64) / cos),
        round(street[0] as f64 * cos),
    ];
    // How far from a right angle with the side, in metres of any length.
    let off = |side: V| (d[0] as f64 * side[0] as f64 * k + d[1] as f64 * side[1] as f64).abs();
    let along = c.bit(PARALLEL + *parallel, off(turned) < off(street));
    *parallel = usize::from(along);
    let side = if along { turned } else { street };
    let axis = usize::from(side[0] as f64 * side[0] as f64 * k > side[1] as f64 * side[1] as f64);
    let a = signed(c, STEP + 3 * SIZES * SIGNED, axis, d[axis]);
    let guess = across(side, axis, a, k);
    let len = size_class(a.unsigned_abs());
    let b = signed(
        c,
        PARALLEL + 3 + len * SIGNED,
        usize::from(along),
        d[1 - axis].wrapping_sub(guess),
    );
    let b = b.wrapping_add(guess);
    plus(last, if axis == 0 { [a, b] } else { [b, a] })
}

fn round(v: f64) -> i64 {
    // A cast to an integer cuts off the same everywhere.
    if v.is_finite() {
        (v + if v < 0.0 { -0.5 } else { 0.5 }) as i64
    } else {
        0
    }
}

/// A point after others of its part.
#[inline]
fn step<C: Coder>(
    c: &mut C,
    p: &Part,
    i: usize,
    part: &[Coord],
    real: Coord,
    unit: i64,
) -> Result<Coord, Corrupt> {
    let kind = p.kind as usize;
    let last = part[i - 1];
    let d = sub(real, last);
    let sign = |v: i64| (v.signum() + 1) as usize;
    if i == 1 {
        let x = signed(c, STEP + kind * SIZES * SIGNED, 0, d[0]);
        let y = signed(
            c,
            MINOR + (kind * SIZES + size_class(x.unsigned_abs())) * SIGNED,
            sign(x),
            d[1],
        );
        return plus(last, [x, y]);
    }
    let side = sub(last, part[i - 2]);
    let k = squeeze(i64::from(last.lat) * unit);
    if p.kind == Kind::Building && i + 1 == p.len && i >= 3 {
        // The corner between the last side and the first point: the foot of
        // the first point on the line across the last side.
        let to = sub(part[0], last);
        let (sx, sy) = (side[0] as f64, side[1] as f64);
        let t = (to[0] as f64 * sx * k + to[1] as f64 * sy) / (sx * sx * k + sy * sy);
        let guess = [to[0] - round(t * sx), to[1] - round(t * sy)];
        let base = CLOSE;
        let x = signed(c, base, 0, d[0].wrapping_sub(guess[0]));
        let y = signed(
            c,
            base + (SIZES + size_class(x.unsigned_abs() << 3)) * SIGNED,
            sign(x),
            d[1].wrapping_sub(guess[1]),
        );
        return plus(last, [x.wrapping_add(guess[0]), y.wrapping_add(guess[1])]);
    }
    // The longer component first: the angle tells the other.
    let metric = (side[0] as f64) * (side[0] as f64) * k > (side[1] as f64) * (side[1] as f64);
    let size = size_class(side[0].unsigned_abs() + side[1].unsigned_abs());
    if p.kind == Kind::Building {
        let axis = usize::from(metric);
        let o = 1 - axis;
        // The side before the last one has the same direction and often the
        // same length.
        let before = if i >= 3 {
            sub(part[i - 2], part[i - 3])
        } else {
            [0, 0]
        };
        let turn = sign(before[axis]) * 3 + sign(side[axis]);
        let len = if i >= 3 {
            size_class(before[0].unsigned_abs() + before[1].unsigned_abs())
        } else {
            size
        };
        let a = signed(c, STEP + (kind * SIZES + len) * SIGNED, turn, d[axis]);
        let guess = across(side, axis, a, k);
        let len = size_class(a.unsigned_abs());
        let b = signed(
            c,
            TURN + (kind * 5 * SIZES + len) * SIGNED,
            sign(a),
            d[o].wrapping_sub(guess),
        );
        let b = b.wrapping_add(guess);
        return plus(last, if axis == 0 { [a, b] } else { [b, a] });
    }
    // Straight on: the longer component of the last step first.
    let axis = usize::from(!metric);
    let o = 1 - axis;
    let a = signed(
        c,
        STEP + (kind * SIZES + size) * SIGNED,
        sign(side[axis]),
        d[axis],
    );
    // How steep the last step was, in fifths.
    let steep = (side[o].unsigned_abs() * 5 / side[axis].unsigned_abs().max(1)).min(4) as usize;
    let len = size_class(a.unsigned_abs());
    let turn = sign(side[o]) * 3 + if (a < 0) == (side[axis] < 0) { 1 } else { 0 };
    let b = signed(
        c,
        TURN + ((kind * 5 + steep) * SIZES + len) * SIGNED,
        turn,
        d[o],
    );
    plus(last, if axis == 0 { [a, b] } else { [b, a] })
}

#[cfg(feature = "native")]
pub(crate) fn encode(parts: &[Part], points: &[Coord], unit: u16) -> Vec<u8> {
    let mut c = Encoder::new(&vec![FRESH; CONTEXTS]);
    walk(&mut c, parts, points, unit.into()).expect("real points");
    c.finish()
}

pub(crate) fn decode(parts: &[Part], data: &[u8], unit: u16) -> Result<Vec<Coord>, Corrupt> {
    let mut c = Decoder::new(&vec![FRESH; CONTEXTS], data);
    let out = walk(&mut c, parts, &[], unit.into())?;
    c.finish()?;
    Ok(out)
}
