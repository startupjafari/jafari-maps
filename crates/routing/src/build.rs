//! Building `graph.jgf`.

use crate::contract;
use crate::cost::{FOOT, PROFILES, TRUCK};
use crate::format::{
    Attr, NONE, PHASE_SHIFT, Packer, SCHEMA_PACKED, SEG_COLUMNS, STATE_MASK, TREE, pack_state,
    snap_bit, tag, tree_levels,
};
use crate::heights::TerrainStats;
use crate::import::{self, Network};
use crate::states;
use crate::table;
use geocore::{BBox, Coord, varint::Cursor};
use geoformat::{ContainerWriter, FileKind};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;

#[derive(Clone, Debug, Default, Serialize)]
pub struct ProfileStats {
    pub profile: &'static str,
    pub states: usize,
    pub turns: usize,
    pub shortcuts: usize,
    pub stored_arcs: usize,
    pub seconds: f64,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Stats {
    pub junctions: usize,
    pub segments: usize,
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
    let start = std::time::Instant::now();
    let mut net = import::read(pbf, terrain, &|s, f| progress(s, f * 0.2))?;
    let mut stats = Stats {
        junctions: net.nodes.len(),
        segments: net.segs.len(),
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
    let mut snap = vec![0u16; net.segs.len()];
    for profile in 0..PROFILES {
        for (d, (starts, ends)) in states::usable(&net, profile).into_iter().enumerate() {
            for (end, ok) in [starts, ends].into_iter().enumerate() {
                if ok {
                    snap[d / 2] |= snap_bit(profile, d & 1, end);
                }
            }
        }
    }
    w.array(tag::NODES, &net.nodes)?;
    w.array(tag::NODE_FLAGS, &net.node_flags)?;
    w.array(tag::ADJ_INDEX, &net.adj_index)?;
    w.raw(tag::ADJ, &column(&net.adj))?;
    let (segs, attrs) = records(&net);
    w.raw(tag::SEGS, &table::pack(segs.iter().copied()))?;
    w.array(tag::ATTRS, &attrs)?;
    drop(segs);
    w.raw(tag::GEOM, &net.geom)?;
    let heads: Vec<[u8; 2]> = net
        .heads
        .iter()
        .map(|h| h.map(|v| (v * 256.0 / 360.0).round() as u32 as u8))
        .collect();
    w.array(tag::HEADS, &heads)?;
    w.array(tag::SNAP, &snap)?;
    if terrain.is_some() {
        w.array(tag::GRADES, &net.grades)?;
    }
    w.array(tag::TREE, &tree(&net))?;
    w.array(tag::NAME_INDEX, &net.name_index)?;
    w.raw(tag::NAMES, &net.names)?;
    let bbox = BBox::of(net.nodes.iter().map(|c| Coord::new(c[0], c[1])));
    // The hierarchies do not need the geometry any more.
    net.geom = Vec::new();
    net.names = Vec::new();
    let mut limits = net.limits.clone();
    for profile in 0..PROFILES {
        let name = crate::Profile::ALL[profile].name();
        let t = std::time::Instant::now();
        let base = states::build(&net, profile);
        anyhow::ensure!(
            base.arcs.count() < STATE_MASK as usize,
            "too many states for one graph"
        );
        let share = 0.8 / PROFILES as f32;
        let c = contract::contract(&base, profile != crate::cost::FOOT, &|f| {
            progress(name, 0.2 + share * (profile as f32 + f));
        });
        let renumber =
            |v: u32| v >> PHASE_SHIFT << PHASE_SHIFT | c.number[(v & STATE_MASK) as usize];
        let map: Vec<u32> = base
            .map
            .iter()
            .map(|v| if *v == NONE { NONE } else { renumber(*v) })
            .collect();
        let extra: Vec<[u32; 2]> = base.extra.iter().map(|e| [e[0], renumber(e[1])]).collect();
        let states = base.arcs.count();
        if profile == TRUCK {
            limits = c.limits.clone();
        }
        let part = |p: u8| tag::hierarchy(profile, p);
        let mut packer = Packer::default();
        let mut row = Vec::new();
        for v in 0..states as u32 {
            c.row(v, &mut row);
            packer.push(&mut row, profile == FOOT, profile == TRUCK)?;
        }
        w.array(part(b'T'), &[states as u32, c.top])?;
        w.array(part(b'B'), &packer.blocks)?;
        w.raw(part(b'D'), &packer.data)?;
        {
            let mut of = vec![0u32; states];
            let keys = map.iter().zip(0..).map(|(v, d)| (*v, d));
            let more = extra.iter().map(|e| (e[1], e[0]));
            for (v, d) in keys.chain(more).filter(|(v, _)| *v != NONE) {
                of[(v & STATE_MASK) as usize] = d;
            }
            let skip = if profile == FOOT {
                states - c.top as usize
            } else {
                0
            };
            w.raw(part(b'S'), &column(&of[skip..]))?;
        }
        let packed: Vec<u32> = map.iter().map(|v| pack_state(*v)).collect();
        w.raw(part(b'M'), &column(&packed))?;
        w.array(part(b'X'), &extra)?;
        stats.profiles.push(ProfileStats {
            profile: name,
            states,
            turns: base.arcs.items.len(),
            shortcuts: c.shortcuts,
            stored_arcs: c.arcs(),
            seconds: t.elapsed().as_secs_f64(),
        });
    }
    w.array(tag::LIMITS, &limits)?;
    let source = serde_json::from_str::<serde_json::Value>(meta)
        .unwrap_or_else(|_| serde_json::Value::String(meta.to_owned()));
    let deg = |c: Coord| [c.lon_deg(), c.lat_deg()];
    let corners = [deg(bbox.min), deg(bbox.max)].concat();
    w.section(
        tag::META,
        &serde_json::to_vec(&serde_json::json!({
            "schema": SCHEMA_PACKED,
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

fn column(v: &[u32]) -> Vec<u8> {
    table::pack(v.iter().map(|v| [*v]))
}

/// Segments as they are stored. Attributes come in a few thousand
/// combinations, so they are kept apart.
fn records(net: &Network) -> (Vec<[u32; SEG_COLUMNS]>, Vec<Attr>) {
    let mut known: HashMap<Attr, u32> = HashMap::new();
    let mut attrs = Vec::new();
    let segs = net.segs.iter().map(|s| {
        let a = Attr {
            flags: s.flags,
            limit: s.limit,
            speed: s.speed,
            class: s.class,
            ..Attr::default()
        };
        let attr = *known.entry(a).or_insert_with(|| {
            attrs.push(a);
            attrs.len() as u32 - 1
        });
        [s.from, s.to, s.geom, s.len_cm, s.name, attr]
    });
    (segs.collect(), attrs)
}

/// Boxes of the segment tree, leaves first. Segments are already in Hilbert
/// order, so each run of [`TREE`] of them makes a compact leaf.
fn tree(net: &Network) -> Vec<[i32; 4]> {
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
            for s in segs {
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
    out
}
