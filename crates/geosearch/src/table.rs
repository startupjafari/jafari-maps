//! Variable-length records addressed by number: only every sixteenth offset
//! is stored, the records in between are skipped by their lengths.

use geocore::varint::{self, Corrupt, Cursor};

const STEP: u64 = 16;

#[derive(Default)]
pub struct TableWriter {
    pub offsets: Vec<u64>,
    pub data: Vec<u8>,
    /// Bytes of records that are no longer in `data`.
    pub start: u64,
    count: u64,
}

impl TableWriter {
    pub fn push(&mut self, record: &[u8]) {
        if self.count.is_multiple_of(STEP) {
            self.offsets.push(self.start + self.data.len() as u64);
        }
        self.count += 1;
        varint::put_bytes(&mut self.data, record);
    }
}

#[derive(Clone, Copy)]
pub struct Table<'a> {
    pub offsets: &'a [u64],
    pub data: &'a [u8],
}

impl<'a> Table<'a> {
    /// Where record `i` begins, nearly: up to fifteen others come before it.
    /// `None` when there is no such record.
    pub fn near(&self, i: u64) -> Option<&'a [u8]> {
        let at = self.offsets.get(usize::try_from(i / STEP).ok()?)?;
        self.data.get(usize::try_from(*at).ok()?..)
    }

    /// The index entry that leads to record `i`.
    pub fn entry(i: u64) -> usize {
        usize::try_from(i / STEP).unwrap_or(usize::MAX)
    }

    pub fn get(&self, i: u64) -> Result<&'a [u8], Corrupt> {
        self.from(i)?.next().ok_or(Corrupt("record number"))?
    }

    /// Consecutive records starting with number `i`.
    pub fn from(&self, i: u64) -> Result<impl Iterator<Item = Result<&'a [u8], Corrupt>>, Corrupt> {
        let at = usize::try_from(i / STEP)
            .ok()
            .and_then(|s| self.offsets.get(s))
            .and_then(|o| self.data.get(usize::try_from(*o).ok()?..))
            .ok_or(Corrupt("record number"))?;
        let mut c = Cursor::new(at);
        for _ in 0..i % STEP {
            c.bytes()?;
        }
        Ok(std::iter::from_fn(move || {
            (!c.is_empty()).then(|| c.bytes())
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let mut w = TableWriter::default();
        let rec = |i: u64| vec![i as u8; (i % 200) as usize];
        (0..1000).for_each(|i| w.push(&rec(i)));
        let t = Table {
            offsets: &w.offsets,
            data: &w.data,
        };
        for i in 0..1000 {
            assert_eq!(t.get(i).unwrap(), rec(i));
        }
        assert_eq!(t.from(990).unwrap().count(), 10);
        assert!(t.get(1000).is_err());
        assert!(t.get(u64::MAX).is_err());
    }
}
