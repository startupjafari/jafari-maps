//! Building `graph.jgf`.

use crate::cells::{self, Built, Net};
use crate::cost::{PROFILES, TRUCK};
use crate::cut;
use crate::format::{
    self, Attr, PAGE_COLUMNS, SCHEMA_CELLS, Seg, TREE, TURN, View, coarse, flag, node, snap_bit,
    tag, tree_levels,
};
use crate::heights::TerrainStats;
use crate::import::{self, Network};
use crate::pages;
use crate::roads::Roads;
use crate::states;
use crate::vehicle::{Limits, Vehicle};
use geocore::varint::{self, Cursor};
use geocore::{BBox, Coord};
use geoformat::{Container, ContainerWriter, FileKind};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ProfileStats {
    pub profile: &'static str,
    /// Costs over the cells, by level.
    pub bytes: Vec<usize>,
    pub seconds: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub junctions: usize,
    pub segments: usize,
    /// The smallest ones.
    pub cells: usize,
    pub road_km: f64,
    pub restrictions: usize,
    /// Restrictions that contradict the map or allow several readings.
    pub restrictions_skipped: usize,
    /// Directed segments and junctions with limits for trucks.
    pub limits: usize,
    /// Tags with conditions for trucks, mostly hours, that are not used.
    pub conditions_skipped: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub terrain: Option<TerrainStats>,
    pub profiles: Vec<ProfileStats>,
    pub bytes: u64,
    pub seconds: f64,
}

/// Builds the routing graph of a region straight from its PBF file. `meta` is
/// kept in the file as is (dataset, version, source, licence). With a terrain
/// file slopes change the times on foot and by bicycle.
pub fn build(
    pbf: &Path,
    terrain: Option<&Path>,
    out: &Path,
    meta: &str,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Stats> {
    build_with(pbf, terrain, out, meta, cut::SIZES, progress)
}

pub fn build_with(
    pbf: &Path,
    terrain: Option<&Path>,
    out: &Path,
    meta: &str,
    sizes: cut::Sizes,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Stats> {
    let start = std::time::Instant::now();
    let mut net = import::read(pbf, terrain, sizes, &|s, f| progress(s, f * 0.4))?;
    let mut stats = Stats {
        junctions: count(&net.node_flags, |f| f & node::UNUSED == 0),
        segments: count(&net.segs, used),
        cells: net.leaves.len() - 1,
        road_km: net.segs.iter().map(|s| s.metres()).sum::<f64>() / 1000.0,
        restrictions: net.restrictions,
        restrictions_skipped: net.restrictions_skipped,
        limits: net
            .segs
            .iter()
            .flat_map(|s| s.limit)
            .filter(|l| *l != 0)
            .count()
            + net.through.len()
            + net.passage.len(),
        conditions_skipped: net.conditions_skipped,
        terrain: net.terrain.clone(),
        ..Stats::default()
    };
    let mut w = ContainerWriter::create(out, FileKind::Graph)?;
    progress("network", 0.4);
    let bbox = BBox::of(net.nodes.iter().map(|c| Coord::new(c[0], c[1])));
    let roads = write_roads(&mut w, &mut net, terrain.is_some(), out)?;
    let limits = std::mem::take(&mut net.limits);
    drop(net);
    let limits = write_costs(&mut w, &roads, limits, &mut stats, progress)?;
    w.array(tag::LIMITS, &limits)?;
    let source = serde_json::from_str::<serde_json::Value>(meta)
        .unwrap_or_else(|_| serde_json::Value::String(meta.to_owned()));
    let deg = |c: Coord| [c.lon_deg(), c.lat_deg()];
    let corners = [deg(bbox.min), deg(bbox.max)].concat();
    w.section(
        tag::META,
        &serde_json::to_vec(&serde_json::json!({
            "schema": SCHEMA_CELLS,
            "source": source,
            "bbox": corners,
            "stats": &stats,
        }))?,
    )?;
    w.finish()?;
    stats.bytes = std::fs::metadata(out)?.len();
    stats.seconds = start.elapsed().as_secs_f64();
    progress("done", 1.0);
    Ok(stats)
}

fn count<T>(list: &[T], f: impl Fn(&T) -> bool) -> usize {
    list.iter().filter(|v| f(v)).count()
}

fn used(s: &Seg) -> bool {
    s.flags & flag::UNUSED == 0
}

/// Everything about the roads; searches over the cells then run on a file
/// with these sections, the same way as later on the finished one.
fn write_roads(
    w: &mut ContainerWriter,
    net: &mut Network,
    slopes: bool,
    out: &Path,
) -> anyhow::Result<Container> {
    let mut snap = vec![0u16; net.segs.len()];
    for profile in 0..PROFILES {
        for (d, (starts, ends)) in states::usable(net, profile).into_iter().enumerate() {
            for (end, ok) in [starts, ends].into_iter().enumerate() {
                if ok {
                    snap[d / 2] |= snap_bit(profile, d & 1, end);
                }
            }
        }
    }
    // The same for the searches of the build: a container can be read only
    // when it is finished.
    let dir = match out.parent().filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => tempfile::tempdir_in(p)?,
        None => tempfile::tempdir_in(".")?,
    };
    let part = dir.path().join("roads.jgf");
    let mut own = ContainerWriter::create(&part, FileKind::Graph)?;
    let mut raw = |t, data: &[u8]| -> anyhow::Result<()> {
        w.raw(t, data)?;
        own.raw(t, data)?;
        Ok(())
    };
    let nodes: Vec<_> = (net.nodes.iter().zip(&net.node_flags))
        .map(|(c, f)| {
            let [x, y] = c.map(|v| v as u32 ^ TURN);
            (f & node::UNUSED == 0).then_some([x, y, u32::from(*f)])
        })
        .collect();
    raw(tag::NODES, &pages::pack(&nodes)?)?;
    drop(nodes);
    net.node_flags = Vec::new();
    let column = |v: &[u32]| pages::pack(&v.iter().map(|v| Some([*v])).collect::<Vec<_>>());
    raw(tag::ADJ_INDEX, &column(&net.adj_index)?)?;
    raw(tag::ADJ, &column(&net.adj)?)?;
    net.adj = Vec::new();
    net.adj_index = Vec::new();
    raw(tag::TREE, &pages::pack(&tree(net))?)?;
    let (geom, places) = shapes(net)?;
    raw(tag::GEOM, &geom)?;
    drop(geom);
    net.geom = Vec::new();
    let (segs, attrs, sets) = records(net, &places, &snap);
    raw(tag::SEGS, &pages::pack(&segs)?)?;
    drop(segs);
    raw(tag::ATTRS, bytemuck::cast_slice(&attrs))?;
    raw(tag::SNAP_SETS, bytemuck::cast_slice(&sets))?;
    raw(tag::HEADS, bytemuck::cast_slice(&net.heads))?;
    if slopes {
        let rows: Vec<_> = (net.grades.iter().zip(&net.segs))
            .map(|(g, s)| used(s).then_some(g.map(u32::from)))
            .collect();
        raw(tag::GRADES, &pages::pack(&rows)?)?;
    }
    raw(tag::NAME_INDEX, bytemuck::cast_slice(&net.name_index))?;
    raw(tag::NAMES, &net.names)?;
    for profile in 0..PROFILES {
        let list: Vec<u32> = (net.forbidden(profile).iter())
            .flat_map(|f| std::iter::once(f.len() as u32).chain(f.iter().copied()))
            .collect();
        raw(tag::rules(profile), bytemuck::cast_slice(&list))?;
    }
    for (t, map) in [(tag::THROUGH, &net.through), (tag::PASSAGE, &net.passage)] {
        let mut list: Vec<[u32; 2]> = map.iter().map(|(k, v)| [*k, *v]).collect();
        list.sort_unstable();
        raw(t, bytemuck::cast_slice(&list))?;
    }
    raw(tag::LEAVES, bytemuck::cast_slice(&net.leaves))?;
    let mut leaf_of = Vec::new();
    for (w, leaf) in net.leaves.windows(2).zip(0u32..) {
        leaf_of.resize(w[1][0] as usize / pages::ROWS, leaf);
    }
    raw(tag::LEAF_OF, bytemuck::cast_slice(&leaf_of))?;
    for (i, starts) in net.starts.iter().enumerate() {
        // A level of a single cell is of no use.
        if starts.len() < 2 {
            break;
        }
        let mut up = Vec::with_capacity(net.leaves.len());
        for (cell, w) in (0u32..).zip(starts.iter().skip(1)) {
            up.resize(*w as usize, cell);
        }
        up.resize(net.leaves.len() - 1, starts.len() as u32 - 1);
        raw(tag::parents(i + 2), bytemuck::cast_slice(&up))?;
    }
    own.finish()?;
    // The file stays readable after it is removed from the directory.
    Ok(Container::open(&part, FileKind::Graph)?)
}

/// The costs over the cells for every profile; all limits they refer to.
fn write_costs(
    w: &mut ContainerWriter,
    roads: &Container,
    mut limits: Vec<Limits>,
    stats: &mut Stats,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Vec<Limits>> {
    let view = View::new(roads)?;
    let map = format::cells(roads)?;
    let usual = Vehicle::default().load();
    for profile in 0..PROFILES {
        let name = crate::Profile::ALL[profile].name();
        let t = std::time::Instant::now();
        let rules = format::rules(roads, profile)?;
        let truck = if profile == TRUCK {
            usual.as_ref()
        } else {
            None
        };
        let mut levels: Vec<Built> = Vec::new();
        for level in 1..=map.levels() {
            progress(
                name,
                0.4 + 0.6 / PROFILES as f32
                    * (profile as f32 + (level - 1) as f32 / map.levels() as f32),
            );
            let net = Net {
                roads: Roads {
                    view,
                    profile,
                    rules: &rules,
                    avoid: 0,
                    fits: &[],
                },
                map,
                levels: levels.iter().map(Built::level).collect(),
                heavy: false,
            };
            let next = cells::build(&net, map.count(level), &mut limits, truck)?;
            levels.push(next);
        }
        let mut bytes = Vec::new();
        for (l, level) in levels.iter().zip(1..) {
            w.array(tag::costs(profile, level, b'I'), &l.index)?;
            w.raw(tag::costs(profile, level, b'D'), &l.data)?;
            bytes.push(l.index.len() * 4 + l.data.len());
        }
        stats.profiles.push(ProfileStats {
            profile: name,
            bytes,
            seconds: t.elapsed().as_secs_f64(),
        });
    }
    Ok(limits)
}

/// Inner points of all segments, see `View::points`, and their places.
fn shapes(net: &Network) -> anyhow::Result<(Vec<u8>, Vec<u32>)> {
    let mut out = Vec::new();
    let mut places = Vec::with_capacity(net.segs.len());
    let mut deltas = Vec::new();
    for s in &net.segs {
        anyhow::ensure!(out.len() < 1 << 31, "too many road points for one graph");
        let at = (out.len() as u32) << 1;
        if s.geom == 0 {
            places.push(at);
            continue;
        }
        places.push(at | 1);
        let mut c = Cursor::new(&net.geom[s.geom as usize * 4..]);
        let n = c.count()?;
        let mut p = net.nodes[s.from as usize];
        let mut last = p.map(coarse);
        deltas.clear();
        for _ in 0..n {
            for k in 0..2 {
                p[k] += c.signed()? as i32;
                let v = coarse(p[k]);
                let d = v - last[k];
                deltas.push((d << 1 ^ d >> 31) as u32);
                last[k] = v;
            }
        }
        let width = 32 - deltas.iter().fold(0, |a, d| a | d).leading_zeros();
        varint::put(&mut out, n as u64);
        out.push(width as u8);
        let mut bits = pages::Bits::new(&mut out);
        for d in &deltas {
            bits.put(*d, width);
        }
        bits.finish();
    }
    out.extend_from_slice(&[0; 8]);
    Ok((out, places))
}

type Row = Option<[u32; PAGE_COLUMNS]>;

/// Segments as they are stored. Attributes come in a few thousand
/// combinations, so they are kept apart, the most frequent first.
fn records(net: &Network, places: &[u32], snap: &[u16]) -> (Vec<Row>, Vec<Attr>, Vec<u16>) {
    let attr = |s: &Seg| Attr {
        flags: s.flags,
        limit: s.limit,
        speed: s.speed,
        class: s.class,
        ..Attr::default()
    };
    let real = || net.segs.iter().zip(snap).filter(|(s, _)| used(s));
    let (attrs, numbers) = frequent(real().map(|(s, _)| attr(s)));
    let (sets, set_numbers) = frequent(real().map(|(_, b)| *b));
    let mut name = 0;
    let rows = net
        .segs
        .iter()
        .zip(places)
        .zip(snap)
        .map(|((s, geom), bits)| {
            if !used(s) {
                return None;
            }
            if s.name != 0 {
                name = s.name;
            }
            Some([
                s.from,
                s.to,
                *geom,
                s.len_cm,
                name << 1 | u32::from(s.name != 0),
                numbers[&attr(s)],
                set_numbers[bits],
            ])
        });
    (rows.collect(), attrs, sets)
}

/// Different values, the most frequent first, and their numbers.
fn frequent<T: Copy + Eq + std::hash::Hash + bytemuck::Pod>(
    all: impl Iterator<Item = T>,
) -> (Vec<T>, HashMap<T, u32>) {
    let mut seen: HashMap<T, usize> = HashMap::new();
    for v in all {
        *seen.entry(v).or_default() += 1;
    }
    let mut list: Vec<(usize, T)> = seen.into_iter().map(|(v, n)| (n, v)).collect();
    // The numbers must not depend on the hash table.
    list.sort_unstable_by(|a, b| {
        (b.0.cmp(&a.0)).then_with(|| bytemuck::bytes_of(&a.1).cmp(bytemuck::bytes_of(&b.1)))
    });
    let list: Vec<T> = list.into_iter().map(|v| v.1).collect();
    let numbers = list.iter().copied().zip(0..).collect();
    (list, numbers)
}

/// Boxes of the segment tree, leaves first. Segments are already in Hilbert
/// order, so each run of [`TREE`] of them makes a compact leaf.
fn tree(net: &Network) -> Vec<Option<[u32; 4]>> {
    let join = |a: &mut [i32; 4], b: [i32; 4]| {
        *a = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
    };
    const EMPTY: [i32; 4] = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    let mut out: Vec<[i32; 4]> = net
        .segs
        .chunks(TREE)
        .map(|segs| {
            let mut b = EMPTY;
            for s in segs.iter().filter(|s| used(s)) {
                let [x, y] = net.nodes[s.from as usize];
                let mut p = [x, y];
                join(&mut b, [x, y, x, y]);
                let [x, y] = net.nodes[s.to as usize];
                join(&mut b, [x, y, x, y]);
                if s.geom != 0 {
                    let mut c = Cursor::new(&net.geom[s.geom as usize * 4..]);
                    for _ in 0..c.count().unwrap_or(0) {
                        for v in &mut p {
                            *v += c.signed().unwrap_or(0) as i32;
                        }
                        join(&mut b, [p[0], p[1], p[0], p[1]]);
                    }
                }
            }
            b
        })
        .collect();
    // Numbers that are not used: any small box will do.
    for i in 1..out.len() {
        if out[i] == EMPTY {
            out[i] = out[i - 1];
        }
    }
    let mut from = 0;
    for _ in 1..tree_levels(net.segs.len()).len() {
        let to = out.len();
        for i in (from..to).step_by(TREE) {
            let mut b = EMPTY;
            for c in &out[i..(i + TREE).min(to)] {
                join(&mut b, *c);
            }
            out.push(b);
        }
        from = to;
    }
    let turn = |v: i32| v as u32 ^ TURN;
    let size = |a: i32, b: i32| b.wrapping_sub(a) as u32;
    (out.iter())
        .map(|b| Some([turn(b[0]), turn(b[1]), size(b[0], b[2]), size(b[1], b[3])]))
        .collect()
}
