//! `features.jgf` to `tiles.jgf`.
//!
//! Every object is simplified for each zoom from the highest down, cut into
//! tiles and sent to an external sort by tile. Then tiles are put together
//! one group at a time, so memory depends on the largest tile, not on the map.

use crate::clip::{self, Range};
use crate::extsort::{Record, Sorter, Writer};
use crate::simplify::{self, Vertex, World, grid};
use crate::topology::{self, Survey};
use crate::{Progress, Stats, ZoomStats, add, clean, rings};
use anyhow::{Context, Result, ensure};
use geocore::{
    Attrs, BBox, Class, Coord, Feature, Geometry, Layer, Polygon, SourceKind, TileId, WorldPoint,
    geodesy, hilbert,
};
use geoformat::features::FeatureFile;
use geoformat::tile::{self, BUFFER, EXTENT, Tile, TileFeature, TileGeom, TileLayer, Value, keys};
use geoformat::{BlobWriter, ContainerWriter, FileKind};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Highest zoom that shows the whole world; above it tiles exist only
/// around the data.
pub const WORLD_ZOOMS: u8 = 5;
/// Highest zoom of the borders and cities of the overview: they are too
/// coarse to be shown up close.
const OVERVIEW_ZOOMS: u8 = 9;

#[derive(Clone, Debug)]
pub struct TileOptions {
    pub max_zoom: u8,
    /// Overview of the rest of the world, made by [`crate::world::build`].
    pub world: Option<PathBuf>,
    /// JSON kept in the file.
    pub meta: String,
    /// Leave out tiles below one of open sea, see [`Tile::is_open_sea`]: for
    /// parts of the world map, where the reader fills them in.
    pub sparse_sea: bool,
    /// Make tiles of the whole world at every zoom, not only around the data.
    pub everywhere: bool,
}

impl Default for TileOptions {
    fn default() -> Self {
        Self {
            max_zoom: 14,
            world: None,
            meta: "{}".into(),
            sparse_sea: false,
            everywhere: false,
        }
    }
}

pub fn build_tiles(
    features: &Path,
    out: &Path,
    opts: &TileOptions,
    progress: Progress,
) -> Result<Stats> {
    build(features, out, opts, LARGE_MAP, progress)
}

fn build(
    features: &Path,
    out: &Path,
    opts: &TileOptions,
    large: u64,
    progress: Progress,
) -> Result<Stats> {
    ensure!(
        (WORLD_ZOOMS..=16).contains(&opts.max_zoom),
        "max_zoom must be between {WORLD_ZOOMS} and 16"
    );
    let start = std::time::Instant::now();
    let dir = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let file =
        FeatureFile::open(features).with_context(|| format!("reading {}", features.display()))?;
    progress("survey", 0.0);
    let survey = topology::survey(&file, dir)?;
    let stats = Mutex::new(Stats::default());
    let mut target = ContainerWriter::create(out, FileKind::Tiles)?;
    target.section(geoformat::features::TAG_META, opts.meta.as_bytes())?;
    let mut writer = TileWriter {
        blobs: target.blobs(tile::BLOBS)?,
        zooms: BTreeMap::new(),
        sea: opts.sparse_sea.then(Sea::default),
    };
    let passes = passes(std::fs::metadata(features)?.len() >= large, opts.max_zoom);
    let share = 0.9 / passes.len() as f32;
    for (i, zooms) in passes.into_iter().enumerate() {
        let from = 0.1 + share * i as f32;
        let progress = |step: &str, f: f32| progress(step, from + share * f);
        let bbox = if opts.everywhere {
            BBox::EMPTY
        } else {
            survey.bbox
        };
        let cutter = Cutter::new(&survey, &bbox, opts.max_zoom, zooms);
        let sorter = cut(&file, opts, &cutter, dir, &progress)?;
        put_together(sorter, &cutter.zooms, &mut writer, &stats, &progress)?;
    }
    let TileWriter { blobs, zooms, .. } = writer;
    blobs.finish()?;
    target.finish()?;
    let mut stats = stats.into_inner().expect("no panics");
    stats.zooms = zooms.into_values().collect();
    stats.finish(out, start)?;
    progress("done", 1.0);
    Ok(stats)
}

/// Zooms that are cut and written together. Pieces of all zooms of a large
/// country would take many times the space of the result while they are
/// sorted; the two highest zooms are most of them.
fn passes(large: bool, max: u8) -> Vec<RangeInclusive<u8>> {
    let first = if large && max >= 3 { max - 2 } else { max };
    let alone = (first + 1..=max).map(|z| z..=z);
    std::iter::once(0..=first).chain(alone).collect()
}

/// Size of a feature file.
const LARGE_MAP: u64 = 300 << 20;

/// Cuts everything into tiles of the zooms of `cutter`.
fn cut(
    file: &FeatureFile,
    opts: &TileOptions,
    cutter: &Cutter,
    dir: &Path,
    progress: Progress,
) -> Result<Sorter> {
    let sorter = Sorter::new(dir, 48 << 20)?;
    progress("cutting", 0.0);
    let blocks = file.block_count()?;
    let done = std::sync::atomic::AtomicUsize::new(0);
    (0..blocks).into_par_iter().try_for_each(|i| {
        let list = file.block(i)?;
        sorter.with(|w| list.iter().for_each(|f| cutter.feature(f, false, w)))?;
        let n = done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        progress("cutting", 0.5 * n as f32 / blocks as f32);
        anyhow::Ok(())
    })?;
    cutter
        .survey
        .borders
        .par_chunks(256)
        .try_for_each(|b| sorter.with(|w| b.iter().for_each(|b| cutter.border(b, w))))?;
    if let Some(path) = &opts.world {
        let world =
            FeatureFile::open(path).with_context(|| format!("reading {}", path.display()))?;
        (0..world.block_count()?)
            .into_par_iter()
            .try_for_each(|i| {
                let list: Vec<Feature> = world
                    .block(i)?
                    .into_iter()
                    .filter_map(|f| cutter.uncovered(f))
                    .collect();
                sorter.with(|w| list.iter().for_each(|f| cutter.feature(f, true, w)))
            })?;
    }

    Ok(sorter)
}

struct TileWriter<'w> {
    blobs: BlobWriter<'w>,
    zooms: BTreeMap<u8, ZoomStats>,
    /// Kept only when tiles of open sea may be left out.
    sea: Option<Sea>,
}

/// Tiles of open sea at the last two zooms, by key in ascending order.
#[derive(Default)]
struct Sea {
    zoom: u8,
    above: Vec<u64>,
    here: Vec<u64>,
}

impl Sea {
    /// Notes a tile of open sea; tells whether the one above it is one too.
    fn add(&mut self, id: TileId) -> bool {
        if id.z != self.zoom {
            let here = std::mem::take(&mut self.here);
            self.above = if id.z == self.zoom + 1 { here } else { vec![] };
            self.zoom = id.z;
        }
        self.here.push(id.key());
        id.parent()
            .is_some_and(|p| self.above.binary_search(&p.key()).is_ok())
    }
}

/// Makes tiles of the sorted pieces and writes them.
fn put_together(
    sorter: Sorter,
    zooms: &RangeInclusive<u8>,
    writer: &mut TileWriter,
    stats: &Mutex<Stats>,
    progress: Progress,
) -> Result<()> {
    progress("tiles", 0.5);
    let mut merged = sorter.finish()?.peekable();
    let first_key = |z| TileId { z, x: 0, y: 0 }.key();
    let (first, end) = (first_key(*zooms.start()), first_key(zooms.end() + 1));
    while merged.peek().is_some() {
        let (mut batch, mut bytes) = (Vec::new(), 0);
        while bytes < 24 << 20
            && let Some(first) = merged.next()
        {
            let first = first?;
            let key = first.key[0];
            let mut group = vec![first];
            while let Some(r) = merged.next_if(|r| r.as_ref().map_or(true, |r| r.key[0] == key)) {
                group.push(r?);
            }
            bytes += group.iter().map(|r| r.data.len() + 64).sum::<usize>();
            batch.push((key, group));
        }
        let ready: Vec<_> = batch
            .into_par_iter()
            .map(|(key, group)| -> Result<_> {
                let id = TileId::from_key(key).context("tile key")?;
                let mut tile = assemble(id.z, group, stats)?;
                let sea = tile.is_open_sea();
                if sea {
                    // One shape for all, so that they are stored once.
                    tile = Tile::open_sea();
                }
                let blob = if tile.is_empty() {
                    None
                } else {
                    Some(tile.to_blob()?)
                };
                let n: usize = tile.layers.iter().map(|l| l.features.len()).sum();
                Ok((id, blob, n, sea))
            })
            .collect();
        for r in ready {
            let (id, blob, n, sea) = r?;
            let Some(blob) = blob else { continue };
            if sea && writer.sea.as_mut().is_some_and(|s| s.add(id)) {
                continue;
            }
            writer.blobs.push(id.key(), &blob)?;
            let s = writer.zooms.entry(id.z).or_insert_with(|| ZoomStats {
                zoom: id.z,
                ..Default::default()
            });
            s.tiles += 1;
            s.bytes += blob.len() as u64;
            s.features += n as u64;
            if blob.len() as u64 > s.max_bytes {
                s.max_bytes = blob.len() as u64;
                s.max_tile = format!("{}/{}/{}", id.z, id.x, id.y);
            }
            let part = (id.key() - first) as f32 / (end - first) as f32;
            progress("tiles", 0.5 + 0.5 * part);
        }
    }
    Ok(())
}

/// Whether a map of data in this box has a tile there, if there is anything to
/// draw. A tile beyond is not empty land: nobody has looked.
pub fn is_built(b: &BBox, t: TileId) -> bool {
    let r = region(b, t.z);
    let at = [i64::from(t.x), i64::from(t.y)];
    (0..2).all(|i| r.min[i] <= at[i] && at[i] < r.max[i])
}

/// Tiles to build at a zoom: the world first or for an empty box, then the data with a margin
/// that shrinks as the map gets closer.
fn region(b: &BBox, z: u8) -> Range {
    let n = 1i64 << z;
    if z <= WORLD_ZOOMS || b.is_empty() {
        return Range {
            min: [0, 0],
            max: [n, n],
        };
    }
    let m = if z < 10 { 50_000_000 } else { 2_000_000 };
    let at = |lon: i32, lat: i32| {
        let c = Coord::new(
            lon.clamp(-1_800_000_000, 1_800_000_000),
            lat.clamp(-850_000_000, 850_000_000),
        );
        TileId::containing(WorldPoint::from_coord(c), z)
    };
    let nw = at(b.min.lon.saturating_sub(m), b.max.lat.saturating_add(m));
    let se = at(b.max.lon.saturating_add(m), b.min.lat.saturating_sub(m));
    Range {
        min: [i64::from(nw.x), i64::from(nw.y)],
        max: [i64::from(se.x) + 1, i64::from(se.y) + 1],
    }
}

// ----------------------------------------------------------------- styling --

/// Twice the triangle area below which a point is not worth keeping. Tiles
/// are drawn at 8 units per pixel; the highest zoom is also magnified.
fn tolerance(z: u8, max: u8) -> u64 {
    if z == max { 8 } else { 48 }
}

/// Twice the smallest area worth showing.
pub(crate) fn min_area(class: Class, z: u8, max: u8) -> i64 {
    if z == max {
        return 16;
    }
    match class.layer() {
        Some(Layer::Building) => 2 * 200,
        Some(Layer::Water) => 2 * 256,
        _ => 2 * 600,
    }
}

/// First zoom of a feature, from its class and importance.
fn first_zoom(f: &Feature, survey: &Survey, max: u8) -> u8 {
    let base = f.class.info().map_or(max, |i| i.min_zoom);
    let named = f.attrs.get("name").is_some();
    let z = match f.class {
        Class::RIVER => match survey.rivers.get(&f.id).copied().unwrap_or(0.0) / 1000.0 {
            km if km > 700.0 => 5,
            km if km > 300.0 => 6,
            km if km > 120.0 => 7,
            km if km > 60.0 => 8,
            km if km > 25.0 => 9,
            km if km > 8.0 => 10,
            _ => 11,
        },
        Class::AIRPORT if f.attrs.get("iata").is_none() => 11,
        Class::TRAIN_STATION if f.attrs.get("kind") == Some("railway=halt") => 13,
        Class::PEAK if !named => 13,
        // Cities have it in the overview only.
        Class::COUNTRY | Class::CITY | Class::TOWN => f
            .attrs
            .get("min_zoom")
            .and_then(|v| v.parse().ok())
            // As early as the cities of the neighbours come from the overview.
            .or_else(|| {
                let first = f.attrs.get("capital") == Some("yes")
                    || population(&f.attrs).is_some_and(|p| p >= 500_000);
                (first && f.class == Class::CITY).then_some(3)
            })
            .unwrap_or(base),
        // Whoever writes the names of a body knows its size: `Body::name_zoom`.
        c if c.is_landform() => f
            .attrs
            .get("min_zoom")
            .and_then(|v| v.parse().ok())
            .unwrap_or(base),
        // Lakes appear when large enough, whatever the zoom.
        Class::LAKE | Class::RESERVOIR => 2,
        _ => base,
    };
    z.min(max)
}

fn names(a: &Attrs, out: &mut Vec<(String, Value)>) {
    let main = a.get("name").or_else(|| {
        ["kk", "ru", "en"]
            .iter()
            .find_map(|l| a.get(&format!("name:{l}")))
    });
    let Some(main) = main else { return };
    out.push(("name".into(), Value::Str(main.into())));
    for l in ["kk", "ru", "en"] {
        let key = format!("name:{l}");
        // The reader falls back to `name`, so equal ones add nothing.
        if let Some(v) = a.get(&key).filter(|v| *v != main) {
            out.push((key, Value::Str(v.into())));
        }
    }
}

fn number(s: &str) -> Option<f64> {
    let s = s.trim().replace(',', ".");
    let end = s
        .find(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
        .unwrap_or(s.len());
    let v: f64 = s[..end].parse().ok()?;
    match s[end..].trim() {
        "" | "m" | "м" => Some(v),
        "ft" | "'" => Some(v * 0.3048),
        _ => None,
    }
}

/// Population as an integer: sources write `1 601 490` and `1,601,490`.
fn population(a: &Attrs) -> Option<i64> {
    let digits: String = a
        .get("population")?
        .chars()
        .filter(|c| !matches!(c, ' ' | ',' | '\u{a0}'))
        .collect();
    digits
        .parse()
        .ok()
        .filter(|v| (0..2_000_000_000).contains(v))
}

/// Label priority of a place: its population, or a typical value of its kind
/// when the source has none. It orders labels and is not shown to people.
fn place_rank(f: &Feature) -> i64 {
    let typical = match f.class {
        Class::COUNTRY => 5_000_000,
        Class::REGION => 700_000,
        Class::DISTRICT => 40_000,
        Class::CITY => 50_000,
        Class::TOWN => 10_000,
        Class::VILLAGE => 1000,
        Class::SUBURB => 5000,
        Class::NEIGHBOURHOOD => 800,
        Class::HAMLET => 60,
        Class::PEAK => {
            return f.attrs.get("ele").and_then(number).map_or(0, |e| e as i64);
        }
        _ => 10,
    };
    population(&f.attrs).unwrap_or(typical)
}

/// Priority of an organisation: kinds visible from afar first, then those
/// that are better described.
fn poi_rank(f: &Feature) -> i64 {
    let zoom = f.class.info().map_or(17, |i| i.min_zoom);
    let has = |k: &str| i64::from(f.attrs.get(k).is_some());
    100 * (18 - i64::from(zoom.min(17)))
        + 40 * has("wikidata")
        + 20 * has("name")
        + 10 * has("website").max(has("contact:website"))
        + 10 * has("opening_hours")
        + 5 * has("brand")
}

const LEVEL_HEIGHT: f64 = 3.0;

fn building_attrs(a: &Attrs, out: &mut Vec<(String, Value)>) {
    let metres = |key: &str, levels: &str| {
        a.get(key)
            .and_then(number)
            .or_else(|| a.get(levels).and_then(number).map(|l| l * LEVEL_HEIGHT))
            .filter(|h| *h > 0.0 && *h < 1000.0)
            .map(|h| Value::Int((h * 10.0).round() as i64))
    };
    if let Some(h) = metres("height", "building:levels") {
        out.push((keys::HEIGHT.into(), h));
    }
    if let Some(h) = metres("min_height", "building:min_level") {
        out.push((keys::MIN_HEIGHT.into(), h));
    }
}

fn line_attrs(f: &Feature, z: u8, max: u8) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let a = &f.attrs;
    let on = |k: &str| a.get(k).is_some_and(|v| v != "no");
    let layer = f.class.layer();
    if layer == Some(Layer::Boundary) {
        for key in [keys::LEFT, keys::RIGHT] {
            if let Some(v) = a.get(key) {
                out.push((key.into(), Value::Str(v.into())));
            }
        }
        if on("disputed") {
            out.push((keys::DISPUTED.into(), Value::Int(1)));
        }
        return out;
    }
    if layer != Some(Layer::Rail) {
        let from = match (layer, f.class) {
            (Some(Layer::Waterway), Class::RIVER) => 8,
            (_, Class::MOTORWAY | Class::TRUNK | Class::PRIMARY) => 11,
            _ => 12,
        };
        if z >= from.min(max) {
            names(a, &mut out);
        }
        if let Some(r) = a.get("ref").filter(|_| layer != Some(Layer::Waterway)) {
            out.push((keys::REF.into(), Value::Str(r.into())));
        }
    }
    if z >= 12 {
        let (bridge, tunnel) = (on("bridge"), on("tunnel"));
        let level = a
            .get("layer")
            .and_then(|v| v.parse::<i64>().ok())
            .filter(|v| (-10..=10).contains(v))
            .unwrap_or(i64::from(bridge) - i64::from(tunnel));
        for (key, v) in [
            (keys::LEVEL, level),
            (keys::TUNNEL, i64::from(tunnel)),
            (keys::BRIDGE, i64::from(bridge)),
        ] {
            if v != 0 {
                out.push((key.into(), Value::Int(v)));
            }
        }
    }
    if z == max && layer == Some(Layer::Road) {
        let way = match a.get("oneway") {
            Some("yes" | "1" | "true") => 1,
            Some("-1" | "reverse") => -1,
            None if matches!(f.class, Class::MOTORWAY | Class::MOTORWAY_LINK) => 1,
            _ => 0,
        };
        if way != 0 {
            out.push((keys::ONEWAY.into(), Value::Int(way)));
        }
    }
    out
}

/// First zoom where a water has room for its name: a label needs 50 pixels.
fn label_zoom(km2: f64, at: Coord) -> u8 {
    // Side of the area in tile units at zoom 0.
    let side = km2.sqrt() / at.lat_deg().to_radians().cos().max(0.05) / 40_075.0 * 4096.0;
    (400.0 / side).log2().ceil().clamp(0.0, 30.0) as u8
}

fn point_attrs(f: &Feature) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    names(&f.attrs, &mut out);
    let rank = match f.class.layer() {
        Some(Layer::Place) if f.class.is_landform() => {
            let size = f.attrs.get(keys::DIAMETER).and_then(number);
            if let Some(d) = size {
                out.push((keys::DIAMETER.into(), Value::Int(d.round() as i64)));
            }
            // "Satellite Feature" in the gazetteer of the IAU.
            if f.attrs.get("kind") == Some("iau=SF") {
                out.push((keys::MINOR.into(), Value::Int(1)));
            }
            return out;
        }
        Some(Layer::Place) => place_rank(f),
        Some(Layer::Poi) => poi_rank(f),
        _ => {
            if let Some(n) = f.attrs.get("addr:housenumber") {
                out.push((keys::HOUSE.into(), Value::Str(n.into())));
            }
            return out;
        }
    };
    out.push((keys::RANK.into(), Value::Int(rank)));
    match f.attrs.get("capital") {
        Some("yes" | "2") => out.push((keys::CAPITAL.into(), Value::Int(1))),
        Some("3" | "4") => out.push((keys::CAPITAL.into(), Value::Int(2))),
        _ => {}
    }
    if matches!(f.class, Class::PEAK | Class::MOUNTAIN_PASS)
        && let Some(e) = f.attrs.get("ele").and_then(number)
    {
        out.push((keys::ELEVATION.into(), Value::Int(e.round() as i64)));
    }
    out
}

/// Drawing order of land classes, bottom first.
fn land_order(c: Class) -> u8 {
    const ORDER: [Class; 22] = [
        Class::LAND,
        Class::NATURE_RESERVE,
        Class::RESIDENTIAL,
        Class::FARMLAND,
        Class::MILITARY,
        Class::INDUSTRIAL,
        Class::COMMERCIAL,
        Class::EDUCATION,
        Class::HOSPITAL_AREA,
        Class::PARK,
        Class::GRASS,
        Class::SCRUB,
        Class::FOREST,
        Class::ROCK,
        Class::SAND,
        Class::GLACIER,
        Class::WETLAND,
        Class::CEMETERY,
        Class::GARDEN,
        Class::PITCH,
        Class::PARKING_AREA,
        Class::PEDESTRIAN_AREA,
    ];
    ORDER.iter().position(|o| *o == c).unwrap_or(ORDER.len()) as u8
}

// ----------------------------------------------------------------- cutting --

pub(crate) struct Cutter<'a> {
    max: u8,
    /// Only tiles of these are made.
    zooms: RangeInclusive<u8>,
    regions: Vec<Range>,
    survey: &'a Survey,
    /// Only this tile of them.
    only: Option<[i64; 2]>,
}

/// Rings of the polygons of an object at one zoom, in units of its grid.
pub(crate) type Rings = Vec<Vec<Vec<clip::P>>>;

fn world(c: Coord) -> World {
    let p = WorldPoint::from_coord(c);
    [i64::from(p.x), i64::from(p.y)]
}

fn put(w: &mut Writer, z: u8, at: [i64; 2], f: TileFeature) {
    let id = TileId {
        z,
        x: at[0] as u32,
        y: at[1] as u32,
    };
    let Some(layer) = f.class.layer() else { return };
    let key = [id.key(), f.id.0];
    let one = Tile {
        layers: vec![TileLayer {
            layer,
            features: vec![f],
        }],
    };
    w.push(key, &one.encode());
}

/// Grid units to units of one tile.
fn local(at: [i64; 2], part: &[clip::P]) -> Vec<[i32; 2]> {
    let o = at.map(|v| (v * i64::from(EXTENT)) as f64);
    let mut out: Vec<[i32; 2]> = part
        .iter()
        .map(|p| [(p[0] - o[0]).round() as i32, (p[1] - o[1]).round() as i32])
        .collect();
    out.dedup();
    out
}

fn float(p: World) -> clip::P {
    p.map(|v| v as f64)
}

impl<'a> Cutter<'a> {
    /// `bbox` is where tiles are made above [`WORLD_ZOOMS`].
    pub(crate) fn new(survey: &'a Survey, bbox: &BBox, max: u8, zooms: RangeInclusive<u8>) -> Self {
        Self {
            max,
            regions: (0..=max).map(|z| region(bbox, z)).collect(),
            survey,
            zooms,
            only: None,
        }
    }

    /// Makes one tile only: its pieces are those that it would get with all
    /// the others.
    pub(crate) fn only(mut self, t: TileId) -> Self {
        self.zooms = t.z..=t.z;
        self.only = Some([i64::from(t.x), i64::from(t.y)]);
        self
    }

    /// First zoom of a feature.
    pub(crate) fn first(&self, f: &Feature) -> u8 {
        first_zoom(f, self.survey, self.max)
    }

    /// `overview` marks features of the world file.
    pub(crate) fn feature(&self, f: &Feature, overview: bool, w: &mut Writer) {
        match &f.geometry {
            // A sea whose surface is part of the ocean has a name only.
            Geometry::Points(points) if f.class == Class::OCEAN => {
                let km2 = f.attrs.get("area").and_then(number).unwrap_or(0.0);
                let mut attrs = Vec::new();
                names(&f.attrs, &mut attrs);
                attrs.push((keys::RANK.into(), Value::Int((km2 * 100.0) as i64)));
                for &p in points.iter().filter(|_| attrs.len() > 1) {
                    let from = label_zoom(km2, p);
                    self.point(f, p, attrs.clone(), from, self.max, w);
                }
            }
            Geometry::Points(points) => {
                let from = first_zoom(f, self.survey, self.max);
                let to = match f.class {
                    _ if !overview => self.max,
                    Class::CITY | Class::TOWN => OVERVIEW_ZOOMS.min(self.max),
                    _ => WORLD_ZOOMS,
                };
                for &p in points {
                    self.point(f, p, point_attrs(f), from, to, w);
                }
            }
            // Drawn once, with all borders of the data: see `border`.
            Geometry::Lines(_) if !overview && topology::is_open_border(f) => {}
            Geometry::Lines(lines) => {
                let to = if overview { OVERVIEW_ZOOMS } else { self.max };
                self.lines(f, lines, to.min(self.max), w);
            }
            Geometry::Polygons(polys) => {
                if f.class.layer() != Some(Layer::Boundary) {
                    self.polygons(f, polys, w);
                }
            }
        }
    }

    fn point(
        &self,
        f: &Feature,
        p: Coord,
        attrs: Vec<(String, Value)>,
        from: u8,
        to: u8,
        w: &mut Writer,
    ) {
        for z in from.max(*self.zooms.start())..=to.min(*self.zooms.end()) {
            let g = grid(world(p), z);
            let e = i64::from(EXTENT);
            let at = g.map(|v| v.div_euclid(e));
            let r = &self.regions[z as usize];
            let outside = (0..2).any(|i| at[i] < r.min[i] || at[i] >= r.max[i]);
            if outside || self.only.is_some_and(|t| t != at) {
                continue;
            }
            let local = [0, 1].map(|i| (g[i] - at[i] * e) as i32);
            let t = TileFeature {
                id: f.id,
                class: f.class,
                geom: TileGeom::Point,
                parts: vec![vec![local]],
                attrs: attrs.clone(),
            };
            put(w, z, at, t);
        }
    }

    fn lines(&self, f: &Feature, lines: &[Vec<Coord>], to: u8, w: &mut Writer) {
        let from = first_zoom(f, self.survey, self.max);
        let mut lines: Vec<Vec<Vertex>> = lines.iter().map(|l| vertices(l, |_| false)).collect();
        for z in (from.max(*self.zooms.start())..=to).rev() {
            lines.iter_mut().for_each(|l| {
                simplify::line(l, z, tolerance(z, self.max));
            });
            if !self.zooms.contains(&z) {
                continue;
            }
            let attrs = line_attrs(f, z, self.max);
            let parts: Vec<Vec<clip::P>> = lines
                .iter()
                .filter(|l| l.len() >= 2)
                .map(|l| l.iter().map(|v| float(grid(v.at, z))).collect())
                .collect();
            let region = self.regions[z as usize];
            clip::split_for(self.only, parts, false, region, &mut |at, parts| {
                let parts: Vec<_> = parts
                    .iter()
                    .map(|p| local(at, p))
                    .filter(|p| p.len() >= 2)
                    .collect();
                if !parts.is_empty() {
                    let t = TileFeature {
                        id: f.id,
                        class: f.class,
                        geom: TileGeom::Line,
                        parts,
                        attrs: attrs.clone(),
                    };
                    put(w, z, at, t);
                }
            });
        }
    }

    fn border(&self, b: &topology::Border, w: &mut Writer) {
        let (f, line) = Self::border_feature(b);
        self.lines(&f, line, self.max, w);
    }

    /// What a piece of a border is drawn as.
    pub(crate) fn border_feature(b: &topology::Border) -> (Feature, &[Vec<Coord>]) {
        let class = match b.level {
            2 => Class::COUNTRY_BORDER,
            3 | 4 => Class::REGION_BORDER,
            _ => Class::DISTRICT_BORDER,
        };
        let f = Feature {
            id: b.id,
            class,
            geometry: Geometry::Lines(Vec::new()),
            attrs: Attrs::default(),
        };
        (f, std::slice::from_ref(&b.line))
    }

    pub(crate) fn border_lines(&self, f: &Feature, lines: &[Vec<Coord>], w: &mut Writer) {
        self.lines(f, lines, self.max, w);
    }

    fn polygons(&self, f: &Feature, polys: &[Polygon], w: &mut Writer) {
        self.area_label(f, polys, first_zoom(f, self.survey, self.max), w);
        self.shapes(f, polys, |z, rings| self.areas(f, z, &rings, w));
    }

    /// Polygons simplified for every zoom that is made, the highest first.
    pub(crate) fn shapes(&self, f: &Feature, polys: &[Polygon], mut done: impl FnMut(u8, Rings)) {
        let layer = f.class.layer();
        let from = first_zoom(f, self.survey, self.max);
        let shared = matches!(layer, Some(Layer::Land | Layer::Water));
        let fixed = |c: Coord| shared && self.survey.junctions.contains(c);
        let mut polys: Vec<Vec<Vec<Vertex>>> = polys
            .iter()
            .map(|p| {
                std::iter::once(&p.outer)
                    .chain(&p.holes)
                    .map(|r| vertices(r, fixed))
                    .collect()
            })
            .collect();
        for z in (from.max(*self.zooms.start())..=self.max).rev() {
            let least = min_area(f.class, z, self.max);
            // Pieces of the ocean adjoin each other: none may be left out.
            let whole = f.class == Class::OCEAN && f.id.kind() == SourceKind::Other;
            // Corners of buildings matter more than the odd byte.
            let tolerance = if layer == Some(Layer::Building) {
                if z == self.max { 2 } else { 24 }
            } else {
                tolerance(z, self.max)
            };
            for rings in &mut polys {
                rings
                    .iter_mut()
                    .for_each(|r| simplify::ring(r, z, tolerance));
                let size = |r: &Vec<Vertex>| {
                    let g: Vec<World> = r.iter().map(|v| grid(v.at, z)).collect();
                    if r.len() < 3 { 0 } else { area2(&g).abs() }
                };
                let big = |r: &Vec<Vertex>| size(r) >= least;
                if rings
                    .first()
                    .is_some_and(|r| big(r) || whole && size(r) > 0)
                {
                    let mut outer = true;
                    rings.retain(|r| std::mem::take(&mut outer) || big(r));
                } else {
                    rings.clear();
                }
            }
            polys.retain(|p| !p.is_empty());
            if polys.is_empty() {
                break;
            }
            if !self.zooms.contains(&z) {
                continue;
            }
            // The world goes on past the 180th meridian: without the buffer a
            // light line would be seen between its two edges.
            let side = f64::from(EXTENT) * f64::from(1u32 << z);
            let edge = |x: f64| match x {
                x if x <= 0.0 => Some(-f64::from(BUFFER)),
                x if x >= side => Some(side + f64::from(BUFFER)),
                _ => None,
            };
            let stretched = |r: &Vec<Vertex>| {
                let r: Vec<clip::P> = r.iter().map(|v| float(grid(v.at, z))).collect();
                clip::beyond(&r, 0, edge)
            };
            let one = |p: &Vec<Vec<Vertex>>| p.iter().map(stretched).collect();
            done(z, polys.iter().map(one).collect());
        }
    }

    /// Cuts what [`Cutter::shapes`] made.
    pub(crate) fn areas(&self, f: &Feature, z: u8, shapes: &Rings, w: &mut Writer) {
        let mut attrs = Vec::new();
        if f.class.layer() == Some(Layer::Building) && z == self.max {
            building_attrs(&f.attrs, &mut attrs);
            names(&f.attrs, &mut attrs);
            if let Some(n) = f.attrs.get("addr:housenumber") {
                attrs.push((keys::HOUSE.into(), Value::Str(n.into())));
            }
        }
        let region = self.regions[z as usize];
        for rings in shapes {
            clip::split_for(self.only, rings.clone(), true, region, &mut |at, parts| {
                let parts: Vec<_> = parts.iter().map(|p| local(at, p)).collect();
                let Some(parts) = clean::polygon(parts).filter(|p| !p.is_empty()) else {
                    return;
                };
                let t = TileFeature {
                    id: f.id,
                    class: f.class,
                    geom: TileGeom::Polygon,
                    parts,
                    attrs: attrs.clone(),
                };
                put(w, z, at, t);
            });
        }
    }

    /// A named water gets one label point in the water layer: a polygon cut
    /// into tiles has no place for a single name.
    pub(crate) fn area_label(&self, f: &Feature, polys: &[Polygon], from: u8, w: &mut Writer) {
        if f.class.layer() != Some(Layer::Water) || f.attrs.get("name").is_none() {
            return;
        }
        let Some(at) = rings::label_point(polys) else {
            return;
        };
        let km2: f64 = polys
            .iter()
            .map(|p| geodesy::ring_area(&p.outer))
            .sum::<f64>()
            / 1e6;
        let zoom = label_zoom(km2, at);
        if zoom > self.max + 2 {
            return;
        }
        let mut attrs = Vec::new();
        names(&f.attrs, &mut attrs);
        attrs.push((keys::RANK.into(), Value::Int((km2 * 100.0) as i64)));
        self.point(f, at, attrs, zoom.max(from).min(self.max), self.max, w);
    }

    /// The parts of an overview feature that the main source does not have.
    pub(crate) fn uncovered(&self, f: Feature) -> Option<Feature> {
        let known = |side: &str| {
            let name = f.attrs.get(side);
            name.is_some_and(|n| self.survey.countries.iter().any(|c| c == n))
        };
        if known("left") || known("right") {
            return None;
        }
        // A country's data has the settlements around it too.
        let own = f.attrs.get("wikidata");
        if own.is_some_and(|id| self.survey.settlements.contains(id)) {
            return None;
        }
        let covered = &self.survey.covered;
        let inside = |at: Coord| covered.iter().any(|c| rings::contains(&c.polygon, at));
        let geometry = match f.geometry {
            Geometry::Points(p) if p.iter().any(|&p| inside(p)) => return None,
            Geometry::Polygons(mut polys) => {
                // The same lake drawn twice may differ a lot, above all the
                // shrinking ones: look from both sides.
                polys.retain(|own| {
                    let area = geodesy::ring_area(&own.outer);
                    !rings::label_point(std::slice::from_ref(own)).is_some_and(inside)
                        && !covered.iter().any(|c| {
                            c.water && c.area > area / 10.0 && rings::contains(own, c.label)
                        })
                });
                if polys.is_empty() {
                    return None;
                }
                Geometry::Polygons(polys)
            }
            other => other,
        };
        Some(Feature { geometry, ..f })
    }
}

fn vertices(line: &[Coord], fixed: impl Fn(Coord) -> bool) -> Vec<Vertex> {
    line.iter()
        .map(|&c| Vertex {
            at: world(c),
            fixed: fixed(c),
        })
        .collect()
}

fn area2(ring: &[World]) -> i64 {
    let o = ring[0];
    (0..ring.len())
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            (a[0] - o[0]) * (b[1] - o[1]) - (b[0] - o[0]) * (a[1] - o[1])
        })
        .sum()
}

// ---------------------------------------------------------------- assembly --

pub(crate) fn assemble(z: u8, group: Vec<Record>, stats: &Mutex<Stats>) -> Result<Tile> {
    let mut layers: BTreeMap<u8, Vec<TileFeature>> = BTreeMap::new();
    for r in group {
        for l in Tile::decode(&r.data)?.layers {
            layers.entry(l.layer as u8).or_default().extend(l.features);
        }
    }
    let mut tile = Tile::default();
    for layer in Layer::ALL {
        let Some(list) = layers.remove(&(layer as u8)) else {
            continue;
        };
        let (lines, other): (Vec<_>, Vec<_>) =
            list.into_iter().partition(|f| f.geom == TileGeom::Line);
        let mut features = combine(other);
        features.extend(merge_lines(lines, z));
        order(layer, &mut features);
        if !features.is_empty() {
            tile.layers.push(TileLayer { layer, features });
        }
    }
    if z >= 14 {
        let mut counts: HashMap<Class, u64> = HashMap::new();
        for f in tile.layers.iter().flat_map(|l| &l.features) {
            *counts.entry(f.class).or_default() += 1;
        }
        let mut s = stats.lock().expect("no panics");
        for (c, n) in counts {
            add(&mut s.classes, c.info().map_or("unknown", |i| i.name), n);
        }
    }
    Ok(tile)
}

fn position(f: &TileFeature) -> u64 {
    let p = f.parts.first().and_then(|p| p.first()).copied();
    let [x, y] = p.unwrap_or_default().map(|v| (v + 1024).max(0) as u32);
    hilbert::encode(13, x, y)
}

/// Joins polygons of one class that say nothing about themselves.
fn combine(list: Vec<TileFeature>) -> Vec<TileFeature> {
    let mut out: Vec<TileFeature> = Vec::with_capacity(list.len());
    let mut plain: BTreeMap<Class, Vec<TileFeature>> = BTreeMap::new();
    for f in list {
        let single = f.class.layer() == Some(Layer::Building) && f.id.kind() != SourceKind::Other;
        if f.geom == TileGeom::Polygon && f.attrs.is_empty() && !single {
            plain.entry(f.class).or_default().push(f);
        } else {
            out.push(f);
        }
    }
    for (_, mut l) in plain {
        // Near ones together: smaller differences, better compression.
        l.sort_by_cached_key(|f| (position(f), f.id));
        let mut it = l.into_iter();
        if let Some(mut first) = it.next() {
            it.for_each(|f| first.parts.extend(f.parts));
            if first.class == Class::OCEAN {
                clean::join(&mut first.parts);
            }
            out.push(first);
        }
    }
    out
}

pub(crate) fn order(layer: Layer, list: &mut [TileFeature]) {
    list.sort_by_cached_key(|f| {
        let level = f.int(keys::LEVEL).unwrap_or(0);
        let rank = f.int(keys::RANK).unwrap_or(0);
        let first = match layer {
            Layer::Land => i64::from(land_order(f.class)),
            // Main roads above side roads, bridges above everything.
            Layer::Road => level * 1000 - i64::from(f.class.0 % 100),
            Layer::Rail | Layer::Waterway => level * 1000 - i64::from(f.class.0 % 100),
            Layer::Boundary => -i64::from(f.class.0),
            Layer::Water => i64::from(f.geom == TileGeom::Point),
            _ => 0,
        };
        (first, rank, position(f), f.id, f.class)
    });
}

/// Joins lines of one class and one set of attributes end to end, then makes
/// one feature of them.
fn merge_lines(list: Vec<TileFeature>, z: u8) -> Vec<TileFeature> {
    let mut groups: BTreeMap<(Class, String), TileFeature> = BTreeMap::new();
    for f in list {
        let key = (f.class, format!("{:?}", f.attrs));
        match groups.entry(key) {
            std::collections::btree_map::Entry::Vacant(e) => drop(e.insert(f)),
            std::collections::btree_map::Entry::Occupied(mut e) => {
                let g = e.get_mut();
                g.id = g.id.min(f.id);
                g.parts.extend(f.parts);
            }
        }
    }
    let mut out = Vec::with_capacity(groups.len());
    for mut f in groups.into_values() {
        let directed = f.int(keys::ONEWAY).is_some();
        let mut parts = std::mem::take(&mut f.parts);
        if z < 12 {
            parts = distinct_segments(&parts);
        }
        parts = join(parts, directed);
        for p in &mut parts {
            simplify::tile_line(p, if z >= 14 { 8 } else { 48 });
        }
        parts.retain(|p| p.len() >= 2);
        if z < 13 {
            drop_crumbs(&mut parts);
        }
        if !parts.is_empty() {
            parts.sort_unstable();
            f.parts = parts;
            out.push(f);
        }
    }
    out
}

/// At small scales both carriageways fall on the same points: keep each
/// segment once.
fn distinct_segments(parts: &[Vec<[i32; 2]>]) -> Vec<Vec<[i32; 2]>> {
    let mut all: Vec<_> = parts
        .iter()
        .flat_map(|p| p.windows(2))
        .map(|w| [w[0].min(w[1]), w[0].max(w[1])])
        .collect();
    all.sort_unstable();
    all.dedup();
    all.into_iter().map(|s| s.to_vec()).collect()
}

/// Removes lines shorter than a pixel that touch nothing. Short links stay:
/// without them roads would look torn.
fn drop_crumbs(parts: &mut Vec<Vec<[i32; 2]>>) {
    let mut ends: HashMap<[i32; 2], u32> = HashMap::new();
    for p in parts.iter() {
        for e in [p[0], p[p.len() - 1]] {
            *ends.entry(e).or_default() += 1;
        }
    }
    parts.retain(|p| {
        let b = p
            .iter()
            .fold([i32::MAX, i32::MAX, i32::MIN, i32::MIN], |b, p| {
                [
                    b[0].min(p[0]),
                    b[1].min(p[1]),
                    b[2].max(p[0]),
                    b[3].max(p[1]),
                ]
            });
        let (a, z) = (p[0], p[p.len() - 1]);
        (b[2] - b[0]).max(b[3] - b[1]) >= 8 || (a != z && (ends[&a] > 1 || ends[&z] > 1))
    });
}

type Line = Vec<[i32; 2]>;

/// Joins lines end to end. Where several meet, the straightest pairs go
/// through. A line that ends in its own start is left as a ring.
fn join(mut parts: Vec<Line>, directed: bool) -> Vec<Line> {
    parts.sort_unstable();
    parts.dedup();
    // An end is (line, is it the tail).
    let mut ends: BTreeMap<[i32; 2], Vec<(usize, bool)>> = BTreeMap::new();
    for (i, p) in parts.iter().enumerate() {
        ends.entry(p[0]).or_default().push((i, false));
        ends.entry(p[p.len() - 1]).or_default().push((i, true));
    }
    let direction = |(i, tail): (usize, bool)| {
        let p = &parts[i];
        let (a, b) = if tail {
            (p[p.len() - 1], p[p.len() - 2])
        } else {
            (p[0], p[1])
        };
        let d = [0, 1].map(|k| f64::from(b[k] - a[k]));
        let n = d[0].hypot(d[1]).max(1e-9);
        d.map(|v| v / n)
    };
    // For every end, the end it continues into.
    let mut next: Vec<[Option<(usize, bool)>; 2]> = vec![[None; 2]; parts.len()];
    for list in ends.values().filter(|l| l.len() > 1) {
        let mut pairs = Vec::new();
        // Busy points are rare crossings; do not let them go quadratic.
        for (k, &a) in list.iter().enumerate().take(16) {
            for &b in list[k + 1..].iter().take(16) {
                if directed && a.1 == b.1 {
                    continue; // one-way lines join head to tail only
                }
                let (u, v) = (direction(a), direction(b));
                pairs.push((u[0] * v[0] + u[1] * v[1], a, b));
            }
        }
        pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        for (cos, a, b) in pairs {
            // Never back along itself: simplification would take such a tip
            // for noise. At crossings only what is nearly straight.
            let free =
                next[a.0][usize::from(a.1)].is_none() && next[b.0][usize::from(b.1)].is_none();
            if free && cos < if list.len() == 2 { 0.1 } else { -0.5 } {
                next[a.0][usize::from(a.1)] = Some(b);
                next[b.0][usize::from(b.1)] = Some(a);
            }
        }
    }
    let mut used = vec![false; parts.len()];
    let mut out = Vec::new();
    // Chains from their ends first, then the closed ones.
    let open = (0..parts.len()).flat_map(|i| [(i, false), (i, true)]);
    let starts: Vec<_> = open
        .filter(|&(i, t)| next[i][usize::from(t)].is_none())
        .chain((0..parts.len()).map(|i| (i, false)))
        .collect();
    for (i, tail) in starts {
        if used[i] || (directed && tail) {
            continue;
        }
        let mut line: Line = Vec::new();
        let mut at = Some((i, tail)); // entering through this end
        while let Some((i, tail)) = at.filter(|a| !used[a.0]) {
            used[i] = true;
            let p = &parts[i];
            let skip = usize::from(!line.is_empty());
            if tail {
                line.extend(p.iter().rev().skip(skip));
            } else {
                line.extend(p.iter().skip(skip));
            }
            at = next[i][usize::from(!tail)];
        }
        out.push(line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_lines_straight_through_junctions() {
        let parts = vec![
            vec![[0, 0], [5, 0]],
            vec![[10, 0], [5, 0]],
            vec![[10, 0], [20, 0]],
            vec![[10, 0], [10, 9]],
        ];
        let mut got = join(parts.clone(), false);
        got.sort();
        // The straight line goes through the junction, the branch stays.
        assert_eq!(got.len(), 2);
        assert_eq!(got.iter().map(Vec::len).max(), Some(4));
        // One-way pieces that run against each other must not be joined:
        // the second line runs to the first, the others leave its start.
        assert_eq!(join(parts, true).len(), 4);
        let ring = vec![vec![[0, 0], [5, 0], [5, 5]], vec![[5, 5], [0, 5], [0, 0]]];
        assert_eq!(join(ring, false).len(), 1);
    }

    #[test]
    fn a_satellite_crater_is_marked() {
        use geocore::{Attrs, Feature, FeatureId, Geometry, SourceKind};
        let marked = |kind: &str| {
            let mut attrs = Attrs::default();
            attrs.set("name", "Newton G");
            attrs.set(keys::DIAMETER, "67000.4");
            attrs.set("kind", kind);
            let f = Feature {
                id: FeatureId::new(SourceKind::Node, 1),
                class: Class::CRATER,
                attrs,
                geometry: Geometry::Points(vec![Coord::from_degrees(-18.0, -78.0)]),
            };
            let out = point_attrs(&f);
            assert!(out.contains(&(keys::DIAMETER.into(), Value::Int(67_000))));
            out.contains(&(keys::MINOR.into(), Value::Int(1)))
        };
        assert!(marked("iau=SF") && !marked("iau=AA"));
    }

    #[test]
    fn a_large_map_in_passes_is_the_same_file() {
        use geocore::{Feature, FeatureId, SourceKind};
        use geoformat::features::{FeatureWriter, write_boxes};
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        let at = |x: f64, y: f64| Coord::from_degrees(76.0 + x, 43.0 + y);
        let area = |s: f64, class: Class| {
            let ring = vec![at(0.0, 0.0), at(s, 0.0), at(s, s), at(0.0, s)];
            let outer = Polygon {
                outer: ring,
                holes: vec![],
            };
            (class, Geometry::Polygons(vec![outer]))
        };
        let list: Vec<Feature> = [
            area(0.3, Class::LAKE),
            area(0.8, Class::FOREST),
            area(0.0004, Class::BUILDING),
            (
                Class::PRIMARY,
                Geometry::Lines(vec![vec![at(-0.2, 0.1), at(0.1, 0.13), at(0.5, 0.4)]]),
            ),
            (Class::CITY, Geometry::Points(vec![at(0.1, 0.1)])),
        ]
        .into_iter()
        .enumerate()
        .map(|(i, (class, geometry))| Feature {
            id: FeatureId::new(SourceKind::Way, i as u64 + 1),
            class,
            geometry,
            attrs: [("name", "Аты")].into_iter().collect(),
        })
        .collect();
        let mut w = ContainerWriter::create(&path("f"), FileKind::Features).unwrap();
        let mut fw = FeatureWriter::new(&mut w).unwrap();
        fw.push(FeatureWriter::prepare(&list).unwrap()).unwrap();
        let boxes = fw.finish().unwrap();
        write_boxes(&mut w, &boxes).unwrap();
        w.finish().unwrap();

        let opts = TileOptions::default();
        // The whole world, wherever the borders are.
        let far = TileId::containing(WorldPoint::from_coord(at(0.7, 0.7)), 14);
        let nowhere = BBox::of([at(-60.0, 0.0), at(-59.0, 1.0)]);
        assert!(!is_built(&nowhere, far) && is_built(&BBox::EMPTY, far));
        for (name, large) in [("one", u64::MAX), ("three", 0)] {
            build(&path("f"), &path(name), &opts, large, &|_, _| {}).unwrap();
        }
        let [one, three] = ["one", "three"].map(|n| std::fs::read(path(n)).unwrap());
        assert!(one.len() > 1000 && one == three);
        assert_eq!(passes(true, 14), [0..=12, 13..=13, 14..=14]);
        assert!(passes(false, 14).iter().eq([&(0..=14)]));
    }

    /// Lines of a border are drawn once, whether they know their sides, as in
    /// the overview, or are what an extract has of a border.
    #[test]
    fn a_border_of_lines_is_drawn_once() {
        use geocore::{FeatureId, SourceKind};
        use geoformat::features::{FeatureWriter, write_boxes};
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        let at = |x: f64, y: f64| Coord::from_degrees(76.0 + x, 43.0 + y);
        let border = |id, y: f64, attrs: &[(&str, &str)]| Feature {
            id: FeatureId::new(SourceKind::Way, id),
            class: Class::COUNTRY_BORDER,
            geometry: Geometry::Lines(vec![vec![at(0.0, y), at(0.4, y), at(0.8, y + 0.1)]]),
            attrs: attrs.iter().copied().collect(),
        };
        let sides = [(keys::LEFT, "KZ"), (keys::RIGHT, "KG")];
        let list = [border(1, 0.1, &sides), border(2, 0.4, &[])];
        let mut w = ContainerWriter::create(&path("f"), FileKind::Features).unwrap();
        let mut fw = FeatureWriter::new(&mut w).unwrap();
        fw.push(FeatureWriter::prepare(&list).unwrap()).unwrap();
        let boxes = fw.finish().unwrap();
        write_boxes(&mut w, &boxes).unwrap();
        w.finish().unwrap();
        build_tiles(&path("f"), &path("t"), &TileOptions::default(), &|_, _| {}).unwrap();
        let c = geoformat::Container::open(&path("t"), FileKind::Tiles).unwrap();
        let blobs = c.blobs(geoformat::tile::BLOBS).unwrap();
        let id = TileId::containing(WorldPoint::from_coord(at(0.4, 0.2)), 6);
        let tile = Tile::from_blob(blobs.get(id.key()).unwrap().unwrap()).unwrap();
        let drawn = &tile.layer(Layer::Boundary).unwrap().features;
        assert_eq!(drawn.len(), 2, "{drawn:?}");
        for f in drawn {
            assert_eq!(f.parts.len(), 1);
            assert_eq!(f.str(keys::LEFT).is_some(), f.id == list[0].id);
        }
    }

    /// A polygon that ends at the 180th meridian fills the buffer past it, at
    /// every zoom and from both sides; one that ends before it does not.
    #[test]
    fn areas_go_on_past_the_edge_of_the_world() {
        use geocore::{FeatureId, SourceKind};
        use geoformat::features::{FeatureWriter, write_boxes};
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        let area = |id, class, west: f64, east: f64| Feature {
            id: FeatureId::new(SourceKind::Way, id),
            class,
            geometry: Geometry::Polygons(vec![Polygon {
                outer: [(west, -18.0), (east, -18.0), (east, -16.0), (west, -16.0)]
                    .map(|(x, y)| Coord::from_degrees(x, y))
                    .to_vec(),
                holes: vec![],
            }]),
            attrs: Attrs::default(),
        };
        let list = [
            area(1, Class::OCEAN, 178.0, 180.0),
            area(2, Class::OCEAN, -180.0, -178.0),
            area(3, Class::FOREST, 179.0, 179.999),
        ];
        let mut w = ContainerWriter::create(&path("f"), FileKind::Features).unwrap();
        let mut fw = FeatureWriter::new(&mut w).unwrap();
        fw.push(FeatureWriter::prepare(&list).unwrap()).unwrap();
        let boxes = fw.finish().unwrap();
        write_boxes(&mut w, &boxes).unwrap();
        w.finish().unwrap();
        build_tiles(&path("f"), &path("t"), &TileOptions::default(), &|_, _| {}).unwrap();
        let c = geoformat::Container::open(&path("t"), FileKind::Tiles).unwrap();
        let blobs = c.blobs(geoformat::tile::BLOBS).unwrap();
        for z in [5, 9, 14] {
            for (lon, far) in [(180.0, EXTENT + BUFFER), (-180.0, -BUFFER)] {
                let at = WorldPoint::from_coord(Coord::from_degrees(lon, -17.0));
                let id = TileId::containing(at, z);
                let tile = Tile::from_blob(blobs.get(id.key()).unwrap().unwrap()).unwrap();
                let xs = |l: Layer| {
                    let parts = tile
                        .layer(l)
                        .unwrap()
                        .features
                        .iter()
                        .flat_map(|f| &f.parts);
                    parts.flatten().map(|p| p[0]).collect::<Vec<_>>()
                };
                assert!(xs(Layer::Water).contains(&far), "{z} {lon}");
                if z == 14 && lon > 0.0 {
                    assert!(xs(Layer::Land).iter().all(|x| *x < EXTENT));
                }
            }
        }
    }

    #[test]
    fn open_sea_is_left_out_below_open_sea() {
        let mut s = Sea::default();
        let t = |z, x, y| TileId { z, x, y };
        assert!(!s.add(t(3, 1, 1)));
        // Below it, and below one that was left out.
        assert!(s.add(t(4, 2, 2)) && s.add(t(4, 3, 2)));
        assert!(!s.add(t(4, 9, 9)));
        assert!(s.add(t(5, 4, 5)) && !s.add(t(5, 0, 0)));
        // No open sea at zoom 6.
        assert!(!s.add(t(7, 16, 20)));
        assert!(Tile::open_sea().is_open_sea());
        let blob = Tile::open_sea().to_blob().unwrap();
        assert!(Tile::from_blob(&blob).unwrap().is_open_sea());
        let mut half = Tile::open_sea();
        half.layers[0].features[0].parts[0][1][0] = 100;
        assert!(!half.is_open_sea() && !Tile::default().is_open_sea());
    }

    #[test]
    fn heights_and_numbers() {
        let h = |list: &[(&str, &str)]| {
            let mut out = Vec::new();
            building_attrs(&list.iter().copied().collect(), &mut out);
            out.into_iter()
                .map(|(k, v)| (k, v.as_int().unwrap()))
                .collect::<Vec<_>>()
        };
        assert_eq!(h(&[("height", "12.5 m")]), [("h".into(), 125)]);
        assert_eq!(h(&[("building:levels", "9")]), [("h".into(), 270)]);
        assert_eq!(h(&[("height", "высокое"), ("building:levels", "x")]), []);
        assert_eq!(h(&[("height", "99999")]), []);
        let p = |v: &str| population(&[("population", v)].into_iter().collect());
        assert_eq!(
            (p("1 601 490"), p("много"), p("-5")),
            (Some(1_601_490), None, None)
        );
    }
}
