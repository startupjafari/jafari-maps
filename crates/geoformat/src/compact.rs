//! Tile blobs, version 2: the same content as version 1, but every number is
//! coded against what was seen around it. All probabilities start from values
//! learnt on real tiles (`tile_prior.bin`, a part of the format).
//!
//! One function, [`walk`], serves both directions, see [`Coder`].

use crate::Result;
use crate::entropy::{Coder, Decoder, State, states};
use crate::tile::{BUFFER, EXTENT, Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use geocore::varint::Corrupt;
use geocore::{Class, FeatureId, Layer};
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::LazyLock;

/// Coordinates of real tiles stay near the tile.
const REACH: i32 = 1 << 20;
/// Features, parts, points and attributes in one tile: a small file must not
/// unpack into all memory. A likely bit costs next to nothing here, so the
/// length of the file limits nothing by itself.
const MAX_ELEMENTS: usize = 4 << 20;
/// Bytes of the texts of one tile, repeated ones counted every time.
const MAX_TEXT: usize = 64 << 20;

// ---------------------------------------------------------------- contexts --

/// Any number: a tree of 6 bits for its length, then the two bits after the
/// leading one for each length.
const NUMBER: usize = 64 + 32 * 3;
const SIGNED: usize = NUMBER + 1;

/// Length of a coordinate step; the last two values mean "exactly on the near
/// or the far edge of the buffer", where clipping puts many points.
const STEPS: usize = 32;
const NEAR: u32 = 30;
const FAR: u32 = 31;
const EDGE: [i32; 2] = [-BUFFER, EXTENT + BUFFER];

/// Kinds of geometry; first points of parts have their own statistics.
const SHAPES: usize = 5;
const ROWS: usize = 2 * SHAPES;
const BUILDING: usize = 4;
/// Size classes of steps, see [`size_class`].
const SIZES: usize = 8;

const LAYERS: usize = 12;
/// Known attribute keys; then "another key" and "no more keys".
const KEYS: [&str; 15] = [
    "name",
    "name:kk",
    "name:ru",
    "name:en",
    keys::HEIGHT,
    keys::MIN_HEIGHT,
    keys::LEVEL,
    keys::TUNNEL,
    keys::BRIDGE,
    keys::ONEWAY,
    keys::REF,
    keys::RANK,
    keys::CAPITAL,
    keys::HOUSE,
    keys::ELEVATION,
];
const OTHER_KEY: usize = 15;
const NO_KEY: usize = 16;
/// Before the first key; also the number of keys above.
const FIRST_KEY: usize = 17;

const LAYER: usize = 0;
const COUNT: usize = LAYER + 16 * 16;
const KIND: usize = COUNT + LAYERS * NUMBER;
const ID: usize = KIND + LAYERS * 4 * 4;
const SAME_CLASS: usize = ID + LAYERS * SIGNED;
const CLASS: usize = SAME_CLASS + LAYERS;
const GEOM: usize = CLASS + LAYERS * 256;
const PARTS: usize = GEOM + LAYERS * 4;
const LEN: usize = PARTS + LAYERS * NUMBER;
const KEY: usize = LEN + LAYERS * NUMBER;
const INT: usize = KEY + 4 * 18 * 32;
const TYPE: usize = INT + 16 * SIGNED;
const REF: usize = TYPE + 16;
const FOLLOW: usize = REF + NUMBER;
const FIRST: usize = FOLLOW + SHAPES * 3;
const SECOND: usize = FIRST + ROWS * SIZES * 3 * STEPS;
const MANTISSA: usize = SECOND + ROWS * SIZES * 3 * STEPS;
const SIGN: usize = MANTISSA + ROWS * 2 * STEPS * 3;
const CORNER: usize = SIGN + ROWS * 36;
const TEXT: usize = CORNER + 3 * SIZES * SIGNED;
const TEXT_BITS: u32 = 14;
pub(crate) const CONTEXTS: usize = TEXT + (1 << TEXT_BITS);

static PRIOR: &[u8; CONTEXTS] = include_bytes!("tile_prior.bin");
/// Made at the first use: the program stays 160 KB smaller than with a table.
static STATES: LazyLock<Vec<State>> = LazyLock::new(|| states(PRIOR));

fn shape(layer: usize) -> usize {
    match layer {
        1 => 0,
        2 => 1,
        3 | 8 => 2,
        4 => BUILDING,
        _ => 3,
    }
}

fn size_class(len: u32) -> usize {
    match len {
        NEAR | FAR => 7,
        n => (n as usize).div_ceil(2).min(6),
    }
}

fn three(len: u32) -> usize {
    match len {
        0..=3 => 0,
        4..=7 => 1,
        _ => 2,
    }
}

fn sign_class(v: i32) -> usize {
    (v.signum() + 1) as usize
}

// ----------------------------------------------------------------- numbers --

/// `n` bits, the highest first, each in the context of those before it.
#[inline]
fn tree<C: Coder>(c: &mut C, context: usize, v: u32, n: u32) -> u32 {
    let mut node = 1;
    for i in (0..n).rev() {
        let bit = c.bit(context + node as usize, v >> i & 1 == 1);
        node = node << 1 | u32::from(bit);
    }
    node - (1 << n)
}

/// The bits after the leading one of a number that has `len` bits.
#[inline]
fn tail<C: Coder>(c: &mut C, context: usize, v: u64, len: u32) -> u64 {
    if len < 2 {
        return u64::from(len);
    }
    let (mut out, mut left) = (1u64, len - 1);
    let mut node = 0;
    while left > 0 && node < 3 {
        left -= 1;
        let bit = c.bit(context + node, v >> left & 1 == 1);
        out = out << 1 | u64::from(bit);
        node = node * 2 + 1 + usize::from(bit);
    }
    out << left | c.raw(v & ((1 << left) - 1), left)
}

fn number<C: Coder>(c: &mut C, context: usize, v: u64) -> u64 {
    let len = tree(c, context, 64 - v.leading_zeros(), 6);
    tail(c, context + 64 + 3 * len.min(31) as usize, v, len)
}

fn signed<C: Coder>(c: &mut C, context: usize, v: i64) -> i64 {
    let size = number(c, context, v.unsigned_abs()) as i64;
    if size != 0 && c.bit(context + NUMBER, v < 0) {
        -size
    } else {
        size
    }
}

/// Contexts of one coordinate step.
struct Step {
    len: usize,
    mantissa: usize,
    sign: usize,
    /// The likely direction is negative.
    flip: bool,
}

/// A coordinate after `from`; returns it with the length of the step.
#[inline]
fn step<C: Coder>(c: &mut C, s: &Step, from: i32, to: i32) -> (i32, u32) {
    let size = to.abs_diff(from);
    let len = if to == EDGE[0] {
        NEAR
    } else if to == EDGE[1] {
        FAR
    } else {
        32 - size.leading_zeros()
    };
    let len = tree(c, s.len, len, 5);
    if len >= NEAR {
        return (EDGE[(len - NEAR) as usize], len);
    }
    let size = tail(c, s.mantissa + 3 * len as usize, size.into(), len) as i32;
    let negative = size != 0 && c.bit(s.sign, (to < from) != s.flip) != s.flip;
    (from.wrapping_add(if negative { -size } else { size }), len)
}

// ---------------------------------------------------------------- geometry --

/// Points of the layer so far, and where each was last seen: neighbours in a
/// mosaic of areas share their borders point by point.
#[derive(Default)]
struct Seen {
    points: Vec<[i32; 2]>,
    /// First and last index of the part of every point.
    spans: Vec<[u32; 2]>,
    at: HashMap<u64, u32, BuildHasherDefault<Spread>>,
}

/// Hash of a point. Only a shuffle: nobody gains from making the points of
/// one tile collide more than the limits above allow.
#[derive(Default)]
struct Spread(u64);

impl Hasher for Spread {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, _: &[u8]) {
        unreachable!("keys are u64");
    }

    fn write_u64(&mut self, v: u64) {
        let v = v.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        self.0 = v ^ v >> 32;
    }
}

fn point_key(p: [i32; 2]) -> u64 {
    u64::from(p[0] as u32) << 32 | u64::from(p[1] as u32)
}

impl Seen {
    fn add(&mut self, part: &[[i32; 2]]) {
        let first = self.points.len() as u32;
        let last = first + part.len() as u32 - 1;
        self.points.extend(part);
        self.spans.extend(part.iter().map(|_| [first, last]));
        self.at
            .extend(part.iter().zip(first..).map(|(p, i)| (point_key(*p), i)));
    }

    /// The neighbour of a point in its part.
    fn beside(&self, i: u32, back: bool, closed: bool) -> Option<u32> {
        let [first, last] = self.spans[i as usize];
        match (back, i == first, i == last) {
            (true, true, _) => closed.then_some(last),
            (true, false, _) => Some(i - 1),
            (false, _, true) => closed.then_some(first),
            (false, _, false) => Some(i + 1),
        }
    }
}

struct Path {
    row: usize,
    /// The step before.
    last: [i32; 2],
    len: [u32; 2],
}

impl Path {
    fn new(row: usize) -> Self {
        Self {
            row,
            last: [0; 2],
            len: [0; 2],
        }
    }

    fn free<C: Coder>(&mut self, c: &mut C, from: [i32; 2], to: [i32; 2]) -> [i32; 2] {
        let sign = [sign_class(self.last[0]), sign_class(self.last[1])];
        let row = SIZES * self.row;
        let x = Step {
            len: FIRST + ((row + size_class(self.len[0])) * 3 + three(self.len[1])) * STEPS,
            mantissa: MANTISSA + self.row * 2 * STEPS * 3,
            sign: SIGN + self.row * 36 + sign[0] * 3 + sign[1],
            flip: false,
        };
        let (px, lx) = step(c, &x, from[0], to[0]);
        let dx = sign_class(px.wrapping_sub(from[0]));
        let y = Step {
            len: SECOND + ((row + size_class(lx)) * 3 + three(self.len[1])) * STEPS,
            mantissa: MANTISSA + (self.row * 2 + 1) * STEPS * 3,
            sign: SIGN + self.row * 36 + 9 + (dx * 3 + sign[1]) * 3 + sign[0],
            flip: false,
        };
        let (py, ly) = step(c, &y, from[1], to[1]);
        self.took(from, [px, py], [lx, ly])
    }

    fn took(&mut self, from: [i32; 2], to: [i32; 2], len: [u32; 2]) -> [i32; 2] {
        self.last = [0, 1].map(|i| to[i].wrapping_sub(from[i]));
        self.len = len;
        to
    }

    /// Walls meet at right angles: the longer part of a step tells the other
    /// one. `before` is the step before the last.
    fn wall<C: Coder>(
        &mut self,
        c: &mut C,
        from: [i32; 2],
        to: [i32; 2],
        before: [i32; 2],
    ) -> [i32; 2] {
        let d = self.last;
        let major = usize::from(d[0].unsigned_abs() > d[1].unsigned_abs());
        let minor = 1 - major;
        let like = 32 - before[major].unsigned_abs().leading_zeros();
        let row = self.row * SIZES + size_class(like.min(29));
        let s = Step {
            len: FIRST + (row * 3 + major) * STEPS,
            mantissa: MANTISSA + self.row * 2 * STEPS * 3,
            sign: SIGN + self.row * 36 + sign_class(before[major]) * 3 + major,
            // Outer walls turn one way.
            flip: if major == 0 { d[1] > 0 } else { d[0] < 0 },
        };
        let mut out = [0; 2];
        let len;
        (out[major], len) = step(c, &s, from[major], to[major]);
        let run = i64::from(out[major].wrapping_sub(from[major]));
        let guess = i64::from(from[minor]) - divide(run * i64::from(d[major]), d[minor].into());
        let context = CORNER + size_class(len) * SIGNED;
        let v = signed(c, context, i64::from(to[minor]).wrapping_sub(guess));
        out[minor] = guess.wrapping_add(v) as i32;
        self.took(from, out, [len; 2])
    }

    /// The last corner of a box.
    fn corner<C: Coder>(
        &mut self,
        c: &mut C,
        from: [i32; 2],
        to: [i32; 2],
        before: [i32; 2],
    ) -> [i32; 2] {
        let mut out = [0; 2];
        for i in 0..2 {
            let guess = from[i].wrapping_sub(before[i]);
            let context = CORNER + (SIZES + i) * SIGNED;
            let v = signed(c, context, i64::from(to[i]) - i64::from(guess));
            out[i] = guess.wrapping_add(v as i32);
        }
        self.took(from, out, [0; 2])
    }
}

/// Rounded to the nearest; zero for a zero divisor.
fn divide(a: i64, b: i64) -> i64 {
    match b {
        0 => 0,
        b => (2 * a + a.signum() * b.abs()) / (2 * b),
    }
}

/// Points far away are refused at once: the arithmetic on the next ones
/// relies on it.
#[inline]
fn near(p: [i32; 2]) -> Result<(), Corrupt> {
    if p.iter().all(|v| (-2 * REACH..=2 * REACH).contains(v)) {
        Ok(())
    } else {
        Err(Corrupt("a coordinate is out of range"))
    }
}

struct Limits {
    elements: usize,
    text: usize,
}

impl Limits {
    fn new() -> Self {
        Self {
            elements: MAX_ELEMENTS,
            text: MAX_TEXT,
        }
    }

    fn take<C: Coder>(&mut self, c: &C, n: u64) -> Result<usize, Corrupt> {
        let n = usize::try_from(n).unwrap_or(usize::MAX);
        if n > self.elements || c.starved() {
            return Err(Corrupt("tile size"));
        }
        self.elements -= n;
        Ok(n)
    }

    fn text(&mut self, bytes: usize) -> Result<(), Corrupt> {
        self.text = self.text.checked_sub(bytes).ok_or(Corrupt("tile size"))?;
        Ok(())
    }
}

#[allow(clippy::too_many_arguments)] // Two tables and the place in the tile.
fn part<C: Coder>(
    c: &mut C,
    layer: usize,
    closed: bool,
    start: &mut Path,
    origin: &mut [i32; 2],
    seen: &mut Seen,
    n: usize,
    given: Option<&[[i32; 2]]>,
) -> Result<Vec<[i32; 2]>, Corrupt> {
    let mut out: Vec<[i32; 2]> = Vec::with_capacity(n.min(1 << 12));
    if n == 0 {
        return Ok(out);
    }
    let kind = shape(layer);
    let want = |i: usize| given.map_or([0; 2], |g| g[i]);
    *origin = start.free(c, *origin, want(0));
    near(*origin)?;
    out.push(*origin);
    let mosaic = kind != BUILDING;
    let mut path = Path::new(kind);
    // The point of another part under the last one, and the way along it.
    let mut under: Option<(u32, Option<bool>)> = seen
        .at
        .get(&point_key(*origin))
        .map(|i| (*i, None))
        .filter(|_| mosaic);
    let mut before = [0; 2];
    for i in 1..n {
        if c.starved() {
            return Err(Corrupt("tile size"));
        }
        let (from, to) = (out[i - 1], want(i));
        let mut found = None;
        if let Some((at, way)) = under {
            let ways: &[bool] = match way {
                Some(true) => &[true],
                Some(false) => &[false],
                None => &[true, false],
            };
            for &back in ways {
                let Some(j) = seen.beside(at, back, closed) else {
                    continue;
                };
                let context = FOLLOW + kind * 3 + if way.is_some() { 2 } else { back.into() };
                if c.bit(context, seen.points[j as usize] == to) {
                    found = Some((j, Some(back)));
                    break;
                }
            }
        }
        let last = path.last;
        let p = if let Some((j, _)) = found {
            let p = seen.points[j as usize];
            let len = [0, 1].map(|k| 32 - p[k].abs_diff(from[k]).leading_zeros());
            path.took(from, p, len.map(|l| l.min(29)))
        } else if kind == BUILDING && closed && i > 1 {
            if n == 4 && i == 3 {
                path.corner(c, from, to, before)
            } else {
                path.wall(c, from, to, before)
            }
        } else {
            path.free(c, from, to)
        };
        before = last;
        near(p)?;
        out.push(p);
        under = match found {
            Some(_) => found,
            None if mosaic => seen.at.get(&point_key(p)).map(|i| (*i, None)),
            None => None,
        };
    }
    if mosaic {
        seen.add(&out);
    }
    Ok(out)
}

// -------------------------------------------------------------- attributes --

#[derive(Default)]
struct Texts {
    all: Vec<String>,
    index: HashMap<String, usize>,
}

impl Texts {
    /// A text of the tile, or a new one.
    fn text<C: Coder>(
        &mut self,
        c: &mut C,
        limits: &mut Limits,
        s: &str,
    ) -> Result<String, Corrupt> {
        let back = self.index.get(s).map_or(0, |i| self.all.len() - i);
        let back = number(c, REF, back as u64);
        if back > 0 {
            let s = usize::try_from(back)
                .ok()
                .and_then(|b| self.all.len().checked_sub(b))
                .map(|i| &self.all[i])
                .ok_or(Corrupt("string index"))?;
            limits.text(s.len())?;
            return Ok(s.clone());
        }
        // UTF-8 has no such byte.
        const END: u8 = 0xff;
        c.open(&STATES, CONTEXTS);
        let mut bytes = Vec::new();
        let mut given = s.bytes().chain([END]);
        let mut last = [0u32; 2];
        loop {
            let b = given.next().unwrap_or(END);
            let mut node = 1u32;
            for i in (0..8).rev() {
                let h = ((last[0] << 8 | last[1]) << 8 | node).wrapping_mul(0x9e37_79b1);
                let bit = c.bit(TEXT + (h >> (32 - TEXT_BITS)) as usize, b >> i & 1 == 1);
                node = node << 1 | u32::from(bit);
            }
            let b = node as u8;
            if b == END {
                break;
            }
            if c.starved() {
                return Err(Corrupt("string"));
            }
            limits.text(1)?;
            bytes.push(b);
            last = [last[1], u32::from(b)];
        }
        let s = String::from_utf8(bytes).map_err(|_| Corrupt("invalid UTF-8"))?;
        self.index.insert(s.clone(), self.all.len());
        self.all.push(s.clone());
        Ok(s)
    }
}

fn attributes<C: Coder>(
    c: &mut C,
    layer: usize,
    texts: &mut Texts,
    limits: &mut Limits,
    given: Option<&[(String, Value)]>,
) -> Result<Vec<(String, Value)>, Corrupt> {
    let group = match layer {
        4 => 0,
        9 | 10 => 1,
        5 => 2,
        _ => 3,
    };
    let mut out = Vec::new();
    let mut last = FIRST_KEY;
    for i in 0.. {
        let want = given.and_then(|g| g.get(i));
        let key = want.map_or(NO_KEY, |(k, _)| {
            KEYS.iter().position(|o| o == k).unwrap_or(OTHER_KEY)
        });
        let key = tree(c, KEY + (group * 18 + last) * 32, key as u32, 5) as usize;
        if key == NO_KEY {
            break;
        }
        if key > NO_KEY {
            return Err(Corrupt("attributes"));
        }
        limits.take(c, 1)?;
        let name = match KEYS.get(key) {
            Some(k) => (*k).to_owned(),
            None => texts.text(c, limits, want.map_or("", |w| &w.0))?,
        };
        let int = want.and_then(|w| w.1.as_int());
        let value = if c.bit(TYPE + key, int.is_some()) {
            Value::Int(signed(c, INT + key * SIGNED, int.unwrap_or(0)))
        } else {
            Value::Str(texts.text(c, limits, want.and_then(|w| w.1.as_str()).unwrap_or(""))?)
        };
        out.push((name, value));
        last = key;
    }
    Ok(out)
}

// -------------------------------------------------------------------- tile --

fn walk<C: Coder>(c: &mut C, given: Option<&Tile>) -> Result<Tile, Corrupt> {
    walk_within(c, given, &mut Limits::new())
}

fn walk_within<C: Coder>(
    c: &mut C,
    given: Option<&Tile>,
    limits: &mut Limits,
) -> Result<Tile, Corrupt> {
    let mut texts = Texts::default();
    let mut ids = [0u64; 4];
    let mut out = Tile::default();
    let mut number_before = 0;
    for l in 0.. {
        let want = given.and_then(|t| t.layers.get(l));
        let id = want.map_or(0, |l| l.layer as u32);
        let id = tree(c, LAYER + number_before * 16, id, 4) as usize;
        if id == 0 {
            break;
        }
        limits.take(c, 1)?;
        number_before = id;
        let li = id.min(LAYERS - 1);
        let n = number(
            c,
            COUNT + li * NUMBER,
            want.map_or(0, |l| l.features.len() as u64),
        );
        let n = limits.take(c, n)?;
        let mut features = Vec::with_capacity(n.min(1 << 12));
        let mut class = u16::MAX;
        let mut kind = 0;
        let mut seen = Seen::default();
        let mut start = Path::new(SHAPES + shape(li));
        let mut origin = [0; 2];
        for i in 0..n {
            let f = want.map(|l| &l.features[i]);

            let same = c.bit(SAME_CLASS + li, f.is_some_and(|f| f.class.0 == class));
            if !same {
                let base = 100 * id as u16;
                let v = f.map_or(0, |f| f.class.0);
                let near = v.checked_sub(base).filter(|v| *v < 255).unwrap_or(255);
                let near = tree(c, CLASS + li * 256, near.into(), 8) as u16;
                class = match near {
                    255 => c.raw(v.into(), 16) as u16,
                    v => base + v,
                };
            }

            let v = f.map_or(0, |f| f.id.0);
            kind = tree(c, KIND + (li * 4 + kind) * 4, (v >> 62) as u32, 2) as usize;
            // Differences modulo 2^62, so that every id can be written.
            let d = (v.wrapping_sub(ids[kind]) << 2) as i64 >> 2;
            let d = signed(c, ID + li * SIGNED, d);
            ids[kind] = ids[kind].wrapping_add(d as u64) & (u64::MAX >> 2);
            let id = FeatureId((kind as u64) << 62 | ids[kind]);

            let geom = f.map_or(0, |f| f.geom as u32);
            let geom = match tree(c, GEOM + li * 4, geom, 2) {
                0 => TileGeom::Point,
                1 => TileGeom::Line,
                2 => TileGeom::Polygon,
                _ => return Err(Corrupt("geometry kind")),
            };
            let np = number(
                c,
                PARTS + li * NUMBER,
                f.map_or(0, |f| f.parts.len() as u64),
            );
            let np = limits.take(c, np)?;
            let mut parts = Vec::with_capacity(np.min(1 << 12));
            for k in 0..np {
                let want = f.map(|f| &f.parts[k][..]);
                let n = number(c, LEN + li * NUMBER, want.map_or(0, |p| p.len() as u64));
                let n = limits.take(c, n)?;
                let closed = geom == TileGeom::Polygon;
                parts.push(part(
                    c,
                    li,
                    closed,
                    &mut start,
                    &mut origin,
                    &mut seen,
                    n,
                    want,
                )?);
            }
            let attrs = attributes(c, li, &mut texts, limits, f.map(|f| &f.attrs[..]))?;
            features.push(TileFeature {
                id,
                class: Class(class),
                geom,
                parts,
                attrs,
            });
        }
        // A layer added by a newer version is skipped, not an error.
        if let Some(layer) = Layer::from_u8(id as u8) {
            out.layers.push(TileLayer { layer, features });
        }
    }
    Ok(out)
}

/// `None` when the tile cannot be written this way (coordinates far outside
/// or a repeated layer): then version 1 is used.
#[cfg(feature = "native")]
pub(crate) fn encode(tile: &Tile) -> Option<Vec<u8>> {
    if !regular(tile) {
        return None;
    }
    let mut e = crate::entropy::Encoder::new(&STATES[..TEXT]);
    walk(&mut e, Some(tile)).ok()?;
    Some(e.finish())
}

/// Nothing in the tile is beyond what the code can express: coordinates far
/// away and the one number whose size needs 64 bits.
#[cfg(feature = "native")]
fn regular(tile: &Tile) -> bool {
    let mut features = tile.layers.iter().flat_map(|l| &l.features);
    if features.any(|f| f.attrs.iter().any(|a| a.1 == Value::Int(i64::MIN))) {
        return false;
    }
    let mut points = tile
        .layers
        .iter()
        .flat_map(|l| &l.features)
        .flat_map(|f| f.parts.iter().flatten().flatten());
    points.all(|v| (-REACH..=REACH).contains(v))
}

pub(crate) fn decode(data: &[u8]) -> Result<Tile> {
    let mut d = Decoder::new(&STATES[..TEXT], data);
    let tile = walk(&mut d, None)?;
    d.finish()?;
    Ok(tile)
}

/// Counts what tiles contain, to choose the stored probabilities.
#[cfg(feature = "native")]
pub struct Census(crate::entropy::Counter);

#[cfg(feature = "native")]
impl Default for Census {
    fn default() -> Self {
        Self(crate::entropy::Counter {
            bits: vec![[0; 2]; CONTEXTS],
            raw: 0,
        })
    }
}

#[cfg(feature = "native")]
impl Census {
    pub fn add(&mut self, tile: &Tile) {
        if regular(tile) {
            let _ = walk(&mut self.0, Some(tile));
        }
    }

    /// Content of `tile_prior.bin`.
    pub fn prior(&self) -> Vec<u8> {
        self.0
            .bits
            .iter()
            .map(|b| crate::entropy::nearest(*b))
            .collect()
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use crate::Error;
    use geocore::SourceKind;

    struct Random(u64);

    impl Random {
        fn below(&mut self, n: u64) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) % n
        }
        fn near(&mut self, at: i32, by: i32) -> i32 {
            at + self.below(2 * by as u64 + 1) as i32 - by
        }
    }

    /// Any content the types allow, not only what a map has.
    fn random_tile(r: &mut Random, reach: i32) -> Tile {
        let kinds = [SourceKind::Node, SourceKind::Way, SourceKind::Relation];
        let texts = ["", "Абай", "Абай көшесі", "\0", "12/3", "Main St", "東京"];
        let numbers = [0, 1, -1, 90, i64::MAX, i64::MIN + 1];
        let mut layers = Vec::new();
        for layer in Layer::ALL {
            if r.below(2) == 0 {
                continue;
            }
            let mut features = Vec::new();
            for _ in 0..r.below(12) {
                let geom =
                    [TileGeom::Point, TileGeom::Line, TileGeom::Polygon][r.below(3) as usize];
                let mut parts = Vec::new();
                for _ in 0..r.below(4) {
                    let mut p = [r.near(0, reach), r.near(0, reach)];
                    let mut part = Vec::new();
                    for _ in 0..r.below(9) {
                        part.push(p);
                        let by = [0, 3, 200, reach][r.below(4) as usize];
                        p = p.map(|v| r.near(v, by).clamp(-reach, reach));
                        if r.below(5) == 0 {
                            p[r.below(2) as usize] = EDGE[r.below(2) as usize];
                        }
                    }
                    parts.push(part);
                }
                let attrs = (0..r.below(4))
                    .map(|_| {
                        let key = ["name", keys::HEIGHT, "unheard of", ""][r.below(4) as usize];
                        let value = if r.below(2) == 0 {
                            Value::Str(texts[r.below(7) as usize].into())
                        } else {
                            Value::Int(numbers[r.below(6) as usize])
                        };
                        (key.to_owned(), value)
                    })
                    .collect();
                features.push(TileFeature {
                    id: FeatureId::new(kinds[r.below(3) as usize], r.below(1 << 40)),
                    class: [Class::BUILDING, Class::PRIMARY, Class::CAFE][r.below(3) as usize],
                    geom,
                    parts,
                    attrs,
                });
            }
            layers.push(TileLayer { layer, features });
        }
        Tile { layers }
    }

    #[test]
    fn anything_comes_back_as_it_was() {
        let mut r = Random(1);
        for i in 0..600 {
            let tile = random_tile(&mut r, [4224, 5000, REACH][i % 3]);
            let blob = tile.to_blob().unwrap();
            assert_eq!(blob[..2], [0, 2]);
            assert_eq!(Tile::from_blob(&blob).unwrap(), tile);
            assert_eq!(Tile::from_blob(&tile.to_blob_v1().unwrap()).unwrap(), tile);
        }
    }

    #[test]
    fn what_does_not_fit_is_written_the_old_way() {
        for (x, n) in [(REACH + 1, 0), (0, i64::MIN)] {
            let feature = TileFeature {
                id: FeatureId::new(SourceKind::Way, 1),
                class: Class::FOREST,
                geom: TileGeom::Line,
                parts: vec![vec![[0, 0], [x, 0]]],
                attrs: vec![(keys::HEIGHT.into(), Value::Int(n))],
            };
            let layers = vec![TileLayer {
                layer: Layer::Land,
                features: vec![feature],
            }];
            let tile = Tile { layers };
            let blob = tile.to_blob().unwrap();
            assert_ne!(blob[0], 0);
            assert_eq!(Tile::from_blob(&blob).unwrap(), tile);
        }
    }

    /// A tile whose attributes repeat one long text.
    fn repeats(attrs: usize, text: usize) -> Tile {
        let feature = TileFeature {
            id: FeatureId::new(SourceKind::Way, 1),
            class: Class::FOREST,
            geom: TileGeom::Line,
            parts: Vec::new(),
            attrs: vec![("name".into(), Value::Str("a".repeat(text))); attrs],
        };
        let layers = vec![TileLayer {
            layer: Layer::Land,
            features: vec![feature],
        }];
        Tile { layers }
    }

    #[test]
    fn a_small_blob_does_not_unpack_into_all_memory() {
        // Long repeated texts, then many short attributes.
        for (attrs, text) in [(1100, 1 << 16), (MAX_ELEMENTS, 0)] {
            let tile = repeats(attrs, text);
            assert!(encode(&tile).is_none(), "written the old way");
            // What somebody without our limits would write.
            let mut e = crate::entropy::Encoder::new(&STATES[..TEXT]);
            let mut none = Limits {
                elements: usize::MAX,
                text: usize::MAX,
            };
            walk_within(&mut e, Some(&tile), &mut none).unwrap();
            drop(tile);
            let blob = e.finish();
            assert!(blob.len() < 10_000, "{}", blob.len());
            assert!(decode(&blob).is_err());
        }
    }

    #[test]
    fn damage_is_an_error_or_another_tile_but_never_a_panic() {
        let mut r = Random(9);
        for _ in 0..12 {
            let tile = random_tile(&mut r, 4224);
            let blob = tile.to_blob().unwrap();
            for i in 0..blob.len() {
                // The last bytes may be implied by the padding of the coder.
                if i + 8 < blob.len() {
                    assert_ne!(Tile::from_blob(&blob[..i]).ok(), Some(tile.clone()));
                }
                let mut bad = blob.clone();
                bad[i] ^= 1 << r.below(8);
                let _ = Tile::from_blob(&bad);
            }
        }
        for _ in 0..3000 {
            let len = r.below(200);
            let mut noise = vec![0, 2];
            noise.extend((0..len).map(|_| r.below(256) as u8));
            let _ = Tile::from_blob(&noise);
        }
        for byte in [0, 0x55, 0xff] {
            let mut long = vec![0, 2];
            long.resize(100_000, byte);
            let _ = Tile::from_blob(&long);
        }
        assert!(matches!(
            Tile::from_blob(&[0, 3, 1]),
            Err(Error::Version(3))
        ));
        assert!(Tile::from_blob(&[0]).is_err());
    }
}
