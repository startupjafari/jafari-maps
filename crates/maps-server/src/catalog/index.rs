//! The index behind the layers of the map: where every object that can be a
//! mark is, what it is and how it is called.
//!
//! Objects are ordered by class and then along the Hilbert curve; every
//! [`STEP`] of them share a box, which is what makes a window cheap. The file
//! knows classes and kinds but no layers, so a change of the table of layers
//! does not make it stale. Exact geometry stays in the feature file; a copy
//! simplified for [`OVERVIEW_ZOOM`] is here, because a window of a small zoom
//! has objects from hundreds of blocks.

use super::marks::{shows, simplify, stretch, tolerance};
use super::table::{drawn, indexed};
use crate::features::position;
use anyhow::{Context, ensure};
use geocore::mercator::WorldPoint;
use geocore::varint::{Corrupt, Cursor, put, put_signed};
use geocore::{
    Attrs, BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, SourceKind, hilbert,
};
use geoformat::features::FeatureFile;
use geoformat::{Container, ContainerWriter, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap, VecDeque};
use std::ops::Range;
use std::path::Path;
use std::sync::{Arc, Mutex};

const SCHEMA: u32 = 1;
const META: [u8; 4] = *b"LMET";
const IDS: [u8; 4] = *b"LIDS";
const AT: [u8; 4] = *b"LPOS";
const KIND: [u8; 4] = *b"LKND";
const TWIN: [u8; 4] = *b"LTWN";
const NAME: [u8; 4] = *b"LNAM";
const EXTENT: [u8; 4] = *b"LEXT";
const EXTENTS: [u8; 4] = *b"LEXB";
const SHAPES: [u8; 4] = *b"LEXF";
const ROUGH_AT: [u8; 4] = *b"LOVO";
const ROUGH: [u8; 4] = *b"LOVG";
const TEXT_AT: [u8; 4] = *b"LTXO";
const TEXT: [u8; 4] = *b"LTXT";

/// Up to this zoom shapes come from the simplified copy.
const OVERVIEW_ZOOM: u32 = 11;
/// Objects under one box.
const STEP: usize = 64;
const NONE: u32 = u32::MAX;
/// Between the names of a record; removed from the names themselves.
const FIELD: char = '\u{1f}';
/// A place mapped as a node and again as an area, not farther than this.
const SAME_PLACE_METRES: f64 = 150.0;
/// Decoded geometry kept for the next window.
const CACHE_BYTES: usize = 24 << 20;

/// A box on the integer world of [`WorldPoint`]: west, north, east, south.
pub type WorldBox = [u32; 4];

pub fn intersects(a: &WorldBox, b: &WorldBox) -> bool {
    a[0] <= b[2] && b[0] <= a[2] && a[1] <= b[3] && b[1] <= a[3]
}

pub fn world_box(b: &BBox) -> WorldBox {
    // North is the smaller y.
    let (min, max) = (WorldPoint::from_coord(b.min), WorldPoint::from_coord(b.max));
    [min.x, max.y, max.x, min.y]
}

fn grow(a: &mut WorldBox, b: &WorldBox) {
    *a = [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ];
}

#[derive(Serialize, Deserialize)]
struct Meta {
    schema: u32,
    kinds: Vec<String>,
    /// First object of each class, in order of classes.
    classes: Vec<(u16, u32)>,
    /// Classes with objects of sources other than OSM.
    sources: Vec<(String, Vec<u16>)>,
}

struct Entry {
    class: Class,
    curve: u64,
    id: FeatureId,
    at: WorldPoint,
    kind: u16,
    twin: u16,
    name: u32,
    extent: u32,
}

/// Where the geometry of a line or an area is.
struct Extent {
    bounds: WorldBox,
    class: Class,
    block: u32,
}

/// Appends the geometry as the overview shows it: 0 for lines or 1 for areas,
/// then lists of rings of points, each as the difference from the last.
fn write_rough(g: &Geometry, out: &mut Vec<u8>) {
    let b = g.bbox();
    let (t, k) = (tolerance(OVERVIEW_ZOOM), stretch(b.center().lat_deg()));
    let mut last = Coord::default();
    let mut lists = |part: &[&[Coord]], least: usize, out: &mut Vec<u8>| {
        let lines = part.iter().map(|l| simplify(l, t, k));
        let lines: Vec<_> = lines.filter(|l| l.len() >= least).collect();
        put(out, lines.len() as u64);
        for l in lines {
            put(out, l.len() as u64);
            for c in l {
                put_signed(out, i64::from(c.lon) - i64::from(last.lon));
                put_signed(out, i64::from(c.lat) - i64::from(last.lat));
                last = c;
            }
        }
    };
    match g {
        Geometry::Points(_) => {}
        Geometry::Lines(l) => {
            put(out, 0);
            let all: Vec<&[Coord]> = l.iter().map(|l| &l[..]).collect();
            lists(&all, 2, out);
        }
        Geometry::Polygons(p) => {
            put(out, 1);
            // Without its outer ring the holes of an area mean nothing.
            let seen = |p: &&Polygon| simplify(&p.outer, t, k).len() >= 3;
            let p: Vec<&Polygon> = p.iter().filter(seen).collect();
            put(out, p.len() as u64);
            for p in p {
                let holes = p.holes.iter().map(|h| &h[..]);
                let rings: Vec<&[Coord]> = std::iter::once(&p.outer[..]).chain(holes).collect();
                lists(&rings, 3, out);
            }
        }
    }
}

fn read_rough(data: &[u8]) -> Result<Geometry, Corrupt> {
    let mut c = Cursor::new(data);
    let (mut lon, mut lat) = (0i64, 0i64);
    let mut lists = |c: &mut Cursor| -> Result<Vec<Vec<Coord>>, Corrupt> {
        let mut out = Vec::new();
        for _ in 0..c.count()? {
            let mut line = Vec::new();
            for _ in 0..c.count()? {
                lon = lon.wrapping_add(c.signed()?);
                lat = lat.wrapping_add(c.signed()?);
                let part = |v| i32::try_from(v).map_err(|_| Corrupt("coordinate"));
                line.push(Coord::new(part(lon)?, part(lat)?));
            }
            out.push(line);
        }
        Ok(out)
    };
    if c.varint()? == 0 {
        return lists(&mut c).map(Geometry::Lines);
    }
    let mut polygons = Vec::new();
    for _ in 0..c.count()? {
        let mut rings = lists(&mut c)?.into_iter();
        polygons.push(Polygon {
            outer: rings.next().unwrap_or_default(),
            holes: rings.collect(),
        });
    }
    Ok(Geometry::Polygons(polygons))
}

/// Unique texts, numbered in the order of arrival.
#[derive(Default)]
struct Table(HashMap<String, u32>, Vec<String>);

impl Table {
    fn id(&mut self, s: String) -> anyhow::Result<u32> {
        if let Some(i) = self.0.get(&s) {
            return Ok(*i);
        }
        let i = u32::try_from(self.1.len())?;
        self.0.insert(s.clone(), i);
        self.1.push(s);
        Ok(i)
    }
}

/// `kk`, `ru`, `en` and the local name for showing, then every name folded
/// for the search, one per line. Languages equal to the local name are empty.
fn names(a: &Attrs) -> String {
    let clean = |s: &str| s.replace(|c: char| c.is_control(), " ");
    let local = a.get("name").unwrap_or("");
    let mut out = String::new();
    for l in ["name:kk", "name:ru", "name:en"] {
        if let Some(n) = a.get(l).filter(|n| *n != local) {
            out.push_str(&clean(n));
        }
        out.push(FIELD);
    }
    out.push_str(&clean(local));
    out.push(FIELD);
    let mut folded = BTreeSet::new();
    for (k, v) in a.iter() {
        let name = k == "name"
            || k.starts_with("name:")
            || matches!(
                k,
                "alt_name" | "old_name" | "int_name" | "short_name" | "official_name" | "brand"
            );
        if name {
            folded.insert(geosearch::normalize(&clean(v)));
        }
    }
    for n in folded {
        out.push_str(&n);
        out.push('\n');
    }
    if out.chars().all(|c| c == FIELD) {
        out.clear();
    }
    out
}

fn metres(a: WorldPoint, b: WorldPoint) -> f64 {
    geocore::geodesy::distance(a.to_coord(), b.to_coord())
}

fn build(path: &Path, file: &FeatureFile) -> anyhow::Result<()> {
    let mut texts = Table::default();
    texts.id(String::new())?;
    let mut kinds = Table::default();
    kinds.id(String::new())?;
    let mut sources: HashMap<String, BTreeSet<u16>> = HashMap::new();
    let (mut entries, mut extents) = (Vec::<Entry>::new(), Vec::<Extent>::new());
    let (mut rough, mut rough_at) = (Vec::new(), vec![0u32]);
    for block in 0..file.block_count()? {
        let number = u32::try_from(block)?;
        for f in file.block(block)? {
            if !indexed(f.class) {
                continue;
            }
            let Some(at) = position(&f.geometry) else {
                continue;
            };
            let at = WorldPoint::from_coord(at);
            let extent = if matches!(f.geometry, Geometry::Points(_)) || !drawn(f.class) {
                NONE
            } else {
                extents.push(Extent {
                    bounds: world_box(&f.geometry.bbox()),
                    class: f.class,
                    block: number,
                });
                // What is smaller is only a mark there.
                if shows(&world_box(&f.geometry.bbox()), OVERVIEW_ZOOM) {
                    write_rough(&f.geometry, &mut rough);
                }
                rough_at.push(u32::try_from(rough.len()).context("too much geometry")?);
                u32::try_from(extents.len() - 1)?
            };
            if let Some(s) = f.attrs.get("source") {
                match sources.get_mut(s) {
                    Some(c) => _ = c.insert(f.class.0),
                    None => _ = sources.insert(s.to_owned(), [f.class.0].into()),
                }
            }
            let kind = f.attrs.get("kind").unwrap_or_default().to_owned();
            entries.push(Entry {
                class: f.class,
                curve: hilbert::encode(32, at.x, at.y),
                id: f.id,
                at,
                // More kinds than fit are only less exact.
                kind: u16::try_from(kinds.id(kind)?).unwrap_or(0),
                twin: 0,
                name: texts.id(names(&f.attrs))?,
                extent,
            });
        }
    }
    join_twins(&mut entries);
    drop_repeated(&mut entries);
    entries.sort_unstable_by_key(|e| (e.class, e.curve, e.id));

    let mut classes: Vec<(u16, u32)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        if classes.last().is_none_or(|c| c.0 != e.class.0) {
            classes.push((e.class.0, u32::try_from(i)?));
        }
    }
    let mut sources: Vec<(String, Vec<u16>)> = sources
        .into_iter()
        .map(|(s, c)| (s, c.into_iter().collect()))
        .collect();
    sources.sort();
    kinds.1.truncate(usize::from(u16::MAX) + 1);
    let meta = Meta {
        schema: SCHEMA,
        kinds: kinds.1,
        classes,
        sources,
    };
    let mut offsets = vec![0u32];
    let mut text = Vec::new();
    for t in &texts.1 {
        text.extend_from_slice(t.as_bytes());
        offsets.push(u32::try_from(text.len()).context("too many names")?);
    }
    let mut w = ContainerWriter::create(path, FileKind::Features)?;
    w.section(META, &serde_json::to_vec(&meta)?)?;
    fn column<T>(e: &[Entry], f: impl Fn(&Entry) -> T) -> Vec<T> {
        e.iter().map(f).collect()
    }
    w.array(IDS, &column(&entries, |e| e.id.0))?;
    w.array(AT, &column(&entries, |e| [e.at.x, e.at.y]))?;
    w.array(KIND, &column(&entries, |e| e.kind))?;
    w.array(TWIN, &column(&entries, |e| e.twin))?;
    w.array(NAME, &column(&entries, |e| e.name))?;
    w.array(EXTENT, &column(&entries, |e| e.extent))?;
    w.array(
        EXTENTS,
        &extents.iter().map(|e| e.bounds).collect::<Vec<_>>(),
    )?;
    let shapes: Vec<[u32; 2]> = extents
        .iter()
        .map(|e| [e.block, u32::from(e.class.0)])
        .collect();
    w.array(SHAPES, &shapes)?;
    w.array(ROUGH_AT, &rough_at)?;
    w.raw(ROUGH, &rough)?;
    w.array(TEXT_AT, &offsets)?;
    w.raw(TEXT, &text)?;
    w.finish()?;
    Ok(())
}

/// A park with a name is an area and a point with one id. The point is what
/// is shown; it gets the shape of the area, and the area knows about it.
fn join_twins(entries: &mut [Entry]) {
    entries.sort_unstable_by_key(|e| (e.id, e.class.layer() != Some(Layer::Poi)));
    for same in entries.chunk_by_mut(|a, b| a.id == b.id) {
        let Some((poi, areas)) = same.split_first_mut() else {
            continue;
        };
        if poi.class.layer() != Some(Layer::Poi) {
            continue;
        }
        for a in areas {
            a.twin = poi.class.0;
            if poi.extent == NONE {
                poi.extent = a.extent;
            }
        }
    }
}

/// The same place drawn twice in OSM: a node inside an area of the same class
/// and name. The area stays.
fn drop_repeated(entries: &mut Vec<Entry>) {
    let poi = |e: &Entry| e.name != 0 && e.class.layer() == Some(Layer::Poi);
    let mut areas: HashMap<(Class, u32), Vec<WorldPoint>> = HashMap::new();
    for e in entries.iter().filter(|e| poi(e)) {
        if matches!(e.id.kind(), SourceKind::Way | SourceKind::Relation) {
            areas.entry((e.class, e.name)).or_default().push(e.at);
        }
    }
    entries.retain(|e| {
        let repeated = poi(e)
            && e.id.kind() == SourceKind::Node
            && areas
                .get(&(e.class, e.name))
                .is_some_and(|a| a.iter().any(|p| metres(*p, e.at) <= SAME_PLACE_METRES));
        !repeated
    });
}

pub struct LayerIndex {
    file: Container,
    meta: Meta,
    /// Around every [`STEP`] objects of a class: first object, box.
    boxes: Vec<(Range<usize>, WorldBox)>,
    /// Range of `boxes` of each class.
    classes: Vec<(Class, Range<usize>)>,
    cache: Mutex<Cache>,
}

/// The columns, once per request.
pub struct Columns<'a> {
    pub ids: &'a [u64],
    pub at: &'a [[u32; 2]],
    pub kinds: &'a [u16],
    pub twins: &'a [u16],
    pub names: &'a [u32],
    extent: &'a [u32],
    extents: &'a [WorldBox],
    shapes: &'a [[u32; 2]],
    rough_at: &'a [u32],
    rough: &'a [u8],
    offsets: &'a [u32],
    text: &'a [u8],
}

impl Columns<'_> {
    fn record(&self, name: u32) -> &str {
        let i = name as usize;
        let range = self.offsets[i] as usize..self.offsets[i + 1] as usize;
        std::str::from_utf8(&self.text[range]).unwrap_or("")
    }

    /// The name in a language (0 `kk`, 1 `ru`, 2 `en`), else the local one,
    /// else any.
    pub fn name(&self, name: u32, lang: usize) -> Option<&str> {
        let mut f = self.record(name).split(FIELD);
        let f: [&str; 4] = std::array::from_fn(|_| f.next().unwrap_or(""));
        [f[lang.min(2)], f[3], f[1], f[0], f[2]]
            .into_iter()
            .find(|n| !n.is_empty())
    }

    /// Which names have all these words, by number of the name.
    pub fn matching(&self, words: &[String]) -> Vec<bool> {
        (0..self.offsets.len() - 1)
            .map(|i| {
                let r = self.record(i as u32);
                let folded = r.rsplit(FIELD).next().unwrap_or("");
                folded
                    .lines()
                    .any(|l| words.iter().all(|w| l.contains(w.as_str())))
            })
            .collect()
    }

    /// The box of a line or an area.
    pub fn extent(&self, i: usize) -> Option<&WorldBox> {
        self.extents.get(self.extent[i] as usize)
    }
}

/// Blocks of the feature file, only what can be a shape, oldest first.
#[derive(Default)]
struct Cache {
    blocks: HashMap<u32, Arc<Vec<Feature>>>,
    order: VecDeque<(u32, usize)>,
    bytes: usize,
}

impl LayerIndex {
    pub fn open_or_build(path: &Path, file: &FeatureFile) -> anyhow::Result<Self> {
        // A damaged index, or one of another version, is simply built again.
        if let Ok(i) = Self::open(path, file.block_count()?) {
            return Ok(i);
        }
        let start = std::time::Instant::now();
        build(path, file)?;
        let i = Self::open(path, file.block_count()?)?;
        tracing::info!(
            objects = i.file.array::<u64>(IDS)?.len(),
            bytes = std::fs::metadata(path)?.len(),
            seconds = start.elapsed().as_secs_f32(),
            "layer index built"
        );
        Ok(i)
    }

    fn open(path: &Path, block_count: usize) -> anyhow::Result<Self> {
        let file = Container::open(path, FileKind::Features)?;
        file.verify()?;
        let meta: Meta = serde_json::from_slice(&file.section(META)?)?;
        ensure!(meta.schema == SCHEMA, "the index is of another version");
        let mut this = Self {
            file,
            meta,
            boxes: Vec::new(),
            classes: Vec::new(),
            cache: Mutex::default(),
        };
        let c = this.columns()?;
        let n = c.ids.len();
        // Offsets of parts that cover the whole text.
        let covers = |at: &[u32], text: &[u8]| {
            at.is_sorted() && at.last().is_some_and(|e| *e as usize == text.len())
        };
        let below = |v: &[u32], max: usize| v.iter().all(|i| (*i as usize) < max);
        ensure!(
            [c.at.len(), c.kinds.len(), c.twins.len()] == [n; 3]
                && [c.names.len(), c.extent.len()] == [n; 2]
                && c.extents.len() == c.shapes.len()
                && c.extent
                    .iter()
                    .all(|e| *e == NONE || (*e as usize) < c.extents.len())
                && c.shapes.iter().all(|s| (s[0] as usize) < block_count)
                && c.kinds
                    .iter()
                    .all(|k| usize::from(*k) < this.meta.kinds.len())
                && c.offsets.len() > 1
                && below(c.names, c.offsets.len() - 1)
                && covers(c.offsets, c.text)
                && c.rough_at.len() == c.extents.len() + 1
                && covers(c.rough_at, c.rough),
            "the index does not fit its file"
        );
        let (mut boxes, mut classes) = (Vec::new(), Vec::new());
        for (i, (class, start)) in this.meta.classes.iter().enumerate() {
            let end = this.meta.classes.get(i + 1).map_or(n, |c| c.1 as usize);
            let (start, first) = (*start as usize, boxes.len());
            ensure!(start < end && end <= n, "the classes are out of order");
            for from in (start..end).step_by(STEP) {
                let range = from..(from + STEP).min(end);
                let mut b = [u32::MAX, u32::MAX, 0, 0];
                for i in range.clone() {
                    let [x, y] = c.at[i];
                    grow(&mut b, &[x, y, x, y]);
                    if let Some(e) = c.extent(i) {
                        grow(&mut b, e);
                    }
                }
                boxes.push((range, b));
            }
            classes.push((Class(*class), first..boxes.len()));
        }
        (this.boxes, this.classes) = (boxes, classes);
        Ok(this)
    }

    pub fn columns(&self) -> geoformat::Result<Columns<'_>> {
        let f = &self.file;
        Ok(Columns {
            ids: f.array(IDS)?,
            at: f.array(AT)?,
            kinds: f.array(KIND)?,
            twins: f.array(TWIN)?,
            names: f.array(NAME)?,
            extent: f.array(EXTENT)?,
            extents: f.array(EXTENTS)?,
            shapes: f.array(SHAPES)?,
            rough_at: f.array(ROUGH_AT)?,
            rough: f.raw(ROUGH)?,
            offsets: f.array(TEXT_AT)?,
            text: f.raw(TEXT)?,
        })
    }

    pub fn kinds(&self) -> &[String] {
        &self.meta.kinds
    }

    /// Sources other than OSM that have objects of these classes.
    pub fn sources(&self, has: impl Fn(Class) -> bool) -> impl Iterator<Item = &str> {
        let list = self.meta.sources.iter();
        list.filter(move |(_, c)| c.iter().any(|c| has(Class(*c))))
            .map(|(s, _)| s.as_str())
    }

    pub fn class_of(&self, object: usize) -> Option<Class> {
        let starts = &self.meta.classes;
        let n = starts.partition_point(|c| c.1 as usize <= object);
        starts.get(n.checked_sub(1)?).map(|c| Class(c.0))
    }

    /// Runs of objects of a class that may be in the window.
    pub fn runs(
        &self,
        class: Class,
        window: Option<WorldBox>,
    ) -> impl Iterator<Item = Range<usize>> {
        let found = self.classes.binary_search_by_key(&class, |c| c.0);
        let boxes = found.map_or(0..0, |i| self.classes[i].1.clone());
        self.boxes[boxes]
            .iter()
            .filter(move |(_, b)| window.is_none_or(|w| intersects(b, &w)))
            .map(|(r, _)| r.clone())
    }

    /// Calls `f` with the number in `wanted` and the geometry of that object; stops when it returns `false`.
    pub fn shapes(
        &self,
        file: &FeatureFile,
        wanted: &[usize],
        zoom: u32,
        mut f: impl FnMut(usize, &Geometry) -> bool,
    ) -> geoformat::Result<()> {
        let c = self.columns()?;
        if zoom <= OVERVIEW_ZOOM {
            for (n, i) in wanted.iter().enumerate() {
                let e = c.extent[*i] as usize;
                if e < c.extents.len() {
                    let part = c.rough_at[e] as usize..c.rough_at[e + 1] as usize;
                    if !part.is_empty() && !f(n, &read_rough(&c.rough[part])?) {
                        break;
                    }
                }
            }
            return Ok(());
        }
        // Neighbours are in one block; the order of `wanted` decides who goes
        // first when there is not room for all.
        let mut held: HashMap<u32, Arc<Vec<Feature>>> = HashMap::new();
        for (n, i) in wanted.iter().enumerate() {
            let Some([block, class]) = c.shapes.get(c.extent[*i] as usize).copied() else {
                continue;
            };
            let features = match held.get(&block) {
                Some(b) => b.clone(),
                None => {
                    let b = self.block(file, block)?;
                    held.insert(block, b.clone());
                    b
                }
            };
            // Sorted by id in `block`.
            let id = c.ids[*i];
            let from = features.partition_point(|f| f.id.0 < id);
            let found = features[from..]
                .iter()
                .take_while(|f| f.id.0 == id)
                .find(|f| u32::from(f.class.0) == class);
            if let Some(feature) = found
                && !f(n, &feature.geometry)
            {
                break;
            }
        }
        Ok(())
    }

    fn block(&self, file: &FeatureFile, n: u32) -> geoformat::Result<Arc<Vec<Feature>>> {
        let lock = || self.cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(b) = lock().blocks.get(&n) {
            return Ok(b.clone());
        }
        let mut features = file.block(n as usize)?;
        features.retain(|f| drawn(f.class) && !matches!(f.geometry, Geometry::Points(_)));
        features.sort_unstable_by_key(|f| f.id);
        let mut bytes = 0;
        for f in &mut features {
            f.attrs = Attrs::default();
            f.geometry.for_each_coord(|_| bytes += 8);
            bytes += size_of::<Feature>();
        }
        let b = Arc::new(features);
        let mut c = lock();
        if c.blocks.insert(n, b.clone()).is_none() {
            c.order.push_back((n, bytes));
            c.bytes += bytes;
        }
        while c.bytes > CACHE_BYTES
            && let Some((old, bytes)) = c.order.pop_front()
        {
            c.blocks.remove(&old);
            c.bytes -= bytes;
        }
        Ok(b)
    }
}
