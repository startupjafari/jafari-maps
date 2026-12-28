use super::{Entry, HEAD, HEADER, Header, put_directory, tile_id};
use crate::{Compression, Error, MAX_TILE, Pages, Result, TileType, beside, publish};
use std::collections::HashMap;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

/// What the archive says of itself.
#[derive(Clone, Debug)]
pub struct Options {
    pub tile_type: TileType,
    /// How the tiles given to [`Writer::add`] are packed already; pictures are
    /// not.
    pub compression: Compression,
    /// West, south, east, north in degrees, of the frame of the tiles.
    pub bounds: [f64; 4],
    /// A JSON object: `name`, `attribution`, `description`…
    pub metadata: serde_json::Value,
}

impl Options {
    /// Pictures of the whole world.
    pub fn pictures(tile_type: TileType, metadata: serde_json::Value) -> Self {
        const EDGE: f64 = 85.051_128_7;
        Self {
            tile_type,
            compression: Compression::None,
            bounds: [-180.0, -EDGE, 180.0, EDGE],
            metadata,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Summary {
    /// Places, and different tiles among them.
    pub tiles: u64,
    pub contents: u64,
    /// Size of the file.
    pub bytes: u64,
}

/// Writes an archive. Tiles may come in any order; in the file they lie in the
/// order of numbers. The target appears whole in [`Writer::finish`].
pub struct Writer {
    target: PathBuf,
    options: Options,
    /// Tiles as they came.
    spool: BufWriter<tempfile::NamedTempFile>,
    pos: u64,
    entries: Vec<Entry>,
    /// Where equal tiles are, by 128 bits of BLAKE3.
    seen: HashMap<[u8; 16], u64>,
}

impl Writer {
    pub fn create(target: &Path, options: Options) -> Result<Self> {
        if !options.metadata.is_object() {
            return Err(Error::Wrong("the metadata must be an object"));
        }
        let [w, s, e, n] = options.bounds;
        if !(-180.0 <= w && w <= e && e <= 180.0 && -90.0 <= s && s <= n && n <= 90.0) {
            return Err(Error::Wrong("bounds of the archive"));
        }
        if options.compression == Compression::Brotli {
            return Err(Error::Unsupported("brotli"));
        }
        Ok(Self {
            target: target.to_owned(),
            options,
            spool: BufWriter::with_capacity(1 << 20, beside(target)?),
            pos: 0,
            entries: Vec::new(),
            seen: HashMap::new(),
        })
    }

    /// Rows go from the north, as on the map. An empty tile is not written.
    pub fn add(&mut self, z: u8, x: u32, y: u32, tile: &[u8]) -> Result<()> {
        let id = tile_id(z, x, y).ok_or(Error::Wrong("a tile outside of the grid"))?;
        if tile.is_empty() {
            return Ok(());
        }
        if tile.len() > MAX_TILE {
            return Err(Error::Wrong("a tile is too large"));
        }
        let mut sum = [0; 16];
        sum.copy_from_slice(&blake3::hash(tile).as_bytes()[..16]);
        let offset = match self.seen.get(&sum) {
            Some(o) => *o,
            None => {
                self.spool.write_all(tile)?;
                self.seen.insert(sum, self.pos);
                let at = self.pos;
                self.pos += tile.len() as u64;
                at
            }
        };
        self.entries.push(Entry {
            id,
            offset,
            len: tile.len() as u32,
            run: 1,
        });
        Ok(())
    }

    pub fn finish(mut self) -> Result<Summary> {
        self.spool.flush()?;
        self.entries.sort_unstable_by_key(|e| e.id);
        if self.entries.windows(2).any(|w| w[0].id == w[1].id) {
            return Err(Error::Wrong("the same tile twice"));
        }
        let (Some(first), Some(last)) = (self.entries.first(), self.entries.last()) else {
            return Err(Error::Wrong("an archive without tiles"));
        };
        let zoom = |id| super::tile_of(id).map_or(0, |t| t.0);
        let (min_zoom, max_zoom) = (zoom(first.id), zoom(last.id));
        let tiles = self.entries.len() as u64;

        // New places: in the order of numbers, each content once.
        let mut order = Vec::with_capacity(self.seen.len());
        let mut moved = HashMap::with_capacity(self.seen.len());
        let mut pos = 0;
        let mut packed: Vec<Entry> = Vec::new();
        for e in &self.entries {
            let offset = *moved.entry(e.offset).or_insert_with(|| {
                order.push((e.offset, e.len));
                let at = pos;
                pos += u64::from(e.len);
                at
            });
            match packed.last_mut() {
                Some(p) if p.offset == offset && p.id + u64::from(p.run) == e.id => p.run += 1,
                _ => packed.push(Entry { offset, ..*e }),
            }
        }

        let internal = Compression::Gzip;
        let (root, leaves) = directories(&packed, internal)?;
        let metadata = internal.pack(self.options.metadata.to_string().as_bytes())?;
        let [w, s, e, n] = self.options.bounds;
        let mut at = HEADER as u64;
        let mut part = |len: u64| {
            at += len;
            (at - len, len)
        };
        let header = Header {
            root: part(root.len() as u64),
            metadata: part(metadata.len() as u64),
            leaves: part(leaves.len() as u64),
            data: part(pos),
            tiles,
            entries: packed.len() as u64,
            contents: order.len() as u64,
            clustered: true,
            internal,
            compression: self.options.compression,
            tile_type: self.options.tile_type,
            min_zoom,
            max_zoom,
            bounds: self.options.bounds,
            center: ((w + e) / 2.0, (s + n) / 2.0, min_zoom),
        };

        let mut out = BufWriter::with_capacity(1 << 20, beside(&self.target)?);
        for part in [&header.write(), &root, &metadata, &leaves] {
            out.write_all(part)?;
        }
        let spool = Pages::open(self.spool.get_ref().path())?;
        // Neighbours are read together.
        let mut order = order.into_iter().peekable();
        while let Some((start, len)) = order.next() {
            let mut len = len as usize;
            while let Some((_, more)) =
                order.next_if(|n| n.0 == start + len as u64 && len < 1 << 20)
            {
                len += more as usize;
            }
            out.write_all(&spool.read(start, len)?)?;
        }
        let file = out.into_inner().map_err(|e| e.into_error())?;
        publish(file, &self.target)?;
        Ok(Summary {
            tiles,
            contents: header.contents,
            bytes: header.data.0 + header.data.1,
        })
    }
}

/// The root directory, packed, and the leaves if it does not hold everything.
fn directories(entries: &[Entry], packing: Compression) -> Result<(Vec<u8>, Vec<u8>)> {
    let whole = if entries.len() <= HEAD {
        packing.pack(&put_directory(entries))?
    } else {
        vec![0; HEAD]
    };
    if whole.len() <= HEAD - HEADER {
        return Ok((whole, Vec::new()));
    }
    let mut size = 4096;
    loop {
        let (mut root, mut leaves) = (Vec::new(), Vec::new());
        for part in entries.chunks(size) {
            let leaf = packing.pack(&put_directory(part))?;
            root.push(Entry {
                id: part[0].id,
                offset: leaves.len() as u64,
                len: leaf.len() as u32,
                run: 0,
            });
            leaves.extend(leaf);
        }
        let root = packing.pack(&put_directory(&root))?;
        if root.len() <= HEAD - HEADER {
            return Ok((root, leaves));
        }
        size *= 2;
    }
}
