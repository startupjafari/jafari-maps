//! Node coordinates by id, packed into a mapped temporary file.
//!
//! Nodes come sorted by id and are stored in groups of [`GROUP`] as deltas,
//! about 8 bytes each. Memory holds 16 bytes per group; the rest belongs to
//! the page cache, so the system can drop it under pressure.

use anyhow::{Result, bail};
use geocore::Coord;
use geocore::varint::{self, Cursor};
use std::io::{BufWriter, Write};
use std::path::Path;

const GROUP: usize = 64;

pub struct Builder {
    out: BufWriter<std::fs::File>,
    buf: Vec<u8>,
    index: Vec<(i64, u64)>,
    written: u64,
    in_group: usize,
    last: (i64, Coord),
}

impl Builder {
    pub fn new(dir: &Path) -> Result<Self> {
        Ok(Self {
            out: BufWriter::with_capacity(1 << 20, tempfile::tempfile_in(dir)?),
            buf: Vec::new(),
            index: Vec::new(),
            written: 0,
            in_group: 0,
            last: (i64::MIN, Coord::default()),
        })
    }

    pub fn push(&mut self, id: i64, c: Coord) -> Result<()> {
        if id <= self.last.0 {
            bail!("the source file is not sorted by id (node {id})");
        }
        if self.in_group == 0 {
            self.index.push((id, self.written));
            self.last = (id, Coord::default());
        }
        self.buf.clear();
        varint::put(&mut self.buf, (id - self.last.0) as u64);
        varint::put_signed(&mut self.buf, i64::from(c.lon) - i64::from(self.last.1.lon));
        varint::put_signed(&mut self.buf, i64::from(c.lat) - i64::from(self.last.1.lat));
        self.out.write_all(&self.buf)?;
        self.written += self.buf.len() as u64;
        self.last = (id, c);
        self.in_group = (self.in_group + 1) % GROUP;
        Ok(())
    }

    pub fn finish(self) -> Result<Nodes> {
        let file = self.out.into_inner().map_err(|e| e.into_error())?;
        // SAFETY: the file is anonymous and private to this process, and
        // nothing writes to it after this point.
        let data = unsafe { memmap2::Mmap::map(&file)? };
        Ok(Nodes {
            data,
            index: self.index,
        })
    }
}

pub struct Nodes {
    data: memmap2::Mmap,
    index: Vec<(i64, u64)>,
}

impl Nodes {
    pub fn lookup(&self) -> Lookup<'_> {
        Lookup {
            nodes: self,
            group: usize::MAX,
            items: Vec::with_capacity(GROUP),
        }
    }
}

/// Remembers the last group: neighbouring nodes of a way often share one.
pub struct Lookup<'a> {
    nodes: &'a Nodes,
    group: usize,
    items: Vec<(i64, Coord)>,
}

impl Lookup<'_> {
    pub fn get(&mut self, id: i64) -> Option<Coord> {
        let inside = |s: &Self| {
            s.items.first().is_some_and(|f| f.0 <= id) && s.items.last().is_some_and(|l| id <= l.0)
        };
        if !inside(self) {
            let g = self
                .nodes
                .index
                .partition_point(|e| e.0 <= id)
                .checked_sub(1)?;
            if g != self.group {
                self.load(g)?;
            }
        }
        let i = self.items.binary_search_by_key(&id, |e| e.0).ok()?;
        Some(self.items[i].1)
    }

    fn load(&mut self, g: usize) -> Option<()> {
        let (mut id, at) = self.nodes.index[g];
        let end = self
            .nodes
            .index
            .get(g + 1)
            .map_or(self.nodes.data.len(), |e| e.1 as usize);
        let mut c = Cursor::new(&self.nodes.data[at as usize..end]);
        let mut last = Coord::default();
        self.items.clear();
        while !c.is_empty() {
            id += c.varint().ok()? as i64;
            last = Coord::new(
                (i64::from(last.lon) + c.signed().ok()?) as i32,
                (i64::from(last.lat) + c.signed().ok()?) as i32,
            );
            self.items.push((id, last));
        }
        self.group = g;
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_every_node_and_nothing_else() {
        let mut b = Builder::new(&std::env::temp_dir()).unwrap();
        let at = |i: i64| {
            Coord::new(
                (i * 12_345 % 1_800_000_000) as i32,
                -(i * 77 % 900_000) as i32,
            )
        };
        (0..1000).for_each(|i| b.push(i * i * 3, at(i)).unwrap());
        assert!(b.push(5, at(0)).is_err());
        let n = b.finish().unwrap();
        let mut l = n.lookup();
        for i in (0..1000).rev().chain(0..1000) {
            assert_eq!(l.get(i * i * 3), Some(at(i)));
            assert_eq!(l.get(i * i * 3 + 1), None);
        }
        assert_eq!(l.get(-1), None);
        assert_eq!(l.get(i64::MAX), None);
        let empty = Builder::new(&std::env::temp_dir()).unwrap().finish();
        // Mapping an empty file is allowed on Linux.
        assert_eq!(empty.unwrap().lookup().get(1), None);
    }
}
