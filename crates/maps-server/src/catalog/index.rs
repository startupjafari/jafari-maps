//! The index behind the layers of the map: where every object that can be a
//! mark is, what it is and how it is called.
//!
//! Objects are ordered by class and then along the Hilbert curve; every
//! [`STEP`] of them share a box, which is what makes a window cheap. The file
//! knows classes and kinds but no layers, so a change of the table of layers
//! does not make it stale. The geometry of lines and areas is here simplified
//! for [`OVERVIEW_ZOOM`]; the exact one stays in the feature file, and the
//! index tells where: those of a town are in some dozens of blocks, which
//! [`Shapes`] keeps.
//!
//! Everything about an object lies in the order of the objects, so one window
//! is a few pieces of the file: when the system has dropped it from memory,
//! little is read from the disk.

use super::marks::{shows, simplify, stretch, tolerance};
use super::packed::{Column, pack};
use super::shapes::{Block, Shapes};
use super::table::{drawn, indexed};
use crate::features::position;
use anyhow::{Context, ensure};
use geocore::mercator::WorldPoint;
use geocore::varint::{Corrupt, Cursor, put, put_signed};
use geocore::{
    Attrs, BBox, Class, Coord, FeatureId, Geometry, Layer, Polygon, SourceKind, hilbert,
};
use geoformat::features::FeatureFile;
use geoformat::{Container, ContainerWriter, FileKind};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashMap};
use std::ops::Range;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, LazyLock};

/// 2: exact geometry is in the index. 3: boxes, shapes and names lie in the
/// order of the objects. 4: numbers are packed, exact geometry is not here.
const SCHEMA: u32 = 4;
const META: [u8; 4] = *b"LMET";
const IDS: [u8; 4] = *b"LIDS";
const AT: [[u8; 4]; 2] = [*b"LATX", *b"LATY"];
const KIND: [u8; 4] = *b"LKND";
const TWIN: [u8; 4] = *b"LTWN";
const NAME: [u8; 4] = *b"LNAM";
const EXTENT: [u8; 4] = *b"LEXT";
/// West and north of a box, its width and height.
const EXTENTS: [[u8; 4]; 4] = [*b"LEXW", *b"LEXN", *b"LEXX", *b"LEXY"];
/// Block of the feature file with the exact shape, and its number there.
const EXACT: [[u8; 4]; 2] = [*b"LGEB", *b"LGEN"];
const ROUGH_AT: [u8; 4] = *b"LOVO";
const ROUGH: [u8; 4] = *b"LOVG";
const TEXT_AT: [u8; 4] = *b"LTXO";
const TEXT: [u8; 4] = *b"LTXT";

/// Up to this zoom shapes come from the simplified copy.
const OVERVIEW_ZOOM: u32 = 11;
/// Objects under one box.
const STEP: usize = 64;
const NONE: u32 = u32::MAX;
/// Shapes read from blocks between two questions whether they are enough.
const BATCH: usize = 400;
/// Blocks with shapes, of all maps together.
static SHAPES: LazyLock<Shapes> = LazyLock::new(|| Shapes::new(128 << 20));
/// Parts of the file closer than this are read from the disk as one.
const GAP: usize = 32 << 10;
/// Between the names of a record; removed from the names themselves.
const FIELD: char = '\u{1f}';
/// A place mapped as a node and again as an area, not farther than this.
const SAME_PLACE_METRES: f64 = 150.0;
/// Ranges in order of their starts, those with less than `gap` between them
/// made one.
fn joined(parts: impl IntoIterator<Item = Range<usize>>, gap: usize) -> Vec<Range<usize>> {
    let mut out: Vec<Range<usize>> = Vec::new();
    for r in parts {
        match out.last_mut() {
            Some(l) if l.start <= r.start && r.start <= l.end.saturating_add(gap) => {
                l.end = l.end.max(r.end);
            }
            _ => out.push(r),
        }
    }
    out
}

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

/// Appends the geometry as the overview shows it.
fn write_rough(g: &Geometry, out: &mut Vec<u8>) {
    let b = g.bbox();
    let (t, k) = (tolerance(OVERVIEW_ZOOM), stretch(b.center().lat_deg()));
    let rough = |l: &[Coord]| -> Cow<[Coord]> { simplify(l, t, k).into() };
    match g {
        Geometry::Points(_) => {}
        Geometry::Lines(l) => {
            let l = l.iter().map(|l| rough(l)).filter(|l| l.len() >= 2);
            write_shape(false, std::iter::once(l.collect()), out);
        }
        Geometry::Polygons(p) => {
            let rings = |p: &Polygon| -> Vec<_> {
                let all = std::iter::once(&p.outer).chain(&p.holes);
                let mut all = all.map(|r| rough(r)).peekable();
                // Without its outer ring the holes of an area mean nothing.
                if all.peek().is_none_or(|r| r.len() < 3) {
                    return Vec::new();
                }
                all.filter(|r| r.len() >= 3).collect()
            };
            let p: Vec<_> = p.iter().map(rings).filter(|p| !p.is_empty()).collect();
            write_shape(true, p.into_iter(), out);
        }
    }
}

/// 0 and the lines, or 1, how many polygons and the rings of each; points
/// are differences from the last one.
fn write_shape<'a>(
    area: bool,
    lists: impl ExactSizeIterator<Item = Vec<Cow<'a, [Coord]>>>,
    out: &mut Vec<u8>,
) {
    put(out, area.into());
    if area {
        put(out, lists.len() as u64);
    }
    let mut last = Coord::default();
    for lines in lists {
        put(out, lines.len() as u64);
        for l in lines {
            put(out, l.len() as u64);
            for &c in &*l {
                put_signed(out, i64::from(c.lon) - i64::from(last.lon));
                put_signed(out, i64::from(c.lat) - i64::from(last.lat));
                last = c;
            }
        }
    }
}

fn read_shape(data: &[u8]) -> Result<Geometry, Corrupt> {
    let mut c = Cursor::new(data);
    let (mut lon, mut lat) = (0i64, 0i64);
    let mut lists = |c: &mut Cursor| -> Result<Vec<Vec<Coord>>, Corrupt> {
        let mut out = Vec::new();
        for _ in 0..c.count()? {
            let n = c.count()?;
            // A point takes two bytes at least.
            let mut line = Vec::with_capacity(n.min(c.remaining() / 2));
            for _ in 0..n {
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
    let (mut entries, mut extents) = (Vec::<Entry>::new(), Vec::<WorldBox>::new());
    let (mut rough, mut rough_at) = (Vec::new(), vec![0u32]);
    let mut exact = Vec::<(u32, u32)>::new();
    for block in 0..file.block_count()? {
        for (n, f) in (0..).zip(file.block(block)?) {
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
                let bounds = world_box(&f.geometry.bbox());
                extents.push(bounds);
                // What is smaller is only a mark there.
                if shows(&bounds, OVERVIEW_ZOOM) {
                    write_rough(&f.geometry, &mut rough);
                }
                exact.push((u32::try_from(block)?, n));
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

    let mut w = ContainerWriter::create(path, FileKind::Features)?;
    let shapes = renumber(entries.iter_mut().map(|e| &mut e.extent), extents.len());
    let extents: Vec<WorldBox> = shapes.iter().map(|i| extents[*i as usize]).collect();
    let exact: Vec<(u32, u32)> = shapes.iter().map(|i| exact[*i as usize]).collect();
    let (all, mut at) = (std::mem::take(&mut rough), vec![0u32]);
    for i in &shapes {
        let i = *i as usize;
        rough.extend_from_slice(&all[rough_at[i] as usize..rough_at[i + 1] as usize]);
        at.push(u32::try_from(rough.len()).context("too much geometry")?);
    }
    (rough_at, _) = (at, all);
    // The text without a name stays the first.
    let mut unnamed = 0;
    let numbers = std::iter::once(&mut unnamed).chain(entries.iter_mut().map(|e| &mut e.name));
    let texts: Vec<&str> = renumber(numbers, texts.1.len())
        .iter()
        .map(|i| texts.1[*i as usize].as_str())
        .collect();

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
    for t in texts {
        text.extend_from_slice(t.as_bytes());
        offsets.push(u32::try_from(text.len()).context("too many names")?);
    }
    w.section(META, &serde_json::to_vec(&meta)?)?;
    let mut column =
        |tag, values: &mut dyn ExactSizeIterator<Item = u64>| w.raw(tag, &pack(values));
    let e = &entries;
    // The kind is in the upper bits of an id: next to the number it makes no
    // difference to its neighbours.
    column(IDS, &mut e.iter().map(|e| e.id.0.rotate_left(2)))?;
    column(AT[0], &mut e.iter().map(|e| e.at.x.into()))?;
    column(AT[1], &mut e.iter().map(|e| e.at.y.into()))?;
    column(KIND, &mut e.iter().map(|e| e.kind.into()))?;
    column(TWIN, &mut e.iter().map(|e| e.twin.into()))?;
    column(NAME, &mut e.iter().map(|e| e.name.into()))?;
    // 0: it has none.
    column(
        EXTENT,
        &mut e.iter().map(|e| e.extent.wrapping_add(1).into()),
    )?;
    let boxes = &extents;
    column(EXTENTS[0], &mut boxes.iter().map(|b| b[0].into()))?;
    column(EXTENTS[1], &mut boxes.iter().map(|b| b[1].into()))?;
    column(
        EXTENTS[2],
        &mut boxes.iter().map(|b| b[2].wrapping_sub(b[0]).into()),
    )?;
    column(
        EXTENTS[3],
        &mut boxes.iter().map(|b| b[3].wrapping_sub(b[1]).into()),
    )?;
    column(EXACT[0], &mut exact.iter().map(|e| e.0.into()))?;
    column(EXACT[1], &mut exact.iter().map(|e| e.1.into()))?;
    column(ROUGH_AT, &mut rough_at.iter().map(|v| (*v).into()))?;
    column(TEXT_AT, &mut offsets.iter().map(|v| (*v).into()))?;
    w.raw(ROUGH, &rough)?;
    w.raw(TEXT, &text)?;
    w.finish()?;
    Ok(())
}

/// Gives numbers in the order of the first use and returns the old ones in that
/// order; [`NONE`] stays, and what nobody uses is gone.
fn renumber<'a>(used: impl Iterator<Item = &'a mut u32>, count: usize) -> Vec<u32> {
    let mut new = vec![NONE; count];
    let mut old = Vec::new();
    for n in used {
        let Some(to) = new.get_mut(*n as usize) else {
            continue;
        };
        if *to == NONE {
            *to = old.len() as u32;
            old.push(*n);
        }
        *n = *to;
    }
    old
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
    features: Arc<FeatureFile>,
    /// Tells its blocks in [`SHAPES`] from those of others.
    number: u64,
    meta: Meta,
    /// Around every [`STEP`] objects of a class: first object, box.
    boxes: Vec<(Range<usize>, WorldBox)>,
    /// Range of `boxes` of each class.
    classes: Vec<(Class, Range<usize>)>,
}

/// The columns, once per request.
pub struct Columns<'a> {
    ids: Column<'a>,
    at: [Column<'a>; 2],
    kinds: Column<'a>,
    twins: Column<'a>,
    names: Column<'a>,
    extent: Column<'a>,
    extents: [Column<'a>; 4],
    exact: [Column<'a>; 2],
    rough_at: Column<'a>,
    rough: &'a [u8],
    offsets: Column<'a>,
    text: &'a [u8],
}

/// A part of `data` between two offsets of a column; empty if it is damaged.
fn between<'a>(data: &'a [u8], at: &Column, i: usize) -> &'a [u8] {
    let r = at.get(i) as usize..at.get(i + 1) as usize;
    data.get(r).unwrap_or(&[])
}

impl Columns<'_> {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn id(&self, i: usize) -> FeatureId {
        FeatureId(self.ids.get(i).rotate_right(2))
    }

    #[inline]
    pub fn at(&self, i: usize) -> WorldPoint {
        let [x, y] = self.at.map(|c| c.get(i) as u32);
        WorldPoint { x, y }
    }

    #[inline]
    pub fn kind(&self, i: usize) -> u16 {
        self.kinds.get(i) as u16
    }

    #[inline]
    pub fn twin(&self, i: usize) -> u16 {
        self.twins.get(i) as u16
    }

    /// Number of its name.
    #[inline]
    pub fn named(&self, i: usize) -> u32 {
        self.names.get(i) as u32
    }

    fn record(&self, name: u32) -> &str {
        std::str::from_utf8(between(self.text, &self.offsets, name as usize)).unwrap_or("")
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

    /// Number of its shape.
    #[inline]
    fn shape(&self, i: usize) -> Option<usize> {
        (self.extent.get(i) as usize).checked_sub(1)
    }

    fn extent_of(&self, shape: usize) -> WorldBox {
        let [w, n, x, y] = self.extents.map(|c| c.get(shape) as u32);
        [w, n, w.wrapping_add(x), n.wrapping_add(y)]
    }

    /// The box of a line or an area.
    pub fn extent(&self, i: usize) -> Option<WorldBox> {
        self.shape(i).map(|e| self.extent_of(e))
    }

    fn rough(&self, shape: usize) -> Result<Option<Geometry>, Corrupt> {
        let part = between(self.rough, &self.rough_at, shape);
        (!part.is_empty()).then(|| read_shape(part)).transpose()
    }
}

impl LayerIndex {
    /// `sound`: this very file was read and found whole before.
    pub fn open_or_build(
        path: &Path,
        file: &Arc<FeatureFile>,
        sound: bool,
    ) -> anyhow::Result<Self> {
        // A damaged index, or one of another version, is simply built again.
        if let Ok(i) = Self::open(path, file, sound) {
            return Ok(i);
        }
        let start = std::time::Instant::now();
        build(path, file)?;
        let i = Self::open(path, file, false)?;
        tracing::info!(
            objects = i.columns()?.len(),
            bytes = std::fs::metadata(path)?.len(),
            seconds = start.elapsed().as_secs_f32(),
            "layer index built"
        );
        Ok(i)
    }

    fn open(path: &Path, features: &Arc<FeatureFile>, sound: bool) -> anyhow::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let file = Container::open(path, FileKind::Features)?;
        if !sound {
            file.verify()?;
        }
        let meta: Meta = serde_json::from_slice(&file.section(META)?)?;
        ensure!(meta.schema == SCHEMA, "the index is of another version");
        let mut this = Self {
            file,
            features: features.clone(),
            number: NEXT.fetch_add(1, Relaxed),
            meta,
            boxes: Vec::new(),
            classes: Vec::new(),
        };
        let c = this.columns()?;
        let n = c.len();
        // Offsets of parts that cover the whole text.
        let covers = |at: &Column, text: &[u8]| {
            at.iter().is_sorted() && at.iter().last() == Some(text.len() as u64)
        };
        let below = |v: &Column, max: usize| v.iter().all(|i| i < max as u64);
        let shapes = c.extents[0].len();
        ensure!(
            sound
                || [c.at[0], c.at[1], c.kinds, c.twins, c.names, c.extent]
                    .iter()
                    .all(|c| c.len() == n)
                    && (c.extents.iter().chain(&c.exact)).all(|c| c.len() == shapes)
                    && below(&c.extent, shapes + 1)
                    && below(&c.kinds, this.meta.kinds.len())
                    && c.offsets.len() > 1
                    && below(&c.names, c.offsets.len() - 1)
                    && covers(&c.offsets, c.text)
                    && c.rough_at.len() == shapes + 1
                    && covers(&c.rough_at, c.rough)
                    && below(&c.exact[0], features.block_count()?),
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
                    let WorldPoint { x, y } = c.at(i);
                    grow(&mut b, &[x, y, x, y]);
                    if let Some(e) = c.extent(i) {
                        grow(&mut b, &e);
                    }
                }
                boxes.push((range, b));
            }
            classes.push((Class(*class), first..boxes.len()));
        }
        (this.boxes, this.classes) = (boxes, classes);
        // Everything has been read once; what is dropped from memory later
        // comes back by the parts below, not by megabytes around each page.
        this.file.read_sparsely();
        Ok(this)
    }

    /// Asks for parts that are about to be read, in any order.
    fn ahead(&self, all: &[u8], mut parts: Vec<Range<usize>>) {
        parts.sort_unstable_by_key(|r| r.start);
        for r in joined(parts, GAP) {
            if let Some(part) = all.get(r) {
                self.file.fetch(part);
            }
        }
    }

    /// The same with the rows of columns; `runs` are in order.
    fn rows_ahead<'a>(
        &self,
        columns: impl IntoIterator<Item = &'a Column<'a>>,
        runs: &[Range<usize>],
    ) {
        for c in columns {
            for part in runs.iter().flat_map(|r| c.parts(r.clone())) {
                self.file.fetch(part);
            }
        }
    }

    /// Asks for what [`Self::runs`] of these classes will need.
    pub fn runs_ahead(
        &self,
        c: &Columns,
        classes: impl Iterator<Item = Class>,
        window: Option<WorldBox>,
        extents: bool,
    ) {
        let mut runs: Vec<_> = classes.flat_map(|k| self.runs(k, window)).collect();
        runs.sort_unstable_by_key(|r| r.start);
        let runs = joined(runs, GAP / size_of::<u64>());
        self.rows_ahead(c.at.iter().chain([&c.kinds, &c.twins, &c.names]), &runs);
        if extents {
            self.rows_ahead([&c.extent], &runs);
            let used = runs.into_iter().flatten().filter_map(|i| c.shape(i));
            let used = joined(used.map(|e| e..e + 1), GAP / size_of::<u64>());
            self.rows_ahead(&c.extents, &used);
        }
    }

    /// Asks for the ids and the names of these objects.
    pub fn names_ahead(&self, c: &Columns, objects: &[usize]) {
        let mut rows: Vec<_> = objects.iter().map(|i| *i..i + 1).collect();
        rows.sort_unstable_by_key(|r| r.start);
        self.rows_ahead([&c.ids, &c.names], &joined(rows, GAP / size_of::<u64>()));
        let text = objects.iter().map(|i| {
            let n = c.named(*i) as usize;
            c.offsets.get(n) as usize..c.offsets.get(n + 1) as usize
        });
        self.ahead(c.text, text.collect());
    }

    /// Asks for every name.
    pub fn text_ahead(&self, c: &Columns) {
        for part in c.offsets.parts(0..c.offsets.len()) {
            self.file.fetch(part);
        }
        self.file.fetch(c.text);
    }

    pub fn columns(&self) -> geoformat::Result<Columns<'_>> {
        let one = |tag| {
            let c = Column::new(self.file.raw(tag)?);
            c.ok_or(geoformat::Error::Invalid("a column of the index"))
        };
        Ok(Columns {
            ids: one(IDS)?,
            at: [one(AT[0])?, one(AT[1])?],
            kinds: one(KIND)?,
            twins: one(TWIN)?,
            names: one(NAME)?,
            extent: one(EXTENT)?,
            extents: [
                one(EXTENTS[0])?,
                one(EXTENTS[1])?,
                one(EXTENTS[2])?,
                one(EXTENTS[3])?,
            ],
            exact: [one(EXACT[0])?, one(EXACT[1])?],
            rough_at: one(ROUGH_AT)?,
            rough: self.file.raw(ROUGH)?,
            offsets: one(TEXT_AT)?,
            text: self.file.raw(TEXT)?,
        })
    }

    pub fn kinds(&self) -> &[String] {
        &self.meta.kinds
    }

    /// Sources other than OSM and the classes they have objects of.
    pub fn merged(&self) -> &[(String, Vec<u16>)] {
        &self.meta.sources
    }

    pub fn classes(&self) -> impl Iterator<Item = Class> {
        self.classes.iter().map(|c| c.0)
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

    /// Calls `f` with the number in `wanted` and the geometry of that object,
    /// in that order; stops when it returns `false`.
    pub fn shapes(
        &self,
        wanted: &[usize],
        zoom: u32,
        mut f: impl FnMut(usize, &Geometry) -> bool,
    ) -> geoformat::Result<()> {
        let c = self.columns()?;
        if zoom <= OVERVIEW_ZOOM {
            let used = || wanted.iter().filter_map(|i| c.shape(*i));
            let at = |e: usize| c.rough_at.get(e) as usize;
            self.ahead(c.rough, used().map(|e| at(e)..at(e + 1)).collect());
            for (n, i) in wanted.iter().enumerate() {
                if let Some(e) = c.shape(*i)
                    && let Some(g) = c.rough(e)?
                    && !f(n, &g)
                {
                    break;
                }
            }
            return Ok(());
        }
        for (k, part) in wanted.chunks(BATCH).enumerate() {
            let place = |i: &usize| {
                let e = c.shape(*i)?;
                Some((c.exact[0].get(e) as u32, c.exact[1].get(e) as usize))
            };
            let blocks: BTreeSet<u32> = part.iter().filter_map(place).map(|p| p.0).collect();
            let read = |n: u32| Ok((n, SHAPES.block(self.number, &self.features, n)?));
            let blocks: HashMap<u32, Arc<Block>> = (blocks.into_par_iter())
                .map(read)
                .collect::<geoformat::Result<_>>()?;
            for (n, i) in part.iter().enumerate() {
                let found = place(i).and_then(|(b, n)| blocks.get(&b)?.get(n)?.as_ref());
                if let Some(g) = found
                    && !f(k * BATCH + n, g)
                {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use geocore::Feature;
    use geoformat::features::{FeatureWriter, write_boxes};

    /// Rings and lines with nothing in them, holes, both ends of the world.
    fn shapes() -> Vec<Geometry> {
        let c = Coord::new;
        let ring = |x: i32, n: i32| -> Vec<Coord> {
            (0..n).map(|i| c(x + i * 7919 % 1000, i * i)).collect()
        };
        let polygon = |outer, holes| Polygon { outer, holes };
        vec![
            Geometry::Lines(vec![
                vec![
                    c(-1_800_000_000, -900_000_000),
                    c(1_800_000_000, 900_000_000),
                ],
                ring(5, 40),
            ]),
            Geometry::Polygons(vec![
                polygon(ring(0, 300), vec![ring(9, 4), vec![], ring(1, 1)]),
                polygon(ring(-70_000, 5), vec![]),
            ]),
            Geometry::Lines(vec![vec![c(1, 2), c(1, 2), c(3, 4)]]),
        ]
    }

    #[test]
    fn a_shape_comes_back_and_damage_is_an_error() {
        for g in shapes() {
            let mut b = Vec::new();
            match &g {
                Geometry::Lines(l) => {
                    let l = l.iter().map(|l| Cow::Borrowed(&l[..])).collect();
                    write_shape(false, std::iter::once(l), &mut b);
                }
                Geometry::Polygons(p) => {
                    let rings = |p: &Polygon| {
                        let all = std::iter::once(&p.outer).chain(&p.holes);
                        all.map(|r| Cow::Owned(r.clone())).collect()
                    };
                    write_shape(true, p.iter().map(rings), &mut b);
                }
                Geometry::Points(_) => unreachable!(),
            }
            assert_eq!(read_shape(&b).unwrap(), g);
            for i in 0..b.len() {
                assert!(read_shape(&b[..i]).is_err(), "{i}");
                for bit in 0..8 {
                    let mut bad = b.clone();
                    bad[i] ^= 1 << bit;
                    let _ = read_shape(&bad);
                }
            }
        }
    }

    #[test]
    fn near_parts_are_read_as_one() {
        let of = |gap| joined([0..4, 4..5, 7..9, 8..8, 20..21, 3..4], gap);
        assert_eq!(of(0), [0..5, 7..9, 20..21, 3..4]);
        assert_eq!(of(2), [0..9, 20..21, 3..4]);
        assert!(joined([], 5).is_empty());
    }

    #[test]
    fn numbers_follow_the_first_use() {
        let mut used = [4, NONE, 1, 4, 0, 1];
        assert_eq!(renumber(used.iter_mut(), 5), [4, 1, 0]);
        assert_eq!(used, [0, NONE, 1, 0, 2, 1]);
    }

    #[test]
    fn an_index_of_another_version_is_built_again() {
        let dir = tempfile::tempdir().unwrap();
        let line = |i: i32| (0..200).map(move |n| Coord::new(n * 1_000_003 % 90_000_000, i + n));
        let features: Vec<Feature> = (0..2000)
            .map(|i| Feature {
                id: FeatureId::new(SourceKind::Way, i),
                class: Class::RIVER,
                geometry: Geometry::Lines(vec![line(i as i32).collect()]),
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
        let file = Arc::new(FeatureFile::open(&path).unwrap());

        // What the version before began with.
        let at = dir.path().join("old.idx");
        let mut w = ContainerWriter::create(&at, FileKind::Features).unwrap();
        let old = br#"{"schema":1,"kinds":[""],"classes":[],"sources":[]}"#;
        w.section(META, old).unwrap();
        w.finish().unwrap();
        assert!(LayerIndex::open(&at, &file, false).is_err());

        let index = LayerIndex::open_or_build(&at, &file, false).unwrap();
        let c = index.columns().unwrap();
        let all: Vec<usize> = (0..c.len()).collect();
        assert_eq!(all.len(), features.len());
        let mut seen = 0;
        index
            .shapes(&all, OVERVIEW_ZOOM + 1, |n, g| {
                let id = c.id(n).source_id() as usize;
                assert_eq!(*g, features[id].geometry);
                seen += 1;
                true
            })
            .unwrap();
        assert_eq!(seen, features.len());
        // Neighbours of one class lie together in the file.
        assert!(c.extent.iter().is_sorted() && c.shape(0) == Some(0));
        let made = std::fs::metadata(&at).unwrap().modified().unwrap();
        LayerIndex::open_or_build(&at, &file, false).unwrap();
        let now = std::fs::metadata(&at).unwrap().modified().unwrap();
        assert_eq!(made, now, "a good index is kept");
    }
}
