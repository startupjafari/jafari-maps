//! Heights of a terrain tile, version 2: every sample is guessed from its
//! neighbours by several simple rules, the ones that were right nearby count
//! most, and the miss is coded in the context of the misses around it.
//!
//! One function, [`walk`], serves both directions, see [`Coder`]. Whole
//! numbers only: every machine has to get the same guess.

use crate::entropy::{Coder, Decoder, State};
use crate::raster::{CELLS, SAMPLES};
use geocore::varint::Corrupt;

/// Rules of guessing.
const RULES: usize = 6;
/// Fractional bits of a guess.
const FINE: u32 = 3;
/// Classes of how rough it is around a sample.
const ROUGH: usize = 16;
/// Size of a miss: a tree of 5 bits for its length, two bits after the leading
/// one for each length.
const NUMBER: usize = 32 + 24 * 3;

const MASK: usize = 0;
const SIZE: usize = MASK + 16;
const SIGN: usize = SIZE + ROUGH * NUMBER;
const CONTEXTS: usize = SIGN + 9 * 5;

const FRESH: State = 0x8000 << 16;

/// Heights in steps, or `None` where there are none. The inner samples are
/// multiples of `coarse`; the edges, which neighbours share, are not.
type Grid = Vec<Option<i32>>;

pub(crate) fn on_edge(i: usize) -> bool {
    let (row, col) = (i / SAMPLES, i % SAMPLES);
    row == 0 || col == 0 || row == CELLS || col == CELLS
}

fn walk<C: Coder>(
    c: &mut C,
    coarse: i32,
    masked: bool,
    limit: i32,
    given: Option<&Grid>,
) -> Result<Grid, Corrupt> {
    // Two rows above and two columns on each side, so that every neighbour
    // exists; what is missing is copied from the nearest known one.
    const W: usize = SAMPLES + 4;
    let mut h = vec![0i32; W * (SAMPLES + 2)];
    // Misses of every rule and of the final guess.
    let mut wrong = vec![[0u32; RULES]; W * (SAMPLES + 2)];
    let mut miss = vec![0i32; W * (SAMPLES + 2)];
    let mut gap = vec![false; W * (SAMPLES + 2)];
    let mut out: Grid = Vec::with_capacity(SAMPLES * SAMPLES);
    for row in 0..SAMPLES {
        let start = (row + 2) * W;
        for col in 0..SAMPLES {
            let i = start + col + 2;
            if c.starved() {
                return Err(Corrupt("terrain length"));
            }
            if col == 0 {
                // To the left of the first sample is the one above it.
                let above = if row == 0 { 0 } else { h[i - W] };
                (h[i - 1], h[i - 2]) = (above, above);
                if row == 0 {
                    h[..2 * W].fill(0);
                }
            }
            let [w, ww, n, nn, nw, ne] =
                [i - 1, i - 2, i - W, i - 2 * W, i - W - 1, i - W + 1].map(|k| h[k]);
            let (w, ww, n, nn, nw, ne) = if row == 0 {
                (w, ww, w, w, w, w)
            } else if row == 1 {
                (w, ww, n, n, nw, ne)
            } else {
                (w, ww, n, nn, nw, ne)
            };
            let given = given.map(|g| g[out.len()]);
            if masked {
                let context = MASK
                    + usize::from(gap[i - 1])
                    + 2 * usize::from(gap[i - W])
                    + 4 * usize::from(gap[i - W + 1])
                    + 8 * usize::from(gap[i - W - 1]);
                if c.bit(context, given == Some(None)) {
                    gap[i] = true;
                    // Whatever the surface would be: near values stay right.
                    h[i] = if row == 0 { w } else { (w + n) >> 1 };
                    if col == CELLS {
                        (h[i + 1], h[i + 2]) = (h[i], h[i]);
                    }
                    out.push(None);
                    continue;
                }
            }
            let guesses: [i32; RULES] = [
                w + n - nw,
                w + ne - n,
                w + ((ne - nw) >> 1),
                n + n - nn + ((w - nw - (n - nn)) >> 1),
                w + w - ww + ((n - nw - (w - ww)) >> 1),
                (w + n) >> 1,
            ];
            let near = [i - 1, i - W, i - W + 1, i - W - 1, i - 2];
            let (mut sum, mut weight) = (0i64, 0i64);
            for (r, g) in guesses.iter().enumerate() {
                let e = near.iter().fold(0u32, |s, k| s + wrong[*k][r]);
                let e = u64::from(e) + 1;
                // The inverse of the square: the best rule nearby rules.
                let v = ((1u64 << 32) / (e * e)).max(1) as i64;
                sum += v * (i64::from(*g) << FINE);
                weight += v;
            }
            let guess = (sum + weight / 2).div_euclid(weight);
            let k = if on_edge(row * SAMPLES + col) {
                1
            } else {
                coarse
            };
            let unit = i64::from(k) << FINE;
            let base = (guess + unit / 2).div_euclid(unit);
            // The part that rounding took away tells the likely side.
            let part = ((guess - base * unit) * 5 + unit * 5 / 2)
                .div_euclid(unit)
                .clamp(0, 4);

            let around = near[..4]
                .iter()
                .fold(0u32, |s, k| s + miss[*k].unsigned_abs());
            let around = around / k as u32;
            let rough = match around {
                0..=5 => around as usize,
                v => (2 * (v.ilog2() as usize) + usize::from(v >> (v.ilog2() - 1) & 1 == 1) + 1)
                    .min(ROUGH - 1),
            };
            let want = given
                .flatten()
                .map_or(0, |v| i64::from(v.div_euclid(k)) - base);
            let size = number(c, SIZE + rough * NUMBER, want.unsigned_abs() as u32)?;
            let side = |v: i32| (v.signum() + 1) as usize;
            let context = SIGN + (side(miss[i - 1]) * 3 + side(miss[i - W])) * 5 + part as usize;
            let d = if size != 0 && c.bit(context, want < 0) {
                -i64::from(size)
            } else {
                i64::from(size)
            };
            let v = (base + d) * i64::from(k);
            if v.abs() > i64::from(limit) {
                return Err(Corrupt("a height is out of range"));
            }
            let v = v as i32;
            h[i] = v;
            miss[i] = d as i32 * k;
            for (r, g) in guesses.iter().enumerate() {
                wrong[i][r] = v.abs_diff(*g);
            }
            if col == CELLS {
                (h[i + 1], h[i + 2]) = (v, v);
                wrong[i + 1] = wrong[i];
                miss[i + 1] = miss[i];
            }
            out.push(Some(v));
        }
    }
    Ok(out)
}

fn number<C: Coder>(c: &mut C, context: usize, v: u32) -> Result<u32, Corrupt> {
    let len = 32 - v.leading_zeros();
    // The length as a row of "one more?": small ones are likely.
    let mut n = 0;
    while n < 23 && c.bit(context + n as usize, len > n) {
        n += 1;
    }
    if n < 2 {
        return Ok(n);
    }
    let context = context + 32 + 3 * n as usize;
    let (mut out, mut left, mut node) = (1u32, n - 1, 0);
    while left > 0 && node < 3 {
        left -= 1;
        let bit = c.bit(context + node, v >> left & 1 == 1);
        out = out << 1 | u32::from(bit);
        node = node * 2 + 1 + usize::from(bit);
    }
    Ok(out << left | c.raw(u64::from(v & ((1 << left) - 1)), left) as u32)
}

#[cfg(feature = "native")]
pub(crate) fn encode(grid: &Grid, coarse: i32, limit: i32) -> Result<Vec<u8>, Corrupt> {
    let mut e = crate::entropy::Encoder::new(&[FRESH; CONTEXTS]);
    let masked = grid.iter().any(Option::is_none);
    walk(&mut e, coarse, masked, limit, Some(grid))?;
    Ok(e.finish())
}

pub(crate) fn decode(data: &[u8], coarse: i32, masked: bool, limit: i32) -> Result<Grid, Corrupt> {
    let mut d = Decoder::new(&[FRESH; CONTEXTS], data);
    let g = walk(&mut d, coarse, masked, limit, None)?;
    d.finish()?;
    Ok(g)
}
