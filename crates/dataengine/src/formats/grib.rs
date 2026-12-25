//! GRIB2: one message with one field on a regular grid. FM 92 of the WMO
//! Manual on Codes, <https://codes.wmo.int/grib2>. Only the templates the
//! files of ECMWF Open Data use, and the simple packing.
//!
//! A message may be cut: rows go from north to south, so a country in the north
//! needs only the beginning of it.

use super::FormatError;
use super::aec;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum GribError {
    /// The data ends before the rows that are wanted.
    #[error("the message is cut")]
    Short,
    #[error("a damaged message")]
    Damaged,
    #[error("not supported: {0}")]
    Unsupported(&'static str),
}

impl From<GribError> for FormatError {
    fn from(e: GribError) -> Self {
        match e {
            GribError::Unsupported(what) => Self::Mapping(format!("GRIB2: {what}")),
            _ => Self::Syntax {
                format: "GRIB2",
                at: 0,
            },
        }
    }
}

type Result<T> = std::result::Result<T, GribError>;

/// More than a global grid of 0.1°.
const MAX_POINTS: u64 = 8_000_000;

/// What a message is about and where its points are.
#[derive(Clone, Debug, PartialEq)]
pub struct Head {
    /// Discipline, category and number of the parameter.
    pub code: [u8; 3],
    /// Start of the model run, seconds since 1970.
    pub run: i64,
    /// The time the values are for; of a sum its end.
    pub at: i64,
    /// Start of the interval of a sum or a mean.
    pub from: Option<i64>,
    /// It is the most in the interval, not a sum.
    pub peak: bool,
    pub columns: usize,
    pub rows: usize,
    /// Of the first point, degrees.
    pub west: f64,
    pub north: f64,
    /// Degrees between points: to the east and to the south.
    pub step: [f64; 2],
}

struct Packing {
    reference: f64,
    /// `2^E / 10^D`, and `10^D` for the reference.
    scale: f64,
    decimal: f64,
    bits: u32,
    aec: Option<aec::Params>,
}

/// Rows of a field from the north.
#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub head: Head,
    /// `rows × head.columns`; NaN where there is no value.
    pub values: Vec<f64>,
}

fn int(b: &[u8], at: usize, n: usize) -> Result<u64> {
    let b = b.get(at..at + n).ok_or(GribError::Damaged)?;
    Ok(b.iter().fold(0, |v, b| v << 8 | u64::from(*b)))
}

/// The first bit is the sign, not a complement.
fn signed(b: &[u8], at: usize, n: usize) -> Result<i64> {
    let v = int(b, at, n)?;
    let sign = 1u64 << (n * 8 - 1);
    Ok(if v & sign == 0 {
        v as i64
    } else {
        -((v & (sign - 1)) as i64)
    })
}

fn time(b: &[u8], at: usize) -> Result<i64> {
    let year = i16::try_from(int(b, at, 2)?).map_err(|_| GribError::Damaged)?;
    let mut n = [0i8; 5];
    for (i, n) in n.iter_mut().enumerate() {
        *n = i8::try_from(int(b, at + 2 + i, 1)?).map_err(|_| GribError::Damaged)?;
    }
    let t = jiff::civil::DateTime::new(year, n[0], n[1], n[2], n[3], n[4], 0)
        .and_then(|t| jiff::tz::Offset::UTC.to_timestamp(t));
    Ok(t.map_err(|_| GribError::Damaged)?.as_second())
}

/// Seconds of a number with its unit, table 4.4.
fn span(unit: u64, n: i64) -> Result<i64> {
    let one = match unit {
        0 => 60,
        1 => 3600,
        2 => 86400,
        10 => 3 * 3600,
        11 => 6 * 3600,
        12 => 12 * 3600,
        13 => 1,
        _ => return Err(GribError::Unsupported("a unit of time")),
    };
    n.checked_mul(one).ok_or(GribError::Damaged)
}

fn grid(s: &[u8]) -> Result<(usize, usize, [f64; 4])> {
    if int(s, 12, 2)? != 0 || s[5] != 0 {
        return Err(GribError::Unsupported("another grid than regular lat/lon"));
    }
    let (points, columns, rows) = (int(s, 6, 4)?, int(s, 30, 4)?, int(s, 34, 4)?);
    if int(s, 71, 1)? != 0 {
        return Err(GribError::Unsupported("the order of points"));
    }
    if columns < 2 || rows < 2 || columns * rows != points || points > MAX_POINTS {
        return Err(GribError::Damaged);
    }
    // The basic angle is 1° unless it is given.
    if ![0, u64::from(u32::MAX)].contains(&int(s, 38, 4)?) {
        return Err(GribError::Unsupported("the unit of angles"));
    }
    let degrees = |at: usize| signed(s, at, 4).map(|v| v as f64 / 1e6);
    let (north, west) = (degrees(46)?, degrees(50)?);
    let south = degrees(55)?;
    let step = [degrees(63)?, degrees(67)?];
    let last = north - step[1] * (rows - 1) as f64;
    let fits = (-90.0..=90.0).contains(&north)
        && (-360.0..=360.0).contains(&west)
        && step.iter().all(|s| *s > 0.0)
        && step[0] * (columns - 1) as f64 <= 360.0
        && (last - south).abs() < 0.01;
    if !fits {
        return Err(GribError::Damaged);
    }
    Ok((
        columns as usize,
        rows as usize,
        [west, north, step[0], step[1]],
    ))
}

/// Parameter, time, start of an interval and whether the most in it is told.
type Product = ([u8; 2], i64, Option<i64>, bool);

fn product(s: &[u8], run: i64) -> Result<Product> {
    let template = int(s, 7, 2)?;
    let start = run + span(int(s, 17, 1)?, signed(s, 18, 4)?)?;
    let (at, from, peak) = match template {
        0 => (start, None, false),
        // Table 4.10: 2 is a maximum.
        8 => (time(s, 34)?, Some(start), int(s, 46, 1)? == 2),
        _ => return Err(GribError::Unsupported("the kind of product")),
    };
    if from.is_some_and(|f| f > at) {
        return Err(GribError::Damaged);
    }
    Ok(([s[9], s[10]], at, from, peak))
}

fn packing(s: &[u8]) -> Result<Packing> {
    let template = int(s, 9, 2)?;
    let reference = f64::from(f32::from_bits(int(s, 11, 4)? as u32));
    let (e, d) = (signed(s, 15, 2)?, signed(s, 17, 2)?);
    let bits = int(s, 19, 1)? as u32;
    if !reference.is_finite() || e.abs() > 200 || d.abs() > 30 || bits > 32 {
        return Err(GribError::Damaged);
    }
    let aec = match template {
        0 => None,
        42 => {
            let flags = int(s, 21, 1)?;
            // Signed samples, and codes of the restricted set.
            if flags & 0x11 != 0 {
                return Err(GribError::Unsupported("a variant of CCSDS packing"));
            }
            Some(aec::Params {
                bits,
                block: int(s, 22, 1)? as usize,
                interval: int(s, 23, 2)? as usize,
                predicted: flags & 8 != 0,
                aligned: flags & 32 != 0,
            })
        }
        _ => return Err(GribError::Unsupported("the packing")),
    };
    let decimal = 10f64.powi(d as i32);
    Ok(Packing {
        reference,
        scale: 2f64.powi(e as i32) / decimal,
        decimal,
        bits,
        aec,
    })
}

/// The first `count` numbers of `bits` each.
fn plain(data: &[u8], bits: u32, count: usize) -> Result<Vec<u32>> {
    if data.len() * 8 < count * bits as usize {
        return Err(GribError::Short);
    }
    let one = |i: usize| {
        let (from, to) = (i * bits as usize, (i + 1) * bits as usize);
        let all = data[from / 8..to.div_ceil(8)].iter();
        let v = all.fold(0u64, |v, b| v << 8 | u64::from(*b));
        (v >> (to.div_ceil(8) * 8 - to) & ((1u64 << bits) - 1)) as u32
    };
    Ok((0..count).map(one).collect())
}

/// Reads the rows `0..rows` of the message at the start of `data`; `rows`
/// is told by the head. [`GribError::Short`] if they are not all here.
pub fn read(data: &[u8], rows: impl FnOnce(&Head) -> usize) -> Result<Field> {
    if data.len() < 16 {
        return Err(GribError::Short);
    }
    if &data[..4] != b"GRIB" {
        return Err(GribError::Damaged);
    }
    if data[7] != 2 {
        return Err(GribError::Unsupported("another edition than 2"));
    }
    let discipline = data[6];
    let whole = int(data, 8, 8)?;
    let data = &data[..data.len().min(usize::try_from(whole).unwrap_or(usize::MAX))];
    let (mut run, mut place, mut pack) = (None, None, None);
    let mut what: Option<Product> = None;
    let mut there: Option<&[u8]> = None;
    let mut at = 16;
    loop {
        let head = data.get(at..at + 5).ok_or(GribError::Short)?;
        let (len, number) = (int(head, 0, 4)? as usize, head[4]);
        if len < 5 {
            return Err(GribError::Damaged);
        }
        let end = at.checked_add(len).ok_or(GribError::Damaged)?;
        if number == 7 {
            let s = &data[at + 5..end.min(data.len())];
            let (Some(run), Some(p), Some((code, time, from, peak)), Some((points, pack))) =
                (run, place, what, pack)
            else {
                return Err(GribError::Damaged);
            };
            let (columns, all, [west, north, dx, dy]): (usize, usize, [f64; 4]) = p;
            let head = Head {
                code: [discipline, code[0], code[1]],
                run,
                at: time,
                from,
                peak,
                columns,
                rows: all,
                west,
                north,
                step: [dx, dy],
            };
            let rows = rows(&head).min(all);
            let values = values(s, &pack, there, points, rows * columns)?;
            return Ok(Field { head, values });
        }
        let s = data.get(at..end).ok_or(GribError::Short)?;
        match number {
            1 => run = Some(time(s, 12)?),
            2 => {}
            3 => place = Some(grid(s)?),
            4 => what = Some(product(s, run.ok_or(GribError::Damaged)?)?),
            5 => pack = Some((int(s, 5, 4)? as usize, packing(s)?)),
            6 => {
                there = match int(s, 5, 1)? {
                    255 => None,
                    0 => Some(&s[6..]),
                    _ => return Err(GribError::Unsupported("a predefined bitmap")),
                }
            }
            _ => return Err(GribError::Damaged),
        }
        at = end;
    }
}

fn values(
    data: &[u8],
    p: &Packing,
    there: Option<&[u8]>,
    points: usize,
    count: usize,
) -> Result<Vec<f64>> {
    let has = |map: &[u8], i: usize| map[i / 8] >> (7 - i % 8) & 1 == 1;
    let packed = match there {
        None => count,
        Some(map) if map.len() * 8 < count => return Err(GribError::Damaged),
        Some(map) => (0..count).filter(|i| has(map, *i)).count(),
    };
    if packed > points {
        return Err(GribError::Damaged);
    }
    let numbers = match &p.aec {
        // A constant field has no data.
        _ if p.bits == 0 => vec![0; packed],
        None => plain(data, p.bits, packed)?,
        Some(a) => aec::decode(data, a, packed)?,
    };
    let mut numbers = numbers
        .into_iter()
        .map(|x| p.reference / p.decimal + f64::from(x) * p.scale);
    Ok(match there {
        None => numbers.collect(),
        Some(map) => (0..count)
            .map(|i| has(map, i).then(|| numbers.next()).flatten())
            .map(|v| v.unwrap_or(f64::NAN))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::grib;

    fn sample(name: &str) -> Vec<u8> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        std::fs::read(dir.join(format!("ecmwf_{name}_north.grib2"))).unwrap()
    }

    /// The numbers beside are of ecCodes 2.x, the reader of ECMWF itself.
    #[test]
    fn real_fields_as_eccodes_reads_them() {
        let all = [
            (
                "2t",
                16,
                [0, 0, 0],
                [239.60443115234375, 265.10443115234375, 5702166.59375],
                22692,
                244.60443115234375,
            ),
            (
                "tp",
                72,
                [0, 1, 193],
                [0.0, 0.023681640625, 122.163330078125],
                102996,
                0.0001220703125,
            ),
            (
                "sd",
                24,
                [0, 1, 254],
                [0.03515625, 0.09765625, 2477.13671875],
                11756,
                0.0859375,
            ),
        ];
        for (name, rows, code, [min, max, sum], most, one) in all {
            let data = sample(name);
            let f = read(&data, |_| rows).unwrap();
            let h = &f.head;
            assert_eq!((h.columns, h.rows, h.code), (1440, 721, code), "{name}");
            assert_eq!((h.west, h.north, h.step), (180.0, 90.0, [0.25, 0.25]));
            // 2026-12-23 12:00 UTC and 24 hours.
            assert_eq!((h.run, h.at), (1_798_027_200, 1_798_113_600));
            assert_eq!(h.from, (name == "tp").then_some(h.run));
            let v = &f.values;
            assert_eq!(v.len(), rows * 1440);
            let fold = |f: fn(f64, f64) -> f64| v.iter().copied().reduce(f).unwrap();
            assert_eq!((fold(f64::min), fold(f64::max)), (min, max), "{name}");
            assert!((v.iter().sum::<f64>() - sum).abs() < 1e-6, "{name}");
            assert_eq!(v.iter().position(|x| *x == max), Some(most), "{name}");
            assert_eq!(v[5 * 1440 + 100], one, "{name}");
            // The rest of the file is not here.
            assert_eq!(read(&data, |_| rows + 20), Err(GribError::Short));
        }
    }

    #[test]
    fn damage_is_told_and_not_a_panic() {
        let plain = grib([0, 0, 0], 86_400 * 9000, 6, false, |_, lat| lat / 10.0);
        let whole = read(&plain, |h| h.rows).unwrap();
        assert_eq!((whole.values[0], whole.values[683]), (9.0, -9.0));
        for (data, rows) in [(plain, 19), (sample("2t"), 16)] {
            for n in (0..data.len()).step_by(11) {
                // Without the end of the message the values are still whole.
                if let Err(e) = read(&data[..n], |_| rows) {
                    assert_eq!(e, GribError::Short, "{n}");
                }
            }
            for n in 0..data.len().min(700) {
                let mut c = data.clone();
                c[n] ^= [0xff, 0x80, 1][n % 3];
                let _ = read(&c, |h| h.rows.min(rows));
            }
        }
    }

    #[test]
    fn a_huge_grid_is_refused_before_memory_is_taken() {
        let mut m = grib([0, 0, 0], 86_400 * 9000, 6, false, |_, _| 0.0);
        // The section 3 begins at 37.
        let at = 37;
        for (i, n) in [(6, 4_000_000_000u32), (30, 2_000_000), (34, 2000)] {
            m[at + i..at + i + 4].copy_from_slice(&n.to_be_bytes());
        }
        assert_eq!(read(&m, |h| h.rows), Err(GribError::Damaged));
        assert_eq!(read(b"GRIB", |h| h.rows), Err(GribError::Short));
        assert_eq!(read(&[0; 99], |h| h.rows), Err(GribError::Damaged));
    }

    #[test]
    fn a_bitmap_has_no_values() {
        let m = grib([0, 0, 0], 86_400 * 9000, 6, false, |_, _| 1.0);
        let at = m.len() - 4 - (684 * 2 + 5) - 6;
        assert_eq!(m[at + 4..at + 6], [6, 255]);
        let mut c = m[..at].to_vec();
        let mut map = vec![0xff; 684 / 8 + 1];
        map[0] = 0b1011_1111;
        c.extend((map.len() as u32 + 6).to_be_bytes());
        c.extend([6, 0]);
        c.extend(map);
        c.extend(&m[at + 6..]);
        let len = c.len() as u64;
        c[8..16].copy_from_slice(&len.to_be_bytes());
        let v = read(&c, |_| 2).unwrap().values;
        assert!(v[1].is_nan());
        assert_eq!((v[0], v[2]), (1.0, 1.0));
    }
}
