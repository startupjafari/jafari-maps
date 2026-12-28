use super::{Entry, HEAD, HEADER, Header, get_directory, tile_id};
use crate::{Error, MAX_TILE, Pages, Result};
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// An unpacked directory or the metadata, bytes at most.
const MAX_PART: usize = 4 << 20;
/// Entries of leaves that are kept unpacked, together.
const KEPT: usize = 1 << 20;
/// Leaves of leaves are allowed, but not without end.
const DEPTH: usize = 4;

/// An open archive; may be used by many threads at once.
pub struct Reader {
    file: Pages,
    header: Header,
    root: Vec<Entry>,
    leaves: Mutex<Leaves>,
}

#[derive(Default)]
struct Leaves {
    by_offset: HashMap<u64, Arc<Vec<Entry>>>,
    entries: usize,
}

impl Reader {
    /// Reads the header and the root directory.
    pub fn open(path: &Path) -> Result<Self> {
        let file = Pages::open(path)?;
        let len = file.len;
        if len < HEADER as u64 {
            return Err(Error::Damaged("not a PMTiles file"));
        }
        let header = Header::parse(&file.read(0, HEADER)?)?;
        for (offset, size) in [header.root, header.metadata, header.leaves, header.data] {
            if offset.checked_add(size).is_none_or(|end| end > len) {
                return Err(Error::Damaged("the file is truncated"));
            }
        }
        if header.root.0 + header.root.1 > HEAD as u64 {
            return Err(Error::Damaged("size of the root directory"));
        }
        let raw = file.read(header.root.0, header.root.1 as usize)?;
        let root = get_directory(&header.internal.unpack(&raw, MAX_PART)?)?;
        Ok(Self {
            file,
            header,
            root,
            leaves: Mutex::default(),
        })
    }

    pub fn header(&self) -> &Header {
        &self.header
    }

    /// The JSON object of the archive: `name`, `attribution` and others.
    pub fn metadata(&self) -> Result<serde_json::Value> {
        let (offset, len) = self.header.metadata;
        if len == 0 {
            return Ok(serde_json::json!({}));
        }
        if len > MAX_PART as u64 {
            return Err(Error::Damaged("size of the metadata"));
        }
        let raw = self.file.read(offset, len as usize)?;
        let text = self.header.internal.unpack(&raw, MAX_PART)?;
        serde_json::from_slice(&text).map_err(|_| Error::Damaged("metadata"))
    }

    /// A tile as it is stored, see [`Header::compression`]. `None`: there is no
    /// such tile, or it is outside of the grid.
    pub fn get(&self, z: u8, x: u32, y: u32) -> Result<Option<Vec<u8>>> {
        let Some(id) = tile_id(z, x, y) else {
            return Ok(None);
        };
        let Some(mut e) = find(&self.root, id) else {
            return Ok(None);
        };
        for _ in 0..DEPTH {
            if e.run > 0 {
                return self.tile(&e).map(Some);
            }
            match find(&self.leaf(&e)?, id) {
                Some(next) => e = next,
                None => return Ok(None),
            }
        }
        Err(Error::Damaged("directories without end"))
    }

    fn tile(&self, e: &Entry) -> Result<Vec<u8>> {
        let (start, len) = self.header.data;
        if e.offset
            .checked_add(e.len.into())
            .is_none_or(|end| end > len)
        {
            return Err(Error::Damaged("a tile is outside of the file"));
        }
        if e.len as usize > MAX_TILE {
            return Err(Error::Unsupported("a tile this large"));
        }
        self.file.read(start + e.offset, e.len as usize)
    }

    fn leaf(&self, e: &Entry) -> Result<Arc<Vec<Entry>>> {
        let kept = |l: &Leaves| l.by_offset.get(&e.offset).cloned();
        let lock = || self.leaves.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = kept(&lock()) {
            return Ok(l);
        }
        let (start, len) = self.header.leaves;
        if e.offset
            .checked_add(e.len.into())
            .is_none_or(|end| end > len)
            || e.len as usize > MAX_PART
        {
            return Err(Error::Damaged("a directory is outside of the file"));
        }
        let raw = self.file.read(start + e.offset, e.len as usize)?;
        let leaf = get_directory(&self.header.internal.unpack(&raw, MAX_PART)?)?;
        let leaf = Arc::new(leaf);
        let mut all = lock();
        // All at once: leaves are small, and reading them again is cheap.
        if all.entries + leaf.len() > KEPT {
            *all = Leaves::default();
        }
        if leaf.len() <= KEPT && all.by_offset.insert(e.offset, leaf.clone()).is_none() {
            all.entries += leaf.len();
        }
        Ok(leaf)
    }

    /// Visits every tile in the order of numbers; a tile that is stored once
    /// for several places comes once for each.
    pub fn for_each(&self, mut f: impl FnMut((u8, u32, u32), &[u8]) -> Result<()>) -> Result<()> {
        self.entries(&mut |e| {
            let tile = self.tile(e)?;
            for id in e.id..e.id + u64::from(e.run) {
                let place = super::tile_of(id).ok_or(Error::Damaged("number of a tile"))?;
                f(place, &tile)?;
            }
            Ok(())
        })
    }

    /// Reads all directories and checks them against the header and the size of
    /// the file. The tiles are not looked into: archives have no sums.
    pub fn check(&self) -> Result<()> {
        let (mut tiles, mut entries) = (0u64, 0u64);
        let (_, len) = self.header.data;
        self.entries(&mut |e| {
            if e.offset.saturating_add(e.len.into()) > len {
                return Err(Error::Damaged("a tile is outside of the file"));
            }
            tiles += u64::from(e.run);
            entries += 1;
            Ok(())
        })?;
        for (said, found) in [(self.header.tiles, tiles), (self.header.entries, entries)] {
            if said != 0 && said != found {
                return Err(Error::Damaged("number of tiles"));
            }
        }
        self.metadata().map(drop)
    }

    fn entries(&self, f: &mut dyn FnMut(&Entry) -> Result<()>) -> Result<()> {
        let mut next = 0;
        self.walk(&self.root, DEPTH, &mut next, f)
    }

    fn walk(
        &self,
        entries: &[Entry],
        depth: usize,
        // Numbers only grow through all leaves, so a file cannot send the walk
        // through the same leaf again and again.
        next: &mut u64,
        f: &mut dyn FnMut(&Entry) -> Result<()>,
    ) -> Result<()> {
        for e in entries {
            if e.id < *next {
                return Err(Error::Damaged("order of directories"));
            }
            if e.run > 0 {
                *next =
                    e.id.checked_add(e.run.into())
                        .ok_or(Error::Damaged("number of a tile"))?;
                // Before the visit: a run may claim billions of places.
                let zoom = |id| super::tile_of(id).map(|t| t.0);
                let inside = |z: Option<u8>| {
                    z.is_some_and(|z| (self.header.min_zoom..=self.header.max_zoom).contains(&z))
                };
                if !inside(zoom(e.id)) || !inside(zoom(*next - 1)) {
                    return Err(Error::Damaged("a tile outside of the zooms"));
                }
                f(e)?;
            } else if depth == 0 {
                return Err(Error::Damaged("directories without end"));
            } else {
                let before = *next;
                self.walk(&self.leaf(e)?, depth - 1, next, f)?;
                if *next == before {
                    return Err(Error::Damaged("a directory without tiles"));
                }
            }
        }
        Ok(())
    }
}

/// The tile, or the leaf where it would be.
fn find(entries: &[Entry], id: u64) -> Option<Entry> {
    let e = entries[..entries.partition_point(|e| e.id <= id)].last()?;
    (e.run == 0 || id - e.id < e.run.into()).then_some(*e)
}
