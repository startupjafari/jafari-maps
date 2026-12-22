//! LEB128 variable-length integers and bounds-checked reading.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corrupt(pub &'static str);

impl fmt::Display for Corrupt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "corrupt data: {}", self.0)
    }
}
impl std::error::Error for Corrupt {}

pub fn put(out: &mut Vec<u8>, mut v: u64) {
    while v >= 0x80 {
        out.push(v as u8 | 0x80);
        v >>= 7;
    }
    out.push(v as u8);
}

pub fn put_signed(out: &mut Vec<u8>, v: i64) {
    put(out, zigzag(v));
}

pub fn put_bytes(out: &mut Vec<u8>, b: &[u8]) {
    put(out, b.len() as u64);
    out.extend_from_slice(b);
}

pub const fn zigzag(v: i64) -> u64 {
    ((v << 1) ^ (v >> 63)) as u64
}

pub const fn unzigzag(v: u64) -> i64 {
    (v >> 1) as i64 ^ -((v & 1) as i64)
}

/// Sequential reader. Every method checks bounds: input is never trusted.
#[derive(Clone, Copy)]
pub struct Cursor<'a> {
    data: &'a [u8],
}

impl<'a> Cursor<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data }
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    pub fn remaining(&self) -> usize {
        self.data.len()
    }

    #[inline]
    pub fn varint(&mut self) -> Result<u64, Corrupt> {
        let mut v = 0u64;
        for (i, &b) in self.data.iter().take(10).enumerate() {
            if i == 9 && b > 1 {
                return Err(Corrupt("varint overflow"));
            }
            v |= u64::from(b & 0x7f) << (7 * i);
            if b < 0x80 {
                self.data = &self.data[i + 1..];
                return Ok(v);
            }
        }
        Err(Corrupt("truncated varint"))
    }

    #[inline]
    pub fn signed(&mut self) -> Result<i64, Corrupt> {
        self.varint().map(unzigzag)
    }

    /// Element count of a sequence whose items take at least one byte each,
    /// which stops a forged count from causing a huge allocation.
    pub fn count(&mut self) -> Result<usize, Corrupt> {
        let n = self.varint()?;
        if n > self.data.len() as u64 {
            return Err(Corrupt("count exceeds data"));
        }
        Ok(n as usize)
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8], Corrupt> {
        if n > self.data.len() {
            return Err(Corrupt("unexpected end"));
        }
        let (a, b) = self.data.split_at(n);
        self.data = b;
        Ok(a)
    }

    pub fn bytes(&mut self) -> Result<&'a [u8], Corrupt> {
        let n = self.count()?;
        self.take(n)
    }

    pub fn str(&mut self) -> Result<&'a str, Corrupt> {
        std::str::from_utf8(self.bytes()?).map_err(|_| Corrupt("invalid UTF-8"))
    }

    pub fn u8(&mut self) -> Result<u8, Corrupt> {
        Ok(self.take(1)?[0])
    }

    pub fn u32(&mut self) -> Result<u32, Corrupt> {
        let mut a = [0; 4];
        a.copy_from_slice(self.take(4)?);
        Ok(u32::from_le_bytes(a))
    }

    pub fn u64(&mut self) -> Result<u64, Corrupt> {
        let mut a = [0; 8];
        a.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut b = Vec::new();
        let vals = [0, 1, 127, 128, 300, u64::from(u32::MAX), u64::MAX];
        let signed = [0, -1, 1, i64::MIN, i64::MAX];
        vals.iter().for_each(|&v| put(&mut b, v));
        signed.iter().for_each(|&v| put_signed(&mut b, v));
        let mut c = Cursor::new(&b);
        vals.iter().for_each(|&v| assert_eq!(c.varint(), Ok(v)));
        signed.iter().for_each(|&v| assert_eq!(c.signed(), Ok(v)));
        assert!(c.is_empty());
    }

    #[test]
    fn rejects_bad_input() {
        assert!(Cursor::new(&[0x80]).varint().is_err());
        assert!(Cursor::new(&[0xff; 11]).varint().is_err());
        assert!(Cursor::new(&[200, 1, 0]).count().is_err());
        assert!(Cursor::new(&[2, 0xff, 0xfe]).str().is_err());
    }
}
