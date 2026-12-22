//! External merge sort: orders any amount of records in bounded memory.
//!
//! Writers fill buffers in parallel; a full buffer is sorted and written to
//! disk as a run, and [`Sorter::finish`] merges the runs into one stream.

use anyhow::{Context, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Mutex;

pub type Key = [u64; 2];

#[derive(Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Record {
    pub key: Key,
    pub data: Vec<u8>,
}

pub struct Sorter {
    dir: tempfile::TempDir,
    /// Bytes a writer holds before it writes a run.
    limit: usize,
    idle: Mutex<Vec<Writer>>,
    runs: Mutex<Vec<File>>,
}

#[derive(Default)]
pub struct Writer {
    data: Vec<u8>,
    index: Vec<(Key, usize, u32)>,
}

impl Writer {
    pub fn push(&mut self, key: Key, data: &[u8]) {
        self.index.push((key, self.data.len(), data.len() as u32));
        self.data.extend_from_slice(data);
    }

    fn size(&self) -> usize {
        self.data.len() + self.index.len() * size_of::<(Key, usize, u32)>()
    }
}

impl Sorter {
    /// Temporary files live in `dir`, which must exist, and vanish with `self`.
    pub fn new(dir: &Path, limit: usize) -> Result<Self> {
        Ok(Self {
            dir: tempfile::Builder::new().prefix(".sort").tempdir_in(dir)?,
            limit,
            idle: Mutex::default(),
            runs: Mutex::default(),
        })
    }

    /// Lends a writer to `f`. Call it once per batch of records.
    pub fn with<T>(&self, f: impl FnOnce(&mut Writer) -> T) -> Result<T> {
        let mut w = self
            .idle
            .lock()
            .expect("no panics")
            .pop()
            .unwrap_or_default();
        let out = f(&mut w);
        if w.size() > self.limit {
            self.spill(&mut w)?;
        }
        self.idle.lock().expect("no panics").push(w);
        Ok(out)
    }

    fn spill(&self, w: &mut Writer) -> Result<()> {
        if w.index.is_empty() {
            return Ok(());
        }
        let data = &w.data;
        let bytes = |&(_, at, len): &(Key, usize, u32)| &data[at..at + len as usize];
        w.index
            .sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| bytes(a).cmp(bytes(b))));
        let mut out = BufWriter::with_capacity(1 << 18, tempfile::tempfile_in(self.dir.path())?);
        for e in &w.index {
            out.write_all(&e.0[0].to_le_bytes())?;
            out.write_all(&e.0[1].to_le_bytes())?;
            out.write_all(&e.2.to_le_bytes())?;
            out.write_all(bytes(e))?;
        }
        let mut file = out.into_inner().map_err(|e| e.into_error())?;
        std::io::Seek::rewind(&mut file)?;
        self.runs.lock().expect("no panics").push(file);
        w.data.clear();
        w.index.clear();
        Ok(())
    }

    /// Records in key order; records with equal keys are ordered by content,
    /// so the result does not depend on how the threads ran.
    pub fn finish(self) -> Result<Merge> {
        for mut w in std::mem::take(&mut *self.idle.lock().expect("no panics")) {
            self.spill(&mut w)?;
        }
        let mut runs = Vec::new();
        let mut heap = BinaryHeap::new();
        for file in std::mem::take(&mut *self.runs.lock().expect("no panics")) {
            let mut r = BufReader::with_capacity(1 << 17, file);
            if let Some(rec) = read(&mut r)? {
                heap.push(Reverse((rec, runs.len())));
            }
            runs.push(r);
        }
        Ok(Merge {
            runs,
            heap,
            _dir: self.dir,
        })
    }
}

fn read(r: &mut impl Read) -> Result<Option<Record>> {
    let mut head = [0; 20];
    match r.read_exact(&mut head) {
        Err(e) if e.kind() == ErrorKind::UnexpectedEof => return Ok(None),
        other => other.context("reading a temporary run")?,
    }
    let word = |i: usize| u64::from_le_bytes(head[i..i + 8].try_into().expect("8 bytes"));
    let len = u32::from_le_bytes(head[16..].try_into().expect("4 bytes"));
    let mut data = vec![0; len as usize];
    r.read_exact(&mut data).context("reading a temporary run")?;
    Ok(Some(Record {
        key: [word(0), word(8)],
        data,
    }))
}

pub struct Merge {
    runs: Vec<BufReader<File>>,
    heap: BinaryHeap<Reverse<(Record, usize)>>,
    _dir: tempfile::TempDir,
}

impl Iterator for Merge {
    type Item = Result<Record>;

    fn next(&mut self) -> Option<Self::Item> {
        let Reverse((rec, i)) = self.heap.pop()?;
        match read(&mut self.runs[i]) {
            Ok(Some(next)) => self.heap.push(Reverse((next, i))),
            Ok(None) => {}
            Err(e) => return Some(Err(e)),
        }
        Some(Ok(rec))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rayon::prelude::*;

    #[test]
    fn sorts_across_runs_and_threads() {
        let dir = tempfile::tempdir().unwrap();
        let s = Sorter::new(dir.path(), 2000).unwrap();
        (0..200u64).into_par_iter().for_each(|i| {
            s.with(|w| {
                for j in 0..50 {
                    let v = (i * 50 + j) * 7919 % 10_000;
                    w.push([v / 10, 0], &v.to_be_bytes());
                }
            })
            .unwrap();
        });
        assert!(s.runs.lock().unwrap().len() > 10);
        let got: Vec<u64> = s
            .finish()
            .unwrap()
            .map(|r| u64::from_be_bytes(r.unwrap().data.try_into().unwrap()))
            .collect();
        assert_eq!(got, (0..10_000).collect::<Vec<_>>());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
