//! OSM PBF to `features.jgf`.

use crate::classify::{self, Hit, Tags, get};
use crate::coast::{self, Area, Prior};
use crate::extsort::{Record, Sorter, Writer};
use crate::nodes::{self, Lookup, Nodes};
use crate::{Progress, Stats, add, rings};
use anyhow::{Context, Result};
use geocore::varint::{self, Cursor};
use geocore::{
    Attrs, BBox, Class, Coord, Feature, FeatureId, Geometry, Layer, Polygon, SourceKind,
    WorldPoint, geodesy, hilbert,
};
use geoformat::features::{self as format, FeatureWriter};
use geoformat::{ContainerWriter, FileKind};
use geosource::pbf::{MemberKind, PbfError, PbfFile, Want};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// Sort buffer of one thread.
const BUFFER: usize = 48 << 20;
/// Objects wider than this many world units (about 20 km at 45°) go first,
/// in blocks of their own: mixed in, each would blow up its block's box.
const LARGE: u32 = 1 << 22;

/// Pieces of the coastline are collected under this relation index.
const COAST: u32 = u32::MAX;

/// What a part of the world map needs besides its extract.
pub struct Own {
    pub area: Area,
    pub prior: Prior,
}

/// Reads `pbf` and writes the feature file. `meta` is JSON kept in the file.
pub fn build_features(pbf: &Path, out: &Path, meta: &str, progress: Progress) -> Result<Stats> {
    build(pbf, out, meta, None, progress)
}

/// [`build_features`] for a part of the world map: with the ocean along its
/// coast, and without what the area leaves to others.
pub fn build_own_features(
    pbf: &Path,
    out: &Path,
    meta: &str,
    own: &Own,
    progress: Progress,
) -> Result<Stats> {
    build(pbf, out, meta, Some(own), progress)
}

fn build(
    pbf: &Path,
    out: &Path,
    meta: &str,
    own: Option<&Own>,
    progress: Progress,
) -> Result<Stats> {
    let start = std::time::Instant::now();
    let dir = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let src = PbfFile::open(pbf).with_context(|| format!("reading {}", pbf.display()))?;
    let stats = Mutex::new(Stats::default());

    progress("relations", 0.0);
    let relations = Relations::read(&src)?;
    progress("node index", 0.05);
    let nodes = read_nodes(&src, dir)?;

    let sorter = Sorter::new(dir, BUFFER)?;
    let pieces = Sorter::new(dir, BUFFER)?;
    let mut build = Build {
        sorter: &sorter,
        stats: &stats,
        places: Places::default(),
        own,
        coasts: relations.list.iter().map(|_| AtomicU32::new(0)).collect(),
    };
    progress("points", 0.15);
    build.places = build.read_points(&src, &relations)?;
    progress("ways", 0.2);
    build.read_ways(&src, &nodes, &relations, &pieces)?;
    drop(nodes);
    progress("relation geometry", 0.4);
    build.build_relations(&relations, pieces)?;

    progress("writing", 0.5);
    let total = {
        let s = stats.lock().expect("no panics");
        s.classes.values().sum::<u64>().max(1)
    };
    let mut file = ContainerWriter::create(out, FileKind::Features)?;
    file.section(format::TAG_META, meta.as_bytes())?;
    let mut writer = match own {
        // The whole world should fit on one disk.
        Some(_) => FeatureWriter::compact(&mut file)?,
        None => FeatureWriter::new(&mut file)?,
    };
    write_blocks(sorter, &mut writer, |done| {
        progress("writing", 0.5 + 0.5 * done as f32 / total as f32);
    })?;
    let boxes = writer.finish()?;
    format::write_boxes(&mut file, &boxes)?;
    file.finish()?;

    let mut stats = stats.into_inner().expect("no panics");
    stats.finish(out, start)?;
    progress("done", 1.0);
    Ok(stats)
}

/// Compresses sorted features in parallel, block by block.
pub fn write_blocks(
    sorter: Sorter,
    writer: &mut FeatureWriter,
    mut progress: impl FnMut(usize),
) -> Result<()> {
    let mut merged = sorter.finish()?.peekable();
    let batch = rayon::current_num_threads() * 2;
    let mut done = 0;
    while merged.peek().is_some() {
        let mut blocks: Vec<Vec<Record>> = Vec::with_capacity(batch);
        while blocks.len() < batch {
            let mut block: Vec<Record> = Vec::new();
            let mut bytes = 0;
            while let Some(r) = merged.next_if(|r| match (r, block.first()) {
                (Ok(r), Some(f)) => {
                    // Large objects never share a block with small ones, and
                    // a few huge ones do not make a huge block.
                    block.len() < FeatureWriter::BLOCK
                        && bytes < 4 << 20
                        && r.key[0] >> 63 == f.key[0] >> 63
                }
                _ => true,
            }) {
                let r = r?;
                bytes += r.data.len();
                block.push(r);
            }
            if block.is_empty() {
                break;
            }
            done += block.len();
            blocks.push(block);
        }
        let packer = &*writer;
        let ready: Vec<_> = blocks
            .into_par_iter()
            .map(|b| {
                let mut list = Vec::with_capacity(b.len());
                for r in b {
                    list.extend(format::decode_block(&r.data)?);
                }
                packer.pack(&list)
            })
            .collect();
        for b in ready {
            writer.push(b?)?;
        }
        progress(done);
    }
    Ok(())
}

/// Position in the file: the large ones, then the Hilbert curve.
pub fn sort_key(f: &Feature) -> [u64; 2] {
    let b = f.geometry.bbox();
    let (nw, se) = (
        WorldPoint::from_coord(Coord::new(b.min.lon, b.max.lat)),
        WorldPoint::from_coord(Coord::new(b.max.lon, b.min.lat)),
    );
    let c = WorldPoint::from_coord(b.center());
    let small = u64::from((se.x - nw.x).max(se.y - nw.y) < LARGE);
    [small << 63 | hilbert::encode(32, c.x, c.y) >> 1, f.id.0]
}

fn read_nodes(src: &PbfFile, dir: &Path) -> Result<Nodes> {
    let mut b = nodes::Builder::new(dir)?;
    let mut failed = None;
    src.for_each_ordered(Want::NODES, |block| {
        for n in &block.nodes {
            if let Err(e) = b.push(n.id, n.coord) {
                failed = Some(e);
                return Err(PbfError::Broken("node order"));
            }
        }
        Ok(())
    })
    .map_err(|e| failed.take().unwrap_or(e.into()))?;
    b.finish()
}

// --------------------------------------------------------------- relations --

struct Relation {
    id: i64,
    /// Place in [`Relations::text`].
    tags: Range<usize>,
    /// Distinct member ways.
    ways: u32,
    /// The outline of a sea: its coastline ways need no separate polygon.
    sea: bool,
    /// The outline of any other water.
    lake: bool,
}

#[derive(Default)]
struct Relations {
    list: Vec<Relation>,
    /// Tags of all relations, each string after its length: a large country
    /// has millions, most of them short.
    text: Vec<u8>,
    /// `(way, relation index, inner)`, sorted.
    members: Vec<(i64, u32, bool)>,
    /// Centres of administrative units: node to the highest level (smallest
    /// number) it is the centre of.
    centres: HashMap<i64, u8>,
}

impl Relations {
    fn read(src: &PbfFile) -> Result<Self> {
        let mut r = Self::default();
        src.for_each_ordered(Want::RELATIONS, |b| {
            for rel in &b.relations {
                let tags: Vec<_> = b.relation_tags(rel).iter().collect();
                if !matches!(get(&tags, "type"), Some("multipolygon" | "boundary")) {
                    continue;
                }
                let level = classify::border(&tags).map(|b| b.1);
                let index = r.list.len() as u32;
                let begin = r.members.len();
                for m in b.members(rel) {
                    match (m.kind, b.role(m)) {
                        (MemberKind::Way, role) if role != "subarea" => {
                            r.members.push((m.id, index, role == "inner"));
                        }
                        (MemberKind::Node, "admin_centre") => {
                            if let Some(l) = level {
                                let e = r.centres.entry(m.id).or_insert(l);
                                *e = l.min(*e);
                            }
                        }
                        _ => {}
                    }
                }
                r.members[begin..].sort_unstable();
                let mut last = None;
                let mut keep = begin;
                for i in begin..r.members.len() {
                    if last != Some(r.members[i].0) {
                        last = Some(r.members[i].0);
                        r.members[keep] = r.members[i];
                        keep += 1;
                    }
                }
                r.members.truncate(keep);
                let mut hits = Vec::new();
                classify::areas(&tags, &mut hits);
                let water = |h: &Hit| h.0.layer() == Some(Layer::Water);
                let sea = hits.iter().any(|h| h.0 == Class::OCEAN);
                let text = r.text.len();
                for (k, v) in &tags {
                    varint::put_bytes(&mut r.text, k.as_bytes());
                    varint::put_bytes(&mut r.text, v.as_bytes());
                }
                r.list.push(Relation {
                    id: rel.id,
                    tags: text..r.text.len(),
                    ways: (keep - begin) as u32,
                    sea,
                    lake: !sea && hits.iter().any(water),
                });
            }
            Ok(())
        })?;
        r.members.shrink_to_fit();
        r.members.sort_unstable();
        Ok(r)
    }

    /// Ways of the coast that are no shore of the ocean: those of lakes with
    /// nothing but coast around them. A bay that is an area of water has other
    /// ways too, across its mouth, and without its shore the coast would end
    /// there.
    fn inland(&self, coast: &HashSet<i64>) -> HashSet<i64> {
        let mut closed: Vec<bool> = self.list.iter().map(|r| r.lake).collect();
        for m in &self.members {
            closed[m.1 as usize] &= m.2 || coast.contains(&m.0);
        }
        let of_lake = |m: &&(i64, u32, bool)| closed[m.1 as usize] && coast.contains(&m.0);
        self.members.iter().filter(of_lake).map(|m| m.0).collect()
    }

    fn tags(&self, rel: &Relation) -> Result<Vec<(&str, &str)>> {
        let mut c = Cursor::new(&self.text[rel.tags.clone()]);
        let mut out = Vec::new();
        while !c.is_empty() {
            out.push((c.str()?, c.str()?));
        }
        Ok(out)
    }

    fn of_way(&self, way: i64) -> &[(i64, u32, bool)] {
        let a = self.members.partition_point(|m| m.0 < way);
        let n = self.members[a..].partition_point(|m| m.0 == way);
        &self.members[a..a + n]
    }
}

// ------------------------------------------------------------------ places --

/// Settlement nodes by name: a settlement is often mapped twice, as a point
/// and as an area, and must get one label.
#[derive(Default)]
struct Places(HashMap<String, Vec<Coord>>);

fn names<'a>(tags: &'a Tags<'a>) -> impl Iterator<Item = String> + 'a {
    tags.iter()
        .filter(|(k, _)| matches!(*k, "name" | "name:kk" | "name:ru" | "name:en"))
        .map(|(_, v)| v.to_lowercase())
}

impl Places {
    fn add(&mut self, tags: &Tags, c: Coord) {
        names(tags).for_each(|n| self.0.entry(n).or_default().push(c));
    }

    fn known(&self, tags: &Tags, area: &BBox) -> bool {
        // The node may stand slightly outside of a tightly drawn area.
        let m = 200_000;
        let b = BBox {
            min: Coord::new(area.min.lon - m, area.min.lat - m),
            max: Coord::new(area.max.lon + m, area.max.lat + m),
        };
        names(tags).any(|n| {
            self.0
                .get(&n)
                .is_some_and(|l| l.iter().any(|&c| b.contains(c)))
        })
    }
}

// ---------------------------------------------------------------- features --

struct Build<'a> {
    sorter: &'a Sorter,
    stats: &'a Mutex<Stats>,
    places: Places,
    own: Option<&'a Own>,
    /// Coastlines among the ways of each relation.
    coasts: Vec<AtomicU32>,
}

/// Counters of one batch, merged under the lock at its end.
#[derive(Default)]
struct Counts {
    classes: HashMap<Class, u64>,
    dropped: HashMap<&'static str, u64>,
}

impl Counts {
    fn drop(&mut self, why: &'static str) {
        *self.dropped.entry(why).or_default() += 1;
    }

    fn flush(self, stats: &Mutex<Stats>) {
        let mut s = stats.lock().expect("no panics");
        for (c, n) in self.classes {
            add(&mut s.classes, c.info().map_or("unknown", |i| i.name), n);
        }
        for (k, n) in self.dropped {
            add(&mut s.dropped, k, n);
        }
    }
}

struct Sink<'a> {
    own: Option<&'a Own>,
    out: &'a mut Writer,
    counts: &'a mut Counts,
}

impl Sink<'_> {
    fn put(&mut self, id: FeatureId, hit: Hit, tags: &Tags, geometry: Geometry, bare: bool) {
        let attrs = attrs(hit, tags, bare);
        self.put_with(id, hit.0, attrs, geometry);
    }

    fn put_with(&mut self, id: FeatureId, class: Class, attrs: Attrs, geometry: Geometry) {
        let foreign = |o: &Own| o.area.is_foreign(&geometry.bbox());
        // The sea is made in the whole outline and has to be there: others
        // may not be installed, and it is not theirs where it was cut.
        let sea = class == Class::OCEAN && id.kind() == SourceKind::Other;
        if !sea && self.own.is_some_and(foreign) {
            self.counts.drop("belongs to another region");
            return;
        }
        *self.counts.classes.entry(class).or_default() += 1;
        let f = Feature {
            id,
            class,
            geometry,
            attrs,
        };
        let key = sort_key(&f);
        self.out
            .push(key, &format::encode_block(std::slice::from_ref(&f)));
    }
}

/// `bare` leaves out what belongs to the organisation on the same object.
fn attrs(hit: Hit, tags: &Tags, bare: bool) -> Attrs {
    let layer = hit.0.layer();
    let mut a: Attrs = tags
        .iter()
        .filter(|(k, v)| !v.is_empty() && classify::keep_attr(k))
        .filter(|(k, _)| {
            !bare
                || k.starts_with("addr:")
                || k.starts_with("building")
                || matches!(
                    *k,
                    "height" | "min_height" | "layer" | "admin_level" | "ele"
                )
        })
        .copied()
        .collect();
    if layer == Some(Layer::Place)
        && let Some(c) = get(tags, "capital").filter(|c| *c != "no")
        && matches!(hit.0, Class::CITY | Class::TOWN | Class::VILLAGE)
    {
        a.set("capital", c);
    }
    if let Some(v) = get(tags, hit.1) {
        a.set("kind", format!("{}={v}", hit.1));
    }
    a
}

impl Build<'_> {
    fn read_points(&self, src: &PbfFile, relations: &Relations) -> Result<Places> {
        let places = Mutex::new(Places::default());
        (0..src.block_count()).into_par_iter().try_for_each(|i| {
            let b = src.block(i, Want::NODES)?;
            let mut counts = Counts::default();
            self.sorter.with(|out| {
                let mut sink = Sink {
                    own: self.own,
                    out,
                    counts: &mut counts,
                };
                for n in &b.nodes {
                    if b.node_tags(n).is_empty() {
                        continue;
                    }
                    let mut tags: Vec<_> = b.node_tags(n).iter().collect();
                    let id = FeatureId::new(SourceKind::Node, n.id as u64);
                    let point = || Geometry::Points(vec![n.coord]);
                    let place = classify::place(&tags);
                    if let Some(hit) = place {
                        if hit.1 == "place" {
                            places.lock().expect("no panics").add(&tags, n.coord);
                        }
                        // Many regional centres are known only as members
                        // of the region; `capital` uses its level.
                        if get(&tags, "capital").is_none()
                            && let Some(l) = relations.centres.get(&n.id).filter(|l| **l <= 6)
                        {
                            tags.push((
                                "capital",
                                match l {
                                    2 => "yes",
                                    3 | 4 => "4",
                                    _ => "6",
                                },
                            ));
                        }
                        sink.put(id, hit, &tags, point(), false);
                    }
                    let poi = classify::poi(&tags);
                    if let Some(hit) = poi {
                        sink.put(id, hit, &tags, point(), false);
                    }
                    if place.is_none() && poi.is_none() && get(&tags, "addr:housenumber").is_some()
                    {
                        let hit = (Class::HOUSE_NUMBER, "addr:housenumber");
                        let mut a = attrs(hit, &tags, false);
                        a.set("kind", "addr=point");
                        sink.put_with(id, hit.0, a, point());
                    }
                }
            })?;
            counts.flush(self.stats);
            anyhow::Ok(())
        })?;
        Ok(places.into_inner().expect("no panics"))
    }

    fn read_ways(
        &self,
        src: &PbfFile,
        nodes: &Nodes,
        relations: &Relations,
        pieces: &Sorter,
    ) -> Result<()> {
        (0..src.block_count()).into_par_iter().try_for_each(|i| {
            let b = src.block(i, Want::WAYS)?;
            if b.ways.is_empty() {
                return Ok(());
            }
            let mut counts = Counts::default();
            let mut lookup = nodes.lookup();
            // Pieces for relations go to their own sorter after the batch.
            let mut found: Vec<(u32, i64, bool, Vec<Coord>)> = Vec::new();
            self.sorter.with(|out| {
                let mut sink = Sink {
                    own: self.own,
                    out,
                    counts: &mut counts,
                };
                for w in &b.ways {
                    let used_by = relations.of_way(w.id);
                    if used_by.is_empty() && b.way_tags(w).is_empty() {
                        continue;
                    }
                    let refs = b.way_refs(w);
                    let (line, whole) = resolve(refs, &mut lookup);
                    if !whole {
                        sink.counts.drop("way with missing nodes");
                    }
                    if whole && b.way_tags(w).get("natural") == Some("coastline") {
                        for m in used_by {
                            self.coasts[m.1 as usize].fetch_add(1, Ordering::Relaxed);
                        }
                        // The shore of a sea that is an area. In a part of the
                        // world map the ocean is all seas; see `ocean`.
                        let sea = |m: &(i64, u32, bool)| relations.list[m.1 as usize].sea;
                        if self.own.is_some() || !used_by.iter().any(sea) {
                            found.push((COAST, w.id, false, line.clone()));
                        }
                    }
                    if whole {
                        found.extend(used_by.iter().map(|m| (m.1, w.id, m.2, line.clone())));
                    }
                    let tags: Vec<_> = b.way_tags(w).iter().collect();
                    if !tags.is_empty() {
                        self.way(w.id, &tags, line, whole, &mut sink);
                    }
                }
            })?;
            pieces.with(|out| {
                let mut buf = Vec::new();
                for (rel, way, inner, line) in found {
                    buf.clear();
                    buf.push(u8::from(inner));
                    put_line(&mut buf, &line);
                    out.push([rel.into(), way as u64], &buf);
                }
            })?;
            counts.flush(self.stats);
            anyhow::Ok(())
        })
    }

    fn way(&self, id: i64, tags: &Tags, mut line: Vec<Coord>, whole: bool, sink: &mut Sink) {
        let id = FeatureId::new(SourceKind::Way, id as u64);
        let closed = whole && line.len() >= 4 && line.first() == line.last();
        let area =
            closed && (classify::closed_way_is_area(tags) || classify::border(tags).is_some());
        let mut hits = Vec::new();
        if !(area && get(tags, "area") == Some("yes")) {
            classify::lines(tags, &mut hits);
        }
        if area {
            hits.retain(|h| h.0 != Class::DAM); // comes back as an area
        }
        line.dedup();
        if line.len() >= 2 {
            for hit in hits {
                sink.put(id, hit, tags, Geometry::Lines(vec![line.clone()]), false);
            }
        }
        if area {
            line.pop();
            let mut loops = Vec::new();
            rings::simple_loops(&line, &mut loops);
            self.area(id, tags, rings::nest(loops), sink);
        }
    }

    /// Everything a closed way or a complete multipolygon stands for.
    fn area(&self, id: FeatureId, tags: &Tags, polys: Vec<Polygon>, sink: &mut Sink) {
        if polys.is_empty() {
            sink.counts.drop("area without a surface");
            return;
        }
        let mut hits = Vec::new();
        classify::areas(tags, &mut hits);
        let mut poi = classify::poi(tags);
        let border = classify::border(tags);
        let place = classify::place(tags)
            .or_else(|| {
                // A unit without a place tag still needs its label.
                let class = match border?.1 {
                    3 | 4 => Class::REGION,
                    5 | 6 => Class::DISTRICT,
                    _ => return None,
                };
                Some((class, "boundary"))
            })
            .filter(|_| !names(tags).all(|n| n.is_empty()));
        let organisation = poi.is_some() || (place.is_some() && border.is_none());
        let has_address = get(tags, "addr:housenumber").is_some();
        let is_building = hits.iter().any(|h| h.0 == Class::BUILDING);
        if poi.is_none() && has_address && !is_building {
            poi = Some((Class::HOUSE_NUMBER, "addr:housenumber"));
        }
        let label = rings::label_point(&polys);
        if let (Some(hit), Some(at)) = (poi, label) {
            sink.put(id, hit, tags, Geometry::Points(vec![at]), false);
        }
        if let (Some(hit), Some(at)) = (place, label) {
            let bbox = BBox::of(polys.iter().flat_map(|p| p.outer.iter().copied()));
            if !self.places.known(tags, &bbox) {
                sink.put(id, hit, tags, Geometry::Points(vec![at]), false);
            }
        }
        hits.extend(border.map(|b| b.0));
        if let Some(last) = hits.pop() {
            for hit in hits {
                let g = Geometry::Polygons(polys.clone());
                sink.put(id, hit, tags, g, organisation);
            }
            let bare = organisation && border.is_none();
            sink.put(id, last, tags, Geometry::Polygons(polys), bare);
        }
    }

    fn build_relations(&self, relations: &Relations, pieces: Sorter) -> Result<()> {
        let mut merged = pieces.finish()?.peekable();
        let mut shore = false;
        while merged.peek().is_some() {
            let (mut batch, mut bytes) = (Vec::new(), 0);
            while bytes < 32 << 20
                && let Some(first) = merged.next()
            {
                let first = first?;
                let rel = first.key[0];
                let mut group = vec![first];
                while let Some(r) = merged.next_if(|r| r.as_ref().map_or(true, |r| r.key[0] == rel))
                {
                    group.push(r?);
                }
                shore |= rel == u64::from(COAST);
                bytes += group.iter().map(|r| r.data.len()).sum::<usize>();
                batch.push((rel as usize, group));
            }
            batch.into_par_iter().try_for_each(|(rel, group)| {
                let mut counts = Counts::default();
                self.sorter.with(|out| {
                    let mut sink = Sink {
                        own: self.own,
                        out,
                        counts: &mut counts,
                    };
                    match relations.list.get(rel) {
                        Some(r) => {
                            let coasts = self.coasts[rel].load(Ordering::Relaxed);
                            self.relation(r, relations.tags(r)?, coasts, &group, &mut sink)
                        }
                        None => match self.own {
                            Some(own) => ocean(&group, relations, own, &mut sink),
                            None => coast(&group, &mut sink),
                        },
                    }
                })??;
                counts.flush(self.stats);
                anyhow::Ok(())
            })?;
        }
        // An extract may have sea and no coast at all.
        if let Some(own) = self.own.filter(|_| !shore) {
            let mut counts = Counts::default();
            self.sorter.with(|out| {
                let mut sink = Sink {
                    own: self.own,
                    out,
                    counts: &mut counts,
                };
                ocean(&[], relations, own, &mut sink)
            })??;
            counts.flush(self.stats);
        }
        Ok(())
    }

    fn relation(
        &self,
        rel: &Relation,
        mut tags: Vec<(&str, &str)>,
        coasts: u32,
        group: &[Record],
        sink: &mut Sink,
    ) -> Result<()> {
        let mut ways = Vec::with_capacity(group.len());
        let mut inner = Vec::new();
        for r in group {
            let line = get_line(&mut Cursor::new(&r.data[1..]))?;
            if r.data[0] == 1 {
                inner.push(line.clone());
            }
            ways.push(line);
        }
        let known: usize = ways.iter().map(Vec::len).sum();
        let seams = rings::seams(&ways);
        let whole = [ways.as_slice(), &seams].concat();
        let (loops, left) = rings::join(&whole);
        let mut polys = rings::nest(loops);
        if left > 0 || group.len() < rel.ways as usize {
            // Part of the outline is missing, usually beyond the edge of the
            // extract. Borders would be wrong; of other areas we keep closed
            // outer rings, but a hole that lost its outer ring is not land.
            let border = classify::border(&tags);
            let closed: usize = polys
                .iter()
                .flat_map(|p| std::iter::once(&p.outer).chain(&p.holes))
                .map(Vec::len)
                .sum();
            // Parts overseas are in other extracts: the rest is whole.
            let mainland = self.own.is_some() && closed * 2 >= known;
            if let Some((hit, level)) = border.filter(|b| b.1 != 2 || !mainland) {
                // An extract may lack one way of the border of its own
                // country, or its islands: the lines that are here are true,
                // only an area cannot be made of them.
                // For the world map those of a neighbour count too: the rest
                // is in his own data.
                let most = group.len() * 2 > rel.ways as usize;
                if level == 2 && (most || self.own.is_some()) {
                    let id = FeatureId::new(SourceKind::Relation, rel.id as u64);
                    sink.put(id, hit, &tags, Geometry::Lines(ways), !most);
                    return Ok(());
                }
                sink.counts.drop("border cut by the extract");
                return Ok(());
            }
            if let Some((hit, _)) = border.filter(|_| left > 0) {
                // Closed islands are areas; the coast that goes on in another
                // extract still has its line.
                let id = FeatureId::new(SourceKind::Other, 2 << 48 | rel.id as u64);
                sink.put(id, hit, &tags, Geometry::Lines(ways), true);
            }
            if border.is_some() && group.len() * 2 <= rel.ways as usize {
                // A reef is not the place for the name of a country, whose
                // node is not here to tell.
                tags.retain(|(k, _)| *k != "place");
            }
            sink.counts.drop(match border {
                Some(_) => "country with missing parts (closed rings kept)",
                None => "multipolygon with missing parts (closed rings kept)",
            });
            let mark = |r: &[Coord]| (r.iter().min().copied(), r.len());
            let holes: HashSet<_> = rings::join(&inner).0.iter().map(|r| mark(r)).collect();
            polys.retain(|p| !holes.contains(&mark(&p.outer)));
        }
        let id = FeatureId::new(SourceKind::Relation, rel.id as u64);
        if self.own.is_some() && rel.sea && coasts * 2 >= rel.ways {
            // The ocean is made of the coast; what is left is the name.
            let whole = left == 0 && group.len() == rel.ways as usize;
            if let Some(at) = rings::label_point(&polys).filter(|_| whole) {
                let mut a = attrs((Class::OCEAN, "natural"), &tags, false);
                let km2 = polys.iter().map(|p| geodesy::ring_area(&p.outer));
                a.set("area", format!("{:.0}", km2.sum::<f64>() / 1e6));
                sink.put_with(id, Class::OCEAN, a, Geometry::Points(vec![at]));
            }
            return Ok(());
        }
        self.area(id, &tags, polys, sink);
        Ok(())
    }
}

/// Seas drawn only as `natural=coastline`, which keeps the water on its right.
/// Clockwise rings are seas. Rings around islands outside of them belong to
/// the ocean, whose polygon cannot be built from one region.
fn coast(group: &[Record], sink: &mut Sink) -> Result<()> {
    let mut ways = Vec::with_capacity(group.len());
    for r in group {
        ways.push(get_line(&mut Cursor::new(&r.data[1..]))?);
    }
    let (loops, left) = rings::join(&ways);
    if left > 0 {
        sink.counts.drop("coastline cut by the extract");
    }
    // Joining may reverse a ring; the first edge tells the true direction.
    let edges: HashSet<(Coord, Coord)> = ways
        .iter()
        .flat_map(|w| w.windows(2).map(|e| (e[0], e[1])))
        .collect();
    let is_sea = |r: &[Coord]| (rings::area2(r) < 0) == edges.contains(&(r[0], r[1]));
    let (seas, islands): (Vec<_>, Vec<_>) = loops.into_iter().partition(|r| is_sea(r));
    let first = group[0].key[1];
    let island = |r: &Vec<Coord>| islands.contains(r);
    let all = seas.iter().chain(&islands).cloned().collect();
    for (i, p) in rings::nest(all).into_iter().enumerate() {
        let mut reversed = p.outer.clone();
        reversed.reverse();
        if island(&p.outer) || island(&reversed) {
            sink.counts.drop("island in an ocean outside of the data");
            continue;
        }
        let a = [("kind", "natural=coastline")].into_iter().collect();
        // One way may bound only one ring, but several rings may share the
        // first way, so the number of the ring makes the id unique.
        let id = FeatureId::new(SourceKind::Other, first << 8 | i as u64 & 0xff);
        sink.put_with(id, Class::OCEAN, a, Geometry::Polygons(vec![p]));
    }
    Ok(())
}

/// The ocean in the area of a part of the world map, one object for a cell.
fn ocean(group: &[Record], relations: &Relations, own: &Own, sink: &mut Sink) -> Result<()> {
    let coast = group.iter().map(|r| r.key[1] as i64).collect();
    let inland = relations.inland(&coast);
    let mut ways = Vec::with_capacity(group.len());
    for r in group {
        if !inland.contains(&(r.key[1] as i64)) {
            ways.push(get_line(&mut Cursor::new(&r.data[1..]))?);
        }
    }
    let report = coast::build(&ways, &own.area, &own.prior, &mut |cell, polys| {
        let a = [("kind", "natural=coastline")].into_iter().collect();
        // Above the numbers of ways, which mark seas made the other way.
        let id = FeatureId::new(SourceKind::Other, 1 << 48 | cell.key());
        sink.put_with(id, Class::OCEAN, a, Geometry::Polygons(polys));
    });
    if report.broken > 0 {
        *sink.counts.dropped.entry("broken coastline").or_default() += report.broken;
    }
    if report.stray > 0 {
        *sink.counts.dropped.entry("coastline inland").or_default() += report.stray;
    }
    Ok(())
}

/// Way geometry; `false` when some node is not in the file.
fn resolve(refs: &[i64], lookup: &mut Lookup) -> (Vec<Coord>, bool) {
    let line: Vec<Coord> = refs.iter().filter_map(|&r| lookup.get(r)).collect();
    let whole = line.len() == refs.len() && !line.is_empty();
    (line, whole)
}

fn put_line(out: &mut Vec<u8>, line: &[Coord]) {
    varint::put(out, line.len() as u64);
    let mut last = Coord::default();
    for c in line {
        varint::put_signed(out, i64::from(c.lon) - i64::from(last.lon));
        varint::put_signed(out, i64::from(c.lat) - i64::from(last.lat));
        last = *c;
    }
}

fn get_line(c: &mut Cursor) -> Result<Vec<Coord>> {
    let n = c.count()?;
    let mut line = Vec::with_capacity(n);
    let mut last = Coord::default();
    for _ in 0..n {
        last = Coord::new(
            (i64::from(last.lon) + c.signed()?) as i32,
            (i64::from(last.lat) + c.signed()?) as i32,
        );
        line.push(last);
    }
    Ok(line)
}
