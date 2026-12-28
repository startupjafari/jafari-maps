//! A column of whole numbers in as few bits as its neighbourhood needs, read
//! straight from the mapped file. Every [`PAGE`] numbers keep the smallest one
//! and the differences from it, all of one width.
//!
//! Layout: how many there are, `u64`; for each page the smallest number `u64`,
//! the place of its bits in units of 8 bytes `u32`, their width `u32`; the
//! bits, the lowest first, every page from a new word; one spare word.

use std::ops::Range;

pub const PAGE: usize = 64;
const COUNT: usize = 8;
const HEAD: usize = 16;

#[derive(Clone, Copy)]
pub struct Column<'a> {
    len: usize,
    heads: &'a [u8],
    data: &'a [u8],
}

pub fn pack(values: impl ExactSizeIterator<Item = u64>) -> Vec<u8> {
    let n = values.len();
    let (mut heads, mut words) = (
        Vec::with_capacity(n.div_ceil(PAGE) * HEAD),
        Vec::<u64>::new(),
    );
    let mut values = values.peekable();
    let mut page = Vec::with_capacity(PAGE);
    while values.peek().is_some() {
        page.clear();
        page.extend(values.by_ref().take(PAGE));
        let least = page.iter().copied().min().unwrap_or(0);
        let width = 64 - page.iter().fold(0, |a, v| a | (v - least)).leading_zeros();
        heads.extend_from_slice(&least.to_le_bytes());
        heads.extend_from_slice(&(words.len() as u32).to_le_bytes());
        heads.extend_from_slice(&width.to_le_bytes());
        // The place where a page begins is a word, so 2^32 of them: 32 GB.
        let (mut word, mut used) = (0u64, 0);
        for v in &page {
            let v = v - least;
            word |= v.unbounded_shl(used);
            if used + width >= 64 {
                words.push(word);
                word = v.unbounded_shr(64 - used);
                used = used + width - 64;
            } else {
                used += width;
            }
        }
        if used > 0 {
            words.push(word);
        }
    }
    words.push(0);
    let mut out = Vec::with_capacity(COUNT + heads.len() + words.len() * 8);
    out.extend_from_slice(&(n as u64).to_le_bytes());
    out.extend(heads);
    words
        .iter()
        .for_each(|w| out.extend_from_slice(&w.to_le_bytes()));
    out
}

#[inline]
fn word(data: &[u8], at: usize) -> u64 {
    let w = data.get(at..).and_then(|d| d.first_chunk::<8>());
    w.map_or(0, |w| u64::from_le_bytes(*w))
}

impl<'a> Column<'a> {
    /// `None` when these are no such numbers. What the bits say is not looked
    /// at: a damaged file gives other numbers.
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        let len = usize::try_from(u64::from_le_bytes(*bytes.first_chunk()?)).ok()?;
        let heads = len.div_ceil(PAGE).checked_mul(HEAD)?;
        let (heads, data) = bytes[COUNT..].split_at_checked(heads)?;
        Some(Self { len, heads, data })
    }

    pub fn len(&self) -> usize {
        self.len
    }

    /// 0 beyond the end.
    #[inline]
    pub fn get(&self, i: usize) -> u64 {
        if i >= self.len {
            return 0;
        }
        let head = i / PAGE * HEAD;
        let (least, rest) = (word(self.heads, head), word(self.heads, head + 8));
        let width = ((rest >> 32) as usize).min(64);
        if width == 0 {
            return least;
        }
        let bit = (rest as u32 as usize) * 64 + i % PAGE * width;
        let (at, shift) = (bit / 64 * 8, bit % 64);
        let mut v = word(self.data, at) >> shift;
        if shift + width > 64 {
            v |= word(self.data, at + 8) << (64 - shift);
        }
        least.wrapping_add(v & (u64::MAX >> (64 - width)))
    }

    pub fn iter(self) -> impl ExactSizeIterator<Item = u64> + 'a {
        (0..self.len).map(move |i| self.get(i))
    }

    /// The parts of the file with these numbers.
    pub fn parts(&self, r: Range<usize>) -> [&'a [u8]; 2] {
        let pages = r.start / PAGE..r.end.min(self.len).div_ceil(PAGE);
        if pages.is_empty() {
            return [&[], &[]];
        }
        let heads = &self.heads[pages.start * HEAD..pages.end * HEAD];
        let at = |page: usize| match self.heads.get(page * HEAD + 8..) {
            Some(h) if !h.is_empty() => word(h, 0) as u32 as usize * 8,
            _ => self.data.len(),
        };
        let data = self.data.get(at(pages.start)..at(pages.end));
        [heads, data.unwrap_or(&[])]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_every_width_come_back() {
        for width in 0..=64u32 {
            let top = u64::MAX.unbounded_shr(64 - width);
            let v: Vec<u64> = (0..200u64)
                .map(|i| i.wrapping_mul(0x9e37_79b9_7f4a_7c15) & top)
                .collect();
            let b = pack(v.iter().copied());
            let c = Column::new(&b).unwrap();
            assert_eq!(c.iter().collect::<Vec<_>>(), v, "{width}");
            assert_eq!((c.len(), c.get(200)), (200, 0));
            let all: usize = c.parts(0..200).iter().map(|p| p.len()).sum();
            assert!(all <= b.len() && c.parts(70..71)[0].len() == HEAD);
        }
        assert_eq!(Column::new(&pack([].into_iter())).unwrap().len(), 0);
        // Near ones take few bits.
        let near = pack((0..6400u32).map(|i| 1 << 60 | u64::from(i)));
        assert!(near.len() < 6400 * 8 / 7, "{}", near.len());
    }

    #[test]
    fn damage_gives_other_numbers_and_no_panic() {
        let b = pack((0..500u32).map(|i| u64::from(i * i)));
        for i in 0..b.len() {
            let mut bad = b.clone();
            bad[i] ^= 0x81;
            for b in [&bad[..], &b[..i]] {
                if let Some(c) = Column::new(b).filter(|c| c.len() < 10_000) {
                    c.iter().for_each(drop);
                    let _ = c.parts(60..400);
                }
            }
        }
    }
}
