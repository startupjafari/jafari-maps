//! An adaptive binary range coder (G. Martin, 1979; the carry handling is the
//! one known from LZMA). Unlike zstd it starts from learnt probabilities, so
//! it works for tiles of a few dozen bytes, and most tiles are that small.

use geocore::varint::Corrupt;

/// One adaptive probability: 16 bits of "the next bit is 1", then how many
/// bits were seen, which sets the speed of learning.
pub(crate) type State = u32;

/// Slowest learning: 1/(LIMIT + 1.5) of the error per bit.
const LIMIT: usize = 62;
/// How many bits the learnt probabilities count for at first.
const TRUST: u32 = 12;

/// 65536 / (n + 1.5).
const RATE: [u32; LIMIT + 1] = {
    let mut t = [0; LIMIT + 1];
    let mut n = 0;
    while n <= LIMIT {
        t[n] = 131_072 / (2 * n as u32 + 3);
        n += 1;
    }
    t
};

/// Probabilities are stored in a byte, finer near 0 and 1. Whole numbers
/// only: every platform must get the same table.
pub(crate) fn expand(b: u8) -> u32 {
    let low = if b < 128 { b } else { 255 - b } as u32 + 1;
    let p = low * low * 2;
    if b < 128 { p } else { 65_536 - p }
}

fn start(b: u8) -> State {
    let p = expand(b);
    (if p > 65_535 { 65_535 } else { p }) << 16 | TRUST
}

/// Turns stored probabilities into the state in which every blob starts.
pub(crate) fn states(prior: &[u8]) -> Vec<State> {
    prior.iter().map(|b| start(*b)).collect()
}

fn open(states: &mut Vec<State>, all: &[State], end: usize) {
    if states.len() < end {
        states.extend(&all[states.len()..end]);
    }
}

/// Both directions share the code that walks the data, so they cannot
/// disagree: the encoder returns what it was given, the decoder ignores its
/// argument and returns what it read.
pub(crate) trait Coder {
    fn bit(&mut self, context: usize, bit: bool) -> bool;
    /// `n` bits that nothing is known about.
    fn raw(&mut self, v: u64, n: u32) -> u64;
    /// Makes contexts up to `end` ready: the last ones are rarely needed.
    fn open(&mut self, _all: &'static [State], _end: usize) {}
    /// The input has ended too early.
    fn starved(&self) -> bool {
        false
    }
}

#[inline]
fn learn(s: &mut State, bit: bool) {
    let (p, n) = (*s >> 16, *s & 0xffff);
    let rate = RATE[(n as usize).min(LIMIT)];
    let p = if bit {
        p + (((65_535 - p) * rate) >> 16)
    } else {
        p - ((p * rate) >> 16)
    };
    *s = p << 16 | (n + 1).min(LIMIT as u32);
}

/// Share of `range` that means 1; never empty, never everything.
#[inline]
fn split(range: u32, s: State) -> u32 {
    (range >> 12) * (s >> 20).clamp(1, 4095)
}

const TOP: u32 = 1 << 24;

#[cfg(feature = "native")]
pub(crate) struct Encoder {
    states: Vec<State>,
    out: Vec<u8>,
    low: u64,
    range: u32,
}

#[cfg(feature = "native")]
impl Encoder {
    pub fn new(states: &[State]) -> Self {
        Self {
            states: states.to_vec(),
            out: Vec::new(),
            low: 0,
            range: u32::MAX,
        }
    }

    fn carry(&mut self) {
        if self.low >> 32 != 0 {
            self.low &= 0xffff_ffff;
            for b in self.out.iter_mut().rev() {
                *b = b.wrapping_add(1);
                if *b != 0 {
                    break;
                }
            }
        }
    }

    fn shift(&mut self) {
        while self.range < TOP {
            self.out.push((self.low >> 24) as u8);
            self.low = self.low << 8 & 0xffff_ffff;
            self.range <<= 8;
        }
    }

    pub fn finish(mut self) -> Vec<u8> {
        // The value in the final interval with the most zeros at its end; the
        // reader supplies the zeros.
        let end = self.low + u64::from(self.range) - 1;
        for n in (0..32).rev() {
            let v = end >> n << n;
            if v >= self.low {
                self.low = v;
                break;
            }
        }
        self.carry();
        let low = self.low as u32;
        self.out.extend(low.to_be_bytes());
        for _ in 0..4 {
            if self.out.last() == Some(&0) {
                self.out.pop();
            }
        }
        self.out
    }
}

#[cfg(feature = "native")]
impl Coder for Encoder {
    fn open(&mut self, all: &'static [State], end: usize) {
        open(&mut self.states, all, end);
    }

    fn bit(&mut self, context: usize, bit: bool) -> bool {
        let s = &mut self.states[context];
        let ones = split(self.range, *s);
        learn(s, bit);
        if bit {
            self.range = ones;
        } else {
            self.low += u64::from(ones);
            self.range -= ones;
            self.carry();
        }
        self.shift();
        bit
    }

    fn raw(&mut self, v: u64, n: u32) -> u64 {
        for (shift, n) in chunks(n) {
            self.range >>= n;
            self.low += u64::from(self.range) * (v >> shift & ((1 << n) - 1));
            self.carry();
            self.shift();
        }
        v
    }
}

/// Raw bits go eight at a time, from the top: (shift, count).
fn chunks(n: u32) -> impl Iterator<Item = (u32, u32)> {
    let mut left = n;
    std::iter::from_fn(move || {
        let n = left.min(8);
        left -= n;
        (n > 0).then_some((left, n))
    })
}

pub(crate) struct Decoder<'a> {
    states: Vec<State>,
    data: &'a [u8],
    at: usize,
    code: u32,
    range: u32,
}

impl<'a> Decoder<'a> {
    pub fn new(states: &[State], data: &'a [u8]) -> Self {
        let mut d = Self {
            states: states.to_vec(),
            data,
            at: 0,
            code: 0,
            range: u32::MAX,
        };
        for _ in 0..4 {
            d.code = d.code << 8 | d.next();
        }
        d
    }

    #[inline]
    fn next(&mut self) -> u32 {
        let b = self.data.get(self.at).copied().unwrap_or(0);
        self.at += 1;
        u32::from(b)
    }

    #[inline]
    fn shift(&mut self) {
        while self.range < TOP {
            self.code = self.code << 8 | self.next();
            self.range <<= 8;
        }
    }

    /// Everything was read and nothing was made up.
    pub fn finish(self) -> Result<(), Corrupt> {
        if self.starved() || self.at < self.data.len() {
            return Err(Corrupt("tile length"));
        }
        Ok(())
    }
}

impl Coder for Decoder<'_> {
    fn open(&mut self, all: &'static [State], end: usize) {
        open(&mut self.states, all, end);
    }

    #[inline]
    fn bit(&mut self, context: usize, _: bool) -> bool {
        let s = &mut self.states[context];
        let ones = split(self.range, *s);
        let bit = self.code < ones;
        learn(s, bit);
        if bit {
            self.range = ones;
        } else {
            self.code -= ones;
            self.range -= ones;
        }
        self.shift();
        bit
    }

    #[inline]
    fn raw(&mut self, _: u64, n: u32) -> u64 {
        let mut v = 0;
        for (_, n) in chunks(n) {
            self.range >>= n;
            // Damaged data may point past the last value.
            let d = (self.code / self.range).min((1 << n) - 1);
            self.code -= d * self.range;
            v = v << n | u64::from(d);
            self.shift();
        }
        v
    }

    fn starved(&self) -> bool {
        // The encoder never needs more zeros than it has cut off.
        self.at > self.data.len() + 4
    }
}

/// Counts bits instead of writing them: for choosing the stored
/// probabilities and for measuring.
#[cfg(feature = "native")]
pub(crate) struct Counter {
    pub bits: Vec<[u64; 2]>,
    pub raw: u64,
}

#[cfg(feature = "native")]
impl Coder for Counter {
    fn bit(&mut self, context: usize, bit: bool) -> bool {
        self.bits[context][usize::from(bit)] += 1;
        bit
    }

    fn raw(&mut self, v: u64, n: u32) -> u64 {
        self.raw += u64::from(n);
        v
    }
}

/// The stored byte closest to a counted probability.
#[cfg(feature = "native")]
pub(crate) fn nearest([zeros, ones]: [u64; 2]) -> u8 {
    // Too rare to matter, but not to be noise in the table.
    if zeros + ones < 16 {
        return 127;
    }
    let p = ((ones as f64 + 0.4) / ((zeros + ones) as f64 + 0.8) * 65_536.0) as i64;
    (0..=255u8)
        .filter(|b| b % 4 == 3 || *b == 0)
        .min_by_key(|b| (i64::from(expand(*b)) - p).abs())
        .unwrap_or(127)
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;

    /// Bits with very different chances, raw numbers in between.
    fn stream<C: Coder>(c: &mut C, n: u32) -> Vec<u32> {
        let mut x = 1u32;
        let mut random = move || {
            x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            x >> 8
        };
        (0..n)
            .map(|i| match i % 5 {
                4 => c.raw(u64::from(random() & 0x7ff), 11) as u32,
                k => u32::from(c.bit(k as usize, random() % [2, 9, 300, 100_000][k as usize] == 0)),
            })
            .collect()
    }

    #[test]
    fn reads_back_what_it_wrote() {
        let first = states(&[127, 40, 0, 255]);
        for n in [0, 1, 2, 7, 60, 200_000] {
            let mut e = Encoder::new(&first);
            let want = stream(&mut e, n);
            let data = e.finish();
            let mut d = Decoder::new(&first, &data);
            assert_eq!(stream(&mut d, n), want, "{n}");
            assert!(!d.starved(), "{n}");
        }
    }

    #[test]
    fn stored_probabilities_cover_the_range() {
        assert!((0..255).all(|b| expand(b) < expand(b + 1) || b == 127));
        assert_eq!((expand(0), expand(255)), (2, 65_534));
        assert_eq!(expand(127), 32_768);
        assert_eq!(nearest([1, 1]), 127);
        assert!(nearest([1_000_000, 0]) == 0 && nearest([0, 1_000_000]) == 255);
    }
}
