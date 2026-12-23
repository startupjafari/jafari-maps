//! Content-defined chunking: the borders of chunks follow the bytes around
//! them, so data inserted into a file moves the rest without changing it.
//! Method: W. Xia et al., "FastCDC: a Fast and Efficient Content-Defined
//! Chunking Approach for Data Deduplication", USENIX ATC 2016.

use crate::{At, Control, Error, Result, go};
use std::fs::File;
use std::io::Read;
use std::path::Path;

const MIN: usize = 4 << 10;
const AVERAGE: usize = 16 << 10;
pub const MAX: usize = 64 << 10;

/// Pseudo-random numbers by byte (SplitMix64). Other numbers would only
/// find fewer common chunks: a package records the borders it uses.
const GEAR: [u64; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 256 {
        let mut z = (i as u64 + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        t[i] = z ^ (z >> 31);
        i += 1;
    }
    t
};

/// Length of the first chunk of `data`; the rest of the file must follow
/// unless `data` has at least [`MAX`] bytes.
pub fn cut(data: &[u8]) -> usize {
    let end = data.len().min(MAX);
    if end <= MIN {
        return end;
    }
    let mut h = 0u64;
    // The top bits depend on the last 64 bytes. A border is rarer before the
    // average size and more frequent after it.
    for (i, &b) in data.iter().enumerate().take(end).skip(MIN) {
        h = (h << 1).wrapping_add(GEAR[b as usize]);
        let bits = if i < AVERAGE { 16 } else { 12 };
        if h >> (64 - bits) == 0 {
            return i + 1;
        }
    }
    end
}

/// Splits a file, checking it against its size and hash.
/// `f` gets the offset and the bytes of each chunk.
pub fn split(
    path: &Path,
    want: &geobuild::manifest::FileRecord,
    c: &dyn Control,
    advance: &mut dyn FnMut(u64),
    f: &mut dyn FnMut(u64, &[u8]),
) -> Result<()> {
    let mut file = File::open(path).at(path)?;
    let mut buf = vec![0; 8 << 20];
    let (mut start, mut len) = (0, 0);
    let mut offset = 0;
    let mut whole = blake3::Hasher::new();
    loop {
        go(c)?;
        buf.copy_within(start..start + len, 0);
        start = 0;
        while len < buf.len() {
            match file.read(&mut buf[len..]).at(path)? {
                0 => break,
                n => {
                    whole.update(&buf[len..len + n]);
                    len += n;
                }
            }
        }
        let last = len < buf.len();
        while len >= MAX || (last && len > 0) {
            let n = cut(&buf[start..start + len]);
            f(offset, &buf[start..start + n]);
            offset += n as u64;
            advance(n as u64);
            start += n;
            len -= n;
        }
        if last {
            break;
        }
    }
    if offset != want.bytes || whole.finalize().to_hex().as_str() != want.blake3 {
        return Err(Error::Dataset(format!(
            "{} differs from its manifest",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn noise(seed: u64, n: usize) -> Vec<u8> {
        let mut out = vec![0; n];
        let mut h = blake3::Hasher::new();
        h.update(&seed.to_le_bytes());
        h.finalize_xof().fill(&mut out);
        out
    }

    fn chunks(mut d: &[u8]) -> Vec<&[u8]> {
        let mut v = Vec::new();
        while !d.is_empty() {
            let (a, b) = d.split_at(cut(d));
            v.push(a);
            d = b;
        }
        v
    }

    #[test]
    fn an_insertion_changes_only_its_neighbourhood() {
        let a = noise(1, 8 << 20);
        let mut b = a.clone();
        b.splice(3_000_000..3_000_000, noise(2, 777));
        let old: std::collections::HashSet<_> = chunks(&a).into_iter().collect();
        let new: Vec<_> = chunks(&b);
        assert!(new.iter().all(|c| c.len() <= MAX));
        let average = a.len() / old.len();
        assert!((10_000..30_000).contains(&average), "{average}");
        assert!(new.iter().filter(|c| !old.contains(*c)).count() <= 4);
    }
}
