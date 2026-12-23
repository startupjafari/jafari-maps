//! Feature files: exact geometry and attributes in columnar blocks.
//!
//! Blocks are self-contained. Features should be written in Hilbert order of
//! their position: then a block covers a small area and box queries are cheap.

#[cfg(feature = "native")]
use crate::FileKind;
use crate::{Container, Error, Result, codec};
use geocore::varint::{self, Corrupt, Cursor};
use geocore::{Attrs, BBox, Class, Coord, Feature, FeatureId, Geometry, Polygon};

pub const BLOBS: [u8; 3] = *b"FTR";
const TAG_BOXES: [u8; 4] = *b"FBOX";
/// JSON metadata: source, version, license (see `docs/DATASETS.md`).
pub const TAG_META: [u8; 4] = *b"META";

struct Strings<'a> {
    map: std::collections::HashMap<&'a str, u64>,
    list: Vec<&'a str>,
}

impl<'a> Strings<'a> {
    fn id(&mut self, s: &'a str) -> u64 {
        *self.map.entry(s).or_insert_with(|| {
            self.list.push(s);
            self.list.len() as u64 - 1
        })
    }
}

/// Encodes a block, uncompressed.
pub fn encode_block(features: &[Feature]) -> Vec<u8> {
    let mut strings = Strings {
        map: Default::default(),
        list: Vec::new(),
    };
    // One column per kind of data: similar numbers together compress better.
    let [mut ids, mut classes, mut shape, mut xs, mut ys, mut attrs] =
        [const { Vec::<u8>::new() }; 6];
    let mut last_id = 0u64;
    let mut last = Coord::default();
    let mut put_points = |points: &[Coord], shape: &mut Vec<u8>| {
        varint::put(shape, points.len() as u64);
        for p in points {
            varint::put_signed(&mut xs, i64::from(p.lon) - i64::from(last.lon));
            varint::put_signed(&mut ys, i64::from(p.lat) - i64::from(last.lat));
            last = *p;
        }
    };
    for f in features {
        varint::put_signed(&mut ids, f.id.0.wrapping_sub(last_id) as i64);
        last_id = f.id.0;
        varint::put(&mut classes, u64::from(f.class.0));
        match &f.geometry {
            Geometry::Points(p) => {
                shape.push(0);
                put_points(p, &mut shape);
            }
            Geometry::Lines(lines) => {
                shape.push(1);
                varint::put(&mut shape, lines.len() as u64);
                lines.iter().for_each(|l| put_points(l, &mut shape));
            }
            Geometry::Polygons(polys) => {
                shape.push(2);
                varint::put(&mut shape, polys.len() as u64);
                for p in polys {
                    varint::put(&mut shape, p.holes.len() as u64);
                    put_points(&p.outer, &mut shape);
                    p.holes.iter().for_each(|h| put_points(h, &mut shape));
                }
            }
        }
        varint::put(&mut attrs, f.attrs.len() as u64);
        for (k, v) in f.attrs.iter() {
            varint::put(&mut attrs, strings.id(k));
            varint::put(&mut attrs, strings.id(v));
        }
    }
    let mut out = Vec::new();
    varint::put(&mut out, features.len() as u64);
    varint::put(&mut out, strings.list.len() as u64);
    strings
        .list
        .iter()
        .for_each(|s| varint::put_bytes(&mut out, s.as_bytes()));
    for col in [ids, classes, shape, xs, ys, attrs] {
        varint::put_bytes(&mut out, &col);
    }
    out
}

pub fn decode_block(raw: &[u8]) -> Result<Vec<Feature>> {
    let mut c = Cursor::new(raw);
    let n = c.count()?;
    let ns = c.count()?;
    let mut strings = Vec::with_capacity(ns);
    for _ in 0..ns {
        strings.push(c.str()?);
    }
    let mut col = || c.bytes().map(Cursor::new);
    let (mut ids, mut classes, mut shape) = (col()?, col()?, col()?);
    let (mut xs, mut ys, mut attrs) = (col()?, col()?, col()?);
    let mut last_id = 0u64;
    let mut last = Coord::default();
    let mut points = |shape: &mut Cursor| -> Result<Vec<Coord>, Corrupt> {
        let n = shape.varint()? as usize;
        if n > xs.remaining() {
            return Err(Corrupt("point count"));
        }
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let step = |v: i32, d: i64| {
                i64::from(v)
                    .checked_add(d)
                    .and_then(|v| i32::try_from(v).ok())
                    .ok_or(Corrupt("coordinate range"))
            };
            last = Coord::new(step(last.lon, xs.signed()?)?, step(last.lat, ys.signed()?)?);
            out.push(last);
        }
        Ok(out)
    };
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        last_id = last_id.wrapping_add(ids.signed()? as u64);
        let class = u16::try_from(classes.varint()?).map_err(|_| Corrupt("class"))?;
        let geometry = match shape.u8()? {
            0 => Geometry::Points(points(&mut shape)?),
            1 => {
                let n = shape.count()?;
                let mut lines = Vec::with_capacity(n);
                for _ in 0..n {
                    lines.push(points(&mut shape)?);
                }
                Geometry::Lines(lines)
            }
            2 => {
                let n = shape.count()?;
                let mut polys = Vec::with_capacity(n);
                for _ in 0..n {
                    let nh = shape.count()?;
                    let outer = points(&mut shape)?;
                    let mut holes = Vec::with_capacity(nh);
                    for _ in 0..nh {
                        holes.push(points(&mut shape)?);
                    }
                    polys.push(Polygon { outer, holes });
                }
                Geometry::Polygons(polys)
            }
            _ => return Err(Corrupt("geometry kind").into()),
        };
        let mut a = Attrs::default();
        for _ in 0..attrs.count()? {
            let mut s = || -> Result<&str, Corrupt> {
                strings
                    .get(attrs.varint()? as usize)
                    .copied()
                    .ok_or(Corrupt("string index"))
            };
            let (k, v) = (s()?, s()?);
            a.set(k, v);
        }
        out.push(Feature {
            id: FeatureId(last_id),
            class: Class(class),
            geometry,
            attrs: a,
        });
    }
    Ok(out)
}

#[cfg(feature = "native")]
pub struct FeatureWriter<'w> {
    blobs: crate::BlobWriter<'w>,
    boxes: Vec<[i32; 4]>,
}

#[cfg(feature = "native")]
impl<'w> FeatureWriter<'w> {
    /// Reasonable number of features in a block.
    pub const BLOCK: usize = 2048;

    pub fn new(file: &'w mut crate::ContainerWriter) -> Result<Self> {
        Ok(Self {
            blobs: file.blobs(BLOBS)?,
            boxes: Vec::new(),
        })
    }

    /// Compresses a block for [`FeatureWriter::push`]; run this in parallel.
    pub fn prepare(features: &[Feature]) -> Result<(BBox, Vec<u8>)> {
        let mut b = BBox::EMPTY;
        features.iter().for_each(|f| b.union(&f.geometry.bbox()));
        Ok((b, codec::compress(&encode_block(features), codec::LEVEL)?))
    }

    pub fn push(&mut self, (b, block): (BBox, Vec<u8>)) -> Result<()> {
        self.blobs.push(self.boxes.len() as u64, &block)?;
        self.boxes
            .push([b.min.lon, b.min.lat, b.max.lon, b.max.lat]);
        Ok(())
    }

    /// Returns the block boxes, to be passed to [`write_boxes`].
    pub fn finish(self) -> Result<Vec<[i32; 4]>> {
        self.blobs.finish()?;
        Ok(self.boxes)
    }
}

#[cfg(feature = "native")]
pub fn write_boxes(file: &mut crate::ContainerWriter, boxes: &[[i32; 4]]) -> Result<()> {
    file.array(TAG_BOXES, boxes)
}

pub struct FeatureFile {
    file: Container,
}

impl FeatureFile {
    #[cfg(feature = "native")]
    pub fn open(path: &std::path::Path) -> Result<Self> {
        Ok(Self {
            file: Container::open(path, FileKind::Features)?,
        })
    }

    pub fn new(file: Container) -> Self {
        Self { file }
    }

    pub fn container(&self) -> &Container {
        &self.file
    }

    /// Boxes of the blocks, in their order.
    pub fn boxes(&self) -> Result<Vec<BBox>> {
        let raw = self.file.array::<[i32; 4]>(TAG_BOXES)?;
        let one = |b: &[i32; 4]| BBox {
            min: Coord::new(b[0], b[1]),
            max: Coord::new(b[2], b[3]),
        };
        Ok(raw.iter().map(one).collect())
    }

    pub fn block_count(&self) -> Result<usize> {
        Ok(self.file.array::<[i32; 4]>(TAG_BOXES)?.len())
    }

    /// One block; blocks are independent and may be read in parallel.
    pub fn block(&self, i: usize) -> Result<Vec<Feature>> {
        let blob = self
            .file
            .blobs(BLOBS)?
            .get(i as u64)?
            .ok_or(Error::Invalid("no such block"))?;
        decode_block(&codec::decompress(blob)?)
    }

    /// Features whose bounding box intersects `area`.
    pub fn query(&self, area: &BBox) -> Result<Vec<Feature>> {
        let mut out = Vec::new();
        for (i, b) in self.file.array::<[i32; 4]>(TAG_BOXES)?.iter().enumerate() {
            let b = BBox {
                min: Coord::new(b[0], b[1]),
                max: Coord::new(b[2], b[3]),
            };
            if b.intersects(area) {
                out.extend(
                    self.block(i)?
                        .into_iter()
                        .filter(|f| f.geometry.bbox().intersects(area)),
                );
            }
        }
        Ok(out)
    }
}

#[cfg(all(test, feature = "native"))]
mod tests {
    use super::*;
    use geocore::SourceKind;

    fn c(lon: i32, lat: i32) -> Coord {
        Coord::new(lon, lat)
    }

    fn samples() -> Vec<Feature> {
        let id = |k, i| FeatureId::new(k, i);
        vec![
            Feature {
                id: id(SourceKind::Node, 7),
                class: Class::CAFE,
                geometry: Geometry::Points(vec![c(769_286_123, 432_567_891)]),
                attrs: [("name", "Әдемі кафе"), ("name:en", "Nice")]
                    .into_iter()
                    .collect(),
            },
            Feature {
                id: id(SourceKind::Way, u64::MAX >> 2),
                class: Class::PRIMARY,
                geometry: Geometry::Lines(vec![vec![
                    c(-1_800_000_000, -900_000_000),
                    c(1_800_000_000, 900_000_000),
                ]]),
                attrs: Attrs::default(),
            },
            Feature {
                id: id(SourceKind::Relation, 1),
                class: Class(9999),
                geometry: Geometry::Polygons(vec![Polygon {
                    outer: vec![c(0, 0), c(10, 0), c(10, 10)],
                    holes: vec![vec![c(1, 1), c(2, 1), c(2, 2)]],
                }]),
                attrs: Attrs::default(),
            },
        ]
    }

    #[test]
    fn block_is_lossless_and_never_panics_on_damage() {
        let raw = encode_block(&samples());
        assert_eq!(decode_block(&raw).unwrap(), samples());
        for i in 0..raw.len() {
            assert!(decode_block(&raw[..i]).is_err());
            for bit in 0..8 {
                let mut bad = raw.clone();
                bad[i] ^= 1 << bit;
                let _ = decode_block(&bad);
            }
        }
    }

    #[test]
    fn file_query() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.jgf");
        let mut w = crate::ContainerWriter::create(&path, FileKind::Features).unwrap();
        let mut fw = FeatureWriter::new(&mut w).unwrap();
        for f in samples() {
            fw.push(FeatureWriter::prepare(&[f]).unwrap()).unwrap();
        }
        let boxes = fw.finish().unwrap();
        write_boxes(&mut w, &boxes).unwrap();
        w.finish().unwrap();
        let f = FeatureFile::open(&path).unwrap();
        assert_eq!(f.block_count().unwrap(), 3);
        let hit = f
            .query(&BBox {
                min: c(5, 5),
                max: c(6, 6),
            })
            .unwrap();
        assert_eq!(hit.len(), 2); // the polygon and the world-spanning line
    }
}
