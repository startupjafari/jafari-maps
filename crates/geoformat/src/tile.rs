//! Vector tiles: what the server sends and the map engine draws.

use crate::{Result, codec, compact};
use geocore::varint::{self, Corrupt, Cursor};
use geocore::{Class, FeatureId, Layer};

/// Tile side in tile units. y grows to the south.
pub const EXTENT: i32 = 4096;
/// Geometry continues this far beyond the edges, so that line joins and
/// strokes are correct at the seams.
pub const BUFFER: i32 = 128;
/// Blob set prefix in a [`crate::FileKind::Tiles`] file; keys are `TileId::key`.
pub const BLOBS: [u8; 3] = *b"TIL";
/// First byte of blobs since version 2, before the version itself. A blob of
/// version 1 starts with its raw size, which is never zero.
const COMPACT: u8 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TileGeom {
    /// Each part holds points.
    Point = 0,
    /// Each part is a polyline.
    Line = 1,
    /// Each part is an open ring. An outer ring has positive [`signed_area`],
    /// and the holes that belong to it follow it with negative area.
    Polygon = 2,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Str(String),
    Int(i64),
}

impl Value {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) => Some(s),
            Self::Int(_) => None,
        }
    }

    pub fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(v) => Some(*v),
            Self::Str(_) => None,
        }
    }
}

/// Attribute keys used in tiles, besides `name` and `name:<lang>`.
pub mod keys {
    /// Building height and base height, decimetres (Int).
    pub const HEIGHT: &str = "h";
    pub const MIN_HEIGHT: &str = "mh";
    /// Vertical order of roads: bridges > 0, tunnels < 0 (Int).
    pub const LEVEL: &str = "lvl";
    pub const TUNNEL: &str = "tun";
    pub const BRIDGE: &str = "brg";
    /// 1 = forward only, -1 = backward only (Int).
    pub const ONEWAY: &str = "ow";
    /// Road number, for example `A-1` (Str).
    pub const REF: &str = "ref";
    /// Label priority, larger is more important (Int); population for places.
    pub const RANK: &str = "rank";
    /// 1 for a national capital, 2 for a regional centre (Int).
    pub const CAPITAL: &str = "cap";
    /// House number on buildings (Str).
    pub const HOUSE: &str = "hn";
    /// Elevation in metres (Int).
    pub const ELEVATION: &str = "ele";
    /// ISO 3166-1 alpha-2 of the countries on both sides of a border, only in
    /// the overview of the world (Str).
    pub const LEFT: &str = "l";
    pub const RIGHT: &str = "r";
    /// Size of a landform of another body, metres (Int).
    pub const DIAMETER: &str = "diameter_m";
    /// A landform that only borrows the name of a larger neighbour, such as the
    /// satellite crater "Newton G" (Int 1).
    pub const MINOR: &str = "minor";
    /// On a border: the source calls this stretch disputed or not final (Int 1).
    pub const DISPUTED: &str = "dsp";
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileFeature {
    pub id: FeatureId,
    pub class: Class,
    pub geom: TileGeom,
    pub parts: Vec<Vec<[i32; 2]>>,
    pub attrs: Vec<(String, Value)>,
}

impl TileFeature {
    pub fn attr(&self, key: &str) -> Option<&Value> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        self.attr(key).and_then(Value::as_int)
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        self.attr(key).and_then(Value::as_str)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TileLayer {
    pub layer: Layer,
    /// In drawing order: later features are above earlier ones.
    pub features: Vec<TileFeature>,
}

/// Layers appear at most once each.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    pub layers: Vec<TileLayer>,
}

/// Twice the shoelace area in tile units (y down).
pub fn signed_area(ring: &[[i32; 2]]) -> i64 {
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            i64::from(a[0]) * i64::from(b[1]) - i64::from(b[0]) * i64::from(a[1])
        })
        .sum()
}

impl Tile {
    pub fn is_empty(&self) -> bool {
        self.layers.iter().all(|l| l.features.is_empty())
    }

    /// Nothing but the ocean, over the whole tile and its buffer.
    pub fn open_sea() -> Self {
        let (lo, hi) = (-BUFFER, EXTENT + BUFFER);
        Self {
            layers: vec![TileLayer {
                layer: Layer::Water,
                features: vec![TileFeature {
                    id: FeatureId(0),
                    class: Class::OCEAN,
                    geom: TileGeom::Polygon,
                    parts: vec![vec![[lo, lo], [hi, lo], [hi, hi], [lo, hi]]],
                    attrs: Vec::new(),
                }],
            }],
        }
    }

    /// Whether this is [`Tile::open_sea`]. Files made for the world map leave
    /// out tiles below such a one: a tile that is missing there is open sea if
    /// its nearest tile above is, and empty land if not.
    pub fn is_open_sea(&self) -> bool {
        let [layer] = &self.layers[..] else {
            return false;
        };
        let full = |f: &TileFeature| {
            let window = i64::from(EXTENT + 2 * BUFFER).pow(2) * 2;
            let sum: i64 = f.parts.iter().map(|r| signed_area(r)).sum();
            f.class == Class::OCEAN && f.attrs.is_empty() && sum == window
        };
        // Adjoining pieces of the sea are one feature with several parts.
        matches!(&layer.features[..], [f] if f.geom == TileGeom::Polygon && full(f))
    }

    pub fn layer(&self, layer: Layer) -> Option<&TileLayer> {
        self.layers.iter().find(|l| l.layer == layer)
    }

    /// Uncompressed encoding.
    pub fn encode(&self) -> Vec<u8> {
        let mut index = std::collections::HashMap::new();
        let mut strings: Vec<&str> = Vec::new();
        let mut body = Vec::new();
        for l in &self.layers {
            body.push(l.layer as u8);
            varint::put(&mut body, l.features.len() as u64);
            let [mut ids, mut classes, mut shape, mut xs, mut ys, mut attrs] =
                [const { Vec::<u8>::new() }; 6];
            let (mut last_id, mut last) = (0u64, [0i32; 2]);
            for f in &l.features {
                varint::put_signed(&mut ids, f.id.0.wrapping_sub(last_id) as i64);
                last_id = f.id.0;
                varint::put(&mut classes, u64::from(f.class.0));
                varint::put(&mut shape, (f.parts.len() as u64) << 2 | f.geom as u64);
                for part in &f.parts {
                    varint::put(&mut shape, part.len() as u64);
                    for p in part {
                        varint::put_signed(&mut xs, i64::from(p[0]) - i64::from(last[0]));
                        varint::put_signed(&mut ys, i64::from(p[1]) - i64::from(last[1]));
                        last = *p;
                    }
                }
                let mut id = |s| {
                    *index.entry(s).or_insert_with(|| {
                        strings.push(s);
                        strings.len() as u64 - 1
                    })
                };
                varint::put(&mut attrs, f.attrs.len() as u64);
                for (k, v) in &f.attrs {
                    match v {
                        Value::Str(s) => {
                            varint::put(&mut attrs, id(k) << 1);
                            varint::put(&mut attrs, id(s));
                        }
                        Value::Int(i) => {
                            varint::put(&mut attrs, id(k) << 1 | 1);
                            varint::put_signed(&mut attrs, *i);
                        }
                    }
                }
            }
            for col in [ids, classes, shape, xs, ys, attrs] {
                varint::put_bytes(&mut body, &col);
            }
        }
        let mut out = vec![1]; // tile encoding version
        varint::put(&mut out, strings.len() as u64);
        strings
            .iter()
            .for_each(|s| varint::put_bytes(&mut out, s.as_bytes()));
        varint::put(&mut out, self.layers.len() as u64);
        out.extend_from_slice(&body);
        out
    }

    pub fn decode(raw: &[u8]) -> Result<Self> {
        let mut c = Cursor::new(raw);
        let version = c.u8()?;
        if version != 1 {
            return Err(crate::Error::Version(version.into()));
        }
        let ns = c.count()?;
        let mut strings = Vec::with_capacity(ns);
        for _ in 0..ns {
            strings.push(c.str()?);
        }
        let string = |i: u64| -> Result<String, Corrupt> {
            let s = strings.get(i as usize).ok_or(Corrupt("string index"))?;
            Ok((*s).to_owned())
        };
        let nl = c.count()?;
        let mut layers = Vec::with_capacity(nl);
        for _ in 0..nl {
            let layer = Layer::from_u8(c.u8()?);
            let n = c.varint()? as usize;
            let mut col = || c.bytes().map(Cursor::new);
            let (mut ids, mut classes, mut shape) = (col()?, col()?, col()?);
            let (mut xs, mut ys, mut attrs) = (col()?, col()?, col()?);
            // A layer added by a newer version is skipped, not an error.
            let Some(layer) = layer else { continue };
            if n > classes.remaining() {
                return Err(Corrupt("feature count").into());
            }
            let mut features = Vec::with_capacity(n);
            let (mut last_id, mut last) = (0u64, [0i32; 2]);
            for _ in 0..n {
                last_id = last_id.wrapping_add(ids.signed()? as u64);
                let class = u16::try_from(classes.varint()?).map_err(|_| Corrupt("class"))?;
                let head = shape.varint()?;
                let geom = match head & 3 {
                    0 => TileGeom::Point,
                    1 => TileGeom::Line,
                    2 => TileGeom::Polygon,
                    _ => return Err(Corrupt("geometry kind").into()),
                };
                let np = (head >> 2) as usize;
                if np > shape.remaining() {
                    return Err(Corrupt("part count").into());
                }
                let mut parts = Vec::with_capacity(np);
                for _ in 0..np {
                    let n = shape.varint()? as usize;
                    if n > xs.remaining() {
                        return Err(Corrupt("point count").into());
                    }
                    let mut part = Vec::with_capacity(n);
                    for _ in 0..n {
                        last = [
                            last[0].wrapping_add(xs.signed()? as i32),
                            last[1].wrapping_add(ys.signed()? as i32),
                        ];
                        part.push(last);
                    }
                    parts.push(part);
                }
                let na = attrs.count()?;
                let mut list = Vec::with_capacity(na);
                for _ in 0..na {
                    let k = attrs.varint()?;
                    let v = if k & 1 == 1 {
                        Value::Int(attrs.signed()?)
                    } else {
                        Value::Str(string(attrs.varint()?)?)
                    };
                    list.push((string(k >> 1)?, v));
                }
                features.push(TileFeature {
                    id: FeatureId(last_id),
                    class: Class(class),
                    geom,
                    parts,
                    attrs: list,
                });
            }
            layers.push(TileLayer { layer, features });
        }
        Ok(Self { layers })
    }

    /// The form stored in tile files and sent over HTTP.
    #[cfg(feature = "native")]
    pub fn to_blob(&self) -> Result<Vec<u8>> {
        match compact::encode(self) {
            Some(body) => {
                let mut out = Vec::with_capacity(body.len() + 2);
                out.extend([COMPACT, 2]);
                out.extend(body);
                Ok(out)
            }
            None => self.to_blob_v1(),
        }
    }

    /// Version 1, which older programs read as well.
    #[cfg(feature = "native")]
    pub fn to_blob_v1(&self) -> Result<Vec<u8>> {
        codec::compress(&self.encode(), 19)
    }

    /// Reads both versions.
    pub fn from_blob(blob: &[u8]) -> Result<Self> {
        match blob {
            [COMPACT, 2, body @ ..] => compact::decode(body),
            [COMPACT, v, ..] => Err(crate::Error::Version((*v).into())),
            _ => Self::decode(&codec::decompress(blob)?),
        }
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use geocore::SourceKind;

    #[test]
    fn round_trip_and_damage() {
        let feature = |i, geom, parts: Vec<Vec<[i32; 2]>>| TileFeature {
            id: FeatureId::new(SourceKind::Way, i),
            class: Class::BUILDING,
            geom,
            parts,
            attrs: vec![
                (keys::HEIGHT.into(), Value::Int(125)),
                ("name".into(), Value::Str("Үй".into())),
            ],
        };
        let ring = vec![[0, 0], [100, 0], [100, 100], [0, 100]];
        assert!(signed_area(&ring) > 0);
        let tile = Tile {
            layers: vec![
                TileLayer {
                    layer: Layer::Building,
                    features: vec![
                        feature(5, TileGeom::Polygon, vec![ring]),
                        feature(3, TileGeom::Line, vec![vec![[-128, 5], [4224, 9]]]),
                    ],
                },
                TileLayer {
                    layer: Layer::Poi,
                    features: vec![feature(9, TileGeom::Point, vec![vec![[1, 2]]])],
                },
            ],
        };
        assert_eq!(Tile::from_blob(&tile.to_blob().unwrap()).unwrap(), tile);
        let raw = tile.encode();
        for i in 0..raw.len() {
            assert!(Tile::decode(&raw[..i]).is_err());
            for bit in 0..8 {
                let mut bad = raw.clone();
                bad[i] ^= 1 << bit;
                let _ = Tile::decode(&bad);
            }
        }
    }
}
