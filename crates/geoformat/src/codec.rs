//! Block compression: zstd frames prefixed with the raw size.

use crate::{Error, Result};
#[cfg(feature = "native")]
use geocore::varint;
use geocore::varint::Cursor;

/// Refuse to inflate anything larger: protects against decompression bombs.
pub const MAX_RAW: usize = 1 << 30;

/// Default level for data that is written once and read many times.
pub const LEVEL: i32 = 15;

#[cfg(feature = "native")]
pub fn compress(raw: &[u8], level: i32) -> Result<Vec<u8>> {
    let mut out = Vec::with_capacity(raw.len() / 3 + 16);
    varint::put(&mut out, raw.len() as u64);
    out.extend_from_slice(&zstd::bulk::compress(raw, level)?);
    Ok(out)
}

pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    let mut c = Cursor::new(data);
    let len = usize::try_from(c.varint()?).unwrap_or(usize::MAX);
    if len > MAX_RAW {
        return Err(Error::Invalid("block is too large"));
    }
    let body = c.take(c.remaining())?;
    let raw = inflate(body, len)?;
    if raw.len() != len {
        return Err(Error::Invalid("wrong raw size of a block"));
    }
    Ok(raw)
}

#[cfg(feature = "native")]
fn inflate(body: &[u8], len: usize) -> Result<Vec<u8>> {
    Ok(zstd::bulk::decompress(body, len)?)
}

#[cfg(not(feature = "native"))]
fn inflate(body: &[u8], len: usize) -> Result<Vec<u8>> {
    inflate_pure(body, len)
}

/// Pure Rust decoder used in the browser; compiled everywhere so that tests
/// can prove both decoders agree.
#[cfg_attr(feature = "native", allow(dead_code))]
fn inflate_pure(body: &[u8], len: usize) -> Result<Vec<u8>> {
    use std::io::Read;
    let bad = || Error::Invalid("broken zstd frame");
    let dec = ruzstd::decoding::StreamingDecoder::new(body).map_err(|_| bad())?;
    // The size is only a claim: grow with real data, stop just past the claim.
    let mut out = Vec::with_capacity(len.min(1 << 20));
    dec.take(len as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| bad())?;
    Ok(out)
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;

    #[test]
    fn both_decoders_agree() {
        let raw: Vec<u8> = (0..200_000u32)
            .flat_map(|i| (i / 7).to_le_bytes())
            .collect();
        for level in [1, 9, 19] {
            let z = compress(&raw, level).unwrap();
            assert_eq!(decompress(&z).unwrap(), raw);
            let mut c = Cursor::new(&z);
            let len = c.varint().unwrap() as usize;
            assert_eq!(
                inflate_pure(c.take(c.remaining()).unwrap(), len).unwrap(),
                raw
            );
        }
    }

    #[test]
    fn lying_size_is_an_error() {
        let z = compress(b"hello hello hello", 3).unwrap();
        for claim in [3u8, 100] {
            let mut bad = z.clone();
            bad[0] = claim;
            assert!(decompress(&bad).is_err());
        }
        assert!(decompress(&[]).is_err());
        assert!(decompress(&[0xff, 0xff, 0xff, 0xff, 0x7f]).is_err());
    }
}
