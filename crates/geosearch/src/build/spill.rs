//! Bytes that wait in a file without a name. What a large country needs only
//! now and then stays on disk, and the system keeps as much of it in memory
//! as there is room for.

use crate::table::TableWriter;
use memmap2::Mmap;
use std::fs::File;
use std::io::{BufWriter, Result, Write};
use std::path::Path;

pub struct Spill {
    file: BufWriter<File>,
    len: u64,
}

impl Spill {
    pub fn new(dir: &Path) -> Result<Self> {
        let file = BufWriter::with_capacity(1 << 20, tempfile::tempfile_in(dir)?);
        Ok(Self { file, len: 0 })
    }

    /// Returns the place of the first byte.
    pub fn push(&mut self, bytes: &[u8]) -> Result<u64> {
        let at = self.len;
        self.file.write_all(bytes)?;
        self.len += bytes.len() as u64;
        Ok(at)
    }

    pub fn into_file(self) -> Result<File> {
        self.file.into_inner().map_err(|e| e.into_error())
    }

    pub fn finish(self) -> Result<Stored> {
        if self.len == 0 {
            return Ok(Stored(None));
        }
        let file = self.into_file()?;
        // SAFETY: the file has no name and its only handle is here, so nobody
        // else can write to it or make it shorter.
        Ok(Stored(Some(unsafe { Mmap::map(&file)? })))
    }
}

#[derive(Default)]
pub struct Stored(Option<Mmap>);

impl Stored {
    pub fn bytes(&self) -> &[u8] {
        self.0.as_deref().unwrap_or_default()
    }
}

/// A table whose records are on disk.
pub struct SpillTable {
    table: TableWriter,
    file: Spill,
}

impl SpillTable {
    pub fn new(dir: &Path) -> Result<Self> {
        Ok(Self {
            table: TableWriter::default(),
            file: Spill::new(dir)?,
        })
    }

    pub fn push(&mut self, record: &[u8]) -> Result<()> {
        self.table.push(record);
        self.file.push(&self.table.data)?;
        self.table.start += self.table.data.len() as u64;
        self.table.data.clear();
        Ok(())
    }

    /// Offsets and records.
    pub fn finish(self) -> Result<(Vec<u64>, Stored)> {
        Ok((self.table.offsets, self.file.finish()?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_table_on_disk_is_the_same_table() {
        let dir = tempfile::tempdir().expect("a directory");
        for n in [0usize, 1, 40, 5_000] {
            let mut memory = TableWriter::default();
            let mut disk = SpillTable::new(dir.path()).expect("a file");
            for i in 0..n {
                let record = vec![i as u8; i % 300];
                memory.push(&record);
                disk.push(&record).expect("written");
            }
            let (offsets, data) = disk.finish().expect("mapped");
            assert_eq!(offsets, memory.offsets);
            assert_eq!(data.bytes(), memory.data);
        }
    }
}
