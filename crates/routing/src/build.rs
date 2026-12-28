//! Building `graph.jgf`.

use crate::cells::{self, Built, Net};
use crate::cost::{PROFILES, TRUCK};
use crate::cut;
use crate::format::{
    self, Attr, PAGE_COLUMNS, SCHEMA_CELLS, Seg, TREE, TURN, View, snap_bit, tag, tree_levels,
};
use crate::heights::TerrainStats;
use crate::import::{self, Network};
use crate::pages::{self, GROUP, Numbers, ROWS};
use crate::roads::Roads;
use crate::states;
use crate::vehicle::{Limits, Vehicle};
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
    build_with(pbf, terrain, out, meta, cut::SIZES, false, progress)
}

/// Only the roads between towns, up to tertiary ones, and ferries.
pub fn build_main_roads(
    pbf: &Path,
    terrain: Option<&Path>,
    out: &Path,
    meta: &str,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Stats> {
    build_with(pbf, terrain, out, meta, cut::SIZES, true, progress)
}

pub fn build_with(
    pbf: &Path,
    terrain: Option<&Path>,
    out: &Path,
    meta: &str,
    sizes: cut::Sizes,
    main: bool,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Stats> {
    let start = std::time::Instant::now();
    let mut net = import::read(pbf, terrain, sizes, main, &|s, f| progress(s, f * 0.4))?;
    let mut stats = Stats {
        junctions: net.nodes.len(),
        segments: net.segs.len(),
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

/// Numbers in the file, see [`Numbers`].
pub struct Numbering {
    pub nodes: Numbers,
    pub segs: Numbers,
    /// Lists of the roads at junctions, names.
    adj: Numbers,
    names: Numbers,
}

impl Numbering {
    pub fn new(net: &Network) -> Self {
        let large: Vec<usize> = net.starts[0].iter().map(|l| *l as usize).collect();
        let leaves = |k: usize| {
            let large = &large;
            let pairs = net.leaves.windows(2).enumerate();
            pairs.map(move |(i, w)| {
                let first = large.binary_search(&i).is_ok();
                (w[1][k] - w[0][k], if first { GROUP } else { ROWS })
            })
        };
        let parts = |first: Vec<u32>, end: usize, step: usize| {
            let ends = first[1..].iter().copied().chain([end as u32]);
            Numbers::new(first.iter().zip(ends).map(|(a, z)| (z - a, step)))
        };
        let adj = large
            .iter()
            .map(|l| net.adj_index[net.leaves[*l][0] as usize]);
        let mut names = net.name_starts.clone();
        names[0] = 0;
        Self {
            nodes: Numbers::new(leaves(0)),
            segs: Numbers::new(leaves(1)),
            adj: parts(adj.collect(), net.adj.len(), GROUP),
            names: parts(names, net.name_index.len(), ROWS),
        }
    }

    pub fn directed(&self, d: u32) -> u32 {
        self.segs.file(d / 2) << 1 | d & 1
    }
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
    let of = Numbering::new(net);
    anyhow::ensure!(
        of.segs.total().max(of.nodes.total()) < 1 << 28,
        "too many road segments for one graph"
    );
    let nodes = of.nodes.rows().map(|i| {
        i.map(|i| {
            let i = i as usize;
            let [x, y] = net.nodes[i].map(|v| v as u32 ^ TURN);
            let first = net.adj_index[i];
            let roads = net.adj_index[i + 1] - first;
            [
                x,
                y,
                u32::from(net.node_flags[i]),
                of.adj.file(first),
                roads,
            ]
        })
    });
    raw(tag::NODES, &pages::pack(nodes)?)?;
    let adj = (of.adj.rows()).map(|i| i.map(|i| [of.directed(net.adj[i as usize])]));
    raw(tag::ADJ, &pages::pack(adj)?)?;
    net.node_flags = Vec::new();
    net.adj = Vec::new();
    raw(tag::TREE, &pages::pack(tree(net, &of).into_iter())?)?;
    raw(tag::GEOM, &net.geom)?;
    net.geom = Vec::new();
    let (segs, attrs, sets) = records(net, &of, &snap)?;
    raw(tag::SEGS, &segs)?;
    drop(segs);
    raw(tag::ATTRS, bytemuck::cast_slice(&attrs))?;
    raw(tag::SNAP_SETS, bytemuck::cast_slice(&sets))?;
    let heads = |i: u32| net.heads[i as usize];
    let heads = (of.segs.rows()).map(|i| i.map(|i| [u16::from_le_bytes(heads(i)).into()]));
    raw(tag::HEADS, &pages::pack(heads)?)?;
    if slopes {
        let rows = (of.segs.rows()).map(|i| i.map(|i| net.grades[i as usize].map(u32::from)));
        raw(tag::GRADES, &pages::pack(rows)?)?;
    }
    let names = (of.names.rows()).map(|i| i.map(|i| [net.name_index[i as usize]]));
    raw(tag::NAME_INDEX, &pages::pack(names)?)?;
    raw(tag::NAMES, &net.names)?;
    for profile in 0..PROFILES {
        let list: Vec<u32> = (net.forbidden(profile).iter())
            .flat_map(|f| {
                let list = f.iter().map(|d| of.directed(*d));
                std::iter::once(f.len() as u32).chain(list)
            })
            .collect();
        raw(tag::rules(profile), bytemuck::cast_slice(&list))?;
    }
    let through = net.through.iter().map(|(d, l)| [of.directed(*d), *l]);
    let passage = net.passage.iter().map(|(n, l)| [of.nodes.file(*n), *l]);
    for (t, mut list) in [
        (tag::THROUGH, through.collect::<Vec<_>>()),
        (tag::PASSAGE, passage.collect()),
    ] {
        list.sort_unstable();
        raw(t, bytemuck::cast_slice(&list))?;
    }
    let gates: Vec<u32> = net.gates.iter().map(|g| of.segs.file(g.0)).collect();
    let nodes: Vec<[i64; 2]> = net.gates.iter().map(|g| g.1).collect();
    raw(tag::GATES, bytemuck::cast_slice(&gates))?;
    raw(tag::GATE_NODES, bytemuck::cast_slice(&nodes))?;
    // Cells by pages and groups of junctions.
    let mut pages = vec![0u8; of.nodes.total() as usize / ROWS];
    for w in net.leaves.windows(2) {
        let first = of.nodes.file(w[0][0]) as usize / ROWS;
        let count = (w[1][0] - w[0][0]) as usize;
        for i in 1..count.div_ceil(ROWS) {
            pages[first + i] = u8::try_from(i)?;
        }
    }
    raw(tag::CELLS, &pages)?;
    let groups = pages.len().div_ceil(GROUP / ROWS);
    for (i, starts) in net.starts.iter().enumerate() {
        // A level of a single cell is of no use.
        if starts.len() < 2 {
            break;
        }
        let mut up = Vec::with_capacity(groups);
        for (cell, leaf) in (0u32..).zip(&starts[1..]) {
            let first = of.nodes.file(net.leaves[*leaf as usize][0]);
            up.resize(first as usize / GROUP, cell);
        }
        up.resize(groups, starts.len() as u32 - 1);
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
                    shut: &crate::shut::OPEN,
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
            let index = tag::costs(profile, level, b'I');
            if level == 1 {
                let rows = l.index.iter().map(|v| Some([*v]));
                w.raw(index, &pages::pack(rows)?)?;
            } else {
                w.array(index, &l.index)?;
            }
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

/// Segments as they are stored. Attributes come in a few thousand
/// combinations, so they are kept apart, the most frequent first.
fn records(
    net: &Network,
    of: &Numbering,
    snap: &[u16],
) -> anyhow::Result<(Vec<u8>, Vec<Attr>, Vec<u16>)> {
    let attr = |s: &Seg| Attr {
        flags: s.flags,
        limit: s.limit,
        speed: s.speed,
        class: s.class,
        ..Attr::default()
    };
    let (attrs, numbers) = frequent(net.segs.iter().map(attr));
    let (sets, set_numbers) = frequent(snap.iter().copied());
    let mut name = 0;
    let rows = of.segs.rows().map(|i| {
        let i = i? as usize;
        let s = &net.segs[i];
        if s.name != 0 {
            name = of.names.file(s.name);
        }
        Some([
            of.nodes.file(s.from),
            of.nodes.file(s.to),
            s.geom,
            s.len_cm,
            name << 1 | u32::from(s.name != 0),
            numbers[&attr(s)],
            set_numbers[&snap[i]],
        ])
    });
    Ok((pages::pack::<PAGE_COLUMNS>(rows)?, attrs, sets))
}

/// Different values, the more frequent ones first, and their numbers. Values
/// of about the same frequency are in the order of their bytes: a small change
/// of the map should not give new numbers to everything.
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
        let rank = |n: usize| n.ilog2() / 2;
        (rank(b.0).cmp(&rank(a.0)))
            .then_with(|| bytemuck::bytes_of(&a.1).cmp(bytemuck::bytes_of(&b.1)))
    });
    let list: Vec<T> = list.into_iter().map(|v| v.1).collect();
    let numbers = list.iter().copied().zip(0..).collect();
    (list, numbers)
}

/// Boxes of the segment tree, leaves first. Segments are already in Hilbert
/// order, so each run of [`TREE`] of them makes a compact leaf.
fn tree(net: &Network, of: &Numbering) -> Vec<Option<[u32; 4]>> {
    let join = |a: &mut [i32; 4], b: [i32; 4]| {
        *a = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
    };
    const EMPTY: [i32; 4] = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
    let total = of.segs.total() as usize;
    let levels = tree_levels(total);
    let mut out = vec![EMPTY; levels[0]];
    let mut line = Vec::new();
    for (i, d) in of.segs.rows().enumerate() {
        let Some(d) = d else { continue };
        // The points were written just now, they cannot be damaged.
        let _ = net.points(&net.segs[d as usize], &mut line);
        for p in &line {
            join(&mut out[i / TREE], [p.lon, p.lat, p.lon, p.lat]);
        }
    }
    let mut from = 0;
    for _ in &levels[1..] {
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
    // Numbers that are not used: only the last ones of a page may be empty.
    for page in out.chunks_mut(ROWS) {
        let count = page.iter().rposition(|b| *b != EMPTY).map_or(0, |i| i + 1);
        let some = page.iter().copied().find(|b| *b != EMPTY);
        let mut last = some.unwrap_or(EMPTY);
        for b in &mut page[..count] {
            if *b == EMPTY {
                *b = last;
            }
            last = *b;
        }
    }
    let turn = |v: i32| v as u32 ^ TURN;
    let size = |a: i32, b: i32| b.wrapping_sub(a) as u32;
    let row = |b: &[i32; 4]| [turn(b[0]), turn(b[1]), size(b[0], b[2]), size(b[1], b[3])];
    (out.iter())
        .map(|b| (*b != EMPTY).then(|| row(b)))
        .collect()
}
