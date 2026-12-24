//! The regions of every node of a planet, by id.
//!
//! Ids next to each other were mostly given to objects next to each other, so
//! it is enough to write down where the set of regions changes. An id that is
//! not in the source has the set of the one before it.

use anyhow::{Context, Result, ensure};
use geocore::varint::{self, Cursor};
use std::fs::File;
use std::path::Path;

const GROUP: usize = 64;

/// Encodes changes; the bytes go to two files, runs and their index.
#[derive(Default)]
pub struct Writer {
    pub runs: Vec<u8>,
    pub index: Vec<u8>,
    in_group: usize,
    last: (i64, Option<u32>),
}

impl Writer {
    /// `written` bytes of runs are in the file already. Every writer begins
    /// a group of its own, so work can go on after any of them.
    pub fn push(&mut self, written: u64, id: i64, set: u32) -> Result<()> {
        ensure!(
            self.last.1.is_none() || id > self.last.0,
            "the source file is not sorted by id ({id})"
        );
        if self.last.1 == Some(set) {
            return Ok(());
        }
        if self.in_group == 0 {
            self.index.extend_from_slice(&id.to_le_bytes());
            let at = written + self.runs.len() as u64;
            self.index.extend_from_slice(&at.to_le_bytes());
            self.last.0 = id;
        }
        varint::put(&mut self.runs, (id - self.last.0) as u64);
        varint::put(&mut self.runs, u64::from(set));
        self.last = (id, Some(set));
        self.in_group = (self.in_group + 1) % GROUP;
        Ok(())
    }
}

pub struct Runs {
    data: memmap2::Mmap,
    index: Vec<(i64, u64)>,
}

impl Runs {
    pub fn open(runs: &Path, index: &Path) -> Result<Self> {
        let file = File::open(runs).with_context(|| runs.display().to_string())?;
        // SAFETY: the file is in the directory of this run, which is locked,
        // and it is complete.
        let data = unsafe { memmap2::Mmap::map(&file)? };
        let index: Vec<(i64, u64)> = std::fs::read(index)?
            .as_chunks::<16>()
            .0
            .iter()
            .map(|b| {
                let word = |i: usize| b[i..i + 8].try_into().expect("8 bytes");
                (i64::from_le_bytes(word(0)), u64::from_le_bytes(word(8)))
            })
            .collect();
        ensure!(index.is_sorted(), "the source file is not sorted by id");
        Ok(Self { data, index })
    }

    pub fn lookup(&self) -> Lookup<'_> {
        Lookup {
            runs: self,
            group: usize::MAX,
            items: Vec::with_capacity(GROUP),
            end: i64::MIN,
        }
    }
}

/// Remembers the last group.
pub struct Lookup<'a> {
    runs: &'a Runs,
    group: usize,
    items: Vec<(i64, u32)>,
    /// First id of the next group.
    end: i64,
}

impl Lookup<'_> {
    pub fn get(&mut self, id: i64) -> u32 {
        if !(id < self.end && self.items.first().is_some_and(|f| f.0 <= id)) {
            let index = &self.runs.index;
            let Some(g) = index.partition_point(|e| e.0 <= id).checked_sub(1) else {
                return 0;
            };
            if g != self.group {
                self.load(g);
            }
        }
        match self.items.partition_point(|e| e.0 <= id) {
            0 => 0,
            n => self.items[n - 1].1,
        }
    }

    fn load(&mut self, g: usize) {
        let (mut id, at) = self.runs.index[g];
        let next = self.runs.index.get(g + 1);
        self.end = next.map_or(i64::MAX, |e| e.0);
        let end = next.map_or(self.runs.data.len(), |e| e.1 as usize);
        let mut c = Cursor::new(&self.runs.data[at as usize..end]);
        self.items.clear();
        while let (Ok(d), Ok(set)) = (c.varint(), c.varint()) {
            id += d as i64;
            self.items.push((id, set as u32));
        }
        self.group = g;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_id_has_the_set_it_was_given() {
        let dir = tempfile::tempdir().unwrap();
        let set = |i: i64| (i / 7 % 5 * (i / 300 % 2)) as u32;
        let (mut runs, mut index) = (Vec::new(), Vec::new());
        // Two pieces of work, as after a break.
        for part in [0..2000i64, 2000..5000] {
            let mut w = Writer::default();
            for i in part {
                w.push(runs.len() as u64, i * 3, set(i)).unwrap();
            }
            runs.extend(w.runs);
            index.extend(w.index);
        }
        assert!(runs.len() < 3000);
        let path = |n: &str| dir.path().join(n);
        std::fs::write(path("r"), &runs).unwrap();
        std::fs::write(path("i"), &index).unwrap();
        let r = Runs::open(&path("r"), &path("i")).unwrap();
        let mut l = r.lookup();
        for i in (0..5000).rev().chain(0..5000) {
            assert_eq!(l.get(i * 3), set(i), "{i}");
            assert_eq!(l.get(i * 3 + 1), set(i), "{i}");
        }
        assert_eq!(l.get(-1), 0);
        let mut w = Writer::default();
        w.push(0, 5, 1).unwrap();
        assert!(w.push(0, 5, 2).is_err());
    }
}
