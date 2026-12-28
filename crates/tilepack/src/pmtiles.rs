//! PMTiles, version 3: <https://github.com/protomaps/PMTiles/blob/main/spec/v3/spec.md>.
//!
//! One file: header, root directory, metadata, leaf directories, tiles. Tiles
//! are numbered zoom by zoom along the Hilbert curve; equal ones are stored
//! once, and a run of equal neighbours is one entry.

mod reader;
mod writer;

pub use reader::Reader;
pub use writer::{Options, Summary, Writer};

use crate::{Compression, Error, Result, TileType};
use geocore::{hilbert, varint};

const MAGIC: &[u8; 8] = b"PMTiles\x03";
const HEADER: usize = 127;
/// Header and root directory together must fit here.
const HEAD: usize = 16 << 10;
/// The numbers of deeper zooms do not fit 64 bits.
pub const MAX_ZOOM: u8 = 31;

/// Number of a tile, `None` outside of the grid; rows go from the north.
pub fn tile_id(z: u8, x: u32, y: u32) -> Option<u64> {
    if z > MAX_ZOOM || u64::from(x.max(y)) >= 1 << z {
        return None;
    }
    Some(first_id(z) + hilbert::encode(z.into(), x, y))
}

/// Inverse of [`tile_id`].
pub fn tile_of(id: u64) -> Option<(u8, u32, u32)> {
    let z = (0..=MAX_ZOOM).rev().find(|z| first_id(*z) <= id)?;
    let d = id - first_id(z);
    if u128::from(d) >= 1u128 << (2 * z) {
        return None;
    }
    let (x, y) = hilbert::decode(z.into(), d);
    Some((z, x, y))
}

/// How many tiles are above zoom `z`.
fn first_id(z: u8) -> u64 {
    (((1u128 << (2 * z)) - 1) / 3) as u64
}

#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    root: (u64, u64),
    metadata: (u64, u64),
    leaves: (u64, u64),
    data: (u64, u64),
    /// Tiles with data; entries of directories; different tiles. 0: unknown.
    pub tiles: u64,
    pub entries: u64,
    pub contents: u64,
    pub clustered: bool,
    pub internal: Compression,
    pub compression: Compression,
    pub tile_type: TileType,
    pub min_zoom: u8,
    pub max_zoom: u8,
    /// West, south, east, north in degrees, of the frame of the tiles.
    pub bounds: [f64; 4],
    /// Longitude, latitude, zoom.
    pub center: (f64, f64, u8),
}

fn compression(b: u8) -> Result<Compression> {
    Ok(match b {
        1 => Compression::None,
        2 => Compression::Gzip,
        3 => Compression::Brotli,
        4 => Compression::Zstd,
        _ => return Err(Error::Unsupported("unknown compression")),
    })
}

impl Header {
    fn parse(h: &[u8]) -> Result<Self> {
        if h.len() < HEADER || h[..7] != MAGIC[..7] {
            return Err(Error::Damaged("not a PMTiles file"));
        }
        if h[7] != MAGIC[7] {
            return Err(Error::Unsupported("another version of PMTiles"));
        }
        let mut c = varint::Cursor::new(&h[8..HEADER]);
        let mut pair = || -> Result<(u64, u64)> { Ok((c.u64()?, c.u64()?)) };
        let (root, metadata, leaves, data) = (pair()?, pair()?, pair()?, pair()?);
        let (tiles, entries, contents) = (c.u64()?, c.u64()?, c.u64()?);
        let clustered = c.u8()? == 1;
        let (internal, packed) = (compression(c.u8()?)?, c.u8()?);
        let tile_type = match c.u8()? {
            1 => TileType::Mvt,
            2 => TileType::Png,
            3 => TileType::Jpeg,
            4 => TileType::Webp,
            5 => TileType::Avif,
            _ => TileType::Unknown,
        };
        let (min_zoom, max_zoom) = (c.u8()?, c.u8()?);
        let mut degrees = || -> Result<f64> { Ok(f64::from(c.u32()? as i32) / 1e7) };
        let bounds = [degrees()?, degrees()?, degrees()?, degrees()?];
        let zoom = h[118];
        c = varint::Cursor::new(&h[119..HEADER]);
        let mut degrees = || -> Result<f64> { Ok(f64::from(c.u32()? as i32) / 1e7) };
        if min_zoom > max_zoom || max_zoom > MAX_ZOOM {
            return Err(Error::Damaged("zooms"));
        }
        Ok(Self {
            root,
            metadata,
            leaves,
            data,
            tiles,
            entries,
            contents,
            clustered,
            internal,
            // Pictures of some programs do not say it.
            compression: match packed {
                0 => Compression::None,
                b => compression(b)?,
            },
            tile_type,
            min_zoom,
            max_zoom,
            bounds,
            center: (degrees()?, degrees()?, zoom),
        })
    }

    fn write(&self) -> Vec<u8> {
        let mut h = MAGIC.to_vec();
        for (a, b) in [self.root, self.metadata, self.leaves, self.data] {
            h.extend(a.to_le_bytes());
            h.extend(b.to_le_bytes());
        }
        for n in [self.tiles, self.entries, self.contents] {
            h.extend(n.to_le_bytes());
        }
        let packed = |c| match c {
            Compression::None => 1,
            Compression::Gzip => 2,
            Compression::Brotli => 3,
            Compression::Zstd => 4,
        };
        h.push(self.clustered.into());
        h.extend([packed(self.internal), packed(self.compression)]);
        h.push(match self.tile_type {
            TileType::Unknown => 0,
            TileType::Mvt => 1,
            TileType::Png => 2,
            TileType::Jpeg => 3,
            TileType::Webp => 4,
            TileType::Avif => 5,
        });
        h.extend([self.min_zoom, self.max_zoom]);
        let degrees = |d: f64| ((d * 1e7).round() as i32).to_le_bytes();
        h.extend(self.bounds.iter().flat_map(|d| degrees(*d)));
        h.push(self.center.2);
        h.extend(degrees(self.center.0));
        h.extend(degrees(self.center.1));
        debug_assert_eq!(h.len(), HEADER);
        h
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Entry {
    id: u64,
    /// In the tiles, or in the leaves if `run` is 0.
    offset: u64,
    len: u32,
    run: u32,
}

fn put_directory(entries: &[Entry]) -> Vec<u8> {
    let mut out = Vec::new();
    varint::put(&mut out, entries.len() as u64);
    let mut last = 0;
    for e in entries {
        varint::put(&mut out, e.id - last);
        last = e.id;
    }
    entries
        .iter()
        .for_each(|e| varint::put(&mut out, e.run.into()));
    entries
        .iter()
        .for_each(|e| varint::put(&mut out, e.len.into()));
    let mut next = None;
    for e in entries {
        let follows = next == Some(e.offset);
        varint::put(&mut out, if follows { 0 } else { e.offset + 1 });
        next = Some(e.offset + u64::from(e.len));
    }
    out
}

fn get_directory(raw: &[u8]) -> Result<Vec<Entry>> {
    let mut c = varint::Cursor::new(raw);
    let n = c.count()?;
    // Four numbers each.
    if n == 0 || n > c.remaining() / 4 {
        return Err(Error::Damaged("size of a directory"));
    }
    let none = Entry {
        id: 0,
        offset: 0,
        len: 0,
        run: 0,
    };
    let mut out = vec![none; n];
    let mut id = 0u64;
    for (i, e) in out.iter_mut().enumerate() {
        let step = c.varint()?;
        id = match id.checked_add(step) {
            Some(id) if i == 0 || step > 0 => id,
            _ => return Err(Error::Damaged("order of a directory")),
        };
        e.id = id;
    }
    let short = |v: u64| u32::try_from(v).map_err(|_| Error::Damaged("a number in a directory"));
    for e in &mut out {
        e.run = short(c.varint()?)?;
    }
    for e in &mut out {
        e.len = short(c.varint()?)?;
        if e.len == 0 {
            return Err(Error::Damaged("an empty tile"));
        }
    }
    let mut next = None;
    for e in &mut out {
        e.offset = match (c.varint()?, next) {
            (0, Some(next)) => next,
            (0, None) => return Err(Error::Damaged("the first offset")),
            (v, _) => v - 1,
        };
        next = Some(
            e.offset
                .checked_add(e.len.into())
                .ok_or(Error::Damaged("an offset"))?,
        );
    }
    if !c.is_empty() {
        return Err(Error::Damaged("extra bytes in a directory"));
    }
    if out
        .windows(2)
        .any(|w| w[0].id.saturating_add(w[0].run.into()) > w[1].id)
    {
        return Err(Error::Damaged("runs of a directory"));
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
