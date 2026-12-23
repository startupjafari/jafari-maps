//! The decoder allocates as much as the header of a page says before it reads
//! the page, so the headers are looked through first.

use super::super::{FormatError, Limits};
use super::BAD;
use parquet::file::metadata::ParquetMetaData;
use std::collections::HashMap;

/// Values of one column for each record that is allowed: lists are longer.
const VALUES: u64 = 10;
/// `DELTA_BYTE_ARRAY`: a text of two bytes may repeat a megabyte of the one
/// before it.
const PREFIXES: i64 = 7;

/// Thrift, compact protocol: only what a page header consists of.
struct Reader<'d> {
    data: &'d [u8],
    at: usize,
}

#[derive(Default)]
struct Page {
    uncompressed: i64,
    compressed: i64,
    values: i64,
    encoding: i64,
}

impl Reader<'_> {
    fn byte(&mut self) -> Result<u8, FormatError> {
        let b = *self.data.get(self.at).ok_or(BAD)?;
        self.at += 1;
        Ok(b)
    }

    fn varint(&mut self) -> Result<u64, FormatError> {
        let mut v = 0;
        for shift in (0..64).step_by(7) {
            let b = self.byte()?;
            v |= u64::from(b & 0x7f) << shift;
            if b < 0x80 {
                return Ok(v);
            }
        }
        Err(BAD)
    }

    fn int(&mut self) -> Result<i64, FormatError> {
        let v = self.varint()?;
        Ok((v >> 1) as i64 ^ -((v & 1) as i64))
    }

    /// Calls `number` with the path of every integer: the field of the header
    /// and the field inside it.
    fn fields(
        &mut self,
        outer: i64,
        depth: usize,
        number: &mut dyn FnMut(i64, i64, i64),
    ) -> Result<(), FormatError> {
        let mut id = 0i64;
        loop {
            let b = self.byte()?;
            if b == 0 {
                return Ok(());
            }
            id = match b >> 4 {
                0 => self.int()?,
                delta => id.checked_add(delta.into()).ok_or(BAD)?,
            };
            match b & 15 {
                1 | 2 => {}
                3 => _ = self.byte()?,
                4..=6 => {
                    let v = self.int()?;
                    match depth {
                        0 => number(id, 0, v),
                        1 => number(outer, id, v),
                        _ => {}
                    }
                }
                7 => self.skip(8)?,
                8 => {
                    let n = self.varint()?;
                    self.skip(n)?;
                }
                12 if depth < 4 => self.fields(id, depth + 1, number)?,
                // No header has lists or maps.
                _ => return Err(BAD),
            }
        }
    }

    fn skip(&mut self, n: u64) -> Result<(), FormatError> {
        let to = usize::try_from(n).ok().and_then(|n| self.at.checked_add(n));
        self.at = to.filter(|to| *to <= self.data.len()).ok_or(BAD)?;
        Ok(())
    }

    fn page(&mut self) -> Result<Page, FormatError> {
        let mut p = Page::default();
        // Of a repeated field the largest counts, whichever the decoder takes.
        self.fields(0, 0, &mut |outer, id, v| {
            let field = match (outer, id) {
                (2, 0) => &mut p.uncompressed,
                (3, 0) => &mut p.compressed,
                (5 | 7 | 8, 1) => &mut p.values,
                (5, 2) | (8, 4) if v == PREFIXES => &mut p.encoding,
                _ => return,
            };
            // A negative size must not be hidden by another one.
            if v < 0 || *field >= 0 {
                *field = if v < 0 { v } else { v.max(*field) };
            }
        })?;
        Ok(p)
    }
}

pub fn check(data: &[u8], meta: &ParquetMetaData, limits: &Limits) -> Result<(), FormatError> {
    let mut size = 0u64;
    let mut values: HashMap<usize, u64> = HashMap::new();
    for group in meta.row_groups() {
        for (i, column) in group.columns().iter().enumerate() {
            let (start, len) = column.byte_range();
            let end = start.checked_add(len).ok_or(BAD)?;
            let range = usize::try_from(start).ok().zip(usize::try_from(end).ok());
            let (start, end) = range.ok_or(BAD)?;
            let part = data.get(start..end).ok_or(BAD)?;
            let mut r = Reader { data: part, at: 0 };
            let values = values.entry(i).or_default();
            while r.at < part.len() {
                let p = r.page()?;
                let number = |v: i64| u64::try_from(v).map_err(|_| BAD);
                r.skip(number(p.compressed)?)?;
                size = size.saturating_add(number(p.uncompressed)?);
                *values = values.saturating_add(number(p.values)?);
                if size > limits.bytes.saturating_mul(5)
                    || *values > limits.records.saturating_mul(VALUES)
                {
                    return Err(FormatError::TooLarge);
                }
                if p.encoding == PREFIXES {
                    let what = "the DELTA_BYTE_ARRAY encoding is not read";
                    return Err(FormatError::Mapping(what.into()));
                }
            }
        }
    }
    Ok(())
}
