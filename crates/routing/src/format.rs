//! Layout of `graph.jgf`. Described in `docs/ROUTING.md`; numbers here are
//! part of the file format.

use crate::cells::{Index, Level, Map};
use crate::cost::{FOOT, TRUCK};
use crate::pages::{self, Pages};
use crate::roads::Rules;
use crate::table::Table;
use crate::vehicle::Limits;
use bytemuck::{Pod, Zeroable};
use geocore::Coord;
use geocore::varint::{self, Cursor};
use geoformat::Container;
use std::sync::atomic::{AtomicU64, Ordering};

/// Version of the sections below, stored in `META`.
pub const SCHEMA: u32 = 1;
/// The same with slopes ([`tag::GRADES`]). A program that ignores them would
/// answer wrongly, so it must refuse the file.
pub const SCHEMA_TERRAIN: u32 = 2;
/// Packed arcs, trucks, slopes when [`tag::GRADES`] is there.
pub const SCHEMA_PACKED: u32 = 3;
/// Numbers in pages, cells instead of a hierarchy. The only one that is
/// written now; the others are still read.
pub const SCHEMA_CELLS: u32 = 4;

/// Road classes, from the most to the least important.
pub mod class {
    pub const MOTORWAY: u8 = 0;
    pub const TRUNK: u8 = 1;
    pub const PRIMARY: u8 = 2;
    pub const SECONDARY: u8 = 3;
    pub const TERTIARY: u8 = 4;
    pub const UNCLASSIFIED: u8 = 5;
    pub const RESIDENTIAL: u8 = 6;
    pub const LIVING_STREET: u8 = 7;
    pub const SERVICE: u8 = 8;
    pub const TRACK: u8 = 9;
    pub const PEDESTRIAN: u8 = 10;
    pub const CYCLEWAY: u8 = 11;
    pub const FOOTWAY: u8 = 12;
    pub const PATH: u8 = 13;
    pub const STEPS: u8 = 14;
    pub const FERRY: u8 = 15;
}

/// Segment flags.
pub mod flag {
    pub const ROUNDABOUT: u32 = 1;
    // The three avoidable kinds are adjacent: see `Seg::kinds`.
    pub const UNPAVED: u32 = 1 << 1;
    pub const FERRY: u32 = 1 << 2;
    pub const MOTORWAY: u32 = 1 << 3;
    pub const LINK: u32 = 1 << 4;
    /// Shifted by the profile number: only for the ends of a route. Trucks
    /// came later and have a bit of their own, see `restricted`.
    const RESTRICTED: u32 = 1 << 5;
    pub const URBAN: u32 = 1 << 8;
    /// On a bridge or in a tunnel; only in graphs with slopes.
    pub const STRUCTURE: u32 = 1 << 9;
    const RESTRICTED_TRUCK: u32 = 1 << 10;
    /// Some trucks may come here only to an address.
    pub const THROUGH: u32 = 1 << 11;

    pub fn restricted(profile: usize) -> u32 {
        if profile == super::TRUCK {
            RESTRICTED_TRUCK
        } else {
            RESTRICTED << profile
        }
    }
}

/// Junction flags.
pub mod node {
    pub const SIGNAL_FORWARD: u16 = 1;
    pub const SIGNAL_BACKWARD: u16 = 1 << 1;
    pub const BLOCK_CAR: u16 = 1 << 2;
    pub const BLOCK_FOOT: u16 = 1 << 3;
    pub const BLOCK_BIKE: u16 = 1 << 4;
    pub const PRIVATE_CAR: u16 = 1 << 5;
    pub const PRIVATE_FOOT: u16 = 1 << 6;
    pub const GATE: u16 = 1 << 7;
    pub const TOLL: u16 = 1 << 8;
    pub const BORDER: u16 = 1 << 9;
    pub const BLOCK_TRUCK: u16 = 1 << 10;
    pub const PRIVATE_TRUCK: u16 = 1 << 11;
    /// Some turn here may be forbidden.
    pub const RULE: u16 = 1 << 12;
    /// Not every truck passes what stands here.
    pub const PASSAGE: u16 = 1 << 13;

    pub fn block(profile: usize) -> u16 {
        [BLOCK_CAR, BLOCK_FOOT, BLOCK_BIKE, BLOCK_TRUCK][profile]
    }
}

/// A piece of road between two junctions. A *directed* segment is
/// `segment * 2 + direction`, direction 1 being against the geometry.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seg {
    pub from: u32,
    pub to: u32,
    /// Offset of the inner points in `GEOM`, in 4-byte units; 0 — none. In
    /// files with cells see [`PAGE_COLUMNS`].
    pub geom: u32,
    pub len_cm: u32,
    pub name: u32,
    pub flags: u32,
    /// `profile * 2 + direction`; 0 — closed. Cars and trucks: km/h, others:
    /// 0.2 km/h.
    pub speed: [u8; 8],
    pub class: u8,
    /// By direction: number of what a truck may be to get here at all.
    pub limit: [u32; 2],
}

/// Columns of the table of segments: `from`, `to`, `geom`, `len_cm`, `name`
/// and the number of the [`Attr`]: what differs from one to another ...
pub const SEG_COLUMNS: usize = 6;

/// ... and what thousands of them share.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Pod, Zeroable)]
pub struct Attr {
    pub flags: u32,
    pub limit: [u32; 2],
    pub speed: [u8; 8],
    pub class: u8,
    pub reserved: [u8; 3],
}

/// A segment of the schemas 1 and 2, which have no trucks.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct OldSeg {
    from: u32,
    to: u32,
    geom: u32,
    len_cm: u32,
    name: u32,
    flags: u32,
    speed: [u8; 6],
    class: u8,
    reserved: u8,
}

#[derive(Clone, Copy)]
pub enum Segs<'a> {
    Old(&'a [OldSeg]),
    Packed(Table<'a>, &'a [Attr]),
    /// With the lists that the last two columns are numbers in.
    Paged(Pages<'a>, &'a [Attr], &'a [u16]),
}

/// Columns of the paged table of segments: `from`, `to`, place of the inner
/// points, `len_cm`, name, number of the [`Attr`], number of the `SNAP` bits.
/// The place and the name are doubled, and one is added if there is any: a
/// segment without them keeps the last value and does not widen the column.
pub const PAGE_COLUMNS: usize = 7;

impl Segs<'_> {
    pub fn len(&self) -> usize {
        match self {
            Self::Old(s) => s.len(),
            Self::Packed(s, _) => s.len(),
            Self::Paged(s, ..) => s.len(),
        }
    }

    pub fn get(&self, i: usize) -> Result<Seg, Damaged> {
        match self {
            Self::Old(list) => {
                let s = list.get(i).ok_or(Damaged)?;
                let mut speed = [0; 8];
                speed[..6].copy_from_slice(&s.speed);
                Ok(Seg {
                    from: s.from,
                    to: s.to,
                    geom: s.geom,
                    len_cm: s.len_cm,
                    name: s.name,
                    flags: s.flags,
                    speed,
                    class: s.class,
                    limit: [0; 2],
                })
            }
            Self::Packed(list, attrs) => {
                let get = |c: usize| list.get(i, c).ok_or(Damaged);
                let a = attrs.get(get(5)? as usize).ok_or(Damaged)?;
                Ok(Seg {
                    from: get(0)?,
                    to: get(1)?,
                    geom: get(2)?,
                    len_cm: get(3)?,
                    name: get(4)?,
                    flags: a.flags,
                    speed: a.speed,
                    class: a.class,
                    limit: a.limit,
                })
            }
            Self::Paged(list, attrs, _) => {
                let [from, to, geom, len_cm, name, attr] = list.row(i).ok_or(Damaged)?;
                let a = attrs.get(attr as usize).ok_or(Damaged)?;
                Ok(Seg {
                    from,
                    to,
                    geom,
                    len_cm,
                    name: if name & 1 == 0 { 0 } else { name >> 1 },
                    flags: a.flags,
                    speed: a.speed,
                    class: a.class,
                    limit: a.limit,
                })
            }
        }
    }
}

impl Seg {
    /// Avoidable kinds: 1 — unpaved, 2 — ferry, 4 — motorway.
    pub fn kinds(&self) -> u32 {
        (self.flags >> 1) & 7
    }

    pub fn restricted(&self, profile: usize) -> bool {
        self.flags & flag::restricted(profile) != 0
    }

    pub fn metres(&self) -> f64 {
        f64::from(self.len_cm) / 100.0
    }
}

/// An arc of a contraction hierarchy, stored at its lower end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Arc {
    /// The higher state.
    pub to: u32,
    /// Weight in 0.1 s, shifted by [`Arc::BITS`], and flags.
    pub packed: u32,
    /// Shortcut: the lowest state it passes. Otherwise the directed segment
    /// travelled, or [`NONE`].
    pub mid: u32,
    /// Number of the smallest limits on the way; 0 — none are known.
    pub limit: u32,
}

/// An arc of the schemas 1 and 2.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Pod, Zeroable)]
pub struct OldArc {
    to: u32,
    packed: u32,
    mid: u32,
}

pub const NONE: u32 = u32::MAX;

impl Arc {
    pub const BITS: u32 = 6;
    /// Travel from the owner to `to`.
    pub const FORWARD: u32 = 1;
    /// Travel from `to` to the owner.
    pub const BACKWARD: u32 = 2;
    pub const SHORTCUT: u32 = 4;
    pub const KIND_SHIFT: u32 = 3;
    /// 77 days: larger weights are treated as unreachable.
    pub const MAX_WEIGHT: u32 = (1 << (32 - Self::BITS)) - 1;

    pub fn weight(&self) -> u32 {
        self.packed >> Self::BITS
    }

    pub fn kinds(&self) -> u32 {
        (self.packed >> Self::KIND_SHIFT) & 7
    }

    pub fn has(&self, bit: u32) -> bool {
        self.packed & bit != 0
    }
}

/// Which part of a route a state belongs to: streets closed to through
/// traffic exist twice, for the beginning and for the end.
pub mod phase {
    pub const OPEN: u32 = 0;
    pub const START: u32 = 1;
    pub const END: u32 = 2;
}
pub const PHASE_SHIFT: u32 = 30;
pub const STATE_MASK: u32 = (1 << PHASE_SHIFT) - 1;

/// Bit in `SNAP`: a route may start (`end == 0`) or finish on the directed
/// segment, i.e. it is connected to a large part of the network.
pub fn snap_bit(profile: usize, dir: usize, end: usize) -> u16 {
    1 << (profile * 4 + dir * 2 + end)
}

/// Fan-out of the segment tree.
pub const TREE: usize = 16;

/// Sizes of the tree levels, leaves first; the last level has one box.
pub fn tree_levels(segments: usize) -> Vec<usize> {
    let mut out = Vec::new();
    let mut n = segments;
    while n > 1 || out.is_empty() {
        n = n.div_ceil(TREE);
        out.push(n);
        if n == 0 {
            break;
        }
    }
    out
}

pub mod tag {
    pub const META: [u8; 4] = *b"META";
    pub const NODES: [u8; 4] = *b"NODE";
    pub const NODE_FLAGS: [u8; 4] = *b"NFLG";
    pub const ADJ_INDEX: [u8; 4] = *b"NIDX";
    pub const ADJ: [u8; 4] = *b"NOUT";
    pub const SEGS: [u8; 4] = *b"SEGS";
    pub const GEOM: [u8; 4] = *b"GEOM";
    pub const HEADS: [u8; 4] = *b"HEAD";
    pub const SNAP: [u8; 4] = *b"SNAP";
    pub const TREE: [u8; 4] = *b"TREE";
    /// Optional: time factors for slopes, `[u16; 4]` per segment.
    pub const GRADES: [u8; 4] = *b"GRAD";
    pub const NAME_INDEX: [u8; 4] = *b"NAMI";
    pub const NAMES: [u8; 4] = *b"NAMD";
    /// Schema 3: records shared by the segments, distinct truck limits.
    pub const ATTRS: [u8; 4] = *b"ATTR";
    pub const LIMITS: [u8; 4] = *b"LIMT";
    /// Schema 4. Junctions with their flags in pages, segments in pages with
    /// the list of `SNAP` bits.
    pub const SNAP_SETS: [u8; 4] = *b"SNPS";
    /// The cells, see `cells::Map`.
    pub const CELLS: [u8; 4] = *b"CELL";
    pub const fn parents(level: usize) -> [u8; 4] {
        [b'C', b'E', b'L', b'0' + level as u8]
    }
    /// Forbidden sequences of directed segments: length, segments, ...
    pub const fn rules(profile: usize) -> [u8; 4] {
        [b'R', b'U', b'L', b'0' + profile as u8]
    }
    /// Trucks: limits by directed segment and by junction.
    pub const THROUGH: [u8; 4] = *b"THRU";
    pub const PASSAGE: [u8; 4] = *b"PASS";
    /// Segments that pass a border line, and the numbers their ends have in
    /// OpenStreetMap, `[i64; 2]` each.
    pub const GATES: [u8; 4] = *b"GATE";
    pub const GATE_NODES: [u8; 4] = *b"GATN";
    /// Costs over the cells of a level: `I` — where they begin, `D` — costs.
    pub const fn costs(profile: usize, level: usize, part: u8) -> [u8; 4] {
        [b'0' + profile as u8, b'L', b'0' + level as u8, part]
    }
    /// `part`: `M` key to state, `X` extra states. Schemas 1 and 2: `I` arc
    /// index, `A` arcs. Schema 3: `B` offsets of blocks, `D` packed arcs,
    /// `S` state to key (on foot only for the top), `T` size of the top.
    pub const fn hierarchy(profile: usize, part: u8) -> [u8; 4] {
        [b'C', b'H', b'0' + profile as u8, part]
    }
}

#[derive(Debug, thiserror::Error)]
#[error("the graph file is damaged")]
pub struct Damaged;

/// One column of numbers.
#[derive(Clone, Copy)]
pub enum Column<'a> {
    Plain(&'a [u32]),
    Packed(Table<'a>),
    Paged(Pages<'a>),
}

impl<'a> Column<'a> {
    fn open(
        c: &'a Container,
        t: geoformat::container::Tag,
        packed: bool,
    ) -> geoformat::Result<Self> {
        if !packed {
            return Ok(Self::Plain(c.array(t)?));
        }
        let table = Table::new(c.raw(t)?, 1);
        table
            .map(Self::Packed)
            .ok_or(geoformat::Error::Invalid("a table of the graph is damaged"))
    }

    pub fn len(&self) -> usize {
        match self {
            Self::Plain(v) => v.len(),
            Self::Packed(t) => t.len(),
            Self::Paged(t) => t.len(),
        }
    }

    #[inline]
    pub fn get(&self, i: usize) -> Option<u32> {
        match self {
            Self::Plain(v) => v.get(i).copied(),
            Self::Packed(t) => t.get(i, 0),
            Self::Paged(t) => t.first(i),
        }
    }
}

/// `phase << 30 | state` is packed as a small number, 0 for [`NONE`].
fn unpack_state(v: u32) -> u32 {
    v.checked_sub(1)
        .map_or(NONE, |v| (v & 3) << PHASE_SHIFT | v >> 2)
}

/// States share an offset by this many: with the length in front of every list
/// that costs two bytes for a state instead of four.
const BLOCK: usize = 4;

/// Arcs as they lie in the file.
#[derive(Clone, Copy)]
enum Arcs<'a> {
    Old {
        index: &'a [u32],
        arcs: &'a [OldArc],
    },
    Packed {
        blocks: &'a [u32],
        data: &'a [u8],
        /// Key of every state: the directed segment it has just travelled. On
        /// foot — the junction, and only for the top.
        keys: Column<'a>,
        /// Original arcs name their segment (on foot).
        named: bool,
        /// Arcs may have limits (trucks).
        limited: bool,
    },
}

/// Hierarchy sections of one profile.
#[derive(Clone, Copy)]
pub struct Hierarchy<'a> {
    arcs: Arcs<'a>,
    states: usize,
    /// The last states, this many, form a graph of their own: their arcs lead
    /// only to one another. 0 in old files.
    pub top: u32,
    /// Key (directed segment, or junction on foot) to `phase << 30 | state`.
    map: Column<'a>,
    /// Further states of a key: sorted `[key, phase << 30 | state]`.
    pub extra: &'a [[u32; 2]],
}

#[inline]
fn take(data: &[u8], at: &mut usize) -> Result<u64, Damaged> {
    let mut v = 0u64;
    for shift in (0..64).step_by(7) {
        let b = *data.get(*at).ok_or(Damaged)?;
        *at += 1;
        v |= u64::from(b & 0x7f) << shift;
        if b < 0x80 {
            return Ok(v);
        }
    }
    Err(Damaged)
}

impl<'a> Hierarchy<'a> {
    pub fn count(&self) -> usize {
        self.states
    }

    /// Arcs of a state. `out` is cleared first.
    pub fn arcs_of(&self, state: u32, out: &mut Vec<Arc>) -> Result<(), Damaged> {
        out.clear();
        let i = state as usize;
        match self.arcs {
            Arcs::Old { index, arcs } => {
                let (Some(&a), Some(&b)) = (index.get(i), index.get(i + 1)) else {
                    return Err(Damaged);
                };
                let list = arcs.get(a as usize..b as usize).ok_or(Damaged)?;
                out.extend(list.iter().map(|a| Arc {
                    to: a.to,
                    packed: a.packed,
                    mid: a.mid,
                    limit: 0,
                }));
                Ok(())
            }
            Arcs::Packed {
                blocks,
                data,
                keys,
                named,
                limited,
            } => {
                if i >= self.states {
                    return Err(Damaged);
                }
                let mut at = *blocks.get(i / BLOCK).ok_or(Damaged)? as usize;
                let mut end = at;
                for _ in 0..=i % BLOCK {
                    at = end;
                    let len = take(data, &mut at)?;
                    end = at.checked_add(len as usize).ok_or(Damaged)?;
                }
                let data = data.get(..end).ok_or(Damaged)?;
                let mut to = state;
                while at < end {
                    let head = take(data, &mut at)?;
                    to = u32::try_from(head >> 3)
                        .ok()
                        .and_then(|d| to.checked_add(d))
                        .filter(|t| (*t as usize) < self.states)
                        .ok_or(Damaged)?;
                    // The two directions and `SHORTCUT` have the same bits.
                    let flags = head as u32 & 7;
                    let cost = take(data, &mut at)?;
                    let cost_bits = if limited { 4 } else { 3 };
                    let weight = u32::try_from(cost >> cost_bits).map_err(|_| Damaged)?;
                    if weight > Arc::MAX_WEIGHT || flags & 3 == 0 {
                        return Err(Damaged);
                    }
                    let mid = if flags & Arc::SHORTCUT != 0 {
                        let d = take(data, &mut at)?;
                        u32::try_from(d)
                            .ok()
                            .and_then(|d| state.checked_sub(d))
                            .ok_or(Damaged)?
                    } else if named {
                        // 0 stands for `NONE`.
                        (take(data, &mut at)? as u32).wrapping_sub(1)
                    } else {
                        let end = if flags & Arc::FORWARD != 0 { to } else { state };
                        keys.get(end as usize).ok_or(Damaged)?
                    };
                    let limit = if limited && cost & 8 != 0 {
                        u32::try_from(take(data, &mut at)?).map_err(|_| Damaged)?
                    } else {
                        0
                    };
                    out.push(Arc {
                        to,
                        packed: weight << Arc::BITS | (cost as u32 & 7) << Arc::KIND_SHIFT | flags,
                        mid,
                        limit,
                    });
                }
                Ok(())
            }
        }
    }

    /// Key of one of the top states.
    pub fn top_key(&self, state: u32) -> Option<u32> {
        match self.arcs {
            Arcs::Old { .. } => None,
            Arcs::Packed { keys, .. } => {
                let skipped = self.states - keys.len();
                keys.get((state as usize).checked_sub(skipped)?)
            }
        }
    }

    /// All `(phase, state)` of a key, the starting one first.
    pub fn states(&self, key: u32) -> impl Iterator<Item = (u32, u32)> + 'a {
        let first = self.map.get(key as usize).map(|v| match self.map {
            Column::Plain(_) => v,
            _ => unpack_state(v),
        });
        let first = first.filter(|v| *v != NONE);
        let from = self.extra.partition_point(|e| e[0] < key);
        let more = self.extra[from..]
            .iter()
            .take_while(move |e| e[0] == key)
            .map(|e| e[1]);
        first
            .into_iter()
            .chain(more)
            .map(|v| (v >> PHASE_SHIFT, v & STATE_MASK))
    }
}

/// Junctions: places and flags.
#[derive(Clone, Copy)]
enum Nodes<'a> {
    Plain(&'a [[i32; 2]], &'a [u16]),
    /// Places with the upper bit turned, flags, and in `NOUT` the first of
    /// the roads and how many there are.
    Paged(Pages<'a>),
}

#[derive(Clone, Copy)]
enum Snaps<'a> {
    Plain(&'a [u16]),
    /// In the table of segments.
    Sets,
}

/// Bearings when leaving each end, in 1/256 of a turn.
#[derive(Clone, Copy)]
enum Heads<'a> {
    Plain(&'a [[u8; 2]]),
    /// Both in one number.
    Paged(Pages<'a>),
}

/// Time factors for slopes.
#[derive(Clone, Copy)]
enum Grades<'a> {
    None,
    Plain(&'a [[u16; 4]]),
    Paged(Pages<'a>),
}

#[derive(Clone, Copy)]
enum Boxes<'a> {
    Plain(&'a [[i32; 4]]),
    /// The lower corner with the upper bits turned, the sizes.
    Paged(Pages<'a>),
}

/// Signed numbers in the order of unsigned ones.
pub const TURN: u32 = 1 << 31;
/// Inner points of segments are kept in units of 1e-6 degree, 11 cm.
pub const FINE: i32 = 10;

pub fn coarse(v: i32) -> i32 {
    (v + FINE / 2).div_euclid(FINE)
}

/// Inner points of a segment that begins at the first point: their number,
/// `varint`; width in bits, a byte; then the differences in [`FINE`] units,
/// east and north in turn. 8 bytes must follow the last ones.
pub fn pack_points(line: &[Coord], out: &mut Vec<u8>) {
    let small = line.iter().map(|c| [coarse(c.lon), coarse(c.lat)]);
    let deltas: Vec<u32> = (small.clone().skip(1).zip(small))
        .flat_map(|(b, a)| [b[0] - a[0], b[1] - a[1]])
        .map(|d| (d << 1 ^ d >> 31) as u32)
        .collect();
    let width = 32 - deltas.iter().fold(0, |a, d| a | d).leading_zeros();
    varint::put(out, line.len() as u64 - 1);
    out.push(width as u8);
    let mut bits = crate::pages::Bits::new(out);
    for d in &deltas {
        bits.put(*d, width);
    }
    bits.finish();
}

pub fn unpack_points(raw: &[u8], first: Coord, out: &mut Vec<Coord>) -> Result<(), Damaged> {
    let mut c = Cursor::new(raw);
    let n = c.varint().map_err(|_| Damaged)? as usize;
    let width = u32::from(c.u8().map_err(|_| Damaged)?);
    let rest = c.take(c.remaining()).map_err(|_| Damaged)?;
    if n > 1 << 16 || width > 32 {
        return Err(Damaged);
    }
    let mut p = [coarse(first.lon), coarse(first.lat)];
    for i in 0..n {
        for (k, v) in p.iter_mut().enumerate() {
            let d = crate::pages::bits(rest, width, i * 2 + k).ok_or(Damaged)?;
            *v = v.wrapping_add((d >> 1) as i32 ^ -((d & 1) as i32));
        }
        out.push(Coord::new(p[0].wrapping_mul(FINE), p[1].wrapping_mul(FINE)));
    }
    Ok(())
}

/// Borrowed view of the mapped file. Indexes are checked on every access: a
/// damaged file must be an error, and reading all of it on open is too slow.
#[derive(Clone, Copy)]
pub struct View<'a> {
    /// Every opened file has its own.
    pub id: u64,
    nodes: Nodes<'a>,
    adj_index: Column<'a>,
    adj: Column<'a>,
    pub segs: Segs<'a>,
    /// What the numbers in `Seg::limit` and `Arc::limit` mean.
    pub limits: &'a [Limits],
    geom: &'a [u8],
    heads: Heads<'a>,
    snap: Snaps<'a>,
    grades: Grades<'a>,
    tree: Boxes<'a>,
    name_index: Column<'a>,
    names: &'a [u8],
}

impl<'a> View<'a> {
    pub fn new(c: &'a Container) -> geoformat::Result<Self> {
        let damaged = geoformat::Error::Invalid("a table of the graph is damaged");
        let table = |t, n: usize| {
            let p = Pages::new(c.raw(t)?, n);
            p.ok_or(geoformat::Error::Invalid("a table of the graph is damaged"))
        };
        let paged = c.has(tag::CELLS);
        static OPENED: AtomicU64 = AtomicU64::new(0);
        let v = Self {
            id: OPENED.fetch_add(1, Ordering::Relaxed),
            nodes: if paged {
                Nodes::Paged(table(tag::NODES, 5)?)
            } else {
                Nodes::Plain(c.array(tag::NODES)?, c.array(tag::NODE_FLAGS)?)
            },
            adj_index: if paged {
                Column::Plain(&[]) // With the junctions.
            } else {
                Column::Plain(c.array(tag::ADJ_INDEX)?)
            },
            adj: if paged {
                Column::Paged(table(tag::ADJ, 1)?)
            } else {
                Column::open(c, tag::ADJ, c.has(tag::ATTRS))?
            },
            segs: if paged {
                Segs::Paged(
                    table(tag::SEGS, PAGE_COLUMNS)?,
                    c.array(tag::ATTRS)?,
                    c.array(tag::SNAP_SETS)?,
                )
            } else if c.has(tag::ATTRS) {
                let table = Table::new(c.raw(tag::SEGS)?, SEG_COLUMNS);
                Segs::Packed(table.ok_or(damaged)?, c.array(tag::ATTRS)?)
            } else {
                Segs::Old(c.array(tag::SEGS)?)
            },
            limits: if c.has(tag::LIMITS) {
                c.array(tag::LIMITS)?
            } else {
                &[]
            },
            geom: c.raw(tag::GEOM)?,
            heads: if paged {
                Heads::Paged(table(tag::HEADS, 1)?)
            } else {
                Heads::Plain(c.array(tag::HEADS)?)
            },
            snap: if paged {
                Snaps::Sets
            } else {
                Snaps::Plain(c.array(tag::SNAP)?)
            },
            grades: if !c.has(tag::GRADES) {
                Grades::None
            } else if paged {
                Grades::Paged(table(tag::GRADES, 4)?)
            } else {
                Grades::Plain(c.array(tag::GRADES)?)
            },
            tree: if paged {
                Boxes::Paged(table(tag::TREE, 4)?)
            } else {
                Boxes::Plain(c.array(tag::TREE)?)
            },
            name_index: if paged {
                Column::Paged(table(tag::NAME_INDEX, 1)?)
            } else {
                Column::Plain(c.array(tag::NAME_INDEX)?)
            },
            names: c.raw(tag::NAMES)?,
        };
        let n = v.segs.len();
        let sizes = match v.heads {
            Heads::Plain(h) => h.len(),
            Heads::Paged(h) => h.len(),
        } == n
            && match v.nodes {
                Nodes::Plain(n, f) => n.len() == f.len() && v.adj_index.len() == n.len() + 1,
                Nodes::Paged(_) => true,
            }
            && match v.snap {
                Snaps::Plain(s) => s.len() == n,
                Snaps::Sets => true,
            }
            && match v.grades {
                Grades::Plain(g) => g.len() == n,
                Grades::Paged(g) => g.len() == n,
                Grades::None => true,
            }
            && match v.tree {
                Boxes::Plain(t) => t.len(),
                Boxes::Paged(t) => t.len(),
            } == tree_levels(n).iter().sum::<usize>();
        if !sizes {
            return Err(geoformat::Error::Invalid("graph sections do not match"));
        }
        Ok(v)
    }

    /// Numbers of junctions; some may not be used.
    pub fn junctions(&self) -> usize {
        match self.nodes {
            Nodes::Plain(l, _) => l.len(),
            Nodes::Paged(t) => t.len(),
        }
    }

    pub fn flags(&self, n: u32) -> Result<u16, Damaged> {
        match self.nodes {
            Nodes::Plain(_, f) => f.get(n as usize).copied(),
            Nodes::Paged(t) => t.row::<3>(n as usize).map(|r| r[2] as u16),
        }
        .ok_or(Damaged)
    }

    /// See [`snap_bit`]; nothing for numbers that are not used.
    pub fn snap(&self, segment: u32) -> u16 {
        let i = segment as usize;
        match (self.snap, self.segs) {
            (Snaps::Plain(s), _) => s.get(i).copied(),
            (_, Segs::Paged(t, _, sets)) => t
                .row::<PAGE_COLUMNS>(i)
                .and_then(|r| sets.get(r[6] as usize).copied()),
            _ => None,
        }
        .unwrap_or(0)
    }

    /// How much longer a directed segment takes because of its slopes.
    pub fn grade(&self, directed: u32, profile: usize) -> Result<f64, Damaged> {
        let i = directed as usize / 2;
        let row = match self.grades {
            Grades::None => return Ok(1.0),
            _ if crate::cost::motor(profile) => return Ok(1.0),
            Grades::Plain(g) => g.get(i).copied(),
            Grades::Paged(t) => t.row::<4>(i).map(|r| r.map(|v| v as u16)),
        };
        Ok(crate::cost::grade(
            &[row.ok_or(Damaged)?],
            directed & 1,
            profile,
        ))
    }

    /// A box of the segment tree: west, south, east, north. `None`: nothing
    /// is there.
    pub fn tree_box(&self, i: usize) -> Option<[i32; 4]> {
        match self.tree {
            Boxes::Plain(t) => t.get(i).copied(),
            Boxes::Paged(t) => t.row::<4>(i).map(|r| {
                let low = [r[0], r[1]].map(|v| (v ^ TURN) as i32);
                let high = [0, 1].map(|k| low[k].wrapping_add(r[k + 2] as i32));
                [low[0], low[1], high[0], high[1]]
            }),
        }
    }

    pub fn seg(&self, directed: u32) -> Result<Seg, Damaged> {
        self.segs.get(directed as usize / 2)
    }

    /// Junctions where a directed segment begins and ends.
    pub fn ends(&self, directed: u32) -> Result<(u32, u32), Damaged> {
        let i = directed as usize / 2;
        let (from, to) = if let Segs::Paged(t, ..) = self.segs {
            t.row::<2>(i).map(|r| (r[0], r[1])).ok_or(Damaged)?
        } else {
            let s = self.segs.get(i)?;
            (s.from, s.to)
        };
        Ok(if directed & 1 == 0 {
            (from, to)
        } else {
            (to, from)
        })
    }

    pub fn node(&self, n: u32) -> Result<Coord, Damaged> {
        match self.nodes {
            Nodes::Plain(l, _) => l.get(n as usize).map(|c| Coord::new(c[0], c[1])),
            Nodes::Paged(t) => t
                .row::<2>(n as usize)
                .map(|c| Coord::new((c[0] ^ TURN) as i32, (c[1] ^ TURN) as i32)),
        }
        .ok_or(Damaged)
    }

    /// Directed segments leaving a junction.
    pub fn leaving(&self, n: u32) -> Result<impl Iterator<Item = u32> + use<'a>, Damaged> {
        let i = n as usize;
        let ends = match self.nodes {
            Nodes::Plain(..) => self.adj_index.get(i).zip(self.adj_index.get(i + 1)),
            Nodes::Paged(t) => t.row::<5>(i).map(|r| (r[3], r[3].wrapping_add(r[4]))),
        };
        let (a, b) = ends.ok_or(Damaged)?;
        // More roads than any place has: the file is damaged.
        if a > b || b as usize > self.adj.len() || b - a > 1 << 12 {
            return Err(Damaged);
        }
        let adj = self.adj;
        Ok((a as usize..b as usize).filter_map(move |i| adj.get(i)))
    }

    /// Compass bearing when leaving the beginning of a directed segment, in
    /// degrees, by 1/256 of a turn.
    pub fn bearing(&self, d: u32) -> Result<f64, Damaged> {
        let i = d as usize / 2;
        let h = match self.heads {
            Heads::Plain(h) => h.get(i).copied(),
            Heads::Paged(h) => h.first(i).map(|h| [h as u8, (h >> 8) as u8]),
        };
        let h = h.ok_or(Damaged)?[(d & 1) as usize];
        Ok(f64::from(h) * 360.0 / 256.0)
    }

    /// Clockwise turn angle in `[-180, 180)`, within about a degree.
    pub fn angle(&self, a: u32, b: u32) -> Result<f64, Damaged> {
        let turn = self.bearing(b)? - self.bearing(a ^ 1)? - 180.0;
        Ok(crate::import::normalize(turn))
    }

    /// All points of a segment in its own direction.
    pub fn points(&self, seg: u32, out: &mut Vec<Coord>) -> Result<(), Damaged> {
        let s = self.segs.get(seg as usize)?;
        out.clear();
        let mut p = self.node(s.from)?;
        out.push(p);
        if let Segs::Paged(..) = self.segs {
            if s.geom & 1 != 0 {
                let at = (s.geom >> 1) as usize;
                unpack_points(self.geom.get(at..).ok_or(Damaged)?, p, out)?;
            }
        } else if s.geom != 0 {
            let raw = self.geom.get(s.geom as usize * 4..).ok_or(Damaged)?;
            let mut c = Cursor::new(raw);
            let n = c.count().map_err(|_| Damaged)?;
            // Offsets of a damaged file may hit a huge count; real segments
            // are OSM ways, limited to 2000 nodes.
            if n > 1 << 16 {
                return Err(Damaged);
            }
            for _ in 0..n {
                let (x, y) = (
                    c.signed().map_err(|_| Damaged)?,
                    c.signed().map_err(|_| Damaged)?,
                );
                p = Coord::new(p.lon.wrapping_add(x as i32), p.lat.wrapping_add(y as i32));
                out.push(p);
            }
        }
        out.push(self.node(s.to)?);
        Ok(())
    }

    /// Strings of a name record: name, kk, ru, en, ref.
    pub fn name(&self, id: u32) -> Result<[&'a str; 5], Damaged> {
        let mut out = [""; 5];
        if id == 0 {
            return Ok(out);
        }
        let at = self.name_index.get(id as usize).ok_or(Damaged)?;
        let mut c = Cursor::new(self.names.get(at as usize..).ok_or(Damaged)?);
        for s in &mut out {
            *s = c.str().map_err(|_| Damaged)?;
        }
        Ok(out)
    }
}

/// The hierarchy of a profile, sizes checked.
pub fn hierarchy<'a>(c: &'a Container, profile: usize) -> geoformat::Result<Hierarchy<'a>> {
    let part = |p: u8| tag::hierarchy(profile, p);
    let old = !c.has(part(b'D'));
    let (map, extra) = (Column::open(c, part(b'M'), !old)?, c.array(part(b'X'))?);
    let wrong = geoformat::Error::Invalid("hierarchy sections do not match");
    if old {
        let (index, arcs): (&[u32], &[OldArc]) = (c.array(part(b'I'))?, c.array(part(b'A'))?);
        if index.last().map(|v| *v as usize) != Some(arcs.len()) {
            return Err(wrong);
        }
        return Ok(Hierarchy {
            arcs: Arcs::Old { index, arcs },
            states: index.len() - 1,
            top: 0,
            map,
            extra,
        });
    }
    let head: &[u32] = c.array(part(b'T'))?;
    let &[states, top] = head else {
        return Err(wrong);
    };
    let blocks: &[u32] = c.array(part(b'B'))?;
    let keys = Column::open(c, part(b'S'), true)?;
    let sizes = blocks.len() == (states as usize).div_ceil(BLOCK)
        && top <= states
        && keys.len() == if profile == FOOT { top } else { states } as usize;
    if !sizes {
        return Err(wrong);
    }
    Ok(Hierarchy {
        arcs: Arcs::Packed {
            blocks,
            data: c.raw(part(b'D'))?,
            keys,
            named: profile == FOOT,
            limited: profile == TRUCK,
        },
        states: states as usize,
        top,
        map,
        extra,
    })
}

/// The cells of a file of schema 4.
pub fn cells(c: &Container) -> geoformat::Result<Map<'_>> {
    let mut map = Map {
        pages: c.array(tag::CELLS)?,
        up: [&[]; crate::cut::LEVELS - 1],
    };
    let count = map.pages.len().div_ceil(pages::GROUP / pages::ROWS);
    for (i, up) in map.up.iter_mut().enumerate() {
        if !c.has(tag::parents(i + 2)) {
            break;
        }
        *up = c.array(tag::parents(i + 2))?;
        if up.len() != count {
            return Err(geoformat::Error::Invalid("the cells do not match"));
        }
    }
    if count == 0 {
        return Err(geoformat::Error::Invalid("the cells do not match"));
    }
    Ok(map)
}

/// Costs over the cells for a profile, the smallest cells first.
pub fn costs(c: &Container, profile: usize, levels: usize) -> geoformat::Result<Vec<Level<'_>>> {
    (1..=levels)
        .map(|l| {
            let index = tag::costs(profile, l, b'I');
            Ok(Level {
                index: if l == 1 {
                    let pages = Pages::new(c.raw(index)?, 1);
                    Index::Paged(pages.ok_or(geoformat::Error::Invalid("costs of cells"))?)
                } else {
                    Index::Plain(c.array(index)?)
                },
                data: c.raw(tag::costs(profile, l, b'D'))?,
            })
        })
        .collect()
}

pub fn rules(c: &Container, profile: usize) -> geoformat::Result<Rules> {
    let mut list = Vec::new();
    let mut rest: &[u32] = c.array(tag::rules(profile))?;
    while let Some((n, r)) = rest.split_first() {
        let (seq, r) = r
            .split_at_checked(*n as usize)
            .filter(|_| *n >= 2)
            .ok_or(geoformat::Error::Invalid("turn restrictions"))?;
        list.push(seq.to_vec());
        rest = r;
    }
    let truck = profile == TRUCK;
    let of = |t| if truck { c.array(t) } else { Ok(&[][..]) };
    Ok(Rules::new(&list, of(tag::THROUGH)?, of(tag::PASSAGE)?))
}

/// Writes lists of arcs in the packed form, state after state.
#[cfg(test)]
#[derive(Default)]
pub struct Packer {
    pub blocks: Vec<u32>,
    pub data: Vec<u8>,
    states: u32,
    list: Vec<u8>,
}

#[cfg(test)]
impl Packer {
    /// `segments`: original arcs carry their directed segment (on foot).
    /// Otherwise it follows from the state where the arc ends.
    pub fn push(&mut self, arcs: &mut [Arc], segments: bool, limited: bool) -> anyhow::Result<()> {
        if (self.states as usize).is_multiple_of(BLOCK) {
            anyhow::ensure!(
                self.data.len() <= u32::MAX as usize,
                "too many arcs for one graph"
            );
            self.blocks.push(self.data.len() as u32);
        }
        arcs.sort_unstable_by_key(|a| (a.to, a.packed, a.mid, a.limit));
        self.list.clear();
        let (state, out) = (self.states, &mut self.list);
        let mut to = state;
        for a in arcs {
            varint::put(out, u64::from(a.to - to) << 3 | u64::from(a.packed & 7));
            to = a.to;
            let (weight, kinds) = (u64::from(a.weight()), u64::from(a.kinds()));
            varint::put(
                out,
                if limited {
                    weight << 4 | u64::from(a.limit != 0) << 3 | kinds
                } else {
                    weight << 3 | kinds
                },
            );
            if a.has(Arc::SHORTCUT) {
                varint::put(out, u64::from(state - a.mid));
            } else if segments {
                varint::put(out, u64::from(a.mid.wrapping_add(1)));
            }
            if a.limit != 0 {
                varint::put(out, u64::from(a.limit));
            }
        }
        varint::put(&mut self.data, self.list.len() as u64);
        self.data.extend_from_slice(&self.list);
        self.states += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packed_arcs_survive_and_damage_is_noticed() {
        let mut p = Packer::default();
        let arc = |to, weight: u32, flags, mid, limit| Arc {
            to,
            packed: weight << Arc::BITS | flags,
            mid,
            limit,
        };
        let mut lists = vec![Vec::new(); 9];
        lists[2] = vec![
            arc(2, 7, Arc::FORWARD | Arc::SHORTCUT, 1, 0),
            arc(8, Arc::MAX_WEIGHT, 7 | 5 << Arc::KIND_SHIFT, 0, 300),
        ];
        // The segment of the state where the arc ends.
        lists[5] = vec![arc(6, 1, Arc::BACKWARD, 105, 0), arc(6, 3, 3, 106, 2)];
        for l in &mut lists {
            p.push(l, false, true).expect("push");
        }
        let segments: Vec<u32> = (100..109).collect();
        fn read<'a>(blocks: &'a [u32], data: &'a [u8], keys: &'a [u32]) -> Hierarchy<'a> {
            Hierarchy {
                arcs: Arcs::Packed {
                    blocks,
                    data,
                    keys: Column::Plain(keys),
                    named: false,
                    limited: true,
                },
                states: 9,
                top: 0,
                map: Column::Plain(&[]),
                extra: &[],
            }
        }
        let mut got = Vec::new();
        for (i, l) in lists.iter().enumerate() {
            read(&p.blocks, &p.data, &segments)
                .arcs_of(i as u32, &mut got)
                .expect("arcs");
            assert_eq!(&got, l);
        }
        assert!(
            read(&p.blocks, &p.data, &segments)
                .arcs_of(9, &mut got)
                .is_err()
        );
        // Whatever the bytes are, reading ends without a panic.
        for i in 0..p.data.len() {
            for v in [0, 1, 0x7f, 0x80, 0xff] {
                let mut data = p.data.clone();
                data[i] = v;
                for s in 0..9 {
                    let _ = read(&p.blocks, &data, &segments).arcs_of(s, &mut got);
                    let _ = read(&p.blocks, &data[..i], &segments).arcs_of(s, &mut got);
                }
            }
        }
    }
}
