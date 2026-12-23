//! A table of numbers in files of schema 3 (now `pages.rs`), in which every column takes only as many bits as its
//! largest value needs. Rows are read one by one, straight from the file.
//!
//! Layout: rows and columns (`u32` each), a byte with the width of every
//! column, zeros up to 8 bytes; then the bits of the rows one after another,
//! the lowest first, and 8 spare bytes so that any value can be read by one
//! load.

const HEAD: usize = 16;
pub const COLUMNS: usize = 8;

#[derive(Clone, Copy)]
pub struct Table<'a> {
    rows: usize,
    /// First bit of every column in a row, and its width.
    columns: [(u8, u8); COLUMNS],
    row_bits: usize,
    data: &'a [u8],
}

impl<'a> Table<'a> {
    /// `None` when the bytes are not a table of so many columns.
    pub fn new(bytes: &'a [u8], columns: usize) -> Option<Self> {
        let (head, data) = bytes.split_at_checked(HEAD)?;
        let int = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let rows = int(0) as usize;
        if int(4) as usize != columns || columns > COLUMNS {
            return None;
        }
        let mut list = [(0, 0); COLUMNS];
        let mut row_bits = 0u8;
        for (c, w) in list.iter_mut().zip(&head[8..8 + columns]) {
            if *w > 32 {
                return None;
            }
            *c = (row_bits, *w);
            row_bits = row_bits.checked_add(*w)?;
        }
        let row_bits = usize::from(row_bits);
        let size = rows.checked_mul(row_bits)?.div_ceil(8) + 8;
        (data.len() == size).then_some(Self {
            rows,
            columns: list,
            row_bits,
            data,
        })
    }

    pub fn len(&self) -> usize {
        self.rows
    }

    #[inline]
    pub fn get(&self, row: usize, column: usize) -> Option<u32> {
        if row >= self.rows {
            return None;
        }
        let (first, width) = self.columns[column];
        let bit = row * self.row_bits + usize::from(first);
        let word = self.data.get(bit / 8..)?.first_chunk::<8>()?;
        let v = u64::from_le_bytes(*word) >> (bit % 8);
        Some((v & ((1 << width) - 1)) as u32)
    }
}

/// Bytes of a table with the given rows.
#[cfg(test)]
pub fn pack<const N: usize>(rows: impl ExactSizeIterator<Item = [u32; N]> + Clone) -> Vec<u8> {
    const { assert!(N <= COLUMNS) };
    let mut most = [0u32; N];
    for r in rows.clone() {
        for (m, v) in most.iter_mut().zip(r) {
            *m |= v;
        }
    }
    let widths = most.map(|m| 32 - m.leading_zeros());
    let row_bits: u32 = widths.iter().sum();
    let count = rows.len();
    let mut out = Vec::with_capacity(HEAD + (count * row_bits as usize).div_ceil(8) + 8);
    out.extend_from_slice(&(count as u32).to_le_bytes());
    out.extend_from_slice(&(N as u32).to_le_bytes());
    out.extend(widths.iter().map(|w| *w as u8));
    out.resize(HEAD, 0);
    let (mut word, mut filled) = (0u64, 0u32);
    for r in rows {
        for (v, w) in r.into_iter().zip(widths) {
            word |= u64::from(v) << filled;
            filled += w;
            while filled >= 8 {
                out.push(word as u8);
                word >>= 8;
                filled -= 8;
            }
        }
    }
    if filled > 0 {
        out.push(word as u8);
    }
    out.extend_from_slice(&[0; 8]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_survive() {
        for most in [0u32, 1, 6, 255, 70_000, u32::MAX] {
            let rows: Vec<[u32; 3]> = (0..100u32)
                .map(|i| [i.wrapping_mul(0x9e37_79b9) & most, i, most])
                .collect();
            let bytes = pack(rows.iter().copied());
            let t = Table::new(&bytes, 3).expect("table");
            assert_eq!(t.len(), 100);
            for (i, r) in rows.iter().enumerate() {
                let got = [0, 1, 2].map(|c| t.get(i, c));
                assert_eq!(got, r.map(Some));
            }
            assert_eq!(t.get(100, 0), None);
        }
        let empty = pack(std::iter::empty::<[u32; 1]>());
        assert_eq!(Table::new(&empty, 1).and_then(|t| t.get(0, 0)), None);
    }

    #[test]
    fn damage_is_noticed_or_harmless() {
        let good = pack((0..50u32).map(|i| [i, i * 7]));
        for n in 0..good.len() {
            assert!(Table::new(&good[..n], 2).is_none());
        }
        assert!(Table::new(&good, 1).is_none());
        for i in 0..HEAD {
            for v in [1, 33, 0xff] {
                let mut bytes = good.clone();
                bytes[i] = v;
                if let Some(t) = Table::new(&bytes, 2) {
                    for r in 0..60 {
                        let _ = (t.get(r, 0), t.get(r, 1));
                    }
                }
            }
        }
    }
}
