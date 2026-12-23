//! ESRI Shapefile and dBASE readers, from the published descriptions, and
//! just enough ZIP to open the archives they come in.

use geocore::Coord;
use std::io::Read;

#[derive(Debug, thiserror::Error)]
pub enum ShapeError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("broken {0}")]
    Broken(&'static str),
    #[error("unsupported {0}")]
    Unsupported(&'static str),
    #[error("{0:?} is not in the archive")]
    Missing(String),
    #[error("too large")]
    TooLarge,
}

type Result<T> = std::result::Result<T, ShapeError>;

/// Larger than any member we read; stops decompression bombs.
const MAX_MEMBER: usize = 512 << 20;

fn bytes<const N: usize>(d: &[u8], at: usize) -> Option<[u8; N]> {
    d.get(at..at.checked_add(N)?)?.try_into().ok()
}
fn u16le(d: &[u8], at: usize) -> Option<usize> {
    bytes(d, at).map(|b| u16::from_le_bytes(b).into())
}
fn u32le(d: &[u8], at: usize) -> Option<usize> {
    bytes(d, at).map(|b| u32::from_le_bytes(b) as usize)
}
fn f64le(d: &[u8], at: usize) -> Option<f64> {
    bytes(d, at)
        .map(f64::from_le_bytes)
        .filter(|v| v.is_finite())
}

/// The member of a ZIP archive whose name ends with `suffix`.
pub fn unzip(archive: &[u8], suffix: &str) -> Result<Vec<u8>> {
    unzip_up_to(archive, suffix, MAX_MEMBER)
}

/// [`unzip`] of a member that is not larger than `max` bytes.
pub fn unzip_up_to(archive: &[u8], suffix: &str, max: usize) -> Result<Vec<u8>> {
    let broken = || ShapeError::Broken("zip");
    // The end record is followed only by a comment of up to 64 KiB.
    let from = archive.len().saturating_sub(22 + 65_535);
    let end = (from..archive.len())
        .rev()
        .find(|&i| archive[i..].starts_with(b"PK\x05\x06"))
        .ok_or_else(broken)?;
    let count = u16le(archive, end + 10).ok_or_else(broken)?;
    let mut at = u32le(archive, end + 16).ok_or_else(broken)?;
    for _ in 0..count {
        let head = archive.get(at..).ok_or_else(broken)?;
        if !head.starts_with(b"PK\x01\x02") {
            return Err(broken());
        }
        let field = |i| u16le(head, i).ok_or_else(broken);
        let (name_len, extra, comment) = (field(28)?, field(30)?, field(32)?);
        let name = head.get(46..46 + name_len).ok_or_else(broken)?;
        if !name.ends_with(suffix.as_bytes()) {
            at += 46 + name_len + extra + comment;
            continue;
        }
        let method = field(10)?;
        let word = |i| u32le(head, i).ok_or_else(broken);
        let (crc, packed, size, local) = (word(16)?, word(20)?, word(24)?, word(42)?);
        if size > max {
            return Err(ShapeError::TooLarge);
        }
        let skip = u16le(archive, local + 26)
            .zip(u16le(archive, local + 28))
            .ok_or_else(broken)?;
        let data = local + 30 + skip.0 + skip.1;
        let data = archive.get(data..data + packed).ok_or_else(broken)?;
        let out = match method {
            0 => data.to_vec(),
            8 => {
                let mut out = Vec::with_capacity(size);
                flate2::read::DeflateDecoder::new(data)
                    .take(size as u64 + 1)
                    .read_to_end(&mut out)?;
                out
            }
            _ => return Err(ShapeError::Unsupported("zip method")),
        };
        let mut sum = flate2::Crc::new();
        sum.update(&out);
        if out.len() != size || sum.sum() as usize != crc {
            return Err(broken());
        }
        return Ok(out);
    }
    Err(ShapeError::Missing(suffix.into()))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shape {
    Null,
    Points(Vec<Coord>),
    Lines(Vec<Vec<Coord>>),
    /// Rings of one or more polygons, open; which are holes follows from
    /// nesting.
    Rings(Vec<Vec<Coord>>),
}

/// Reads the main file (`.shp`); coordinates must be degrees.
pub fn shapes(d: &[u8]) -> Result<Vec<Shape>> {
    let broken = || ShapeError::Broken("shapefile");
    if bytes::<4>(d, 0) != Some(9994i32.to_be_bytes()) || d.len() < 100 {
        return Err(broken());
    }
    let mut out = Vec::new();
    let mut at = 100;
    while at < d.len() {
        let words = u32::from_be_bytes(bytes(d, at + 4).ok_or_else(broken)?) as usize;
        let rec = d.get(at + 8..at + 8 + words * 2).ok_or_else(broken)?;
        at += 8 + words * 2;
        let point = |i: usize| -> Option<Coord> {
            let (x, y) = (f64le(rec, i)?, f64le(rec, i + 8)?);
            // Data drawn up to the edge of the world may miss it by a hair.
            (x.abs() <= 180.001 && y.abs() <= 90.001).then(|| Coord::from_degrees(x, y))
        };
        // Kinds 10 and 20 higher add Z and M values after the same body.
        out.push(match u32le(rec, 0).ok_or_else(broken)? {
            0 => Shape::Null,
            1 | 11 | 21 => Shape::Points(vec![point(4).ok_or_else(broken)?]),
            kind @ (3 | 13 | 23 | 5 | 15 | 25) => {
                let parts = u32le(rec, 36).ok_or_else(broken)?;
                let points = u32le(rec, 40).ok_or_else(broken)?;
                let body = parts
                    .checked_mul(4)
                    .map(|v| v + 44)
                    .filter(|b| points.checked_mul(16).is_some_and(|n| b + n <= rec.len()))
                    .ok_or_else(broken)?;
                let mut lines = Vec::with_capacity(parts);
                for p in 0..parts {
                    let start = u32le(rec, 44 + p * 4).ok_or_else(broken)?;
                    let end = if p + 1 < parts {
                        u32le(rec, 48 + p * 4).ok_or_else(broken)?
                    } else {
                        points
                    };
                    if start > end || end > points {
                        return Err(broken());
                    }
                    let line: Option<Vec<Coord>> =
                        (start..end).map(|i| point(body + i * 16)).collect();
                    let mut line = line.ok_or_else(broken)?;
                    if kind % 10 == 5 && line.len() > 1 && line.first() == line.last() {
                        line.pop();
                    }
                    lines.push(line);
                }
                if kind % 10 == 5 {
                    Shape::Rings(lines)
                } else {
                    Shape::Lines(lines)
                }
            }
            _ => return Err(ShapeError::Unsupported("shape type")),
        });
    }
    Ok(out)
}

/// Attribute table (`.dbf`) in UTF-8.
pub struct Table {
    fields: Vec<(String, usize, usize)>,
    rows: Vec<Vec<u8>>,
}

impl Table {
    pub fn parse(d: &[u8]) -> Result<Self> {
        let broken = || ShapeError::Broken("dbf");
        let count = u32le(d, 4).ok_or_else(broken)?;
        let (head, size) = (
            u16le(d, 8).ok_or_else(broken)?,
            u16le(d, 10).ok_or_else(broken)?,
        );
        let (mut fields, mut at, mut offset) = (Vec::new(), 32, 1);
        while *d.get(at).ok_or_else(broken)? != 0x0d {
            let f = d.get(at..at + 32).ok_or_else(broken)?;
            let end = f[..11].iter().position(|b| *b == 0).unwrap_or(11);
            let name = String::from_utf8_lossy(&f[..end]).to_ascii_lowercase();
            let len = usize::from(f[16]);
            fields.push((name, offset, len));
            offset += len;
            at += 32;
        }
        if offset > size || size == 0 {
            return Err(broken());
        }
        let body = d.get(head..).ok_or_else(broken)?;
        if body.len() / size < count {
            return Err(broken());
        }
        let rows = body.chunks(size).take(count).map(<[u8]>::to_vec).collect();
        Ok(Self { fields, rows })
    }

    pub fn len(&self) -> usize {
        self.rows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Value of a field, trimmed; field names ignore case. Empty is `None`.
    pub fn get(&self, row: usize, field: &str) -> Option<String> {
        let (_, at, len) = self
            .fields
            .iter()
            .find(|f| f.0.eq_ignore_ascii_case(field))?;
        let raw = self.rows.get(row)?.get(*at..at + len)?;
        let text = String::from_utf8_lossy(raw);
        let text = text.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        (!text.is_empty()).then(|| text.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polygon_file() -> Vec<u8> {
        let mut rec = 5u32.to_le_bytes().to_vec();
        rec.extend([0; 32]);
        rec.extend(1u32.to_le_bytes());
        rec.extend(4u32.to_le_bytes());
        rec.extend(0u32.to_le_bytes());
        for v in [0.0f64, 0.0, 0.0, 1.5, 2.0, 0.0, 0.0, 0.0] {
            rec.extend(v.to_le_bytes());
        }
        let mut d = 9994u32.to_be_bytes().to_vec();
        d.resize(100, 0);
        d.extend(1u32.to_be_bytes());
        d.extend((rec.len() as u32 / 2).to_be_bytes());
        d.extend(rec);
        d
    }

    fn table() -> Vec<u8> {
        let mut d = vec![3, 0, 0, 0, 1, 0, 0, 0, 65, 0, 9, 0];
        d.resize(32, 0);
        let mut f = b"NAME".to_vec();
        f.resize(32, 0);
        f[16] = 8;
        d.extend(f);
        d.push(0x0d);
        d.push(b' ');
        d.extend("Іле ".as_bytes());
        d.push(b' ');
        d
    }

    #[test]
    fn reads_shapes_and_attributes() {
        let s = shapes(&polygon_file()).unwrap();
        let c = |x, y| Coord::from_degrees(x, y);
        assert_eq!(
            s,
            [Shape::Rings(vec![vec![
                c(0.0, 0.0),
                c(0.0, 1.5),
                c(2.0, 0.0)
            ]])]
        );
        let t = Table::parse(&table()).unwrap();
        assert_eq!(t.get(0, "name").as_deref(), Some("Іле"));
        assert_eq!((t.get(0, "x"), t.get(1, "name")), (None, None));
    }

    fn zip(name: &str, data: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(data).unwrap();
        let packed = z.finish().unwrap();
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let mut mid = Vec::new();
        mid.extend(8u16.to_le_bytes());
        mid.extend([0; 4]);
        mid.extend(crc.sum().to_le_bytes());
        mid.extend((packed.len() as u32).to_le_bytes());
        mid.extend((data.len() as u32).to_le_bytes());
        mid.extend((name.len() as u16).to_le_bytes());
        mid.extend([0; 2]);
        let mut out = b"PK\x03\x04\x14\0\0\0".to_vec();
        out.extend(&mid);
        out.extend(name.as_bytes());
        out.extend(&packed);
        let dir = out.len() as u32;
        out.extend(b"PK\x01\x02\x14\0\x14\0\0\0");
        out.extend(&mid);
        out.extend([0; 14]);
        out.extend(name.as_bytes());
        let len = out.len() as u32 - dir;
        out.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
        out.extend(len.to_le_bytes());
        out.extend(dir.to_le_bytes());
        out.extend([0; 2]);
        out
    }

    #[test]
    fn opens_archives_and_survives_damage() {
        let z = zip("a/lakes.shp", &polygon_file());
        assert_eq!(unzip(&z, ".shp").unwrap(), polygon_file());
        assert!(matches!(unzip(&z, ".dbf"), Err(ShapeError::Missing(_))));
        for i in 0..z.len() {
            let _ = unzip(&z[..i], ".shp");
            let mut bad = z.clone();
            bad[i] ^= 0x55;
            if let Ok(d) = unzip(&bad, ".shp") {
                assert_eq!(d, polygon_file()); // damage outside of the data
            }
        }
        for good in [polygon_file(), table()] {
            for i in 0..good.len() {
                let _ = (shapes(&good[..i]), Table::parse(&good[..i]));
                let mut bad = good.clone();
                bad[i] ^= 0xff;
                let _ = shapes(&bad);
                if let Ok(t) = Table::parse(&bad) {
                    let _ = t.get(0, "name");
                }
            }
        }
    }
}
