//! A country from afar: how many objects of every kind are in every cell of a
//! fine grid. An overview of the world asks two hundred countries at once;
//! their indexes together are tens of gigabytes, these are megabytes.
//!
//! The cells are much smaller than those of [`super::marks`], so a group made
//! of them is where a group of the objects would be. Only an object at the
//! very edge of a group may be counted in the next one; none is lost, and none
//! is counted twice: what belongs to a neighbour is left out here.

use super::index::{Columns, LayerIndex};
use super::marks::Window;
use anyhow::ensure;
use geocore::mercator::WorldPoint;
use geocore::{Class, FeatureId};
use geoformat::{Container, ContainerWriter, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

const SCHEMA: u32 = 1;
const META: [u8; 4] = *b"OMET";
const LONE_IDS: [u8; 4] = *b"OLID";
const TEXT_AT: [u8; 4] = *b"OTXO";
const TEXT: [u8; 4] = *b"OTXT";
const ROWS: [[u8; 4]; 2] = [*b"ORW0", *b"ORW1"];
/// The last zoom of each grid, and its cells along the world as a power of
/// two: 8 pixels at zoom 3 and 16 at zoom 6, where a group has 96 or more.
const GRIDS: [(u32, u32); 2] = [(3, 9), (6, 11)];
/// Between the names of a lone object.
const FIELD: char = '\u{1f}';

/// Up to this zoom the overviews are enough.
pub const LAST_ZOOM: u32 = GRIDS[1].0;

/// Objects of one kind in one cell: how many, kind and twin, the mean place,
/// the box, and the number of the lone object if it is one.
type Raw = [u32; 9];
/// The first row of each class.
type Starts = Vec<(u16, u32)>;

pub struct Row {
    pub n: u32,
    pub kind: u16,
    pub twin: u16,
    pub at: WorldPoint,
    pub bounds: [u32; 4],
    /// Number among the lone objects; only when `n` is 1.
    pub lone: usize,
}

fn row(r: &Raw) -> Row {
    Row {
        n: r[0],
        kind: r[1] as u16,
        twin: (r[1] >> 16) as u16,
        at: WorldPoint { x: r[2], y: r[3] },
        bounds: [r[4], r[5], r[6], r[7]],
        lone: r[8] as usize,
    }
}

#[derive(Serialize, Deserialize)]
struct Meta {
    schema: u32,
    /// What the land of the country depends on.
    key: String,
    kinds: Vec<String>,
    /// First row of each class in each grid, in order of classes.
    classes: [Starts; 2],
    sources: Vec<(String, Vec<u16>)>,
}

pub struct Overview {
    file: Container,
    meta: Meta,
}

#[derive(Clone, Copy)]
struct Sum {
    n: u32,
    x: u64,
    y: u64,
    bounds: [u32; 4],
    object: usize,
}

/// Rows of one grid, by class and then along the grid.
fn rows(
    index: &LayerIndex,
    c: &Columns,
    bits: u32,
    own: &[bool],
    lone: &mut Vec<usize>,
) -> anyhow::Result<(Vec<Raw>, Starts)> {
    let (mut out, mut classes) = (Vec::new(), Vec::new());
    for class in index.classes() {
        let mut cells: HashMap<(u32, u32, u32), Sum> = HashMap::new();
        for i in index.runs(class, None).flatten().filter(|i| own[*i]) {
            let [x, y] = c.at[i];
            let what = u32::from(c.kinds[i]) | u32::from(c.twins[i]) << 16;
            let one = Sum {
                n: 0,
                x: 0,
                y: 0,
                bounds: [x, y, x, y],
                object: i,
            };
            let key = (y >> (32 - bits), x >> (32 - bits), what);
            let s = cells.entry(key).or_insert(one);
            s.n += 1;
            s.x += u64::from(x);
            s.y += u64::from(y);
            let b = s.bounds;
            s.bounds = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
        }
        if cells.is_empty() {
            continue;
        }
        classes.push((class.0, u32::try_from(out.len())?));
        let mut cells: Vec<_> = cells.into_iter().collect();
        cells.sort_unstable_by_key(|c| c.0);
        for ((_, _, what), s) in cells {
            let number = if s.n == 1 {
                lone.push(s.object);
                u32::try_from(lone.len() - 1)?
            } else {
                u32::MAX
            };
            let n = u64::from(s.n);
            let [w, north, e, south] = s.bounds;
            let at = [(s.x / n) as u32, (s.y / n) as u32];
            out.push([s.n, what, at[0], at[1], w, north, e, south, number]);
        }
    }
    Ok((out, classes))
}

impl Overview {
    /// Counts the objects for which `own` says that they are of this country.
    pub fn build(
        path: &Path,
        index: &LayerIndex,
        key: &str,
        own: impl Fn(WorldPoint) -> bool,
    ) -> anyhow::Result<()> {
        let c = index.columns()?;
        let own: Vec<bool> =
            c.at.iter()
                .map(|[x, y]| own(WorldPoint { x: *x, y: *y }))
                .collect();
        let mut lone = Vec::new();
        let (near, far);
        let mut classes: [Starts; 2] = Default::default();
        (far, classes[0]) = rows(index, &c, GRIDS[0].1, &own, &mut lone)?;
        (near, classes[1]) = rows(index, &c, GRIDS[1].1, &own, &mut lone)?;
        let (mut text, mut offsets) = (String::new(), vec![0u32]);
        for i in &lone {
            for lang in 0..3 {
                if lang > 0 {
                    text.push(FIELD);
                }
                text.push_str(c.name(c.names[*i], lang).unwrap_or(""));
            }
            offsets.push(u32::try_from(text.len())?);
        }
        let ids: Vec<u64> = lone.iter().map(|i| c.ids[*i]).collect();
        let meta = Meta {
            schema: SCHEMA,
            key: key.to_owned(),
            kinds: index.kinds().to_vec(),
            classes,
            sources: index.merged().to_vec(),
        };
        let mut w = ContainerWriter::create(path, FileKind::Features)?;
        w.section(META, &serde_json::to_vec(&meta)?)?;
        w.array(ROWS[0], &far)?;
        w.array(ROWS[1], &near)?;
        w.array(LONE_IDS, &ids)?;
        w.array(TEXT_AT, &offsets)?;
        w.raw(TEXT, text.as_bytes())?;
        w.finish()?;
        Ok(())
    }

    /// An error also when the land of the country is another one now.
    /// `sound`: this very file was read and found whole before.
    pub fn open(path: &Path, key: &str, sound: bool) -> anyhow::Result<Self> {
        let file = Container::open(path, FileKind::Features)?;
        if !sound {
            file.verify()?;
        }
        let meta: Meta = serde_json::from_slice(&file.section(META)?)?;
        ensure!(meta.schema == SCHEMA && meta.key == key, "out of date");
        let this = Self { file, meta };
        if sound {
            return Ok(this);
        }
        let lone = this.file.array::<u64>(LONE_IDS)?.len();
        let offsets = this.file.array::<u32>(TEXT_AT)?;
        let text = std::str::from_utf8(this.file.raw(TEXT)?)?;
        ensure!(
            offsets.len() == lone + 1
                && offsets.is_sorted()
                && offsets.iter().all(|o| text.is_char_boundary(*o as usize)),
            "the names do not fit"
        );
        for grid in 0..2 {
            let rows = this.file.array::<Raw>(ROWS[grid])?;
            let ok = |r: &Raw| {
                let r = row(r);
                r.n > 0 && usize::from(r.kind) < this.meta.kinds.len() && (r.n > 1 || r.lone < lone)
            };
            let classes = &this.meta.classes[grid];
            ensure!(
                rows.iter().all(ok)
                    && classes.is_sorted_by(|a, b| a.0 < b.0 && a.1 < b.1)
                    && classes.iter().all(|c| (c.1 as usize) < rows.len()),
                "the rows do not fit"
            );
        }
        Ok(this)
    }

    pub fn key(&self) -> &str {
        &self.meta.key
    }

    pub fn kinds(&self) -> &[String] {
        &self.meta.kinds
    }

    pub fn merged(&self) -> &[(String, Vec<u16>)] {
        &self.meta.sources
    }

    /// Everything of a class for a zoom.
    pub fn rows(&self, class: Class, zoom: u32) -> geoformat::Result<impl Iterator<Item = Row>> {
        let grid = usize::from(zoom > GRIDS[0].0);
        let all = self.file.array::<Raw>(ROWS[grid])?;
        let classes = &self.meta.classes[grid];
        let range = match classes.binary_search_by_key(&class.0, |c| c.0) {
            Ok(i) => {
                let end = classes.get(i + 1).map_or(all.len(), |c| c.1 as usize);
                classes[i].1 as usize..end
            }
            Err(_) => Range::default(),
        };
        Ok(all[range].iter().map(row))
    }

    pub fn lone(&self, i: usize, lang: usize) -> geoformat::Result<(FeatureId, Option<&str>)> {
        let id = FeatureId(self.file.array::<u64>(LONE_IDS)?[i]);
        let at = self.file.array::<u32>(TEXT_AT)?;
        let text = &self.file.raw(TEXT)?[at[i] as usize..at[i + 1] as usize];
        let names = std::str::from_utf8(text).unwrap_or("");
        let name = names.split(FIELD).nth(lang.min(2));
        Ok((id, name.filter(|n| !n.is_empty())))
    }
}

/// Whether a window is answered by overviews.
pub fn enough(w: &Window) -> bool {
    w.zoom <= LAST_ZOOM
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::table::LAYERS;
    use crate::catalog::{Ask, Part, View, map_marks};
    use geocore::{Attrs, Coord, Feature, Geometry, SourceKind};
    use geoformat::features::{FeatureFile, FeatureWriter, write_boxes};
    use serde_json::json;

    /// The numbers from afar are those of the objects themselves.
    #[test]
    fn nothing_is_lost_from_afar() {
        let dir = tempfile::tempdir().unwrap();
        let classes = [Class::CAFE, Class::CITY, Class::PARK];
        let mut seed = 7u64;
        let mut random = |n: u64| {
            seed = seed
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (seed >> 33) % n
        };
        let features: Vec<Feature> = (0..5000)
            .map(|i| Feature {
                id: FeatureId::new(SourceKind::Node, i),
                class: classes[random(3) as usize],
                geometry: Geometry::Points(vec![Coord::from_degrees(
                    50.0 + random(3000) as f64 / 100.0,
                    40.0 + random(1500) as f64 / 100.0,
                )]),
                attrs: Attrs::default(),
            })
            .collect();
        let path = dir.path().join("features.jgf");
        let mut w = ContainerWriter::create(&path, FileKind::Features).unwrap();
        let mut fw = FeatureWriter::new(&mut w).unwrap();
        fw.push(FeatureWriter::prepare(&features).unwrap()).unwrap();
        let boxes = fw.finish().unwrap();
        write_boxes(&mut w, &boxes).unwrap();
        w.finish().unwrap();
        let file = FeatureFile::open(&path).unwrap();
        let index = LayerIndex::open_or_build(&dir.path().join("i.idx"), &file, false).unwrap();
        // A neighbour has what is east of 70.
        let own = |p: WorldPoint| p.to_coord().lon_deg() < 70.0;
        let at = dir.path().join("o.idx");
        Overview::build(&at, &index, "one", own).unwrap();
        assert!(Overview::open(&at, "two", false).is_err());
        let o = Overview::open(&at, "one", false).unwrap();
        let food = LAYERS.iter().find(|l| l.id == "food").unwrap();
        for (zoom, among) in [(0.0, 12), (2.0, 2), (3.0, 1), (4.0, 2), (6.0, 1)] {
            let window = Window::new([-180.0, -85.0, 180.0, 85.0], zoom, among);
            let ask = Ask {
                window: &window,
                categories: &[],
                words: &[],
                lang: 1,
            };
            let part = Part {
                index: &index,
                view: View::builtin(food, index.kinds()),
                names: &None,
                own: Some(Box::new(own)),
            };
            let near = json!(map_marks(&[part], &[], &ask).unwrap());
            let view = View::builtin(food, o.kinds());
            let far = json!(map_marks(&[], &[(&o, view)], &ask).unwrap());
            assert_eq!(near["total"], far["total"], "{zoom}");
            let of = |v: &serde_json::Value| -> Vec<u64> {
                let all = v["marks"].as_array().unwrap().iter();
                all.map(|m| m["n"].as_u64().unwrap()).collect()
            };
            let (near, far) = (of(&near), of(&far));
            assert_eq!(near.iter().sum::<u64>(), far.iter().sum::<u64>());
            // An object at the edge of a cell may be in the next group.
            let moved: u64 = near.iter().zip(&far).map(|(a, b)| a.abs_diff(*b)).sum();
            assert!(moved * 10 <= near.iter().sum(), "{zoom}: {near:?} {far:?}");
        }
    }
}
