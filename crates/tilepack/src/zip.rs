//! ZIP (APPNOTE 6.3.10) without ZIP64, encryption and parts: files stored or
//! deflated. A set of 3D Tiles is thousands of small files, and one archive of
//! them is easier to carry, to sign and to check. A `.3tz` is one too.

use crate::{Error, Pages, Result, beside, publish};
use flate2::{Compression, Crc, write::DeflateEncoder};
use std::collections::BTreeMap;
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};

/// The largest file that is unpacked, bytes.
pub const MAX_FILE: u32 = 64 << 20;
const MAX_TABLE: u32 = 32 << 20;
const MAX_ENTRIES: usize = 65_534;

#[derive(Clone, Copy)]
struct Entry {
    at: u32,
    packed: u32,
    size: u32,
    crc: u32,
    deflate: bool,
}

pub struct Archive {
    file: Pages,
    entries: BTreeMap<String, Entry>,
}

/// A relative path that cannot leave the archive, in the letters that need no
/// escaping in an address.
pub fn safe(name: &str) -> bool {
    let part = |p: &str| {
        !p.is_empty()
            && !p.starts_with('.')
            && p.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    name.len() <= 200 && name.split('/').count() <= 16 && name.split('/').all(part)
}

fn word(d: &[u8], at: usize) -> u32 {
    u32::from(d[at]) | u32::from(d[at + 1]) << 8
}

fn long(d: &[u8], at: usize) -> u32 {
    word(d, at) | word(d, at + 2) << 16
}

const DAMAGED: Error = Error::Damaged("ZIP");

impl Archive {
    pub fn open(path: &Path) -> Result<Self> {
        let file = Pages::open(path)?;
        // The end of the table of contents, before a comment of 64 KiB at most.
        let len = file.len.min(22 + 65_535) as usize;
        let from = file.len - len as u64;
        let tail = file.read(from, len)?;
        let end = (0..(len + 1).saturating_sub(22)).rev().find(|i| {
            tail[*i..].starts_with(b"PK\x05\x06") && i + 22 + word(&tail, i + 20) as usize == len
        });
        let end = end.ok_or(DAMAGED)?;
        let d = &tail[end..];
        let (count, size, start) = (word(d, 10) as usize, long(d, 12), long(d, 16));
        if count > MAX_ENTRIES || start == u32::MAX {
            return Err(Error::Unsupported("ZIP64"));
        }
        if long(d, 4) != 0
            || word(d, 8) as usize != count
            || size > MAX_TABLE
            || u64::from(start) + u64::from(size) != from + end as u64
        {
            return Err(DAMAGED);
        }
        let table = file.read(start.into(), size as usize)?;
        let mut entries = BTreeMap::new();
        let mut rest = &table[..];
        for _ in 0..count {
            if rest.len() < 46 || !rest.starts_with(b"PK\x01\x02") {
                return Err(DAMAGED);
            }
            let name_len = word(rest, 28) as usize;
            let whole = 46 + name_len + (word(rest, 30) + word(rest, 32)) as usize;
            if rest.len() < whole {
                return Err(DAMAGED);
            }
            let name = std::str::from_utf8(&rest[46..46 + name_len]).map_err(|_| DAMAGED)?;
            let e = Entry {
                at: long(rest, 42),
                packed: long(rest, 20),
                size: long(rest, 24),
                crc: long(rest, 16),
                deflate: match word(rest, 10) {
                    0 => false,
                    8 => true,
                    _ => return Err(Error::Unsupported("the compression in the ZIP")),
                },
            };
            if word(rest, 8) & 1 != 0 {
                return Err(Error::Unsupported("an encrypted ZIP"));
            }
            // Directories, and the index of a `.3tz`, are of no use here.
            if !name.ends_with('/') && !name.starts_with('@') {
                if !safe(name) {
                    return Err(Error::Damaged("a name in the ZIP"));
                }
                if entries.insert(name.to_owned(), e).is_some() {
                    return Err(Error::Damaged("a file twice in the ZIP"));
                }
            }
            rest = &rest[whole..];
        }
        if !rest.is_empty() {
            return Err(DAMAGED);
        }
        Ok(Self { file, entries })
    }

    /// Names and sizes.
    pub fn files(&self) -> impl Iterator<Item = (&str, u32)> {
        self.entries.iter().map(|(n, e)| (n.as_str(), e.size))
    }

    /// A number that changes with the file.
    pub fn sum(&self, name: &str) -> Option<u32> {
        self.entries.get(name).map(|e| e.crc)
    }

    pub fn get(&self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(e) = self.entries.get(name) else {
            return Ok(None);
        };
        if e.size > MAX_FILE || e.packed > MAX_FILE {
            return Err(Error::Damaged("a file in the ZIP is too large"));
        }
        let head = self.file.read(e.at.into(), 30)?;
        if !head.starts_with(b"PK\x03\x04") {
            return Err(DAMAGED);
        }
        let skip = 30 + word(&head, 26) + word(&head, 28);
        let packed = self
            .file
            .read(u64::from(e.at) + u64::from(skip), e.packed as usize)?;
        let data = if e.deflate {
            // Grows with what is there, not with what is promised.
            let mut out = Vec::new();
            flate2::read::DeflateDecoder::new(&packed[..])
                .take(u64::from(e.size) + 1)
                .read_to_end(&mut out)
                .map_err(|_| DAMAGED)?;
            out
        } else {
            packed
        };
        let mut crc = Crc::new();
        crc.update(&data);
        if data.len() != e.size as usize || crc.sum() != e.crc {
            return Err(Error::Damaged("the sum of a file in the ZIP"));
        }
        Ok(Some(data))
    }
}

/// The same files make the same archive: there is no time in it.
pub struct Writer {
    out: BufWriter<tempfile::NamedTempFile>,
    target: PathBuf,
    entries: BTreeMap<String, Entry>,
    at: u64,
}

impl Writer {
    pub fn create(target: &Path) -> Result<Self> {
        Ok(Self {
            out: BufWriter::new(beside(target)?),
            target: target.to_owned(),
            entries: BTreeMap::new(),
            at: 0,
        })
    }

    pub fn add(&mut self, name: &str, data: &[u8]) -> Result<()> {
        if !safe(name) || self.entries.contains_key(name) {
            return Err(Error::Wrong("a name that is not allowed in the ZIP"));
        }
        if data.len() > MAX_FILE as usize || self.entries.len() == MAX_ENTRIES {
            return Err(Error::Wrong("too much for a ZIP"));
        }
        let mut z = DeflateEncoder::new(Vec::new(), Compression::default());
        z.write_all(data)?;
        let packed = z.finish()?;
        let deflate = packed.len() < data.len();
        let body = if deflate { &packed[..] } else { data };
        let mut crc = Crc::new();
        crc.update(data);
        let e = Entry {
            at: u32::try_from(self.at).map_err(|_| Error::Wrong("more than 4 GiB in a ZIP"))?,
            packed: body.len() as u32,
            size: data.len() as u32,
            crc: crc.sum(),
            deflate,
        };
        let mut head = b"PK\x03\x04".to_vec();
        head.extend(common(&e, name));
        head.extend([0; 2]);
        head.extend(name.as_bytes());
        self.out.write_all(&head)?;
        self.out.write_all(body)?;
        self.at += (head.len() + body.len()) as u64;
        self.entries.insert(name.to_owned(), e);
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        let start = u32::try_from(self.at).map_err(|_| Error::Wrong("more than 4 GiB in a ZIP"))?;
        let mut table = Vec::new();
        for (name, e) in &self.entries {
            table.extend(b"PK\x01\x02\x14\0");
            table.extend(common(e, name));
            // No extra fields, no comment, the first part, no attributes.
            table.extend([0; 12]);
            table.extend(e.at.to_le_bytes());
            table.extend(name.as_bytes());
        }
        let count = (self.entries.len() as u16).to_le_bytes();
        let size = (table.len() as u32).to_le_bytes();
        table.extend(b"PK\x05\x06\0\0\0\0");
        table.extend(count);
        table.extend(count);
        table.extend(size);
        table.extend(start.to_le_bytes());
        table.extend([0; 2]);
        self.out.write_all(&table)?;
        let file = self.out.into_inner().map_err(|e| e.into_error())?;
        publish(file, &self.target)
    }
}

/// From the version that is needed to the length of the name.
fn common(e: &Entry, name: &str) -> Vec<u8> {
    let mut d = vec![20, 0, 0, 0, if e.deflate { 8 } else { 0 }, 0];
    // The first of January 1980.
    d.extend([0, 0, 0x21, 0]);
    for n in [e.crc, e.packed, e.size] {
        d.extend(n.to_le_bytes());
    }
    d.extend((name.len() as u16).to_le_bytes());
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back_and_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.zip");
        let mut w = Writer::create(&path).unwrap();
        let long = vec![7u8; 10_000];
        w.add("tileset.json", b"{}").unwrap();
        w.add("a/b/0.glb", &long).unwrap();
        for bad in ["../x", "/x", "a//b", ".x", "a\\b", "a b", "", "a/b/0.glb"] {
            assert!(w.add(bad, b"").is_err(), "{bad}");
        }
        w.finish().unwrap();
        let read = |d: &[u8]| -> Result<Vec<u8>> {
            std::fs::write(&path, d).unwrap();
            let a = Archive::open(&path)?;
            let names: Vec<String> = a.files().map(|f| f.0.to_owned()).collect();
            let mut all = Vec::new();
            for n in names {
                all.extend(a.get(&n)?.unwrap());
            }
            assert!(a.get("none").unwrap().is_none());
            Ok(all)
        };
        let good = std::fs::read(&path).unwrap();
        assert!(good.len() < 1000);
        assert_eq!(read(&good).unwrap(), [&long[..], b"{}"].concat());
        for cut in 0..good.len() {
            assert!(read(&good[..cut]).is_err(), "{cut}");
        }
        for i in 0..good.len() {
            for flip in [1, 0x80, 0xff] {
                let mut bad = good.clone();
                bad[i] ^= flip;
                let _ = read(&bad);
            }
        }
    }
}
