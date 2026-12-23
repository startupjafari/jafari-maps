//! From a PBF file to the road network in memory.

use crate::cost;
use crate::cut;
use crate::format::{Seg, flag, node};
use crate::gates;
use crate::heights::{self, TerrainStats};
use crate::pages::ROWS;
use crate::tags::{self, WayAttr};
use crate::truck;
use crate::vehicle::Limits;
use geocore::{Coord, geodesy, hilbert, varint};
use geosource::pbf::{MemberKind, PbfError, PbfFile, Tags, Want};
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Road network plus what is needed only while building.
#[derive(Default)]
pub struct Network {
    pub nodes: Vec<[i32; 2]>,
    pub node_flags: Vec<u16>,
    pub adj_index: Vec<u32>,
    pub adj: Vec<u32>,
    pub segs: Vec<Seg>,
    /// Time factors for slopes; empty without a terrain file.
    pub grades: Vec<[u16; 4]>,
    pub terrain: Option<TerrainStats>,
    /// See `format::pack_points`.
    pub geom: Vec<u8>,
    pub name_index: Vec<u32>,
    pub names: Vec<u8>,
    /// Compass bearing when leaving each end of a segment (`from`, `to`), as
    /// it is stored: in 1/256 of a turn.
    pub heads: Vec<[u8; 2]>,
    /// The first junction and the first segment of every smallest cell, and
    /// where the last one ends. Both begin a page: the numbers left over are
    /// not used, which keeps the others in place when a road is added.
    pub leaves: Vec<[u32; 2]>,
    /// See [`cut::Cells::starts`].
    pub starts: [Vec<u32>; cut::LEVELS - 1],
    /// Segments that pass a border line, by number; the source's own numbers
    /// of their ends.
    pub gates: Vec<(u32, [i64; 2])>,
    /// Forbidden sequences of directed segments by profile, none on foot;
    /// two elements — an ordinary turn, more — through a way.
    forbidden: [Vec<Vec<u32>>; cost::PROFILES],
    /// Distinct limits for trucks, the first is "none"; the rest here and
    /// `Seg::limit` are numbers in this list.
    pub limits: Vec<Limits>,
    /// Directed segments: who may pass through, not only come to an address.
    pub through: HashMap<u32, u32>,
    /// Junctions: who fits through what stands there.
    pub passage: HashMap<u32, u32>,
    /// Tags with conditions for trucks that are not taken into account.
    pub conditions_skipped: usize,
    pub restrictions: usize,
    /// Restrictions that could not be tied to the network unambiguously.
    pub restrictions_skipped: usize,
}

impl Network {
    pub fn forbidden(&self, profile: usize) -> &[Vec<u32>] {
        &self.forbidden[profile]
    }

    pub fn ends(&self, d: u32) -> (u32, u32) {
        let s = &self.segs[d as usize / 2];
        if d & 1 == 0 {
            (s.from, s.to)
        } else {
            (s.to, s.from)
        }
    }

    pub fn leaving(&self, n: u32) -> &[u32] {
        let i = n as usize;
        &self.adj[self.adj_index[i] as usize..self.adj_index[i + 1] as usize]
    }

    /// Clockwise turn angle in `[-180, 180]`.
    pub fn angle(&self, a: u32, b: u32) -> f64 {
        let head = |d: u32, end: u32| {
            let h = self.heads[d as usize / 2][((d ^ end) & 1) as usize];
            f64::from(h) * 360.0 / 256.0
        };
        normalize(head(b, 0) - head(a, 1) - 180.0)
    }

    /// Roads the profile can use in at least one direction at a junction.
    pub fn roads(&self, n: u32, profile: usize) -> usize {
        self.leaving(n)
            .iter()
            .filter(|&&d| {
                let v = &self.segs[d as usize / 2].speed;
                v[profile * 2] > 0 || v[profile * 2 + 1] > 0
            })
            .count()
    }

    pub fn open(&self, d: u32, profile: usize) -> bool {
        self.segs[d as usize / 2].speed[profile * 2 + (d & 1) as usize] > 0
    }

    pub fn weight(&self, d: u32, profile: usize) -> Option<u32> {
        let grade = cost::grade(&self.grades, d, profile);
        let dir = (d & 1) as usize;
        cost::weight(&self.segs[d as usize / 2], profile, dir, grade)
    }

    /// All points of a segment.
    pub fn points(&self, s: &Seg, line: &mut Vec<Coord>) -> anyhow::Result<()> {
        let node = |n: u32| {
            let c = self.nodes[n as usize];
            Coord::new(c[0], c[1])
        };
        line.clear();
        line.push(node(s.from));
        if s.geom & 1 != 0 {
            let at = (s.geom >> 1) as usize;
            crate::format::unpack_points(&self.geom[at..], line[0], line)?;
        }
        line.push(node(s.to));
        Ok(())
    }

    /// Turn cost without regard to turn restrictions.
    pub fn turn(&self, profile: usize, a: u32, b: u32, n: u32, roads: usize) -> Option<u32> {
        cost::turn(
            profile,
            &cost::Turn {
                from: &self.segs[a as usize / 2],
                from_dir: (a & 1) as usize,
                to: &self.segs[b as usize / 2],
                reverse: a ^ 1 == b,
                angle: self.angle(a, b),
                node: self.node_flags[n as usize],
                roads,
                dead_end: a ^ 1 == b
                    && (blocked(self.node_flags[n as usize], profile)
                        || !self
                            .leaving(n)
                            .iter()
                            .any(|&d| d != b && self.open(d, profile))),
            },
        )
    }
}

pub fn normalize(deg: f64) -> f64 {
    (deg + 180.0).rem_euclid(360.0) - 180.0
}

// ------------------------------------------------------------ restrictions --

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Left,
    Right,
    Straight,
    UTurn,
    Any,
}

impl Kind {
    /// Used only to choose between several ways to read a restriction.
    fn fits(self, angle: f64) -> bool {
        match self {
            Self::Left => (-165.0..-15.0).contains(&angle),
            Self::Right => (15.0..165.0).contains(&angle),
            Self::Straight => angle.abs() <= 50.0,
            Self::UTurn => angle.abs() > 135.0,
            Self::Any => true,
        }
    }
}

struct RawRestriction {
    only: bool,
    kind: Kind,
    from: i64,
    to: i64,
    via_node: Option<i64>,
    via_ways: Vec<i64>,
    /// By profile.
    who: [bool; cost::PROFILES],
}

fn restriction(tags: Tags, members: &[(MemberKind, i64, &str)], out: &mut Vec<RawRestriction>) {
    if !tags
        .get("type")
        .is_some_and(|t| t == "restriction" || t.starts_with("restriction:"))
    {
        return;
    }
    // Old-style opening hours; conditional values live in other keys.
    if ["day_on", "hour_on"].iter().any(|k| tags.get(k).is_some()) {
        return;
    }
    let general = tags.get("restriction");
    let car = ["restriction:motorcar", "restriction:motor_vehicle"]
        .iter()
        .find_map(|k| tags.get(k));
    let bike = tags.get("restriction:bicycle");
    let truck = ["restriction:hgv", "restriction:motor_vehicle"]
        .iter()
        .find_map(|k| tags.get(k));
    let heavy = truck::turn(tags);
    let except: HashSet<&str> = tags
        .get("except")
        .map(|v| v.split(';').map(str::trim).collect())
        .unwrap_or_default();
    let ex_car = except.contains("motorcar") || except.contains("motor_vehicle");
    let ex_bike = except.contains("bicycle");
    let ex_truck = except.contains("hgv") || except.contains("motor_vehicle");
    let mut add = |value: &str, who: [bool; cost::PROFILES]| {
        let (only, rest) = match (value.strip_prefix("no_"), value.strip_prefix("only_")) {
            (Some(r), _) => (false, r),
            (_, Some(r)) => (true, r),
            _ => return,
        };
        let kind = match rest {
            "left_turn" => Kind::Left,
            "right_turn" => Kind::Right,
            "straight_on" => Kind::Straight,
            "u_turn" => Kind::UTurn,
            "entry" | "exit" => Kind::Any,
            _ => return,
        };
        let role = |r: &str, k: MemberKind| -> Vec<i64> {
            members
                .iter()
                .filter(|m| m.0 == k && m.2 == r)
                .map(|m| m.1)
                .collect()
        };
        let via_node = role("via", MemberKind::Node);
        let via_ways = role("via", MemberKind::Way);
        if via_node.is_empty() == via_ways.is_empty() || via_node.len() > 1 {
            return;
        }
        for &from in &role("from", MemberKind::Way) {
            for &to in &role("to", MemberKind::Way) {
                out.push(RawRestriction {
                    only,
                    kind,
                    from,
                    to,
                    via_node: via_node.first().copied(),
                    via_ways: via_ways.clone(),
                    who,
                });
            }
        }
    };
    if let Some(v) = car {
        add(v, [!ex_car, false, false, false]);
    }
    if let Some(v) = bike {
        add(v, [false, false, true, false]);
    }
    if let Some(v) = truck {
        add(v, [false, false, false, !ex_truck]);
    }
    if let Some(v) = heavy {
        add(v, [false, false, false, !ex_truck]);
    }
    if let Some(v) = general {
        let who = [
            !ex_car && car.is_none(),
            false,
            !ex_bike && bike.is_none(),
            !ex_truck && truck.is_none(),
        ];
        if who.contains(&true) {
            add(v, who);
        }
    }
}

// ------------------------------------------------------------------ import --

/// A stretch of a way between two junctions.
#[derive(Clone, Copy)]
struct Piece {
    /// [`Piece::HOLE`]: no segment has this number.
    way: u32,
    /// Range in `refs`, both ends included.
    first: u32,
    last: u32,
}

impl Piece {
    const HOLE: Self = Self {
        way: u32::MAX,
        first: 0,
        last: 0,
    };

    fn is_hole(self) -> bool {
        self.way == u32::MAX
    }
}

/// Ways, their tags and points. Equal sets of attributes are kept once.
#[derive(Default)]
struct Ways {
    /// Attributes and name.
    list: Vec<(u32, u32)>,
    attrs: Vec<WayAttr>,
    known: HashMap<WayAttr, u32>,
}

impl Ways {
    fn push(&mut self, a: WayAttr, name: u32) {
        let n = *self.known.entry(a).or_insert_with(|| {
            self.attrs.push(a);
            self.attrs.len() as u32 - 1
        });
        self.list.push((n, name));
    }

    fn attr(&self, way: u32) -> &WayAttr {
        &self.attrs[self.list[way as usize].0 as usize]
    }
}

const MISSING: Coord = Coord::new(i32::MIN, i32::MIN);

fn hilbert_key(c: Coord) -> u64 {
    // Longitude and latitude in 1e-7 degrees fit 32 bits after the shift.
    let q = |v: i32| (v as u32) ^ 0x8000_0000;
    hilbert::encode(32, q(c.lon), q(c.lat))
}

pub fn read(
    path: &Path,
    terrain: Option<&Path>,
    sizes: cut::Sizes,
    progress: &(dyn Fn(&str, f32) + Sync),
) -> anyhow::Result<Network> {
    let pbf = PbfFile::open(path)?;

    progress("restrictions", 0.0);
    let mut raw = Vec::new();
    let mut lines = gates::Lines::default();
    pbf.for_each_ordered(Want::RELATIONS, |b| {
        for r in &b.relations {
            lines.relation(b.relation_tags(r), b.members(r));
            let members: Vec<_> = b
                .members(r)
                .iter()
                .map(|m| (m.kind, m.id, b.role(m)))
                .collect();
            restriction(b.relation_tags(r), &members, &mut raw);
        }
        Ok(())
    })?;
    let mentioned: HashSet<i64> = raw
        .iter()
        .flat_map(|r| [r.from, r.to].into_iter().chain(r.via_ways.iter().copied()))
        .collect();

    progress("ways", 0.0);
    let mut ways = Ways::default();
    let mut starts: Vec<u32> = vec![0];
    let mut refs: Vec<i64> = Vec::new();
    let mut way_of: HashMap<i64, u32> = HashMap::new();
    let mut names = Names::default();
    let mut rules: HashMap<u32, truck::Rules> = HashMap::new();
    let mut skipped = 0;
    pbf.for_each_ordered(Want::WAYS, |b| {
        for w in &b.ways {
            // Borders are often drawn by ways without tags.
            let t = b.way_tags(w);
            let line = b.way_refs(w);
            if line.len() < 2 {
                continue;
            }
            lines.way(w.id, t, line);
            let Some((a, truck)) = tags::way(t) else {
                continue;
            };
            skipped += truck.skipped as usize;
            if [truck.hard, truck.through]
                .concat()
                .iter()
                .any(|l| !l.is_none())
            {
                rules.insert(ways.list.len() as u32, truck);
            }
            if mentioned.contains(&w.id) {
                way_of.insert(w.id, ways.list.len() as u32);
            }
            ways.push(a, names.intern(t));
            let begin = refs.len();
            for &r in line {
                if refs.len() == begin || refs.last() != Some(&r) {
                    refs.push(r);
                }
            }
            if refs.len() > u32::MAX as usize {
                return Err(PbfError::Broken("too many road points for one graph"));
            }
            starts.push(refs.len() as u32);
        }
        Ok(())
    })?;

    progress("points", 0.0);
    // Points used twice, or ending a way, are junctions.
    let mut ids = refs.clone();
    ids.par_sort_unstable();
    let mut junction = Vec::new();
    let mut n = 0;
    let mut i = 0;
    while i < ids.len() {
        let run = ids[i..].iter().take_while(|v| **v == ids[i]).count();
        ids[n] = ids[i];
        junction.push(run > 1);
        n += 1;
        i += run;
    }
    ids.truncate(n);
    ids.shrink_to_fit();
    let refs: Vec<u32> = refs
        .into_par_iter()
        .map(|r| ids.partition_point(|v| *v < r) as u32)
        .collect();
    for w in starts.windows(2) {
        if w[1] > w[0] {
            junction[refs[w[0] as usize] as usize] = true;
            junction[refs[w[1] as usize - 1] as usize] = true;
        }
    }
    lines.sort();
    let mut coords = vec![MISSING; ids.len()];
    let mut flags: HashMap<u32, u16> = HashMap::new();
    let mut narrow: HashMap<u32, Limits> = HashMap::new();
    let mut at = 0usize;
    let mut last = i64::MIN;
    pbf.for_each_ordered(Want::NODES, |b| {
        for p in &b.nodes {
            if p.id < last {
                at = ids.partition_point(|v| *v < p.id);
            }
            last = p.id;
            lines.node(p.id, p.coord);
            while at < ids.len() && ids[at] < p.id {
                at += 1;
            }
            if ids.get(at) == Some(&p.id) {
                coords[at] = p.coord;
                let t = b.node_tags(p);
                if !t.is_empty() {
                    let f = tags::node(t);
                    if f != 0 {
                        flags.insert(at as u32, f);
                        junction[at] = true;
                    }
                    let l = truck::node(t);
                    if !l.is_none() {
                        narrow.insert(at as u32, l);
                        junction[at] = true;
                    }
                }
            }
        }
        Ok(())
    })?;
    drop(pbf);
    // Of the numbers in the source only these are needed later.
    let place = |id: i64| ids.binary_search(&id).ok().map(|i| i as u32);
    let via: HashMap<i64, u32> = (raw.iter().filter_map(|r| r.via_node))
        .filter_map(|id| Some((id, place(id)?)))
        .collect();
    let gates: HashMap<[u32; 2], [i64; 2]> = {
        let index = lines.index();
        (0..ways.list.len())
            .into_par_iter()
            .flat_map_iter(|w| refs[starts[w] as usize..starts[w + 1] as usize].windows(2))
            .filter(|w| {
                let [a, b] = [coords[w[0] as usize], coords[w[1] as usize]];
                a != MISSING && b != MISSING && index.crossed(a, b)
            })
            .map(|w| ([w[0], w[1]], [ids[w[0] as usize], ids[w[1] as usize]]))
            .collect()
    };
    for p in gates.keys().flatten() {
        junction[*p as usize] = true;
    }
    let points = ids.len();
    drop(ids);

    progress("segments", 0.0);
    let mut pieces: Vec<Piece> = Vec::new();
    for (way, w) in starts.windows(2).enumerate() {
        let mut first: Option<u32> = None;
        for i in w[0]..w[1] {
            let p = refs[i as usize] as usize;
            // Points outside the extract break the way.
            if coords[p] == MISSING {
                if let Some(f) = first.take()
                    && i - 1 > f
                {
                    junction[refs[i as usize - 1] as usize] = true;
                    pieces.push(Piece {
                        way: way as u32,
                        first: f,
                        last: i - 1,
                    });
                }
                continue;
            }
            match first {
                None => {
                    junction[p] = true;
                    first = Some(i);
                }
                Some(f) if junction[p] || i + 1 == w[1] => {
                    pieces.push(Piece {
                        way: way as u32,
                        first: f,
                        last: i,
                    });
                    first = Some(i);
                }
                Some(_) => {}
            }
        }
    }
    anyhow::ensure!(!pieces.is_empty(), "the file has no roads");
    anyhow::ensure!(
        pieces.len() < 1 << 28,
        "too many road segments for one graph"
    );
    // Neighbours on the map become neighbours on disk: junctions and segments
    // are stored by the cells of the network they are in.
    drop(junction);
    let ends = |p: &Piece| [p.first, p.last].map(|r| refs[r as usize] as usize);
    let mut number = vec![u32::MAX; points];
    for p in &pieces {
        for v in ends(p) {
            number[v] = 0;
        }
    }
    let order: Vec<u32> = {
        let mut keys: Vec<(u64, u32)> = (number.par_iter().enumerate())
            .filter(|(_, n)| **n == 0)
            .map(|(p, _)| (hilbert_key(coords[p]), p as u32))
            .collect();
        keys.par_sort_unstable();
        keys.into_iter().map(|k| k.1).collect()
    };
    for (&p, i) in order.iter().zip(0..) {
        number[p as usize] = i;
    }
    progress("cells", 0.0);
    let cells = {
        let places: Vec<[i32; 2]> = (order.par_iter())
            .map(|p| [coords[*p as usize].lon, coords[*p as usize].lat])
            .collect();
        let edges = pieces.par_iter().map(|p| ends(p).map(|p| number[p]));
        cut::cut(&places, edges.collect(), sizes)
    };
    let mut leaves: Vec<[u32; 2]> = Vec::with_capacity(cells.sizes.len() + 1);
    let mut leaf_of = vec![0u32; order.len() + cells.sizes.len() * ROWS];
    let mut net = Network {
        limits: vec![Limits::NONE],
        conditions_skipped: skipped,
        ..Network::default()
    };
    let mut known = HashMap::from([(Limits::NONE, 0u32)]);
    let mut number_of = |l: Limits, list: &mut Vec<Limits>| {
        *known.entry(l).or_insert_with(|| {
            list.push(l);
            list.len() as u32 - 1
        })
    };
    let mut rest = &cells.order[..];
    for (size, leaf) in cells.sizes.iter().zip(0..) {
        let own;
        (own, rest) = rest.split_at(*size as usize);
        leaves.push([net.nodes.len() as u32, 0]);
        for &i in own {
            let p = order[i as usize];
            let v = net.nodes.len() as u32;
            number[p as usize] = v;
            leaf_of[v as usize] = leaf;
            let c = coords[p as usize];
            net.nodes.push([c.lon, c.lat]);
            net.node_flags.push(flags.get(&p).copied().unwrap_or(0));
            if let Some(l) = narrow.get(&p) {
                let l = number_of(*l, &mut net.limits);
                net.passage.insert(v, l);
                net.node_flags[v as usize] |= node::PASSAGE;
            }
        }
        // Unused numbers up to the next page.
        let last = net.nodes[net.nodes.len() - 1];
        net.nodes
            .resize(net.nodes.len().next_multiple_of(ROWS), last);
        net.node_flags.resize(net.nodes.len(), node::UNUSED);
    }
    leaves.push([net.nodes.len() as u32, 0]);
    net.starts = cells.starts;
    drop(order);
    let mut keys: Vec<(u64, u32)> = (pieces.par_iter().enumerate())
        .map(|(i, p)| {
            let line = &refs[p.first as usize..=p.last as usize];
            let [a, b] = ends(p).map(|p| leaf_of[number[p] as usize]);
            // Roads to other cells come first: their numbers are far apart.
            let near = hilbert_key(coords[line[line.len() / 2] as usize]) >> 20;
            (
                u64::from(a) << 45 | u64::from(a == b) << 44 | near,
                i as u32,
            )
        })
        .collect();
    drop(leaf_of);
    keys.par_sort_unstable();
    let mut slots: Vec<Piece> = Vec::with_capacity(keys.len() + leaves.len() * ROWS / 2);
    let mut keys = keys.into_iter().peekable();
    for leaf in 0..leaves.len() as u32 {
        slots.resize(slots.len().next_multiple_of(ROWS), Piece::HOLE);
        leaves[leaf as usize][1] = slots.len() as u32;
        while let Some((_, i)) = keys.next_if(|k| k.0 >> 45 == u64::from(leaf)) {
            slots.push(pieces[i as usize]);
        }
    }
    drop(keys);
    let pieces = slots;
    net.leaves = leaves;

    // Geometry, lengths and bearings.
    progress("shapes", 0.0);
    let in_town = settlements(&pieces, &ways, &refs, &coords);
    net.segs.reserve_exact(pieces.len());
    net.heads.reserve_exact(pieces.len());
    let mut leaf = 0;
    for chunk in pieces.chunks(1 << 16) {
        let shapes: Vec<Shape> = (chunk.par_iter())
            .map(|p| shape(p, &refs, &coords))
            .collect();
        for (p, s) in chunk.iter().zip(shapes) {
            while net.leaves[leaf + 1][1] as usize <= net.segs.len() {
                leaf += 1;
            }
            let geom = u32::try_from(net.geom.len())?;
            anyhow::ensure!(geom < 1 << 31, "too many road points for one graph");
            if p.is_hole() {
                let n = net.leaves[leaf][0];
                net.segs.push(Seg {
                    from: n,
                    to: n,
                    geom: geom << 1,
                    flags: flag::UNUSED,
                    ..Seg::default()
                });
                net.heads.push([0; 2]);
                continue;
            }
            let a = ways.attr(p.way);
            let mid = coords[refs[((p.first + p.last) / 2) as usize] as usize];
            let in_town = in_town.contains(&cell(mid));
            let ends = ends(p);
            let mut seg = Seg {
                from: number[ends[0]],
                to: number[ends[1]],
                geom: geom << 1 | u32::from(!s.points.is_empty()),
                len_cm: s.len_cm,
                name: ways.list[p.way as usize].1,
                flags: a.flags,
                class: a.class,
                ..Seg::default()
            };
            net.geom.extend_from_slice(&s.points);
            if in_town {
                seg.flags |= flag::URBAN;
            }
            if let Some(ids) = gates.get(&ends.map(|e| e as u32)) {
                net.gates.push((net.segs.len() as u32, *ids));
            }
            // A published crossing time describes the whole way.
            let ferry = (a.crossing > 0).then(|| {
                let w = p.way as usize;
                let line = &refs[starts[w] as usize..starts[w + 1] as usize];
                let m: f64 = line
                    .windows(2)
                    .map(|w| (coords[w[0] as usize], coords[w[1] as usize]))
                    .filter(|(a, b)| *a != MISSING && *b != MISSING)
                    .map(|(a, b)| geodesy::distance(a, b))
                    .sum();
                (m / f64::from(a.crossing) * 3.6).clamp(1.0, 50.0)
            });
            for profile in 0..cost::PROFILES {
                for dir in 0..2 {
                    if a.open >> (profile * 2 + dir) & 1 == 0 {
                        continue;
                    }
                    seg.speed[profile * 2 + dir] = match (profile, ferry) {
                        (cost::CAR | cost::TRUCK, Some(v)) => v.round() as u8,
                        (_, Some(v)) => (v * 5.0).round() as u8,
                        (cost::CAR, None) => tags::car_speed(a, dir, in_town),
                        (cost::TRUCK, None) => tags::truck_speed(a, dir, in_town),
                        (cost::FOOT, None) => a.foot,
                        _ => a.bike,
                    };
                }
            }
            if let Some(r) = rules.get(&p.way) {
                for dir in 0..2 {
                    seg.limit[dir] = number_of(r.hard[dir], &mut net.limits);
                    let l = number_of(r.through[dir], &mut net.limits);
                    if l != 0 && seg.speed[cost::TRUCK * 2 + dir] > 0 {
                        seg.flags |= flag::THROUGH;
                        net.through
                            .insert(net.segs.len() as u32 * 2 + dir as u32, l);
                    }
                }
            }
            net.segs.push(seg);
            net.heads.push(s.heads);
        }
    }
    net.geom.extend_from_slice(&[0; 8]);
    drop(refs);
    drop(coords);
    let via: HashMap<i64, u32> = (via.into_iter())
        .map(|(id, p)| (id, number[p as usize]))
        .collect();
    drop(number);
    names.arrange(&mut net);

    progress("adjacency", 0.0);
    let mut index = vec![0u32; net.nodes.len() + 1];
    let used = |s: &&Seg| s.flags & flag::UNUSED == 0;
    for s in net.segs.iter().filter(used) {
        index[s.from as usize + 1] += 1;
        index[s.to as usize + 1] += 1;
    }
    for i in 1..index.len() {
        index[i] += index[i - 1];
    }
    let mut fill = index.clone();
    net.adj = vec![0; index[index.len() - 1] as usize];
    for (i, s) in net.segs.iter().enumerate().filter(|(_, s)| used(s)) {
        for (n, d) in [(s.from, 0), (s.to, 1)] {
            let at = &mut fill[n as usize];
            net.adj[*at as usize] = i as u32 * 2 + d;
            *at += 1;
        }
    }
    net.adj_index = index;

    // Restrictions.
    let used: HashSet<u32> = way_of.values().copied().collect();
    let mut segs_of: HashMap<u32, Vec<u32>> = HashMap::new();
    for (i, p) in pieces.iter().enumerate() {
        if !p.is_hole() && used.contains(&p.way) {
            segs_of.entry(p.way).or_default().push(i as u32);
        }
    }
    drop(pieces);
    let none = Vec::new();
    let find = |id: i64| {
        way_of
            .get(&id)
            .and_then(|w| segs_of.get(w))
            .unwrap_or(&none)
    };
    for r in &raw {
        let via = match r.via_node.map(|id| via.get(&id)) {
            Some(None | Some(&u32::MAX)) => continue, // Not on our roads.
            Some(v) => v.copied(),
            None => None,
        };
        let mut via_ways = Vec::new();
        for id in &r.via_ways {
            via_ways.push(find(*id).as_slice());
        }
        for i in 0..cost::PROFILES {
            if r.who[i] {
                match resolve(&net, i, r, find(r.from), via, &via_ways, find(r.to)) {
                    Some(list) => {
                        net.forbidden[i].extend(list);
                        net.restrictions += usize::from(i == 0);
                    }
                    None => net.restrictions_skipped += usize::from(i == 0),
                }
            }
        }
    }
    for f in &mut net.forbidden {
        f.sort_unstable();
        f.dedup();
    }
    for i in 0..cost::PROFILES {
        for f in std::mem::take(&mut net.forbidden[i]) {
            for d in &f[..f.len() - 1] {
                let n = net.ends(*d).1;
                net.node_flags[n as usize] |= node::RULE;
            }
            net.forbidden[i].push(f);
        }
    }
    progress("zones", 0.0);
    crate::states::enclose(&mut net);
    match terrain {
        Some(path) => {
            progress("heights", 0.0);
            let (grades, stats) = heights::grades(&net, path)?;
            net.grades = grades;
            net.terrain = Some(stats);
        }
        // Graphs without heights stay what they were.
        None => net
            .segs
            .iter_mut()
            .for_each(|s| s.flags &= !flag::STRUCTURE),
    }
    Ok(net)
}

#[derive(Default)]
struct Shape {
    len_cm: u32,
    /// See `Network::heads`.
    heads: [u8; 2],
    /// Inner points as they are stored.
    points: Vec<u8>,
}

fn shape(p: &Piece, refs: &[u32], coords: &[Coord]) -> Shape {
    if p.is_hole() {
        return Shape::default();
    }
    let line: Vec<Coord> = refs[p.first as usize..=p.last as usize]
        .iter()
        .map(|r| coords[*r as usize])
        .collect();
    let mut points = Vec::new();
    if line.len() > 2 {
        crate::format::pack_points(&line[..line.len() - 1], &mut points);
    }
    let turn = |deg: f32| (deg * 256.0 / 360.0).round() as u32 as u8;
    Shape {
        len_cm: (geodesy::length(&line) * 100.0).round() as u32,
        heads: [head(line.iter()), head(line.iter().rev())].map(turn),
        points,
    }
}

/// Bearing towards the point about 15 m away: the very first metres of a
/// street often bend for drawing reasons.
fn head<'a>(mut line: impl Iterator<Item = &'a Coord>) -> f32 {
    let Some(&start) = line.next() else {
        return 0.0;
    };
    let mut end = start;
    for &p in line {
        end = p;
        if geodesy::haversine(start, p) >= 15.0 {
            break;
        }
    }
    geodesy::bearing(start, end) as f32
}

/// Grid cell of about 550 m at the latitudes of Kazakhstan.
fn cell(c: Coord) -> (i32, i32) {
    (c.lon.div_euclid(75_000), c.lat.div_euclid(50_000))
}

/// Cells inside settlements: OSM rarely says that a limit of 60 km/h applies
/// because of the settlement, but streets with houses give it away.
fn settlements(
    pieces: &[Piece],
    ways: &Ways,
    refs: &[u32],
    coords: &[Coord],
) -> HashSet<(i32, i32)> {
    use crate::format::class;
    let mut metres: HashMap<(i32, i32), f32> = HashMap::new();
    for p in pieces.iter().filter(|p| !p.is_hole()) {
        let c = ways.attr(p.way).class;
        if c == class::RESIDENTIAL || c == class::LIVING_STREET {
            let line = &refs[p.first as usize..=p.last as usize];
            let mid = coords[line[(line.len() - 1) / 2] as usize];
            let place = |r: u32| coords[r as usize];
            let m: f64 = (line.windows(2))
                .map(|w| geodesy::distance(place(w[0]), place(w[1])))
                .sum();
            *metres.entry(cell(mid)).or_default() += m as f32;
        }
    }
    let around = |c: (i32, i32)| -> f32 {
        (-1..=1)
            .flat_map(|x| (-1..=1).map(move |y| (c.0 + x, c.1 + y)))
            .filter_map(|c| metres.get(&c))
            .sum()
    };
    metres
        .keys()
        .flat_map(|c| (-1..=1).flat_map(move |x| (-1..=1).map(move |y| (c.0 + x, c.1 + y))))
        .collect::<HashSet<_>>()
        .into_iter()
        .filter(|c| around(*c) >= 1500.0)
        .collect()
}

/// Turns a restriction into forbidden sequences. `None`: ambiguous.
fn resolve(
    net: &Network,
    profile: usize,
    r: &RawRestriction,
    from: &[u32],
    via: Option<u32>,
    via_ways: &[&[u32]],
    to: &[u32],
) -> Option<Vec<Vec<u32>>> {
    let directed = |segs: &[u32]| -> Vec<u32> {
        segs.iter()
            .flat_map(|s| [s * 2, s * 2 + 1])
            .filter(|d| net.open(*d, profile))
            .collect()
    };
    let (from, to) = (directed(from), directed(to));
    let mut paths: Vec<Vec<u32>> = Vec::new();
    if let Some(v) = via {
        for &a in from.iter().filter(|a| net.ends(**a).1 == v) {
            for &b in to.iter().filter(|b| net.ends(**b).0 == v) {
                if a ^ 1 != b || r.kind == Kind::UTurn {
                    paths.push(vec![a, b]);
                }
            }
        }
    } else {
        // Walk along the via ways from every end of the `from` way.
        let inner: HashMap<u32, usize> = via_ways
            .iter()
            .enumerate()
            .flat_map(|(i, w)| directed(w).into_iter().map(move |d| (d, i)))
            .collect();
        for &a in &from {
            let mut stack = vec![vec![a]];
            while let Some(path) = stack.pop() {
                let last = path[path.len() - 1];
                let end = net.ends(last).1;
                let covered: HashSet<usize> = path[1..].iter().map(|d| inner[d]).collect();
                if covered.len() == via_ways.len() {
                    for &b in to.iter().filter(|b| net.ends(**b).0 == end) {
                        if last ^ 1 != b {
                            let mut p = path.clone();
                            p.push(b);
                            paths.push(p);
                        }
                    }
                }
                if path.len() > 12 || stack.len() > 64 {
                    continue;
                }
                for &d in net.leaving(end) {
                    if inner.contains_key(&d) && d ^ 1 != last && !path.contains(&d) {
                        let mut p = path.clone();
                        p.push(d);
                        stack.push(p);
                    }
                }
            }
        }
    }
    let total = |p: &Vec<u32>| normalize(p.windows(2).map(|w| net.angle(w[0], w[1])).sum());
    if paths.len() > 1 && r.kind != Kind::Any {
        paths.retain(|p| r.kind.fits(total(p)));
    }
    if paths.is_empty() {
        return if from.is_empty() || to.is_empty() {
            Some(Vec::new()) // Closed for this profile anyway.
        } else {
            None
        };
    }
    // Several readings are fine when they agree about the approach.
    let approach = &paths[0][..paths[0].len() - 1];
    if r.only && !paths.iter().all(|p| p[..p.len() - 1] == *approach) {
        return None;
    }
    if !r.only {
        return Some(paths);
    }
    let allowed: HashSet<u32> = paths.iter().filter_map(|p| p.last().copied()).collect();
    let end = net.ends(approach[approach.len() - 1]).1;
    Some(
        net.leaving(end)
            .iter()
            .filter(|d| !allowed.contains(d) && net.open(**d, profile))
            .map(|d| {
                let mut p = approach.to_vec();
                p.push(*d);
                p
            })
            .collect(),
    )
}

// ------------------------------------------------------------------- names --

/// Deduplicated records: name, name:kk, name:ru, name:en, ref.
struct Names {
    known: HashMap<Vec<u8>, u32>,
    index: Vec<u32>,
    data: Vec<u8>,
}

impl Default for Names {
    fn default() -> Self {
        // Record 0 is the empty name.
        Self {
            known: HashMap::new(),
            index: vec![0],
            data: vec![0; 5],
        }
    }
}

impl Names {
    fn intern(&mut self, t: Tags) -> u32 {
        let name = t.get("name").unwrap_or("");
        let own = |v: Option<&str>| v.filter(|v| *v != name).unwrap_or("").to_owned();
        let parts = [
            name.to_owned(),
            own(t.get("name:kk")),
            own(t.get("name:ru")),
            own(t.get("name:en").or_else(|| t.get("int_name"))),
            t.get("ref").unwrap_or("").to_owned(),
        ];
        if parts.iter().all(String::is_empty) {
            return 0;
        }
        let mut rec = Vec::new();
        for p in &parts {
            varint::put_bytes(&mut rec, p.trim().as_bytes());
        }
        if let Some(&i) = self.known.get(&rec) {
            return i;
        }
        let i = self.index.len() as u32;
        self.index.push(self.data.len() as u32);
        self.data.extend_from_slice(&rec);
        self.known.insert(rec, i);
        i
    }
}

impl Names {
    /// Numbers names in the order of the segments: neighbours, which often
    /// share them, get close numbers.
    fn arrange(self, net: &mut Network) {
        let mut number = vec![0u32; self.index.len()];
        net.name_index = vec![0];
        net.names = vec![0; 5];
        for s in net.segs.iter_mut().filter(|s| s.name != 0) {
            let old = s.name as usize;
            if number[old] == 0 {
                number[old] = net.name_index.len() as u32;
                net.name_index.push(net.names.len() as u32);
                let at = self.index[old] as usize;
                let end = self
                    .index
                    .get(old + 1)
                    .map_or(self.data.len(), |e| *e as usize);
                net.names.extend_from_slice(&self.data[at..end]);
            }
            s.name = number[old];
        }
    }
}

/// True when a junction blocks the profile.
pub fn blocked(flags: u16, profile: usize) -> bool {
    flags & node::block(profile) != 0
}
