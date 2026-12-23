//! Columns of numbers in pages of [`ROWS`] rows. A page stores the smallest
//! value of every column once and then only the differences, in as many bits
//! as its own rows need: neighbours on the map have close numbers. Rows are
//! read one by one, straight from the file.
//!
//! Layout: rows and columns (`u32` each); the end of every page, `u32`, from
//! the start of the pages; pages; 8 spare bytes so that any value can be read
//! by one load. A page: how many rows it has; a byte per column — width of the differences in bits,
//! and in the upper two bits the size of the smallest value (0, 1, 2 or 4
//! bytes); the smallest values; the bits of the rows, the lowest first.

pub const ROWS: usize = 64;
pub const COLUMNS: usize = 8;
const HEAD: usize = 8;
const SIZES: [usize; 4] = [0, 1, 2, 4];

#[derive(Clone, Copy)]
pub struct Pages<'a> {
    rows: usize,
    columns: usize,
    /// Four bytes for every page.
    ends: &'a [u8],
    data: &'a [u8],
}

#[inline]
fn word(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*data.get(at..)?.first_chunk::<8>()?))
}

impl<'a> Pages<'a> {
    /// `None` when the bytes are not pages of so many columns.
    pub fn new(bytes: &'a [u8], columns: usize) -> Option<Self> {
        let (head, rest) = bytes.split_at_checked(HEAD)?;
        let head = u64::from_le_bytes(*head.first_chunk::<8>()?);
        let rows = head as u32 as usize;
        if (head >> 32) as usize != columns || columns > COLUMNS {
            return None;
        }
        let (ends, data) = rest.split_at_checked(rows.div_ceil(ROWS) * 4)?;
        (data.len() >= 8).then_some(Self {
            rows,
            columns,
            ends,
            data,
        })
    }

    pub fn len(&self) -> usize {
        self.rows
    }

    fn end(&self, page: usize) -> Option<usize> {
        let b = self.ends.get(page * 4..)?.first_chunk::<4>()?;
        Some(u32::from_le_bytes(*b) as usize)
    }

    /// The first `N` columns of a row.
    #[inline]
    pub fn row<const N: usize>(&self, row: usize) -> Option<[u32; N]> {
        if row >= self.rows || N > self.columns {
            return None;
        }
        let page = row / ROWS;
        let start = if page == 0 { 0 } else { self.end(page - 1)? };
        if row % ROWS >= usize::from(*self.data.get(start)?) {
            return None;
        }
        let widths = word(self.data, start + 1)?;
        let mut at = start + 1 + self.columns;
        let mut base = [0u32; N];
        let mut bits = [0u32; N];
        let mut row_bits = 0;
        for c in 0..self.columns {
            let w = (widths >> (8 * c)) as u32 & 0xff;
            let size = SIZES[(w >> 6) as usize];
            if c < N {
                let v = word(self.data, at)? as u32;
                base[c] = if size == 4 {
                    v
                } else {
                    v & ((1 << (8 * size)) - 1)
                };
                bits[c] = w & 63;
            }
            at += size;
            row_bits += (w & 63) as usize;
        }
        let mut bit = at * 8 + (row % ROWS) * row_bits;
        for c in 0..N {
            let v = word(self.data, bit / 8)? >> (bit % 8);
            // Widths over 32 only in damaged files.
            let mask = (1u64 << bits[c].min(32)) - 1;
            base[c] = base[c].wrapping_add((v & mask) as u32);
            bit += bits[c] as usize;
        }
        Some(base)
    }

    #[inline]
    pub fn first(&self, row: usize) -> Option<u32> {
        self.row::<1>(row).map(|r| r[0])
    }
}

pub fn pack<const N: usize>(rows: &[Option<[u32; N]>]) -> anyhow::Result<Vec<u8>> {
    pack_rows(rows.iter().copied())
}

/// Rows without a value may only be the last ones of a page.
pub fn pack_rows<const N: usize>(
    mut rows: impl Iterator<Item = Option<[u32; N]>>,
) -> anyhow::Result<Vec<u8>> {
    const { assert!(N <= COLUMNS) };
    let (mut ends, mut data) = (Vec::new(), Vec::<u8>::new());
    let (mut page, mut total) = (Vec::with_capacity(ROWS), 0u32);
    loop {
        page.clear();
        page.extend(rows.by_ref().take(ROWS));
        if page.is_empty() {
            break;
        }
        total += page.len() as u32;
        let count = page.iter().take_while(|r| r.is_some()).count();
        debug_assert!(page[count..].iter().all(Option::is_none));
        data.push(count as u8);
        let (mut low, mut high) = ([u32::MAX; N], [0; N]);
        for r in page.iter().flatten() {
            for c in 0..N {
                low[c] = low[c].min(r[c]);
                high[c] = high[c].max(r[c]);
            }
        }
        for c in 0..N {
            low[c] = low[c].min(high[c]); // An empty page.
        }
        let widths: [u32; N] = std::array::from_fn(|c| 32 - (high[c] - low[c]).leading_zeros());
        let sizes = low.map(|v| match v {
            0 => 0,
            1..=0xff => 1,
            0x100..=0xffff => 2,
            _ => 3,
        });
        data.extend((0..N).map(|c| widths[c] as u8 | sizes[c] << 6));
        for c in 0..N {
            data.extend_from_slice(&low[c].to_le_bytes()[..SIZES[usize::from(sizes[c])]]);
        }
        let mut bits = Bits::new(&mut data);
        for r in page.iter().flatten() {
            for c in 0..N {
                bits.put(r[c] - low[c], widths[c]);
            }
        }
        bits.finish();
        ends.extend_from_slice(&u32::try_from(data.len())?.to_le_bytes());
    }
    let head = [total.to_le_bytes(), (N as u32).to_le_bytes()].concat();
    Ok([&head, &ends, &data, &[0u8; 8][..]].concat())
}

/// Numbers of any width one after another.
pub struct Bits<'a> {
    out: &'a mut Vec<u8>,
    word: u64,
    filled: u32,
}

impl<'a> Bits<'a> {
    pub fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            word: 0,
            filled: 0,
        }
    }

    pub fn put(&mut self, v: u32, width: u32) {
        self.word |= u64::from(v) << self.filled;
        self.filled += width;
        while self.filled >= 8 {
            self.out.push(self.word as u8);
            self.word >>= 8;
            self.filled -= 8;
        }
    }

    pub fn finish(self) {
        if self.filled > 0 {
            self.out.push(self.word as u8);
        }
    }
}

/// Value number `i` of those written by [`Bits`] with one width. 8 bytes must
/// follow the last one.
#[inline]
pub fn bits(data: &[u8], width: u32, i: usize) -> Option<u32> {
    let bit = i * width as usize;
    let v = word(data, bit / 8)? >> (bit % 8);
    Some((v & ((1u64 << width.min(32)) - 1)) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive() {
        for most in [0u32, 1, 6, 255, 70_000, u32::MAX] {
            let rows: Vec<Option<[u32; 3]>> = (0..200u32)
                .map(|i| {
                    let v = [i.wrapping_mul(0x9e37_79b9) & most, i, most];
                    (i % 64 < 50 && !(64..128).contains(&i)).then_some(v)
                })
                .collect();
            let bytes = pack(&rows).expect("pack");
            let t = Pages::new(&bytes, 3).expect("pages");
            assert_eq!(t.len(), 200);
            for (i, r) in rows.iter().enumerate() {
                assert_eq!(t.row::<3>(i), *r);
                assert_eq!(t.first(i), r.map(|r| r[0]));
            }
            assert_eq!(t.first(200), None);
        }
        let empty = pack::<1>(&[]).expect("pack");
        assert_eq!(Pages::new(&empty, 1).and_then(|t| t.first(0)), None);
    }

    #[test]
    fn damage_is_noticed_or_harmless() {
        let rows: Vec<_> = (0..150u32).map(|i| Some([i, i * 700])).collect();
        let good = pack(&rows).expect("pack");
        assert!(Pages::new(&good, 1).is_none());
        for i in 0..good.len() {
            for v in [0, 1, 0x7f, 0xff] {
                let mut bytes = good.clone();
                bytes[i] = v;
                for b in [&bytes[..], &good[..i]] {
                    if let Some(t) = Pages::new(b, 2) {
                        for r in 0..160 {
                            let _ = t.row::<2>(r);
                        }
                    }
                }
            }
        }
    }
}
