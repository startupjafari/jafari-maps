//! Feature files: exact geometry and attributes in columnar blocks.
//!
//! Blocks are self-contained. Features should be written in Hilbert order of
//! their position: then a block covers a small area and box queries are cheap.

#[cfg(feature = "native")]
use crate::FileKind;
use crate::points::{Kind, Part};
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
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    let mut last = Coord::default();
    encode_columns(features, |cols| {
        for p in features.iter().flat_map(points_of) {
            varint::put_signed(&mut xs, i64::from(p.lon) - i64::from(last.lon));
            varint::put_signed(&mut ys, i64::from(p.lat) - i64::from(last.lat));
            last = p;
        }
        cols.insert(3, xs);
        cols.insert(4, ys);
    })
}

/// All points of a feature in the order in which they are stored.
fn points_of(f: &Feature) -> impl Iterator<Item = Coord> {
    let runs: Vec<&[Coord]> = match &f.geometry {
        Geometry::Points(p) => vec![p],
        Geometry::Lines(l) => l.iter().map(Vec::as_slice).collect(),
        Geometry::Polygons(l) => l
            .iter()
            .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
            .map(Vec::as_slice)
            .collect(),
    };
    runs.into_iter().flatten().copied()
}

/// A block as it is stored: the points in a form of their own, see
/// [`crate::points`], the rest compressed.
#[cfg(feature = "native")]
pub fn encode_blob(features: &[Feature]) -> Result<Vec<u8>> {
    encode_blob_in(features, 1)
}

/// The same with coordinates rounded to so many 1e-7 degrees. 10 of them are
/// 11 cm at most: no coordinate moves by more than 6, and points that were one
/// stay one. What comes back is written again without further loss.
#[cfg(feature = "native")]
pub fn encode_blob_in(features: &[Feature], unit: u16) -> Result<Vec<u8>> {
    if unit == 0 {
        return Err(Error::Invalid("no such unit of coordinates"));
    }
    let round = |v: i32| (v + (i32::from(unit) / 2) * v.signum()) / i32::from(unit);
    let mut points = Vec::new();
    for p in features.iter().flat_map(points_of) {
        points.push(match unit {
            1 => p,
            _ => Coord::new(round(p.lon), round(p.lat)),
        });
        if points.len() > MAX_POINTS {
            return codec::compress(&encode_block(features), codec::LEVEL);
        }
    }
    let rest = codec::compress(&encode_columns(features, |_| {}), 19)?;
    let shapes: Vec<Shape> = features.iter().map(Shape::of).collect();
    let mut out = VERSION_2.to_vec();
    if unit > 1 {
        out = VERSION_3.to_vec();
        out.extend(unit.to_le_bytes());
    }
    varint::put_bytes(&mut out, &rest);
    out.extend(crate::points::encode(&parts(&shapes), &points, unit));
    Ok(out)
}

pub fn decode_blob(blob: &[u8]) -> Result<Vec<Feature>> {
    match blob {
        [0, 2, rest @ ..] => decode_dense(rest, 1),
        [0, 3, a, b, rest @ ..] => match u16::from_le_bytes([*a, *b]) {
            0 => Err(Error::Invalid("no such unit of coordinates")),
            unit => decode_dense(rest, unit),
        },
        [0, ..] => Err(Error::Invalid("block version")),
        _ => decode_block(&codec::decompress(blob)?),
    }
}

fn decode_dense(blob: &[u8], unit: u16) -> Result<Vec<Feature>> {
    let mut c = Cursor::new(blob);
    let raw = codec::decompress(c.bytes()?)?;
    decode_columns(&raw, |shapes, _| {
        let data = c.take(c.remaining())?;
        let mut points = crate::points::decode(&parts(shapes), data, unit)?;
        if unit > 1 {
            let whole = |v: i32| {
                v.checked_mul(unit.into())
                    .ok_or(Corrupt("coordinate range"))
            };
            for p in &mut points {
                *p = Coord::new(whole(p.lon)?, whole(p.lat)?);
            }
        }
        Ok(points)
    })
}

/// A version 1 block begins with its size, which is not zero.
#[cfg(feature = "native")]
const VERSION_2: [u8; 2] = [0, 2];
/// Then the unit of the coordinates.
#[cfg(feature = "native")]
const VERSION_3: [u8; 2] = [0, 3];
/// In one block. A likely point costs next to nothing, so the length of the
/// blob alone does not keep damaged data from filling the memory.
pub(crate) const MAX_POINTS: usize = 1 << 24;

/// What a geometry is made of.
struct Shape {
    class: u16,
    /// 0 for points, 1 for lines, 2 for polygons.
    kind: u8,
    /// Points of each run; the outer ring of a polygon is followed by its
    /// holes.
    runs: Vec<usize>,
    /// Holes of each polygon.
    holes: Vec<usize>,
}

impl Shape {
    #[cfg(feature = "native")]
    fn of(f: &Feature) -> Self {
        let (kind, runs, holes) = match &f.geometry {
            Geometry::Points(p) => (0, vec![p.len()], vec![]),
            Geometry::Lines(l) => (1, l.iter().map(Vec::len).collect(), vec![]),
            Geometry::Polygons(l) => (
                2,
                l.iter()
                    .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
                    .map(Vec::len)
                    .collect(),
                l.iter().map(|p| p.holes.len()).collect(),
            ),
        };
        Self {
            class: f.class.0,
            kind,
            runs,
            holes,
        }
    }

    fn read(class: u16, c: &mut Cursor) -> Result<Self> {
        let kind = c.u8()?;
        let mut runs = Vec::new();
        let mut holes = Vec::new();
        // More than there are bytes: nothing real.
        let size = |c: &mut Cursor| -> Result<usize, Corrupt> {
            usize::try_from(c.varint()?).map_err(|_| Corrupt("point count"))
        };
        match kind {
            0 => runs.push(size(c)?),
            1 => {
                for _ in 0..c.count()? {
                    runs.push(size(c)?);
                }
            }
            2 => {
                for _ in 0..c.count()? {
                    let n = c.count()?;
                    holes.push(n);
                    for _ in 0..=n {
                        runs.push(size(c)?);
                    }
                }
            }
            _ => return Err(Corrupt("geometry kind").into()),
        }
        Ok(Self {
            class,
            kind,
            runs,
            holes,
        })
    }
}

fn parts(shapes: &[Shape]) -> Vec<Part> {
    let mut out = Vec::new();
    for s in shapes {
        let kind = match s.kind {
            0 => Kind::Point,
            1 => Kind::Line,
            _ if s.class == Class::BUILDING.0 => Kind::Building,
            _ => Kind::Area,
        };
        out.extend(s.runs.iter().enumerate().map(|(i, &len)| Part {
            len,
            kind,
            first: i == 0,
        }));
    }
    out
}

/// `more` adds columns between the shapes and the attributes.
fn encode_columns(features: &[Feature], more: impl FnOnce(&mut Vec<Vec<u8>>)) -> Vec<u8> {
    let mut strings = Strings {
        map: Default::default(),
        list: Vec::new(),
    };
    // One column per kind of data: similar numbers together compress better.
    let [mut ids, mut classes, mut shape, mut attrs] = [const { Vec::<u8>::new() }; 4];
    let mut last_id = 0u64;
    let put_points = |points: &[Coord], shape: &mut Vec<u8>| {
        varint::put(shape, points.len() as u64);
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
    let mut cols = vec![ids, classes, shape, attrs];
    more(&mut cols);
    for col in cols {
        varint::put_bytes(&mut out, &col);
    }
    out
}

pub fn decode_block(raw: &[u8]) -> Result<Vec<Feature>> {
    decode_columns(raw, |shapes, c| {
        let (mut xs, mut ys) = (Cursor::new(c.bytes()?), Cursor::new(c.bytes()?));
        let mut out = Vec::new();
        let mut last = Coord::default();
        let step = |v: i32, d: i64| {
            let v = i64::from(v).checked_add(d);
            v.and_then(|v| i32::try_from(v).ok())
                .ok_or(Corrupt("coordinate range"))
        };
        for n in shapes.iter().flat_map(|s| &s.runs) {
            if *n > xs.remaining() {
                return Err(Corrupt("point count").into());
            }
            for _ in 0..*n {
                last = Coord::new(step(last.lon, xs.signed()?)?, step(last.lat, ys.signed()?)?);
                out.push(last);
            }
        }
        Ok(out)
    })
}

/// `points` returns the points of all shapes; it may read more columns.
fn decode_columns(
    raw: &[u8],
    points: impl FnOnce(&[Shape], &mut Cursor) -> Result<Vec<Coord>>,
) -> Result<Vec<Feature>> {
    let mut c = Cursor::new(raw);
    let n = c.count()?;
    let ns = c.count()?;
    let mut strings = Vec::with_capacity(ns);
    for _ in 0..ns {
        strings.push(c.str()?);
    }
    let mut col = || c.bytes().map(Cursor::new);
    let (mut ids, mut classes, mut shape) = (col()?, col()?, col()?);
    let mut shapes = Vec::with_capacity(n);
    for _ in 0..n {
        let class = u16::try_from(classes.varint()?).map_err(|_| Corrupt("class"))?;
        shapes.push(Shape::read(class, &mut shape)?);
    }
    let points = points(&shapes, &mut c)?;
    let mut attrs = Cursor::new(c.bytes()?);
    let mut points = &points[..];
    let mut last_id = 0u64;
    let mut out = Vec::with_capacity(n);
    for s in &shapes {
        last_id = last_id.wrapping_add(ids.signed()? as u64);
        let mut runs = s.runs.iter();
        let mut next = || -> Result<Vec<Coord>, Corrupt> {
            let bad = Corrupt("point count");
            let (run, rest) = runs
                .next()
                .and_then(|n| points.split_at_checked(*n))
                .ok_or(bad)?;
            points = rest;
            Ok(run.to_vec())
        };
        let geometry = match s.kind {
            0 => Geometry::Points(next()?),
            1 => Geometry::Lines(s.runs.iter().map(|_| next()).collect::<Result<_, _>>()?),
            _ => {
                let mut polys = Vec::with_capacity(s.holes.len());
                for &n in &s.holes {
                    let outer = next()?;
                    let holes = (0..n).map(|_| next()).collect::<Result<_, _>>()?;
                    polys.push(Polygon { outer, holes });
                }
                Geometry::Polygons(polys)
            }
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
            class: Class(s.class),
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
    compact: bool,
}

#[cfg(feature = "native")]
impl<'w> FeatureWriter<'w> {
    /// Reasonable number of features in a block.
    pub const BLOCK: usize = 2048;

    pub fn new(file: &'w mut crate::ContainerWriter) -> Result<Self> {
        Ok(Self {
            blobs: file.blobs(BLOBS)?,
            boxes: Vec::new(),
            compact: false,
        })
    }

    /// A file a fifth smaller. It takes longer to read, programs before 1.0
    /// refuse it, and an update of it has every changed block as a whole.
    pub fn compact(file: &'w mut crate::ContainerWriter) -> Result<Self> {
        file.needs_version(2);
        let mut w = Self::new(file)?;
        w.compact = true;
        Ok(w)
    }

    /// Compresses a block for this file; run this in parallel.
    pub fn pack(&self, features: &[Feature]) -> Result<(BBox, Vec<u8>)> {
        if !self.compact {
            return Self::prepare(features);
        }
        let mut b = BBox::EMPTY;
        features.iter().for_each(|f| b.union(&f.geometry.bbox()));
        Ok((b, encode_blob(features)?))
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
        decode_blob(blob)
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

    /// Houses along streets, some with common walls, and lines through them.
    fn town() -> Vec<Feature> {
        let mut out = samples();
        for i in 0..300 {
            let (x, y) = (769_000_000 + i % 20 * 2_600, 432_000_000 + i / 20 * 1_500);
            let house = vec![
                c(x, y),
                c(x + 1_300, y + 90),
                c(x + 1_210, y + 1_060),
                c(x - 90, y + 970),
            ];
            let wall = vec![
                house[1],
                c(x + 2_600, y + 180),
                c(x + 2_510, y + 1_150),
                house[2],
            ];
            for (n, outer) in [house, wall].into_iter().enumerate() {
                out.push(Feature {
                    id: FeatureId::new(SourceKind::Way, (i * 2) as u64 + n as u64),
                    class: Class::BUILDING,
                    geometry: Geometry::Polygons(vec![Polygon {
                        outer,
                        holes: vec![],
                    }]),
                    attrs: Attrs::default(),
                });
            }
        }
        for g in [
            Geometry::Lines(vec![vec![], vec![c(5, 5)], vec![c(5, 5), c(5, 5), c(5, 5)]]),
            Geometry::Polygons(vec![Polygon {
                outer: vec![c(7, 7); 6],
                holes: vec![vec![]],
            }]),
            Geometry::Points(vec![c(i32::MIN, i32::MAX), c(i32::MAX, i32::MIN)]),
        ] {
            for class in [Class::BUILDING, Class::PRIMARY] {
                out.push(Feature {
                    id: FeatureId::new(SourceKind::Way, 1),
                    class,
                    geometry: g.clone(),
                    attrs: Attrs::default(),
                });
            }
        }
        out
    }

    #[test]
    fn compact_blob_is_lossless_and_never_panics_on_damage() {
        let list = town();
        let blob = encode_blob(&list).unwrap();
        assert!(decode_blob(&blob).unwrap() == list);
        let plain = codec::compress(&encode_block(&list), codec::LEVEL).unwrap();
        assert!(decode_blob(&plain).unwrap() == list);
        let none = encode_blob(&[]).unwrap();
        assert!(decode_blob(&none).unwrap().is_empty());
        for i in 0..blob.len() {
            // The last bytes may be guessed; the checksum of a blob is for them.
            let cut = decode_blob(&blob[..i]);
            assert!(cut.is_err() || i + 4 >= blob.len(), "cut at {i}");
            let mut bad = blob.clone();
            bad[i] ^= 1 << (i % 8);
            let _ = decode_blob(&bad);
        }
        assert!(decode_blob(&[0, 3, 1]).is_err());
    }

    #[test]
    fn a_few_bytes_do_not_become_a_huge_block() {
        let mut shape = vec![0];
        varint::put(&mut shape, MAX_POINTS as u64 + 1);
        let mut raw = vec![1, 0];
        for col in [&[0][..], &[1], &shape, &[0]] {
            varint::put_bytes(&mut raw, col);
        }
        let mut blob = VERSION_2.to_vec();
        varint::put_bytes(&mut blob, &codec::compress(&raw, 1).unwrap());
        assert!(decode_blob(&blob).is_err());
    }

    #[test]
    fn a_compact_file_says_that_it_is_newer() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f.jgf");
        for (compact, version) in [(false, 1), (true, 2)] {
            let mut w = crate::ContainerWriter::create(&path, FileKind::Features).unwrap();
            let mut fw = if compact {
                FeatureWriter::compact(&mut w).unwrap()
            } else {
                FeatureWriter::new(&mut w).unwrap()
            };
            let block = fw.pack(&town()).unwrap();
            fw.push(block).unwrap();
            let boxes = fw.finish().unwrap();
            write_boxes(&mut w, &boxes).unwrap();
            w.finish().unwrap();
            // What programs before 1.0 compare with the version they know.
            assert_eq!(std::fs::read(&path).unwrap()[8..12], [version, 0, 0, 0]);
            assert!(FeatureFile::open(&path).unwrap().block(0).unwrap() == town());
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
