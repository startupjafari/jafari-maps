//! Members of a ZIP archive, one after the other and never whole in memory.
//! PKWARE APPNOTE 6.3.10, without encryption, spanning and ZIP64.
//! Members that share bytes are an error: a small archive would hold any
//! number of large files. What is unpacked is limited by who opens a member.

use super::FormatError;
use std::io::{self, Read};

/// Names in the directory of an archive.
const MEMBERS: usize = 10_000;

pub struct Member<'d> {
    pub name: String,
    method: u16,
    crc: u32,
    size: u64,
    data: &'d [u8],
}

fn broken() -> FormatError {
    FormatError::Syntax {
        format: "ZIP",
        at: 0,
    }
}

fn u16le(d: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(at..at + 2)?.try_into().ok()?))
}

fn u32le(d: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?))
}

pub fn is_zip(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04")
}

pub fn members(archive: &[u8]) -> Result<Vec<Member<'_>>, FormatError> {
    list(archive).ok_or_else(broken)?
}

fn list(a: &[u8]) -> Option<Result<Vec<Member<'_>>, FormatError>> {
    // The end record is followed only by a comment of up to 64 KiB.
    let from = a.len().saturating_sub(22 + 65_535);
    let end = (from..a.len())
        .rev()
        .find(|&i| a[i..].starts_with(b"PK\x05\x06"))?;
    let count = usize::from(u16le(a, end + 10)?);
    if count > MEMBERS {
        return Some(Err(FormatError::TooLarge));
    }
    let mut at = u32le(a, end + 16)? as usize;
    let mut out = Vec::new();
    let mut places = Vec::new();
    for _ in 0..count {
        let head = a.get(at..)?;
        if !head.starts_with(b"PK\x01\x02") {
            return None;
        }
        let field = |i| u16le(head, i).map(usize::from);
        let (name, extra, comment) = (field(28)?, field(30)?, field(32)?);
        let local = u32le(head, 42)? as usize;
        let skip =
            usize::from(u16le(a, local.checked_add(26)?)?) + usize::from(u16le(a, local + 28)?);
        let data = local + 30 + skip;
        let end = data.checked_add(u32le(head, 20)? as usize)?;
        places.push((local, end));
        out.push(Member {
            name: String::from_utf8_lossy(head.get(46..46 + name)?).into_owned(),
            method: u16le(head, 10)?,
            crc: u32le(head, 16)?,
            size: u32le(head, 24)?.into(),
            data: a.get(data..end)?,
        });
        at += 46 + name + extra + comment;
    }
    places.sort_unstable();
    let apart = places.windows(2).all(|w| w[0].1 <= w[1].0);
    apart.then_some(Ok(out))
}

impl<'d> Member<'d> {
    /// Unpacked; [`Reader`] gives no more.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// The contents; an error at the end if they are not what was packed.
    pub fn open(&self, max: u64) -> Result<Reader<'d>, FormatError> {
        if self.size > max {
            return Err(FormatError::TooLarge);
        }
        let inner: Box<dyn Read + 'd> = match self.method {
            0 => Box::new(self.data),
            8 => Box::new(flate2::read::DeflateDecoder::new(self.data)),
            _ => return Err(broken()),
        };
        Ok(Reader {
            inner,
            left: self.size,
            sum: flate2::Crc::new(),
            crc: self.crc,
        })
    }

    pub fn whole(&self, max: u64) -> Result<Vec<u8>, FormatError> {
        let mut out = Vec::new();
        self.open(max)?
            .read_to_end(&mut out)
            .map_err(|_| broken())?;
        Ok(out)
    }

    /// `a/b.shp` with the ending `.shp` is `a/b`.
    pub fn stem(&self, ending: &str) -> Option<&str> {
        let at = self.name.len().checked_sub(ending.len())?;
        let (stem, end) = (self.name.get(..at)?, self.name.get(at..)?);
        // What macOS adds to every file.
        let shadow = stem.starts_with("__MACOSX/");
        (end.eq_ignore_ascii_case(ending) && !shadow).then_some(stem)
    }
}

pub struct Reader<'d> {
    inner: Box<dyn Read + 'd>,
    left: u64,
    sum: flate2::Crc,
    crc: u32,
}

impl Read for Reader<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let bad = |what| Err(io::Error::new(io::ErrorKind::InvalidData, what));
        if self.left == 0 {
            // More than was promised, or something else.
            if self.inner.read(&mut [0])? > 0 {
                return bad("size");
            }
            return if self.sum.sum() == self.crc {
                Ok(0)
            } else {
                bad("checksum")
            };
        }
        let most = buf
            .len()
            .min(usize::try_from(self.left).unwrap_or(usize::MAX));
        let n = self.inner.read(&mut buf[..most])?;
        if n == 0 {
            return bad("cut short");
        }
        self.sum.update(&buf[..n]);
        self.left -= n as u64;
        Ok(n)
    }
}
