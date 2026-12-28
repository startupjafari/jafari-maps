//! Feature cards: finding a feature by id and describing it.
//!
//! A feature file is ordered by place, not by id, so the server keeps its own
//! index next to its database: sorted ids and, for each, the block to read.

use anyhow::{Context, ensure};
use geocore::geodesy::{distance, ring_area};
use geocore::varint::{self, Cursor};
use geocore::{BBox, Body, Class, Coord, Feature, FeatureId, Geometry, Layer, SourceKind};
use geoformat::features::FeatureFile;
use geoformat::{Container, ContainerWriter, FileKind, codec};
use geosearch::Located;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

/// Written before 1.1: twelve bytes for an object.
const IDS: [u8; 4] = *b"IDXI";
const BLOCKS: [u8; 4] = *b"IDXB";
/// Pages of [`PAGE`] entries in the order of ids, and the first id of each.
const FIRST: [u8; 4] = *b"IDXF";
const PAGES: [u8; 3] = *b"IDP";
/// What a search has to unpack: some microseconds.
const PAGE: usize = 512;

/// An id and a block it is in.
type Entry = (u64, u32);

pub struct FeatureIndex(Container);

fn write(path: &Path, entries: &[Entry]) -> anyhow::Result<()> {
    let mut w = ContainerWriter::create(path, FileKind::Features)?;
    let first: Vec<u64> = entries.chunks(PAGE).map(|p| p[0].0).collect();
    w.array(FIRST, &first)?;
    let mut pages = w.blobs(PAGES)?;
    for (n, page) in (0..).zip(entries.chunks(PAGE)) {
        let (mut raw, mut last) = (Vec::new(), (page[0].0, 0u32));
        for e in page {
            varint::put(&mut raw, e.0 - last.0);
            varint::put_signed(&mut raw, i64::from(e.1) - i64::from(last.1));
            last = *e;
        }
        pages.push(n, &codec::compress(&raw, codec::LEVEL)?)?;
    }
    pages.finish()?;
    w.finish()?;
    Ok(())
}

fn page(blob: &[u8], first: u64) -> geoformat::Result<Vec<Entry>> {
    let raw = codec::decompress(blob)?;
    let mut c = Cursor::new(&raw);
    let (mut out, mut last) = (Vec::with_capacity(PAGE), (first, 0i64));
    while !c.is_empty() {
        last.0 = last.0.wrapping_add(c.varint()?);
        last.1 = last.1.wrapping_add(c.signed()?);
        let block = u32::try_from(last.1);
        out.push((
            last.0,
            block.map_err(|_| geoformat::Error::Invalid("index of objects"))?,
        ));
    }
    Ok(out)
}

impl FeatureIndex {
    /// `sound`: this very file was read and found whole before.
    pub fn open_or_build(path: &Path, file: &FeatureFile, sound: bool) -> anyhow::Result<Self> {
        // A damaged index is simply built again.
        if let Ok(i) = Self::open(path, file.block_count()?, sound) {
            return Ok(i.renewed(path));
        }
        let start = std::time::Instant::now();
        let mut entries: Vec<Entry> = Vec::new();
        for block in 0..file.block_count()? {
            let n = u32::try_from(block).context("too many blocks")?;
            entries.extend(file.block(block)?.iter().map(|f| (f.id.0, n)));
        }
        entries.sort_unstable();
        entries.dedup();
        write(path, &entries)?;
        tracing::info!(
            features = entries.len(),
            seconds = start.elapsed().as_secs_f32(),
            "feature index built"
        );
        Self::open(path, file.block_count()?, false)
    }

    /// An index of the old form takes four times the space and has everything
    /// for the new one. It goes on as it is when there is no room.
    fn renewed(self, path: &Path) -> Self {
        let new = || -> anyhow::Result<Self> {
            let ids = self.0.array::<u64>(IDS)?.iter().copied();
            let all: Vec<Entry> = ids.zip(self.0.array(BLOCKS)?.iter().copied()).collect();
            write(path, &all)?;
            Ok(Self(Container::open(path, FileKind::Features)?))
        };
        if !self.0.has(IDS) {
            return self;
        }
        new().unwrap_or(self)
    }

    fn open(path: &Path, block_count: usize, sound: bool) -> anyhow::Result<Self> {
        let i = Self(Container::open(path, FileKind::Features)?);
        if sound {
            return Ok(i);
        }
        i.0.verify()?;
        let fits = |b: u32| (b as usize) < block_count;
        let fine = if i.0.has(IDS) {
            let blocks = i.0.array::<u32>(BLOCKS)?;
            i.0.array::<u64>(IDS)?.len() == blocks.len() && blocks.iter().all(|b| fits(*b))
        } else {
            let first = i.0.array::<u64>(FIRST)?;
            let mut fine = i.0.blobs(PAGES)?.len() == first.len() as u64;
            i.0.blobs(PAGES)?.for_each(|n, blob| {
                let list = page(blob, first.get(n as usize).copied().unwrap_or(0))?;
                fine &= list.iter().all(|e| fits(e.1));
                Ok(())
            })?;
            fine
        };
        ensure!(fine, "the index does not fit its file");
        Ok(i)
    }

    /// Blocks with an object of this id.
    fn blocks(&self, id: u64) -> geoformat::Result<Vec<u32>> {
        let mut out = Vec::new();
        if self.0.has(IDS) {
            let ids = self.0.array::<u64>(IDS)?;
            let from = ids.partition_point(|i| *i < id);
            let rows = ids[from..]
                .iter()
                .zip(self.0.array::<u32>(BLOCKS)?[from..].iter());
            out.extend(rows.take_while(|(i, _)| **i == id).map(|(_, b)| *b));
            return Ok(out);
        }
        let first = self.0.array::<u64>(FIRST)?;
        // The first one of them may be the last of the page before.
        let from = first.partition_point(|i| *i < id).saturating_sub(1);
        let pages = self.0.blobs(PAGES)?;
        for (n, start) in first.iter().enumerate().skip(from) {
            if *start > id {
                break;
            }
            let blob = pages.get(n as u64)?;
            let blob = blob.ok_or(geoformat::Error::Invalid("index of objects"))?;
            let list = page(blob, *start)?;
            out.extend(list.iter().filter(|e| e.0 == id).map(|e| e.1));
        }
        Ok(out)
    }

    /// All features with this id: a building and the organization in it share
    /// one.
    pub fn find(&self, file: &FeatureFile, id: FeatureId) -> geoformat::Result<Vec<Feature>> {
        let mut out = Vec::new();
        for b in self.blocks(id.0)? {
            out.extend(file.block(b as usize)?.into_iter().filter(|f| f.id == id));
        }
        Ok(out)
    }
}

pub fn parse_id(s: &str) -> Option<FeatureId> {
    let kind = match s.as_bytes().first()? {
        b'n' => SourceKind::Node,
        b'w' => SourceKind::Way,
        b'r' => SourceKind::Relation,
        b'o' => SourceKind::Other,
        _ => return None,
    };
    let digits = &s[1..];
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let n: u64 = digits.parse().ok()?;
    (n <= u64::MAX >> 2).then(|| FeatureId::new(kind, n))
}

pub fn format_id(id: FeatureId) -> String {
    let c = match id.kind() {
        SourceKind::Node => 'n',
        SourceKind::Way => 'w',
        SourceKind::Relation => 'r',
        SourceKind::Other => 'o',
    };
    format!("{c}{}", id.source_id())
}

#[derive(Debug, Serialize)]
pub struct Card {
    id: String,
    class: String,
    name: Option<String>,
    /// By language; the local name is under `local`.
    names: BTreeMap<String, String>,
    position: [f64; 2],
    bbox: [f64; 4],
    /// From the search index in the wanted language; before that and without
    /// an index, what the tags of the object say.
    pub address: Option<String>,
    attrs: BTreeMap<String, String>,
    /// Square metres of its outline without the holes.
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<f64>,
    /// Metres of its line. A long river or street is several objects, and this
    /// is one of them.
    #[serde(skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    #[serde(skip)]
    place: Place,
}

#[derive(Debug)]
struct Place {
    id: FeatureId,
    at: Coord,
    bbox: BBox,
    /// Street and number from its own tags.
    street: Option<String>,
}

impl Card {
    /// Those of the attributes that are asked for.
    pub fn told<'a>(&'a self, keys: &'a [&str]) -> impl Iterator<Item = (&'a str, &'a str)> {
        let own = keys.iter().filter_map(|k| self.attrs.get_key_value(*k));
        own.map(|(k, v)| (&k[..], &v[..]))
    }

    /// Sizes on a sphere: [`card`] counts them on the Earth.
    pub fn measure(&mut self, body: &Body, found: &[Feature]) {
        let at = |c: &Coord| (c.lon_deg(), c.lat_deg());
        let ring = |r: &[Coord]| body.area(&r.iter().map(at).collect::<Vec<_>>());
        let line = |l: &Vec<Coord>| -> f64 {
            let pairs = l.windows(2);
            pairs.map(|w| body.distance(at(&w[0]), at(&w[1]))).sum()
        };
        let (mut area, mut length) = (0.0f64, 0.0f64);
        for f in found {
            match &f.geometry {
                Geometry::Points(_) => {}
                Geometry::Lines(l) => length = length.max(l.iter().map(line).sum()),
                Geometry::Polygons(p) => {
                    let part = |p: &geocore::Polygon| {
                        ring(&p.outer) - p.holes.iter().map(|h| ring(h)).sum::<f64>()
                    };
                    area = area.max(p.iter().map(part).sum());
                }
            }
        }
        let known = |v: f64| (v > 0.0).then(|| (v * 10.0).round() / 10.0);
        (self.area, self.length) = (known(area), known(length));
    }

    pub fn located(&self) -> Located<'_> {
        Located {
            id: self.place.id,
            at: self.place.at,
            bbox: self.place.bbox,
            name: self.name.as_deref(),
            street: self.place.street.as_deref(),
        }
    }
}

/// One card for everything stored under an id.
pub fn card(found: &[Feature], lang: &str) -> Option<Card> {
    // The organization is what people look for; its building adds the address.
    let main = found.iter().min_by_key(|f| match f.class.layer() {
        Some(Layer::Poi) => 0,
        Some(Layer::Place) => 1,
        Some(Layer::Address) => 3,
        _ => 2,
    })?;
    let get = |key: &str| {
        main.attrs
            .get(key)
            .or_else(|| found.iter().find_map(|f| f.attrs.get(key)))
    };
    let mut names = BTreeMap::new();
    let mut attrs = BTreeMap::new();
    for f in std::iter::once(main).chain(found) {
        for (k, v) in f.attrs.iter() {
            if k == "name" {
                names.entry("local".to_owned()).or_insert(v.to_owned());
            } else if let Some(l) = k.strip_prefix("name:") {
                names.entry(l.to_owned()).or_insert(v.to_owned());
            } else {
                attrs.entry(k.to_owned()).or_insert(v.to_owned());
            }
        }
    }
    let mut b = BBox::EMPTY;
    found.iter().for_each(|f| b.union(&f.geometry.bbox()));
    if b.is_empty() {
        return None;
    }
    let position = position(&main.geometry).unwrap_or_else(|| b.center());
    let street = match (
        get("addr:street").or_else(|| get("addr:place")),
        get("addr:housenumber"),
    ) {
        (Some(s), Some(h)) => Some(format!("{s} {h}")),
        (s, h) => s.or(h).map(str::to_owned),
    };
    let address = street.as_ref().map(|l| match get("addr:city") {
        Some(c) => format!("{l}, {c}"),
        None => l.clone(),
    });
    let (area, length) = size(found);
    Some(Card {
        id: format_id(main.id),
        class: class_name(main.class),
        name: main.attrs.name(lang).map(str::to_owned),
        names,
        position: [position.lon_deg(), position.lat_deg()],
        bbox: [
            b.min.lon_deg(),
            b.min.lat_deg(),
            b.max.lon_deg(),
            b.max.lat_deg(),
        ],
        address,
        attrs,
        area,
        length,
        place: Place {
            id: main.id,
            at: position,
            bbox: b,
            street,
        },
    })
}

fn size(found: &[Feature]) -> (Option<f64>, Option<f64>) {
    let (mut area, mut length) = (0.0f64, 0.0f64);
    for f in found {
        match &f.geometry {
            Geometry::Points(_) => (),
            Geometry::Lines(l) => {
                let all = l.iter().flat_map(|l| l.windows(2));
                length = length.max(all.map(|w| distance(w[0], w[1])).sum());
            }
            Geometry::Polygons(p) => {
                let holes =
                    |p: &geocore::Polygon| p.holes.iter().map(|h| ring_area(h)).sum::<f64>();
                area = area.max(p.iter().map(|p| ring_area(&p.outer) - holes(p)).sum());
            }
        }
    }
    let known = |v: f64| (v > 0.0).then(|| (v * 10.0).round() / 10.0);
    (known(area), known(length))
}

fn class_name(c: Class) -> String {
    match c.info() {
        Some(i) => i.name.to_owned(),
        None => format!("class_{}", c.0),
    }
}

/// A point on the feature itself, where its marker belongs.
pub fn position(g: &Geometry) -> Option<geocore::Coord> {
    match g {
        Geometry::Points(p) => p.first().copied(),
        Geometry::Lines(l) => {
            let longest = l.iter().max_by_key(|l| l.len())?;
            longest.get(longest.len() / 2).copied()
        }
        Geometry::Polygons(_) => Some(g.bbox().center()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_index_finds_every_id_in_both_forms() {
        let dir = tempfile::tempdir().unwrap();
        let (new, old) = (dir.path().join("new"), dir.path().join("old"));
        // One id in many blocks, over the edge of a page.
        let mut all: Vec<Entry> = (0..1500).map(|i| (i * i * 7, (i % 90) as u32)).collect();
        all.extend((0..700).map(|b| (505 * 505 * 7, b)));
        all.sort_unstable();
        all.dedup();
        write(&new, &all).unwrap();
        let mut w = ContainerWriter::create(&old, FileKind::Features).unwrap();
        w.array(IDS, &all.iter().map(|e| e.0).collect::<Vec<_>>())
            .unwrap();
        w.array(BLOCKS, &all.iter().map(|e| e.1).collect::<Vec<_>>())
            .unwrap();
        w.finish().unwrap();
        let (a, b) = (
            FeatureIndex::open(&new, 700, false).unwrap(),
            FeatureIndex::open(&old, 700, false).unwrap(),
        );
        for id in (0..1501)
            .flat_map(|i| [i * i * 7, i * i * 7 + 1])
            .chain([u64::MAX])
        {
            let want: Vec<u32> = all.iter().filter(|e| e.0 == id).map(|e| e.1).collect();
            assert_eq!(a.blocks(id).unwrap(), want, "{id}");
            assert_eq!(b.blocks(id).unwrap(), want, "{id}");
        }
        assert!(FeatureIndex::open(&new, 699, false).is_err());
        // The old form becomes the new one, byte for byte.
        let _ = b.renewed(&old);
        assert_eq!(std::fs::read(&old).unwrap(), std::fs::read(&new).unwrap());
        let mut bad = std::fs::read(&new).unwrap();
        let at = bad.len() / 2;
        bad[at] ^= 1;
        std::fs::write(&old, bad).unwrap();
        assert!(FeatureIndex::open(&old, 700, false).is_err());
    }

    #[test]
    fn ids() {
        for s in ["n1", "w123", "r0", "o4611686018427387903"] {
            assert_eq!(format_id(parse_id(s).unwrap()), s);
        }
        for bad in [
            "",
            "n",
            "x1",
            "n-1",
            "n+1",
            "w4611686018427387904",
            "ж1",
            "n1 ",
        ] {
            assert_eq!(parse_id(bad), None, "{bad}");
        }
    }

    #[test]
    fn organization_takes_the_address_of_its_building() {
        let id = FeatureId::new(SourceKind::Way, 5);
        let building = Feature {
            id,
            class: Class::BUILDING,
            geometry: Geometry::Polygons(vec![geocore::Polygon {
                outer: vec![Coord::new(0, 0), Coord::new(100, 0), Coord::new(100, 100)],
                holes: vec![],
            }]),
            attrs: [
                ("addr:street", "Абая"),
                ("addr:housenumber", "10"),
                ("addr:city", "Алматы"),
            ]
            .into_iter()
            .collect(),
        };
        let cafe = Feature {
            id,
            class: Class::CAFE,
            geometry: Geometry::Points(vec![Coord::new(50, 20)]),
            attrs: [("name", "Кафе"), ("name:en", "Cafe"), ("phone", "+7")]
                .into_iter()
                .collect(),
        };
        let c = card(&[building, cafe], "en").unwrap();
        assert_eq!((c.id.as_str(), c.class.as_str()), ("w5", "cafe"));
        assert_eq!(c.name.as_deref(), Some("Cafe"));
        assert_eq!(c.names["local"], "Кафе");
        assert_eq!(c.address.as_deref(), Some("Абая 10, Алматы"));
        assert_eq!(c.attrs["phone"], "+7");
        assert_eq!(c.position, [50e-7, 20e-7]);
        // Half of a square of 100 units, 1e-7 of a degree each.
        assert!((c.area.unwrap() - 0.6).abs() < 0.05, "{:?}", c.area);
        assert_eq!(c.length, None);
        assert!(card(&[], "en").is_none());
    }
}
