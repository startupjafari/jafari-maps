//! Feature cards: finding a feature by id and describing it.
//!
//! A feature file is ordered by place, not by id, so the server keeps its own
//! index next to its database: sorted ids and, for each, the block to read.

use anyhow::{Context, ensure};
use geocore::geodesy::{distance, ring_area};
use geocore::{BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, SourceKind};
use geoformat::features::FeatureFile;
use geoformat::{Container, ContainerWriter, FileKind};
use geosearch::Located;
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::Path;

const IDS: [u8; 4] = *b"IDXI";
const BLOCKS: [u8; 4] = *b"IDXB";

pub struct FeatureIndex(Container);

impl FeatureIndex {
    /// `sound`: this very file was read and found whole before.
    pub fn open_or_build(path: &Path, file: &FeatureFile, sound: bool) -> anyhow::Result<Self> {
        // A damaged index is simply built again.
        if let Ok(i) = Self::open(path, file.block_count()?, sound) {
            return Ok(i);
        }
        let start = std::time::Instant::now();
        let mut entries: Vec<(u64, u32)> = Vec::new();
        for block in 0..file.block_count()? {
            let n = u32::try_from(block).context("too many blocks")?;
            entries.extend(file.block(block)?.iter().map(|f| (f.id.0, n)));
        }
        entries.sort_unstable();
        entries.dedup();
        let ids: Vec<u64> = entries.iter().map(|e| e.0).collect();
        let blocks: Vec<u32> = entries.iter().map(|e| e.1).collect();
        let mut w = ContainerWriter::create(path, FileKind::Features)?;
        w.array(IDS, &ids)?;
        w.array(BLOCKS, &blocks)?;
        w.finish()?;
        tracing::info!(
            features = ids.len(),
            seconds = start.elapsed().as_secs_f32(),
            "feature index built"
        );
        Self::open(path, file.block_count()?, false)
    }

    fn open(path: &Path, block_count: usize, sound: bool) -> anyhow::Result<Self> {
        let c = Container::open(path, FileKind::Features)?;
        if sound {
            return Ok(Self(c));
        }
        c.verify()?;
        let blocks = c.array::<u32>(BLOCKS)?;
        ensure!(
            c.array::<u64>(IDS)?.len() == blocks.len()
                && blocks.iter().all(|b| (*b as usize) < block_count),
            "the index does not fit its file"
        );
        Ok(Self(c))
    }

    /// All features with this id: a building and the organization in it share
    /// one.
    pub fn find(&self, file: &FeatureFile, id: FeatureId) -> geoformat::Result<Vec<Feature>> {
        let ids = self.0.array::<u64>(IDS)?;
        let blocks = self.0.array::<u32>(BLOCKS)?;
        let start = ids.partition_point(|i| *i < id.0);
        let mut out = Vec::new();
        for (_, b) in ids[start..]
            .iter()
            .zip(&blocks[start..])
            .take_while(|(i, _)| **i == id.0)
        {
            out.extend(file.block(*b as usize)?.into_iter().filter(|f| f.id == id));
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
