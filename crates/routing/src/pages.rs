//! Columns of numbers in pages of [`ROWS`] rows. A page stores the smallest
//! value of every column once and then only the differences, in as many bits
//! as its own rows need: neighbours on the map have close numbers. Rows are
//! read one by one, straight from the file.
//!
//! [`GROUP`] rows share a head with the smallest values in all of them, and
//! nothing else in a page tells its place in the file. So when something is
//! added elsewhere the pages stay the same bytes, only heads change.
//!
//! Layout: rows and columns (`u32` each); heads of the groups; pages; 8 spare
//! bytes so that any value can be read by one load. The head of a group: place of
//! its first page in units of 4 bytes, `u32`; a `u32` per column, which is added
//! to its values; a `u16` per page, its place after the first one in the same
//! units, [`EMPTY`] — no rows. A page: how many rows it has; a byte per column —
//! width of the differences in bits, and in the upper two bits the size of the
//! smallest value (0, 1, 2 or 4 bytes); the smallest values; the bits of the
//! rows, the lowest first.

pub const ROWS: usize = 64;
pub const COLUMNS: usize = 8;
pub const GROUP: usize = 64 * ROWS;
const HEAD: usize = 8;
const SIZES: [usize; 4] = [0, 1, 2, 4];
const EMPTY: u16 = u16::MAX;

#[derive(Clone, Copy)]
pub struct Pages<'a> {
    rows: usize,
    columns: usize,
    heads: &'a [u8],
    data: &'a [u8],
}

#[inline]
fn word(data: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(*data.get(at..)?.first_chunk::<8>()?))
}

#[inline]
fn int(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(*data.get(at..)?.first_chunk::<4>()?))
}

/// Bytes in the head of a group.
fn head(columns: usize) -> usize {
    4 + 4 * columns + 2 * (GROUP / ROWS)
}

impl<'a> Pages<'a> {
    /// `None` when the bytes are not pages of so many columns.
    pub fn new(bytes: &'a [u8], columns: usize) -> Option<Self> {
        let (first, rest) = bytes.split_at_checked(HEAD)?;
        let (rows, own) = (int(first, 0)? as usize, int(first, 4)? as usize);
        if own != columns || columns > COLUMNS {
            return None;
        }
        let (heads, data) = rest.split_at_checked(rows.div_ceil(GROUP) * head(columns))?;
        (data.len() >= 8).then_some(Self {
            rows,
            columns,
            heads,
            data,
        })
    }

    /// Numbers of rows; some may have no values.
    pub fn len(&self) -> usize {
        self.rows
    }

    /// The first `N` columns of a row.
    #[inline]
    pub fn row<const N: usize>(&self, row: usize) -> Option<[u32; N]> {
        if row >= self.rows || N > self.columns {
            return None;
        }
        let group = &self.heads[row / GROUP * head(self.columns)..][..head(self.columns)];
        let place = 4 + 4 * self.columns + row % GROUP / ROWS * 2;
        let place = u16::from_le_bytes([group[place], group[place + 1]]);
        if place == EMPTY {
            return None;
        }
        let start = (int(group, 0)? as usize + usize::from(place)) * 4;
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
                let v = word(self.data, at)?;
                let v = (v & ((1 << (8 * size)) - 1)) as u32;
                base[c] = int(group, 4 + 4 * c)?.wrapping_add(v);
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

/// Rows without a value may only be the last ones of a page.
pub fn pack<const N: usize>(
    mut rows: impl Iterator<Item = Option<[u32; N]>>,
) -> anyhow::Result<Vec<u8>> {
    const { assert!(N <= COLUMNS) };
    let (mut heads, mut data) = (Vec::new(), Vec::<u8>::new());
    let (mut group, mut total) = (Vec::with_capacity(GROUP), 0u32);
    loop {
        group.clear();
        group.extend(rows.by_ref().take(GROUP));
        if group.is_empty() {
            break;
        }
        total += group.len() as u32;
        let mut origin = [u32::MAX; N];
        for r in group.iter().flatten() {
            for c in 0..N {
                origin[c] = origin[c].min(r[c]);
            }
        }
        let start = data.len() / 4;
        heads.extend_from_slice(&u32::try_from(start)?.to_le_bytes());
        for o in &origin {
            heads.extend_from_slice(&o.to_le_bytes());
        }
        let mut pages = group.chunks(ROWS);
        for _ in 0..GROUP / ROWS {
            let page = pages.next().unwrap_or(&[]);
            let mut place = EMPTY;
            if page.iter().any(Option::is_some) {
                place = u16::try_from(data.len() / 4 - start)?;
                put_page(page, &origin, &mut data);
            }
            heads.extend_from_slice(&place.to_le_bytes());
        }
    }
    let first = [total.to_le_bytes(), (N as u32).to_le_bytes()].concat();
    Ok([&first, &heads, &data, &[0u8; 8][..]].concat())
}

fn put_page<const N: usize>(page: &[Option<[u32; N]>], origin: &[u32; N], data: &mut Vec<u8>) {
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
    let widths: [u32; N] = std::array::from_fn(|c| 32 - (high[c] - low[c]).leading_zeros());
    let base: [u32; N] = std::array::from_fn(|c| low[c] - origin[c]);
    let sizes = base.map(|v| match v {
        0 => 0,
        1..=0xff => 1,
        0x100..=0xffff => 2,
        _ => 3,
    });
    data.extend((0..N).map(|c| widths[c] as u8 | sizes[c] << 6));
    for c in 0..N {
        data.extend_from_slice(&base[c].to_le_bytes()[..SIZES[usize::from(sizes[c])]]);
    }
    let mut bits = Bits::new(data);
    for r in page.iter().flatten() {
        for c in 0..N {
            bits.put(r[c] - low[c], widths[c]);
        }
    }
    bits.finish();
    data.resize(data.len().next_multiple_of(4), 0);
}

/// Numbers in the file of things that are numbered without gaps in memory:
/// every cell begins at a page, and the large ones at a group.
#[derive(Default)]
pub struct Numbers {
    /// First numbers of the cells in memory and in the file.
    dense: Vec<u32>,
    file: Vec<u32>,
    count: u32,
    total: u32,
}

impl Numbers {
    /// Cells follow one another: the size, and what to begin at.
    pub fn new(cells: impl Iterator<Item = (u32, usize)>) -> Self {
        let mut out = Self::default();
        for (size, step) in cells {
            out.total = out.total.next_multiple_of(step as u32);
            out.dense.push(out.count);
            out.file.push(out.total);
            out.count += size;
            out.total += size;
        }
        out.total = out.total.next_multiple_of(ROWS as u32);
        out
    }

    /// How many numbers there are in the file.
    pub fn total(&self) -> u32 {
        self.total
    }

    pub fn file(&self, i: u32) -> u32 {
        let k = self.dense.partition_point(|d| *d <= i) - 1;
        self.file[k] + (i - self.dense[k])
    }

    /// For every number in the file the one in memory.
    pub fn rows(&self) -> impl Iterator<Item = Option<u32>> {
        let ends = self.dense[1..].iter().copied().chain([self.count]);
        let stops = self.file[1..].iter().copied().chain([self.total]);
        (self.dense.iter().zip(ends))
            .zip(self.file.iter().zip(stops))
            .flat_map(|((a, z), (from, to))| {
                (0..to - from).map(move |i| (i < z - a).then_some(a + i))
            })
    }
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
            let rows: Vec<Option<[u32; 3]>> = (0..9000u32)
                .map(|i| {
                    let v = [i.wrapping_mul(0x9e37_79b9) & most, i, most];
                    (i % 64 < 50 && !(64..128).contains(&i)).then_some(v)
                })
                .collect();
            let bytes = pack(rows.iter().copied()).expect("pack");
            let t = Pages::new(&bytes, 3).expect("pages");
            assert_eq!(t.len(), rows.len());
            for (i, r) in rows.iter().enumerate() {
                assert_eq!(t.row::<3>(i), *r);
                assert_eq!(t.first(i), r.map(|r| r[0]));
            }
            assert_eq!(t.first(9000), None);
        }
        let empty = pack::<1>(std::iter::empty()).expect("pack");
        assert_eq!(Pages::new(&empty, 1).and_then(|t| t.first(0)), None);
    }

    #[test]
    fn a_new_page_leaves_the_others_as_they_are() {
        let table = |more: u32| {
            let rows = (0..3 * GROUP as u32).map(|i| {
                let first = i < 64;
                Some([if first { i ^ more } else { i * 5 + more * 9 }])
            });
            pack(rows).expect("pack")
        };
        let (a, b) = (table(1), table(2));
        let differ = a.iter().zip(&b).filter(|(a, b)| a != b).count();
        assert!(a.len() == b.len() && differ < 120, "{differ}");
    }

    #[test]
    fn numbers_have_gaps_only_in_the_file() {
        let n = Numbers::new([(70, GROUP), (3, ROWS), (128, GROUP), (1, ROWS)].into_iter());
        let all: Vec<_> = n.rows().collect();
        assert_eq!(all.len(), n.total() as usize);
        assert!(all.iter().flatten().copied().eq(0..202));
        for (f, d) in all.iter().enumerate() {
            assert!(d.is_none_or(|d| n.file(d) == f as u32));
        }
        assert_eq!([69, 70, 73, 201].map(|i| n.file(i)), [69, 128, 4096, 4224]);
    }

    #[test]
    fn damage_is_noticed_or_harmless() {
        let rows: Vec<_> = (0..150u32).map(|i| Some([i, i * 700])).collect();
        let good = pack(rows.into_iter()).expect("pack");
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
