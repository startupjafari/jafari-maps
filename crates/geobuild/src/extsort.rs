//! External merge sort: orders any amount of records in bounded memory.
//!
//! Writers fill buffers in parallel; a full buffer is sorted and written to
//! disk as a run, and [`Sorter::finish`] merges the runs into one stream.
//! Runs are compressed lightly: a build of a large country needs several times
//! the size of its result in between.

use anyhow::{Context, Result};
use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fs::File;
use std::io::{BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::Path;
use std::sync::Mutex;

pub type Key = [u64; 2];

/// Runs merged at once. More are first merged into fewer: each open run costs
/// memory and a file handle, and systems allow 1024 handles by default.
const FAN_IN: usize = 128;
/// Bytes a reader of a run may look back for: this is the memory of a run.
const WINDOW_LOG: u32 = 18;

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

    /// How many records there are.
    pub fn len(&self) -> usize {
        self.index.len()
    }

    pub fn is_empty(&self) -> bool {
        self.index.is_empty()
    }

    /// What was pushed, in the order in which [`Sorter::finish`] gives it.
    pub fn into_records(self) -> Vec<Record> {
        let data = &self.data;
        let mut out: Vec<Record> = (self.index.iter())
            .map(|&(key, at, len)| Record {
                key,
                data: data[at..at + len as usize].to_vec(),
            })
            .collect();
        out.sort_unstable();
        out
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
        let mut out = RunWriter::new(self.dir.path())?;
        for e in &w.index {
            out.push(e.0, bytes(e))?;
        }
        let run = out.finish()?;
        self.runs.lock().expect("no panics").push(run);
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
        let mut runs = std::mem::take(&mut *self.runs.lock().expect("no panics"));
        while runs.len() > FAN_IN {
            // The oldest first: later runs are as large as they are.
            let rest = runs.split_off(FAN_IN);
            let mut out = RunWriter::new(self.dir.path())?;
            for r in Merge::new(runs, None)? {
                let r = r?;
                out.push(r.key, &r.data)?;
            }
            runs = rest;
            runs.push(out.finish()?);
        }
        Merge::new(runs, Some(self.dir))
    }
}

struct RunWriter(zstd::Encoder<'static, BufWriter<File>>);

impl RunWriter {
    fn new(dir: &Path) -> Result<Self> {
        let file = BufWriter::with_capacity(1 << 18, tempfile::tempfile_in(dir)?);
        let mut out = zstd::Encoder::new(file, 1)?;
        out.set_parameter(zstd::zstd_safe::CParameter::WindowLog(WINDOW_LOG))?;
        Ok(Self(out))
    }

    fn push(&mut self, key: Key, data: &[u8]) -> Result<()> {
        let mut head = [0; 20];
        head[..8].copy_from_slice(&key[0].to_le_bytes());
        head[8..16].copy_from_slice(&key[1].to_le_bytes());
        head[16..].copy_from_slice(&(data.len() as u32).to_le_bytes());
        self.0.write_all(&head)?;
        self.0.write_all(data)?;
        Ok(())
    }

    fn finish(self) -> Result<File> {
        let out = self.0.finish().context("writing a temporary run")?;
        let mut file = out.into_inner().map_err(|e| e.into_error())?;
        std::io::Seek::rewind(&mut file)?;
        Ok(file)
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

type RunReader = BufReader<zstd::Decoder<'static, BufReader<File>>>;

pub struct Merge {
    runs: Vec<RunReader>,
    heap: BinaryHeap<Reverse<(Record, usize)>>,
    _dir: Option<tempfile::TempDir>,
}

impl Merge {
    fn new(files: Vec<File>, dir: Option<tempfile::TempDir>) -> Result<Self> {
        let mut runs = Vec::with_capacity(files.len());
        let mut heap = BinaryHeap::with_capacity(files.len());
        for file in files {
            let zip = zstd::Decoder::with_buffer(BufReader::with_capacity(1 << 17, file))?;
            let mut r = BufReader::with_capacity(1 << 14, zip);
            if let Some(rec) = read(&mut r)? {
                heap.push(Reverse((rec, runs.len())));
            }
            runs.push(r);
        }
        Ok(Self {
            runs,
            heap,
            _dir: dir,
        })
    }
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
    fn more_runs_than_can_be_open_at_once() {
        let dir = tempfile::tempdir().unwrap();
        let s = Sorter::new(dir.path(), 0).unwrap();
        let n = 3 * FAN_IN as u64 + 7;
        for i in 0..n {
            s.with(|w| w.push([i * 31 % n, 1], &[i as u8; 40])).unwrap();
        }
        assert_eq!(s.runs.lock().unwrap().len() as u64, n);
        let m = s.finish().unwrap();
        assert!(m.runs.len() <= FAN_IN);
        let got: Vec<u64> = m.map(|r| r.unwrap().key[0]).collect();
        assert_eq!(got, (0..n).collect::<Vec<_>>());
    }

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
